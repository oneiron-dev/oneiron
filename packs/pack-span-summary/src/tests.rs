//! The pure parts and the declaration. The reply rules are the cases of the old `output.rs` (FIX 7509, FIX 7574):
//! each a property.

use crate::compose::{label, read_reply, resolve};
use crate::declaration;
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
}

fn reply(lines: &[(&str, &[&str])]) -> String {
    let lines: Vec<_> = lines.iter().map(|(text, refs)| serde_json::json!({"text": text, "turn_refs": refs})).collect();
    serde_json::json!({"lines": lines, "keep": ""}).to_string()
}

#[test]
fn a_reply_whose_lines_each_cite_a_shown_record_reads_as_its_lines_joined() {
    let read = read_reply(&reply(&[("one", &["T1"]), ("two", &["T2", "T1"])]), 2).unwrap();
    assert_eq!(read.text, "one\ntwo");
    assert_eq!(read.lines[1].cited, vec![1, 0]);
    assert_eq!((read.lines[1].start, read.lines[1].end), (4, 7));
}

#[test]
fn a_reply_is_refused_for_each_rule_the_old_check_held() {
    assert!(read_reply("not json", 1).is_err(), "an invalid reply");
    assert!(read_reply(r#"{"lines":[],"keep":"","extra":1}"#, 1).is_err(), "a field the contract does not name");
    assert!(read_reply(&reply(&[]), 1).is_err(), "an empty summary");
    assert!(read_reply(&reply(&[("  ", &["T1"])]), 1).is_err(), "a blank line");
    assert!(read_reply(&reply(&[("a\u{2028}b", &["T1"])]), 1).is_err(), "a line that breaks");
    assert!(read_reply(&reply(&[("a", &[])]), 1).is_err(), "a line that cites nothing");
    assert!(read_reply(&reply(&[("a", &["T2"])]), 1).is_err(), "a label the call did not show");
    assert!(read_reply(&reply(&[("a", &["T1", "T1"])]), 1).is_err(), "a record cited twice");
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
        prop_assert!(read_reply(&reply(&[(&words, &["T1"])]), 1).is_err());
    }

    /// The ranges of the lines count Unicode scalars in the joined text.
    #[test]
    fn each_lines_range_counts_scalars_in_the_joined_text(lines in proptest::collection::vec("[a-zé漢 ]{0,6}[a-zé漢]", 1..6)) {
        let pairs: Vec<(&str, &[&str])> = lines.iter().map(|l| (l.as_str(), ["T1"].as_slice())).collect();
        let read = read_reply(&reply(&pairs), 1).unwrap();
        let chars: Vec<char> = read.text.chars().collect();
        for (line, text) in read.lines.iter().zip(&lines) {
            prop_assert_eq!(chars[line.start..line.end].iter().collect::<String>(), text.trim().to_string());
        }
    }
}
