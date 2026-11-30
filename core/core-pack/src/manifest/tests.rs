//! PK10 for the PACK.md reader: a declaration is read whole or refused whole.
use super::parse;
use crate::declaration::{Declaration, Version};
use crate::tests::{mail, notes, refused_with};
use crate::words::DECLARATION_UNREADABLE;
use core_base::register::Name;
use serde_json::Value;

/// A PACK.md that writes every field of `d` on its own line, with `over` in place of the item of that key.
fn pack_md(d: &Declaration, over: &[(&str, String)], extra: &str) -> String {
    let Value::Object(fields) = serde_json::to_value(d).expect("a declaration is JSON") else { panic!("a map") };
    let mut text = String::from("---\n# the front matter of a test pack\ndescription: A pack for the reader's tests.\n");
    for (key, value) in fields {
        let line = match (key.as_str(), over.iter().find(|(k, _)| *k == key)) {
            (_, Some((_, raw))) => raw.clone(),
            ("name", None) => d.name.to_string(),
            ("version", None) => d.version.to_string(),
            (_, None) => value.to_string(),
        };
        text += &format!("{key}: {line}\n");
    }
    text + extra + "---\n\n# The pack\n\nProse a person reads; the reader stops at the front matter.\n"
}

/// The files of `d`, the first with a field no file has, holding `value`.
fn with_unknown(d: &Declaration, value: Value) -> String {
    let mut files = serde_json::to_value(&d.files).expect("JSON");
    files[0].as_object_mut().expect("a file is a map").insert("run_on_install".into(), value);
    files.to_string()
}

#[test]
fn pk10_a_pack_md_reads_whole_into_the_declaration_its_fields_are_the_declarations_own() {
    let d = mail(Version::new(1, 2, 3));
    let read = parse(&pack_md(&d, &[], "contact: \"the pack's page\"\nformat: 1\n")).expect("reads");
    assert_eq!(read.declaration, d);
    assert_eq!(read.declaration.content_hash(), d.content_hash(), "the pin is the one the hand-built declaration has");
    assert_eq!(read.contact.as_deref(), Some("the pack's page"));
    assert_eq!(read.description, "A pack for the reader's tests.");
    // A field the type has, written out with the value the written form leaves out, reads as left out.
    let mut verbs = serde_json::to_value(&d.verbs).expect("JSON");
    let verb = verbs[0].as_object_mut().expect("a verb is a map");
    verb.insert("reads_recipients".into(), Value::Bool(false));
    verb.insert("ports".into(), Value::Array(vec![]));
    verb.insert("on_outcome".into(), Value::Null);
    assert_eq!(parse(&pack_md(&d, &[("verbs", verbs.to_string())], "")).expect("reads").declaration, d);
    // A long list is read in full: no length cuts it or refuses it.
    let mut long = notes();
    long.words.error_words = (0..3000).map(|i| Name::parse(&format!("notes.error_{i}")).expect("a name")).collect();
    assert_eq!(parse(&pack_md(&long, &[], "")).expect("reads").declaration.words.error_words.len(), 3000);
}

#[test]
fn pk10_a_pack_md_is_refused_whole_for_a_repeated_key_an_unknown_field_a_member_twice_a_wrong_shape_or_a_later_form() {
    let d = mail(Version::new(1, 0, 0));
    let mut files = serde_json::to_value(&d.files).expect("JSON");
    files[0].as_object_mut().expect("a file is a map").insert("run_on_install".into(), Value::Bool(true));
    let refused = [
        ("a field written twice", pack_md(&d, &[], "description: again\n")),
        ("a field no declaration has (an old PACK.md key)", pack_md(&d, &[], "predicates: []\n")),
        ("a key repeated inside an item", pack_md(&d, &[("grant_asked", r#"{"powers":["mail.message.list"],"powers":[]}"#.into())], "")),
        ("a member written twice into a set", pack_md(&d, &[("grant_asked", r#"{"powers":["mail.message.list","mail.message.list"]}"#.into())], "")),
        ("a field the item's type does not have", pack_md(&d, &[("files", files.to_string())], "")),
        ("a field the item's type does not have, given as false", pack_md(&d, &[("files", with_unknown(&d, Value::Bool(false)))], "")),
        ("a field the item's type does not have, given as null", pack_md(&d, &[("files", with_unknown(&d, Value::Null))], "")),
        ("a field the item's type does not have, given as []", pack_md(&d, &[("files", with_unknown(&d, Value::Array(vec![])))], "")),
        ("a field the item's type does not have, given as {}", pack_md(&d, &[("files", with_unknown(&d, Value::Object(Default::default())))], "")),
        ("a list written as one name", pack_md(&d, &[("hears", r#""mail.message""#.into())], "")),
        ("a name that is not a name", pack_md(&d, &[("hears", r#"["Mail Message"]"#.into())], "")),
        ("a version that is not major.minor.patch", pack_md(&d, &[("version", "1.0".into())], "")),
        ("a form later than the build's", pack_md(&d, &[], "format: 2\n")),
        ("nested YAML", pack_md(&d, &[], "  - indented: yes\n")),
        ("a prose value with a YAML comment", pack_md(&d, &[], "license: MIT # or not\n")),
        ("no front matter", "# The pack\n".to_string()),
    ];
    for (case, text) in refused {
        let why = refused_with(parse(&text), DECLARATION_UNREADABLE);
        assert!(!why.why.is_empty(), "{case}: the refusal says why");
    }
    // The checks of one declaration run on what was read: a name outside the pack's own is refused by them.
    let mut effects = serde_json::to_value(&d.effects).expect("JSON");
    effects[0]["name"] = Value::String("notes.send".into());
    refused_with(parse(&pack_md(&d, &[("effects", effects.to_string())], "")), crate::words::NOT_UNDER_OWN_NAME);
}
