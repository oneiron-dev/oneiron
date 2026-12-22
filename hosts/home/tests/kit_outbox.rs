//! The outbox kit's preflight (row kit-owner-outbox-preflight): `python3 -I
//! tools/house/kit/outbox.py preflight`, launched the way the host launches a kit, against a live
//! `oneiron run` whose agent stores the pins. Its environment is ONEIRON_PROGRAM, ONEIRON_DOOR,
//! ONEIRON_AS, ONEIRON_KIT_PROFILE and ONEIRON_CONTROL_FD alone; the scanner and the control peer
//! are this test, each on a descriptor the kit inherits. One mixed fixture of clean and tainted
//! files (a tall photo, archives with comments, a locked entry and a broken one, Office XML with a
//! word split across text runs, nested XML, a text in UTF-16, a symlink, a socket, an empty and a
//! mislabelled file) goes through every way a run ends: a turn that is no success, a scanner that
//! is missing, ends or answers a stale revision, a dry plan, an exhausted batch and a changed
//! limit, a name outside the root, a control peer that stops, moves on or closes, a launch without
//! the lead's key folder, the direct sends, and the whole batch with a file swapped and the root
//! repointed after the scan. No reply, reason, name, pin or stored row echoes the hit; nothing is
//! written before the scan is through and the peer released it; each pin reads back at its exact
//! version after its artifact and its file changed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::BlobHash;
use host_home as _;
use pack_artifacts::forms::{BytesRead, FileSeen, ListAsked, ReadAsked, Upload, Uploaded};
use proofs_host::{Machine, holds};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// What the scanner hits: no reply, reason, name, pin or stored row may hold it.
const HIT: &[u8] = b"PLUM-7731";
/// Separate scanner hit token used inside a posted talk turn (so `HIT` itself never enters the
/// vault's talk table, keeping `a_stored_row_holds(HIT) == false` airtight).
const TURN_HIT: &[u8] = b"TURN-TAINT-99";
const POLICY: &str = "policy-7";
const SOURCE: &str = "answer-41";
/// The descriptors the kit inherits: the scanner (named by the profile) and the control peer.
const SCANNER_FD: i32 = 7;
const CONTROL_FD: i32 = 9;
/// The control peer's answers: the frame's revision (other spacing, other key order) and a revision
/// moved on.
const RELEASE: &str = r#"{ "edit" : 3, "answer" : 41 }"#;
const MOVED: &str = r#"{"answer": 41, "edit": 4}"#;
const WAIT: Duration = Duration::from_secs(60);
const SWAPPED: &str = "s-swap.txt";
const SCANNED: &[u8] = b"swap: the bytes that were scanned\n";
const REPLACED: &[u8] = b"REPLACED after the scan: never scanned\n";
const NOTES: &[u8] = b"Water the beds at dawn.\n";
/// A text in UTF-16 (with its byte order mark): the hit in it stands whole in no run of the file's
/// own bytes, only in its text.
const WIDE: &str = "Notes: PLUM-7731\n";
/// What each run that sees the whole root says about its held and refused files.
const REST: &str = "held:8:refused:7";

/// Puts the test's two sockets at the descriptors the kit is told of (`-`: none there), then
/// becomes the kit itself, `python3 -I tools/house/kit/outbox.py preflight`, with the five
/// variables of its launch and no other.
const LAUNCH: &str = r#"
import os, socket, sys
for path, want in ((sys.argv[1], int(sys.argv[2])), (sys.argv[3], int(sys.argv[4]))):
    if path != "-":
        peer = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        peer.connect(path)
        fd = peer.detach()
        if fd != want:
            os.dup2(fd, want)
            os.close(fd)
        os.set_inheritable(want, True)
launch = dict(os.environ)
os.execve(sys.executable, [sys.executable, "-I", "tools/house/kit/outbox.py", "preflight"], launch)
"#;

/// The linked program, by its absolute path: the one `done.sh` built (`M1_PROGRAM`), else cargo's.
fn program() -> PathBuf {
    let built = std::env::var_os("M1_PROGRAM").unwrap_or(env!("CARGO_BIN_EXE_oneiron").into());
    std::fs::canonicalize(built).expect("the linked program")
}

fn python() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|folder| folder.join("python3"))
        .find(|python| python.is_file())
        .expect("python3 on PATH")
}

