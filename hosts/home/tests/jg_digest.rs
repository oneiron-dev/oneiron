//! The stage `digest.py` of jobs and grants, over a port in memory: one short envelope a day for the lead to present,
//! handed on once, its cursors moved only by the counterparty's own receipt.
use proofs_host::program::with;
use proofs_host::stage::Stage;
use serde_json::{Value, json};

const NOW: u64 = 1_797_600_000_000;

/// The desk with one page, two matches of which one is on the page, and two finds of which one is a resident's.
fn stage() -> Stage {
    let mut s = Stage::of("jobs_grants");
    s.ctx = json!({"vault": "v", "place": "p", "room": "kitchen", "lead": "mika", "principal": "mika", "event_id": "e",
        "route": {"kind": "addressed", "from": "mika", "to": "Ann"}, "now_ms": NOW, "rights": {"digest": true, "residents": ["res"], "paused": false}});
    s.args = json!({"day": "2026-12-18", "mode": "daily", "cutoff_ms": NOW});
    let job = json!({"open": true, "checked": "open", "rank": 1, "changed_ms": NOW - 5, "readings": "PRIVATE"});
    let find = json!({"source": "resident", "status": "open", "score": 1, "at_ms": NOW - 5});
    let fields = |title: &str| json!({"title": title, "company": "Acme", "pay": "PRIVATE"});
    for (kind, data) in [
        (
            "pages",
            json!({"generation": "g", "stale": false, "anchors": {"r1": "#row-r1"}}),
        ),
        (
            "matches",
            json!({"rows": [with(&job, json!({"key": "a", "row_id": "r1", "fields": fields("Job <b>")})), with(&job, json!({"key": "b", "row_id": "r2", "fields": fields("No page")}))]}),
        ),
        (
            "finds",
            json!({"rows": [with(&find, json!({"id": "z", "actor": "res", "fields": fields("Grant")})), with(&find, json!({"id": "y", "actor": "other", "fields": fields("Stranger's")}))]}),
        ),
    ] {
        s.pins[kind] = s.put(kind, None, data);
    }
    s
}

/// The envelope composed of all but the parts named unavailable.
fn composed(s: &mut Stage, without: &[&str]) -> Value {
    let reply = s.step("digest", "compose", json!({"unavailable": without}));
    let pins = s.pins.as_object_mut().unwrap();
    pins.remove("envelope").unwrap_or(json!(reply["status"]))
}

/// How the lead's `accept` or `recover` of an envelope ends.
fn hand(s: &mut Stage, op: &str, envelope: &Value) -> Value {
    let args = with(
        &s.args,
        json!({"inputs": {"envelope": envelope}, "body": {}}),
    );
    s.run("digest", op, args)["status"].clone()
}

/// What the digest record says: the day accepted, the two cursors, whether it was delivered, how many wait.
fn record(s: &mut Stage) -> Value {
    let row = s.row("digest", None);
    json!([
        row["accepted_day"],
        row["listing_cursor"],
        row["find_cursor"],
        row["delivered"],
        row["pending"].as_object().unwrap().len()
    ])
}

/// Only what the page links and a resident filed is shown, and nothing of it but its safe words.
#[test]
fn what_the_lead_may_not_do_or_see_is_neither_composed_nor_read() {
    let mut s = stage();
    let envelope = composed(&mut s, &[]);
    let kept = s.row("envelope", Some(&envelope));
    assert_eq!(
        kept["entries"],
        json!(["Job b, Acme #row-r1", "Grant, Acme #find-z"])
    );
    assert!(!kept.to_string().contains("PRIVATE"));

    let whole = s.ctx.clone();
    for (change, expected) in [
        (json!({"rights": {"digest": true, "paused": true}}), "held"),
        (
            json!({"rights": {"digest": false, "paused": false}}),
            "refused",
        ),
        (json!({"principal": "sora"}), "refused"),
        (
            json!({"principal": "Owner", "lead": "Owner", "route": null}),
            "refused",
        ),
    ] {
        s.ctx = with(&whole, change);
        assert_eq!(composed(&mut s, &[]), expected);
        assert!(s.calls.is_empty());
    }
    s.ctx = with(&whole, json!({"rights": {"digest": true, "paused": false}}));
    let envelope = composed(&mut s, &["matches"]);
    assert_eq!(envelope, "done", "nothing new without the residents right");
    assert!(!s.calls.contains(&json!(["read", "finds"])));

    // A page of an earlier generation shows no match, and an input that changed after it was pinned stops all.
    s.ctx = whole;
    let old = s.pins.clone();
    s.pins["pages"] = s.put(
        "pages",
        Some(&old["pages"]["ref"]),
        json!({"generation": "g", "stale": true, "anchors": {"r1": "#row-r1"}}),
    );
    let envelope = composed(&mut s, &[]);
    let kept = s.row("envelope", Some(&envelope));
    assert_eq!(kept["entries"], json!(["Grant, Acme #find-z"]));
    assert!(kept["notes"].to_string().contains("page stale"));
    s.pins = old;
    assert_eq!(composed(&mut s, &[]), "conflict");
}

/// The stage is cut off after the handoff: the day stays taken, the envelope is never sent again, and the
/// counterparty's record settles it.
#[test]
fn a_mid_call_stop_after_handoff_cannot_reopen_the_day() {
    let mut s = stage();
    let first = composed(&mut s, &["finds"]);
    let rival = composed(&mut s, &["matches"]);
    s.answers = json!({"handoff": "stop"});
    assert_eq!(hand(&mut s, "accept", &first), Value::Null);
    assert_eq!(record(&mut s), json!([null, null, null, false, 1]));
    assert_eq!(composed(&mut s, &[]), "held");
    assert_eq!(hand(&mut s, "accept", &rival), "conflict");

    // Held quietly in custody, the day is used and not delivered; the same item delivered later is.
    assert_eq!(hand(&mut s, "recover", &first), "held");
    assert_eq!(record(&mut s), json!(["2026-12-18", NOW, null, false, 0]));
    s.deliver(&s.handoffs[0]["event"].clone());
    assert_eq!(hand(&mut s, "accept", &first), "done");
    assert_eq!(record(&mut s), json!(["2026-12-18", NOW, null, true, 0]));
    assert_eq!(composed(&mut s, &[]), "done", "the day is over");
    assert_eq!(s.handoffs.len(), 1);
}

/// A refusal or a receipt that proves nothing moves no cursor.
#[test]
fn only_a_durable_receipt_for_this_very_envelope_settles_it() {
    let mut s = stage();
    let envelope = composed(&mut s, &[]);
    s.answers = json!({"handoff": {"status": "refused", "receipt": null, "ref": null}});
    assert_eq!(hand(&mut s, "accept", &envelope), "refused");
    assert_eq!(record(&mut s), json!([null, null, null, false, 0]));
    s.answers = json!({"handoff": {"status": "held", "receipt": "HELD", "ref": null}});
    assert_eq!(hand(&mut s, "accept", &envelope), "held");
    assert_eq!(hand(&mut s, "accept", &envelope), "unknown");
    assert_eq!(record(&mut s), json!([null, null, null, false, 1]));
    assert_eq!(s.handoffs.len(), 2, "the second look sends nothing");

    let mut s = stage();
    let envelope = composed(&mut s, &[]);
    s.answers = json!({"handoff": "deliver"});
    assert_eq!(hand(&mut s, "accept", &envelope), "done");
    assert_eq!(record(&mut s), json!(["2026-12-18", NOW, NOW, true, 0]));
}
