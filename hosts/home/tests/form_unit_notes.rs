//! Every number that has a unit says it in the form it is served in (row
//! every-unit-bearing-number-says-its-unit-in-its-form), asked where all the forms are: of a host with the core's forms
//! and those of every linked pack, as the program `oneiron` opens them.
//!
//! What the units add to the JSON of each form is measured and printed here:
//! `cargo test -p host-home --test form_unit_notes -- --nocapture`.

use core_pack_api::base::register::Name;
use host_mcp::Server;
use host_node::forms::{FIELD_DOCS, FormFieldDocs, FormUnits, Forms, UNITS};
use serde_json::{Value, json};

/// The ends of a field's name that tell by themselves that its number has a unit.
const NAMED_AFTER_A_UNIT: [&str; 20] = [
    "_ms",
    "_secs",
    "_seconds",
    "_minutes",
    "_hours",
    "_days",
    "bytes",
    "_kib",
    "_mib",
    "tokens",
    "chars",
    "characters",
    "percent",
    "_pct",
    "hundredths",
    "thousandths",
    "millionths",
    "_permille",
    "_per_mille",
    "_mw",
];

/// The forms of that host.
fn served() -> Forms {
    let home = host_home::linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    Forms::of(&core, &home.compiled, &home.forms)
}

/// A field that a pack renames, or takes out of a form, fails here until its row in the table follows.
#[test]
fn every_note_is_said_of_a_number_in_its_served_form() {
    assert_eq!(served().dead_units(UNITS), Vec::<String>::new());
}

/// The same check of notes that went stale in real forms: a field renamed at the top and further in, a field that is a
/// text, and a form that is no longer served.
#[test]
fn a_note_that_went_stale_is_found() {
    let stale: [FormUnits; 2] = [
        (
            "recall.form.ask_args",
            &[
                ("deadline_ms", "in milliseconds"),
                ("deadline_millis", "in milliseconds"),
                ("question", "in characters"),
                ("window.since_ms", "in milliseconds"),
            ],
        ),
        (
            "recall.form.no_such_args",
            &[("deadline_ms", "in milliseconds")],
        ),
    ];
    let found = [
        "recall.form.ask_args deadline_millis",
        "recall.form.ask_args question",
        "recall.form.ask_args window.since_ms",
        "recall.form.no_such_args deadline_ms",
    ];
    assert_eq!(served().dead_units(&stale), found);
}

/// A form that says its units is a schema a tool can be listed with. When its notes are taken out again it is the
/// schema of its type, by which the door reads: every value that was legal still is, a small one too, and nothing else
/// of the form was touched. Prints how many bytes the notes add to each.
#[test]
fn a_form_with_its_units_is_the_schema_of_its_type_and_words() {
    let forms = served();
    let mut all = (0, 0);
    for (form, units) in UNITS {
        let form = Name::new(*form);
        let own = forms.type_schema(&form).unwrap();
        let mut said = tool_schema(&forms, &form);

        let (base, served) = (own.to_string().len(), said.to_string().len());
        println!("{form}: {base} -> {served} bytes, {} more", served - base);
        all = (all.0 + base, all.1 + served);

        let notes = take_out(&mut said, own, "", units, for_form(&form, FIELD_DOCS));
        assert!(notes >= units.len(), "{form} says {notes} of its units");
        assert_eq!(said, *own, "{form}");
    }
    let (base, served) = all;
    let (noted, walked) = (UNITS.len(), forms.names().count());
    println!(
        "{noted} of {walked} forms: {base} -> {served} bytes, {} more",
        served - base
    );
}

/// The schema as a tool lists it, with the form inside `args`.
fn tool_schema(forms: &Forms, form: &Name) -> Value {
    let said = forms.schema(form).unwrap();
    let args = json!({"type": "object", "properties": {"args": said}});
    let tool = json!({"name": form, "inputSchema": args});
    assert_eq!(Server::tool_schema_fault(&tool), None);
    said
}

fn for_form(form: &Name, table: &[FormFieldDocs]) -> &'static [(&'static str, &'static str)] {
    table
        .iter()
        .find_map(|(name, words)| (*name == form.as_str()).then_some(*words))
        .unwrap_or_default()
}

