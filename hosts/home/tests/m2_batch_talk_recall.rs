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
fn text(o: &Output) -> String { format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)) }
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

/// The start hook recalls a note and a room turn that hold the turn's words. A Japanese task is written without
/// spaces, so its words reach the hook as whole clauses (`all_words` splits on `!char::is_alphanumeric`); the
/// note is found by the vault's word index (the analyzer emits CJK n-grams) and the turn is not, because
/// `held_of` asks whether the TURN holds that whole clause. Expected: the turn's line, as the note's line is
/// there. Observed: no turn line at all.
#[test]
fn the_start_hook_recalls_a_note_for_a_japanese_task_and_misses_the_turn_that_holds_the_same_words() {
    let r = Running::new();
    r.install("notes");
    r.install("talk");
    let p = place();
    let room = id_of(&r.done("scope.make_room", &p, "null")["output"]);
    // The turn, complete, holding the words of the task but not the task as one clause.
    let turn = id_of(&r.done("talk.turn.post", &p, &turn_post(&room, &serde_json::Value::Null, serde_json::json!([]),
        "MMFlash の領収書を読んだ。低信頼の行が 12 件あった。"))["output"]["turn"]);
    // The same words in a note: the control, which the vault's own search does find.
    let note = r.done("notes.create", &p, &serde_json::json!({
        "kind": "observation", "title": "領収書の読み", "text": "低信頼の行を拾い直す作業: MMFlash の領収書を読んだ。",
        "tags": [], "about": [],
        "overrides": {"extraction": null, "level": null, "retention": null, "archive_after_days": null},
        "source": "UserStated", "written_from": [], "origin": null }).to_string());
    let note = id_of(&note["output"]["note"]);
    // The room's turn is recalled for an ASCII word of it: the room, the turn and the paging are in order.
    let ascii = text(&r.call(&["hook", "start", "--query", "MMFlash", "--place", &p, "--room", &room], b""));
    assert!(ascii.contains(turn.as_str()), "the control: the turn is recalled for MMFlash: {ascii}");
    // A Japanese task of the same content: the note is recalled, the turn that holds the same words is not.
    let japanese = text(&r.call(&["hook", "start", "--query", "低信頼の行を拾い直す", "--place", &p, "--room", &room], b""));
    assert!(japanese.contains(note.as_str()), "the control: the note is recalled for the Japanese task: {japanese}");
    assert!(japanese.contains(turn.as_str()), "the turn holds the task's words and is not recalled: {japanese}");
}
