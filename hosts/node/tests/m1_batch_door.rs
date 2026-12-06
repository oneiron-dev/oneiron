//! Round trips at the public command line. All state belongs to this test.
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Child, Output, Stdio};
use std::time::{Duration, Instant};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
struct Running { _dir: tempfile::TempDir, door: PathBuf, child: Child }
impl Running {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("v");
        let keys = dir.path().join("k");
        let made = Command::new(NODE).arg("make").arg(&data).arg(&keys).args(["--first-person", "Anne"]).output().unwrap();
        assert!(made.status.success(), "fixture make failed");
        let child = Command::new(NODE).arg("run").arg(data).arg(&keys).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let mut r = Self { _dir: dir, door: keys.join("door"), child };
        let start = Instant::now();
        while UnixStream::connect(&r.door).is_err() {
            assert!(r.child.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(20), "fixture did not open");
            std::thread::sleep(Duration::from_millis(15));
        }
        r
    }
    fn call(&self, args: &[&str], stdin: &[u8]) -> Output {
        let mut c = Command::new(NODE).args(args).env("ONEIRON_DOOR", &self.door).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(stdin).unwrap();
        c.wait_with_output().unwrap()
    }
}
impl Drop for Running {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}
fn place() -> String { String::from_utf8(Command::new(NODE).arg("id").output().unwrap().stdout).unwrap().trim().to_string() }
fn assert_done(o: Output) {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&o.stdout).unwrap()["answer"], "done");
}
#[test]
fn pretty_printed_search_is_the_same_call_as_compact_json() {
    let r = Running::new();
    let p = place();
    let q = serde_json::json!({"words":"walnut","vector":null,"tables":[],"limit":0});
    assert_done(r.call(&["call", "memory.search", "--place", &p, &q.to_string()], b""));
    assert_done(r.call(&["call", "memory.search", "--place", &p, &serde_json::to_string_pretty(&q).unwrap()], b""));
}
#[test]
fn stdin_label_is_added_to_the_outer_entity_object() {
    let r = Running::new();
    let p = place();
    let base = r#"{"kind":"memory.contact","origin":[97],"level":0,"written_from":[],"fields":{}}"#;
    let mut control: serde_json::Value = serde_json::from_str(base).unwrap();
    control["label"] = serde_json::json!("oak");
    assert_done(r.call(&["call", "memory.put_entity", "--place", &p, &control.to_string()], b""));
    assert_done(r.call(&["call", "memory.put_entity", "--stdin", "label", "--place", &p, base], b"oak"));
}
#[test]
fn bad_person_argument_does_not_consume_the_seats_new_key_folder() {
    let d = tempfile::tempdir().unwrap();
    let k = d.path().join("ja-ocr-test");
    let bad = Command::new(NODE).args(["key","new"]).arg(&k).args(["--person", "not-a-person-id"]).output().unwrap();
    assert_eq!(bad.status.code(), Some(2), "fixture must be an argument error");
    let again = Command::new(NODE).args(["key","new"]).arg(k).stdout(Stdio::null()).output().unwrap();
    assert!(again.status.success(), "key new after argument error: {}", String::from_utf8_lossy(&again.stderr));
}
