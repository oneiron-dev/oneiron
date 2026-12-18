//! Integration tests for `host_door_client::keys::call_from_folder` on disposable folders and
//! the real seats socket.

use core_base::{Id, Purpose};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{
    ACCEPT, ENROL_KEY, INVITE, InvitationArgs, InviteArgs, Invited,
};
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_people::{PersonId, PersonKind};
use core_setting::SettingPlace;
use core_vault::{ActBody, SignedAct, VaultId};
use host_door_client::keys::{Caller, OWN_KEY_FILE, OwnKey, RECOVERY_KIT_HEAD, call_from_folder};
use host_door_client::{SIGN_THIS_FIRST, fresh_name};
use host_node::door::ask;
use proofs_host::output_of;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Barrier;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

struct RunningHost {
    dir: tempfile::TempDir,
    child: Option<Child>,
}

impl RunningHost {
    fn start_with_seats() -> Self {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let data = dir.path().join("vault");
        let keys = dir.path().join("keys");
        let seats = dir.path().join("seats");
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(&data)
                .arg(&keys)
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success(), "make: {}", text(&made.stderr));
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(&data)
            .arg(&keys)
            .args(["--seats", seats.to_str().expect("seats path")])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the host starts");
        let host = RunningHost {
            dir,
            child: Some(child),
        };
        wait_for_doors(&[host.door(), host.seats()]);
        host
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }

    fn door(&self) -> PathBuf {
        self.keys().join("door")
    }

    fn seats(&self) -> PathBuf {
        self.dir.path().join("seats")
    }

    fn client(&self, args: &[&str]) -> Output {
        output_of(
            Command::new(PROGRAM)
                .args(args)
                .env("ONEIRON_DOOR", self.door()),
        )
    }

    fn status(&self) -> Value {
        ask(&self.door(), "status", &json!({})).expect("status answers")["result"].clone()
    }

    fn commit(&self) -> u64 {
        self.status()["commit"].as_u64().expect("commit number")
    }

    fn vault_id(&self) -> Option<VaultId> {
        serde_json::from_value(self.status()["vault"].clone()).expect("vault id")
    }

    fn owner<T: Serialize>(&self, verb: Name, args: &T) -> Value {
        let params = json!({"verb": verb.as_str(), "args_raw": hex(args)});
        ask(&self.door(), "call", &params).expect("owner call answers")
    }

    fn done_or_confirmed(&self, answer: Value) {
        match answer["result"]["answer"].as_str() {
            Some("done") => {}
            Some("held") => {
                let before = self.commit();
                let asks: Vec<OpenAskSeen> = done(&self.owner(OPEN_ASKS, &()));
                assert!(!asks.is_empty(), "held act opened an ask: {answer}");
                for seen in asks {
                    let confirm = AnswerArgs {
                        ask: seen.ask,
                        reply: Reply::ApproveOnce,
                        proof: ProofKind::ConfirmByHand,
                        effect: seen.effect,
                    };
                    let _: () = done(&self.owner(ANSWER, &confirm));
                }
                let start = Instant::now();
                while self.commit() < before + 2 {
                    assert!(
                        start.elapsed() < Duration::from_secs(20),
                        "confirmed act resumed within 20 s"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            _ => panic!("expected owner act done or held: {answer}"),
        }
    }

    fn invite_and_accept(&self, kind: PersonKind, label: &str) -> PersonId {
        let invite_args = InviteArgs {
            kind,
            label: label.into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invited: Invited = done(&self.owner(INVITE, &invite_args));
        let _: () = done(&self.owner(
            ACCEPT,
            &InvitationArgs {
                invitation: invited.invitation,
            },
        ));
        invited.person
    }

    fn enrol_folder(&self, person: PersonId, folder: &Path) -> core_secret::PublicKey {
        let key = OwnKey::make(folder).expect("key folder made");
        let public = key.public();
        assert_eq!(
            OwnKey::open(folder).expect("reopen key folder").public(),
            public
        );
        let args = key.enrol_args(self.vault_id(), person);
        assert_eq!(args.person, person);
        assert_eq!(args.key, public);
        assert!(args.possession.is_some());
        self.done_or_confirmed(self.owner(ENROL_KEY, &args));
        public
    }

    fn never_ask_for_reversible_work(&self) {
        let owner_id: PersonId =
            serde_json::from_value(self.status()["first_person"].clone()).expect("owner id");
        let about = Subject::Class(classes::REVERSIBLE_WORK);
        let whom = Whom::Everyone;
        let author = Author::PolicyHolder(owner_id);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode: Mode::NeverAsk,
            author,
        };
        self.done_or_confirmed(self.owner(WRITE_MODE_ROW, &ModeChange::Put(row)));
    }

    fn stop(mut self) {
        let mut child = self.child.take().expect("running host");
        let stopped = self.client(&["stop"]);
        assert!(
            stopped.status.success(),
            "stop answered: {}",
            text(&stopped.stderr)
        );
        let start = Instant::now();
        while child.try_wait().expect("host wait state").is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "host exits within 30 s of stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let out = child.wait_with_output().expect("reap host");
        assert!(out.status.success(), "host exit: {}", text(&out.stderr));
    }
}

impl Drop for RunningHost {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn wait_for_doors(doors: &[PathBuf]) {
    let start = Instant::now();
    while doors.iter().any(|door| UnixStream::connect(door).is_err()) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "doors answer within 30 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn hex<T: Serialize>(args: &T) -> String {
    core_base::hex::encode(&postcard::to_allocvec(args).expect("plain data"))
}

fn done<O: DeserializeOwned>(answer: &Value) -> O {
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let hex_str = answer["result"]["output_raw"].as_str().expect("output_raw");
    let raw = core_base::hex::decode_vec_any_case(hex_str).expect("hex");
    postcard::from_bytes(&raw).expect("output decodes")
}

fn acted_as(result: &Value, person: PersonId) -> bool {
    let person = serde_json::to_value(person).expect("person id json");
    result["receipt"]["actor"]
        .to_string()
        .contains(person.as_str().expect("person id string"))
}

fn snapshot_folder(folder: &Path) -> Option<BTreeMap<String, Vec<u8>>> {
    if !folder.exists() {
        return None;
    }
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(folder).expect("read folder") {
        let entry = entry.expect("dir entry");
        let name = entry.file_name().to_string_lossy().into_owned();
        let bytes = fs::read(entry.path()).expect("read entry");
        entries.insert(name, bytes);
    }
    Some(entries)
}

fn assert_invalid_before_rpc(
    probe_path: &Path,
    listener: &UnixListener,
    folder: &Path,
    params: &str,
    forbidden: &[&str],
) {
    let before = snapshot_folder(folder);
    let err = call_from_folder(probe_path, folder, params).expect_err("must fail");
    assert_eq!(err.kind(), ErrorKind::InvalidInput, "got error: {err}");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        ErrorKind::WouldBlock,
        "must not connect to door before opening folder"
    );
    let msg = err.to_string();
    assert!(!msg.trim().is_empty(), "error gives a safe reason");
    for secret in forbidden {
        assert!(
            !msg.contains(secret),
            "error leaked forbidden data {secret:?}: {msg}"
        );
    }
    assert_eq!(
        snapshot_folder(folder),
        before,
        "folder must not be created, repaired or modified"
    );
}

#[test]
fn enrolled_caller_calls_signs_act_repeats_and_opens_concurrently() {
    let host = RunningHost::start_with_seats();

    // Existing kit API still works on a disposable generated kit file.
    let kit_file = host.path().join("recovery.kit");
    let seed_hex = fresh_name();
    fs::write(&kit_file, format!("{RECOVERY_KIT_HEAD}\n{seed_hex}\n")).expect("write kit");
    let kit = OwnKey::of_kit(&kit_file).expect("of_kit still works");
    let _kit_public = kit.public();

    // Real but unenrolled key is a door refusal (people.key_not_bound), not an InvalidInput error.
    let mia = host.invite_and_accept(PersonKind::Human, "Mia");
    let mia_folder = host.path().join("mia");
    let made = OwnKey::make(&mia_folder).expect("make mia key");
    let mia_public = made.public();
    let stored_public: core_secret::PublicKey = serde_json::from_str(
        fs::read_to_string(mia_folder.join(OWN_KEY_FILE))
            .expect("read key.public")
            .trim(),
    )
    .expect("parse key.public");
    assert_eq!(stored_public, mia_public);

    let open_asks_params = json!({"verb": OPEN_ASKS.as_str(), "args": null}).to_string();
    let (unenrolled, signed) =
        call_from_folder(&host.seats(), &mia_folder, &open_asks_params).expect("door answers");
    assert_eq!(signed, 0);
    assert_eq!(
        unenrolled["error"]["data"]["word"], "people.key_not_bound",
        "{unenrolled}"
    );

    // Enrol via the existing enrol_args API and grant powers for signed Setting writes + reads.
    let enrol_args = made.enrol_args(host.vault_id(), mia);
    assert_eq!(enrol_args.person, mia);
    assert_eq!(enrol_args.key, mia_public);
    assert!(enrol_args.possession.is_some());
    host.done_or_confirmed(host.owner(ENROL_KEY, &enrol_args));
    let powers = [
        SET,
        core_grant::judge::setting_key_power(&RECOVERY_WAIT_MS).expect("setting power"),
    ];
    host.done_or_confirmed(host.owner(
        GIVE,
        &Give::new(
            Holder::person(mia),
            Some(roles::MEMBER),
            powers.into_iter().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        ),
    ));
    host.never_ask_for_reversible_work();

    // Enrolled call requiring device signature: 1 act signed, receipt names Mia.
    let set = SlotValue {
        key: RECOVERY_WAIT_MS,
        place: SettingPlace::Vault,
        value: SettingValue::Int(86_400_000),
    };
    let set_params = json!({
        "verb": SET.as_str(),
        "args_raw": hex(&set),
        "call": "mia-folder-set",
    })
    .to_string();
    let (answer, signed) =
        call_from_folder(&host.seats(), &mia_folder, &set_params).expect("set succeeds");
    assert_eq!(signed, 1, "Gate asked Mia's key to sign one act");
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    assert!(acted_as(&answer["result"], mia), "actor is Mia: {answer}");

    // Same-name repeat: 0 acts signed, same receipt.
    let (again, signed_again) =
        call_from_folder(&host.seats(), &mia_folder, &set_params).expect("repeat succeeds");
    assert_eq!(signed_again, 0, "repeat signs no acts");
    assert_eq!(
        again["result"]["receipt"], answer["result"]["receipt"],
        "same call returns same receipt"
    );

    // Omitting `call` draws a fresh call name; genuine door refusal is returned whole.
    let (read_ans, read_signed) =
        call_from_folder(&host.seats(), &mia_folder, &open_asks_params).expect("read succeeds");
    assert_eq!(read_signed, 0);
    assert_eq!(read_ans["result"]["answer"], "done", "{read_ans}");
    assert!(acted_as(&read_ans["result"], mia), "{read_ans}");

    let unknown_params = json!({"verb": "no.such_verb", "args": {}}).to_string();
    let (refused, refused_signed) =
        call_from_folder(&host.seats(), &mia_folder, &unknown_params).expect("door answers");
    assert_eq!(refused_signed, 0);
    assert!(
        refused["error"]["data"]["word"]
            .as_str()
            .is_some_and(|w| w.contains('.')),
        "genuine refusal envelope preserved: {refused}"
    );

    // Held response preserved whole for an enrolled agent write.
    let scout = host.invite_and_accept(PersonKind::Agent, "Scout");
    let scout_folder = host.path().join("scout");
    let _scout_pub = host.enrol_folder(scout, &scout_folder);
    let home: Place = serde_json::from_str(&host_node::door::new_world_place()).expect("place");
    host.done_or_confirmed(host.owner(
        GIVE,
        &Give::new(
            Holder::person(scout),
            Some(roles::MEMBER),
            Default::default(),
            Reach::At(home),
            GrantKind::Ordinary,
        ),
    ));
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "the figs ripen in september".into(),
        fields: Default::default(),
        source: Source::Generated,
        level: 0,
        written_from: Vec::new(),
        origin: b"scout note".to_vec(),
    };
    let put_params = json!({
        "verb": PUT_RECORD.as_str(),
        "args_raw": hex(&record),
        "place": home,
    })
    .to_string();
    let (held, held_signed) =
        call_from_folder(&host.seats(), &scout_folder, &put_params).expect("held answers");
    assert_eq!(held_signed, 0);
    assert_eq!(held["result"]["answer"], "held", "{held}");
    assert!(acted_as(&held["result"], scout), "{held}");

    // Concurrent opens and calls against the real seats socket using the same folder.
    let workers = 6usize;
    let barrier = Barrier::new(workers);
    let seats = host.seats();
    let results: Vec<(Value, usize, core_secret::PublicKey)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|i| {
                let barrier = &barrier;
                let seats = &seats;
                let folder = &mia_folder;
                scope.spawn(move || {
                    let params = json!({
                        "verb": OPEN_ASKS.as_str(),
                        "args": null,
                        "call": format!("concurrent-open-{i}"),
                    })
                    .to_string();
                    barrier.wait();
                    let opened = OwnKey::open(folder).expect("concurrent OwnKey::open");
                    let (ans, signed) =
                        call_from_folder(seats, folder, &params).expect("concurrent call");
                    (ans, signed, opened.public())
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("worker joined"))
            .collect()
    });
    for (ans, signed, public) in results {
        assert_eq!(public, mia_public);
        assert_eq!(signed, 0);
        assert_eq!(ans["result"]["answer"], "done", "{ans}");
        assert!(acted_as(&ans["result"], mia), "{ans}");
    }

    // Passing the host's own vault keys folder must fail InvalidInput (no machine-key fallback).
    let commit_before = host.commit();
    let err = call_from_folder(&host.seats(), &host.keys(), &open_asks_params)
        .expect_err("vault keys folder has no key.public");
    assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
    assert_eq!(host.commit(), commit_before);
    assert!(!host.keys().join(OWN_KEY_FILE).exists());

    // No global cache: corrupting an already-used folder immediately fails the next call.
    let cache_sentinel = "SECRET-CACHE-CHECK-SENTINEL-7788";
    fs::write(
        scout_folder.join(OWN_KEY_FILE),
        format!("\"{cache_sentinel}\"\n"),
    )
    .expect("corrupt scout key.public");
    let cache_err = call_from_folder(&host.seats(), &scout_folder, &open_asks_params)
        .expect_err("corrupted folder must not use cached key");
    assert_eq!(cache_err.kind(), ErrorKind::InvalidInput, "{cache_err}");
    assert!(
        !cache_err.to_string().contains(cache_sentinel),
        "must not leak file content: {cache_err}"
    );

    host.stop();
}

#[test]
fn bad_folders_fail_before_rpc_without_repair_or_leak() {
    let dir = tempfile::tempdir().expect("tempdir");
    let probe = dir.path().join("probe.door");
    let listener = UnixListener::bind(&probe).expect("bind probe socket");
    listener.set_nonblocking(true).expect("nonblocking probe");
    let params = r#"{"verb":"people.read","args":null}"#;

    // 1. Missing folder.
    let missing = dir.path().join("missing-folder");
    assert_invalid_before_rpc(&probe, &listener, &missing, params, &[]);
    assert!(!missing.exists(), "missing folder must not be created");

    // 2. Empty existing folder.
    let empty = dir.path().join("empty-folder");
    fs::create_dir(&empty).expect("mkdir empty");
    assert_invalid_before_rpc(&probe, &listener, &empty, params, &[]);

    // 3. Broken key.public with JSON string sentinel (serde_json error would echo it if unguarded).
    let broken_json_str = dir.path().join("broken-json-str");
    OwnKey::make(&broken_json_str).expect("make folder");
    let secret_json = "SECRET-PUBLIC-JSON-LEAK-98765";
    fs::write(
        broken_json_str.join(OWN_KEY_FILE),
        format!("\"{secret_json}\"\n"),
    )
    .expect("corrupt key.public");
    assert_invalid_before_rpc(&probe, &listener, &broken_json_str, params, &[secret_json]);

    // 4. Broken key.public with non-JSON sentinel.
    let broken_text = dir.path().join("broken-text");
    OwnKey::make(&broken_text).expect("make folder");
    let secret_text = "NOT_JSON_SECRET_SENTINEL_4321";
    fs::write(broken_text.join(OWN_KEY_FILE), secret_text).expect("corrupt key.public");
    assert_invalid_before_rpc(&probe, &listener, &broken_text, params, &[secret_text]);

    // 5. Broken key.public with invalid UTF-8 bytes.
    let broken_utf8 = dir.path().join("broken-utf8");
    OwnKey::make(&broken_utf8).expect("make folder");
    fs::write(broken_utf8.join(OWN_KEY_FILE), b"\xff\xfeSECRET_BIN\x80").expect("write bytes");
    assert_invalid_before_rpc(&probe, &listener, &broken_utf8, params, &["SECRET_BIN"]);

    // 6. Public name from another folder (mismatched key.public).
    let folder_a = dir.path().join("folder-a");
    let folder_b = dir.path().join("folder-b");
    OwnKey::make(&folder_a).expect("make a");
    OwnKey::make(&folder_b).expect("make b");
    let other_public = fs::read_to_string(folder_b.join(OWN_KEY_FILE)).expect("read b public");
    let other_public_hex = other_public.trim().trim_matches('"').to_string();
    fs::write(folder_a.join(OWN_KEY_FILE), &other_public).expect("swap key.public");
    let a_machine_hex =
        core_base::hex::encode(&fs::read(folder_a.join("machine.key")).expect("read a key"));
    assert_invalid_before_rpc(
        &probe,
        &listener,
        &folder_a,
        params,
        &[&a_machine_hex, &other_public_hex],
    );

    // 7. Missing keystore.sealed and missing machine.key.
    let no_sealed = dir.path().join("no-sealed");
    OwnKey::make(&no_sealed).expect("make no-sealed");
    fs::remove_file(no_sealed.join("keystore.sealed")).expect("remove sealed");
    assert_invalid_before_rpc(&probe, &listener, &no_sealed, params, &[]);

    let no_machine = dir.path().join("no-machine");
    OwnKey::make(&no_machine).expect("make no-machine");
    fs::remove_file(no_machine.join("machine.key")).expect("remove machine.key");
    assert_invalid_before_rpc(&probe, &listener, &no_machine, params, &[]);

    // 8. Corrupt machine.key (wrong length and 32-byte wrong key) and corrupt keystore.sealed.
    let bad_machine_short = dir.path().join("bad-machine-short");
    OwnKey::make(&bad_machine_short).expect("make bad-machine-short");
    let secret_short = "SHORT_SECRET_KEY_2222";
    fs::write(bad_machine_short.join("machine.key"), secret_short).expect("write short key");
    assert_invalid_before_rpc(
        &probe,
        &listener,
        &bad_machine_short,
        params,
        &[secret_short],
    );

    let bad_machine_32 = dir.path().join("bad-machine-32");
    OwnKey::make(&bad_machine_32).expect("make bad-machine-32");
    let secret_32 = "SECRET_MACHINE_KEY_SENTINEL_1111";
    assert_eq!(secret_32.len(), 32);
    fs::write(bad_machine_32.join("machine.key"), secret_32).expect("write wrong 32B key");
    assert_invalid_before_rpc(&probe, &listener, &bad_machine_32, params, &[secret_32]);

    let bad_sealed = dir.path().join("bad-sealed");
    OwnKey::make(&bad_sealed).expect("make bad-sealed");
    let secret_sealed = "SECRET_SEALED_BLOB_SENTINEL_3333";
    fs::write(bad_sealed.join("keystore.sealed"), secret_sealed).expect("corrupt sealed");
    assert_invalid_before_rpc(&probe, &listener, &bad_sealed, params, &[secret_sealed]);

    // 9. Recovery kit file passed as folder: no kit fallback, no seed leak.
    let kit_file = dir.path().join("kit.txt");
    let kit_seed = fresh_name();
    fs::write(&kit_file, format!("{RECOVERY_KIT_HEAD}\n{kit_seed}\n")).expect("write kit");
    let kit_err = call_from_folder(&probe, &kit_file, params).expect_err("no kit fallback");
    assert_eq!(kit_err.kind(), ErrorKind::InvalidInput, "{kit_err}");
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert!(
        !kit_err.to_string().contains(&kit_seed),
        "must not leak kit seed: {kit_err}"
    );

    // 10. Unreadable key.public and unreadable machine.key (non-root unix permissions check).
    let unreadable_pub = dir.path().join("unreadable-pub");
    OwnKey::make(&unreadable_pub).expect("make unreadable-pub");
    let pub_path = unreadable_pub.join(OWN_KEY_FILE);
    fs::set_permissions(&pub_path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
    if fs::read(&pub_path).is_err() {
        let err = call_from_folder(&probe, &unreadable_pub, params).expect_err("unreadable pub");
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    fs::set_permissions(&pub_path, fs::Permissions::from_mode(0o600)).expect("restore pub mode");

    let unreadable_key = dir.path().join("unreadable-key");
    OwnKey::make(&unreadable_key).expect("make unreadable-key");
    let key_path = unreadable_key.join("machine.key");
    fs::set_permissions(&key_path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
    if fs::read(&key_path).is_err() {
        let err = call_from_folder(&probe, &unreadable_key, params).expect_err("unreadable key");
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600)).expect("restore key mode");

    let unreadable_sealed = dir.path().join("unreadable-sealed");
    OwnKey::make(&unreadable_sealed).expect("make unreadable-sealed");
    let sealed_path = unreadable_sealed.join("keystore.sealed");
    fs::set_permissions(&sealed_path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
    if fs::read(&sealed_path).is_err() {
        let err =
            call_from_folder(&probe, &unreadable_sealed, params).expect_err("unreadable sealed");
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{err}");
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    fs::set_permissions(&sealed_path, fs::Permissions::from_mode(0o600))
        .expect("restore sealed mode");
}

#[test]
fn preserves_field_order_invalid_params_and_io_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("seat");
    let expected_public = OwnKey::make(&folder).expect("make seat").public();

    // Invalid JSON params fail with InvalidInput before any RPC.
    let probe = dir.path().join("probe.door");
    let probe_listener = UnixListener::bind(&probe).expect("bind probe");
    probe_listener.set_nonblocking(true).expect("nonblocking");
    let bad_params = call_from_folder(&probe, &folder, "{not valid json")
        .expect_err("invalid json params must error");
    assert_eq!(bad_params.kind(), ErrorKind::InvalidInput, "{bad_params}");
    assert_eq!(
        probe_listener.accept().unwrap_err().kind(),
        ErrorKind::WouldBlock
    );

    // Nonexistent door socket preserves underlying I/O error (NotFound, not InvalidInput).
    let missing_door = dir.path().join("no-such-door");
    let io_err = call_from_folder(
        &missing_door,
        &folder,
        r#"{"verb":"people.read","args":null}"#,
    )
    .expect_err("missing socket must fail with I/O error");
    assert_eq!(io_err.kind(), ErrorKind::NotFound, "{io_err}");

    // Mock door verifying wire field order, caller signature over fresh challenge, and envelope.
    let door = dir.path().join("mock.door");
    let listener = UnixListener::bind(&door).expect("bind mock door");
    let reply = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "result": {"answer": "done", "receipt": {"ok": true}},
    });
    let expected_reply = reply.clone();
    let server = std::thread::spawn(move || -> (String, Value) {
        let mut challenge_sent = Value::Null;
        loop {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(&stream)
                .read_line(&mut line)
                .expect("read line");
            let req: Value = serde_json::from_str(&line).expect("json request");
            match req["method"].as_str() {
                Some("beat") => {
                    writeln!(stream, "{{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{{}}}}")
                        .expect("reply beat");
                }
                Some("challenge") => {
                    let name = req["params"]["call"].as_str().expect("call name");
                    let nonce: [u8; 32] = core_base::hex::decode(name).expect("32B hex call name");
                    challenge_sent = json!({
                        "vault": null,
                        "machine": Id::of(Purpose::new("test.door.machine"), &[b"door"]).to_hex(),
                        "nonce": nonce,
                        "at": 0,
                    });
                    let ch_reply = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"challenge": challenge_sent},
                    });
                    writeln!(stream, "{ch_reply}").expect("reply challenge");
                }
                Some("call") => {
                    writeln!(stream, "{reply}").expect("reply call");
                    return (line, challenge_sent);
                }
                other => panic!("unexpected method: {other:?}"),
            }
        }
    });

    let raw_params = r#"{"verb":"people.read","args":{"zeta":1,"alpha":2}}"#;
    let (envelope, signed) =
        call_from_folder(&door, &folder, raw_params).expect("mock door call succeeds");
    let (call_line, challenge_sent) = server.join().expect("mock door joined");
    assert_eq!(signed, 0);
    assert_eq!(envelope, expected_reply);

    // Original field order must be preserved verbatim on the wire.
    assert!(
        call_line.contains(r#""args":{"zeta":1,"alpha":2}"#),
        "field order changed on wire: {call_line}"
    );
    let call_req: Value = serde_json::from_str(&call_line).expect("parse call wire line");
    let caller: Caller = serde_json::from_value(call_req["params"]["as"].clone()).expect("caller");
    let challenge: core_people::Challenge =
        serde_json::from_value(challenge_sent).expect("challenge");
    assert_eq!(caller.key, expected_public);
    assert!(caller.second.is_none());
    assert!(core_secret::verify(
        &caller.key,
        core_people::proof::PURPOSE_CALLER_PROOF,
        &challenge.message(),
        &caller.signature,
    ));
}