fn path(at: &Path) -> &str {
    at.to_str().expect("a path in UTF-8")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn said(output: &Output) -> String {
    let short = |bytes: &[u8]| text(bytes).chars().take(2000).collect::<String>();
    let (out, err) = (short(&output.stdout), short(&output.stderr));
    format!("exit {:?}: {out} {err}", output.status.code())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The program run to its end at the door `door`; no key folder or session of the test's own is
/// lent to it.
fn oneiron(door: &Path, args: &[&str]) -> Output {
    Command::new(program())
        .args(args)
        .env("ONEIRON_DOOR", door)
        .env_remove("ONEIRON_AS")
        .env_remove("ONEIRON_SESSION")
        .stdin(Stdio::null())
        .output()
        .expect("the program runs")
}

fn oneiron_as(door: &Path, key_dir: &Path, args: &[&str], stdin_data: &[u8]) -> Output {
    let mut child = Command::new(program())
        .arg("--as")
        .arg(key_dir)
        .args(args)
        .env("ONEIRON_DOOR", door)
        .env_remove("ONEIRON_SESSION")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin_data)
        .expect("write stdin");
    child.wait_with_output().expect("the program ends")
}

fn valid_reason(reason: &str) -> bool {
    (1..=100).contains(&reason.len())
        && reason
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

fn done(output: &Output, what: &str) -> Value {
    assert!(output.status.success(), "{what}: {}", said(output));
    let answer: Value = serde_json::from_slice(&output.stdout).expect("the answer is JSON");
    assert_eq!(answer["answer"], "done", "{what}: {}", said(output));
    answer
}

/// A vault served by `oneiron run` with the seats' side of its door, the packs `artifacts` and
/// `talk` installed, a real room at `place`, a distinct `transfer_place`, an enrolled lead agent
/// (`ONEIRON_AS`) and a second room member, and a posted complete answer turn.
struct Vault {
    machine: Machine,
    host: Option<Child>,
    id: String,
    place: Value,
    transfer_place: Value,
    room: String,
    lead_id: String,
    agent: PathBuf,
    other_id: String,
    other_agent: PathBuf,
    head: std::cell::RefCell<Option<String>>,
    turn: String,
    digest: String,
}

impl Vault {
    fn new() -> Vault {
        let machine = Machine::new();
        let door = machine.keys().join("door");
        let (data, keys) = (machine.data(), machine.keys());
        let make = ["make", path(&data), path(&keys), "--first-person", "Ann"];
        let made = oneiron(&door, &make);
        assert!(made.status.success(), "make: {}", said(&made));
        // `made vault <id> on machine <id>, commit N`
        let printed = text(&made.stdout);
        let after = |word: &str| {
            let mut words = printed.split_whitespace().skip_while(|each| *each != word);
            let id = words.nth(1).expect("an id in what make printed");
            id.trim_end_matches(',').to_string()
        };
        let (id, machine_id) = (after("vault"), after("machine"));
        let log = |name: &str| std::fs::File::create(machine.folder().join(name)).expect("a log");
        let host = Command::new(program())
            .args(["run", path(&data), path(&keys), "--seats"])
            .arg(machine.folder().join("seats"))
            .stdout(log("host.out"))
            .stderr(log("host.err"))
            .spawn()
            .expect("the host starts");
        let mut vault = Vault {
            machine,
            host: Some(host),
            id,
            place: Value::Null,
            transfer_place: Value::Null,
            room: String::new(),
            lead_id: String::new(),
            agent: PathBuf::new(),
            other_id: String::new(),
            other_agent: PathBuf::new(),
            head: std::cell::RefCell::new(None),
            turn: String::new(),
            digest: String::new(),
        };
        vault.wait_for_the_doors();
        vault.owners(&["install", "artifacts"], "install artifacts");
        vault.owners(&["install", "talk"], "install talk");
        let place = oneiron(&door, &["id"]);
        assert!(place.status.success(), "id: {}", said(&place));
        vault.place = serde_json::from_slice(&place.stdout).expect("the place is JSON");
        let transfer = oneiron(&door, &["id"]);
        assert!(
            transfer.status.success(),
            "transfer id: {}",
            said(&transfer)
        );
        vault.transfer_place =
            serde_json::from_slice(&transfer.stdout).expect("the transfer_place is JSON");
        assert_ne!(vault.place, vault.transfer_place);
        let place_str = vault.place.to_string();
        let made_room = vault.owners(
            &["call", "scope.make_room", "--place", &place_str, "null"],
            "make room",
        );
        vault.room = made_room["output"]
            .as_str()
            .expect("the room id")
            .to_string();
        let (lead_id, agent) = vault.let_in_an_agent(&machine_id, "lead", "agent-key");
        let (other_id, other_agent) = vault.let_in_an_agent(&machine_id, "other", "other-key");
        vault.lead_id = lead_id;
        vault.agent = agent;
        vault.other_id = other_id;
        vault.other_agent = other_agent;
        let (turn, digest) = vault.post_turn(
            &vault.agent,
            &["Garden summary: ", "files ready."],
            "Complete",
        );
        vault.turn = turn;
        vault.digest = digest;
        vault
    }

    fn door(&self) -> PathBuf {
        self.machine.keys().join("door")
    }

    fn seats(&self) -> PathBuf {
        self.machine.folder().join("seats")
    }

    fn wait_for_the_doors(&mut self) {
        let start = Instant::now();
        while UnixStream::connect(self.door()).is_err()
            || UnixStream::connect(self.seats()).is_err()
        {
            let host = self.host.as_mut().expect("the host runs");
            let ended = host.try_wait().expect("the host's state");
            assert!(ended.is_none(), "the host ended early: {ended:?}");
            assert!(start.elapsed() < WAIT, "the doors answer in time");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// An act of the Owner's at his side of the door: its answer, done.
    fn owners(&self, args: &[&str], what: &str) -> Value {
        done(&oneiron(&self.door(), args), what)
    }

    /// The Owner lets an agent in (invited, accepted, role member, its machine named, its own key
    /// enrolled with his one confirm where the enrolment is held, added to the room): its id and
    /// key folder.
    fn let_in_an_agent(&self, machine: &str, label: &str, folder_name: &str) -> (String, PathBuf) {
        let invite = json!({"kind": "Agent", "label": label, "lasts": 86_400_000, "by_link": false,
            "asks_account": false});
        let invited = self.owners(&["call", "people.invite", &invite.to_string()], "invite");
        let person = invited["output"]["person"]
            .as_str()
            .expect("the person")
            .to_string();
        let accept = json!({"invitation": invited["output"]["invitation"]});
        self.owners(&["call", "people.accept", &accept.to_string()], "accept");
        let role =
            json!({"holder": {"kind": "Person", "id": person}, "role": "member", "reach": "Vault"});
        self.owners(&["call", "grant.give_role", &role.to_string()], "role");
        let named = json!({"agent": person, "machine": machine, "moved_from": null});
        self.owners(&["call", "machine.name_agent", &named.to_string()], "name");
        let folder = self.machine.folder().join(folder_name);
        let made = oneiron(
            &self.door(),
            &["key", "new", path(&folder), "--person", &person],
        );
        assert!(made.status.success(), "key new: {}", said(&made));
        let made: Value = serde_json::from_slice(&made.stdout).expect("key new answers JSON");
        let raw = made["args_raw"]
            .as_str()
            .expect("the enrolment")
            .to_string();
        let call_name = format!("enrol-{label}");
        let enrol = [
            "call",
            "people.enrol_key",
            "--call",
            &call_name,
            "--args-raw",
            &raw,
        ];
        let enrolled: Value =
            serde_json::from_slice(&oneiron(&self.door(), &enrol).stdout).expect("JSON");
        if enrolled["answer"] == "held" {
            self.confirm(&enrolled);
            let start = Instant::now();
            while serde_json::from_slice::<Value>(&oneiron(&self.door(), &enrol).stdout)
                .expect("JSON")["answer"]
                != "done"
            {
                assert!(
                    start.elapsed() < WAIT,
                    "the confirmed enrolment is done in time"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
        } else {
            assert_eq!(enrolled["answer"], "done", "enrol: {enrolled}");
        }
        let place_str = self.place.to_string();
        let add = json!({"room": self.room, "who": person, "history": "Full", "role": null});
        self.owners(
            &[
                "call",
                "scope.add_to_room",
                "--place",
                &place_str,
                &add.to_string(),
            ],
            "add to room",
        );
        (person, folder)
    }

    /// Posts a real turn in `self.room` at `self.place` as `author_key`, returning `(turn_id,
    /// sha256_hex_of_joined_parts)`.
    fn post_turn(&self, author_key: &Path, parts: &[&str], end: &str) -> (String, String) {
        let place_str = self.place.to_string();
        let part_vals: Vec<Value> = parts
            .iter()
            .map(|text| json!({"text": text, "quote": null}))
            .collect();
        let head = self.head.borrow().clone();
        let post = json!({
            "placing": {
                "room": self.room,
                "thread": null,
                "head": head,
                "answers": null,
                "addressed": [],
                "once_for": null,
                "continues": null,
                "regenerates": null,
                "started_session": null
            },
            "parts": part_vals,
            "end": end,
            "level": null
        });
        let reply = done(
            &oneiron_as(
                &self.seats(),
                author_key,
                &[
                    "call",
                    "talk.turn.post",
                    "--place",
                    &place_str,
                    "--args-stdin",
                ],
                post.to_string().as_bytes(),
            ),
            "talk.turn.post",
        );
        let turn_id = reply["output"]["turn"]
            .as_str()
            .expect("posted turn id")
            .to_string();
        *self.head.borrow_mut() = Some(turn_id.clone());
        let joined: String = parts.concat();
        let digest = sha256(&python(), joined.as_bytes());
        (turn_id, digest)
    }

    /// The Owner's one confirm of a held act: the one ask its receipt opened, answered yes.
    fn confirm(&self, held: &Value) {
        let changed = held["receipt"]["changed"]
            .as_array()
            .expect("the rows changed");
        let asks: Vec<String> = changed
            .iter()
            .filter(|row| row["table"] == "checkin.ask")
            .map(|row| {
                let key = row["key"].as_array().expect("a key's bytes");
                let key: Vec<u8> = key
                    .iter()
                    .map(|b| b.as_u64().expect("a byte") as u8)
                    .collect();
                hex(&key)
            })
            .collect();
        assert_eq!(asks.len(), 1, "the held act opened one ask: {held}");
        let open = self.owners(&["call", "checkin.open_asks", "null"], "open asks");
        let open = open["output"].as_array().expect("the open asks");
        let ask = open
            .iter()
            .find(|ask| ask["ask"] == asks[0].as_str())
            .expect("the ask is open");
        let yes = json!({"ask": asks[0], "reply": "ApproveOnce", "proof": "ConfirmByHand",
            "effect": ask["effect"]});
        self.owners(&["call", "checkin.answer", &yes.to_string()], "confirm");
    }

    /// A verb the Owner calls at `place`: its typed output.
    fn call_at<T: DeserializeOwned>(&self, place: &Value, verb: &str, args: &impl Serialize) -> T {
        let args = serde_json::to_string(args).expect("arguments as JSON");
        let place = place.to_string();
        let mut answer = self.owners(&["call", verb, "--place", &place, &args], verb);
        serde_json::from_value(answer["output"].take()).expect("a typed output")
    }

    /// A verb the Owner calls at the transfer place: its typed output.
    fn call<T: DeserializeOwned>(&self, verb: &str, args: &impl Serialize) -> T {
        self.call_at(&self.transfer_place, verb, args)
    }

    /// Every artifact at `place`.
    fn files_at(&self, place: &Value) -> Vec<FileSeen> {
        self.call_at(
            place,
            "artifacts.list",
            &ListAsked {
                after: None,
                count: 200,
            },
        )
    }

    /// Every artifact at the transfer place: what a run that writes nothing leaves as it was.
    fn files(&self) -> Vec<FileSeen> {
        self.files_at(&self.transfer_place)
    }

    /// The pinned version itself at `place`, whatever the artifact's head is now.
    fn read_at(&self, place: &Value, pin: &Pin) -> BytesRead {
        let asked = ReadAsked {
            artifact: pack_artifacts::file_key(pin.id()),
            version: Some(pin.version),
            from: 0,
            len: None,
        };
        let read: BytesRead = self.call_at(place, "artifacts.read", &asked);
        assert_eq!(
            (read.version, read.total),
            (pin.version, pin.bytes),
            "{pin:?}"
        );
        assert_eq!(read.bytes.len() as u64, pin.bytes, "{pin:?}");
        assert_eq!(read.hash, pin.hash, "the pin names the version's hash");
        assert_eq!(
            BlobHash::of(&read.bytes),
            pin.hash,
            "the hash is of these bytes"
        );
        read
    }

    /// The pinned version itself at the transfer place.
    fn read(&self, pin: &Pin) -> BytesRead {
        self.read_at(&self.transfer_place, pin)
    }

    /// A new version of a pinned artifact, by the Owner: the mutation a pin must outlive.
    fn change(&self, pin: &Pin, bytes: &[u8]) -> Uploaded {
        let upload = Upload {
            file: Some(pin.id()),
            name: "changed".into(),
            media_type: "text/plain".into(),
            bytes: bytes.to_vec(),
            fork_from: None,
            made_from: None,
        };
        self.call("artifacts.upload", &upload)
    }

    fn stop(mut self) -> Machine {
        let stopping = oneiron(&self.door(), &["stop"]);
        assert!(stopping.status.success(), "stop: {}", said(&stopping));
        let stopping: Value = serde_json::from_slice(&stopping.stdout).expect("stop answers JSON");
        assert_eq!(stopping["stopping"], true, "stop: {stopping}");
        let mut host = self.host.take().expect("the host runs");
        let start = Instant::now();
        loop {
            if let Some(status) = host.try_wait().expect("the host's state") {
                assert!(status.success(), "the host exited with {status}");
                break;
            }
            assert!(start.elapsed() < WAIT, "the host exits in time");
            std::thread::sleep(Duration::from_millis(20));
        }
        // Out of a value that is dropped, the machine is taken by a swap.
        std::mem::replace(&mut self.machine, Machine::new())
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

/// A pin as the kit writes it, as `artifacts.upload` answered: the artifact (the stored file's id),
/// the version, the hash of its whole bytes and their count, each in the program's own form.
#[derive(Debug)]
struct Pin {
    artifact: Id,
    version: u64,
    hash: BlobHash,
    bytes: u64,
}

impl Pin {
    fn of(value: &Value) -> Pin {
        let pin = Pin {
            artifact: serde_json::from_value(value["artifact"].clone()).expect("a file's id"),
            version: value["version"].as_u64().expect("a version"),
            hash: serde_json::from_value(value["hash"].clone()).expect("a hash"),
            bytes: value["bytes"].as_u64().expect("a count of bytes"),
        };
        assert!(pin.version >= 1, "{value}");
        let written = (json!(pin.artifact), json!(pin.hash));
        assert_eq!(
            written,
            (value["artifact"].clone(), value["hash"].clone()),
            "as the program writes them"
        );
        pin
    }

    fn id(&self) -> Id {
        self.artifact
    }
}

// -------------------------------------------------------------------------------------------------
// The fixture: bytes made here, in the forms the kit reads
// -------------------------------------------------------------------------------------------------

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// The text in UTF-16, little-endian, after its byte order mark.
fn utf16(text: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    out
}

/// Each number little-endian, in as many bytes as its pair says.
fn le(out: &mut Vec<u8>, numbers: &[(usize, u32)]) {
    for &(width, number) in numbers {
        out.extend_from_slice(&number.to_le_bytes()[..width]);
    }
}

/// A member of an archive, stored; `locked` marks it encrypted.
struct Member<'a> {
    name: &'a str,
    data: &'a [u8],
    comment: &'a [u8],
    locked: bool,
}

fn member<'a>(name: &'a str, data: &'a [u8], comment: &'a [u8]) -> Member<'a> {
    Member {
        name,
        data,
        comment,
        locked: false,
    }
}

fn zip(members: &[Member<'_>], comment: &[u8]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for each in members {
        let (offset, flags, crc) = (out.len() as u32, u32::from(each.locked), crc32(each.data));
        let (size, name) = (each.data.len() as u32, each.name.len() as u32);
        let common = [
            (2, flags),
            (2, 0),
            (2, 0),
            (2, 0x21),
            (4, crc),
            (4, size),
            (4, size),
            (2, name),
        ];
        le(&mut out, &[(4, 0x0403_4b50), (2, 20)]);
        le(&mut out, &common);
        le(&mut out, &[(2, 0)]);
        out.extend_from_slice(each.name.as_bytes());
        out.extend_from_slice(each.data);
        le(&mut central, &[(4, 0x0201_4b50), (2, 20), (2, 20)]);
        le(&mut central, &common);
        let rest = [
            (2, 0),
            (2, each.comment.len() as u32),
            (2, 0),
            (2, 0),
            (4, 0),
            (4, offset),
        ];
        le(&mut central, &rest);
        central.extend_from_slice(each.name.as_bytes());
        central.extend_from_slice(each.comment);
    }
    let (start, count) = (out.len() as u32, members.len() as u32);
    out.extend_from_slice(&central);
    let end = [(4, 0x0605_4b50), (2, 0), (2, 0), (2, count), (2, count)];
    le(&mut out, &end);
    le(
        &mut out,
        &[
            (4, central.len() as u32),
            (4, start),
            (2, comment.len() as u32),
        ],
    );
    out.extend_from_slice(comment);
    out
}

/// A Word document whose one paragraph is these text runs, each in a tag of its own.
fn office(runs: &[&str]) -> Vec<u8> {
    let types = concat!(
        r#"<?xml version="1.0"?><Types>"#,
        r#"<Default Extension="xml" ContentType="application/xml"/></Types>"#
    )
    .as_bytes();
    let runs: String = runs
        .iter()
        .map(|run| format!(r#"<w:r><w:t xml:space="preserve">{run}</w:t></w:r>"#))
        .collect();
    let document = format!(
        r#"<?xml version="1.0"?><w:document><w:body><w:p>{runs}</w:p></w:body></w:document>"#
    );
    let members = [
        member("[Content_Types].xml", types, b""),
        member("word/document.xml", document.as_bytes(), b""),
    ];
    zip(&members, b"")
}

fn png_chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out.extend_from_slice(&crc32(&[&kind[..], body].concat()).to_be_bytes());
    out
}

/// A zlib stream of stored blocks.
fn zlib(bytes: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut out = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = bytes.chunks(65_535).collect();
    for (at, block) in blocks.iter().enumerate() {
        out.push(u8::from(at + 1 == blocks.len()));
        let length = block.len() as u16;
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&(!length).to_le_bytes());
        out.extend_from_slice(block);
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

/// An RGB photo at depth 8 of these rows, every row under the Sub filter (so no row's own bytes
/// stand in the file).
fn png(width: u32, rows: &[Vec<u8>]) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in rows {
        raw.push(1);
        let left = |at: usize| if at >= 3 { row[at - 3] } else { 0 };
        raw.extend(
            row.iter()
                .enumerate()
                .map(|(at, byte)| byte.wrapping_sub(left(at))),
        );
    }
    let mut header = width.to_be_bytes().to_vec();
    header.extend_from_slice(&(rows.len() as u32).to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let parts = [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        png_chunk(b"IHDR", &header),
        png_chunk(b"IDAT", &zlib(&raw)),
        png_chunk(b"IEND", &[]),
    ];
    parts.concat()
}

fn rows(width: usize, height: usize, seed: u8) -> Vec<Vec<u8>> {
    let byte = |x: usize, y: usize| (x * 31 + y * 17) as u8 ^ seed;
    (0..height)
        .map(|y| (0..width * 3).map(|x| byte(x, y)).collect())
        .collect()
}

/// The width, height and joined IDAT bodies of a PNG.
fn png_parts(png: &[u8]) -> (u32, u32, Vec<u8>) {
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "a PNG");
    let be = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().expect("four bytes"));
    let (mut at, mut size, mut idat) = (8, (0, 0), Vec::new());
    while at + 12 <= png.len() {
        let length = be(at) as usize;
        match &png[at + 4..at + 8] {
            b"IHDR" => size = (be(at + 8), be(at + 12)),
            b"IDAT" => idat.extend_from_slice(&png[at + 8..at + 8 + length]),
            _ => {}
        }
        at += 12 + length;
    }
    (size.0, size.1, idat)
}

/// The tall photo: 3 pixels wide, 14 high; TALL (2) widths a panel, so panels of 6, 6 and 2 rows.
const TALL_WIDTH: u32 = 3;
const TALL_HEIGHT: usize = 14;

/// The outbox root: every file in name order, its caption files beside, a file outside it, and the
/// profile.
struct Outbox {
    root: PathBuf,
    moved: PathBuf,
    profile: PathBuf,
    tall: Vec<Vec<u8>>,
    names: Vec<String>,
}

impl Outbox {
    fn new(vault: &Vault) -> Outbox {
        let folder = vault.machine.folder();
        let (root, moved) = (folder.join("outbox"), folder.join("outbox-moved"));
        std::fs::create_dir(&root).expect("the root");
        let tall = rows(TALL_WIDTH as usize, TALL_HEIGHT, 0x5a);
        let nested =
            b"<doc><note>&lt;w:t&gt;PLU&lt;/w:t&gt;&lt;w:t&gt;M-7731&lt;/w:t&gt;</note></doc>\n";
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("PLUM-7731.txt", b"a plain list of bulbs\n".to_vec()),
            ("a-chart.png", png(4, &rows(4, 4, 0x11))),
            (
                "a-chart.png.caption",
                b"Monthly chart\nnot sent: PLUM-7731\n".to_vec(),
            ),
            ("b-notes.txt", NOTES.to_vec()),
            ("c-tall.png", png(TALL_WIDTH, &tall)),
            ("c-tall.png.caption", b"Tall receipt\n".to_vec()),
            ("d-memo.docx", office(&["Quarter", "ly memo"])),
            (
                "e-bundle.zip",
                zip(
                    &[member("seeds.txt", b"tomato", b"from the shed")],
                    b"spring",
                ),
            ),
            ("f-photo.png", png(2, &rows(2, 2, 0x22))),
            ("f-photo.png.caption", b"PLUM-7731 at the gate\n".to_vec()),
            (
                "g-plan.txt",
                b"The plan: PLUM-7731 opens the gate.\n".to_vec(),
            ),
            ("h-split.docx", office(&["PLU", "M-77", "31"])),
            (
                "i-comments.zip",
                zip(
                    &[member("rakes.txt", b"two", b"")],
                    b"archive note: PLUM-7731",
                ),
            ),
            (
                "j-member.zip",
                zip(
                    &[member("hoes.txt", b"three", b"member note: PLUM-7731")],
                    b"",
                ),
            ),
            (
                "k-locked.zip",
                zip(
                    &[Member {
                        locked: true,
                        ..member("key.txt", b"\x13\x37", b"")
                    }],
                    b"",
                ),
            ),
            ("l-nested.xml", nested.to_vec()),
            ("n-empty.txt", Vec::new()),
            ("o-fake.png", b"words, not a picture\n".to_vec()),
            ("r-broken.zip", b"PK\x03\x04 and then no archive".to_vec()),
            (SWAPPED, SCANNED.to_vec()),
            ("t-wide.txt", utf16(WIDE)),
        ];
        for (name, bytes) in &files {
            std::fs::write(root.join(name), bytes).expect("a file of the fixture");
        }
        let outside = folder.join("outside.txt");
        std::fs::write(&outside, b"outside the root\n").expect("a file outside the root");
        std::os::unix::fs::symlink(&outside, root.join("m-link.txt")).expect("a symlink");
        drop(UnixListener::bind(root.join("p-socket")).expect("a socket in the root"));
        std::fs::create_dir(root.join("q-folder")).expect("a folder in the root");
        std::fs::write(root.join("q-folder/inner.txt"), b"in a folder\n").expect("a file");
        let profile = folder.join("profile.json");
        let written = json!({"outbox_root": path(&root), "transfer_place": vault.transfer_place,
            "scanner_fd": SCANNER_FD});
        std::fs::write(&profile, written.to_string()).expect("the profile");
        let read_only = std::fs::Permissions::from_mode(0o400);
        std::fs::set_permissions(&profile, read_only).expect("a read-only profile");
        let mut names: Vec<String> = files.iter().map(|(name, _)| name.to_string()).collect();
        names.extend(["m-link.txt", "p-socket", "q-folder"].map(String::from));
        Outbox {
            root,
            moved,
            profile,
            tall,
            names,
        }
    }

    /// Every entry of the root: its kind and its bytes (a link's target), to see that a run moved
    /// nothing.
    fn listing(&self) -> BTreeMap<String, (String, Vec<u8>)> {
        let mut seen = BTreeMap::new();
        for entry in std::fs::read_dir(&self.root).expect("the root lists") {
            let entry = entry.expect("an entry");
            let kind = entry.file_type().expect("its kind");
            let bytes = if kind.is_file() {
                std::fs::read(entry.path()).expect("its bytes")
            } else if kind.is_symlink() {
                path(&std::fs::read_link(entry.path()).expect("its target")).into()
            } else {
                Vec::new()
            };
            let name = entry.file_name().into_string().expect("a name in UTF-8");
            seen.insert(name, (format!("{kind:?}"), bytes));
        }
        seen
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.root.join(name)).expect("a file of the fixture")
    }
}

// -------------------------------------------------------------------------------------------------
// The kit's run, its scanner and its control peer
// -------------------------------------------------------------------------------------------------

/// After the scan of the watched bytes, before any store: another file put at their name, then the
/// root repointed at a folder of other files.
#[derive(Clone)]
struct Swap {
    root: PathBuf,
    moved: PathBuf,
}

impl Swap {
    fn now(&self) {
        let next = self.root.join(".swap-next");
        std::fs::write(&next, REPLACED).expect("the replacement");
        std::fs::rename(&next, self.root.join(SWAPPED)).expect("the swap");
        std::fs::rename(&self.root, &self.moved).expect("the root moved away");
        std::fs::create_dir(&self.root).expect("another folder at the root");
        for name in [SWAPPED, "b-notes.txt", "a-chart.png"] {
            std::fs::write(self.root.join(name), REPLACED).expect("another file");
        }
    }
}

#[derive(Clone)]
enum Scan {
    /// No scanner at the descriptor the profile names.
    Absent,
    /// A scanner that ends its stream before it answers.
    Closes,
    /// A scanner that answers each line with this policy revision (and swaps the watched file after
    /// its scan).
    Answers(&'static str, Option<Swap>),
    /// A scanner that hits only a specific generated panel height (IHDR height == `u32`).
    HitOnPngHeight(&'static str, u32),
}

#[derive(Clone, Copy)]
enum Then {
    Stop,
    Moved,
    NoJson,
    Closes,
}

/// The control peer: the frame's revision for the first `releases` lines, then what `then` says.
#[derive(Clone, Copy)]
struct Control {
    releases: usize,
    then: Then,
}

const ALWAYS: Control = Control {
    releases: usize::MAX,
    then: Then::Stop,
};

fn base64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("no base64: {c}"),
    };
    let mut out = Vec::new();
    for quad in text.trim_end_matches('=').as_bytes().chunks(4) {
        let mut word = 0u32;
        for (at, &c) in quad.iter().enumerate() {
            word |= u32::from(value(c)) << (18 - 6 * at);
        }
        out.extend_from_slice(&word.to_be_bytes()[1..quad.len()]);
    }
    out
}

fn accepted(listener: &UnixListener) -> Option<UnixStream> {
    listener
        .set_nonblocking(true)
        .expect("a listener that does not wait");
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).ok()?;
                stream.set_read_timeout(Some(WAIT)).ok()?;
                return Some(stream);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < WAIT => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
}

/// The scanner: each line one JSON object with only `data`, answered with its verdict; every run of
/// bytes it read.
fn scanner(listener: UnixListener, scan: Scan) -> Vec<Vec<u8>> {
    let Some(stream) = accepted(&listener) else {
        return Vec::new();
    };
    let (revision, swap, hit_height) = match scan {
        Scan::Answers(rev, sw) => (rev, sw, None),
        Scan::HitOnPngHeight(rev, h) => (rev, None, Some(h)),
        _ => return Vec::new(),
    };
    let mut answers = stream.try_clone().expect("the scanner's socket");
    let mut seen = Vec::new();
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        let asked: Value = serde_json::from_str(&line).expect("a scan is asked in JSON");
        let fields = asked.as_object().expect("an object");
        assert_eq!(fields.len(), 1, "a scan says its data alone");
        let data = base64(asked["data"].as_str().expect("its data"));
        let panel_hit = hit_height.is_some_and(|want| {
            data.starts_with(b"\x89PNG\r\n\x1a\n")
                && data.len() >= 24
                && &data[12..16] == b"IHDR"
                && u32::from_be_bytes(data[20..24].try_into().unwrap()) == want
        });
        let verdict = if holds(&data, HIT) || holds(&data, TURN_HIT) || panel_hit {
            "hit"
        } else {
            "clean"
        };
        if let Some(swap) = &swap
            && data == SCANNED
        {
            swap.now();
        }
        seen.push(data);
        let answer = json!({"verdict": verdict, "revision": revision}).to_string() + "\n";
        if answers.write_all(answer.as_bytes()).is_err() {
            break;
        }
    }
    seen
}

/// The control peer: every line it read.
fn control(listener: UnixListener, control: Control) -> Vec<String> {
    let Some(stream) = accepted(&listener) else {
        return Vec::new();
    };
    let mut answers = stream.try_clone().expect("the control socket");
    let (mut lines, mut went) = (BufReader::new(stream), Vec::new());
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        went.push(line);
        let answer = match (went.len() <= control.releases, control.then) {
            (true, _) => RELEASE,
            (false, Then::Stop) => "stop",
            (false, Then::Moved) => MOVED,
            (false, Then::NoJson) => "go on",
            (false, Then::Closes) => break,
        };
        if answers.write_all(format!("{answer}\n").as_bytes()).is_err() {
            break;
        }
    }
    went
}

