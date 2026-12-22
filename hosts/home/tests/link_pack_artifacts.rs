//! Home links artifacts, but the Owner enables its verbs one vault at a time.

use core_pack_api::base::fingerprint::Id;
use host_home as _;
use host_node::door;
use pack_artifacts::forms::{BytesRead, FileSeen, ListAsked, ReadAsked, Upload, Uploaded};
use proofs_host::{Machine, output_of};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const HOST_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);
const LIST: ListAsked = ListAsked {
    after: None,
    count: 10,
};
const LINKED_PREFIX: &[&str] = &[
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
];

fn make() -> Machine {
    let vault = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(vault.data())
            .arg(vault.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    vault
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

    fn call<T: DeserializeOwned>(&self, verb: &str, args: &impl Serialize) -> T {
        let raw = serde_json::to_string(args).expect("arguments as JSON");
        let mut reply = self.client(&["call", verb, &raw], 0);
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        serde_json::from_value(reply["output"].take()).expect("typed output")
    }

    fn stop(mut self) {
        assert_eq!(self.client(&["stop"], 0)["stopping"], true);
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "host exited with {status}");
                return;
            }
            assert!(start.elapsed() < HOST_WAIT, "waiting for the host to exit");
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

fn assert_linked_but_inert(vault: &Machine) {
    let host = Host::run(vault);
    let linked = door::ask(&host.door, "linked", &json!({})).expect("linked packs");
    let names: Vec<_> = linked["result"]["packs"]
        .as_array()
        .expect("pack list")
        .iter()
        .map(|pack| pack["name"].as_str().expect("pack name"))
        .collect();
    assert!(names.starts_with(LINKED_PREFIX), "linked: {names:?}");

    let args = serde_json::to_string(&LIST).unwrap();
    let refused = host.client(&["call", "artifacts.list", &args], 1);
    assert_eq!(refused["data"]["word"], "gate.no_such_verb", "{refused}");
    host.stop();

    let rows = vault.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    for (key, row) in rows {
        let table = key.table.as_str();
        let kind = row.kind.as_str();
        assert!(
            !table.starts_with("artifacts.") && !kind.starts_with("artifacts."),
            "unexpected row before install: table {table}, kind {kind}"
        );
    }
}

fn upload(host: &Host, file: Option<Id>, bytes: &[u8]) -> Uploaded {
    let args = Upload {
        file,
        name: "garden.txt".into(),
        media_type: "text/plain".into(),
        bytes: bytes.to_vec(),
        fork_from: None,
        made_from: None,
    };
    let uploaded: Uploaded = host.call("artifacts.upload", &args);
    assert!(uploaded.new_version, "{uploaded:?}");
    uploaded
}

#[test]
fn artifacts_is_inert_until_installed_in_this_vault() {
    let vault_a = make();
    assert_linked_but_inert(&vault_a);

    let a = Host::run(&vault_a);
    let install = a.client(&["install", "artifacts"], 0);
    assert_eq!(install["answer"], "done", "{install}");

    let first = upload(&a, None, b"seeds");
    assert_eq!(first.version, 1);
    let second = upload(&a, Some(first.file), b"sprouts");
    assert_eq!((second.file, second.version), (first.file, 2));
    let last = b"flowers";
    let third = upload(&a, Some(first.file), last);
    assert_eq!((third.file, third.version), (first.file, 3));

    let files: Vec<FileSeen> = a.call("artifacts.list", &LIST);
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].file, first.file);
    assert_eq!(files[0].head, Some(3));

    let read = ReadAsked {
        artifact: pack_artifacts::file_key(first.file),
        version: None,
        from: 0,
        len: None,
    };
    let head: BytesRead = a.call("artifacts.read", &read);
    assert_eq!(head.version, 3);
    assert_eq!(head.bytes, last);

    let vault_b = make();
    assert_linked_but_inert(&vault_b);
    a.stop();
}
