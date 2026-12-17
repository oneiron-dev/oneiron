//! `board` linked into `oneiron`, inert until the Owner installs it.
//!
//! The real program runs against two temporary vaults. Vault A installs
//! `board`; vault B, on the same binary, does not. The linked list, the
//! refusal before install, the staged layout edit after install, and
//! vault B's continued refusal are all read at each vault's Unix door.

use proofs_host::output_of;
use serde_json::Value;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const LAYOUT_ARGS: &str = r#"{"edits":[{"Share":{"section":"tasks","percent":10}}]}"#;
const LINKED: [&str; 17] = [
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

/// Two folders in a temporary directory, and the door of the vault there.
struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Folders {
        Folders {
            dir: tempfile::tempdir().expect("a temporary folder"),
        }
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }

    fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }

    fn door(&self) -> PathBuf {
        self.keys().join("door")
    }

    fn make(&self) {
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(self.data())
                .arg(self.keys())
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
            .arg(self.data())
            .arg(self.keys())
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
                .env("ONEIRON_DOOR", self.door()),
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

/// The names of the packs the door's `linked` lists, in their order.
fn linked_names(folders: &Folders) -> Vec<String> {
    let linked = host_node::door::ask(&folders.door(), "linked", &serde_json::json!({}))
        .expect("the door answers");
    linked["result"]["packs"]
        .as_array()
        .expect("the linked packs")
        .iter()
        .map(|pack| pack["name"].as_str().expect("a pack name").to_string())
        .collect()
}

fn expected_linked() -> Vec<String> {
    LINKED.iter().map(|name| name.to_string()).collect()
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
fn board_is_inert_until_installed_and_inert_in_another_vault() {
    let place = a_place();
    let a = Folders::new();
    a.make();
    let host_a = a.run();
    assert!(
        linked_names(&a).starts_with(&expected_linked()),
        "vault A's linked packs"
    );

    refused_no_such_verb(&layout_set(&a, &place), "board.layout.set before install");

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
    // The one staged edit is this call's alone: had the inert call at the
    // same place written a board row, this call would stage a second edit.
    assert_eq!(answer["output"]["staged"], 1, "one edit staged: {answer}");

    let b = Folders::new();
    b.make();
    let host_b = b.run();
    assert!(
        linked_names(&b).starts_with(&expected_linked()),
        "vault B's linked packs"
    );
    refused_no_such_verb(
        &layout_set(&b, &place),
        "board.layout.set in vault B without install",
    );

    b.stop(host_b);
    a.stop(host_a);
}