/// One run of the kit: its reply, what it printed, what its scanner read and what reached its
/// control peer.
#[derive(Debug)]
struct Ran {
    reply: Value,
    code: Option<i32>,
    out: String,
    err: String,
    scanned: Vec<Vec<u8>>,
    went: Vec<String>,
}

impl Ran {
    /// The reply is `{state, refs, reason}` with this state and reason, and says no hit and no
    /// file's name.
    fn ends(&self, state: &str, reason: &str, names: &[String]) -> &Ran {
        assert_eq!(self.code, Some(0), "{self:?}");
        let keys: Vec<&String> = self.reply.as_object().expect("an object").keys().collect();
        assert_eq!(keys, ["reason", "refs", "state"], "{self:?}");
        assert!(
            matches!(
                self.reply["state"].as_str(),
                Some("done" | "waiting" | "refused" | "unknown")
            ),
            "canonical kit state: {self:?}"
        );
        let got_reason = self.reply["reason"].as_str().expect("reason string");
        assert!(
            valid_reason(got_reason),
            "reason must match [A-Za-z0-9._:-]{{1,100}}: {got_reason:?}"
        );
        assert_eq!(
            (self.reply["state"].as_str(), Some(got_reason)),
            (Some(state), Some(reason))
        );
        for said in [&self.out, &self.err] {
            assert!(!holds(said.as_bytes(), HIT), "a hit echoed: {said}");
            for name in names {
                assert!(
                    !said.contains(name.as_str()),
                    "a file's name echoed: {said}"
                );
            }
        }
        for line in &self.went {
            assert_eq!(
                line,
                &format!("go {SOURCE}\n"),
                "only `go <source>` reaches the peer"
            );
        }
        if state != "done" {
            assert_eq!(self.reply["refs"], json!([]), "no delivery: {self:?}");
        }
        self
    }

    fn delivery(&self) -> Pin {
        let refs = self.reply["refs"].as_array().expect("the refs");
        assert_eq!(refs.len(), 1, "one delivery pin: {self:?}");
        let keys: Vec<&String> = refs[0].as_object().expect("a pin").keys().collect();
        assert_eq!(keys, ["artifact", "bytes", "hash", "version"]);
        Pin::of(&refs[0])
    }
}

struct Kit {
    python: PathBuf,
    tree: PathBuf,
    sockets: PathBuf,
    launch: Vec<(&'static str, String)>,
    runs: std::cell::Cell<usize>,
}

impl Kit {
    fn new(vault: &Vault, outbox: &Outbox) -> Kit {
        let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let launch = vec![
            ("ONEIRON_PROGRAM", path(&program()).to_string()),
            ("ONEIRON_DOOR", path(&vault.seats()).to_string()),
            ("ONEIRON_AS", path(&vault.agent).to_string()),
            ("ONEIRON_KIT_PROFILE", path(&outbox.profile).to_string()),
            ("ONEIRON_CONTROL_FD", CONTROL_FD.to_string()),
        ];
        let sockets = vault.machine.folder().join("sockets");
        std::fs::create_dir(&sockets).expect("a folder for the peers' sockets");
        let tree = std::fs::canonicalize(tree).expect("the tree");
        Kit {
            python: python(),
            tree,
            sockets,
            launch,
            runs: Default::default(),
        }
    }

