//! The door (run 1, pieces 1a and 1b): `make`, a host that stays up behind `<keys>/door`, and the program that calls
//! any verb through it, found by `ONEIRON_DOOR`. Each test runs the real program as a second process.

mod caller_key;
mod in_the_way;
mod text_forms;

use host_node::door::{ask_raw, plain_bytes};
use proofs_host::output_of;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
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

/// 1a: `make` makes the vault and says which, on which machine, at which commit.
#[test]
fn make_makes_the_vault_and_says_which() {
    let f = Folders::new();
    let made = f.make();
    assert!(made.status.success(), "make: {}", text(&made.stderr));
    let line = text(&made.stdout);
    let words: Vec<&str> = line.split_whitespace().collect();
    assert!(matches!(words.as_slice(), ["made", "vault", _, "on", "machine", _, "commit", n] if words[5].ends_with(',') && n.parse::<u64>().is_ok()), "{line}");
    let again = f.make();
    assert_eq!(again.status.code(), Some(1), "a second make on the same folder is refused: {}", text(&again.stdout));
}

/// 1a: the old form of the program stays.
#[test]
fn the_old_form_of_the_program_stays_beside_the_door() {
    let f = Folders::new();
    let out = output_of(Command::new(PROGRAM).arg(f.data()).arg(f.keys()).arg("2"));
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).starts_with("closed at commit "), "{}", text(&out.stdout));
}

/// 1a: a host stays up behind `<keys>/door`; status says the vault `make` made, and stop closes it and takes the
/// socket away.
#[test]
fn run_serves_the_door_until_stop() {
    let f = Folders::new();
    let made = text(&f.make().stdout);
    let host = f.run();
    let status = f.client(&["status"]);
    assert!(status.status.success(), "status: {}", text(&status.stderr));
    let status = json(&status);
    assert!(made.contains(status["vault"].as_str().expect("the vault's id")), "{status} / {made}");
    assert!(made.contains(status["machine"].as_str().expect("the machine's id")), "{status} / {made}");
    assert!(status["commit"].as_u64().is_some(), "{status}");
    let ended = stop(&f, host);
    assert!(ended.status.success(), "the host ends well: {}", text(&ended.stderr));
    assert!(text(&ended.stdout).contains("closed at commit"), "{}", text(&ended.stdout));
    assert!(!f.door().exists(), "the socket is gone after the stop");
}

/// 1a: the door speaks JSON-RPC 2.0, one object per line: the id comes back, an unknown method is its error.
#[test]
fn the_door_speaks_one_json_rpc_object_per_line() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let mut door = UnixStream::connect(f.door()).expect("the door");
    writeln!(door, r#"{{"jsonrpc":"2.0","id":7,"method":"status","params":{{}}}}"#).expect("a line");
    writeln!(door, r#"{{"jsonrpc":"2.0","id":"eight","method":"no.such.method"}}"#).expect("a line");
    let mut lines = BufReader::new(door.try_clone().expect("the door")).lines();
    let first: Value = serde_json::from_str(&lines.next().expect("an answer").expect("a line")).expect("JSON");
    assert_eq!((first["jsonrpc"].as_str(), first["id"].as_u64()), (Some("2.0"), Some(7)), "{first}");
    assert!(first["result"]["commit"].is_u64(), "{first}");
    let second: Value = serde_json::from_str(&lines.next().expect("an answer").expect("a line")).expect("JSON");
    assert_eq!((second["id"].as_str(), second["error"]["code"].as_i64()), (Some("eight"), Some(-32601)), "{second}");
    drop(door);
    stop(&f, host);
}

/// 1b: a verb called through the door is carried to the Gate and its answer comes back: done with its output in hex.
#[test]
fn call_carries_a_verb_through_the_door() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let read = f.client(&["call", "people.read", "null"]);
    assert!(read.status.success(), "people.read: {} {}", text(&read.stdout), text(&read.stderr));
    let answer = json(&read);
    assert_eq!(answer["answer"], "done", "{answer}");
    let output = answer["output_raw"].as_str().expect("the output in hex");
    assert!(!output.is_empty() && output.bytes().all(|b| b.is_ascii_hexdigit()), "{answer}");
    // The same arguments in hex (the unit `()` is no byte) give the same answer.
    let raw = f.client(&["call", "people.read", "--args-raw", ""]);
    assert_eq!(json(&raw)["output_raw"], answer["output_raw"], "{}", text(&raw.stderr));
    stop(&f, host);
}

