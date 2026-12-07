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
    /// One call at the Owner's side of the door, its answer read as JSON; the test fails when the call is not `done`.
    fn done(&self, verb: &str, place: &str, args: &str) -> serde_json::Value {
        let o = self.call(&["call", verb, "--place", place, args], b"");
        assert!(o.status.success(), "{verb}: {}", String::from_utf8_lossy(&o.stderr));
        let answer: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(answer["answer"], "done", "{verb}: {answer}");
        answer
    }
    fn install(&self, pack: &str) {
        let o = self.call(&["install", pack], b"");
        assert!(o.status.success(), "install {pack}: {}", String::from_utf8_lossy(&o.stderr));
        // The install comes into force at the host's next turn (tools/m1/lib.sh sleeps two seconds after one).
        std::thread::sleep(Duration::from_millis(2_500));
    }
}
impl Drop for Running {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}
fn place() -> String { String::from_utf8(Command::new(NODE).arg("id").output().unwrap().stdout).unwrap().trim().to_string() }
fn id_of(v: &serde_json::Value) -> String {
    let s = v.as_str().unwrap_or_else(|| panic!("no id in {v}"));
    s.to_string()
}
/// `talk.turn.post`'s arguments: a turn at the head given (`null` in an empty room), addressing `addressed`.
fn turn_post(room: &str, head: &serde_json::Value, addressed: serde_json::Value, words: &str) -> String {
    serde_json::json!({
        "placing": {"room": room, "thread": null, "head": head, "answers": null, "addressed": addressed,
                    "once_for": null, "continues": null, "regenerates": null, "started_session": null},
        "parts": [{"text": words, "quote": null}],
        "end": "Complete",
    }).to_string()
}

/// The turn ids of a `talk.read.asks` answer, in the order the vault gives them.
fn ask_turns(listed: &serde_json::Value) -> Vec<String> {
    listed["output"]["asks"].as_array().into_iter().flatten().filter_map(|ask| ask["turn"].as_str().map(str::to_string)).collect()
}

/// A turn addresses a person by id or by a handle (talk.form's `Addressed`), and `resolve_addressed` promises that
/// "a typed handle names the member who carries it (a leading `@` is not part of it)". The fixture's only person is
/// named "Anne", and the room's roster carries no handles at all (`roster_now` gives `handles: Vec::new()`), so a
/// handle resolves to nobody: the post lands as if unaddressed and the ask is open to nobody.
/// Expected: Anne's ask is among Anne's open asks. Observed: only the id-addressed control is.
#[test]
fn an_ask_addressed_by_the_handle_a_person_is_named_by_is_that_persons_open_ask() {
    let r = Running::new();
    r.install("talk");
    let p = place();
    let room = id_of(&r.done("scope.make_room", &p, "null")["output"]);
    let status = r.call(&["status"], b"");
    assert!(status.status.success(), "status: {}", String::from_utf8_lossy(&status.stderr));
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    let owner = id_of(&status["first_person"]);
    // The control: a turn addressed to the person by id is that person's open ask.
    let by_id = r.done("talk.turn.post", &p, &turn_post(&room, &serde_json::Value::Null,
        serde_json::json!([{"Person": owner}]), "and the review line is yours too"));
    let control = id_of(&by_id["output"]["turn"]);
    let listed = r.done("talk.read.asks", &p, "null");
    assert!(ask_turns(&listed).contains(&control), "the control: an ask addressed by id is open: {listed}");
    // The contract: the handle the person is named by names that person, so this ask is open too.
    let head = by_id["output"]["head"].clone();
    let by_handle = r.done("talk.turn.post", &p, &turn_post(&room, &head,
        serde_json::json!([{"Handle": "Anne"}]), "the OCR batch size is yours to decide"));
    let asked = id_of(&by_handle["output"]["turn"]);
    let listed = r.done("talk.read.asks", &p, "null");
    assert!(ask_turns(&listed).contains(&asked), "the handle named nobody, so the ask is open to nobody: {listed}");
}

/// The kit's answer is a turn in the ask's thread that names the ask's message and addresses the asker
/// (tools/m2/attach.sh, M2_ANSWER). `open_asks` says "An ask is a turn that addresses the reader; it is open while
/// no turn ... answers one of its messages": the answer closes the ask, and is itself a turn addressed to the asker,
/// so it becomes a new open ask of the asker that no turn answers. Expected: after the answer, the person's open
/// asks are empty (the ask was answered; an answer is not a question). Observed: the answer stands in the list.
#[test]
fn the_kit_answer_to_a_room_ask_leaves_a_new_open_ask_of_the_asker() {
    let r = Running::new();
    r.install("talk");
    let p = place();
    let room = id_of(&r.done("scope.make_room", &p, "null")["output"]);
    let status = r.call(&["status"], b"");
    assert!(status.status.success(), "status: {}", String::from_utf8_lossy(&status.stderr));
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    let owner = id_of(&status["first_person"]);
    // The ask. One key plays both roles here: the rule is about the addressee, and the asker and answerer are the
    // kit's two intended members, one of whom is the Owner.
    let ask = r.done("talk.turn.post", &p, &turn_post(&room, &serde_json::Value::Null,
        serde_json::json!([{"Person": owner}]), "how many receipt pages should one turn read?"));
    let ask_turn = id_of(&ask["output"]["turn"]);
    let ask_message = id_of(&ask["output"]["messages"][0]);
    let listed = r.done("talk.read.asks", &p, "null");
    assert_eq!(ask_turns(&listed), vec![ask_turn.clone()], "the one ask is open: {listed}");
    // The answer, exactly as tools/m2/attach.sh prints it (M2_ANSWER).
    let answer = serde_json::json!({
        "placing": {"room": room, "thread": ask_turn, "head": ask_turn, "answers": ask_message, "addressed": [{"Person": owner}],
                    "once_for": null, "continues": null, "regenerates": null, "started_session": null},
        "parts": [{"text": "8 at a time, and stop at the first unclear line", "quote": null}],
        "end": "Complete",
    }).to_string();
    r.done("talk.turn.post", &p, &answer);
    let listed = r.done("talk.read.asks", &p, "null");
    assert_eq!(ask_turns(&listed), Vec::<String>::new(), "the answered ask is gone and the answer is no ask: {listed}");
}