    fn run(&self, frame: &Value, scan: Scan, peer: Control) -> Ran {
        self.run_custom(frame, scan, peer, SCANNER_FD, CONTROL_FD, &[], None)
    }

    fn run_custom(
        &self,
        frame: &Value,
        scan: Scan,
        peer: Control,
        scanner_fd: i32,
        control_fd: i32,
        extra_env: &[(&str, String)],
        profile_override: Option<&Path>,
    ) -> Ran {
        let run = self.runs.replace(self.runs.get() + 1);
        let (scan_at, control_at) = (
            self.sockets.join(format!("scan-{run}")),
            self.sockets.join(format!("control-{run}")),
        );
        let scanning = match scan {
            Scan::Absent => None,
            _ => Some(UnixListener::bind(&scan_at).expect("the scanner's socket")),
        };
        let controlling = UnixListener::bind(&control_at).expect("the control socket");
        let scan_arg = if scanning.is_some() {
            path(&scan_at)
        } else {
            "-"
        };
        let mut env_pairs: BTreeMap<String, String> = self
            .launch
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect();
        env_pairs.insert("ONEIRON_CONTROL_FD".into(), control_fd.to_string());
        if let Some(p) = profile_override {
            env_pairs.insert("ONEIRON_KIT_PROFILE".into(), path(p).to_string());
        }
        for (k, v) in extra_env {
            env_pairs.insert((*k).to_string(), v.clone());
        }
        let mut child = Command::new(&self.python)
            .args(["-I", "-c", LAUNCH, scan_arg, &scanner_fd.to_string()])
            .args([path(&control_at), &control_fd.to_string()])
            .current_dir(&self.tree)
            .env_clear()
            .envs(env_pairs)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the kit starts");
        let scanned = scanning.map(|listener| std::thread::spawn(move || scanner(listener, scan)));
        let went = std::thread::spawn(move || control(controlling, peer));
        let mut stdin = child.stdin.take().expect("the kit's standard input");
        stdin
            .write_all(frame.to_string().as_bytes())
            .expect("the frame");
        drop(stdin);
        let output = child.wait_with_output().expect("the kit ends");
        let scanned = scanned
            .map(|peer| peer.join().expect("the scanner"))
            .unwrap_or_default();
        let went = went.join().expect("the control peer");
        let (out, err) = (text(&output.stdout), text(&output.stderr));
        let reply = serde_json::from_str(&out).unwrap_or(Value::Null);
        assert_eq!(out.lines().count(), 1, "one reply line: {out} {err}");
        assert_eq!(
            output.status.code(),
            Some(0),
            "preflight exits 0: {out} {err}"
        );
        let reason_str = reply["reason"]
            .as_str()
            .unwrap_or_else(|| panic!("reason string in {out}"));
        assert!(
            valid_reason(reason_str),
            "reason must match [A-Za-z0-9._:-]{{1,100}}: {reason_str:?}"
        );
        if reply["state"] != "done" {
            assert_eq!(reply["refs"], json!([]), "non-done has empty refs: {out}");
        }
        Ran {
            reply,
            code: output.status.code(),
            out,
            err,
            scanned,
            went,
        }
    }
}

fn frame(vault: &Vault, status: &str, mode: Value, items: u64) -> Value {
    json!({
        "vault": vault.id,
        "place": vault.place,
        "room": vault.room,
        "lead": vault.lead_id,
        "phase": "after",
        "source": SOURCE,
        "revision": {"answer": 41, "edit": 3},
        "settings": {"phone": {"policy_revision": POLICY, "outbox_items": items}},
        "input": {
            "binding": {"phone": "ann-phone"},
            "turn": vault.turn,
            "request": "request-17",
            "digest": vault.digest,
            "mode": mode,
            "status": status,
        },
    })
}

fn scan() -> Scan {
    Scan::Answers(POLICY, None)
}

/// What one line of Python (`-I -c`) writes for these bytes on its standard input.
fn python_on(python: &Path, code: &str, data: &[u8]) -> Vec<u8> {
    let mut child = Command::new(python)
        .args(["-I", "-c", code])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 starts");
    let mut stdin = child.stdin.take().expect("its input");
    stdin.write_all(data).expect("the bytes");
    drop(stdin);
    let output = child.wait_with_output().expect("python3 ends");
    assert!(output.status.success(), "python3: {}", said(&output));
    output.stdout
}

/// Python's zlib, as an inflater of the test's own: the rows of a panel.
fn inflated(python: &Path, data: &[u8]) -> Vec<u8> {
    let read =
        "import sys, zlib; sys.stdout.buffer.write(zlib.decompress(sys.stdin.buffer.read()))";
    python_on(python, read, data)
}

/// Python's hashlib, as a digest of the test's own: the SHA-256 of the bytes, in hex.
fn sha256(python: &Path, data: &[u8]) -> String {
    let digest = concat!(
        "import hashlib, sys; ",
        "sys.stdout.write(hashlib.sha256(sys.stdin.buffer.read()).hexdigest())"
    );
    text(&python_on(python, digest, data))
}

/// The fields of every entry of a delivery: the pin, then kind, caption, panel and the policy
/// revision; no other (no name of a file, no word of a hit).
const ENTRY: [&str; 8] = [
    "artifact",
    "bytes",
    "caption",
    "hash",
    "kind",
    "panel",
    "policy_revision",
    "version",
];

/// One entry of a delivery, against what it should say (the name its artifact is stored under, its
/// kind, caption and panel); its pin read back at its exact version: its bytes.
fn entry(vault: &Vault, ran: &Ran, got: &Value, want: (&str, &str, &str, Option<u64>)) -> Vec<u8> {
    let (stored, kind, caption, panel) = want;
    let keys: Vec<&String> = got.as_object().expect("an entry").keys().collect();
    assert_eq!(keys, ENTRY, "{got}");
    let shown = (&got["kind"], &got["caption"], &got["policy_revision"]);
    assert_eq!(shown, (&json!(kind), &json!(caption), &json!(POLICY)));
    let index = got["panel"]["index"].as_u64();
    assert_eq!(index, panel, "{got}");
    let read = vault.read(&Pin::of(got));
    assert_eq!(
        read.name, stored,
        "the name the pinned version is stored under"
    );
    assert!(
        ran.scanned.contains(&read.bytes),
        "a pin holds the very bytes scanned: {got}"
    );
    assert!(
        ran.scanned.contains(&read.name.clone().into_bytes()),
        "the name it is stored under was scanned: {got}"
    );
    assert!(
        !holds(&read.bytes, HIT) && !holds(&read.bytes, REPLACED),
        "{got}"
    );
    read.bytes
}

/// The three panels of the tall photo, top-down: each a PNG of its own rows, exactly.
fn panels(kit: &Kit, outbox: &Outbox, files: &[Value], pinned: &[Vec<u8>]) {
    let mut top = 0;
    for (got, bytes) in files.iter().zip(pinned) {
        let (width, height, idat) = png_parts(bytes);
        let want =
            json!({"index": got["panel"]["index"], "count": 3, "top": top, "height": height});
        assert_eq!(got["panel"], want, "panels go top-down");
        assert_eq!((width, height), (TALL_WIDTH, [6, 6, 2][top as usize / 6]));
        let raw = inflated(&kit.python, &idat);
        let stride = TALL_WIDTH as usize * 3 + 1;
        for (at, row) in raw.chunks(stride).enumerate() {
            assert_eq!(row[0], 0, "a panel's rows are unfiltered");
            assert_eq!(
                &row[1..],
                &outbox.tall[top as usize + at][..],
                "panel row {at}"
            );
        }
        top += u64::from(height);
    }
    assert_eq!(top, TALL_HEIGHT as u64, "the panels hold every row");
}

#[test]
fn kit_piece() {
    let vault = Vault::new();
    let outbox = Outbox::new(&vault);
    let kit = Kit::new(&vault, &outbox);
    let names = &outbox.names;
    let before = outbox.listing();
    let batch = |items| frame(&vault, "success", json!("automatic"), items);
    // Nothing written: transfer_place holds what it held, frame.place holds 0 artifacts, and the
    // root is as it was.
    let unchanged = |stored: usize| {
        assert_eq!(vault.files().len(), stored, "nothing stored at transfer");
        assert_eq!(
            vault.files_at(&vault.place).len(),
            0,
            "zero artifacts at frame.place"
        );
        assert_eq!(outbox.listing(), before, "nothing in the root moved");
    };
    unchanged(0);

    // A turn that is no completed success emits no plan: nothing read, scanned or released.
    for status in ["failed", "stopped", "incomplete"] {
        let ran = kit.run(
            &frame(&vault, status, json!("automatic"), 10),
            scan(),
            ALWAYS,
        );
        ran.ends("refused", "turn.not_success", names);
        assert!(ran.scanned.is_empty() && ran.went.is_empty(), "{ran:?}");
    }
    unchanged(0);

    // Phase "before" emits no plan.
    let mut before_phase = batch(10);
    before_phase["phase"] = json!("before");
    let ran = kit.run(&before_phase, scan(), ALWAYS);
    ran.ends("refused", "phase.before", names);
    assert!(ran.scanned.is_empty() && ran.went.is_empty(), "{ran:?}");
    unchanged(0);

    // No delivery until matched to the addressed clean Complete turn of frame.lead in frame.room:
    // 1) Incomplete turn in talk.read.room -> refused with zero writes.
    let (inc_turn, inc_digest) = vault.post_turn(&vault.agent, &["Half done..."], "Incomplete");
    let mut f_inc = batch(10);
    f_inc["input"]["turn"] = json!(inc_turn);
    f_inc["input"]["digest"] = json!(inc_digest);
    let ran = kit.run(&f_inc, scan(), ALWAYS);
    ran.ends("refused", "turn.incomplete", names);
    assert!(ran.scanned.is_empty() && ran.went.is_empty(), "{ran:?}");

    // 2) Digest mismatch against turn's joined parts -> refused with zero writes.
    let mut f_bad_dig = batch(10);
    f_bad_dig["input"]["digest"] = json!("0".repeat(64));
    let ran = kit.run(&f_bad_dig, scan(), ALWAYS);
    ran.ends("refused", "turn.digest_mismatch", names);
    assert!(ran.scanned.is_empty() && ran.went.is_empty(), "{ran:?}");

    // 3) Missing turn id not in room -> refused with zero writes.
    let mut f_missing = batch(10);
    f_missing["input"]["turn"] = json!(format!("01{}", "a".repeat(64)));
    let ran = kit.run(&f_missing, scan(), ALWAYS);
    ran.ends("refused", "turn.not_found", names);
    assert!(ran.scanned.is_empty() && ran.went.is_empty(), "{ran:?}");

    // 4) Turn authored by someone other than frame.lead -> refused with zero writes.
    let (other_turn, other_digest) =
        vault.post_turn(&vault.other_agent, &["Not the lead."], "Complete");
    let mut f_other = batch(10);
    f_other["input"]["turn"] = json!(other_turn);
    f_other["input"]["digest"] = json!(other_digest);
    let ran = kit.run(&f_other, scan(), ALWAYS);
    ran.ends("refused", "turn.wrong_author", names);
    assert!(ran.scanned.is_empty() && ran.went.is_empty(), "{ran:?}");

    // 5) Complete turn whose text contains a scanner hit -> refused with zero writes, hit never
    //    echoed.
    let (tainted_turn, tainted_digest) =
        vault.post_turn(&vault.agent, &["Answer leaks TURN-TAINT-99"], "Complete");
    let mut f_tainted = batch(10);
    f_tainted["input"]["turn"] = json!(tainted_turn);
    f_tainted["input"]["digest"] = json!(tainted_digest);
    let ran = kit.run(&f_tainted, scan(), ALWAYS);
    ran.ends("refused", "turn.held", names);
    assert!(!holds(ran.out.as_bytes(), TURN_HIT) && !holds(ran.err.as_bytes(), TURN_HIT));
    assert!(ran.went.is_empty(), "{ran:?}");
    unchanged(0);

    // No scanner, a scanner that ends, a scanner of a stale policy revision: the plan is held,
    // nothing written.
    let held = [
        (Scan::Absent, "scanner.unavailable"),
        (Scan::Closes, "scanner.no_answer"),
        (Scan::Answers("policy-6", None), "scanner.stale_revision"),
    ];
    for (scanner, reason) in held {
        let ran = kit.run(&batch(10), scanner, ALWAYS);
        ran.ends("waiting", reason, names);
        assert!(ran.went.is_empty(), "no release asked: {ran:?}");
    }
    unchanged(0);

    // A dry plan: the whole plan, scanned, and nothing written, released or moved.
    let dry = kit.run(&frame(&vault, "success", json!("dry"), 10), scan(), ALWAYS);
    dry.ends("waiting", &format!("dry:planned:8:waiting:0:{REST}"), names);
    assert!(dry.went.is_empty(), "a dry plan asks no release");
    // Each place a hit can hide was read as a run of its own: the name, the caption's first line
    // (its second line, never sent, is never read), Office text runs joined across tags, XML nested
    // in XML, both kinds of archive comment, the whole text of a file in UTF-16. (Each pin below, a
    // panel too, holds scanned bytes.)
    let units: [&[u8]; 7] = [
        b"PLUM-7731.txt",
        b"PLUM-7731 at the gate",
        b"PLUM-7731",
        b"PLUM-7731\n",
        b"archive note: PLUM-7731",
        b"member note: PLUM-7731",
        WIDE.as_bytes(),
    ];
    for unit in units {
        assert!(
            dry.scanned.iter().any(|seen| seen == unit),
            "{:?} scanned",
            text(unit)
        );
    }
    assert!(
        !dry.scanned.iter().any(|seen| holds(seen, b"not sent")),
        "a caption's first line alone"
    );
    for hidden in ["h-split.docx", "t-wide.txt"] {
        assert!(
            !holds(&outbox.bytes(hidden), HIT),
            "{hidden}: the hit stands whole in no run of the file's own bytes"
        );
    }
    unchanged(0);

    // An exhausted batch: every eligible file waits, nothing is written.
    let exhausted = kit.run(&batch(0), scan(), ALWAYS);
    exhausted.ends("waiting", &format!("planned:0:waiting:6:{REST}"), names);
    assert!(exhausted.went.is_empty(), "{exhausted:?}");
    unchanged(0);

    // A name that is not strictly inside the root, or no photo for send-photo, is refused before a
    // byte is read.
    let refused = [
        (json!({"photo": "../outside.txt"}), "input.invalid_name"),
        (json!({"document": "/etc/hostname"}), "input.invalid_name"),
        (
            json!({"document": "q-folder/../b-notes.txt"}),
            "input.invalid_name",
        ),
        (json!({"photo": "b-notes.txt"}), "input.not_photo"),
    ];
    for (mode, reason) in refused {
        let ran = kit.run(&frame(&vault, "success", mode, 10), scan(), ALWAYS);
        ran.ends("refused", reason, names);
        assert!(ran.went.is_empty(), "{ran:?}");
    }
    unchanged(0);

    // The peer answers a moved revision, a line that is no JSON, or closes: nothing is released.
    let stopped = [
        (Then::Moved, "control.revision_moved"),
        (Then::NoJson, "control.no_json"),
        (Then::Closes, "control.closed"),
    ];
    for (then, reason) in stopped {
        let ran = kit.run(&batch(10), scan(), Control { releases: 0, then });
        ran.ends("waiting", reason, names);
        assert_eq!(ran.went.len(), 1, "one go asked: {ran:?}");
    }
    unchanged(0);

    // Without the lead's key folder a store would be carried unproved: the run is refused before
    // it asks for any release.
    let unproved = [("ONEIRON_AS", String::new())];
    let ran = kit.run_custom(
        &batch(10),
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &unproved,
        None,
    );
    ran.ends("refused", "store.missing_as", names);
    assert!(ran.went.is_empty(), "no release asked: {ran:?}");
    unchanged(0);

    // Two parts released, then `stop`: they stay private pins, and there is no delivery and no
    // done.
    let stop = kit.run(
        &batch(10),
        scan(),
        Control {
            releases: 2,
            then: Then::Stop,
        },
    );
    stop.ends("unknown", "control.stop", names);
    assert_eq!(stop.went.len(), 3, "a go before each part: {stop:?}");
    let mut stored: Vec<String> = vault.files().into_iter().map(|file| file.name).collect();
    stored.sort();
    assert_eq!(
        stored,
        ["a-chart.png", "b-notes.txt"],
        "the released parts alone"
    );
    unchanged(2);

    // A changed limit: the batch takes the files that fit in four items; the tall photo's three
    // panels do not. Also passes PATH and LANG in process env as the host does.
    let host_env = [
        ("PATH", "/usr/bin:/bin".to_string()),
        ("LANG", "C.UTF-8".to_string()),
    ];
    let four = kit.run_custom(
        &batch(4),
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &host_env,
        None,
    );
    four.ends("done", &format!("planned:2:waiting:4:{REST}"), names);
    let delivery = vault.read(&four.delivery());
    let got: Value = serde_json::from_slice(&delivery.bytes).expect("the delivery is JSON");
    let files = got["files"].as_array().expect("its files");
    assert_eq!(files.len(), 2, "{got}");
    let chart = entry(
        &vault,
        &four,
        &files[0],
        ("a-chart.png", "photo", "Monthly chart", None),
    );
    assert_eq!(chart, outbox.bytes("a-chart.png"));
    let notes = entry(
        &vault,
        &four,
        &files[1],
        ("b-notes.txt", "document", "", None),
    );
    assert_eq!(notes, NOTES);
    assert_eq!(four.went.len(), 3, "a go before each part and the delivery");
    unchanged(2 + 3);

    // Send-photo of the tall photo: its panels, top-down, the caption with the first. A direct send
    // is no automatic batch: the batch's limit of one item does not hold its three panels back.
    let photo = kit.run(
        &frame(&vault, "success", json!({"photo": "c-tall.png"}), 1),
        scan(),
        ALWAYS,
    );
    photo.ends("done", "planned:3:waiting:0:held:0:refused:0", names);
    let delivery = vault.read(&photo.delivery());
    let got: Value = serde_json::from_slice(&delivery.bytes).expect("the delivery is JSON");
    let files = got["files"].as_array().expect("its files").clone();
    let captions = ["Tall receipt", "", ""];
    let pinned: Vec<Vec<u8>> = (0..3)
        .map(|at| {
            let stored = format!("c-tall.panel-{}.png", at + 1);
            let want = (stored.as_str(), "photo", captions[at], Some(at as u64 + 1));
            entry(&vault, &photo, &files[at], want)
        })
        .collect();
    panels(&kit, &outbox, &files, &pinned);
    unchanged(5 + 4);

    // The same photo as a direct document: whole, one item.
    let document = json!({"document": "c-tall.png"});
    let whole = kit.run(&frame(&vault, "success", document, 1), scan(), ALWAYS);
    whole.ends("done", "planned:1:waiting:0:held:0:refused:0", names);
    let delivery = vault.read(&whole.delivery());
    let got: Value = serde_json::from_slice(&delivery.bytes).expect("the delivery is JSON");
    let want = ("c-tall.png", "document", "Tall receipt", None);
    let bytes = entry(&vault, &whole, &got["files"][0], want);
    assert_eq!(bytes, outbox.bytes("c-tall.png"), "the photo whole");
    unchanged(9 + 2);

    // The whole batch, the peer answering the frame's revision as JSON in its own spelling; after
    // the scan, a file is swapped and the root repointed: the pins hold the bytes scanned, never
    // the replacements.
    let swap = Swap {
        root: outbox.root.clone(),
        moved: outbox.moved.clone(),
    };
    let originals: BTreeMap<String, Vec<u8>> = before
        .iter()
        .map(|(name, (_, bytes))| (name.clone(), bytes.clone()))
        .collect();
    let all = kit.run(&batch(10), Scan::Answers(POLICY, Some(swap)), ALWAYS);
    all.ends("done", &format!("planned:8:waiting:0:{REST}"), names);
    assert_eq!(
        all.went.len(),
        9,
        "a go before each of 8 parts and the delivery"
    );
    assert_eq!(
        std::fs::read(outbox.moved.join(SWAPPED)).expect("the swapped file"),
        REPLACED
    );
    let pin = all.delivery();
    let delivery = vault.read(&pin);
    let got: Value = serde_json::from_slice(&delivery.bytes).expect("the delivery is JSON");
    let keys: Vec<&String> = got.as_object().expect("an object").keys().collect();
    assert_eq!(
        keys,
        [
            "binding", "digest", "files", "lead", "request", "room", "turn"
        ]
    );
    let asked = batch(10);
    for field in ["binding", "turn", "request", "digest"] {
        assert_eq!(
            got[field], asked["input"][field],
            "the delivery is the addressed turn's"
        );
    }
    assert_eq!(
        (&got["room"], &got["lead"]),
        (&asked["room"], &asked["lead"])
    );
    let files = got["files"].as_array().expect("its files").clone();
    // Each stored under its file's name (a panel under the name of its panel), in name order.
    let want = [
        ("a-chart.png", "photo", "Monthly chart", None),
        ("b-notes.txt", "document", "", None),
        ("c-tall.panel-1.png", "photo", "Tall receipt", Some(1)),
        ("c-tall.panel-2.png", "photo", "", Some(2)),
        ("c-tall.panel-3.png", "photo", "", Some(3)),
        ("d-memo.docx", "document", "", None),
        ("e-bundle.zip", "document", "", None),
        (SWAPPED, "document", "", None),
    ];
    assert_eq!(
        files.len(),
        want.len(),
        "the clean eligible files alone, in name order: {got}"
    );
    let mut pinned = Vec::new();
    for (got, (stored, kind, caption, panel)) in files.iter().zip(want) {
        let bytes = entry(&vault, &all, got, (stored, kind, caption, panel));
        if panel.is_none() {
            assert_eq!(bytes, originals[stored], "{stored}: the bytes scanned");
        }
        pinned.push(bytes);
    }
    panels(&kit, &outbox, &files[2..5], &pinned[2..5]);
    assert_eq!(
        pinned[7], SCANNED,
        "the swapped file's pin holds the scanned bytes"
    );

    // After the artifacts and the file changed, each pin still reads back at its exact version.
    let notes = Pin::of(&files[1]);
    let changed = vault.change(&pin, b"{\"files\":[]}");
    assert_eq!(
        (changed.version, changed.new_version),
        (pin.version + 1, true)
    );
    let changed = vault.change(&notes, b"changed after the pin\n");
    assert_eq!(changed.version, notes.version + 1);
    std::fs::write(outbox.moved.join("b-notes.txt"), b"changed on disk\n")
        .expect("the file changed");
    assert_eq!(
        vault.read(&pin).bytes,
        delivery.bytes,
        "the delivery at its version"
    );
    assert_eq!(vault.read(&notes).bytes, NOTES, "the file at its version");
    let heads: BTreeMap<String, Option<u64>> = vault
        .files()
        .into_iter()
        .map(|file| (file.file.to_hex(), file.head))
        .collect();
    assert_eq!(
        heads[&pin.id().to_hex()],
        Some(pin.version + 1),
        "the head moved on"
    );
    assert_eq!(
        heads[&notes.id().to_hex()],
        Some(notes.version + 1),
        "the head moved on"
    );
    for file in vault.files() {
        assert!(
            !holds(file.name.as_bytes(), HIT),
            "an artifact named by a hit"
        );
    }

    // No stored row holds the hit.
    let machine = vault.stop();
    assert!(
        !machine.a_stored_row_holds(HIT),
        "a stored row holds the hit"
    );
}

fn write_profile(at: &Path, root: &Path, place: &Value, scanner_fd: Value) {
    let body = json!({
        "outbox_root": path(root),
        "transfer_place": place,
        "scanner_fd": scanner_fd,
    });
    if at.exists() {
        let _ = std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::write(at, body.to_string()).expect("write profile");
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o400)).expect("ro profile");
}

