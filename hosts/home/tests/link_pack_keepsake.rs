//! Linking `keepsake` in Home makes it available for installation at the tail of `linked()`,
//! leaves every vault inert before the Owner installs it, introduces no Home hook interference,
//! and supports a real propose/read/yes round-trip once installed (without installing `model`).

#[path = "../src/linked.rs"]
mod linked;

use core_pack_api::HookAt;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use host_node::door;
use pack_keepsake::custody::MODEL_FILE_NAME;
use pack_keepsake::verbs;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const HOST_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);

const PRIOR_LINKED_PREFIX: &[&str] = &[
    "talk",
    "notes",
    "recall",
    "consolidate",
    "dreamer",
    "model",
    "wire_chat",
    "extract",
    "agentdef",
    "loop",
    "tasks",
    "program",
    "git",
    "codemode",
    "code",
    "workspace",
    "board",
    "lens",
    "views",
    "artifacts",
    "plan",
    "wire_responses",
    "wire_messages",
    "library",
    "budget",
    "gpu",
    "linux-scope",
    "dispatch",
    "fold",
];

fn make_vault() -> Machine {
    let vault = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(vault.data())
            .arg(vault.keys())
            .args(["--first-person", "Alice"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    vault
}

fn first_person_id(vault: &Machine) -> Id {
    let rows = vault.stored_rows();
    for (key, row) in rows {
        if key.table.as_str() == "memory.entity" && row.kind.as_str() == "people.person" {
            return Id::from_stored(&key.key).expect("person entity key holds Id");
        }
    }
    panic!("vault has no people.person entity row");
}

fn assert_zero_keepsake_rows(vault: &Machine) {
    let rows = vault.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    for (key, row) in rows {
        let table = key.table.as_str();
        let kind = row.kind.as_str();
        assert!(
            !table.starts_with("keepsake.") && !kind.starts_with("keepsake."),
            "unexpected keepsake row: table {table}, kind {kind}"
        );
    }
}

fn gguf_v3(tag: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + tag.len());
    bytes.extend_from_slice(b"GGUF");
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(tag);
    bytes
}

struct Host {
    child: Child,
    door: PathBuf,
}

impl Host {
    fn run(vault: &Machine) -> Self {
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(vault.data())
            .arg(vault.keys())
            .stdout(Stdio::null())
            .spawn()
            .expect("start oneiron");
        let mut host = Self {
            child,
            door: door::door_in(&vault.keys()),
        };
        let start = Instant::now();
        while UnixStream::connect(&host.door).is_err() {
            assert_eq!(host.child.try_wait().unwrap(), None, "host exited early");
            assert!(start.elapsed() < HOST_WAIT, "waiting for the door");
            std::thread::sleep(POLL);
        }
        host
    }

    fn client(&self, args: &[&str], exit: i32) -> Value {
        let out = output_of(
            Command::new(PROGRAM)
                .args(args)
                .env(door::DOOR_VAR, &self.door),
        );
        assert_eq!(out.status.code(), Some(exit), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).expect("oneiron answers in JSON")
    }

    fn done(&self, args: &[&str]) -> Value {
        let reply = self.client(args, 0);
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }

    fn stop(mut self) {
        assert_eq!(self.client(&["stop"], 0)["stopping"], true);
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "host exited with {status}");
                return;
            }
            assert!(start.elapsed() < HOST_WAIT, "waiting for host exit");
            std::thread::sleep(POLL);
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn home_links_keepsake_once_at_tail_with_no_matching_hook_patterns() {
    let home = linked::linked();
    let names: Vec<&str> = home.compiled.iter().map(|d| d.name.as_str()).collect();
    assert!(
        names.starts_with(PRIOR_LINKED_PREFIX),
        "prior linked prefix must be preserved: {names:?}"
    );
    assert_eq!(names.last().copied(), Some("keepsake"));
    assert_eq!(
        names.iter().filter(|n| **n == "keepsake").count(),
        1,
        "keepsake must appear exactly once"
    );

    let mut probe_verbs = BTreeSet::from([
        verbs::LIST,
        verbs::READ,
        verbs::PROPOSE,
        verbs::YES,
        verbs::NO,
        Name::new("keepsake.talk"),
        Name::new("keepsake.probe"),
    ]);
    probe_verbs.extend(
        pack_keepsake::declaration()
            .verbs
            .into_iter()
            .map(|v| v.name),
    );
    let core = core_gate::tables::core_decl().expect("core declaration");
    for decl in std::iter::once(&core).chain(home.compiled.iter()) {
        for hook in &decl.hooks {
            let selector = match &hook.at {
                HookAt::Before(verb_selector) | HookAt::After(verb_selector) => verb_selector,
                HookAt::Host { .. } => continue,
            };
            for pattern in &selector.verbs {
                for verb in &probe_verbs {
                    assert!(
                        !pattern.matches(verb),
                        "linked hook {} in {} matches keepsake verb {} via {:?}",
                        hook.name,
                        decl.name,
                        verb,
                        pattern
                    );
                }
            }
        }
    }
}

#[test]
fn keepsake_is_inert_until_installed_and_round_trips_in_vault_a_alone() {
    let vault_a = make_vault();
    let vault_b = make_vault();
    let owner_a = first_person_id(&vault_a);

    assert_zero_keepsake_rows(&vault_a);
    assert_zero_keepsake_rows(&vault_b);

    let place = door::new_world_place();
    let sample_bytes = gguf_v3(b"home-link-round-trip");
    let sample_hash = BlobHash::of(&sample_bytes);
    let corpus_hash = BlobHash::of(b"home-link-corpus");

    // 1. Before install: linked at tail, every keepsake.* verb refused `gate.no_such_verb`,
    //    zero keepsake.* rows written.
    let host_a = Host::run(&vault_a);
    let linked = door::ask(&host_a.door, "linked", &json!({})).expect("linked packs");
    let names: Vec<&str> = linked["result"]["packs"]
        .as_array()
        .expect("packs array")
        .iter()
        .map(|p| p["name"].as_str().expect("pack name"))
        .collect();
    assert!(names.starts_with(PRIOR_LINKED_PREFIX));
    assert_eq!(names.last().copied(), Some("keepsake"));
    assert_eq!(names.iter().filter(|n| **n == "keepsake").count(), 1);

    let propose_json = json!({
        "name": "Home Keepsake",
        "parents": [owner_a.to_hex()],
        "corpus_hash": corpus_hash.to_hex(),
        "items": 9u64,
        "file": {
            "name": MODEL_FILE_NAME,
            "hash": sample_hash.to_hex(),
            "size": sample_bytes.len() as u64,
            "bytes": sample_bytes,
        }
    })
    .to_string();
    let which_json = json!({"id": owner_a.to_hex()}).to_string();
    let vote_json = json!({"id": owner_a.to_hex(), "words": ""}).to_string();

    for (verb, args) in [
        ("keepsake.list", "{}"),
        ("keepsake.read", which_json.as_str()),
        ("keepsake.propose", propose_json.as_str()),
        ("keepsake.yes", vote_json.as_str()),
        ("keepsake.no", vote_json.as_str()),
    ] {
        let refused = host_a.client(&["call", verb, args, "--place", &place], 1);
        assert_eq!(
            refused["data"]["word"], "gate.no_such_verb",
            "{verb} before install: {refused}"
        );
    }
    host_a.stop();
    assert_zero_keepsake_rows(&vault_a);

    // 2. Install `keepsake` in vault A (do NOT install `model`). Zero keepsake.* rows on install.
    let host_a = Host::run(&vault_a);
    let installed = host_a.done(&["install", "keepsake"]);
    assert_eq!(installed["answer"], "done");
    let empty_list = host_a.done(&["call", "keepsake.list", "{}", "--place", &place]);
    assert_eq!(empty_list["output"]["items"], json!([]));
    host_a.stop();
    assert_zero_keepsake_rows(&vault_a);

    // 3. Vault B remains completely inert.
    let host_b = Host::run(&vault_b);
    let b_refused = host_b.client(&["call", "keepsake.list", "{}", "--place", &place], 1);
    assert_eq!(
        b_refused["data"]["word"], "gate.no_such_verb",
        "{b_refused}"
    );
    host_b.stop();
    assert_zero_keepsake_rows(&vault_b);

    // 4. Real propose -> read -> yes -> read/list round-trip in vault A.
    let host_a = Host::run(&vault_a);
    let proposed = host_a.done(&["call", "keepsake.propose", &propose_json, "--place", &place]);
    assert_eq!(proposed["output"]["state"], "kept");
    let keepsake_id = proposed["output"]["id"]
        .as_str()
        .expect("keepsake id")
        .to_string();

    let id_json = json!({"id": keepsake_id}).to_string();
    let read_proposed = host_a.done(&["call", "keepsake.read", &id_json, "--place", &place]);
    assert_eq!(read_proposed["output"]["summary"]["state"], "kept");
    assert_eq!(
        read_proposed["output"]["summary"]["made"],
        json!({"outside": owner_a.to_hex()})
    );
    assert_eq!(read_proposed["output"]["keeper"], owner_a.to_hex());
    let kept_at = &read_proposed["output"]["kept_at"];
    assert!(kept_at.is_u64());
    assert_eq!(*kept_at, read_proposed["output"]["proposed_at"]);
    assert_eq!(read_proposed["output"]["decisions"], json!([]));
    assert_eq!(read_proposed["output"]["agreed"], json!([]));
    assert_eq!(read_proposed["output"]["words"], "");
    assert!(read_proposed["output"]["file"].get("bytes").is_none());
    assert_eq!(
        read_proposed["output"]["file"]["hash"],
        sample_hash.to_hex()
    );

    let words = "  Yes, keep this one.\n";
    let decision_json = json!({
        "id": keepsake_id,
        "words": words,
    })
    .to_string();
    let kept = host_a.done(&["call", "keepsake.yes", &decision_json, "--place", &place]);
    assert_eq!(kept["output"]["id"], keepsake_id);
    assert_eq!(kept["output"]["state"], "kept");

    let read_kept = host_a.done(&["call", "keepsake.read", &id_json, "--place", &place]);
    assert_eq!(read_kept["output"]["summary"]["state"], "kept");
    assert_eq!(read_kept["output"]["agreed"], json!([owner_a.to_hex()]));
    assert_eq!(read_kept["output"]["kept_at"], *kept_at);
    assert_eq!(read_kept["output"]["words"], words);
    let decisions = read_kept["output"]["decisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0]["parent"], owner_a.to_hex());
    assert_eq!(decisions[0]["yes"], true);
    assert_eq!(decisions[0]["words"], words);
    assert!(decisions[0]["at"].is_u64());
    assert_eq!(
        read_kept["output"]["summary"]["date"],
        read_kept["output"]["kept_at"]
    );

    let listed = host_a.done(&["call", "keepsake.list", "{}", "--place", &place]);
    assert_eq!(listed["output"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["output"]["items"][0]["id"], keepsake_id);
    assert_eq!(listed["output"]["items"][0]["state"], "kept");
    host_a.stop();
}
