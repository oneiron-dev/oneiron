//! Reconciliation requires matching requests and settled jobs in both ledgers.
//! The report must reveal no private text.

use core_base::hex;
use proofs_host::program::{text, with};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

fn sha256(bytes: &[u8]) -> String {
    hex::encode(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

// The CLI checks every ancestor of an input path. macOS aliases both /tmp and /var.
fn folder() -> tempfile::TempDir {
    tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

struct CompanyCopy {
    root: tempfile::TempDir,
    files: BTreeMap<String, String>,
}

impl CompanyCopy {
    fn new() -> Self {
        Self {
            root: folder(),
            files: BTreeMap::new(),
        }
    }

    fn path(&self) -> std::path::PathBuf {
        self.root.path().join("Neon")
    }

    fn put(&mut self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes.as_ref()).unwrap();
        self.files.insert(name.to_owned(), sha256(bytes.as_ref()));
    }

    fn ledger(&self, items: Value, jobs: Value) -> Value {
        let artifacts: Vec<_> = self
            .files
            .iter()
            .map(|(path, sha)| json!({"path":path,"sha256":sha}))
            .collect();
        json!({"company":"Neon","artifacts":artifacts,"items":items,"jobs":jobs})
    }
}

fn entry(turn: &str, kind: &str, canonical: &str, receipt: Option<&str>) -> Value {
    let hash = sha256(canonical.as_bytes());
    let state = if receipt.is_some() {
        "settled"
    } else {
        "pending"
    };
    json!({"turn": turn, "kind": kind, "key": hash[..24], "sha256": hash, "receipt": receipt, "state": state})
}

fn job(id: &str, receipt: &str) -> Value {
    let of = |text: &str| sha256(text.as_bytes());
    json!({"id": id, "state": "done", "receipt": receipt, "charge": 17, "package": of("package"), "eval": of("eval"), "bar": of("bar"), "outputs": [of("output")]})
}

#[track_caller]
fn check(copy: &Path, before: &Value, after: &Value, clean: bool) -> String {
    let folder = folder();
    fs::write(folder.path().join("before"), before.to_string()).unwrap();
    fs::write(folder.path().join("after"), after.to_string()).unwrap();
    let mut program = Command::new(env!("CARGO_BIN_EXE_company_cutover"));
    let out = program
        .env_clear()
        .current_dir(folder.path())
        .arg(copy)
        .args(["before", "after"])
        .output()
        .unwrap();
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.stderr.is_empty() && out.status.success() == clean,
        "{report}"
    );
    assert_eq!(
        report.lines().last(),
        Some(if clean { "reconciled" } else { "HOLD" }),
        "{report}"
    );
    report
}

const TURN: &str = "20261208-0607";

#[test]
fn company_cutover_copy() {
    let mut copy = CompanyCopy::new();
    copy.put("HANDOVER.md", "sheet seven\n");
    // Every kind of request, in every shape its file may have, one of them twice; a hidden folder is no turn.
    for (name, text) in [
        (
            "JOBS",
            r#"{"jobs":[{"what":"private-paid","id":"N-7"},{"what":"private-open","id":"N-8"},{"id":"N-7","what":"private-paid"}]}"#,
        ),
        ("FETCH", r#"[{"url":"blue","opts":{"z":1,"a":"α"}}]"#),
        ("QUEUE-ORDER", r#"{"items":["N-8"]}"#),
        ("PICTURES", r#"{"pictures":[{"subject":"strip"}]}"#),
        ("PUBLISH", r#"{"what":"private-release"}"#),
        (
            "SCRATCH-DELETE",
            r#"{"delete":[{"path":"scratch/old.tmp"}]}"#,
        ),
        ("DOOR", r#"[{"question":"private-door"}]"#),
    ] {
        copy.put(&format!("turns/{TURN}/{name}.json"), text);
    }
    copy.put("turns/.hidden/FETCH.json", "no request");
    copy.put(
        "turns/earlier/PUBLISH.json",
        r#"[{"what":"private-release"}]"#,
    );
    let pending = |kind, canonical| entry(TURN, kind, canonical, None);
    let paid = r#"{"id":"N-7","what":"private-paid"}"#;
    let release = r#"{"what":"private-release"}"#;
    let items = json!([
        entry(TURN, "JOBS", paid, Some("paid-proof")),
        pending("JOBS", r#"{"id":"N-8","what":"private-open"}"#),
        pending("FETCH", r#"{"opts":{"a":"α","z":1},"url":"blue"}"#),
        pending("QUEUE-ORDER", r#""N-8""#),
        pending("PICTURES", r#"{"subject":"strip"}"#),
        pending("PUBLISH", release),
        pending("SCRATCH-DELETE", r#"{"path":"scratch/old.tmp"}"#),
        entry("earlier", "PUBLISH", release, Some("old-proof")),
    ]);
    let good = copy.ledger(items, json!([job("N-7", "paid-proof")]));
    let mut turned = good.clone();
    turned["items"].as_array_mut().unwrap().reverse();
    let report = check(&copy.path(), &good, &turned, true);
    let mut lines: Vec<String> = vec![];
    for item in good["items"].as_array().unwrap() {
        let column = |name: &str| text(&item[name]);
        let state = if column("state") == "pending" {
            "pending: explicit lead reissue"
        } else {
            "settled"
        };
        lines.push(format!(
            "{} {} {} {state}",
            column("turn"),
            column("kind"),
            column("key")
        ));
    }
    lines.sort();
    lines.extend(["job N-7 done".into(), "reconciled".into()]);
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        lines,
        "and nothing of what was asked"
    );

    // One change in one ledger holds; the same change in both holds when it leaves something open or untold.
    let changed = |table: &str, change: Value| {
        let mut edited = good.clone();
        edited[table][0] = with(&good[table][0], change);
        edited
    };
    let mut lost = good.clone();
    lost["items"].as_array_mut().unwrap().remove(1);
    for (altered, stands_in_both) in [
        (lost, false),
        (changed("items", json!({"state": "interrupted"})), false),
        (changed("items", json!({"receipt": "  "})), false),
        (changed("jobs", json!({"state": "accepted"})), false),
        (
            changed("items", json!({"state": "pending", "receipt": null})),
            true,
        ),
        (changed("items", json!({"receipt": "another-proof"})), true),
        (changed("jobs", json!({"receipt": "changed"})), true),
        (
            changed("jobs", json!({"outputs": [sha256(b"another result")]})),
            true,
        ),
        (with(&good, json!({"jobs": []})), true),
    ] {
        check(&copy.path(), &good, &altered, false);
        check(&copy.path(), &altered, &altered, stands_in_both);
    }
    // The copy itself changed after the ledgers were made.
    copy.put("HANDOVER.md", "sheet eight\n");
    check(&copy.path(), &good, &good, false);
}

/// A request is known by the bytes Python's `json.dumps` gives it with sorted keys and no spaces.
#[test]
fn canonical_bytes_match_python_rules() {
    let mut copy = CompanyCopy::new();
    let (open, close, digits) = ("[".repeat(300), "]".repeat(300), "9".repeat(5000));
    let strings = r#""\"\\//\b\f\n\r\t\u0000\u0007\u000B\u001f\u007fα  😀""#;
    let mut pairs: Vec<(String, String)> = vec![
        (
            format!(r#"{open}{{"z":-2e-5,"a":1e400,"a":{digits}}}{close}"#),
            format!(r#"{open}{{"a":{digits},"z":-2e-05}}{close}"#),
        ),
        (
            r#"{"𐀀":1,"":2,"z":3,"a":4,"\u007f":5}"#.into(),
            "{\"a\":4,\"z\":3,\"\x7f\":5,\"\u{e000}\":2,\"\u{10000}\":1}".into(),
        ),
        (
            strings.into(),
            "\"\\\"\\\\//\\b\\f\\n\\r\\t\\u0000\\u0007\\u000b\\u001f\x7fα\u{2028}\u{2029}😀\""
                .into(),
        ),
    ];
    for (written, canonical) in [
        ("-0", "0"),
        (
            "-98765432109876543210987654321098765432109876543210",
            "-98765432109876543210987654321098765432109876543210",
        ),
        ("0e0", "0.0"),
        ("-1e-400", "-0.0"),
        ("1e-4", "0.0001"),
        ("0.00009999999999999999", "9.999999999999999e-05"),
        ("1.5e-7", "1.5e-07"),
        ("1e0", "1.0"),
        ("1e15", "1000000000000000.0"),
        ("9999999999999999.0", "1e+16"),
        ("1.2345678901234568e17", "1.2345678901234568e+17"),
        ("5e-324", "5e-324"),
        ("1.7976931348623157e308", "1.7976931348623157e+308"),
        ("2.98023223876953125e-8", "2.9802322387695312e-08"),
        ("1125899906842624.25", "1125899906842624.2"),
    ] {
        pairs.push((written.into(), canonical.into()));
    }
    let written: Vec<&str> = pairs.iter().map(|(written, _)| written.as_str()).collect();
    copy.put(
        "turns/t1/FETCH.json",
        format!(r#"{{"fetch":[{}]}}"#, written.join(",")),
    );
    let items: Vec<Value> = pairs
        .iter()
        .map(|(_, canonical)| entry("t1", "FETCH", canonical, None))
        .collect();
    let good = copy.ledger(json!(items), json!([]));
    check(&copy.path(), &good, &good, true);
    let mut spaced = good.clone();
    spaced["items"][1] = entry("t1", "FETCH", &pairs[1].1.replace(':', ": "), None);
    check(&copy.path(), &spaced, &spaced, false);
}

/// The id a request gave itself names no job: equal ids in two turns, or in one, are requests of their own.
#[test]
fn jobs_json_id_is_not_coupled_to_manifest_jobs() {
    let mut copy = CompanyCopy::new();
    let (one, two) = (r#"{"id":"bench","v":1}"#, r#"{"id":"bench","v":2}"#);
    copy.put("turns/t1/JOBS.json", format!("[{one},{two}]"));
    copy.put("turns/t2/JOBS.json", format!("[{one}]"));
    for receipt in [None, Some("r2")] {
        let items = json!([
            entry("t1", "JOBS", one, Some("r1")),
            entry("t1", "JOBS", two, None),
            entry("t2", "JOBS", one, receipt)
        ]);
        for jobs in [json!([]), json!([job("order-42", "r1")])] {
            let good = copy.ledger(items.clone(), jobs);
            check(&copy.path(), &good, &good, true);
        }
    }
}

// Guards against a settled paid request being reissued and charged twice.
#[test]
fn pending_item_with_a_receipt_is_held_not_reconciled() {
    let mut copy = CompanyCopy::new();
    copy.put("turns/t1/FETCH.json", r#"[{"url":"blue"}]"#);
    let mut item = entry("t1", "FETCH", r#"{"url":"blue"}"#, Some("paid-proof"));
    item["state"] = json!("pending");
    let both = copy.ledger(json!([item]), json!([]));
    check(&copy.path(), &both, &both, false);
}

// Guards against private files outside the roots being copied through a linked path.
#[test]
fn cutover_refuses_a_symlinked_root_argument() {
    let mut copy = CompanyCopy::new();
    copy.put("HANDOVER.md", "sheet seven\n");
    let good = copy.ledger(json!([]), json!([]));
    check(&copy.path(), &good, &good, true);
    let linked_copy = copy.root.path().join("linked-copy");
    std::os::unix::fs::symlink(copy.path(), &linked_copy).unwrap();
    check(&linked_copy, &good, &good, false);
    let linked_parent = copy.root.path().join("linked-parent");
    std::os::unix::fs::symlink(copy.root.path(), &linked_parent).unwrap();
    check(&linked_parent.join("Neon"), &good, &good, false);
}