fn minimal_jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08];
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&[0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9]);
    out
}

fn png_with_ztxt(width: u32, rows_data: &[Vec<u8>], keyword: &[u8], text_data: &[u8]) -> Vec<u8> {
    let base = png(width, rows_data);
    let mut zbody = keyword.to_vec();
    zbody.push(0);
    zbody.push(0);
    zbody.extend_from_slice(&zlib(text_data));
    let zchunk = png_chunk(b"zTXt", &zbody);
    let iend_at = base.len() - 12;
    [&base[..iend_at], &zchunk, &base[iend_at..]].concat()
}

fn tar_single(name: &str, body: &[u8]) -> Vec<u8> {
    let mut hdr = [0u8; 512];
    hdr[..name.len()].copy_from_slice(name.as_bytes());
    hdr[100..107].copy_from_slice(b"0000644");
    hdr[108..115].copy_from_slice(b"0000000");
    hdr[116..123].copy_from_slice(b"0000000");
    let size_oct = format!("{:011o}", body.len());
    hdr[124..135].copy_from_slice(size_oct.as_bytes());
    hdr[136..147].copy_from_slice(b"00000000000");
    hdr[148..156].copy_from_slice(b"        ");
    hdr[156] = b'0';
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    let sum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
    let cksum = format!("{sum:06o}\0 ");
    hdr[148..156].copy_from_slice(cksum.as_bytes());
    let mut out = hdr.to_vec();
    out.extend_from_slice(body);
    let pad = (512 - (body.len() % 512)) % 512;
    out.extend(std::iter::repeat_n(0u8, pad));
    out.extend(std::iter::repeat_n(0u8, 1024));
    out
}

