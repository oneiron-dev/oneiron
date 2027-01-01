//! Unit and field descriptions may annotate a schema without changing what it accepts.
use crate::door_form_schema::assert_tool;
use core_pack_api::base::register::Name;
use host_node::forms::{FIELD_DOCS, FormFieldDocs, Forms, UNITS};
use serde_json::Value;
use std::collections::BTreeMap;

const SUFFIXES: &str = "_ms _secs _seconds _minutes _hours _days bytes _kib _mib tokens \
    chars characters percent _pct hundredths thousandths millionths _permille _per_mille _mw";

#[derive(Default)]
struct Note {
    words: Vec<&'static str>,
    seen: bool,
}

type Notes = BTreeMap<&'static str, Note>;

fn inspect(node: &mut Value, original: &Value, path: &str, notes: &mut Notes) {
    let Value::Object(fields) = node else { return };
    if let Some(note) = notes.get_mut(path)
        && fields.get("description") != original.get("description")
    {
        let prefix = original["description"].as_str().into_iter();
        let expected = prefix
            .chain(note.words.iter().copied())
            .collect::<Vec<_>>()
            .join("; ");
        assert_eq!(fields["description"], expected, "{path}");
        note.seen = true;
        if let Some(before) = original.get("description") {
            fields.insert("description".into(), before.clone());
        } else {
            fields.remove("description");
        }
    }
    let child = |name: &str| {
        if path.is_empty() {
            name.to_owned()
        } else {
            format!("{path}.{name}")
        }
    };
    for (key, value) in fields {
        let base = &original[key];
        match (key.as_str(), value) {
            ("properties", Value::Object(properties)) => {
                for (name, field) in properties {
                    let lower = name.to_lowercase();
                    let number =
                        |n: &Value| matches!(n["type"].as_str(), Some("integer" | "number"));
                    if SUFFIXES.split_whitespace().any(|s| lower.ends_with(s))
                        && (number(field) || number(&field["anyOf"][0]))
                    {
                        assert!(
                            field["description"].is_string(),
                            "missing unit at {}",
                            child(name)
                        );
                    }
                    inspect(field, &base[name], &child(name), notes);
                }
            }
            (_, Value::Array(items)) => {
                for (i, item) in items.iter_mut().enumerate() {
                    if key == "prefixItems" {
                        inspect(item, &base[i], &child(&i.to_string()), notes);
                    } else {
                        inspect(item, &base[i], path, notes);
                    }
                }
            }
            (_, nested) => inspect(nested, base, path, notes),
        }
    }
}

#[test]
fn only_declared_descriptions_change_and_numeric_fields_name_their_units() {
    let home = host_home::linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &home.compiled, &home.forms);
    assert_eq!(forms.dead_units(UNITS), Vec::<String>::new());
    assert_eq!(forms.dead_field_docs(FIELD_DOCS), Vec::<String>::new());
    let mut by_form = BTreeMap::<_, Notes>::new();
    for table in [UNITS, FIELD_DOCS] {
        assert!(table.windows(2).all(|w| w[0].0 < w[1].0));
        for &(form, fields) in table {
            for &(path, words) in fields {
                by_form
                    .entry(form)
                    .or_default()
                    .entry(path)
                    .or_default()
                    .words
                    .push(words);
            }
        }
    }

    let mut added = 0;
    for form in forms.names() {
        let mut schema = forms.schema(form).unwrap();
        let mut notes = by_form.remove(form.as_str()).unwrap_or_default();
        let base = forms.type_schema(form).unwrap_or(&Value::Null);
        if !notes.is_empty() {
            assert_tool(form, &schema);
            let extra = schema.to_string().len() - base.to_string().len();
            println!("{form} adds {extra} bytes");
            added += extra;
        }
        inspect(&mut schema, base, "", &mut notes);
        if !notes.is_empty() {
            for (path, note) in notes {
                assert!(note.seen, "{form} is missing {path}");
            }
            assert_eq!(&schema, base, "{form}");
        }
    }
    assert!(by_form.is_empty());
    println!(
        "{} walked forms, {added} bytes of descriptions",
        forms.names().count()
    );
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
    stale_notes(&forms);
}

fn stale_notes(forms: &Forms) {
    let stale: FormFieldDocs = (
        "notes.form.create_args",
        &[("overrides.renamed", "old default")],
    );
    assert_eq!(
        forms.dead_field_docs(&[stale]),
        ["notes.form.create_args overrides.renamed"]
    );
    let units: [FormFieldDocs; 2] = [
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
    assert_eq!(
        forms.dead_units(&units),
        [
            "recall.form.ask_args deadline_millis",
            "recall.form.ask_args question",
            "recall.form.ask_args window.since_ms",
            "recall.form.no_such_args deadline_ms",
        ]
    );
}
