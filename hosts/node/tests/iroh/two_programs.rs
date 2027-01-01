//! Two machines of one vault, each the real program (`run`) in a process of its own, with nothing between them but
//! iroh on loopback: no `--peer` door, no WebSocket door, no tailnet, no SSH. The joining machine is handed the first
//! machine's ticket (`--iroh-peer @<file>`), the Owner carries the pairing link and its answer by hand, and the
//! programs' own loops carry the vault across.

use crate::door::{PROGRAM, side::Side};
use host_node::outside::iroh::{RECEIPTS_FILE, TICKET_FILE};
use proofs_host::program::{fed, text, wait_for};
use serde_json::Value;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

const LISTEN: [&str; 2] = ["--iroh-listen", "127.0.0.1:0"];

impl Side {
    fn receipts(&self) -> Value {
        let path = self.machine.keys().join(RECEIPTS_FILE);
        match std::fs::read(&path) {
            Err(err) if err.kind() == ErrorKind::NotFound => Value::Null,
            Err(err) => panic!("{path:?}: {err}"),
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
        }
    }

    fn over_iroh() -> Self {
        let mut a = Self::made(&["--first-person", "Ann"]);
        a.serve(&LISTEN);
        let path = a.machine.keys().join(TICKET_FILE);
        let ticket = wait_for("iroh ticket", || std::fs::read_to_string(&path).ok());
        assert!(
            ticket.starts_with("oneiron-peer1:")
                && ticket.len() < 4096
                && ticket.lines().count() == 1
        );
        a
    }

    fn direct(&self, b: &Side, first: &Value, joined: &Value) {
        self.admit(joined, b, first);
        wait_for("both receipts say direct", || {
            (connected_direct(&b.receipts(), &first["machine"])
                && connected_direct(&self.receipts(), joined))
            .then_some(())
        });
        for side in [self, b] {
            let file = side.machine.keys().join(RECEIPTS_FILE);
            assert_eq!(
                std::fs::metadata(file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(!text(&first["vault"]).is_empty());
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
    let a = Side::over_iroh();
    let first = a.status();
    let mut b = Side::made(&["--joining"]);
    let ticket = a.machine.keys().join(TICKET_FILE);
    b.serve(&[
        LISTEN[0],
        LISTEN[1],
        "--iroh-peer",
        &format!("@{}", ticket.display()),
    ]);
    let joined = a.pair(&first, &b);
    a.direct(&b, &first, &joined);
}

#[test]
fn machine_join_uses_the_invite_and_iroh_ticket_without_an_outside_address() {
    use std::io::Write;
    let a = Side::over_iroh();
    let first = a.status();
    let shown = a.offer(&first);
    let text = text(&shown["iroh_machine_line"]);
    let line = host_node::door::MachineLine::parse(text).unwrap();
    assert!(line.address().unwrap().starts_with("oneiron-peer1:"));
    let join = |b: &Side| {
        let mut cmd = Command::new(PROGRAM);
        cmd.args(["machine", "join"])
            .arg(b.machine.data())
            .arg(b.machine.keys())
            .arg("--line-stdin")
            .args(LISTEN);
        cmd
    };
    let refused = |b: &Side, flags: &[&str], why: &str| {
        let denied = fed(join(b).args(flags), text.as_bytes());
        assert!(
            !denied.status.success() && String::from_utf8_lossy(&denied.stderr).contains(why),
            "{denied:?}"
        );
        assert!(!b.machine.keys().exists() && !b.machine.data().exists());
    };
    let mut b = Side::empty();
    refused(&b, &["--address", "127.0.0.1:1"], "path.join_target");
    let mut child = join(&b)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    b.wait(child);
    a.direct(&b, &first, &b.status()["machine"]);
    wait_for("join receipt", || {
        a.receipts()["receipts"]
            .as_array()?
            .iter()
            .any(|r| r["protocol"] == "oneiron/join/1" && r["word"] == "path.join_answered")
            .then_some(())
    });
    refused(&Side::empty(), &[], "machine.link_used");
}
