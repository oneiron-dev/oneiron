//! The pure parts and the declaration. The reply rules are the cases of the old `output.rs` (FIX 7509, FIX 7574):
//! each a property.

use crate::compose::{durable, label, read_reply, resolve, schema};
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

proptest! {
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
    declaration_pin::holds(&[crate::declaration()], "0.2.0 0782c80214e78847e0c4712e18e4465cd673e84cf586dbf139d8f8700f952336");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
