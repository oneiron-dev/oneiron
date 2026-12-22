//! The door (run 1, pieces 1a and 1b): `make`, a host that stays up behind `<keys>/door`, and the program that calls
//! any verb through it, found by `ONEIRON_DOOR`. Each test runs the real program as a second process.

mod caller_key;
mod in_the_way;
mod text_forms;

use proofs_host::output_of;
use serde_json::Value;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

/// The path door to door (run 3, piece 3a).
mod path;

/// Two folders in a temporary directory, and the door of the vault made there.
struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Folders {
        Folders { dir: tempfile::tempdir().expect("a temporary folder") }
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
    fn make(&self) -> Output {
        output_of(Command::new(PROGRAM).arg("make").arg(self.data()).arg(self.keys()).args(["--first-person", "Ann"]))
    }
    /// The seats' side of the door, outside the keys folder.
    fn seats(&self) -> PathBuf {
        self.dir.path().join("seats")
    }
    /// `host-node run` on the made vault, once its door answers.
    fn run(&self) -> Child {
        self.run_with(&[], &[self.door()])
    }
    /// `host-node run --seats` on the made vault, once both sides of its door answer.
    fn run_with_seats(&self) -> Child {
        let seats = self.seats();
        self.run_with(&["--seats", seats.to_str().expect("a path in text")], &[self.door(), self.seats()])
    }
    fn run_with(&self, extra: &[&str], doors: &[PathBuf]) -> Child {
        let child = Command::new(PROGRAM).arg("run").arg(self.data()).arg(self.keys()).args(extra).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the host starts");
        let start = Instant::now();
        while doors.iter().any(|door| UnixStream::connect(door).is_err()) {
            assert!(start.elapsed() < Duration::from_secs(30), "the door answers within 30 s");
            std::thread::sleep(Duration::from_millis(20));
        }
        child
    }
    /// The program as a client of this door.
    fn client(&self, args: &[&str]) -> Output {
        output_of(Command::new(PROGRAM).args(args).env("ONEIRON_DOOR", self.door()))
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_str(text(&output.stdout).trim()).unwrap_or_else(|e| panic!("the answer is JSON ({e}): {}", text(&output.stdout)))
}

/// Stops the host through the door and waits for its end.
fn stop(folders: &Folders, mut host: Child) -> Output {
    let stopped = folders.client(&["stop"]);
    assert!(stopped.status.success(), "stop is answered: {}", text(&stopped.stderr));
    let start = Instant::now();
    while host.try_wait().expect("the host's state").is_none() {
        assert!(start.elapsed() < Duration::from_secs(30), "the host ends within 30 s of the stop");
        std::thread::sleep(Duration::from_millis(20));
    }
    host.wait_with_output().expect("the host's output")
}
