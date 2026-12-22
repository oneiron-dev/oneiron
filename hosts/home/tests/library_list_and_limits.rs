//! The library's plan at the program's door: ranked, counted in bytes, kept by revision, and of its own place alone.
use proofs_host::program::{Home, with, word, world};
use proofs_host::shows;
use serde_json::{Value, json};

fn entry(name: &str, hub: &str, rank: Option<u32>, more: Value) -> Value {
    let original = json!({"repo": format!("official/{name}"), "revision": "v1", "format": "gguf", "size_bytes": 12});
    let entry = json!({"choice_id": name, "hub": hub, "original": original, "classification": "chat", "evidence": "card", "rationale": "compare",
        "protected": false, "proposed": rank.is_some(), "proposal_rank": rank, "destination": format!("models/{name}")});
    with(&entry, more)
}

#[test]
fn ranked_entries_are_scoped() {
    let home = Home::with(&["library"]);
    let (here, there) = (&home.place, &world());
    let read = |place: &Value, args: Value| home.owner_at(place, "library.plan.read", args);
    let put = |place: &Value, plan: &Value| {
        home.owner_at(place, "library.plan.put", plan.clone())["digest"].take()
    };
    shows!(read(here, json!({})), {"plan": null, "budget_bytes": null, "budget": "not set"});
    let small =
        json!({"repo": "official/small", "revision": "v1", "format": "gguf", "size_bytes": 5});
    let mut plan = json!({"source": "list", "floor_bytes": 1, "entries": [
        entry("first", "Public", Some(9), json!({})),
        entry("second", "Gated", Some(2), json!({"smaller": small})),
        entry("third", "Gone", None, json!({"held_description": "on disk", "alternative": "https://example.invalid/a"})),
        entry("removed", "Gone", None, json!({})),
        entry("paper", "NoWeights", None, json!({})),
    ]});
    let first = put(here, &plan);
    let list = read(here, json!({}));
    // Proposed and wanted: the first, and the second in its smaller form. Held: the third alone.
    shows!(list, {"plan": {"digest": first}, "proposal_order": ["second", "first"], "proposed_bytes": 17, "wanted_bytes": 17, "held_bytes": 12});
    for args in [json!({}), json!({"revision": first})] {
        assert!(read(there, args)["plan"].is_null());
    }
    assert_ne!(put(there, &plan), first);
    plan["expected"] = first.clone();
    plan["entries"][0]["proposal_rank"] = json!(1);
    let second = put(here, &plan);
    shows!(read(here, json!({})), {"plan": {"digest": second}, "proposal_order": ["first", "second"]});
    assert_eq!(read(here, json!({"revision": first})), list);

    // What only the Owner's Settings and the copies themselves say has no word in a request.
    for (at, field) in [
        ("", "budget_bytes"),
        ("", "author"),
        ("/entries/0", "copy_id"),
        ("/entries/0", "permission"),
        ("/entries/1/smaller", "available"),
    ] {
        let mut wrong = plan.clone();
        wrong.pointer_mut(at).unwrap()[field] = json!(true);
        let reply = home.ask(
            "call",
            json!({"verb": "library.plan.put", "place": here, "args": wrong}),
        );
        assert_eq!(word(&reply), "host.door_frame", "{field}");
    }
}
