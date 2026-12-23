//! End-to-end integration proof on a real Home vault (`oneiron`) with the released `neon-decode`
//! worker, its release record, and two model files:
//! - File A: an ordinary local model offer (`model.generate`, no remote host)
//! - File B: a keepsake's bytes in the vault (`keepsake.talk`)
//!
//! Proves all five requirements:
//! 1. Ordinary local model call (file A) served on this machine at no cost.
//! 2. `keepsake.talk` (file B) answered through the exact same `model.slot` host mechanism.
//! 3. Persistent loaded workers: second calls for BOTH file A and file B start ZERO new workers.
//! 4. Crash recovery: killing a running worker keeps the vault up and the next call restarts it.
//! 5. Missing model file fallback: structured `slot_failure.rs` failure lets the walk try the next offer.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use host_home as _;
use host_node::door;
use pack_keepsake::custody::MODEL_FILE_NAME;
use pack_keepsake::forms::{
    BranchesReply, Finish as KeepsakeFinish, ProposalArgs, ProposalFile, Reply, ReplyState,
    TalkArgs,
};
use pack_local_inference::leans_on::CODEC_LOCAL;
use pack_model_routing::forms::{
    AttemptAnswered, AttemptAsked, Bind, CacheWindows, CallAnswered, CallAsked, CallKind,
    FailureClass, Locality, Message, Model, Named, Offer, OffersAsked, OffersShownOnRoutes, PaidBy,
    Part, PassedOver, Prices, Provider, Role, RowsChanged, Season, SlotAnswer, Unable,
};
use proofs_host::kit::sha256;
use proofs_host::{Machine, output_of};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const HOST_WAIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(20);

fn program() -> PathBuf {
    std::env::var_os("M1_PROGRAM")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_oneiron")))
}

fn neon_fixtures() -> Option<(PathBuf, PathBuf, PathBuf)> {
    match (
        std::env::var_os("NEON_STAGE1"),
        std::env::var_os("NEON_RELEASE"),
        std::env::var_os("KEEPSAKE_GGUF"),
    ) {
        (None, None, None) => None,
        (Some(stage1), Some(release), Some(gguf)) => {
            assert!(
                !stage1.is_empty() && !release.is_empty() && !gguf.is_empty(),
                "NEON_STAGE1, NEON_RELEASE, and KEEPSAKE_GGUF must all be non-empty when set"
            );
            Some((
                PathBuf::from(stage1),
                PathBuf::from(release),
                PathBuf::from(gguf),
            ))
        }
        (stage1, release, gguf) => panic!(
            "NEON_STAGE1, NEON_RELEASE, and KEEPSAKE_GGUF must be set together (got {}, {}, {})",
            stage1.is_some(),
            release.is_some(),
            gguf.is_some()
        ),
    }
}

fn make_vault() -> Machine {
    let vault = Machine::new();
    let made = output_of(
        Command::new(program())
            .arg("make")
            .arg(vault.data())
            .arg(vault.keys())
            .args(["--first-person", "Owner"]),
    );
    assert!(made.status.success(), "make failed: {made:?}");
    vault
}

fn first_person_id(vault: &Machine) -> Id {
    for (key, row) in vault.stored_rows() {
        if key.table.as_str() == "memory.entity" && row.kind.as_str() == "people.person" {
            return Id::from_stored(&key.key).expect("person entity key holds Id");
        }
    }
    panic!("vault has no people.person entity row");
}

struct HomeHost {
    child: Child,
    door: PathBuf,
    call_seq: AtomicU64,
}

