//! Round trips at the public command line. All state belongs to this test.
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Child, Output, Stdio};
use std::time::{Duration, Instant};

const NODE: &str = env!("CARGO_BIN_EXE_oneiron");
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
fn start_recalls_a_note_which_direct_search_finds_for_a_two_character_query() {
    let r = Running::new();
    assert_done(r.call(&["install", "notes"], b""));
    let p = place();
    let args = serde_json::json!({"kind":"observation","title":"印刷","text":"漢字 walnut reference", "tags":[],"about":[],
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},
        "source":"UserStated","written_from":[],"origin":null});
    assert_done(r.call(&["call", "notes.create", "--place", &p, &args.to_string()], b""));
    let q = serde_json::json!({"words":"漢字","kind":null,"count":null});
    let direct = r.call(&["call", "notes.find", "--place", &p, &q.to_string()], b"");
    assert!(direct.status.success(), "notes.find failed");
    let hits: serde_json::Value = serde_json::from_slice(&direct.stdout).unwrap();
    assert_eq!(hits["output"][0]["note"]["title"], "印刷", "direct search control");
    let start = r.call(&["hook", "start", "--query", "漢字", "--place", &p], b"");
    assert!(start.status.success(), "hook start failed");
    assert!(String::from_utf8_lossy(&start.stdout).contains("印刷"), "hook missed the direct hit");
}