/// Remove only the exact additions registered at this path. An id, for instance, already says how
/// to write it: its original words must still be there. Only units count towards the unit total.
fn take_out(
    schema: &mut Value,
    own: &Value,
    at: &str,
    units: &[(&str, &str)],
    docs: &[(&str, &str)],
) -> usize {
    let Value::Object(words) = schema else {
        return 0;
    };
    let mut notes = 0;
    if let Some(says) = words.get("description").and_then(Value::as_str) {
        let before = own["description"].as_str();
        let unit = units
            .iter()
            .find(|(path, _)| *path == at)
            .map(|(_, unit)| *unit);
        let doc = docs
            .iter()
            .find(|(path, _)| *path == at)
            .map(|(_, doc)| *doc);
        let expected = [before, unit, doc]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("; ");
        if (unit.is_some() || doc.is_some()) && says == expected {
            if let Some(before) = before {
                words.insert("description".into(), Value::from(before));
            } else {
                words.remove("description");
            }
            notes += usize::from(unit.is_some());
        }
    }
    let child = |name: &str| {
        if at.is_empty() {
            name.to_owned()
        } else {
            format!("{at}.{name}")
        }
    };
    for (key, node) in words {
        let original = &own[key];
        match (key.as_str(), node) {
            ("properties", Value::Object(fields)) => {
                for (name, field) in fields {
                    notes += take_out(field, &original[name], &child(name), units, docs);
                }
            }
            ("prefixItems" | "anyOf" | "oneOf", Value::Array(items)) => {
                for (i, item) in items.iter_mut().enumerate() {
                    let path = if key == "prefixItems" {
                        child(&i.to_string())
                    } else {
                        at.to_owned()
                    };
                    notes += take_out(item, &original[i], &path, units, docs);
                }
            }
            ("items" | "additionalProperties", field) => {
                notes += take_out(field, original, at, units, docs);
            }
            _ => {}
        }
    }
    notes
}

#[test]
fn form_field_docs_stand_in_every_linked_form() {
    let forms = served();
    assert!(FIELD_DOCS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    assert_eq!(forms.dead_field_docs(FIELD_DOCS), Vec::<String>::new());
    for (form, docs) in FIELD_DOCS {
        let form = Name::new(*form);
        let own = forms.type_schema(&form).unwrap();
        let mut said = tool_schema(&forms, &form);
        take_out(&mut said, own, "", for_form(&form, UNITS), docs);
        assert_eq!(said, *own, "{form}");
    }

    for (name, path, words) in [
        (
            "talk.form.post_args",
            "/properties/placing/properties/answers/description",
            "message id",
        ),
        (
            "notes.form.create_args",
            "/properties/kind/description",
            "notes.kind.list",
        ),
        ("dispatch.form.inbox", "/description", "talk.read.asks"),
    ] {
        let schema = forms.schema(&Name::new(name)).unwrap();
        let said = schema.pointer(path).and_then(Value::as_str).unwrap();
        assert!(said.contains(words), "{name} at {path}: {said}");
    }
    let stale: FormFieldDocs = (
        "notes.form.create_args",
        &[("overrides.renamed", "old default")],
    );
    assert_eq!(
        forms.dead_field_docs(&[stale]),
        ["notes.form.create_args overrides.renamed"]
    );
}

/// Of every form that is walked, not only of those in the table: where a field's own name tells that its number has a
/// unit, the form says which. A field that a pack adds later is told of here.
#[test]
fn a_number_named_after_its_unit_never_stands_without_it() {
    let forms = served();
    let mut silent = Vec::new();
    for name in forms.names() {
        find_silent(&forms.schema(name).unwrap(), name.as_str(), &mut silent);
    }
    assert_eq!(
        silent,
        Vec::<String>::new(),
        "say the unit of each in hosts/node/src/forms/unit_help/table.rs"
    );
}

/// Adds to `silent` each number under `node`, which stands at `at`, that is named after a unit and has no words.
fn find_silent(node: &Value, at: &str, silent: &mut Vec<String>) {
    match node {
        Value::Array(nodes) => nodes.iter().for_each(|node| find_silent(node, at, silent)),
        Value::Object(words) => {
            for (word, within) in words {
                let Some(fields) = within.as_object().filter(|_| word == "properties") else {
                    find_silent(within, at, silent);
                    continue;
                };
                for (name, field) in fields {
                    let at = format!("{at}.{name}");
                    let name = name.to_lowercase();
                    let named = NAMED_AFTER_A_UNIT.iter().any(|unit| name.ends_with(unit));
                    let number = is_number(field) || is_number(&field["anyOf"][0]);
                    if named && number && field.get("description").is_none() {
                        silent.push(at.clone());
                    }
                    find_silent(field, &at, silent);
                }
            }
        }
        _ => {}
    }
}

fn is_number(node: &Value) -> bool {
    matches!(node["type"].as_str(), Some("integer" | "number"))
}