fn mock_challenge(call_name: &str) -> Value {
    let nonce: [u8; 32] = core_base::hex::decode(call_name).unwrap_or_else(|| {
        let mut out = [0u8; 32];
        for (dst, src) in out.iter_mut().zip(call_name.as_bytes()) {
            *dst = *src;
        }
        out
    });
    json!({
        "vault": null,
        "machine": Id::of(Purpose::new("test.door.machine"), &[b"door"]).to_hex(),
        "nonce": nonce,
        "at": 0,
    })
}

fn mock_act_hex(signer: core_secret::PublicKey, seq: u64) -> String {
    let body = ActBody {
        vault: None,
        kind: Name::new("test.act"),
        payload: Vec::new(),
        signer,
        seq,
        parents: Vec::new(),
        at: Moment(0),
        actor: None,
    };
    hex(&body)
}

#[test]
fn foreign_signer_act_is_not_signed_and_rounds_are_bounded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let seat_folder = dir.path().join("seat");
    let other_folder = dir.path().join("other");
    let seat_public = OwnKey::make(&seat_folder).expect("make seat").public();
    let other_public = OwnKey::make(&other_folder).expect("make other").public();

    let sign_first = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "error": {
            "code": 1,
            "message": "sign first",
            "data": {"word": SIGN_THIS_FIRST},
        },
    });

    // 1. An act whose signer is another key is never signed and hand_signed_acts is never called.
    let foreign_door = dir.path().join("foreign.door");
    let foreign_listener = UnixListener::bind(&foreign_door).expect("bind foreign door");
    let foreign_reply = sign_first.clone();
    let foreign_frame = mock_act_hex(other_public, 1);
    let foreign_server = std::thread::spawn(move || {
        loop {
            let (mut stream, _) = foreign_listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(&stream)
                .read_line(&mut line)
                .expect("read line");
            let req: Value = serde_json::from_str(&line).expect("json request");
            match req["method"].as_str() {
                Some("beat") => {
                    writeln!(stream, "{{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{{}}}}")
                        .expect("reply beat");
                }
                Some("challenge") => {
                    let name = req["params"]["call"].as_str().expect("call name");
                    let ch = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"challenge": mock_challenge(name)},
                    });
                    writeln!(stream, "{ch}").expect("reply challenge");
                }
                Some("call") => {
                    writeln!(stream, "{foreign_reply}").expect("reply sign_this_first");
                }
                Some("acts_to_sign") => {
                    let acts = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"acts_raw": [foreign_frame]},
                    });
                    writeln!(stream, "{acts}").expect("reply acts_to_sign");
                    return;
                }
                other => panic!("unexpected method for foreign signer: {other:?}"),
            }
        }
    });

    let params = r#"{"verb":"setting.set","args":null,"call":"foreign-signer-check"}"#;
    let (envelope, signed) =
        call_from_folder(&foreign_door, &seat_folder, params).expect("foreign signer returns");
    foreign_server.join().expect("foreign server joined");
    assert_eq!(signed, 0, "must not sign another key's act");
    assert_eq!(envelope, sign_first);

    // 2. Repeated gate.sign_this_first rounds for this key stop at the bounded limit.
    let bounded_door = dir.path().join("bounded.door");
    let bounded_listener = UnixListener::bind(&bounded_door).expect("bind bounded door");
    let bounded_reply = sign_first;
    let bounded_server = std::thread::spawn(move || -> usize {
        let mut handed = 0usize;
        loop {
            let (mut stream, _) = bounded_listener.accept().expect("accept");
            let mut line = String::new();
            BufReader::new(&stream)
                .read_line(&mut line)
                .expect("read line");
            let req: Value = serde_json::from_str(&line).expect("json request");
            match req["method"].as_str() {
                Some("beat") => {
                    writeln!(stream, "{{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{{}}}}")
                        .expect("reply beat");
                }
                Some("challenge") => {
                    let name = req["params"]["call"].as_str().expect("call name");
                    let ch = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"challenge": mock_challenge(name)},
                    });
                    writeln!(stream, "{ch}").expect("reply challenge");
                }
                Some("call") => {
                    writeln!(stream, "{bounded_reply}").expect("reply sign_this_first");
                }
                Some("acts_to_sign") => {
                    let frame = mock_act_hex(seat_public, (handed + 1) as u64);
                    let acts = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"acts_raw": [frame]},
                    });
                    writeln!(stream, "{acts}").expect("reply acts_to_sign");
                }
                Some("hand_signed_acts") => {
                    let raw = req["params"]["acts_raw"][0]
                        .as_str()
                        .expect("signed act hex");
                    let bytes = core_base::hex::decode_vec_any_case(raw).expect("decode hex");
                    let signed_act: SignedAct =
                        postcard::from_bytes(&bytes).expect("decode signed act");
                    assert_eq!(signed_act.body.signer, seat_public);
                    assert!(signed_act.verify(), "handed act signature must verify");
                    handed += 1;
                    writeln!(stream, "{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{}}}}")
                        .expect("reply hand_signed_acts");
                    if handed == 9 {
                        return handed;
                    }
                }
                other => panic!("unexpected method in bounded test: {other:?}"),
            }
        }
    });

    let bounded_params = r#"{"verb":"setting.set","args":null,"call":"bounded-rounds-check"}"#;
    let err = call_from_folder(&bounded_door, &seat_folder, bounded_params)
        .expect_err("must stop after bounded signing rounds");
    let handed = bounded_server.join().expect("bounded server joined");
    assert_eq!(handed, 9);
    assert_eq!(err.kind(), ErrorKind::Other, "{err}");
}
