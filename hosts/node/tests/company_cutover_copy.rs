//! Exercise the installed M3 functions with two local hosts. Nothing points at a
//! trial vault, company directory, or live job runner.

use rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

const HANDOVER: &str =
    "Neon spectrum census, sheet seven.\nKeep the reference strip.\nEnd of handover.\n";
const HISTORY: &str = "Neon: calibrated the red line.\nNeon: kept the blue line.\n";
const INSIDE: &str = "New Neon handover from inside.\nKeep the baseline for the next shift.\n";
const NEWER: &str = "Later still: the old loop saved this after the first export.\n";
const FOREIGN: &str = "Neon spectrum census in another company: violet-quartz-private";
const TURN: &str = "20261208-0607";

fn put(base: &Path, name: &str, bytes: impl AsRef<[u8]>) {
    let path = base.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn text(base: &Path, name: &str) -> String {
    fs::read_to_string(base.join(name)).unwrap()
}

fn read(base: &Path, name: &str) -> Value {
    serde_json::from_str(&text(base, name)).unwrap()
}

fn digest(bytes: &[u8]) -> String {
    let provider = TLS13_AES_128_GCM_SHA256
        .tls13()
        .unwrap()
        .common
        .hash_provider;
    core_base::hex::encode(provider.hash(bytes).as_ref())
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut contents = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for file in fs::read_dir(dir).unwrap() {
            let file = file.unwrap();
            let path = file.path();
            if file.file_type().unwrap().is_dir() {
                dirs.push(path);
            } else {
                assert!(file.file_type().unwrap().is_file());
                contents.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    contents
}

// Ledger entries are made from known individual submissions, independently of
// the formatting, envelope and repeated records in the old turn files.
fn entry(turn: &str, kind: &str, canonical: &str, receipt: Option<&str>) -> Value {
    let hash = digest(canonical.as_bytes());
    json!({"turn": turn, "kind": kind, "key": &hash[..24], "sha256": hash,
        "receipt": receipt, "state": if receipt.is_some() { "settled" } else { "pending" }})
}

fn fixture(copy: &Path) {
    put(copy, "HANDOVER.md", HANDOVER);
    put(
        copy,
        "CHARTER.md",
        "Neon measures spectra from old plates.\n",
    );
    put(copy, "loop.log", HISTORY);
    put(copy, "ASK-THE-OWNER.md", "private-open-question\n");
    put(
        copy,
        "LOOP-STATE.json",
        r#"{"waiting_for":"private-open-wake"}"#,
    );
    put(copy, "code/analyse.py", "print('spectrum')\n");
    put(copy, "decisions/colour.md", "Use the blue line.\n");
    put(copy, "memory/sheet.md", "Keep the strip dry.\n");
    put(copy, "results/paid.bin", [0, 255, 18]);
    put(copy, "releases/kept/plate.bin", [2, 18, 7]);
    put(copy, "host/eval", "compare red to blue");
    put(copy, "host/bar", "one clear line");
    let batch = copy.join("turns").join(TURN);
    put(
        &batch,
        "JOBS.json",
        r#"{"jobs":[{"what":"private-paid","id":"N-7"},
        {"what":"private-open","id":"N-8"},{"id":"N-7","what":"private-paid"}]}"#,
    );
    put(&batch, "JOBS-ANSWER.md", "N-7 only, paid.\n");
    put(
        &batch,
        "FETCH.json",
        r#"[{"url":"blue","opts":{"z":1,"a":"\u03b1"}}]"#,
    );
    put(&batch, "QUEUE-ORDER.json", r#"{"items":["N-8"]}"#);
    put(
        &batch,
        "PICTURES.json",
        r#"{"pictures":[{"subject":"strip"}]}"#,
    );
    put(&batch, "PUBLISH.json", r#"{"what":"private-release"}"#);
    put(
        &batch,
        "SCRATCH-DELETE.json",
        r#"{"delete":[{"path":"scratch/old.tmp"}]}"#,
    );
    put(&batch, "DOOR.json", r#"[{"question":"private-door"}]"#);
    put(
        copy,
        "turns/.20261208-0607-FETCH-1/FETCH.json",
        "not-a-request-turn",
    );
    put(
        copy,
        "turns/earlier/PUBLISH.json",
        r#"[{"what":"private-release"}]"#,
    );
    let items = [
        entry(
            TURN,
            "JOBS",
            r#"{"id":"N-7","what":"private-paid"}"#,
            Some("paid-proof"),
        ),
        entry(TURN, "JOBS", r#"{"id":"N-8","what":"private-open"}"#, None),
        entry(
            TURN,
            "FETCH",
            r#"{"opts":{"a":"α","z":1},"url":"blue"}"#,
            None,
        ),
        entry(TURN, "QUEUE-ORDER", r#""N-8""#, None),
        entry(TURN, "PICTURES", r#"{"subject":"strip"}"#, None),
        entry(TURN, "PUBLISH", r#"{"what":"private-release"}"#, None),
        entry(
            TURN,
            "SCRATCH-DELETE",
            r#"{"path":"scratch/old.tmp"}"#,
            None,
        ),
        entry(
            "earlier",
            "PUBLISH",
            r#"{"what":"private-release"}"#,
            Some("old-proof"),
        ),
    ];
    put(copy, "host/items", serde_json::to_vec(&items).unwrap());
    let job = json!({"id":"N-7", "state":"done", "receipt":"paid-proof", "charge":17,
        "package": "code/analyse.py", "eval": "host/eval", "bar": "host/bar",
        "outputs": ["results/paid.bin"]});
    put(copy, "host/jobs/N-7", job.to_string());
    for name in tree(copy).keys() {
        fs::set_permissions(copy.join(name), fs::Permissions::from_mode(0o444)).unwrap();
    }
}

// Observe the complete old job store on every capture. The way back exports
// notes and room turns, not the receipts, charges, inputs or results.
fn observe(copy: &Path) -> Value {
    let files = tree(copy);
    let artifacts: Vec<_> = files
        .iter()
        .map(|(path, data)| json!({"path":path, "sha256":digest(data)}))
        .collect();
    let mut jobs = Vec::new();
    for path in files.keys().filter(|p| p.starts_with("host/jobs")) {
        let mut job: Value = serde_json::from_slice(&files[path]).unwrap();
        for field in ["package", "eval", "bar"] {
            let file = Path::new(job[field].as_str().unwrap());
            job[field] = json!(digest(&files[file]));
        }
        for output in job["outputs"].as_array_mut().unwrap() {
            let file = Path::new(output.as_str().unwrap());
            *output = json!(digest(&files[file]));
        }
        jobs.push(job);
    }
    json!({"company":"Neon", "artifacts":artifacts, "items":read(copy,"host/items"), "jobs":jobs})
}

fn run_checker(copy: &Path, before: &Value, after: &Value) -> (bool, String) {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "before", before.to_string());
    put(dir.path(), "after", after.to_string());
    let out = Command::new(env!("CARGO_BIN_EXE_company_cutover"))
        .env_clear()
        .current_dir(dir.path())
        .arg(copy)
        .args(["before", "after"])
        .output()
        .unwrap();
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), report)
}

fn check(copy: &Path, before: &Value, after: &Value, clean: bool) -> String {
    let (ok, report) = run_checker(copy, before, after);
    assert_eq!(ok, clean, "{report}");
    if !clean {
        assert_eq!(report.lines().last(), Some("HOLD"), "{report}");
    }
    report
}

fn snapshot_manifest(copy: &Path, items: Value, jobs: Value) -> Value {
    let artifacts: Vec<_> = tree(copy)
        .iter()
        .map(|(path, data)| json!({"path": path, "sha256": digest(data)}))
        .collect();
    json!({"company": "Neon", "artifacts": artifacts, "items": items, "jobs": jobs})
}

// M3's own scratch pairing and authenticated reads. Keep the evidence outside
// the pair so cleanup can run even on an assertion failure.
const ROUND_TRIP: &str = r#"
set -euo pipefail
. tools/m3/move_company_in.sh
. tools/m2/seat.sh
. tools/m3/move_company_back.sh
m1_config
T=$HOME/pair
mkdir "$T"
trap m1_cleanup EXIT
fail() {
    echo "M3: $WHY" >&2
    exit 1
}
need_a && need_pack notes && need_pack talk && need_pack gpu && need_b || fail
PA=$M1_PROGRAM
PB=$TB/o
FA=$T
DOOR_A=$T/a.keys/door
DOOR_B=$TB/b.keys/door
SEAT_A=$T/a.seat
SEAT_B=$TB/b.seat
F=$HOME/projection
orders() {
    oa call gpu.order.list --place "$COMPANY" null | unwrap > "$HOME/$1.orders"
}
observe() {
    orders "$1"
    notes_of a "$HOME/$1.notes" || fail
    room_of a "$HOME/$1.room" || fail
    cp "$FA/lead-Neon.made" "$HOME/$1.record"
    cp "$FA/places" "$HOME/$1.places"
    cp "$FA/rooms" "$HOME/$1.rooms"
}
move_company_in Other "$HOME/other" > "$T/other" || fail
back_read "$HANDOVER" "$HOME/other.plan" || fail
move_company_in Neon "$F" > "$T/first" || fail
observe first
back_read "$HANDOVER" "$HOME/carried" || fail
move_company_in Neon "$F" > "$T/again" || fail
observe again

lead() {
    ( cd "$F" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KA" \
        ONEIRON_PLACE="$COMPANY" ONEIRON_ROOM="$ROOM" ONEIRON_SESSION=neon-session "$PA" "$@" )
}
lead hook start --query 'Neon spectrum census' > "$HOME/recall"
lead call notes.create --place "$COMPANY" "$(cat "$HOME/plan")" | unwrap > "$HOME/wrote"
printf 'asked: Neon spectrum census\ndone and said: strip-count-verified\n' | lead hook end > "$HOME/end"
turn_kept || fail
test -n "$TURN"
orders inside
cp "$T/a.room" "$HOME/inside.room"
cp "$T/b.room" "$HOME/peer.room"
cp "$T/a.notes" "$HOME/inside.notes"
cp "$T/b.notes" "$HOME/peer.notes"
lead_b call notes.brief.view --place "$COMPANY" "{\"note\":\"$HANDOVER\"}" | unwrap > "$HOME/peer.plan"

move_company_back Neon "$F" > "$T/back1" || fail
observe back1
cp "$F/HANDOVER.md" "$HOME/exported"
cp "$HOME/newer" "$F/HANDOVER.md"
move_company_back Neon "$F" > "$T/back2" || fail
observe back2
test "$BACK_WROTE" = 0
printf '%s\n' "$BACK_DIR" > "$HOME/dated"
"#;

// As in the other M3 rehearsals, the public runner supplies the linked host;
// ordinary workspace tests share the one already built beside host-node.
fn oneiron() -> PathBuf {
    std::env::var_os("M1_PROGRAM")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron"))
        .canonicalize()
        .expect("build host-home --bin oneiron or set M1_PROGRAM")
}

fn rehearse(dir: &Path, copy: &Path) {
    let projection = dir.join("projection");
    fs::create_dir(&projection).unwrap();
    // Positive list: no request, ask, wake, answer, ledger or release goes live.
    for file in ["HANDOVER.md", "CHARTER.md", "loop.log"] {
        put(&projection, file, fs::read(copy.join(file)).unwrap());
    }
    put(dir, "other/HANDOVER.md", FOREIGN);
    put(dir, "newer", NEWER);
    let plan = json!({"kind":"plan", "title":"Neon inside", "text":INSIDE, "tags":[], "about":[],
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},
        "source":"Observed", "written_from":[], "origin":null});
    put(dir, "plan", plan.to_string());
    let result = Command::new("bash")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .env_clear()
        .env("HOME", dir)
        .env("PATH", "/usr/bin:/bin")
        .env("M1_CONFIG", "/dev/null")
        .env("M1_PROGRAM", oneiron())
        .args(["-c", ROUND_TRIP])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "M3 failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn stable(dir: &Path, first: &str, second: &str, notes: usize, turns: usize) {
    for part in ["record", "places", "rooms", "notes", "room"] {
        assert_eq!(
            text(dir, &format!("{first}.{part}")),
            text(dir, &format!("{second}.{part}"))
        );
    }
    assert_eq!(
        read(dir, &format!("{first}.notes"))
            .as_array()
            .unwrap()
            .len(),
        notes
    );
    assert_eq!(
        read(dir, &format!("{first}.room"))
            .as_array()
            .unwrap()
            .len(),
        turns
    );
}

fn field<'a>(record: &'a str, name: &str) -> &'a str {
    record
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
}

fn verify_move(dir: &Path) {
    stable(dir, "first", "again", 2, 1);
    stable(dir, "back1", "back2", 4, 2);
    // The retained host still has the paid job. Neither it nor the pending
    // request must appear as a new order at any point in the disposable pair.
    for phase in ["first", "again", "inside", "back1", "back2"] {
        assert_eq!(read(dir, &format!("{phase}.orders")), json!([]));
    }
    let record = text(dir, "first.record");
    let back = text(dir, "back2.record");
    assert!(back.starts_with(&record));
    assert_eq!(text(dir, "first.places"), text(dir, "back2.places"));
    assert_eq!(text(dir, "first.rooms"), text(dir, "back2.rooms"));
    assert_eq!(back.matches("went_back=").count(), 1);
    assert!(!record.contains("held="));
    let lead = field(&record, "person=");
    let room = field(&record, "room=");
    let handover = field(&record, "handover=");
    assert_eq!(text(dir, "other.plan"), FOREIGN);
    assert_eq!(text(dir, "carried"), HANDOVER);
    assert_eq!(read(dir, "peer.plan")["text"], HANDOVER);
    let recall = text(dir, "recall");
    assert!(
        recall
            .lines()
            .any(|line| line.contains("your newest plan") && line.contains(handover))
    );
    assert!(recall.contains("Neon spectrum census, sheet seven."));
    assert!(!recall.contains("violet-quartz-private"));
    assert!(!recall.contains("private-"));
    let inside = read(dir, "inside.room");
    assert_eq!(inside, read(dir, "peer.room"));
    let notes = read(dir, "inside.notes");
    assert_eq!(notes, read(dir, "peer.notes"));
    assert_eq!(notes.as_array().unwrap().len(), 3);
    assert_eq!(inside.as_array().unwrap().len(), 2);
    let kept = inside
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["row"]["author"] == lead)
        .unwrap();
    assert_eq!(kept["end"], "Complete");
    let id = kept["turn"].as_str().unwrap();
    let end = text(dir, "end");
    assert!(
        end.lines()
            .any(|l| l.starts_with(&format!("kept turn {id} ")) && l.ends_with(room))
    );
    let wrote = read(dir, "wrote");
    let plan = wrote["note"].as_str().unwrap();
    let said = kept["messages"].to_string();
    assert!(said.contains("strip-count-verified") && said.contains(plan));
    assert_eq!(text(dir, "exported"), INSIDE);
    assert_eq!(text(dir, "projection/HANDOVER.md"), NEWER);
    for data in tree(&dir.join("projection")).values() {
        assert!(!String::from_utf8_lossy(data).contains("private-"));
    }
    let export = dir.join("projection").join(text(dir, "dated").trim());
    assert_eq!(text(&export, "index.txt").lines().count(), 6);
    assert!(text(&export, &format!("notes/plan-{handover}.md")).ends_with(HANDOVER));
    assert!(text(&export, &format!("notes/plan-{plan}.md")).ends_with(INSIDE));
    assert!(text(&export, &format!("turns/{id}.txt")).contains("strip-count-verified"));
    let old = read(dir, "first.room");
    let log = old[0]["turn"].as_str().unwrap();
    assert!(text(&export, &format!("turns/{log}.txt")).contains(HISTORY));
}

fn verify_report(report: &str, before: &Value) {
    let items = before["items"].as_array().unwrap();
    let mut lines: Vec<_> = items
        .iter()
        .map(|i| {
            let disposition = if i["state"] == "pending" {
                "pending: explicit lead reissue"
            } else {
                "settled"
            };
            let columns = ["turn", "kind", "key"].map(|name| i[name].as_str().unwrap());
            format!("{} {disposition}", columns.join(" "))
        })
        .collect();
    lines.sort();
    lines.push("job N-7 done".into());
    lines.push("reconciled".into());
    assert_eq!(report.lines().collect::<Vec<_>>(), lines);
    let reissue: Vec<_> = report.lines().filter(|s| s.contains("reissue")).collect();
    assert!(
        reissue
            .iter()
            .all(|s| !s.contains(items[0]["key"].as_str().unwrap()))
    );
    assert!(
        reissue
            .iter()
            .any(|s| s.contains(items[1]["key"].as_str().unwrap()))
    );
    assert!(!report.contains("private-"));
}

fn verify_holds(copy: &Path, before: &Value, after: &Value) {
    let mut lost = after.clone();
    lost["items"].as_array_mut().unwrap().remove(1);
    check(copy, before, &lost, false);
    // Even two ledgers agreeing on just the answered part do not cover the batch.
    check(copy, &lost, &lost, false);
    // A pending request can share an id with a completed job, but both
    // exports must agree on the request's state and receipt.
    let mut replay = after.clone();
    replay["items"][0]["state"] = json!("pending");
    replay["items"][0]["receipt"] = Value::Null;
    check(copy, before, &replay, false);
    let report = check(copy, &replay, &replay, true);
    let key = replay["items"][0]["key"].as_str().unwrap();
    assert!(report.contains(&format!("{TURN} JOBS {key} pending: explicit lead reissue")));
    let mut interrupted = after.clone();
    interrupted["items"][0]["state"] = json!("interrupted");
    check(copy, &interrupted, &interrupted, false);
    let mut unpaid = after.clone();
    unpaid["items"][0]["receipt"] = json!("  ");
    check(copy, &unpaid, &unpaid, false);
    let mut wrong_receipt = after.clone();
    wrong_receipt["items"][0]["receipt"] = json!("another-proof");
    check(copy, before, &wrong_receipt, false);
    // The item receipt need not be the job receipt.
    let report = check(copy, &wrong_receipt, &wrong_receipt, true);
    verify_report(&report, &wrong_receipt);
    assert!(!report.contains("another-proof"));
    let mut running = after.clone();
    running["jobs"][0]["state"] = json!("accepted");
    check(copy, &running, &running, false);
    let mut unaccounted = after.clone();
    unaccounted["jobs"] = json!([]);
    check(copy, before, &unaccounted, false);
    let report = check(copy, &unaccounted, &unaccounted, true);
    assert!(report.contains(before["items"][0]["key"].as_str().unwrap()));
    assert!(!report.lines().any(|line| line.starts_with("job ")));
    // A different copy can still have the same number of outputs, the same
    // path and the same receipt, but not the same paid result.
    let scratch = tempfile::tempdir().unwrap();
    let damaged = scratch.path().join("Neon");
    fixture(&damaged);
    fs::remove_file(damaged.join("results/paid.bin")).unwrap();
    put(&damaged, "results/paid.bin", [0, 255, 19]);
    let observed = observe(&damaged);
    assert_ne!(observed["jobs"][0]["outputs"], before["jobs"][0]["outputs"]);
    check(&damaged, before, &observed, false);
    // A byte change alone is enough, even if both ledgers still agree.
    check(&damaged, before, after, false);

    let mut changed = after.clone();
    changed["jobs"][0]["outputs"] = json!([digest(b"a different result")]);
    check(copy, before, &changed, false);
    // Conversely, an unchanged host-only result need not be a snapshot file.
    check(copy, &changed, &changed, true);
    changed["jobs"][0]["package"] = json!(digest(b"host-only package"));
    check(copy, &changed, &changed, true);
}

#[test]
fn company_cutover_copy() {
    let work = tempfile::tempdir().unwrap();
    let dir = work.path();
    let copy = dir.join("Neon");
    fixture(&copy);
    let archive = tree(&copy);
    // The files are already read-only. Also prevent replacing a file or
    // creating a new one during the captures and the round trip.
    let dirs: BTreeSet<_> = archive.keys().flat_map(|p| p.ancestors().skip(1)).collect();
    for dir in &dirs {
        fs::set_permissions(copy.join(dir), fs::Permissions::from_mode(0o555)).unwrap();
    }
    let before = observe(&copy);
    rehearse(dir, &copy);
    verify_move(dir);
    let after = observe(&copy);
    assert_eq!(before["jobs"], after["jobs"]);
    assert_eq!(after["jobs"].as_array().unwrap().len(), 1);
    verify_report(&check(&copy, &before, &after, true), &before);
    let mut reordered = after.clone();
    reordered["items"].as_array_mut().unwrap().reverse();
    verify_report(&check(&copy, &before, &reordered, true), &before);
    verify_holds(&copy, &before, &after);
    assert_eq!(archive, tree(&copy));
    // Restore owner access for TempDir cleanup only.
    for dir in dirs {
        fs::set_permissions(copy.join(dir), fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn all_six_kinds_forms_and_dedup() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    // Turn t1: object-with-list-key (including sibling metadata and duplicate keys),
    // empty lists, any JSON element types, and within-file dedup.
    put(
        &copy,
        "turns/t1/FETCH.json",
        r#"{"fetch":[{"b":2,"a":1},{"a":1,"b":2},42,-0,true,false,null,"",{},[]],"meta":"keep"}"#,
    );
    put(
        &copy,
        "turns/t1/JOBS.json",
        r#"{"jobs":"overwritten","jobs":[{"id":42,"x":1},{"a":"\uD800","a":"ok"},{"b":1e999,"b":1}]}"#,
    );
    put(
        &copy,
        "turns/t1/QUEUE-ORDER.json",
        r#"{"items":["first","first"]}"#,
    );
    put(&copy, "turns/t1/PUBLISH.json", r#"{"publish":[]}"#);
    put(&copy, "turns/t1/PICTURES.json", r#"[]"#);
    put(
        &copy,
        "turns/t1/SCRATCH-DELETE.json",
        r#"{"delete":["tmp/a"]}"#,
    );
    // Turn t2: object-without-list-key (single-item dict form), including empty object
    // and keys that belong to OTHER kinds ("order" on QUEUE-ORDER, "items" on FETCH).
    put(&copy, "turns/t2/FETCH.json", r#"{"items":[1,2]}"#);
    put(&copy, "turns/t2/JOBS.json", r#"{}"#);
    put(&copy, "turns/t2/QUEUE-ORDER.json", r#"{"order":["N-8"]}"#);
    put(&copy, "turns/t2/PUBLISH.json", r#"{"a":1,"a":2}"#);
    put(&copy, "turns/t2/PICTURES.json", r#"[{"a":1,"b":2}]"#);
    put(&copy, "turns/t2/SCRATCH-DELETE.json", r#"["tmp/a"]"#);
    // Cross-kind same item in t1 (same canonical bytes as t1/FETCH item 0).
    put(&copy, "turns/t1/EXTRA.json", "not valid json at all");
    put(&copy, "turns/t1/DOOR.json", "{not-a-kind");
    put(&copy, "turns/t1/fetch.json", "lowercase-not-a-kind");
    put(&copy, "turns/t1/sub/FETCH.json", "too-deep");
    put(&copy, "turns/.hidden/FETCH.json", "hidden-turn");
    put(&copy, "FETCH.json", "top-level-not-a-turn");

    let items = json!([
        entry("t1", "FETCH", r#"{"a":1,"b":2}"#, Some("r1")),
        entry("t1", "FETCH", "42", None),
        entry("t1", "FETCH", "0", None),
        entry("t1", "FETCH", "true", None),
        entry("t1", "FETCH", "false", None),
        entry("t1", "FETCH", "null", None),
        entry("t1", "FETCH", r#""""#, None),
        entry("t1", "FETCH", "{}", None),
        entry("t1", "FETCH", "[]", None),
        entry("t1", "JOBS", r#"{"id":42,"x":1}"#, None),
        entry("t1", "JOBS", r#"{"a":"ok"}"#, None),
        entry("t1", "JOBS", r#"{"b":1}"#, None),
        entry("t1", "QUEUE-ORDER", r#""first""#, Some("r2")),
        entry("t1", "SCRATCH-DELETE", r#""tmp/a""#, None),
        entry("t2", "FETCH", r#"{"items":[1,2]}"#, None),
        entry("t2", "JOBS", "{}", None),
        entry("t2", "QUEUE-ORDER", r#"{"order":["N-8"]}"#, None),
        entry("t2", "PUBLISH", r#"{"a":2}"#, None),
        entry("t2", "PICTURES", r#"{"a":1,"b":2}"#, None),
        entry("t2", "SCRATCH-DELETE", r#""tmp/a""#, Some("r3")),
    ]);
    let ledger = snapshot_manifest(&copy, items, json!([]));
    let report = check(&copy, &ledger, &ledger, true);
    assert!(report.ends_with("reconciled\n"));
    // Both t1 and t2 SCRATCH-DELETE items must appear separately (cross-turn non-dedup).
    assert_eq!(report.matches(" SCRATCH-DELETE ").count(), 2);
    // 16-hex key must HOLD (ruling requires 24 hex characters).
    let mut short_key = ledger.clone();
    let k = short_key["items"][0]["key"].as_str().unwrap().to_owned();
    short_key["items"][0]["key"] = json!(&k[..16]);
    check(&copy, &short_key, &short_key, false);
}

#[test]
fn every_kind_splits_only_its_own_envelope() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    let mut items = Vec::new();
    for (kind, field) in [
        ("FETCH", "fetch"),
        ("JOBS", "jobs"),
        ("QUEUE-ORDER", "items"),
        ("PUBLISH", "publish"),
        ("PICTURES", "pictures"),
        ("SCRATCH-DELETE", "delete"),
    ] {
        let item = r#"{"value":"same"}"#;
        let list = format!("[{item},{item}]");
        let wrapped = format!(r#"{{"{field}":null,"{field}":{list},"\ud800":1e400}}"#);
        for (turn, request) in [("single", item), ("list", &list), ("wrapped", &wrapped)] {
            put(&copy, &format!("turns/{turn}/{kind}.json"), request);
            items.push(entry(turn, kind, item, None));
        }
    }
    let ledger = snapshot_manifest(&copy, Value::Array(items), json!([]));
    let report = check(&copy, &ledger, &ledger, true);
    assert_eq!(report.matches("explicit lead reissue").count(), 18);
}

#[test]
fn nested_items_keep_exact_numbers_and_decoded_keys() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    let (left, right) = ("[".repeat(300), "]".repeat(300));
    let digits = "9".repeat(5000);
    let file =
        format!(r#"{{"fe\u0074ch":[{left}{{"z":-2e-5,"a":1e400,"\u0061":{digits}}}{right}]}}"#);
    put(&copy, "turns/deep/FETCH.json", file);
    let canonical = format!(r#"{left}{{"a":{digits},"z":-2e-05}}{right}"#);
    let items = json!([entry("deep", "FETCH", &canonical, None)]);
    let ledger = snapshot_manifest(&copy, items, json!([]));
    check(&copy, &ledger, &ledger, true);
}

#[test]
fn canonical_bytes_match_python_rules() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    // Strings: all escapes, unescaped '/', U+007F, UTF-8, U+2028/U+2029, surrogate pair,
    // plus key sorting across BMP U+E000 vs supplementary plane U+10000.
    put(
        &copy,
        "turns/t1/FETCH.json",
        concat!(
            r#"[{"\uD800\uDC00":1,"\uE000":2,"z":3,"a":4,"\u007f":5},"#,
            r#""\"\\/\u002f\b\f\n\r\t\u0000\u0007\u000B\u001f\u007f\u03b1\u2028\u2029\uD83D\uDE00"]"#
        ),
    );
    // Arbitrary-size integers and tricky 64-bit floats (plain/scientific boundaries,
    // signed zero, subnormals, underflow, and exact round-to-even midpoint ties).
    put(
        &copy,
        "turns/t1/JOBS.json",
        concat!(
            r#"[0,-0,12345678901234567890123456789012345678901234567890,"#,
            r#"-98765432109876543210987654321098765432109876543210,"#,
            r#"0.0,-0.0,0e0,-0e0,1e-400,-1e-400,"#,
            r#"0.0001,1e-4,0.00009999999999999999,1e-5,1.5e-7,-1.5e-7,"#,
            r#"1.0,1e0,1.5,100000.0,1e15,9999999999999998.0,9999999999999999.0,"#,
            r#"1e16,1.2345678901234568e17,1e100,5e-324,1.7976931348623157e308,"#,
            r#"2.98023223876953125e-8,1125899906842624.25]"#
        ),
    );

    let expected_str = concat!(
        "\"\\\"\\\\//\\b\\f\\n\\r\\t\\u0000\\u0007\\u000b\\u001f\x7fα",
        "\u{2028}\u{2029}😀\""
    );
    let expected_obj = "{\"a\":4,\"z\":3,\"\x7f\":5,\"\u{e000}\":2,\"\u{10000}\":1}";
    let expected_nums = [
        "0",
        "12345678901234567890123456789012345678901234567890",
        "-98765432109876543210987654321098765432109876543210",
        "0.0",
        "-0.0",
        "0.0001",
        "9.999999999999999e-05",
        "1e-05",
        "1.5e-07",
        "-1.5e-07",
        "1.0",
        "1.5",
        "100000.0",
        "1000000000000000.0",
        "9999999999999998.0",
        "1e+16",
        "1.2345678901234568e+17",
        "1e+100",
        "5e-324",
        "1.7976931348623157e+308",
        "2.9802322387695312e-08",
        "1125899906842624.2",
    ];
    let mut items = vec![
        entry("t1", "FETCH", expected_obj, None),
        entry("t1", "FETCH", expected_str, None),
    ];
    for num in expected_nums {
        items.push(entry("t1", "JOBS", num, None));
    }
    let ledger = snapshot_manifest(&copy, Value::Array(items), json!([]));
    check(&copy, &ledger, &ledger, true);

    // Spaced door_reads.py-style digest must NOT match (compact separators required).
    let spaced = "{\"a\": 4, \"z\": 3, \"\x7f\": 5, \"\u{e000}\": 2, \"\u{10000}\": 1}";
    let mut wrong_sep = ledger.clone();
    wrong_sep["items"][0] = entry("t1", "FETCH", spaced, None);
    check(&copy, &wrong_sep, &wrong_sep, false);
}

#[test]
fn unsplit_request_files_hold_with_turn_and_kind() {
    let cases: &[(&str, &str, &[u8])] = &[
        ("t-utf8", "FETCH", &[0xff, 0xfe]),
        ("t-badjson", "JOBS", b"{bad}"),
        ("t-trailing", "PUBLISH", b"[] []"),
        ("t-bom", "PICTURES", b"\xef\xbb\xbf[]"),
        ("t-nan", "FETCH", b"[NaN]"),
        ("t-inf", "JOBS", b"{\"jobs\":[Infinity]}"),
        ("t-ninf", "PUBLISH", b"[{\"x\":-Infinity}]"),
        ("t-nan-dup", "FETCH", b"{\"a\":NaN,\"a\":1}"),
        ("t-ctrl", "FETCH", b"[\"a\nb\"]"),
        ("t-nonlist-obj", "FETCH", b"{\"fetch\":{\"url\":\"x\"}}"),
        ("t-nonlist-null", "JOBS", b"{\"jobs\":null}"),
        ("t-nonlist-qo", "QUEUE-ORDER", b"{\"items\":\"not-a-list\"}"),
        (
            "t-nonlist-dup",
            "JOBS",
            b"{\"jobs\":[{\"id\":\"1\"}],\"jobs\":\"bad\"}",
        ),
        ("t-nonlist-del", "SCRATCH-DELETE", b"{\"delete\":123}"),
        ("t-top-str", "FETCH", b"\"hello\""),
        ("t-top-num", "JOBS", b"42"),
        ("t-top-true", "PUBLISH", b"true"),
        ("t-top-false", "PICTURES", b"false"),
        ("t-top-null", "SCRATCH-DELETE", b"null"),
    ];
    for &(turn, kind, content) in cases {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("Neon");
        put(&copy, &format!("turns/{turn}/{kind}.json"), content);
        let ledger = snapshot_manifest(&copy, json!([]), json!([]));
        let (ok, report) = run_checker(&copy, &ledger, &ledger);
        assert!(!ok, "expected HOLD for {turn} {kind}: {report}");
        assert_eq!(report.lines().last(), Some("HOLD"), "{report}");
        assert!(
            report
                .lines()
                .any(|l| l.contains("HOLD") && l.contains(turn) && l.contains(kind)),
            "expected turn {turn} and kind {kind} in HOLD report: {report}"
        );
    }
}

#[test]
fn uncanonicalizable_items_hold_with_turn_kind_and_position() {
    let cases: &[(&str, &str, &str, usize)] = &[
        ("t-hi0", "FETCH", r#"["\uD800"]"#, 0),
        ("t-hi1", "JOBS", r#"{"jobs":[{"id":"ok"},"\uD800"]}"#, 1),
        ("t-lo1", "PUBLISH", r#"[{"ok":1},{"bad":"\uDC00"}]"#, 1),
        ("t-rev0", "PICTURES", r#"["\uDC00\uD800"]"#, 0),
        (
            "t-mix2",
            "QUEUE-ORDER",
            r#"{"items":["a","b","\uD800\uD83D\uDE00"]}"#,
            2,
        ),
        ("t-key0", "FETCH", r#"{"\uD800":1}"#, 0),
        ("t-ovf0", "SCRATCH-DELETE", r#"[1e309]"#, 0),
        ("t-novf2", "JOBS", r#"[1,2,{"x":-1e309}]"#, 2),
        ("t-max1", "PUBLISH", r#"["ok",1.7976931348623159e308]"#, 1),
    ];
    for &(turn, kind, content, pos) in cases {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("Neon");
        put(&copy, &format!("turns/{turn}/{kind}.json"), content);
        let ledger = snapshot_manifest(&copy, json!([]), json!([]));
        let (ok, report) = run_checker(&copy, &ledger, &ledger);
        assert!(!ok, "expected HOLD for {turn} {kind} pos {pos}: {report}");
        assert_eq!(report.lines().last(), Some("HOLD"), "{report}");
        let pos_text = pos.to_string();
        assert!(
            report.lines().any(|l| l.contains("HOLD")
                && l.contains(turn)
                && l.contains(kind)
                && l.split_whitespace().any(|tok| tok == pos_text)),
            "expected turn {turn}, kind {kind}, pos {pos} in HOLD report: {report}"
        );
        // No 24-hex rack key may be guessed or emitted.
        assert!(
            !report
                .split_whitespace()
                .any(|tok| tok.len() == 24 && tok.bytes().all(|b| b.is_ascii_hexdigit())),
            "must not guess a key: {report}"
        );
    }
}

#[test]
fn host_jobs_match_by_id_and_every_field_without_local_files() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    put(&copy, "HANDOVER.md", HANDOVER);
    let job = |id: &str| {
        json!({
            "id": id, "state": "done", "receipt": format!("receipt-{id}"), "charge": 17,
            "package": digest(b"package"), "eval": digest(b"eval"), "bar": digest(b"bar"),
            "outputs": ["a".repeat(64), "b".repeat(64)]
        })
    };
    let before = snapshot_manifest(&copy, json!([]), json!([job("N-9"), job("N-7")]));
    let mut after = before.clone();
    after["jobs"].as_array_mut().unwrap().reverse();
    let report = check(&copy, &before, &after, true);
    assert_eq!(report, "job N-7 done\njob N-9 done\nreconciled\n");
    for (field, value) in [
        ("id", json!("N-8")),
        ("package", json!(digest(b"new package"))),
        ("eval", json!(digest(b"new eval"))),
        ("bar", json!(digest(b"new bar"))),
        ("state", json!("cancelled")),
        ("receipt", json!("replacement")),
        ("charge", json!(18)),
        ("outputs", json!([digest(b"replacement")])),
    ] {
        let mut changed = after.clone();
        changed["jobs"][0][field] = value;
        check(&copy, &before, &changed, false);
    }
    for (field, value) in [
        ("package", json!("a".repeat(63))),
        ("eval", json!("A".repeat(64))),
        ("bar", json!("g".repeat(64))),
        ("outputs", json!(["A".repeat(64)])),
        ("outputs", json!(["b".repeat(64), "a".repeat(64)])),
        ("outputs", json!(["a".repeat(64), "a".repeat(64)])),
    ] {
        let mut invalid = after.clone();
        invalid["jobs"][0][field] = value;
        check(&copy, &invalid, &invalid, false);
    }
}

#[test]
fn ambiguous_ledgers_hold_even_when_the_exports_agree() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    fixture(&copy);
    let ledger = observe(&copy);
    for name in ["items", "jobs", "artifacts"] {
        let mut twice = ledger.clone();
        twice[name]
            .as_array_mut()
            .unwrap()
            .push(ledger[name][0].clone());
        check(&copy, &twice, &twice, false);
    }
    let mut positional = ledger.clone();
    let file = &ledger["artifacts"][0];
    positional["artifacts"][0] = json!([file["path"], file["sha256"]]);
    check(&copy, &positional, &positional, false);
    let mut ambiguous = ledger.clone();
    ambiguous["items"][1]["state"] = json!({"pending":null});
    check(&copy, &ambiguous, &ambiguous, false);
    let mut missing_receipt = ledger.clone();
    missing_receipt["items"][1]
        .as_object_mut()
        .unwrap()
        .remove("receipt");
    check(&copy, &missing_receipt, &missing_receipt, false);
    let mut pending_empty = ledger.clone();
    pending_empty["items"][1]["receipt"] = json!("");
    check(&copy, &pending_empty, &pending_empty, false);
    let mut neg_charge = ledger.clone();
    neg_charge["jobs"][0]["charge"] = json!(-1);
    check(&copy, &neg_charge, &neg_charge, false);
    let mut unsorted_out = ledger.clone();
    unsorted_out["jobs"][0]["outputs"] = json!(["out-b", "out-a"]);
    check(&copy, &unsorted_out, &unsorted_out, false);
    let mut dup_out = ledger.clone();
    dup_out["jobs"][0]["outputs"] = json!(["out-a", "out-a"]);
    check(&copy, &dup_out, &dup_out, false);
    // Equivalent nonnegative decimal charge representations reconcile cleanly.
    let mut alt_charge = ledger.clone();
    alt_charge["jobs"][0]["charge"] = json!(17.0);
    check(&copy, &ledger, &alt_charge, true);
    // Terminal states failed and cancelled reconcile; non-terminal states HOLD.
    for state in ["failed", "cancelled"] {
        let mut term = ledger.clone();
        term["jobs"][0]["state"] = json!(state);
        check(&copy, &term, &term, true);
    }
    for state in ["running", "completed", "pending"] {
        let mut nonterm = ledger.clone();
        nonterm["jobs"][0]["state"] = json!(state);
        check(&copy, &nonterm, &nonterm, false);
    }
}

#[test]
fn inventories_are_not_old_work_even_when_stored_with_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    fixture(&copy);
    let before = observe(&copy);
    let after = observe(&copy);
    put(&copy, "before.json", before.to_string());
    put(&copy, "after.json", after.to_string());
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_company_cutover"))
            .env_clear()
            .current_dir(&copy)
            .args([".", "before.json", "after.json"])
            .output()
            .unwrap()
    };
    let out = run();
    assert!(out.status.success());
    verify_report(&String::from_utf8(out.stdout).unwrap(), &before);
    put(&copy, "turns/later/other.json", "not in either inventory");
    assert!(!run().status.success());
}

#[test]
fn distinct_requests_can_share_an_id_and_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    fixture(&copy);
    let second = r#"{"id":"N-7","what":"another"}"#;
    put(&copy, "turns/later/JOBS.json", second);
    let missing_later = observe(&copy);
    let mut ledger = missing_later.clone();
    ledger["items"].as_array_mut().unwrap().push(entry(
        "later",
        "JOBS",
        second,
        Some("paid-proof"),
    ));
    verify_report(&check(&copy, &ledger, &ledger, true), &ledger);
    let report = check(&copy, &ledger, &missing_later, false);
    assert!(report.contains("HOLD later JOBS"));
    assert!(!report.contains("paid-proof"));
    assert!(!report.contains("reissue"));
}

#[test]
fn jobs_json_id_is_not_coupled_to_manifest_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let done_job = |id: &str, receipt: &str| {
        json!({
            "id": id, "state": "done", "receipt": receipt, "charge": 17,
            "package": digest(b"package"), "eval": digest(b"eval"), "bar": digest(b"bar"),
            "outputs": [digest(b"output")]
        })
    };
    let reconciled = |copy: &Path, items: Value, jobs: Value| {
        let ledger = snapshot_manifest(copy, items, jobs);
        let report = check(copy, &ledger, &ledger, true);
        assert_eq!(report.lines().last(), Some("reconciled"), "{report}");
        assert!(!report.contains("HOLD"), "{report}");
        for item in ledger["items"].as_array().unwrap() {
            let turn = item["turn"].as_str().unwrap();
            let key = item["key"].as_str().unwrap();
            let state = item["state"].as_str().unwrap();
            let expected = format!("{turn} JOBS {key} {state}");
            assert!(
                report.lines().any(|line| line.starts_with(&expected)),
                "{report}"
            );
        }
        ledger
    };

    let copy = dir.path().join("assigned");
    let request = r#"{"id":"req-1","package":"p"}"#;
    put(
        &copy,
        "turns/t1/JOBS.json",
        format!(r#"{{"jobs":[{request}]}}"#),
    );
    let items = json!([entry("t1", "JOBS", request, Some("rcpt-1"))]);
    reconciled(&copy, items.clone(), json!([]));
    let before = reconciled(&copy, items, json!([done_job("order-42", "rcpt-1")]));

    // Each ledger must still match its counterpart, independently of the other.
    for receipt in [None, Some("changed")] {
        let mut after = before.clone();
        after["items"][0] = entry("t1", "JOBS", request, receipt);
        let report = check(&copy, &before, &after, false);
        assert!(report.contains("HOLD t1 JOBS"));
    }
    for (field, value) in [
        ("receipt", json!("changed")),
        ("state", json!("failed")),
        ("package", json!(digest(b"changed"))),
    ] {
        let mut after = before.clone();
        after["jobs"][0][field] = value;
        let report = check(&copy, &before, &after, false);
        assert!(report.contains("HOLD job order-42"));
    }

    let copy = dir.path().join("repeated");
    let repeated = r#"{"id":"N-7","what":"eval"}"#;
    for turn in ["t1", "t2"] {
        put(
            &copy,
            &format!("turns/{turn}/JOBS.json"),
            format!("[{repeated}]"),
        );
    }
    for receipt in [None, Some("r2")] {
        let items = json!([
            entry("t1", "JOBS", repeated, Some("r1")),
            entry("t2", "JOBS", repeated, receipt)
        ]);
        reconciled(&copy, items, json!([done_job("N-7", "r1")]));
    }

    let first = r#"{"id":"bench","v":1}"#;
    let second = r#"{"id":"bench","v":2}"#;
    let pending = entry("t1", "JOBS", first, None);
    let copy = dir.path().join("apart");
    put(&copy, "turns/t1/JOBS.json", format!("[{first}]"));
    put(&copy, "turns/t2/JOBS.json", format!("[{second}]"));
    let items = json!([pending, entry("t2", "JOBS", second, None)]);
    reconciled(&copy, items, json!([]));

    let copy = dir.path().join("together");
    put(&copy, "turns/t1/JOBS.json", format!("[{first},{second}]"));
    let items = json!([pending, entry("t1", "JOBS", second, None)]);
    reconciled(&copy, items, json!([]));
}

#[test]
fn retained_bytes_and_unique_paths_are_required() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("Neon");
    fixture(&copy);
    let ledger = observe(&copy);
    // Same manifest file passed twice or hardlinked must HOLD.
    let manifests = tempfile::tempdir().unwrap();
    let m1 = manifests.path().join("m1");
    let m2 = manifests.path().join("m2");
    fs::write(&m1, ledger.to_string()).unwrap();
    let same = Command::new(env!("CARGO_BIN_EXE_company_cutover"))
        .env_clear()
        .arg(&copy)
        .arg(&m1)
        .arg(&m1)
        .output()
        .unwrap();
    assert!(!same.status.success());
    fs::hard_link(&m1, &m2).unwrap();
    let hard = Command::new(env!("CARGO_BIN_EXE_company_cutover"))
        .env_clear()
        .arg(&copy)
        .arg(&m1)
        .arg(&m2)
        .output()
        .unwrap();
    assert!(!hard.status.success());

    let result = copy.join("results/paid.bin");
    fs::rename(&result, dir.path().join("original")).unwrap();
    check(&copy, &ledger, &ledger, false);
    fs::write(&result, [0, 255, 19]).unwrap();
    check(&copy, &ledger, &ledger, false);
    fs::remove_file(&result).unwrap();
    symlink(dir.path().join("original"), &result).unwrap();
    check(&copy, &ledger, &ledger, false);
    fs::remove_file(&result).unwrap();
    fs::hard_link(dir.path().join("original"), &result).unwrap();
    check(&copy, &ledger, &ledger, false);
}