/// Row door-logs-each-call-with-its-connection: without the trace the door says each connection that brought a line
/// (its number, its side and the person its answer proved), each call on it (its verb, act or read) and its end; a
/// client's beat connection before its request gets no number.
#[test]
fn the_door_logs_each_call_with_its_connection() {
    let f = Folders::new();
    f.make();
    let host = Command::new(PROGRAM).arg("run").arg(f.data()).arg(f.keys()).env_remove("ONEIRON_TURN_TRACE").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the host starts");
    let start = Instant::now();
    while UnixStream::connect(f.door()).is_err() {
        assert!(start.elapsed() < Duration::from_secs(30), "the door answers within 30 s");
        std::thread::sleep(Duration::from_millis(20));
    }
    let read = f.client(&["call", "people.read", "null"]);
    assert!(read.status.success(), "people.read: {} {}", text(&read.stdout), text(&read.stderr));
    let ended = stop(&f, host);
    let log = text(&ended.stderr);
    assert!(!log.contains("host.line: "), "no trace: {log}");
    let called: Vec<&str> = log.lines().filter(|line| line.starts_with("door.call: ") && line.ends_with(" call people.read read")).collect();
    assert_eq!(called.len(), 1, "one line for the call: {log}");
    let number = called[0].split_whitespace().nth(2).expect("its connection");
    let opened: Vec<&str> = log.lines().filter(|line| line.starts_with("door.open: ") && line.split_whitespace().nth(2) == Some(number)).collect();
    assert_eq!(opened.len(), 1, "one open line for connection {number}: {log}");
    let words: Vec<&str> = opened[0].split_whitespace().collect();
    assert!(matches!(words.as_slice(), ["door.open:", at, _, "owners", "person", id] if at.parse::<u128>().is_ok() && id.len() >= 64 && id.bytes().all(|b| b.is_ascii_hexdigit())), "{log}");
    assert!(log.lines().any(|line| line.starts_with("door.call: ") && line.ends_with(" stop - -")), "the stop is said: {log}");
    // Only the lines the loop answered are connections: the numbers run from 1 with no gap for the clients' beats.
    let mut numbers: Vec<u64> = log.lines().filter(|line| line.starts_with("door.open: ")).map(|line| line.split_whitespace().nth(2).and_then(|n| n.parse().ok()).expect("a number")).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=numbers.len() as u64).collect::<Vec<_>>(), "{log}");
    assert!(numbers.len() <= 3, "the beats got no number: {log}");
}

/// Row step-profile-of-notes-find-and-create: the step profile is switched by ONEIRON_STEP_PROFILE at `run` alone. On,
/// the run log says once what one probe costs here, and a call of a verb the profile does not name leaves no record;
/// off, the run log holds no line `host.steps:` at all.
#[test]
fn the_step_profile_is_switched_at_the_start_and_records_no_verb_it_does_not_name() {
    for on in [true, false] {
        let f = Folders::new();
        f.make();
        let mut run = Command::new(PROGRAM);
        run.arg("run").arg(f.data()).arg(f.keys()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if on {
            run.env("ONEIRON_STEP_PROFILE", "1");
        } else {
            run.env_remove("ONEIRON_STEP_PROFILE");
        }
        let host = run.spawn().expect("the host starts");
        let start = Instant::now();
        while UnixStream::connect(f.door()).is_err() {
            assert!(start.elapsed() < Duration::from_secs(30), "the door answers within 30 s");
            std::thread::sleep(Duration::from_millis(20));
        }
        let read = f.client(&["call", "people.read", "null"]);
        assert!(read.status.success(), "people.read: {}", text(&read.stderr));
        assert_eq!(json(&read)["answer"], "done");
        let ended = stop(&f, host);
        let log = text(&ended.stderr);
        let said: Vec<&str> = log.lines().filter(|line| line.starts_with("host.steps:")).collect();
        if on {
            assert_eq!(said.len(), 1, "the probe's cost once, and no record of people.read: {log}");
            let ns = said[0].strip_prefix("host.steps: empty_span_ns=").expect("the probe's cost");
            assert!(ns.parse::<u64>().is_ok(), "{log}");
        } else {
            assert!(said.is_empty(), "the profile is off: {log}");
        }
    }
}

/// 1b: a refusal comes back with the Gate's word, and the program's exit code is 1.
#[test]
fn a_refused_call_comes_back_with_the_gates_word() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let refused = f.client(&["call", "no.such_verb", "{}"]);
    assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
    let error = json(&refused);
    assert!(error["data"]["word"].as_str().is_some_and(|w| w.contains('.')), "a declared word: {error}");
    stop(&f, host);
}