impl HomeHost {
    fn run(vault: &Machine, extra_args: &[String]) -> Self {
        let mut cmd = Command::new(program());
        cmd.arg("run")
            .arg(vault.data())
            .arg(vault.keys())
            .args(extra_args)
            .env_remove("ONEIRON_LOCAL_RUNTIME")
            .env_remove("ONEIRON_LOCAL_RELEASE")
            .env_remove("ONEIRON_LOCAL_MODELS")
            .env_remove("ONEIRON_LOCAL_RUN_ROOT")
            .env_remove("ONEIRON_LOCAL_IDLE_UNLOAD_SECS")
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let child = cmd.spawn().expect("spawn oneiron host");
        let mut host = Self {
            child,
            door: door::door_in(&vault.keys()),
            call_seq: AtomicU64::new(1),
        };
        let start = Instant::now();
        while UnixStream::connect(&host.door).is_err() {
            if let Some(status) = host.child.try_wait().expect("poll host") {
                let mut err_text = String::new();
                if let Some(mut stderr) = host.child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut stderr, &mut err_text);
                }
                panic!("oneiron exited early ({status}): {err_text}");
            }
            assert!(start.elapsed() < HOST_WAIT, "timed out waiting for door");
            std::thread::sleep(POLL);
        }
        host
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn ask_ok(&self, method: &str, params: &Value) -> Value {
        let reply = door::ask(&self.door, method, params)
            .unwrap_or_else(|err| panic!("door {method} failed: {err}"));
        assert!(
            reply.get("error").is_none(),
            "door {method} returned error: {reply}"
        );
        reply["result"].clone()
    }

    fn ask_raw(&self, method: &str, params: &Value) -> Value {
        door::ask(&self.door, method, params)
            .unwrap_or_else(|err| panic!("door {method} failed: {err}"))
    }

    fn install(&self, pack: &str) {
        let out = output_of(
            Command::new(program())
                .args(["install", pack])
                .env(door::DOOR_VAR, &self.door),
        );
        assert!(out.status.success(), "install {pack} failed: {out:?}");
        let reply: Value = serde_json::from_slice(&out.stdout).expect("install JSON");
        assert_eq!(reply["answer"], "done", "install {pack}: {reply}");
    }

    fn call_owner_raw(&self, verb: &str, args_bytes: &[u8], place: &Value) -> Value {
        let id = self.call_seq.fetch_add(1, Ordering::Relaxed);
        let call_name = format!("{verb}-{id}");
        let params = json!({
            "verb": verb,
            "args_raw": hex::encode(args_bytes),
            "place": place,
            "call": call_name,
        });
        let deadline = Instant::now() + HOST_WAIT;
        let mut reply = self.ask_ok("call", &params);
        while reply["answer"] == "held" {
            assert!(
                Instant::now() < deadline,
                "timed out settling held {verb}: {reply}"
            );
            let asks = self.ask_ok(
                "call",
                &json!({"verb": "checkin.open_asks", "args": null, "place": place}),
            );
            for ask in asks["output"].as_array().into_iter().flatten() {
                let yes = json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                });
                let ans = self.ask_ok(
                    "call",
                    &json!({"verb": "checkin.answer", "args": yes, "place": place}),
                );
                assert_eq!(ans["answer"], "done", "checkin.answer: {ans}");
            }
            std::thread::sleep(POLL);
            reply = self.ask_ok("call", &params);
        }
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        reply
    }

    fn call_typed<A: Serialize, R: DeserializeOwned>(
        &self,
        verb: &str,
        args: &A,
        place: &Value,
    ) -> (R, Value) {
        let bytes = postcard::to_allocvec(args).expect("encode postcard args");
        let reply = self.call_owner_raw(verb, &bytes, place);
        let raw_hex = reply["output_raw"].as_str().expect("output_raw hex");
        let raw = hex::decode_vec_any_case(raw_hex).expect("decode output_raw hex");
        let decoded: R = postcard::from_bytes(&raw)
            .unwrap_or_else(|err| panic!("decode {verb} output ({err}): {reply}"));
        (decoded, reply)
    }

    fn call_refused<A: Serialize>(&self, verb: &str, args: &A, place: &Value) -> String {
        let bytes = postcard::to_allocvec(args).expect("encode postcard args");
        let id = self.call_seq.fetch_add(1, Ordering::Relaxed);
        let reply = self.ask_raw(
            "call",
            &json!({
                "verb": verb,
                "args_raw": hex::encode(&bytes),
                "place": place,
                "call": format!("{verb}-{id}"),
            }),
        );
        reply["error"]["data"]["word"]
            .as_str()
            .unwrap_or_else(|| panic!("expected refusal word for {verb}, got {reply}"))
            .to_string()
    }

    fn status(&self) -> Value {
        self.ask_ok("status", &json!({}))
    }

    fn stop(mut self) {
        let reply = self.ask_ok("stop", &json!({}));
        assert_eq!(reply["stopping"], true, "stop reply: {reply}");
        let start = Instant::now();
        while self.child.try_wait().expect("wait host").is_none() {
            assert!(start.elapsed() < HOST_WAIT, "timed out waiting for stop");
            std::thread::sleep(POLL);
        }
        let status = self.child.wait().expect("reap host");
        assert!(status.success(), "oneiron exited non-zero: {status}");
    }
}