#[test]
fn kit_wire_and_control_fd2() {
    let vault = Vault::new();
    let folder = vault.machine.folder();
    let root = folder.join("wire-outbox");
    std::fs::create_dir(&root).expect("wire root");
    std::fs::write(root.join("a-pic.png"), png(3, &rows(3, 14, 0x33))).expect("png");
    std::fs::write(
        root.join("a-pic.caption"),
        b"Stem caption\nsecond line PLUM-7731\n",
    )
    .expect("stem caption");
    std::fs::write(root.join("b-clean.txt"), b"hello clean world\n").expect("txt");
    let sub = root.join("sub");
    std::fs::create_dir(&sub).expect("sub");
    std::fs::write(sub.join("inside.txt"), b"strictly inside\n").expect("inside");

    // Distinct transfer_place from frame.place.
    let transfer_out = oneiron(&vault.door(), &["id"]);
    assert!(transfer_out.status.success());
    let transfer_place: Value = serde_json::from_slice(&transfer_out.stdout).expect("place");
    assert_ne!(transfer_place, vault.place);

    let profile = folder.join("wire-profile.json");
    write_profile(&profile, &root, &transfer_place, json!(SCANNER_FD));

    let outbox = Outbox::new(&vault);
    let kit = Kit::new(&vault, &outbox);

    // 1. Control on fd 2 (stderr), non-"after" phase, status "completed", null request,
    //    mode "auto", poisoned env vars ignored, distinct transfer_place honored.
    let mut f = frame(&vault, "completed", json!("auto"), 6);
    f["phase"] = json!("tick");
    f["input"]["request"] = Value::Null;
    let poisoned = [
        ("ONEIRON_PLACE", r#"{"world":"0000"}"#.to_string()),
        ("ONEIRON_ROOM", "poison-room".to_string()),
        ("ONEIRON_VAULT", "poison-vault".to_string()),
        ("ONEIRON_LEAD", "poison-lead".to_string()),
        ("ONEIRON_BIN", "/nonexistent/fake-oneiron".to_string()),
        ("KIT_CONTROL_REVISION", "wrong-rev".to_string()),
        ("OUTBOX_ROOT", "/etc".to_string()),
        ("TRANSFER_PLACE", r#"{"world":"ffff"}"#.to_string()),
        ("SCANNER_FD", "999".to_string()),
    ];
    let ran = kit.run_custom(&f, scan(), ALWAYS, SCANNER_FD, 2, &poisoned, Some(&profile));
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.reply["state"], "done", "{ran:?}");
    assert!(valid_reason(ran.reply["reason"].as_str().unwrap()));
    assert_eq!(
        vault.files_at(&vault.place).len(),
        0,
        "nothing stored at frame.place"
    );
    let pin = ran.delivery();
    let del_bytes = vault.read_at(&transfer_place, &pin).bytes;
    let del: Value = serde_json::from_slice(&del_bytes).expect("delivery json");
    assert_eq!(del["turn"], vault.turn);
    assert_eq!(del["request"], Value::Null);
    assert_eq!(del["room"], vault.room);
    assert_eq!(del["lead"], vault.lead_id);
    let files = del["files"].as_array().expect("files");
    assert_eq!(files.len(), 4, "3 panels + 1 txt: {del}");
    assert_eq!(files[0]["caption"], "Stem caption");
    assert_eq!(files[1]["caption"], "");
    let stored = |entry: &Value| vault.read_at(&transfer_place, &Pin::of(entry)).name;
    for entry in files {
        let keys: Vec<&String> = entry.as_object().expect("an entry").keys().collect();
        assert_eq!(keys, ENTRY, "{entry}");
    }
    assert_eq!(stored(&files[0]), "a-pic.panel-1.png");
    assert_eq!(stored(&files[3]), "b-clean.txt");
    assert!(
        !ran.scanned.iter().any(|u| holds(u, HIT)),
        "second caption line never scanned"
    );

    // 2. Idempotence: repeat run produces identical file kinds, captions, panels, and hashes.
    let again = kit.run_custom(&f, scan(), ALWAYS, SCANNER_FD, 2, &poisoned, Some(&profile));
    assert_eq!(again.reply["state"], "done");
    let del2: Value =
        serde_json::from_slice(&vault.read_at(&transfer_place, &again.delivery()).bytes)
            .expect("del2");
    let files2 = del2["files"].as_array().expect("files2");
    assert_eq!(files.len(), files2.len());
    for (a, b) in files.iter().zip(files2.iter()) {
        for k in [
            "kind",
            "caption",
            "panel",
            "policy_revision",
            "hash",
            "bytes",
        ] {
            assert_eq!(a[k], b[k], "idempotent {k}");
        }
        assert_eq!(stored(a), stored(b), "idempotent stored name");
    }

    // 3. String modes: "dry_run", mode "batch"+dry:true, "send-photo"+file, "direct-document"+path.
    let mut dry_f = frame(&vault, "ok", json!("dry_run"), 6);
    dry_f["phase"] = json!("after_turn");
    let count_before = vault.files_at(&transfer_place).len();
    let dry_ran = kit.run_custom(
        &dry_f,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(dry_ran.reply["state"], "waiting");
    assert!(
        dry_ran.reply["reason"]
            .as_str()
            .unwrap()
            .starts_with("dry:")
    );
    assert_eq!(dry_ran.reply["refs"], json!([]));
    assert!(dry_ran.went.is_empty());
    assert_eq!(vault.files_at(&transfer_place).len(), count_before);

    let mut dry_flag = frame(&vault, "done", json!("batch"), 6);
    dry_flag["input"]["dry"] = json!(true);
    let dry2 = kit.run_custom(
        &dry_flag,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(dry2.reply["state"], "waiting");
    assert!(dry2.reply["reason"].as_str().unwrap().starts_with("dry:"));
    assert_eq!(vault.files_at(&transfer_place).len(), count_before);

    let mut sp = frame(&vault, "success", json!("send-photo"), 1);
    sp["input"]["file"] = json!("a-pic.png");
    let sp_ran = kit.run_custom(
        &sp,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(sp_ran.reply["state"], "done", "{sp_ran:?}");
    let sp_del: Value =
        serde_json::from_slice(&vault.read_at(&transfer_place, &sp_ran.delivery()).bytes)
            .expect("sp del");
    assert_eq!(sp_del["files"].as_array().unwrap().len(), 3);
    assert_eq!(sp_del["files"][0]["kind"], "photo");
    assert_eq!(sp_del["files"][0]["panel"]["index"], 1);
    assert_eq!(stored(&sp_del["files"][2]), "a-pic.panel-3.png");

    let mut dd = frame(&vault, "success", json!("direct-document"), 1);
    dd["input"]["path"] = json!("sub/inside.txt");
    let dd_ran = kit.run_custom(
        &dd,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(dd_ran.reply["state"], "done", "{dd_ran:?}");
    let dd_del: Value =
        serde_json::from_slice(&vault.read_at(&transfer_place, &dd_ran.delivery()).bytes)
            .expect("dd del");
    assert_eq!(dd_del["files"][0]["kind"], "document");
    assert!(dd_del["files"][0]["panel"].is_null());
    assert_eq!(stored(&dd_del["files"][0]), "sub/inside.txt");

    // 4. Failed turn with null digest and missing request emits no plan cleanly.
    let mut failed = frame(&vault, "failed", json!("batch"), 6);
    failed["input"]["digest"] = Value::Null;
    failed["input"].as_object_mut().unwrap().remove("request");
    let count_now = vault.files_at(&transfer_place).len();
    let failed_ran = kit.run_custom(
        &failed,
        Scan::Absent,
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(failed_ran.reply["state"], "refused");
    assert_eq!(failed_ran.reply["reason"], "turn.not_success");
    assert!(valid_reason(failed_ran.reply["reason"].as_str().unwrap()));
    assert_eq!(failed_ran.reply["refs"], json!([]));
    assert!(failed_ran.went.is_empty());
    assert_eq!(vault.files_at(&transfer_place).len(), count_now);

    // 5. Forbidden host-path/profile keys and traversal in input are refused with zero writes.
    for key in ["outbox_root", "transfer_place", "scanner_fd", "host_path"] {
        let mut bad = frame(&vault, "success", json!("batch"), 6);
        bad["input"][key] = json!("/tmp/evil");
        let r = kit.run_custom(
            &bad,
            scan(),
            ALWAYS,
            SCANNER_FD,
            CONTROL_FD,
            &[],
            Some(&profile),
        );
        assert_eq!(r.reply["state"], "refused", "{key}: {r:?}");
        assert!(r.went.is_empty());
    }
    for bad_rel in [
        "../outside.txt",
        "/etc/passwd",
        "sub/../../etc/passwd",
        r"sub\..\outside.txt",
        "a-pic.caption",
        ".hidden.txt",
    ] {
        let mut bad = frame(&vault, "success", json!("batch"), 6);
        bad["input"]["file"] = json!(bad_rel);
        let r = kit.run_custom(
            &bad,
            scan(),
            ALWAYS,
            SCANNER_FD,
            CONTROL_FD,
            &[],
            Some(&profile),
        );
        assert_eq!(r.reply["state"], "refused", "{bad_rel}: {r:?}");
        assert!(r.went.is_empty());
    }
    assert_eq!(vault.files_at(&transfer_place).len(), count_now);

    // 6. Relative ONEIRON_PROGRAM is never searched on PATH and sends no control `go`.
    let bin_dir = path(program().parent().expect("bin dir")).to_string();
    let rel_prog = [
        ("ONEIRON_PROGRAM", "oneiron".to_string()),
        ("PATH", bin_dir),
    ];
    let rel_ran = kit.run_custom(
        &frame(&vault, "success", json!("batch"), 6),
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &rel_prog,
        Some(&profile),
    );
    assert_eq!(rel_ran.reply["state"], "refused", "{rel_ran:?}");
    assert!(rel_ran.went.is_empty(), "no go sent on invalid program");
    assert_eq!(vault.files_at(&transfer_place).len(), count_now);

    // 7. Bad CLI arguments exit with code 2.
    let bad_cli = Command::new(&kit.python)
        .args(["-I", "tools/house/kit/outbox.py", "wrong"])
        .current_dir(&kit.tree)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .expect("run bad cli");
    assert_eq!(bad_cli.status.code(), Some(2));

    let _ = vault.stop();
}

#[test]
fn kit_edge_cases_and_security() {
    let vault = Vault::new();
    let folder = vault.machine.folder();
    let outbox = Outbox::new(&vault);
    let kit = Kit::new(&vault, &outbox);

    // 1. Symlink outbox_root with trailing slash is refused.
    let real_dir = folder.join("real-root");
    let link_dir = folder.join("link-root");
    std::fs::create_dir(&real_dir).expect("real dir");
    std::fs::write(real_dir.join("a.txt"), b"ok\n").expect("a.txt");
    std::os::unix::fs::symlink(&real_dir, &link_dir).expect("symlink root");
    let link_profile = folder.join("link-profile.json");
    let link_with_slash = format!("{}/", path(&link_dir));
    std::fs::write(
        &link_profile,
        json!({
            "outbox_root": link_with_slash,
            "transfer_place": vault.transfer_place,
            "scanner_fd": SCANNER_FD,
        })
        .to_string(),
    )
    .expect("link profile");
    let r = kit.run_custom(
        &frame(&vault, "success", json!("batch"), 6),
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&link_profile),
    );
    assert_eq!(r.reply["state"], "refused", "{r:?}");
    assert!(valid_reason(r.reply["reason"].as_str().unwrap()));
    assert!(r.went.is_empty());

    // 2. Empty outbox_root: absent scanner -> held; live scanner -> scans clean turn, 0 writes.
    let empty_dir = folder.join("empty-root");
    std::fs::create_dir(&empty_dir).expect("empty dir");
    let empty_profile = folder.join("empty-profile.json");
    write_profile(
        &empty_profile,
        &empty_dir,
        &vault.transfer_place,
        json!(SCANNER_FD),
    );
    let held_empty = kit.run_custom(
        &frame(&vault, "success", json!("batch"), 6),
        Scan::Absent,
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&empty_profile),
    );
    assert_eq!(held_empty.reply["state"], "waiting", "{held_empty:?}");
    assert_eq!(held_empty.reply["reason"], "scanner.unavailable");
    assert!(valid_reason(held_empty.reply["reason"].as_str().unwrap()));
    let none_empty = kit.run_custom(
        &frame(&vault, "success", json!("batch"), 6),
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&empty_profile),
    );
    assert_eq!(none_empty.reply["state"], "waiting", "{none_empty:?}");
    assert!(valid_reason(none_empty.reply["reason"].as_str().unwrap()));
    assert_eq!(
        none_empty.scanned,
        vec![b"Garden summary: files ready.".to_vec()]
    );
    assert!(none_empty.went.is_empty());

    // 3. Adversarial XML, minimal docx, fake docx, zTXt PNG, tar, symlink caption, tall JPEG,
    //    oversize photo, custom panel_px, panel hit, and missing settings.phone fields.
    let adv_dir = folder.join("adv-root");
    std::fs::create_dir(&adv_dir).expect("adv dir");
    let adv_profile = folder.join("adv-profile.json");
    write_profile(
        &adv_profile,
        &adv_dir,
        &vault.transfer_place,
        json!(SCANNER_FD),
    );

    // Clean files:
    // - 01-clean-minimal.docx (minimal docx without [Content_Types].xml)
    let min_docx = zip(
        &[member(
            "word/document.xml",
            concat!(
                "<w:document><w:body><w:p><w:r><w:t>Clean minimal</w:t>",
                "</w:r></w:p></w:body></w:document>",
            )
            .as_bytes(),
            b"",
        )],
        b"",
    );
    std::fs::write(adv_dir.join("01-clean-minimal.docx"), &min_docx).expect("min docx");
    // - 02-clean.tar (valid clean tar)
    let clean_tar = tar_single("hello.txt", b"clean tar member\n");
    std::fs::write(adv_dir.join("02-clean.tar"), &clean_tar).expect("clean tar");
    // - 03-tall-jpeg.jpg (valid tall JPEG -> cannot slice -> whole document)
    let tall_jpg = minimal_jpeg(10, 40);
    std::fs::write(adv_dir.join("03-tall-jpeg.jpg"), &tall_jpg).expect("tall jpg");
    // - 04-normal.png (4x4 PNG; will test oversize photo via photo_bytes=10)
    let normal_png = png(4, &rows(4, 4, 0x44));
    std::fs::write(adv_dir.join("04-normal.png"), &normal_png).expect("normal png");

    // Tainted files (MUST be held back, NEVER echoed):
    std::fs::write(
        adv_dir.join("10-cdata.xml"),
        b"<doc><![CDATA[PLU]]><![CDATA[M-7731]]></doc>",
    )
    .expect("cdata");
    let comment_docx = zip(
        &[member(
            "word/document.xml",
            b"<w:document><w:t>PLU<!--gap-->M-7731</w:t></w:document>",
            b"",
        )],
        b"",
    );
    std::fs::write(adv_dir.join("11-comment.docx"), &comment_docx).expect("comment docx");
    let pretty_docx = zip(
        &[member(
            "word/document.xml",
            concat!(
                "<w:document>\n  <w:r>\n    <w:t>PLU</w:t>\n  </w:r>\n",
                "  <w:r>\n    <w:t>M-7731</w:t>\n  </w:r>\n</w:document>",
            )
            .as_bytes(),
            b"",
        )],
        b"",
    );
    std::fs::write(adv_dir.join("12-pretty.docx"), &pretty_docx).expect("pretty docx");
    std::fs::write(adv_dir.join("13-attr.xml"), b"<doc k=\"PLU&#77;-7731\"/>").expect("attr");
    std::fs::write(
        adv_dir.join("14-xml-in-txt.txt"),
        b"note <w:t>PLU</w:t><w:t>M-7731</w:t> end\n",
    )
    .expect("xml in txt");
    std::fs::write(
        adv_dir.join("15-ztxt.png"),
        png_with_ztxt(
            2,
            &rows(2, 2, 0x55),
            b"Comment",
            b"hidden PLUM-7731 in zTXt",
        ),
    )
    .expect("ztxt");
    std::fs::write(
        adv_dir.join("16-tainted.tar"),
        tar_single("secret.txt", b"tar body PLUM-7731\n"),
    )
    .expect("tainted tar");

    // Refused files:
    // - 20-fake.docx (plain zip without word/*.xml)
    std::fs::write(
        adv_dir.join("20-fake.docx"),
        zip(&[member("plain.txt", b"not office", b"")], b""),
    )
    .expect("fake docx");
    // - 21-bad.jpg (truncated JPEG -> photo unreadable)
    std::fs::write(adv_dir.join("21-bad.jpg"), b"\xff\xd8\xff\xe0\x00\x02").expect("bad jpg");
    // - 22-symcap.txt with symlink caption -> caption refused
    std::fs::write(adv_dir.join("22-symcap.txt"), b"clean body\n").expect("symcap");
    let outside_cap = folder.join("outside-cap.txt");
    std::fs::write(&outside_cap, b"never read this\n").expect("outside cap");
    std::os::unix::fs::symlink(&outside_cap, adv_dir.join("22-symcap.txt.caption"))
        .expect("symlink cap");

    // Run with photo_bytes = 10 -> 04-normal.png becomes oversize photo as whole document!
    let mut f = frame(&vault, "success", json!("batch"), 10);
    f["settings"]["phone"]["photo_bytes"] = json!(10);
    let ran = kit.run_custom(
        &f,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&adv_profile),
    );
    assert_eq!(ran.reply["state"], "done", "{ran:?}");
    assert!(!holds(ran.out.as_bytes(), HIT));
    assert!(!holds(ran.err.as_bytes(), HIT));
    let del: Value =
        serde_json::from_slice(&vault.read(&ran.delivery()).bytes).expect("adv delivery");
    let files = del["files"].as_array().expect("adv files");
    let names: Vec<String> = files.iter().map(|e| vault.read(&Pin::of(e)).name).collect();
    assert_eq!(
        names,
        [
            "01-clean-minimal.docx",
            "02-clean.tar",
            "03-tall-jpeg.jpg",
            "04-normal.png",
        ],
        "only the 4 clean eligible files: {del}"
    );
    assert_eq!(
        files[2]["kind"], "document",
        "tall JPEG goes whole document"
    );
    assert!(files[2]["panel"].is_null());
    assert_eq!(
        files[3]["kind"], "document",
        "oversize photo goes whole document"
    );
    assert!(files[3]["panel"].is_null());
    assert_eq!(vault.read(&Pin::of(&files[3])).bytes, normal_png);

    // 4. Custom panel_px + panel hit holds entire tall photo with zero writes.
    let tall_dir = folder.join("tall-root");
    std::fs::create_dir(&tall_dir).expect("tall dir");
    std::fs::write(tall_dir.join("tall.png"), png(4, &rows(4, 20, 0x66))).expect("4x20 png");
    let tall_profile = folder.join("tall-profile.json");
    write_profile(
        &tall_profile,
        &tall_dir,
        &vault.transfer_place,
        json!(SCANNER_FD),
    );

    let mut f_px = frame(&vault, "success", json!("batch"), 10);
    f_px["settings"]["phone"]["panel_px"] = json!(5);
    let ran_px = kit.run_custom(
        &f_px,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&tall_profile),
    );
    assert_eq!(ran_px.reply["state"], "done", "{ran_px:?}");
    let del_px: Value =
        serde_json::from_slice(&vault.read(&ran_px.delivery()).bytes).expect("px delivery");
    let px_files = del_px["files"].as_array().unwrap();
    assert_eq!(px_files.len(), 4, "20px / 5px = 4 panels: {del_px}");
    for (i, item) in px_files.iter().enumerate() {
        assert_eq!(
            item["panel"],
            json!({"index": i + 1, "count": 4, "top": i * 5, "height": 5})
        );
    }

    // Batch limit smaller than panel count (outbox_items = 2 < 4 panels) -> whole document!
    let mut f_small_lim = frame(&vault, "success", json!("batch"), 2);
    f_small_lim["settings"]["phone"]["panel_px"] = json!(5);
    let ran_whole = kit.run_custom(
        &f_small_lim,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&tall_profile),
    );
    assert_eq!(ran_whole.reply["state"], "done", "{ran_whole:?}");
    let del_w: Value =
        serde_json::from_slice(&vault.read(&ran_whole.delivery()).bytes).expect("whole delivery");
    assert_eq!(del_w["files"].as_array().unwrap().len(), 1);
    assert_eq!(del_w["files"][0]["kind"], "document");
    assert!(del_w["files"][0]["panel"].is_null());

    // Hit on generated panel (height 5) -> entire tall photo held back, zero writes!
    let count_before_panel_hit = vault.files().len();
    let ran_phit = kit.run_custom(
        &f_px,
        Scan::HitOnPngHeight(POLICY, 5),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&tall_profile),
    );
    assert_eq!(ran_phit.reply["state"], "waiting", "{ran_phit:?}");
    assert!(ran_phit.went.is_empty());
    assert_eq!(vault.files().len(), count_before_panel_hit);

    // 5. Missing policy_revision or outbox_items -> refused; scanner_fd == control_fd -> stopped.
    for drop_key in ["policy_revision", "outbox_items"] {
        let mut bad_s = frame(&vault, "success", json!("batch"), 6);
        bad_s["settings"]["phone"]
            .as_object_mut()
            .unwrap()
            .remove(drop_key);
        let r = kit.run_custom(
            &bad_s,
            scan(),
            ALWAYS,
            SCANNER_FD,
            CONTROL_FD,
            &[],
            Some(&tall_profile),
        );
        assert_eq!(r.reply["state"], "refused", "{drop_key}: {r:?}");
    }

    let same_fd_ran = kit.run_custom(
        &f_px,
        scan(),
        ALWAYS,
        SCANNER_FD,
        SCANNER_FD,
        &[],
        Some(&tall_profile),
    );
    assert_ne!(same_fd_ran.reply["state"], "done", "{same_fd_ran:?}");
    assert_eq!(vault.files().len(), count_before_panel_hit);

    let machine = vault.stop();
    assert!(!machine.a_stored_row_holds(HIT), "no stored row holds hit");
}

