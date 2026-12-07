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
    v.as_str().unwrap_or_else(|| panic!("no id in {v}")).to_string()
}
/// A plan note, written by the Owner at `place`; its id.
fn plan(r: &Running, p: &str, text: &str) -> serde_json::Value {
    r.done("notes.create", p, &serde_json::json!({
        "kind": "observation", "title": "Plan", "text": text, "tags": [], "about": [],
        "overrides": {"extraction": null, "level": null, "retention": null, "archive_after_days": null},
        "source": "UserStated", "written_from": [], "origin": null }).to_string())
}
/// `memory.read_document_at` of a note's head: `at` is a pin, `{"heads": [...]}`, or null.
fn read_at(r: &Running, p: &str, note: &str, at: serde_json::Value) -> serde_json::Value {
    r.done("memory.read_document_at", p, &serde_json::json!({"document": {"entity": note, "fork": null}, "at": at}).to_string())
}
/// `memory.edit_document`: the text as it stands, with `offset..offset+remove` (characters) replaced by `insert`.
fn revise(r: &Running, p: &str, note: &str, offset: usize, remove: usize, insert: &str) -> serde_json::Value {
    r.done("memory.edit_document", p, &serde_json::json!({
        "entity": note, "offset": offset, "remove": remove, "insert": insert, "source": "UserStated", "written_from": [] }).to_string())
}
/// A JSON value's type as a reader of the answer sees it, for a message.
fn text_of(v: &serde_json::Value) -> String { v["text"].as_str().map(str::to_string).unwrap_or_else(|| format!("{v}")) }

/// ja-ocr's hole 4 (05:11, closed by hole-note-pin): a write of a note answers the pin of the text it wrote, and a
/// read at a pin takes one pin and gives that same pin back. A pin is a pin: a later edit never changes the text it
/// names. Expected: every one of these. (This test should PASS at this head.)
#[test]
fn the_pin_of_a_notes_create_reads_that_text_after_a_revision_and_the_new_pin_reads_the_revision() {
    let r = Running::new();
    r.install("notes");
    let p = place();
    let first = "the plan of ja-ocr: read each page, keep each line with its confidence";
    let revised = "the plan of ja-ocr, revised: read each page, read a line under 0.6 a second time, keep each line";
    let made = plan(&r, &p, first);
    let note = id_of(&made["output"]["note"]);
    let pin = id_of(&made["output"]["pin"]);
    assert_eq!(made["output"]["bytes"], serde_json::json!(first.len()), "the write answers its text's bytes: {made}");
    let read = read_at(&r, &p, &note, serde_json::json!(pin));
    assert_eq!(text_of(&read["output"]), first, "the pin reads the text the write wrote: {read}");
    assert_eq!(read["output"]["pin"], serde_json::json!(pin), "and it gives that same pin: {read}");
    let edit = revise(&r, &p, &note, 0, first.chars().count(), revised);
    let next = id_of(&edit["output"]["pin"]);
    assert_ne!(next, pin, "a revision answers a pin of its own: {edit}");
    let old = read_at(&r, &p, &note, serde_json::json!(pin));
    assert_eq!((text_of(&old["output"]), old["output"]["pin"].clone()), (first.to_string(), serde_json::json!(pin)), "the old pin still reads the old text: {old}");
    let now = read_at(&r, &p, &note, serde_json::Value::Null);
    assert_eq!((text_of(&now["output"]), now["output"]["pin"].clone()), (revised.to_string(), serde_json::json!(next)), "the head reads the revision and its pin: {now}");
    let heads = read_at(&r, &p, &note, now["output"]["version"].clone());
    assert_eq!((text_of(&heads["output"]), heads["output"]["version"].clone()), (revised.to_string(), now["output"]["version"].clone()), "the version as a value is what `at` takes: {heads}");
}