/// 1b: `id` prints a new world's place as the JSON `--place` takes, and the door reads it.
#[test]
fn id_prints_a_place_that_place_takes() {
    let f = Folders::new();
    let one = output_of(Command::new(PROGRAM).arg("id"));
    let two = output_of(Command::new(PROGRAM).arg("id"));
    let place = text(&one.stdout).trim().to_string();
    assert_ne!(place, text(&two.stdout).trim(), "each id is a new world");
    let parsed: core_rows::scope::Place = serde_json::from_str(&place).expect("the place reads back");
    assert_eq!(parsed, core_rows::scope::Place::whole_world(parsed.world));
    f.make();
    let host = f.run();
    let called = f.client(&["call", "people.read", "null", "--place", &place]);
    let said = format!("{}{}", text(&called.stdout), text(&called.stderr));
    assert!(!said.contains("place does not read"), "{said}");
    let not_a_place = f.client(&["call", "people.read", "null", "--place", r#"{"world":1}"#]);
    assert!(text(&not_a_place.stdout).contains("place does not read"), "{}", text(&not_a_place.stdout));
    stop(&f, host);
}

/// 1b: the arguments' fields keep the order they are written in (a negative number is signed, any other unsigned,
/// until the verb's form is walked); `--stdin` fills one field from the standard input;
/// a client without `ONEIRON_DOOR` is told where the door is.
#[test]
fn arguments_keep_their_order_and_stdin_fills_a_field() {
    #[derive(serde::Serialize)]
    struct Put {
        zeta: String,
        alpha: u32,
        list: Vec<u32>,
        delta: i64,
        maybe: Option<bool>,
    }
    let put = Put { zeta: "buy seeds".into(), alpha: 300, list: vec![1, 200], delta: -3, maybe: None };
    let written = plain_bytes(r#"{"zeta":"buy seeds","alpha":300,"list":[1,200],"delta":-3,"maybe":null}"#).expect("JSON");
    assert_eq!(written, postcard::to_allocvec(&put).expect("plain data"));

    let f = Folders::new();
    f.make();
    let host = f.run();
    let mut client = Command::new(PROGRAM)
        .args(["call", "no.such_verb", r#"{"zeta":"x"}"#, "--stdin", "text"])
        .env("ONEIRON_DOOR", f.door())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the client starts");
    client.stdin.take().expect("its input").write_all(b"from the input").expect("written");
    let out = client.wait_with_output().expect("the client ends");
    assert_eq!(out.status.code(), Some(1), "the Gate's refusal of the verb, not the line's: {}", text(&out.stdout));
    assert!(json(&out)["data"]["word"].is_string(), "{}", text(&out.stdout));
    let direct = ask_raw(&f.door(), "status", "{}").expect("the door answers");
    assert!(direct["result"]["machine"].is_string(), "{direct}");
    stop(&f, host);

    let lost = output_of(Command::new(PROGRAM).arg("status").env_remove("ONEIRON_DOOR"));
    assert_eq!(lost.status.code(), Some(2));
    assert!(text(&lost.stderr).contains("ONEIRON_DOOR"), "{}", text(&lost.stderr));
}
