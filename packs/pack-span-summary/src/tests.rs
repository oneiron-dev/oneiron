//! The pure parts and the declaration. The reply rules are the cases of the old `output.rs` (FIX 7509, FIX 7574):
//! each a property.

use crate::compose::{SPAN_TEXT_CEILING, durable, label, passes_text_ceiling, read_reply, resolve, schema};
use crate::declaration;
use crate::declaration::WRITER_TEXT;
use proptest::prelude::*;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    let names: Vec<_> = d.verbs.iter().map(|v| v.name.as_str()).collect();
    for verb in ["summary.request", "summary.withdraw", "summary.keep", "summary.edit", "summary.read", "summary.status", "summary.covers"] {
        assert!(names.contains(&verb), "{verb} is declared");
    }
    assert!(d.work.is_empty() && !names.contains(&"summary.compose"), "no owed work is declared until a try may wait (CHOICE[SUM-G1])");
    assert!(d.keys.iter().all(|k| k.name.as_str() != "summary.page_share"), "no key is declared that no code reads");
}

fn reply(lines: &[(&str, &[&str])]) -> String {
    let lines: Vec<_> = lines.iter().map(|(text, refs)| serde_json::json!({"text": text, "turn_refs": refs})).collect();
    serde_json::json!({"lines": lines, "keep": ""}).to_string()
}

/// The durable names of `shown` records, as the composing makes them: none reads as a label.
fn names(shown: usize) -> Vec<String> {
    (0..shown).map(|i| format!("record-{i:04}")).collect()
}

#[test]
fn a_reply_whose_lines_each_cite_a_shown_record_reads_as_its_lines_joined() {
    assert_eq!(read_reply(&reply(&[("one", &["T1"]), ("two", &["T2", "T1"])]), &names(2)).unwrap(), "one\ntwo");
}

#[test]
fn a_reply_is_refused_for_each_rule_the_old_check_held() {
    let one = names(1);
    assert!(read_reply("not json", &one).is_err(), "an invalid reply");
    assert!(read_reply(r#"{"lines":[],"keep":"","extra":1}"#, &one).is_err(), "a field the contract does not name");
    assert!(read_reply(&reply(&[]), &one).is_err(), "an empty summary");
    assert!(read_reply(&reply(&[("  ", &["T1"])]), &one).is_err(), "a blank line");
    assert!(read_reply(&reply(&[("a\u{2028}b", &["T1"])]), &one).is_err(), "a line that breaks");
    assert!(read_reply(&reply(&[("a", &[])]), &one).is_err(), "a line that cites nothing");
    assert!(read_reply(&reply(&[("a", &["T2"])]), &one).is_err(), "a label the call did not show");
    assert!(read_reply(&reply(&[("a", &["T1", "T1"])]), &one).is_err(), "a record cited twice");
    assert!(read_reply(&reply(&[("a [2]", &["2"])]), &one).is_err(), "a record cited by a number and not by its label");
}

/// The writer's instruction and the reply's reader are one contract: the reply the instruction shows reads as a
/// summary, and the instruction names every field the schema requires.
#[test]
fn the_writers_instruction_shows_a_reply_that_reads_as_the_contract_and_names_each_of_its_fields() {
    let shown = WRITER_TEXT.lines().find(|line| line.starts_with('{')).expect("the instruction shows one reply");
    assert_eq!(read_reply(shown, &names(2)).unwrap(), "One short line of the summary.\nAnother line.");
    let schema: serde_json::Value = serde_json::from_str(&schema()).unwrap();
    let line = &schema["properties"]["lines"]["items"];
    for field in schema["required"].as_array().unwrap().iter().chain(line["required"].as_array().unwrap()) {
        let field = field.as_str().unwrap();
        assert!(WRITER_TEXT.contains(&format!("`{field}`")), "the instruction names the field {field}");
    }
}

#[test]
fn a_span_is_within_the_text_ceiling_up_to_its_last_byte_and_past_it_by_one_more() {
    let at = "x".repeat(SPAN_TEXT_CEILING - 1);
    assert!(!passes_text_ceiling([at.as_str(), "y"]), "records of exactly the ceiling are shown");
    assert!(passes_text_ceiling([at.as_str(), "y", "z"]), "one byte more is refused");
}

proptest! {
    /// Every label a call mints resolves to its record, and nothing else resolves.
    #[test]
    fn a_label_resolves_only_to_a_record_its_call_showed(shown in 0usize..500, asked in 0usize..1000, junk in "[A-Za-z0-9]{0,6}") {
        if asked < shown {
            prop_assert_eq!(resolve(&label(asked), shown), Some(asked));
        } else {
            prop_assert_eq!(resolve(&label(asked), shown), None);
        }
        if let Some(i) = resolve(&junk, shown) {
            prop_assert_eq!(label(i), junk);
        }
    }

    /// A line with any line break among its words is refused, whatever else it holds.
    #[test]
    fn a_line_with_a_line_break_is_refused(before in "[a-z ]{0,8}", after in "[a-z ]{0,8}", brk in prop::sample::select(vec!['\n', '\r', '\u{0b}', '\u{0c}', '\u{85}', '\u{2028}', '\u{2029}'])) {
        let words = format!("x{before}{brk}{after}x");
        prop_assert!(read_reply(&reply(&[(&words, &["T1"])]), &names(1)).is_err());
    }

    /// The old FIX 10359: no label of the call lands. A label written as a whole word in a line's words becomes
    /// the durable name of its record; every other byte, a longer word that only begins like a label too, stays.
    #[test]
    fn no_label_of_the_call_reaches_the_text_that_lands(shown in 1usize..40, picks in proptest::collection::vec((0usize..40, "[a-zé,. ]{0,6}"), 1..8)) {
        let names = names(shown);
        let (mut written, mut expected) = (String::from("see"), String::from("see"));
        for (pick, between) in &picks {
            let i = pick % shown;
            written.push_str(&format!(" [{}]{between} {}x", label(i), label(i)));
            expected.push_str(&format!(" [{}]{between} {}x", names[i], label(i)));
        }
        prop_assert_eq!(durable(&written, &names), expected.clone());
        let landed = read_reply(&reply(&[(&written, &["T1"])]), &names).unwrap();
        prop_assert_eq!(&landed, expected.trim());
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        prop_assert!(landed.split(|c: char| !is_word(c)).all(|word| resolve(word, shown).is_none()), "a label is left in {}", landed);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 ca746846b7e1141c72a344d2aab55ec80f47493dbb523cdc053460ca546c606d");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
