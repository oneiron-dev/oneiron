use host_node::clock::{ClockError, read_profile};
use proofs_host::native::House;
use proofs_host::program::{text, with};
use serde_json::{Value, json};
use std::path::PathBuf;

/// A name, a model id and the line that says when to choose it.
pub(super) type Entry = [&'static str; 3];

pub(super) const PLAN: Entry = ["plan", "fixture-ink", "Choose a proof"];
pub(super) const RUN: Entry = ["run", "fixture-oak", "Write the change"];
/// The profile's list: it knows "run" by another model, and one name no definition here has.
pub(super) const HOUSE: [Entry; 2] = [
    ["run", "house-slate", "The usual work"],
    ["house", "house-pine", "The long work"],
];
pub(super) const NAME: &str = "Room lead";
pub(super) const PRIVATE: &str = "private words of the lead";

pub(super) fn listed(entries: &[Entry]) -> Value {
    let entry = |[name, model, when]: &Entry| json!({"name": name, "model": model, "when": when});
    entries.iter().map(entry).collect()
}

pub(super) fn save(h: &House, after: Option<(&str, u32)>, list: Value) -> String {
    let fields = json!({
        "name": NAME, "description": "", "instructions": PRIVATE, "skills": [],
        "connectors": [], "dials": [],
        "bound": {"verbs": [], "places": [], "propose_only": false},
    });
    let (definition, after) = after.unzip();
    let fields = with(&fields, list);
    let args = json!({"definition": definition, "after": after, "fields": fields});
    let saved = h.vault.owner("agentdef.save", args);
    assert_eq!(saved["on"], true);
    text(&saved["made"]["definition"]).to_owned()
}

pub(super) fn profile(h: &House, definition: Option<Value>, entries: Option<&[Entry]>) -> PathBuf {
    let mut more = json!({});
    if let Some(definition) = definition {
        more["definition"] = definition;
    }
    if let Some(entries) = entries {
        let entry = |[name, model, when]: &Entry| {
            let args = ["--model", model];
            json!({"name": name, "when": when, "args": args})
        };
        more["entries"] = entries.iter().map(entry).collect();
    }
    crate::clock_profile::profile(h, "profile", more)
}

#[test]
fn only_a_complete_definition_id_binds_the_lead() {
    let h = House::new();
    h.vault.install("agentdef");
    let own = save(&h, None, json!({"model_entries":listed(&[PLAN,RUN])}));
    let read = |definition: Value| read_profile(&profile(&h, Some(definition), Some(&HOUSE)));
    assert!(read(json!(own)).is_ok());
    for bad in [
        Value::Null,
        json!(NAME),
        json!(own[..64]),
        json!(own.to_uppercase()),
        json!(format!("{own}/v1")),
        json!({"definition": own, "version": 1}),
    ] {
        assert_eq!(read(bad), Err(ClockError::InvalidProfile));
    }
}