impl Drop for HomeHost {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct WorkerSnapshot {
    watcher_pid: u32,
    guest_pid: u32,
    guest_start_ticks: String,
}

fn proc_starttime(pid: u32) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(") ")?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // Field 22 in /proc/<pid>/stat is index 19 after ") " (state is field 3 -> index 0).
    fields.get(19).map(|s| (*s).to_string())
}

fn proc_children_all_tasks(pid: u32) -> Vec<u32> {
    let mut out = BTreeSet::new();
    let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
        return Vec::new();
    };
    for task in tasks.flatten() {
        if let Ok(text) = fs::read_to_string(task.path().join("children")) {
            for word in text.split_whitespace() {
                if let Ok(child_pid) = word.parse::<u32>() {
                    out.insert(child_pid);
                }
            }
        }
    }
    out.into_iter().collect()
}

fn live_neon_workers(host_pid: u32) -> Vec<WorkerSnapshot> {
    let mut found = Vec::new();
    for watcher_pid in proc_children_all_tasks(host_pid) {
        for guest_pid in proc_children_all_tasks(watcher_pid) {
            let cmdline = fs::read(format!("/proc/{guest_pid}/cmdline")).unwrap_or_default();
            if cmdline.starts_with(b"neon-decode\0serve\0")
                && let Some(guest_start_ticks) = proc_starttime(guest_pid)
            {
                found.push(WorkerSnapshot {
                    watcher_pid,
                    guest_pid,
                    guest_start_ticks,
                });
            }
        }
    }
    found.sort();
    found
}

