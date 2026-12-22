//! The stock program links lens, but only an Owner install in this vault enables it.

use host_home as _;
use host_node::door;
use pack_lens::forms::Listed;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const LIST: &[&str] = &[
    "call",
    "lens.list",
    r#"{"slot":{"pack":"notes","view":"inbox"},"after":null,"count":10}"#,
];
const HOST_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);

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

    fn done(&self, args: &[&str]) -> Value {
        let reply = self.client(args, 0);
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }

    fn commit(&self) -> u64 {
        self.client(&["status"], 0)["commit"]
            .as_u64()
            .expect("vault commit")
    }

    fn assert_list_refused(&self) {
        let reply = self.client(LIST, 1);
        assert_eq!(reply["data"]["word"], "gate.no_such_verb", "{reply}");
        assert_eq!(reply["data"].get("receipt"), Some(&Value::Null), "{reply}");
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

fn assert_lens_linked(host: &Host) {
    let previous = [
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
    ];
    let linked = door::ask(&host.door, "linked", &json!({})).expect("linked packs");
    let names: Vec<_> = linked["result"]["packs"]
        .as_array()
        .expect("pack list")
        .iter()
        .map(|pack| pack["name"].as_str().expect("pack name"))
        .collect();
    assert!(names.starts_with(&previous), "linked: {names:?}");
    assert_eq!(
        names.get(previous.len()),
        Some(&"lens"),
        "linked: {names:?}"
    );
}

fn assert_no_lens_rows(vault: &Machine) {
    let rows = vault.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    for (key, row) in rows {
        let table = key.table.as_str();
        let kind = row.kind.as_str();
        assert!(
            !table.starts_with("lens.") && !kind.starts_with("lens."),
            "unexpected row before install: table {table}, kind {kind}"
        );
    }
}

#[test]
fn lens_is_inert_until_installed_in_this_vault() {
    let vault_a = make();
    let a = Host::run(&vault_a);
    assert_lens_linked(&a);
    let before = a.commit();
    a.assert_list_refused();
    assert_eq!(a.commit(), before, "the refused call wrote nothing");
    // The Store can only be scanned after closing the host, before installing lens.
    a.stop();
    assert_no_lens_rows(&vault_a);

    let a = Host::run(&vault_a);
    a.done(&["install", "lens"]);
    let answer = a.done(LIST);
    let listed: Listed =
        serde_json::from_value(answer["output"].clone()).expect("lens.list output");
    assert!(listed.versions.is_empty(), "{listed:?}");
    assert!(!listed.more, "{listed:?}");

    let vault_b = make();
    let b = Host::run(&vault_b);
    b.assert_list_refused();
    b.stop();
    a.stop();
}
