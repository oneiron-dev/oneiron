//! The stage `listings.py` of jobs and grants, over a port in memory: two views of one pinned set of listings, built
//! as a pair of new documents and opened each under its own right.
use proofs_host::program::with;
use proofs_host::stage::Stage;
use serde_json::{Value, json};

const NOW: u64 = 360_000_000;

fn listing(key: &str, more: Value) -> Value {
    let row = json!({"key": key, "row_id": format!("row-{key}"), "company_id": "c", "rank": 1, "new": true, "checked": "verified", "open": true,
        "href": format!("https://example.invalid/{key}?a=1&b=2"), "missing": [], "not_found": [], "profile": "PRIVATE",
        "fields": {"title": format!("Title <{key}>"), "company": "Acme", "days": 0, "result_paid": true, "pay_type": "PRIVATE"},
        "readings": [{"key": key, "kind": "hours", "actor": "ren", "value": {"value": 8, "unit": "h", "why": "PRIVATE"}, "note": "PRIVATE"}]});
    with(&row, more)
}

fn find(id: &str, hours: u64) -> Value {
    json!({"id": id, "actor": "ren", "at_ms": NOW - hours * 3_600_000, "source": "hint", "status": "open", "score": "PRIVATE", "fields": {"title": id}})
}

fn stage() -> Stage {
    let mut s = Stage::of("jobs_grants");
    s.mark = json!({"status": "done"});
    s.args = json!({"day": "2026-01-01", "mode": "interactive", "cutoff_ms": NOW});
    let hidden = json!({"company_hidden": true, "hidden_reason": "Independent", "rank": 2, "fields": {"title": "A", "company": "PRIVATE", "days": 2}});
    let rows = [
        listing("feed", json!({"href": "javascript:PRIVATE"})),
        listing("a", hidden),
        listing("b", json!({"new": false})),
    ];
    s.pins["matches"] = s.put("matches", None, json!({"rows": rows}));
    s.pins["finds"] = s.put(
        "finds",
        None,
        json!({"rows": [find("old", 49), find("fresh", 1)]}),
    );
    s
}

/// A call of `who` holding one right.
fn call(s: &mut Stage, right: &str, op: &str, body: Value) -> Value {
    s.ctx = json!({"principal": "mika", "route": {"kind": "addressed", "from": "mika", "to": "ren"}, "paused": false,
        "rights": {(right): true}, "now_ms": NOW, "limits": {"page_size": 1, "page_finds": 1, "recent_hours": 48}});
    let reply = s.step("listings", op, body);
    assert!(!reply.to_string().contains("PRIVATE"), "{reply}");
    reply
}

fn open(s: &mut Stage, body: Value) -> Value {
    call(s, "jobs.read", "open", with(&json!({"view": "jobs"}), body))
}

/// The keys of the cards shown.
fn cards(s: &mut Stage, query: &str) -> Value {
    let page = open(s, json!({"path": format!("/jobs/{query}")}));
    let cards = page["data"]["cards"]
        .as_array()
        .unwrap_or_else(|| panic!("{query}: {page}"));
    cards.iter().map(|card| card["key"].clone()).collect()
}

/// Each view opens under its own right, shows the pinned set in its order and filters, and nothing private.
#[test]
fn revision_conflicts_are_read_only() {
    let mut s = stage();
    assert_eq!(
        call(&mut s, "listings.build", "build", json!({}))["status"],
        "done"
    );
    for (query, shown) in [
        ("", json!(["b"])),
        ("?page=2", json!(["a"])),
        ("?new=1", json!(["a"])),
        ("?days=2", json!(["a"])),
        ("#row-a", json!(["a"])),
        ("#row-feed", json!(["feed"])),
        ("?no_page=1&page=3", json!(["feed"])),
    ] {
        assert_eq!(cards(&mut s, query), shown, "{query}");
    }
    let page = open(&mut s, json!({"anchor": "row-a"}))["data"].clone();
    let html = page["html"].as_str().unwrap();
    assert!(
        html.contains("Independent") && html.contains("ren: hours 8 h") && html.contains(">fresh<"),
        "{html}"
    );
    assert!(
        !html.contains("old")
            && open(&mut s, json!({}))["data"]["html"]
                .as_str()
                .unwrap()
                .contains("Title &lt;b&gt;")
    );
    let snapshot =
        call(&mut s, "snapshot.read", "open", json!({"view": "snapshot"}))["data"].clone();
    assert_eq!(
        (&snapshot["generation"], &snapshot["companies"]),
        (&page["generation"], &json!(["c"]))
    );

    for (right, body) in [
        ("snapshot.read", json!({"view": "jobs"})),
        ("jobs.read", json!({"view": "snapshot"})),
        ("jobs.read", json!({"view": "jobs", "sort": 1})),
    ] {
        assert_eq!(call(&mut s, right, "open", body)["status"], "refused");
        assert!(s.calls.is_empty());
    }
    assert_eq!(
        call(&mut s, "jobs.read", "build", json!({}))["status"],
        "refused"
    );
    for (kind, right, op, view) in [
        ("finds", "listings.build", "build", json!({})),
        (
            "snapshot",
            "snapshot.read",
            "open",
            json!({"view": "snapshot"}),
        ),
    ] {
        s.pins[kind]["rev"] = json!("0");
        assert_eq!(call(&mut s, right, op, view)["status"], "conflict");
        assert!(s.calls.iter().all(|call| call[0] == "read"));
    }
}

/// A build whose second document is held publishes nothing: the earlier pair stays whole, and a name that left the
/// next one leads nowhere else.
#[test]
fn held_second_fill_preserves_both_handles_on_cold_reopen_and_removed_ids_never_redirect() {
    let mut s = stage();
    call(&mut s, "listings.build", "build", json!({}));
    let old = open(&mut s, json!({"anchor": "row-a"}));
    let matches = s.pins["matches"]["ref"].clone();
    s.pins["matches"] = s.put(
        "matches",
        Some(&matches),
        json!({"rows": [listing("next", json!({}))]}),
    );
    s.answers = json!({"commit:snapshot": {"status": "held", "reason": "PRIVATE"}});
    let held = call(&mut s, "listings.build", "build", json!({}));
    assert_eq!(
        (&held["status"], &held["outputs"]),
        (&json!("held"), &json!({}))
    );
    assert_eq!(open(&mut s, json!({"anchor": "row-a"})), old);

    call(&mut s, "listings.build", "build", json!({}));
    assert_eq!(cards(&mut s, ""), json!(["next"]));
    for anchor in ["row-a", "row-never", "filed-old"] {
        assert_eq!(
            open(&mut s, json!({ "anchor": anchor }))["reason"],
            "missing anchor"
        );
    }
}
