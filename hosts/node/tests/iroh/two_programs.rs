//! Two machines of one vault, each the real program (`run`) in a process of its own, with nothing between them but
//! iroh on loopback: no `--peer` door, no WebSocket door, no tailnet, no SSH. The joining machine is handed the first
//! machine's ticket (`--iroh-peer @<file>`), the Owner carries the pairing link and its answer by hand, and the
//! programs' own loops carry the vault across.

use host_node::door::{ask, door_in};
use host_node::outside::iroh::{RECEIPTS_FILE, TICKET_FILE};
use proofs_host::program::{fed, output, said, text, wait_for};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

struct Side(Machine, Option<Child>);

impl Drop for Side {
    fn drop(&mut self) {
        if let Some(mut host) = self.1.take() {
            let _ = ask(&self.door(), "stop", &json!({}));
            let _ = host.wait();
        }
    }
}

impl Side {
    fn made(words: &[&str]) -> Side {
        let machine = Machine::new();
        said(output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(words),
        ));
        Side(machine, None)
    }
    fn door(&self) -> PathBuf {
        door_in(&self.0.keys())
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.keys().join(name)
    }
    /// Serves the vault on iroh alone, on loopback, with these more flags.
    fn serve(&mut self, more: &[String]) {
        let mut run = Command::new(PROGRAM);
        run.arg("run")
            .arg(self.0.data())
            .arg(self.0.keys())
            .args(["--iroh-listen", "127.0.0.1:0"])
            .args(more);
        run.stdout(Stdio::null()).stderr(Stdio::null());
        self.1 = Some(run.spawn().unwrap());
        wait_for("the door", || UnixStream::connect(self.door()).ok());
    }
    fn status(&self) -> Value {
        ask(&self.door(), "status", &json!({})).unwrap()["result"].take()
    }
    fn call(&self, verb: &str, args: Value) -> Value {
        ask(&self.door(), "call", &json!({"verb": verb, "args": args})).unwrap()
    }
    fn receipts(&self) -> Value {
        std::fs::read(self.file(RECEIPTS_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null)
    }
}

fn connected_direct(receipts: &Value, machine: &Value) -> bool {
    receipts["receipts"].as_array().is_some_and(|rows| {
        rows.iter().any(|row| {
            row["outcome"] == "connected" && row["path"] == "direct" && row["machine"] == *machine
        })
    })
}

#[test]
fn two_programs_of_one_vault_pair_and_carry_the_vault_over_iroh_alone() {
    let (mut a, mut b) = (
        Side::made(&["--first-person", "Ann"]),
        Side::made(&["--joining"]),
    );
    a.serve(&[]);
    let first = a.status();
    let ticket = wait_for("a's ticket", || {
        std::fs::read_to_string(a.file(TICKET_FILE))
            .ok()
            .filter(|t| t.starts_with("oneiron-peer1:"))
    });
    assert!(ticket.len() < 4096, "a ticket is one short line");
    b.serve(&[
        "--iroh-peer".into(),
        format!("@{}", a.file(TICKET_FILE).display()),
    ]);

    // The Owner shows a link on a and carries it to b by hand; b's answer comes back the same way.
    let answer = json!({"owner": first["first_person"], "class": "Yours"});
    let link = a.call(
        "machine.show_link",
        json!({"reach": "Vault", "answer": answer, "temporary": null}),
    );
    let mut pair = Command::new(PROGRAM);
    pair.args(["pair", "answer"]).env("ONEIRON_DOOR", b.door());
    let answer: Value =
        serde_json::from_str(&said(fed(&mut pair, link["result"].to_string().as_bytes()))).unwrap();
    let redeem = json!({"verb": "machine.redeem", "args_raw": answer["output_raw"]});
    let joined = output(ask(&a.door(), "call", &redeem).unwrap());
    assert_eq!(joined, answer["machine"]);
    output(a.call(
        "machine.set_residence",
        json!({"machine": joined, "level": "FullCopy"}),
    ));

    // From here only the two programs' loops move anything, over the one QUIC connection b dials.
    wait_for("the vault on the joined machine, over iroh", || {
        let there = b.status();
        (there["joined"] == true && there["vault"] == first["vault"]).then_some(())
    });
    let (ma, mb) = (first["machine"].clone(), joined.clone());
    wait_for("both receipts say direct", || {
        (connected_direct(&b.receipts(), &ma) && connected_direct(&a.receipts(), &mb)).then_some(())
    });
    for side in [&a, &b] {
        let mode = std::fs::metadata(side.file(RECEIPTS_FILE))
            .map(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777)
            .unwrap();
        assert_eq!(mode, 0o600, "the owner alone reads the receipts");
    }
    assert!(!text(&first["vault"]).is_empty());
}