fn run_dir_names(run_root: &Path) -> BTreeSet<String> {
    fs::read_dir(run_root)
        .expect("read run_root")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

fn kill_pid_and_wait_gone(pid: u32) {
    let status = Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .expect("invoke kill -9");
    assert!(status.success(), "kill -9 {pid} failed");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Path::new(&format!("/proc/{pid}")).exists() {
        assert!(Instant::now() < deadline, "pid {pid} did not disappear");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn distinct_gguf_variant(original: &[u8]) -> Vec<u8> {
    let needle = b"Synthetic moon";
    let replacement = b"Synthetic star";
    assert_eq!(needle.len(), replacement.len());
    let pos = original
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("specimen GGUF contains general.name metadata");
    let mut variant = original.to_vec();
    variant[pos..pos + needle.len()].copy_from_slice(replacement);
    assert_ne!(BlobHash::of(&variant), BlobHash::of(original));
    variant
}

fn generate_ask(role: &str, text: &str, seed: &str) -> CallAsked {
    CallAsked {
        bind: Bind::Role(role.into()),
        messages: vec![Message {
            role: Role::User,
            parts: vec![Part::Text {
                text: text.into(),
                signature: None,
            }],
        }],
        tools: Vec::new(),
        params: BTreeMap::from([
            ("temperature".into(), "0".into()),
            ("max_tokens".into(), "6".into()),
            ("seed".into(), seed.into()),
        ]),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    }
}

fn local_model_row(id: &str) -> Model {
    Model {
        id: id.into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 2048,
        max_output_tokens: 32,
        prices: Prices::default(),
        descriptions: [
            "local cpu model".into(),
            "local cpu model".into(),
            "local cpu model".into(),
            "local cpu model".into(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    }
}

#[test]
fn home_vault_runs_local_models_and_keepsake_on_same_persistent_neon_runtime() {
    let Some((stage1, release, gguf)) = neon_fixtures() else {
        return;
    };

    let release_bytes = fs::read(&release).unwrap_or_else(|err| {
        panic!(
            "read NEON_RELEASE at {} (exists={}, parent_exists={}, stage1={} exists={}, gguf={} exists={}, cwd={:?}, m1={:?}): {err}",
            release.display(),
            release.exists(),
            release.parent().is_some_and(Path::exists),
            stage1.display(),
            stage1.exists(),
            gguf.display(),
            gguf.exists(),
            std::env::current_dir(),
            std::env::var_os("M1_PROGRAM"),
        )
    });
    let release_json: Value =
        serde_json::from_slice(&release_bytes).expect("parse NEON_RELEASE JSON");
    let file_a_bytes = fs::read(&gguf).expect("read KEEPSAKE_GGUF");
    // A build record speaks for the binary, not for a model file: where it names no specimen, file A is
    // pinned by its own bytes.
    let specimen_sha256 = release_json["specimen_sha256"]
        .as_str()
        .map_or_else(|| sha256(&file_a_bytes), str::to_owned);
    let file_b_bytes = distinct_gguf_variant(&file_a_bytes);

    let fixture_dir = tempfile::tempdir_in("/tmp").expect("fixture dir");
    let run_root = fixture_dir.path().join("run-root");
    fs::create_dir_all(&run_root).expect("create run_root");

    let file_a_path = fixture_dir.path().join("model-a.gguf");
    let missing_file_path = fixture_dir.path().join("model-missing.gguf");
    fs::write(&file_a_path, &file_a_bytes).expect("write file A");
    fs::write(&missing_file_path, &file_a_bytes).expect("write initial missing-model file");

    let vault = make_vault();
    let owner_id = first_person_id(&vault);
    let place: Value = serde_json::from_str(&door::new_world_place()).expect("world place JSON");

    let host = HomeHost::run(
        &vault,
        &[
            "--local-runtime".into(),
            stage1.display().to_string(),
            "--local-release".into(),
            release.display().to_string(),
            "--local-model".into(),
            format!("local-a={}:{specimen_sha256}", file_a_path.display()),
            "--local-model".into(),
            format!("local-missing={}", missing_file_path.display()),
            "--local-run-root".into(),
            run_root.display().to_string(),
        ],
    );

    host.install("model");
    host.install("local");
    host.install("keepsake");

    // Register local provider (NO remote host, filler = "local", codec = "local") and offers.
    let provider = Provider {
        name: "this-machine".into(),
        filler: Name::new("local"),
        locality: Locality::OnDevice,
        host: None,
        base_path: String::new(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, CODEC_LOCAL.into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 0,
    };
    let (changed, _): (RowsChanged, _) = host.call_typed("model.provider.put", &provider, &place);
    assert_eq!(changed.put, 1);

    let (changed, _): (RowsChanged, _) =
        host.call_typed("model.model.put", &local_model_row("local/model-a"), &place);
    assert_eq!(changed.put, 1);
    let (changed, _): (RowsChanged, _) = host.call_typed(
        "model.model.put",
        &local_model_row("local/model-missing"),
        &place,
    );
    assert_eq!(changed.put, 1);

    let offer_a = Offer {
        name: "offer-local-a".into(),
        model: "local/model-a".into(),
        provider: "this-machine".into(),
        wire_model: "local-a".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let offer_missing = Offer {
        name: "offer-local-missing".into(),
        model: "local/model-missing".into(),
        provider: "this-machine".into(),
        wire_model: "local-missing".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let (changed, _): (RowsChanged, _) = host.call_typed("model.offer.put", &offer_a, &place);
    assert_eq!(changed.put, 1);
    let (changed, _): (RowsChanged, _) = host.call_typed("model.offer.put", &offer_missing, &place);
    assert_eq!(changed.put, 1);

    let season = Season {
        name: "latest".into(),
        roles: BTreeMap::from([
            ("local-a".into(), vec!["offer-local-a".into()]),
            (
                "fallback".into(),
                vec!["offer-local-missing".into(), "offer-local-a".into()],
            ),
        ]),
        replaced: None,
    };
    let (changed, _): (RowsChanged, _) = host.call_typed("model.season.put", &season, &place);
    assert_eq!(changed.put, 1);

    let (reported, _): (RowsChanged, _) = host.call_typed("model.here.report", &(), &place);
    assert_eq!(reported.put, 1);

    // Propose File B into keepsake in the same Home vault.
    let propose = ProposalArgs {
        name: "Vault Keepsake B".into(),
        parents: vec![owner_id],
        corpus_hash: BlobHash::of(b"host-local-models-corpus"),
        items: 1,
        file: ProposalFile {
            name: MODEL_FILE_NAME.into(),
            hash: BlobHash::of(&file_b_bytes),
            size: file_b_bytes.len() as u64,
            bytes: file_b_bytes.clone(),
        },
        stated: None,
        run: None,
    };
    let (kept, _): (Reply, _) = host.call_typed("keepsake.propose", &propose, &place);
    assert_eq!(kept.state, ReplyState::Kept);
    let keepsake_id = kept.id;

    assert!(
        live_neon_workers(host.pid()).is_empty(),
        "no worker process should exist before first inference call"
    );

    // -------------------------------------------------------------------------
    // 1. Ordinary local model call (File A) via model-routing -> neon-decode here at no cost.
    // -------------------------------------------------------------------------
    let (ans_a1, reply_a1): (CallAnswered, _) = host.call_typed(
        "model.generate",
        &generate_ask("local-a", "moon", "7"),
        &place,
    );
    assert_eq!(ans_a1.served.offer, "offer-local-a");
    assert_eq!(ans_a1.served.model, "local/model-a");
    assert_eq!(ans_a1.served.locality, Locality::OnDevice);
    assert_eq!(ans_a1.served.cost, None);
    assert_eq!(ans_a1.served.model_answered, None);
    assert_eq!(ans_a1.parts.len(), 1);
    assert!(matches!(ans_a1.parts[0], Part::Text { .. }));
    assert!(
        ans_a1.usage.is_some_and(|u| u.output.total >= 1),
        "usage must report generated tokens: {ans_a1:?}"
    );
    assert_eq!(reply_a1["receipt"]["word"], "model.served");

    let workers_after_a1 = live_neon_workers(host.pid());
    assert_eq!(
        workers_after_a1.len(),
        1,
        "file A must start exactly one persistent neon-decode worker: {workers_after_a1:?}"
    );
    let worker_a = workers_after_a1[0].clone();
    assert_eq!(run_dir_names(&run_root).len(), 1);

    // -------------------------------------------------------------------------
    // 2. `keepsake.talk` (File B) through the exact same host `model.slot` runtime.
    // -------------------------------------------------------------------------
    let talk_b1 = TalkArgs {
        id: keepsake_id,
        text: "moon".into(),
        temperature: 0.0,
        top_k: 5,
        top_p: 1.0,
        max_output_tokens: 6,
        seed: 11,
        n: 2,
    };
    let (branches_b1, _): (BranchesReply, _) = host.call_typed("keepsake.talk", &talk_b1, &place);
    assert_eq!(branches_b1.id, keepsake_id);
    assert_eq!(branches_b1.branches.len(), 2);
    assert_eq!(branches_b1.branches[0].seed, 11);
    assert_eq!(branches_b1.branches[1].seed, 12);
    assert!(matches!(
        branches_b1.branches[0].finish,
        KeepsakeFinish::Stop | KeepsakeFinish::Length
    ));

    let workers_after_b1 = live_neon_workers(host.pid());
    assert_eq!(
        workers_after_b1.len(),
        2,
        "distinct files A and B must each hold one active supervised worker: {workers_after_b1:?}"
    );
    assert!(workers_after_b1.contains(&worker_a));
    let worker_b = workers_after_b1
        .iter()
        .find(|w| **w != worker_a)
        .expect("worker B present")
        .clone();
    let dirs_before_reuse = run_dir_names(&run_root);
    assert_eq!(dirs_before_reuse.len(), 2);

    // -------------------------------------------------------------------------
    // 3. Persistent loaded workers: second calls for BOTH file A and file B spawn ZERO workers.
    // -------------------------------------------------------------------------
    let (ans_a2, _): (CallAnswered, _) = host.call_typed(
        "model.generate",
        &generate_ask("local-a", "star", "19"),
        &place,
    );
    assert_eq!(ans_a2.served.offer, "offer-local-a");
    assert_eq!(ans_a2.served.locality, Locality::OnDevice);
    assert_eq!(ans_a2.served.cost, None);
    assert_eq!(
        live_neon_workers(host.pid()),
        workers_after_b1,
        "second call for file A must reuse already-loaded worker with zero new process starts"
    );
    assert_eq!(run_dir_names(&run_root), dirs_before_reuse);

    let talk_b2 = TalkArgs {
        id: keepsake_id,
        text: "star".into(),
        temperature: 0.0,
        top_k: 5,
        top_p: 1.0,
        max_output_tokens: 4,
        seed: 23,
        n: 1,
    };
    let (branches_b2, _): (BranchesReply, _) = host.call_typed("keepsake.talk", &talk_b2, &place);
    assert_eq!(branches_b2.branches.len(), 1);
    assert_eq!(branches_b2.branches[0].seed, 23);
    assert_eq!(
        live_neon_workers(host.pid()),
        workers_after_b1,
        "second call for file B must reuse already-loaded worker with zero new process starts"
    );
    assert_eq!(run_dir_names(&run_root), dirs_before_reuse);

    // -------------------------------------------------------------------------
    // 4. Crash recovery: kill running worker -> vault stays up -> next call restarts & succeeds.
    // -------------------------------------------------------------------------
    kill_pid_and_wait_gone(worker_a.guest_pid);
    assert!(
        host.status()["vault"].is_string(),
        "vault must stay running after worker crash"
    );
    let after_kill_a = live_neon_workers(host.pid());
    assert_eq!(
        after_kill_a,
        vec![worker_b.clone()],
        "worker B must stay alive when worker A dies"
    );

    let (ans_a3, _): (CallAnswered, _) = host.call_typed(
        "model.generate",
        &generate_ask("local-a", "dawn", "31"),
        &place,
    );
    assert_eq!(ans_a3.served.offer, "offer-local-a");
    assert_eq!(ans_a3.served.locality, Locality::OnDevice);
    assert_eq!(ans_a3.served.cost, None);

    let workers_after_restart_a = live_neon_workers(host.pid());
    assert_eq!(workers_after_restart_a.len(), 2);
    assert!(workers_after_restart_a.contains(&worker_b));
    let worker_a2 = workers_after_restart_a
        .iter()
        .find(|w| **w != worker_b)
        .expect("restarted worker A")
        .clone();
    assert_ne!(worker_a2.guest_pid, worker_a.guest_pid);

    // Also prove crash recovery for worker B (`keepsake.talk`).
    kill_pid_and_wait_gone(worker_b.guest_pid);
    assert!(host.status()["vault"].is_string());
    let (branches_b3, _): (BranchesReply, _) = host.call_typed("keepsake.talk", &talk_b2, &place);
    assert_eq!(branches_b3.branches.len(), 1);
    let workers_after_restart_b = live_neon_workers(host.pid());
    assert_eq!(workers_after_restart_b.len(), 2);
    assert!(workers_after_restart_b.contains(&worker_a2));
    let worker_b2 = workers_after_restart_b
        .iter()
        .find(|w| **w != worker_a2)
        .expect("restarted worker B")
        .clone();
    assert_ne!(worker_b2.guest_pid, worker_b.guest_pid);

    // -------------------------------------------------------------------------
    // 5. Missing model file fallback (`slot_failure.rs`) -> offer walk cleanly tries next offer.
    // -------------------------------------------------------------------------
    fs::remove_file(&missing_file_path).expect("delete missing-model file from disk");

    let (fallback_ans, _): (CallAnswered, _) = host.call_typed(
        "model.generate",
        &generate_ask("fallback", "moon", "41"),
        &place,
    );
    assert_eq!(
        fallback_ans.served.offer, "offer-local-a",
        "walk must fall back to offer-local-a when offer-local-missing's file is absent"
    );
    assert_eq!(fallback_ans.served.locality, Locality::OnDevice);
    assert_eq!(fallback_ans.served.cost, None);
    assert!(
        fallback_ans.served.passed_over.contains(&PassedOver {
            offer: "offer-local-missing".into(),
            why: Unable::Failed(FailureClass::NotSent),
        }),
        "missing model must hand on via FailureClass::NotSent: {:?}",
        fallback_ans.served.passed_over
    );

    // Clear cooldown on offer-local-missing and verify the direct structured `slot_failure.rs` answer.
    let (_cleared, _): (RowsChanged, _) = host.call_typed(
        "model.cooldown.clear",
        &Named {
            name: "offer-local-missing".into(),
        },
        &place,
    );
    let (attempt_ans, _): (AttemptAnswered, _) = host.call_typed(
        "model.attempt.free",
        &AttemptAsked {
            offer: "offer-local-missing".into(),
            kind: CallKind::Generate,
            call: generate_ask("fallback", "moon", "43"),
            ends_when_held: false,
        },
        &place,
    );
    assert!(
        matches!(
            &attempt_ans.answer,
            SlotAnswer::Failed(failure)
                if failure.class == FailureClass::NotSent && failure.detail == "local.not_ready"
        ),
        "expected structured slot_failure.rs NotSent/local.not_ready, got {:?}",
        attempt_ans.answer
    );

    // After a fresh `model.here.report`, the absent file is no longer reported ready.
    let (_re_reported, _): (RowsChanged, _) = host.call_typed("model.here.report", &(), &place);
    let (shown, _): (OffersShownOnRoutes, _) = host.call_typed(
        "model.offers",
        &OffersAsked {
            bind: Bind::Role("fallback".into()),
            kind: CallKind::Generate,
        },
        &place,
    );
    assert_eq!(shown.offers.able.len(), 1);
    assert_eq!(shown.offers.able[0].offer, "offer-local-a");
    assert!(shown.offers.unable.contains(&PassedOver {
        offer: "offer-local-missing".into(),
        why: Unable::NotReadyHere,
    }));

    // Clean teardown removes every worker process and private run directory.
    let host_pid = host.pid();
    host.stop();
    assert!(
        live_neon_workers(host_pid).is_empty(),
        "no neon-decode worker may survive host shutdown"
    );
    assert!(
        run_dir_names(&run_root).is_empty(),
        "run_root must be empty after clean host shutdown"
    );
}

#[test]
fn tampered_or_missing_runtime_registers_no_model_slot_port() {
    let dir = tempfile::tempdir_in("/tmp").expect("tamper dir");
    let fake_exe = dir.path().join("neon-decode");
    let fake_release = dir.path().join("RELEASE-RECORD.json");

    if let Some((stage1, release, gguf)) = neon_fixtures() {
        let mut tampered = fs::read(&stage1).unwrap_or_else(|err| {
            panic!(
                "read NEON_STAGE1 at {} (exists={}, parent_exists={}, release={} exists={}, gguf={} exists={}, cwd={:?}): {err}",
                stage1.display(),
                stage1.exists(),
                stage1.parent().is_some_and(Path::exists),
                release.display(),
                release.exists(),
                gguf.display(),
                gguf.exists(),
                std::env::current_dir(),
            )
        });
        tampered[0] ^= 0xff;
        fs::write(&fake_exe, &tampered).expect("write tampered executable");
        fs::copy(&release, &fake_release).expect("copy release record");
    } else {
        fs::write(&fake_exe, b"not-the-approved-binary").expect("write mismatched exe");
        fs::write(
            &fake_release,
            serde_json::to_vec(&json!({
                "sha256": "0".repeat(64),
                "runtime": "neon-decode/0.1.0/test",
                "features": "mini",
                "backend": "cpu",
                "library_version": "f32/1",
                "kernel_sha256": "0".repeat(64),
            }))
            .unwrap(),
        )
        .expect("write release record");
    }

    let vault = make_vault();
    let owner_id = first_person_id(&vault);
    let place: Value = serde_json::from_str(&door::new_world_place()).expect("world place JSON");

    let host = HomeHost::run(
        &vault,
        &[
            "--local-runtime".into(),
            fake_exe.display().to_string(),
            "--local-release".into(),
            fake_release.display().to_string(),
        ],
    );
    host.install("model");
    host.install("local");
    host.install("keepsake");

    let mut minimal_gguf = b"GGUF\x03\x00\x00\x00".to_vec();
    minimal_gguf.extend_from_slice(b"unverified-runtime-check");
    let propose = ProposalArgs {
        name: "Unavailable Check".into(),
        parents: vec![owner_id],
        corpus_hash: BlobHash::of(b"unavailable-corpus"),
        items: 1,
        file: ProposalFile {
            name: MODEL_FILE_NAME.into(),
            hash: BlobHash::of(&minimal_gguf),
            size: minimal_gguf.len() as u64,
            bytes: minimal_gguf,
        },
        stated: None,
        run: None,
    };
    let (kept, _): (Reply, _) = host.call_typed("keepsake.propose", &propose, &place);
    assert_eq!(kept.state, ReplyState::Kept);

    let talk = TalkArgs {
        id: kept.id,
        text: "hello".into(),
        temperature: 0.0,
        top_k: 0,
        top_p: 1.0,
        max_output_tokens: 4,
        seed: 1,
        n: 1,
    };
    let word = host.call_refused("keepsake.talk", &talk, &place);
    assert_eq!(
        word, "gate.not_available_here",
        "mismatched runtime hash must register no model.slot port"
    );

    let provider = Provider {
        name: "this-machine".into(),
        filler: Name::new("local"),
        locality: Locality::OnDevice,
        host: None,
        base_path: String::new(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, CODEC_LOCAL.into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 0,
    };
    let (_c, _): (RowsChanged, _) = host.call_typed("model.provider.put", &provider, &place);
    let (_c, _): (RowsChanged, _) =
        host.call_typed("model.model.put", &local_model_row("local/model-a"), &place);
    let (_c, _): (RowsChanged, _) = host.call_typed(
        "model.offer.put",
        &Offer {
            name: "offer-local-a".into(),
            model: "local/model-a".into(),
            provider: "this-machine".into(),
            wire_model: "local-a".into(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Free,
        },
        &place,
    );
    let (_c, _): (RowsChanged, _) = host.call_typed(
        "model.season.put",
        &Season {
            name: "latest".into(),
            roles: BTreeMap::from([("local-a".into(), vec!["offer-local-a".into()])]),
            replaced: None,
        },
        &place,
    );
    let (_c, _): (RowsChanged, _) = host.call_typed("model.here.report", &(), &place);
    let (shown, _): (OffersShownOnRoutes, _) = host.call_typed(
        "model.offers",
        &OffersAsked {
            bind: Bind::Role("local-a".into()),
            kind: CallKind::Generate,
        },
        &place,
    );
    assert!(shown.offers.able.is_empty());
    assert!(shown.offers.unable.contains(&PassedOver {
        offer: "offer-local-a".into(),
        why: Unable::NotReadyHere,
    }));

    host.stop();
}
