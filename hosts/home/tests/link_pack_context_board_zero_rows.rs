//! A refused `board` call before install persists no `board.*` row.
//!
//! The real program runs against two temporary vaults. Vault A refuses
//! `board.layout.set` while `board` is linked but not installed; it is then
//! stopped and, before the install, every row its Store persisted is read:
//! none has a table or a kind under `board.`. Restarted, vault A installs
//! `board` and the same call stages its one edit. Vault B, on the same
//! binary, never installs `board`: it refuses the call too, and once it is
//! stopped its persisted rows hold no `board.*` row either.

use proofs_host::{Machine, output_of};
use serde_json::Value;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const LAYOUT_ARGS: &str = r#"{"edits":[{"Share":{"section":"tasks","percent":10}}]}"#;
/// What every table and every kind of row the `board` pack declares starts with.
const BOARD: &str = "board.";

/// One vault's two folders, held by the harness's machine so that the rows
/// its Store persisted can be read once its host has stopped.
struct Folders {
    machine: Machine,
}

impl Folders {
    fn new() -> Folders {
        Folders {
            machine: Machine::new(),
        }
    }

    fn door(&self) -> PathBuf {
        self.machine.keys().join("door")
    }

    fn make(&self) {
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(self.machine.data())
                .arg(self.machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(
            made.status.success() && text(&made.stdout).starts_with("made vault "),
            "make: {} {}",
            text(&made.stdout),
            text(&made.stderr)
        );
    }

    /// `oneiron run` on the made vault, once its door answers.
    fn run(&self) -> Child {
        let mut child = Command::new(PROGRAM)
            .arg("run")
            .arg(self.machine.data())
            .arg(self.machine.keys())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the host starts");
        let start = Instant::now();
        while UnixStream::connect(self.door()).is_err() {
            if let Some(ended) = child.try_wait().expect("the host's state") {
                let out = child.wait_with_output().expect("the host's output");
                panic!(
                    "the host ended before its door answered ({ended}): {} {}",
                    text(&out.stdout),
                    text(&out.stderr)
                );
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "the door answers within 30 s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        child
    }

    /// The program as a client of this door.
    fn client(&self, args: &[&str]) -> Output {
        output_of(
            Command::new(PROGRAM)
                .args(args)
                .env(host_node::door::DOOR_VAR, self.door()),
        )
    }

    /// Stops the host through the door and waits for its end.
    fn stop(&self, mut host: Child) {
        let stopped = self.client(&["stop"]);
        assert!(
            stopped.status.success(),
            "stop is answered: {}",
            text(&stopped.stderr)
        );
        let start = Instant::now();
        while host.try_wait().expect("the host's state").is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "the host ends within 30 s of the stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let out = host.wait_with_output().expect("the host's output");
        assert!(
            out.status.success() && text(&out.stdout).contains("closed at commit"),
            "the host ends well: {} {}",
            text(&out.stdout),
            text(&out.stderr)
        );
    }

    /// Each row the stopped vault's Store persisted whose table or kind is
    /// under `board.`, named by both. The Store is read as it is stored, so
    /// it must hold the made vault's own rows.
    fn board_rows(&self) -> Vec<String> {
        let rows = self.machine.stored_rows();
        assert!(!rows.is_empty(), "the stopped vault's Store holds its rows");
        rows.into_iter()
            .filter(|(key, row)| {
                key.table.as_str().starts_with(BOARD) || row.kind.as_str().starts_with(BOARD)
            })
            .map(|(key, row)| format!("table {} kind {}", key.table.as_str(), row.kind.as_str()))
            .collect()
    }

    /// Stops the host, then reads every row the vault persisted: none sits
    /// under `board.`, by its table or by its kind.
    fn stop_with_no_board_row(&self, host: Child, what: &str) {
        self.stop(host);
        let board = self.board_rows();
        assert!(
            board.is_empty(),
            "{what}: no board.* row is stored: {board:?}"
        );
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_str(text(&output.stdout).trim()).unwrap_or_else(|e| {
        panic!(
            "the answer is JSON ({e}): {} {}",
            text(&output.stdout),
            text(&output.stderr)
        )
    })
}

fn a_place() -> String {
    let id = output_of(&mut Command::new(PROGRAM).arg("id"));
    assert!(id.status.success(), "id: {}", text(&id.stderr));
    text(&id.stdout).trim().to_string()
}

/// One `board.layout.set` call with its arguments as JSON at `place`.
fn layout_set(folders: &Folders, place: &str) -> Output {
    folders.client(&["call", "board.layout.set", LAYOUT_ARGS, "--place", place])
}

/// The call is refused because the verb is no verb of this vault yet.
fn refused_no_such_verb(output: &Output, what: &str) {
    assert_eq!(
        output.status.code(),
        Some(1),
        "{what} is refused: {} {}",
        text(&output.stdout),
        text(&output.stderr)
    );
    assert_eq!(
        json(output)["data"]["word"],
        "gate.no_such_verb",
        "{what}: {}",
        text(&output.stdout)
    );
}

#[test]
fn refused_board_call_persists_no_board_row_before_install_or_in_vault_b() {
    let place = a_place();
    let a = Folders::new();
    a.make();
    let host_a = a.run();
    refused_no_such_verb(&layout_set(&a, &place), "board.layout.set before install");
    // Right after the refusal and before `oneiron install board`.
    a.stop_with_no_board_row(host_a, "vault A after the refused call, before install");

    let host_a = a.run();
    let installed = a.client(&["install", "board"]);
    assert!(
        installed.status.success(),
        "install board: {} {}",
        text(&installed.stdout),
        text(&installed.stderr)
    );
    assert_eq!(
        json(&installed)["answer"],
        "done",
        "the Owner's install is done: {}",
        text(&installed.stdout)
    );

    let set = layout_set(&a, &place);
    assert!(
        set.status.success(),
        "board.layout.set after install: {} {}",
        text(&set.stdout),
        text(&set.stderr)
    );
    let answer = json(&set);
    assert_eq!(answer["answer"], "done", "board.layout.set: {answer}");
    // The one staged edit is this call's alone: had the refused call at the
    // same place written a board row, this call would stage a second edit.
    assert_eq!(answer["output"]["staged"], 1, "one edit staged: {answer}");

    let b = Folders::new();
    b.make();
    let host_b = b.run();
    refused_no_such_verb(
        &layout_set(&b, &place),
        "board.layout.set in vault B without install",
    );
    b.stop_with_no_board_row(host_b, "vault B, where board is never installed");

    a.stop(host_a);
    // The same scan finds the rows the installed pack persisted: it reads
    // where a stray `board.*` row would be.
    let staged = a.board_rows();
    assert!(
        !staged.is_empty(),
        "vault A persists its staged layout under board.: {staged:?}"
    );
}