/// ja-ocr's line of 10:05: `memory_edit_document` took a `remove` shorter than the text and left the old tail, and
/// the only length the vault had measured for the note was `notes_create`'s `bytes`. A revision is a splice of
/// CHARACTERS (`core/core-memory/src/moves.rs`, `DocumentChange`: "Where the edit starts, in characters"), cut at the
/// end; `bytes` counts UTF-8 bytes, so for Japanese it is about three times the count the splice takes.
/// Expected and observed: (a) a remove in bytes over-counts, is cut at the end, and is a correct whole replace; (b)
/// a remove of the new text's characters (the 10:05 shape) replaces only that many and leaves the rest of the old
/// text after it. (This test should PASS: the engine does what the documented contract says; no measured character
/// count and no whole-replace verb is the gap, and row hole-doc-replace carries it.)
#[test]
fn a_revision_is_a_character_splice_so_a_remove_in_bytes_is_cut_and_an_undercounted_remove_leaves_the_old_tail() {
    let r = Running::new();
    r.install("notes");
    let p = place();
    let old = "領収書の各行の信頼度を残す。低い行は読み直す。";
    let fresh = "領収書を読み直した: 低い行は 12 件。";
    assert!(old.chars().count() < old.len() && fresh.chars().count() < fresh.len(), "the fixture is written without spaces: the two counts differ");
    // (a) The whole replace with the byte length as `remove`: cut at the end, so the revision is exact.
    let made = plan(&r, &p, old);
    let note = id_of(&made["output"]["note"]);
    let bytes = made["output"]["bytes"].as_u64().expect("bytes") as usize;
    assert_eq!(bytes, old.len(), "`bytes` is UTF-8 length: {made}");
    let edit = revise(&r, &p, &note, 0, bytes, fresh);
    let now = read_at(&r, &p, &note, serde_json::Value::Null);
    assert_eq!(text_of(&now["output"]), fresh, "a remove past the end is cut at the end: {now} (edit {edit})");
    // (b) The 10:05 shape: `remove` = the new text's characters, the old text longer than that.
    let made = plan(&r, &p, old);
    let note = id_of(&made["output"]["note"]);
    let undercount = fresh.chars().count();
    let edit = revise(&r, &p, &note, 0, undercount, fresh);
    let now = read_at(&r, &p, &note, serde_json::Value::Null);
    let old_chars: Vec<char> = old.chars().collect();
    let tail: String = old_chars[undercount.min(old_chars.len())..].iter().copied().collect();
    assert_eq!(text_of(&now["output"]), format!("{fresh}{tail}"), "an undercounted remove leaves the old tail after the new text: {now} (edit {edit})");
}

/// The revision recipe names a text and then an offset: `memory_read_document_at` gives the text and its pin, and
/// `memory_edit_document` takes `{"offset": 0, "remove": <characters taken out>, "insert": <the new text>}`
/// (docs/ops/attach.md:90-98). The edit names no base, so a change made between the read and the revision is inside
/// the `remove` the revision asks for, and is deleted: the offsets are resolved against the head as it stands
/// (core/core-memory/src/moves.rs:527-535 splices the text; the edit row carries no version). Expected: the text
/// written after the read still stands (the revision applies to the text it was computed on, or is refused as stale).
/// Observed: it is deleted, and the head keeps the old text's tail after the new text.
#[test]
fn a_revision_computed_on_an_older_pin_does_not_delete_the_text_written_after_it() {
    let r = Running::new();
    r.install("notes");
    let p = place();
    let old = "the plan: read each receipt once and keep every line with its confidence";
    let made = plan(&r, &p, old);
    let note = id_of(&made["output"]["note"]);
    // The client's read, as the order page tells it: the text and the pin to cite.
    let seen = read_at(&r, &p, &note, serde_json::Value::Null);
    assert_eq!(text_of(&seen["output"]), old, "the read gives the text to revise: {seen}");
    let stale_remove = old.chars().count();
    // After the read, another session of the person puts a line in front of the plan.
    revise(&r, &p, &note, 0, 0, "P: ");
    // The revision computed on the read, sent now: a whole replace of the text it saw.
    let fresh = "the plan, revised: read each receipt twice and keep the lines under 0.6";
    revise(&r, &p, &note, 0, stale_remove, fresh);
    let now = read_at(&r, &p, &note, serde_json::Value::Null);
    assert!(text_of(&now["output"]).starts_with("P: "), "a revision computed on an older pin deleted the text written after it: {:?}", text_of(&now["output"]));
}
