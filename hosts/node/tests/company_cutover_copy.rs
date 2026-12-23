//! `company_cutover`: a company's old requests and jobs held against the ledgers of the host, before and after its
//! move. It says `reconciled` only when every request of the copy is in both ledgers, settled or to be issued again by
//! the lead, and every job is done and the same.

use core_base::hex;
use proofs_host::program::with;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

fn sha256(bytes: &[u8]) -> String {
    hex::encode(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

fn put(base: &Path, name: &str, bytes: impl AsRef<[u8]>) {
    let path = base.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A row of the ledger for a request whose canonical text is `canonical`.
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

/// The files of the copy, by path, with these requests and jobs.
fn ledger(copy: &Path, items: Value, jobs: Value) -> Value {
    let (mut folders, mut files) = (vec![copy.to_path_buf()], vec![]);
    while let Some(folder) = folders.pop() {
        for file in fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|file| file.path())
        {
            if file.is_dir() {
                folders.push(file);
            } else {
                files.push((
                    file.strip_prefix(copy).unwrap().to_path_buf(),
                    sha256(&fs::read(&file).unwrap()),
                ));
            }
        }
    }
    files.sort();
    let artifacts: Vec<Value> = files
        .into_iter()
        .map(|(path, sum)| json!({"path": path, "sha256": sum}))
        .collect();
    json!({"company": "Neon", "artifacts": artifacts, "items": items, "jobs": jobs})
}

/// What the program says of the two ledgers; whether it reconciled them must be `clean`.
#[track_caller]
fn check(copy: &Path, before: &Value, after: &Value, clean: bool) -> String {
    let folder = tempfile::tempdir().unwrap();
    put(folder.path(), "before", before.to_string());
    put(folder.path(), "after", after.to_string());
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
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("Neon");
    put(&copy, "HANDOVER.md", "sheet seven\n");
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
        put(&copy, &format!("turns/{TURN}/{name}.json"), text);
    }
    put(&copy, "turns/.hidden/FETCH.json", "no request");
    put(
        &copy,
        "turns/earlier/PUBLISH.json",
        r#"[{"what":"private-release"}]"#,
    );
    let items = json!([
        entry(
            TURN,
            "JOBS",
            r#"{"id":"N-7","what":"private-paid"}"#,
            Some("paid-proof")
        ),
        entry(TURN, "JOBS", r#"{"id":"N-8","what":"private-open"}"#, None),
        entry(
            TURN,
            "FETCH",
            r#"{"opts":{"a":"α","z":1},"url":"blue"}"#,
            None
        ),
        entry(TURN, "QUEUE-ORDER", r#""N-8""#, None),
        entry(TURN, "PICTURES", r#"{"subject":"strip"}"#, None),
        entry(TURN, "PUBLISH", r#"{"what":"private-release"}"#, None),
        entry(
            TURN,
            "SCRATCH-DELETE",
            r#"{"path":"scratch/old.tmp"}"#,
            None
        ),
        entry(
            "earlier",
            "PUBLISH",
            r#"{"what":"private-release"}"#,
            Some("old-proof")
        ),
    ]);
    let good = ledger(&copy, items, json!([job("N-7", "paid-proof")]));
    let mut turned = good.clone();
    turned["items"].as_array_mut().unwrap().reverse();
    let report = check(&copy, &good, &turned, true);
    let mut lines: Vec<String> = vec![];
    for item in good["items"].as_array().unwrap() {
        let column = |name: &str| item[name].as_str().unwrap();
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
    let item = |change: Value| {
        with(
            &good,
            json!({"items": good["items"].as_array().unwrap().iter().enumerate().map(|(n, item)| if n == 0 { with(item, change.clone()) } else { item.clone() }).collect::<Vec<_>>()}),
        )
    };
    let of_job = |change: Value| with(&good, json!({"jobs": [with(&good["jobs"][0], change)]}));
    let mut lost = good.clone();
    lost["items"].as_array_mut().unwrap().remove(1);
    for (changed, stands_in_both) in [
        (lost, false),
        (item(json!({"state": "interrupted"})), false),
        (item(json!({"receipt": "  "})), false),
        (of_job(json!({"state": "accepted"})), false),
        (item(json!({"state": "pending", "receipt": null})), true),
        (item(json!({"receipt": "another-proof"})), true),
        (of_job(json!({"receipt": "changed"})), true),
        (
            of_job(json!({"outputs": [sha256(b"another result")]})),
            true,
        ),
        (with(&good, json!({"jobs": []})), true),
    ] {
        check(&copy, &good, &changed, false);
        check(&copy, &changed, &changed, stands_in_both);
    }
    // The copy itself changed after the ledgers were made.
    put(&copy, "HANDOVER.md", "sheet eight\n");
    check(&copy, &good, &good, false);
}

/// A request is known by the bytes Python's `json.dumps` gives it with sorted keys and no spaces.
#[test]
fn canonical_bytes_match_python_rules() {
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("Neon");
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
    put(
        &copy,
        "turns/t1/FETCH.json",
        format!(r#"{{"fetch":[{}]}}"#, written.join(",")),
    );
    let items: Vec<Value> = pairs
        .iter()
        .map(|(_, canonical)| entry("t1", "FETCH", canonical, None))
        .collect();
    let good = ledger(&copy, json!(items), json!([]));
    check(&copy, &good, &good, true);
    let mut spaced = good.clone();
    spaced["items"][1] = entry("t1", "FETCH", &pairs[1].1.replace(':', ": "), None);
    check(&copy, &spaced, &spaced, false);
}

/// The id a request gave itself names no job: equal ids in two turns, or in one, are requests of their own.
#[test]
fn jobs_json_id_is_not_coupled_to_manifest_jobs() {
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("Neon");
    let (one, two) = (r#"{"id":"bench","v":1}"#, r#"{"id":"bench","v":2}"#);
    put(&copy, "turns/t1/JOBS.json", format!("[{one},{two}]"));
    put(&copy, "turns/t2/JOBS.json", format!("[{one}]"));
    for receipt in [None, Some("r2")] {
        let items = json!([
            entry("t1", "JOBS", one, Some("r1")),
            entry("t1", "JOBS", two, None),
            entry("t2", "JOBS", one, receipt)
        ]);
        for jobs in [json!([]), json!([job("order-42", "r1")])] {
            let good = ledger(&copy, items.clone(), jobs);
            check(&copy, &good, &good, true);
        }
    }
}

// Guards against a settled paid request being reissued and charged twice.
#[test]
fn pending_item_with_a_receipt_is_held_not_reconciled() {
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("Neon");
    put(&copy, "turns/t1/FETCH.json", r#"[{"url":"blue"}]"#);
    let mut item = entry("t1", "FETCH", r#"{"url":"blue"}"#, Some("paid-proof"));
    item["state"] = json!("pending");
    let both = ledger(&copy, json!([item]), json!([]));
    check(&copy, &both, &both, false);
}

// Guards against private files outside the roots being copied through a linked path.
#[test]
fn cutover_refuses_a_symlinked_root_argument() {
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("Neon");
    put(&copy, "HANDOVER.md", "sheet seven\n");
    let good = ledger(&copy, json!([]), json!([]));
    check(&copy, &good, &good, true);
    let linked_copy = folder.path().join("linked-copy");
    std::os::unix::fs::symlink(&copy, &linked_copy).unwrap();
    check(&linked_copy, &good, &good, false);
    let linked_parent = folder.path().join("linked-parent");
    std::os::unix::fs::symlink(folder.path(), &linked_parent).unwrap();
    check(&linked_parent.join("Neon"), &good, &good, false);
}
