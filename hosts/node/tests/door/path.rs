//! Two hosts of one vault, each the real program at its own door, the path between them nothing but the two sockets
//! (`--peer <machine>=<door>`).

use super::PROGRAM;
use host_node::door::{ask, door_in};
use proofs_host::program::{fed, output, said, text, wait_for, world};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

struct Side(Machine, Option<Child>);

impl Drop for Side {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Side {
    fn made(words: &[&str]) -> Side {
        let machine = Machine::new();
        let mut make = Command::new(PROGRAM);
        said(output_of(
            make.arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(words),
        ));
        Side(machine, None)
    }

    fn door(&self) -> PathBuf {
        door_in(&self.0.keys())
    }

    fn stop(&mut self) {
        if let Some(mut host) = self.1.take() {
            let _ = ask(&self.door(), "stop", &json!({}));
            let _ = host.wait();
        }
    }

    /// Serves the vault, again when it was served, with the machine `peer` at its door.
    fn serve(&mut self, peer: Option<(&str, &Side)>) {
        self.stop();
        let mut run = Command::new(PROGRAM);
        run.arg("run")
            .arg(self.0.data())
            .arg(self.0.keys())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some((machine, side)) = peer {
            run.arg("--peer")
                .arg(format!("{machine}={}", side.door().display()));
        }
        self.1 = Some(run.spawn().unwrap());
        wait_for("the door", || UnixStream::connect(self.door()).ok());
    }

    fn status(&self) -> Value {
        ask(&self.door(), "status", &json!({})).unwrap()["result"].take()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        ask(&self.door(), "call", &json!({"verb": verb, "args": args})).unwrap()
    }

    fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(PROGRAM);
        command.args(words).env("ONEIRON_DOOR", self.door());
        command
    }
}

/// The Owner pairs the two at their doors, and the loops alone carry the vault across; a key made on the joined machine
/// and enrolled on the first then writes on the joined one.
#[test]
fn a_key_made_on_the_joined_machine_and_enrolled_on_the_first_speaks_on_the_joined_machine() {
    let (mut a, mut b) = (
        Side::made(&["--first-person", "Ann"]),
        Side::made(&["--joining"]),
    );
    a.serve(None);
    let first = a.status();
    b.serve(Some((text(&first["machine"]), &a)));
    let answer = json!({"owner": first["first_person"], "class": "Yours"});
    let link = a.call(
        "machine.show_link",
        json!({"reach": "Vault", "answer": answer, "temporary": null}),
    );
    let answer = said(fed(
        &mut b.command(&["pair", "answer"]),
        link["result"].to_string().as_bytes(),
    ));
    let answer: Value = serde_json::from_str(&answer).unwrap();
    let redeem = json!({"verb": "machine.redeem", "args_raw": answer["output_raw"]});
    let joined = output(ask(&a.door(), "call", &redeem).unwrap());
    assert_eq!(joined, answer["machine"]);
    a.serve(Some((text(&joined), &b)));
    output(a.call(
        "machine.set_residence",
        json!({"machine": joined, "level": "FullCopy"}),
    ));
    wait_for("the vault on the joined machine", || {
        let there = b.status();
        (there["joined"] == true && there["vault"] == first["vault"]).then_some(())
    });

    let folder = b.0.folder().join("ann");
    let folder = folder.to_str().unwrap();
    let made = said(output_of(&mut b.command(&[
        "key",
        "new",
        folder,
        "--person",
        text(&first["first_person"]),
    ])));
    let made: Value = serde_json::from_str(&made).unwrap();
    // A change of keys is held for the Owner's own confirm.
    let enrol = a.call("people.enrol_key", made["enrol_key"].clone());
    assert_eq!(enrol["result"]["answer"], "held", "{enrol}");
    let asked = output(a.call("checkin.open_asks", Value::Null))[0].take();
    let confirm = json!({"ask": asked["ask"], "effect": asked["effect"], "reply": "ApproveOnce", "proof": "ConfirmByHand"});
    output(a.call("checkin.answer", confirm));
    let record = json!({
        "kind": "memory.record", "text": "the Owner's own key writes here", "fields": {}, "source": "UserStated",
        "level": 0, "written_from": [], "origin": [1, 2],
    });
    let (record, place) = (record.to_string(), world().to_string());
    let write = [
        "--as",
        folder,
        "call",
        "memory.put_record",
        &record,
        "--place",
        &place,
    ];
    wait_for("the write with the new key", || {
        output_of(&mut b.command(&write))
            .status
            .success()
            .then_some(())
    });
}
