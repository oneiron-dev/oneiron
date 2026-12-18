//! Attach uses the supplied seats socket even with a working Owner door in the environment.
use core_gate::commit::read_receipt;
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::{fs::symlink, net::UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

fn oneiron(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
    cmd.env_clear().env("HOME", home).current_dir(home);
    cmd
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn serve(machine: &Machine, seats: &Path) -> Server {
    let child = oneiron(machine.folder())
        .arg("run")
        .arg(machine.data())
        .arg(machine.keys())
        .arg("--seats")
        .arg(seats)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut server = Server(child);
    let start = Instant::now();
    while UnixStream::connect(seats).is_err() {
        assert!(server.0.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(20));
    }
    server
}

fn attach(machine: &Machine, vault: &Path, wanted: &str) -> Output {
    output_of(
        oneiron(machine.folder())
            .env(door::DOOR_VAR, door::door_in(&machine.keys()))
            .args(["host", "init", "--attach"])
            .arg(vault)
            .args(["--vault-id", wanted]),
    )
}

fn entries(folder: &Path) -> BTreeSet<PathBuf> {
    fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect()
}

fn check_refusals(machine: &Machine, id: &str, wrong: &str) {
    let refused = |vault: &Path, wanted| {
        let out = attach(machine, vault, wanted);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    };
    let home = machine.folder();
    let vault = machine.data();
    let other = home.join("other");
    let before = (entries(home), entries(&vault));
    refused(&vault, wrong);
    refused(vault.strip_prefix(home).unwrap(), id);
    refused(&other, id);
    assert_eq!((entries(home), entries(&vault)), before);

    fs::create_dir(&other).unwrap();
    refused(&other, id);
    assert!(entries(&other).is_empty());
    let link = other.join("seats-door");
    symlink(vault.join("seats-door"), &link).unwrap();
    let before = entries(home);
    refused(&other, id);
    assert_eq!(entries(home), before);
    assert_eq!(entries(&other), BTreeSet::from([link.clone()]));
    assert_eq!(fs::read_link(link).unwrap(), vault.join("seats-door"));
}

fn owner_call(owner: &Path, verb: &str, args: Value) -> Value {
    let mut reply = door::ask(owner, "call", &json!({"verb": verb, "args": args})).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].take()
}

fn enrol(owner: &Path, vault: &Value, key: &Path) -> Value {
    let invite = owner_call(
        owner,
        "people.invite",
        json!({"kind": "Human", "label": "Mia", "lasts": 86_400_000,
            "by_link": false, "asks_account": false}),
    );
    owner_call(
        owner,
        "people.accept",
        json!({"invitation": invite["invitation"]}),
    );
    let actor = json!({"kind": "Person", "id": invite["person"]});
    owner_call(
        owner,
        "grant.give_role",
        json!({"holder": actor, "role": "member", "reach": "Vault"}),
    );
    let args = OwnKey::make(key).unwrap().enrol_args(
        serde_json::from_value(vault.clone()).unwrap(),
        serde_json::from_value(invite["person"].clone()).unwrap(),
    );
    let params = json!({"verb": "people.enrol_key", "args": args, "call": "enrol Mia"});
    let mut reply = door::ask(owner, "call", &params).unwrap();
    if reply["result"]["answer"] == "held" {
        let asks = owner_call(owner, "checkin.open_asks", Value::Null);
        let [ask] = asks.as_array().unwrap().as_slice() else {
            panic!("expected only the enrolment: {asks}");
        };
        owner_call(
            owner,
            "checkin.answer",
            json!({"ask": ask["ask"], "effect": ask["effect"],
                "reply": "ApproveOnce", "proof": "ConfirmByHand"}),
        );
        let start = Instant::now();
        while reply["result"]["answer"] == "held" {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(50));
            reply = door::ask(owner, "call", &params).unwrap();
        }
    }
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    actor
}

#[test]
fn attach_reuses_only_the_matching_serving_vault() {
    let machine = Machine::new();
    let owner = door::door_in(&machine.keys());
    let seats = machine.data().join("seats-door");
    let mut server = serve(&machine, &seats);
    let status = door::ask(&owner, "status", &json!({})).unwrap();
    let vault = &status["result"]["vault"];
    let id = vault.as_str().unwrap();
    check_refusals(&machine, id, status["result"]["machine"].as_str().unwrap());

    let out = attach(&machine, &machine.data(), id);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let line = String::from_utf8(out.stdout).unwrap();
    assert_eq!(line, format!("{}\n", seats.display()));
    assert!(server.0.try_wait().unwrap().is_none());

    let key = machine.folder().join("caller");
    let actor = enrol(&owner, vault, &key);
    let call = output_of(
        oneiron(machine.folder())
            .env(door::DOOR_VAR, line.strip_suffix('\n').unwrap())
            .arg("--as")
            .arg(key)
            .args(["call", "people.read_own", "null"]),
    );
    assert!(call.status.success(), "{call:?}");
    let answer: Value = serde_json::from_slice(&call.stdout).unwrap();
    assert_eq!(answer["answer"], "done");
    assert_eq!(answer["output"], actor["id"]);
    assert_eq!(answer["receipt"]["actor"], actor);
    assert_eq!(answer["receipt"]["machine"], status["result"]["machine"]);
    assert!(server.0.try_wait().unwrap().is_none());

    // Stop the original process before reading its durable receipt.
    let stop = door::ask(&owner, "stop", &json!({})).unwrap();
    assert_eq!(stop["result"]["stopping"], true);
    assert!(server.0.wait().unwrap().success());
    let receipt = serde_json::from_value(answer["receipt"]["id"].clone()).unwrap();
    let stored = read_receipt(&machine.closed_store().snapshot(), &receipt).unwrap();
    assert_eq!(json!(stored), answer["receipt"]);
}