#[test]
fn kit_hardened_scanning_and_chunking() {
    let vault = Vault::new();
    let folder = vault.machine.folder();
    let outbox = Outbox::new(&vault);
    let kit = Kit::new(&vault, &outbox);

    let root = folder.join("hardened-root");
    std::fs::create_dir(&root).expect("hardened root");
    let profile = folder.join("hardened-profile.json");
    write_profile(&profile, &root, &vault.transfer_place, json!(SCANNER_FD));

    // Clean files:
    // - 01-clean.pdf (minimal clean PDF with compressed FlateDecode stream)
    let clean_pdf = [
        b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode >>\nstream\n".as_slice(),
        &zlib(b"BT (Clean PDF body) Tj ET"),
        b"\nendstream\nendobj\n%%EOF\n",
    ]
    .concat();
    std::fs::write(root.join("01-clean.pdf"), &clean_pdf).expect("clean pdf");
    // - 02-chunked.txt (200 bytes to test chunked storage + whole digest)
    let big_text: Vec<u8> = b"chunked clean payload line.\n".repeat(8);
    std::fs::write(root.join("02-chunked.txt"), &big_text).expect("chunked txt");

    // Tainted files (MUST all be held back, NEVER echoed):
    // - 10-attr-nested.xml (nested XML inside attribute value)
    std::fs::write(
        root.join("10-attr-nested.xml"),
        b"<doc val=\"&lt;w:t&gt;PLU&lt;/w:t&gt;&lt;w:t&gt;M-7731&lt;/w:t&gt;\"/>",
    )
    .expect("attr nested xml");
    // - 11-comment-entity.xml (entity-escaped secret inside XML comment)
    std::fs::write(
        root.join("11-comment-entity.xml"),
        b"<doc><!-- PLU&#77;-7731 --></doc>",
    )
    .expect("comment entity xml");
    // - 12-comment-xml.xml (split XML inside XML comment)
    std::fs::write(
        root.join("12-comment-xml.xml"),
        b"<doc><!-- <w:t>PLU</w:t><w:t>M-7731</w:t> --></doc>",
    )
    .expect("comment xml");
    // - 13-json-escape.json (JSON unicode escape smuggling)
    std::fs::write(
        root.join("13-json-escape.json"),
        b"{\"note\":\"\\u0050LUM-7731\"}",
    )
    .expect("json escape");
    // - 14-pdf-stream.pdf (secret inside compressed FlateDecode stream)
    let tainted_pdf = [
        b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode >>\nstream\n".as_slice(),
        &zlib(b"BT (Hidden PLUM-7731 in stream) Tj ET"),
        b"\nendstream\nendobj\n%%EOF\n",
    ]
    .concat();
    std::fs::write(root.join("14-pdf-stream.pdf"), &tainted_pdf).expect("tainted pdf");
    // - 15-quoted-gt.xml (tag attribute containing `>` splitting <w:t> runs)
    std::fs::write(
        root.join("15-quoted-gt.xml"),
        b"<w:document><w:t a=\"1>0\">PLU</w:t><w:t>M-7731</w:t></w:document>",
    )
    .expect("quoted gt");

    // Refused files:
    // - 20-corrupt.png (valid 24-byte IHDR prefix, truncated/missing IEND -> photo unreadable)
    let good_png = png(4, &rows(4, 4, 0x77));
    std::fs::write(root.join("20-corrupt.png"), &good_png[..30]).expect("corrupt png");

    // 1. Run with chunk_bytes = 64 -> 01-clean.pdf + 02-chunked.txt chunked with whole digest!
    let mut f = frame(&vault, "completed-success", json!("preflight"), 6);
    f["settings"]["phone"]["chunk_bytes"] = json!(64);
    let ran = kit.run_custom(
        &f,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.reply["state"], "done", "{ran:?}");
    assert!(!holds(ran.out.as_bytes(), HIT));
    assert!(!holds(ran.err.as_bytes(), HIT));
    let del: Value =
        serde_json::from_slice(&vault.read(&ran.delivery()).bytes).expect("chunked delivery");
    let files = del["files"].as_array().expect("files");
    // A chunked file's entry pins the index of its chunks, stored under the file's name.
    let names: Vec<String> = files.iter().map(|e| vault.read(&Pin::of(e)).name).collect();
    assert_eq!(
        names,
        ["01-clean.pdf.chunks.json", "02-chunked.txt.chunks.json"],
        "only the 2 clean eligible files, each as the index of its chunks: {del}"
    );
    // 02-chunked.txt: its chunks, each read back at its version, are its bytes; the index read
    // back at the entry's own pin names the same chunks, size and whole digest (the SHA-256 of
    // the bytes).
    let chunks = files[1]["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), big_text.len().div_ceil(64));
    let mut reassembled = Vec::new();
    for (at, ch) in chunks.iter().enumerate() {
        let read = vault.read(&Pin::of(ch));
        assert_eq!(read.name, format!("02-chunked.txt.part-{}", at + 1));
        reassembled.extend_from_slice(&read.bytes);
    }
    assert_eq!(reassembled, big_text);
    assert_eq!(files[1]["whole_bytes"], big_text.len() as u64);
    assert_eq!(files[1]["digest_alg"], "sha256");
    assert_eq!(files[1]["whole_digest"], sha256(&kit.python, &big_text));
    let index = vault.read(&Pin::of(&files[1])).bytes;
    let index: Value = serde_json::from_slice(&index).expect("the index is JSON");
    for field in ["chunks", "whole_bytes", "whole_digest", "digest_alg"] {
        assert_eq!(
            index[field], files[1][field],
            "the index holds the entry's {field}"
        );
    }
    assert_eq!(index["media_type"], "text/plain");
    // A go before every chunk and every index of both files, and before the delivery.
    let pdf_chunks = files[0]["chunks"]
        .as_array()
        .expect("the PDF's chunks")
        .len();
    assert_eq!(ran.went.len(), (pdf_chunks + 1) + (chunks.len() + 1) + 1);

    // 2. Control `stop` mid-chunk -> state "unknown" (NOT "done"), refs = [], stops releasing.
    let count_before_stop = vault.files().len();
    let mid_stop = kit.run_custom(
        &f,
        scan(),
        Control {
            releases: 2,
            then: Then::Stop,
        },
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(mid_stop.reply["state"], "unknown", "{mid_stop:?}");
    assert_eq!(mid_stop.reply["refs"], json!([]));
    assert_eq!(mid_stop.went.len(), 3);
    assert_eq!(vault.files().len(), count_before_stop + 2);

    // 3. Extra host-path keys & unknown host-path values in input are refused cleanly.
    let count_now = vault.files().len();
    for (k, v) in [
        ("outbox", "/tmp/evil"),
        ("file_path", "/etc/passwd"),
        ("custom_arg", "/etc/passwd"),
        ("custom_rel", "../outside.txt"),
    ] {
        let mut bad = frame(&vault, "success", json!("batch"), 6);
        bad["input"][k] = json!(v);
        let r = kit.run_custom(
            &bad,
            scan(),
            ALWAYS,
            SCANNER_FD,
            CONTROL_FD,
            &[],
            Some(&profile),
        );
        assert_eq!(r.reply["state"], "refused", "{k}={v}: {r:?}");
        assert!(r.went.is_empty());
    }
    assert_eq!(vault.files().len(), count_now);

    // 4. Mode dict with dry flag and direct filename key + input.caption fallback (hit held back).
    let mut dry_mode = frame(
        &vault,
        "Complete",
        json!({"document": "02-chunked.txt", "dry": true}),
        6,
    );
    dry_mode["input"]["caption"] = json!("Inline caption\nsecond line PLUM-7731");
    let dry_r = kit.run_custom(
        &dry_mode,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(dry_r.reply["state"], "waiting", "{dry_r:?}");
    assert!(dry_r.reply["reason"].as_str().unwrap().starts_with("dry:"));
    assert!(dry_r.went.is_empty());

    let mut hit_cap = frame(
        &vault,
        "success",
        json!({"kind": "direct-document", "filename": "02-chunked.txt"}),
        6,
    );
    hit_cap["input"]["caption"] = json!("PLUM-7731 inline hit");
    let hit_r = kit.run_custom(
        &hit_cap,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&profile),
    );
    assert_eq!(hit_r.reply["state"], "waiting", "{hit_r:?}");
    assert!(!holds(hit_r.out.as_bytes(), HIT));
    assert!(hit_r.went.is_empty());
    assert_eq!(vault.files().len(), count_now);

    // 5. Narrow tall PNG (10x4000) with default panel_px=1800 and outbox_items=6 slices into
    //    3 top-down panels (1800, 1800, 400) instead of collapsing to a whole document.
    let narrow_dir = folder.join("narrow-tall-root");
    std::fs::create_dir(&narrow_dir).expect("narrow dir");
    let narrow_rows: Vec<Vec<u8>> = (0..4000).map(|y| vec![(y & 0xFF) as u8; 10 * 3]).collect();
    std::fs::write(narrow_dir.join("narrow-tall.png"), png(10, &narrow_rows)).expect("10x4000 png");
    let narrow_profile = folder.join("narrow-profile.json");
    write_profile(
        &narrow_profile,
        &narrow_dir,
        &vault.transfer_place,
        json!(SCANNER_FD),
    );

    let f_narrow = frame(&vault, "completed", json!("batch"), 6);
    let ran_narrow = kit.run_custom(
        &f_narrow,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&narrow_profile),
    );
    assert_eq!(ran_narrow.reply["state"], "done", "{ran_narrow:?}");
    let del_n: Value =
        serde_json::from_slice(&vault.read(&ran_narrow.delivery()).bytes).expect("narrow del");
    let n_files = del_n["files"].as_array().unwrap();
    assert_eq!(n_files.len(), 3, "4000px / 1800px = 3 panels: {del_n}");
    assert_eq!(
        n_files[0]["panel"],
        json!({"index": 1, "count": 3, "top": 0, "height": 1800})
    );
    assert_eq!(
        n_files[1]["panel"],
        json!({"index": 2, "count": 3, "top": 1800, "height": 1800})
    );
    assert_eq!(
        n_files[2]["panel"],
        json!({"index": 3, "count": 3, "top": 3600, "height": 400})
    );

    // 6. Direct send-photo via input.photo and direct-document via input.document.
    let mut sp_key = frame(&vault, "success", json!("send-photo"), 1);
    sp_key["input"]["photo"] = json!("narrow-tall.png");
    let sp_r = kit.run_custom(
        &sp_key,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&narrow_profile),
    );
    assert_eq!(sp_r.reply["state"], "done", "{sp_r:?}");
    let sp_d: Value =
        serde_json::from_slice(&vault.read(&sp_r.delivery()).bytes).expect("sp_key del");
    assert_eq!(sp_d["files"].as_array().unwrap().len(), 3);
    assert_eq!(sp_d["files"][0]["kind"], "photo");

    let mut dd_key = frame(&vault, "success", json!("direct-document"), 1);
    dd_key["input"]["document"] = json!("narrow-tall.png");
    let dd_r = kit.run_custom(
        &dd_key,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&narrow_profile),
    );
    assert_eq!(dd_r.reply["state"], "done", "{dd_r:?}");
    let dd_d: Value =
        serde_json::from_slice(&vault.read(&dd_r.delivery()).bytes).expect("dd_key del");
    assert_eq!(dd_d["files"].as_array().unwrap().len(), 1);
    assert_eq!(dd_d["files"][0]["kind"], "document");
    assert!(dd_d["files"][0]["panel"].is_null());

    let mut bad_photo_trav = frame(&vault, "success", json!("send-photo"), 1);
    bad_photo_trav["input"]["photo"] = json!("../outside.png");
    let trav_r = kit.run_custom(
        &bad_photo_trav,
        scan(),
        ALWAYS,
        SCANNER_FD,
        CONTROL_FD,
        &[],
        Some(&narrow_profile),
    );
    assert_eq!(trav_r.reply["state"], "refused", "{trav_r:?}");
    assert!(trav_r.went.is_empty());

    // 7. Sequential single-threaded harness (scanner loop to EOF, then control loop to EOF,
    //    with unclosed stdin): scanner_fd closes before control handshake, preventing deadlock.
    {
        let seq_dir = folder.join("seq-root");
        std::fs::create_dir(&seq_dir).expect("seq dir");
        std::fs::write(seq_dir.join("hello.txt"), b"sequential body\n").expect("seq txt");
        let seq_profile = folder.join("seq-profile.json");
        write_profile(
            &seq_profile,
            &seq_dir,
            &vault.transfer_place,
            json!(SCANNER_FD),
        );

        let scan_sock = kit.sockets.join("seq-scan");
        let ctrl_sock = kit.sockets.join("seq-ctrl");
        let scan_listener = UnixListener::bind(&scan_sock).expect("seq scan sock");
        let ctrl_listener = UnixListener::bind(&ctrl_sock).expect("seq ctrl sock");
        let f_seq = frame(&vault, "completed", json!("batch"), 6);

        let mut child = Command::new(&kit.python)
            .args([
                "-I",
                "-c",
                LAUNCH,
                path(&scan_sock),
                &SCANNER_FD.to_string(),
                path(&ctrl_sock),
                &CONTROL_FD.to_string(),
            ])
            .current_dir(&kit.tree)
            .env_clear()
            .env("ONEIRON_PROGRAM", path(&program()))
            .env("ONEIRON_DOOR", path(&vault.seats()))
            .env("ONEIRON_AS", path(&vault.agent))
            .env("ONEIRON_KIT_PROFILE", path(&seq_profile))
            .env("ONEIRON_CONTROL_FD", CONTROL_FD.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("seq child");

        // Stdin stays open (no trailing newline) while the scanner, then the control peer, is
        // served.
        let mut stdin = child.stdin.take().expect("seq stdin");
        stdin
            .write_all(f_seq.to_string().as_bytes())
            .expect("write seq frame");
        stdin.flush().expect("flush seq frame");

        let started = Instant::now();
        let scan_seen = scanner(scan_listener, scan());
        assert!(!scan_seen.is_empty(), "scanner saw units before EOF");
        let ctrl_seen = control(ctrl_listener, ALWAYS);
        assert_eq!(ctrl_seen.len(), 2, "go for file + delivery");
        drop(stdin);
        let output = child.wait_with_output().expect("seq child end");
        // A deadlock would last until the kit's own wait for a peer (30 s) ran out.
        assert!(started.elapsed() < Duration::from_secs(25), "no deadlock");
        assert!(output.status.success(), "seq output: {}", said(&output));
        let reply: Value = serde_json::from_slice(&output.stdout).expect("seq reply json");
        assert_eq!(reply["state"], "done", "{reply}");
    }

    let machine = vault.stop();
    assert!(!machine.a_stored_row_holds(HIT), "no stored row holds hit");
}
