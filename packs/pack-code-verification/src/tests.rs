//! The pure parts and the declaration.

mod scanner;

use crate::adapters;
use crate::audit;
use crate::body::{ListRead, judge_request, listing};
use crate::declaration;
use crate::direction::{self, Difference, ListUnreadable, differences, held_for_person, read_list};
use crate::forms::*;
use crate::sentence;
use crate::tokens::{self, WEAKENING};
use crate::verdict;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use proptest::prelude::*;

fn id(n: u8) -> Id {
    Id::of(Purpose::new("verification.test"), &[&[n]])
}

fn entry(file: &str, symbol: &str, rung: Rung) -> ListedEntry {
    ListedEntry {
        statement: StatementRef { file: file.into(), line: 1, symbol: symbol.into(), text_digest: [7; 32] },
        rung,
        bound: None,
        samples: None,
        assumptions: Vec::new(),
        checker_pin: "kani 0.56 sha256:aa".into(),
    }
}

fn all() -> Vec<String> {
    WEAKENING.iter().map(|t| (*t).to_owned()).collect()
}

fn held(green: &StatementList, candidate: &StatementList) -> Vec<String> {
    held_for_person(&differences(green, candidate), &all())
}

// ---- the declaration ----

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    assert!(d.kinds.is_empty(), "no kind of its own");
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky), "every key is NORMAL");
    assert_eq!(d.ports_filled, vec![Name::new("queue.check")]);
}

// ---- the referee's rule: both orders of two lists ----

fn arb_entry() -> impl Strategy<Value = ListedEntry> {
    (0u8..6, 0usize..4, prop::option::of(0u64..5), prop::option::of(0u64..5), prop::collection::btree_set(0u8..4, 0..3), any::<bool>(), any::<bool>()).prop_map(
        |(sym, rung, bound, samples, assumptions, text, pin)| ListedEntry {
            statement: StatementRef { file: "src/lib.rs".into(), line: 1, symbol: format!("s{sym}"), text_digest: [u8::from(text); 32] },
            rung: [Rung::Test, Rung::Property, Rung::Specification, Rung::Proof][rung],
            bound,
            samples,
            assumptions: assumptions.into_iter().map(|a| format!("assume{a}")).collect(),
            checker_pin: if pin { "pin-a".into() } else { "pin-b".into() },
        },
    )
}

fn arb_list() -> impl Strategy<Value = StatementList> {
    prop::collection::vec(arb_entry(), 0..6).prop_map(|mut entries| {
        let mut seen = std::collections::BTreeSet::new();
        entries.retain(|e| seen.insert(e.statement.symbol.clone()));
        StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries }
    })
}

fn mirror(d: &Difference) -> Difference {
    match d.clone() {
        Difference::Removed => Difference::Added,
        Difference::Added => Difference::Removed,
        Difference::TextChanged => Difference::TextChanged,
        Difference::RungLowered { from, to } => Difference::RungRaised { from: to, to: from },
        Difference::RungRaised { from, to } => Difference::RungLowered { from: to, to: from },
        Difference::BoundLowered => Difference::BoundRaised,
        Difference::BoundRaised => Difference::BoundLowered,
        Difference::BoundRemoved => Difference::BoundStated,
        Difference::BoundStated => Difference::BoundRemoved,
        Difference::SamplesLowered => Difference::SamplesRaised,
        Difference::SamplesRaised => Difference::SamplesLowered,
        Difference::AssumptionAdded(a) => Difference::AssumptionRemoved(a),
        Difference::AssumptionRemoved(a) => Difference::AssumptionAdded(a),
        Difference::PinMoved => Difference::PinMoved,
        Difference::FileNotRead => Difference::FileNotRead,
        Difference::CargoFileChanged => Difference::CargoFileChanged,
    }
}

proptest! {
    #[test]
    fn every_difference_has_its_mirror_in_the_other_order(a in arb_list(), b in arb_list()) {
        let ab = differences(&a, &b);
        let mut ba_mirrored: Vec<_> = differences(&b, &a).into_iter().map(|mut f| { f.difference = mirror(&f.difference); f }).collect();
        ba_mirrored.sort();
        prop_assert_eq!(ab, ba_mirrored);
    }

    #[test]
    fn a_change_is_never_a_strengthening_both_ways(a in arb_list(), b in arb_list()) {
        let (ab, ba) = (differences(&a, &b), differences(&b, &a));
        if !ab.is_empty() {
            prop_assert!(ab.iter().any(|f| f.difference.weakens()) || ba.iter().any(|f| f.difference.weakens()));
        }
    }

    #[test]
    fn a_list_against_itself_has_no_difference_and_order_does_not_matter(a in arb_list(), b in arb_list()) {
        prop_assert!(differences(&a, &a).is_empty());
        let mut rev = b.clone();
        rev.entries.reverse();
        prop_assert_eq!(differences(&a, &b), differences(&a, &rev));
    }

    #[test]
    fn only_adding_statements_is_never_held(a in arb_list(), extra in arb_list()) {
        let mut b = a.clone();
        let known: std::collections::BTreeSet<_> = a.entries.iter().map(|e| e.statement.symbol.clone()).collect();
        b.entries.extend(extra.entries.into_iter().filter(|e| !known.contains(&e.statement.symbol)));
        prop_assert!(held(&a, &b).is_empty());
    }

    #[test]
    fn removing_any_statement_is_held(a in arb_list(), at in any::<prop::sample::Index>()) {
        prop_assume!(!a.entries.is_empty());
        let mut b = a.clone();
        b.entries.remove(at.index(a.entries.len()));
        prop_assert!(held(&a, &b).contains(&tokens::STATEMENT_REMOVED.to_owned()));
    }

    #[test]
    fn only_weakening_tokens_the_setting_lists_are_held(a in arb_list(), b in arb_list(), keep in prop::collection::vec(any::<bool>(), 7), extra in "[a-z_]{1,12}") {
        let mut listed: Vec<String> = WEAKENING.iter().zip(&keep).filter(|(_, k)| **k).map(|(t, _)| (*t).to_owned()).collect();
        listed.push("statement_added".into());
        listed.push(extra);
        let out = held_for_person(&differences(&a, &b), &listed);
        prop_assert!(out.iter().all(|t| WEAKENING.contains(&t.as_str()) && listed.contains(t)));
    }

    #[test]
    fn a_list_reads_back_and_garbage_does_not_panic(a in arb_list(), noise in prop::collection::vec(any::<u8>(), 0..64)) {
        prop_assert_eq!(read_list(&encode(&a)), Ok(a));
        let _ = read_list(&noise);
    }
}

#[test]
fn each_weakening_of_the_brief_is_held_and_each_strengthening_is_not() {
    let spec = |rung, bound, samples, assumptions: &[&str], pin: &str| {
        let mut e = entry("src/merge.rs", "law", rung);
        e.bound = bound;
        e.samples = samples;
        e.assumptions = assumptions.iter().map(|a| (*a).to_owned()).collect();
        e.checker_pin = pin.into();
        StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![e] }
    };
    let base = spec(Rung::Specification, Some(8), None, &["kani::assume(x < 4)"], "p");
    let cases = [
        (spec(Rung::Property, None, Some(256), &["kani::assume(x < 4)"], "p"), Some(tokens::RUNG_LOWERED)),
        (spec(Rung::Specification, Some(4), None, &["kani::assume(x < 4)"], "p"), Some(tokens::BOUND_LOWERED)),
        (spec(Rung::Specification, Some(8), None, &["kani::assume(x < 4)", "gap:sorry x1"], "p"), Some(tokens::ASSUMPTION_ADDED)),
        (spec(Rung::Specification, Some(8), None, &["kani::assume(x < 4)"], "q"), Some(tokens::CHECKER_PIN_MOVED)),
        (spec(Rung::Proof, None, None, &["kani::assume(x < 4)"], "p"), None),
        (spec(Rung::Specification, Some(16), None, &["kani::assume(x < 4)"], "p"), None),
        (spec(Rung::Specification, Some(8), None, &[], "p"), None),
        // A bound that goes away is not "raised": the tool may then prove less, and it is held as lowered.
        (spec(Rung::Specification, None, None, &["kani::assume(x < 4)"], "p"), Some(tokens::BOUND_LOWERED)),
    ];
    for (candidate, token) in cases {
        let got = held(&base, &candidate);
        assert_eq!(got, token.map(|t| vec![t.to_owned()]).unwrap_or_default(), "{candidate:?}");
    }
    let mut text = base.clone();
    text.entries[0].statement.text_digest = [9; 32];
    assert_eq!(held(&base, &text), vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()]);
    let prop = |n| spec(Rung::Property, None, Some(n), &[], "p");
    assert_eq!(held(&prop(256), &prop(64)), vec![tokens::SAMPLE_COUNT_LOWERED.to_owned()]);
    assert!(held(&prop(64), &prop(256)).is_empty());
}

#[test]
fn a_list_with_a_statement_twice_or_over_a_ceiling_does_not_read() {
    let e = entry("a.rs", "x", Rung::Test);
    let twice = StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![e.clone(), e.clone()] };
    assert!(matches!(read_list(&encode(&twice)), Err(ListUnreadable::StatementTwice { .. })));
    let mut long = e.clone();
    long.statement.symbol = "s".repeat(direction::TEXT_BYTES_AT_MOST + 1);
    assert_eq!(read_list(&encode(&StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![long] })), Err(ListUnreadable::TextTooLong));
    let mut bytes = encode(&StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![e] });
    bytes.push(0);
    assert_eq!(read_list(&bytes), Err(ListUnreadable::TrailingBytes));
}

// ---- the filler's judgement ----

fn request(green: Option<Id>) -> CheckRequest {
    CheckRequest {
        repository: id(1),
        tree: id(2),
        base: id(3),
        green,
        inputs: id(4),
        phase: CheckPhase::Slow,
        check: String::new(),
        fast: vec![],
        slow: vec!["verification".into()],
        network: Name::new("none"),
        critics: 0,
        votes: 64,
    }
}

#[test]
fn the_entry_holds_a_weakened_list_for_a_person_and_passes_an_added_statement() {
    let green = StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![entry("a.rs", "law", Rung::Proof)] };
    let mut lowered = green.clone();
    lowered.entries[0].rung = Rung::Property;
    let mut added = green.clone();
    added.entries.push(entry("a.rs", "new_law", Rung::Property));
    let read_with = |cand: StatementList| move |tree: Id, _: &str| ListRead::Read(if tree == id(9) { StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![entry("a.rs", "law", Rung::Proof)] } } else { cand.clone() });
    let a = judge_request(&request(Some(id(9))), all(), read_with(lowered));
    assert_eq!((a.outcome, a.person_sees.clone()), (CheckOutcome::Pass, vec![tokens::RUNG_LOWERED.to_owned()]));
    assert_eq!((a.tree, a.inputs), (id(2), id(4)), "the verdict names its tree and inputs");
    let b = judge_request(&request(Some(id(9))), all(), read_with(added));
    assert_eq!((b.outcome, b.person_sees), (CheckOutcome::Pass, Vec::<String>::new()));
    let c = judge_request(&request(Some(id(9))), all(), |_, _| ListRead::Unreadable("no read verb".to_owned()));
    assert_eq!(c.outcome, CheckOutcome::CouldNotRun, "a list that cannot be read is no pass and no red");
    let w = judge_request(&request(Some(id(9))), all(), |_, _| ListRead::Waits("held".to_owned()));
    assert_eq!(w.outcome, CheckOutcome::NoVerdict, "a read that waits is asked again");
    let again = judge_request(&request(Some(id(9))), all(), read_with(green.clone()));
    assert_eq!(again, judge_request(&request(Some(id(9))), all(), read_with(green.clone())), "the same request, the same answer");
    let d = judge_request(&request(None), all(), |_, _| ListRead::Read(green.clone()));
    assert_eq!((d.outcome, d.person_sees), (CheckOutcome::Pass, Vec::<String>::new()), "with no green every statement is new");
}

/// The first candidate after a repository adopts the check can pass: green names no tree (`request.green` is
/// `None`), so the candidate's list is the baseline, nothing is held, the log says "adopted here", and the list is
/// answered as the output the queue keeps for this tree (green's list of the next candidate). A green that EXISTS
/// and holds no list under the check's name (a renamed check, a check that kept no output) is no adoption: it is
/// held for a person with its own token, last. A candidate with no list is a run that could not run.
#[test]
fn only_a_first_list_is_adopted_with_nothing_held_and_a_green_with_no_list_is_held() {
    let list = StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![entry("a.rs", "law", Rung::Property)] };
    let first = judge_request(&request(None), all(), |_, _| ListRead::Read(list.clone()));
    assert_eq!((first.outcome, first.person_sees.clone()), (CheckOutcome::Pass, Vec::<String>::new()));
    assert!(String::from_utf8_lossy(&first.log).starts_with("adopted here"), "{:?}", String::from_utf8_lossy(&first.log));
    assert_eq!(first.outputs, vec![NamedOutput { name: "statements".into(), status: 0, bytes: encode(&list) }], "the baseline is kept under the steady name");
    // Green exists and holds nothing under the name: held for a person, its token last, the list still kept.
    let renamed = judge_request(&request(Some(id(9))), all(), |tree, _| if tree == id(9) { ListRead::Absent } else { ListRead::Read(StatementList::default()) });
    assert_eq!((renamed.outcome, renamed.person_sees.clone()), (CheckOutcome::Pass, vec![tokens::GREEN_HAS_NO_LIST.to_owned()]));
    let narrowed = judge_request(&request(Some(id(9))), Vec::new(), |tree, _| if tree == id(9) { ListRead::Absent } else { ListRead::Read(list.clone()) });
    assert_eq!(narrowed.person_sees, vec![tokens::GREEN_HAS_NO_LIST.to_owned()], "held whatever the Setting lists");
    // The next candidate is judged against the kept list: a removed statement is held.
    let kept = read_list(&first.outputs[0].bytes).expect("the kept output reads as a list");
    let next = judge_request(&request(Some(id(9))), all(), |tree, _| ListRead::Read(if tree == id(9) { kept.clone() } else { StatementList::default() }));
    assert_eq!((next.outcome, next.person_sees), (CheckOutcome::Pass, vec![tokens::STATEMENT_REMOVED.to_owned()]));
    let none = judge_request(&request(Some(id(9))), all(), |_, _| ListRead::Absent);
    assert_eq!((none.outcome, none.outputs.len()), (CheckOutcome::CouldNotRun, 0), "a candidate with no list could not run");
}

/// `verification.person_sees` that does not read as a list of the seven tokens (an item that is no text, a word
/// that is none of them, a value of another kind) reads as the default, all seven: never the loosest end.
#[test]
fn a_person_sees_value_that_does_not_read_is_all_seven() {
    use core_pack_api::decls::setting::Value;
    let seven: Vec<String> = tokens::WEAKENING.iter().map(|t| (*t).to_owned()).collect();
    let text = |t: &str| Value::Text(t.to_owned());
    for bad in [Value::List(vec![text("statement-removed")]), Value::List(vec![text(tokens::RUNG_LOWERED), Value::Bool(true)]), Value::Bool(false)] {
        assert_eq!(crate::body::person_sees(Some(&bad)), seven, "{bad:?}");
    }
    assert_eq!(crate::body::person_sees(None), seven);
    let narrow = Value::List(vec![text(tokens::RUNG_LOWERED)]);
    assert_eq!(crate::body::person_sees(Some(&narrow)), vec![tokens::RUNG_LOWERED.to_owned()], "a value that reads is the owner's choice");
}

#[test]
fn the_port_forms_encode_in_the_published_field_order() {
    // merge-queue's names, section 1: twelve request fields, ten answer fields, enums numbered from 0. The byte
    // comparison with that pack's own crate waits for its landing (a dev-dependency then).
    let r = request(None);
    let bytes = encode(&r);
    let stored = |i: &Id| encode(i);
    let mut expected = Vec::new();
    expected.extend(stored(&r.repository));
    expected.extend(stored(&r.tree));
    expected.extend(stored(&r.base));
    expected.push(0); // green: None
    expected.extend(stored(&r.inputs));
    expected.push(1); // phase: Slow
    expected.push(0); // check: empty
    expected.push(0); // fast: empty
    expected.extend([1, 12]);
    expected.extend(b"verification");
    expected.extend(encode(&r.network));
    expected.extend([0, 64]);
    assert_eq!(bytes, expected);
    let answer = CheckAnswer { tree: id(2), inputs: id(4), outcome: CheckOutcome::NoVerdict, machine: None, fence: Fence::default(), log: vec![], outputs: vec![], person_sees: vec![], accepts: 0, votes: 0 };
    let a = encode(&answer);
    assert_eq!(a[a.len() - 9..], [3, 0, 0, 0, 0, 0, 0, 0, 0], "NoVerdict is the fourth outcome; then six empty fields and two zero counts");
}

// ---- the verdict file, the audit, the sentence ----

fn row(rung: Rung, verdict: Verdict) -> VerdictRow {
    VerdictRow {
        statement: StatementRef { file: "src/merge.rs".into(), line: 3, symbol: "merge_rows_commute".into(), text_digest: [1; 32] },
        promise: None,
        rung,
        verdict,
        strength: Strength::UpToBound { bound: 8 },
        subject: Subject::Source,
        entry_points: vec!["merge_rows".into()],
        assumptions: vec![],
        referee: Referee { tool: "kani".into(), version: "0.56".into(), class: RefereeClass::BoundedSearch },
        counterexample: None,
        bites: Some(Bites { caught: 4, tried: 4 }),
        next: Next::RunTheCheck,
    }
}

#[test]
fn a_proof_with_any_gap_is_no_holds_at_rung_four() {
    for text in ["theorem t : p := by sorry", "Proof. admit. Qed.", "Lemma l : p. Proof. Admitted."] {
        let mut r = row(Rung::Proof, Verdict::Holds);
        r.assumptions = audit::proof_gaps(text);
        assert!(!r.assumptions.is_empty(), "{text}");
        assert_eq!(verdict::judged(&r).verdict, Verdict::NoVerdict, "{text}");
    }
    assert!(audit::proof_gaps("theorem sorry_free : p := by simp -- admits_nothing").is_empty(), "whole words only");
    let mut clean = row(Rung::Proof, Verdict::Holds);
    clean.assumptions = audit::proof_gaps("theorem t : p := by simp");
    assert_eq!(verdict::judged(&clean).verdict, Verdict::Holds);
}

/// A failure is a failure: `violated` stands with a plain test, with a failing input named by its digest only, and
/// with no input kept at all; nothing judges it down. The plain test owed is said apart from the verdict.
#[test]
fn a_failure_is_a_failure_whether_or_not_its_input_was_kept() {
    let none = row(Rung::Property, Verdict::Violated);
    let mut digest_only = none.clone();
    digest_only.counterexample = Some(Counterexample { input_digest: [2; 32], test_path: String::new() });
    let mut with = none.clone();
    with.counterexample = Some(Counterexample { input_digest: [2; 32], test_path: "tests/kept/merge_1.rs".into() });
    for (r, owed) in [(&none, true), (&digest_only, true), (&with, false)] {
        let judged = verdict::judged(r);
        assert_eq!(judged.verdict, Verdict::Violated, "{r:?}");
        assert_eq!(verdict::next(&judged, true, true), Next::FixOrCorrect);
        assert_eq!(verdict::plain_test_owed(&judged), owed);
        assert!(sentence::sentence(&judged).contains("is violated"), "{}", sentence::sentence(&judged));
        assert_eq!(sentence::sentence(&judged).contains("plain test is owed"), owed);
    }
}

#[test]
fn next_follows_the_ladder() {
    assert_eq!(verdict::next(&row(Rung::Test, Verdict::Holds), true, true), Next::RaiseTo(Rung::Property));
    assert_eq!(verdict::next(&row(Rung::Property, Verdict::Holds), true, true), Next::Autoharness);
    assert_eq!(verdict::next(&row(Rung::Property, Verdict::Holds), true, false), Next::RaiseTo(Rung::Specification));
    assert_eq!(verdict::next(&row(Rung::Proof, Verdict::Holds), true, true), Next::RemoveAnAssumption);
    assert_eq!(verdict::next(&row(Rung::Proof, Verdict::NoVerdict), true, true), Next::StepDownTo(Rung::Specification));
    assert_eq!(verdict::next(&row(Rung::Proof, Verdict::Error), true, true), Next::MendTheChecker);
    assert_eq!(verdict::next(&row(Rung::Test, Verdict::NoVerdict), true, true), Next::RunTheCheck, "no rung stands below a test");
    let mut toothless = row(Rung::Property, Verdict::Holds);
    toothless.bites = Some(Bites { caught: 0, tried: 9 });
    assert_eq!(verdict::next(&toothless, true, true), Next::SayMore);
}

#[test]
fn a_holds_prints_one_sentence_with_six_lines_and_never_the_forbidden_words() {
    for v in [Verdict::Holds, Verdict::Violated, Verdict::NoVerdict, Verdict::Error] {
        let r = row(Rung::Specification, v);
        let all = format!("{} {}", sentence::sentence(&r), sentence::not_said(&r).join(" ")).to_lowercase();
        assert!(!all.contains("verified") && !all.contains("bug-free"), "{all}");
        assert_eq!(sentence::not_said(&r).len(), if v == Verdict::Holds { 6 } else { 0 });
    }
    let s = sentence::sentence(&row(Rung::Specification, Verdict::Holds));
    assert!(s.contains("holds for every input up to the bound 8") && s.contains("bounded search: kani 0.56") && s.contains("Caught 4 of 4"), "{s}");
    let mut model = row(Rung::Proof, Verdict::Holds);
    model.subject = Subject::Model;
    assert!(sentence::sentence(&model).contains("assuming: the model matches the code"));
    assert!(sentence::sentence(&row(Rung::Proof, Verdict::NoVerdict)).contains("neither passed nor failed"));
}

#[test]
fn a_statement_with_no_run_reads_not_checked_on_this_tree() {
    let list = StatementList { unread_files: Vec::new(), cargo_files: Vec::new(), entries: vec![entry("src/a.rs", "law", Rung::Property)] };
    let out = listing(&list, &VerdictFile::default(), true);
    assert_eq!((out[0].sentence.as_str(), out[0].verdict, out[0].next), (sentence::NOT_CHECKED, None, Next::RunTheCheck));
    let mut file = VerdictFile::default();
    let mut r = row(Rung::Property, Verdict::Holds);
    r.statement = list.entries[0].statement.clone();
    r.strength = Strength::Sample { inputs: 256, seed: 7 };
    file.rows.push(r);
    let out = listing(&list, &file, true);
    assert_eq!(out[0].verdict, Some(Verdict::Holds));
    assert_eq!(out[0].not_said.len(), 6);
}

#[test]
fn a_verdict_file_reads_back_strictly() {
    let file = VerdictFile { rows: vec![row(Rung::Proof, Verdict::Holds)] };
    assert_eq!(verdict::read_file(&encode(&file)), Ok(file.clone()));
    let mut bytes = encode(&file);
    bytes.push(1);
    assert_eq!(verdict::read_file(&bytes), Err(verdict::FileUnreadable::TrailingBytes));
}

// ---- the adapters' list: the engine's own kinds of statement (the brief's section 3 cases) ----

const TESTS_ONLY: &str = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn decodes_one_frame() {\n        assert_eq!(1, 1);\n    }\n}\n";

const PROPTEST: &str = "proptest! {\n    #![proptest_config(ProptestConfig::with_cases(1_000))]\n    #[test]\n    fn parse_never_panics(bytes in any::<Vec<u8>>()) {\n        let _ = parse(&bytes);\n    }\n}\n";

const FUZZ: &str = "#![no_main]\nuse libfuzzer_sys::fuzz_target;\nfuzz_target!(|data: &[u8]| {\n    let _ = decode(data);\n});\n";

const KANI: &str = "#[cfg(kani)]\nmod proofs {\n    #[kani::proof]\n    #[kani::unwind(9)]\n    #[kani::stub(clock::now, fixed_now)]\n    fn tombstone_outlives_its_row() {\n        let n: u8 = kani::any();\n        kani::assume(n < 8);\n        assert!(check(n));\n    }\n}\n";

#[test]
fn the_list_finds_tests_at_rung_one_then_a_property_a_fuzz_target_and_a_harness_at_rungs_two_two_and_three() {
    let only = adapters::list(&[("src/frame.rs".into(), TESTS_ONLY.into())], &pins());
    assert_eq!(only.entries.iter().map(|e| (e.statement.symbol.as_str(), e.rung)).collect::<Vec<_>>(), vec![("tests::decodes_one_frame", Rung::Test)]);
    let tree = [
        ("src/frame.rs".to_owned(), TESTS_ONLY.to_owned()),
        ("tests/parser_props.rs".to_owned(), PROPTEST.to_owned()),
        ("fuzz/fuzz_targets/decode.rs".to_owned(), FUZZ.to_owned()),
        ("src/deletion/tombstone_kani.rs".to_owned(), KANI.to_owned()),
        ("README.md".to_owned(), "#[test]\nfn not_code() {}".to_owned()),
    ];
    let list = adapters::list(&tree, &pins());
    let got: Vec<_> = list.entries.iter().map(|e| (e.statement.symbol.as_str(), e.rung)).collect();
    assert_eq!(got, vec![("decode", Rung::Property), ("proofs::tombstone_outlives_its_row", Rung::Specification), ("tests::decodes_one_frame", Rung::Test), ("parse_never_panics", Rung::Property)]);
    let kani = &list.entries[1];
    assert_eq!(kani.bound, Some(9));
    assert_eq!(kani.assumptions, vec!["kani::assume(n < 8)".to_owned(), "kani::stub clock::now -> fixed_now".to_owned()]);
    assert_eq!(list.entries[3].samples, Some(1000), "the block's own case count");
    // Every statement then offers its next step once a run gives a verdict (the listing's `next`).
    let out = listing(&list, &VerdictFile::default(), true);
    assert!(out.iter().all(|s| s.next == Next::RunTheCheck));
}

fn pins() -> adapters::ToolPins {
    adapters::ToolPins { rust: "rust 1.90 sha256:01".into(), cargo_fuzz: "cargo-fuzz 0.12 sha256:02".into(), kani: "kani 0.56 sha256:03".into() }
}

#[test]
fn a_candidate_that_moves_a_checkers_pin_is_held() {
    let tree = [("src/deletion/tombstone_kani.rs".to_owned(), KANI.to_owned())];
    let green = adapters::list(&tree, &pins());
    assert_eq!(green.entries[0].checker_pin, "kani 0.56 sha256:03");
    let moved = adapters::list(&tree, &adapters::ToolPins { kani: "kani 0.57 sha256:04".into(), ..pins() });
    assert_eq!(held(&green, &moved), vec![tokens::CHECKER_PIN_MOVED.to_owned()]);
}

#[test]
fn a_statement_whose_text_changes_gets_another_digest() {
    let a = adapters::list(&[("src/frame.rs".into(), TESTS_ONLY.into())], &pins());
    let b = adapters::list(&[("src/frame.rs".into(), TESTS_ONLY.replace("1, 1", "1, 2"))], &pins());
    assert_ne!(a.entries[0].statement.text_digest, b.entries[0].statement.text_digest);
    assert_eq!(held(&a, &b), vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()]);
}

// ---- the adapters' readers of a run's output (recorded shapes of each tool's own lines) ----

const LIBTEST_RUN: &str = "running 3 tests\ntest frame::tests::decodes_one_frame ... ok\ntest parse_never_panics ... FAILED\ntest slow_one ... ignored, takes minutes\ntest frame::tests::rejects_a_long_frame - should panic ... ok\n\nfailures:\n\n---- parse_never_panics stdout ----\nthread 'parse_never_panics' panicked at tests/parser_props.rs:9:5:\nTest failed: index out of bounds; minimal failing input: bytes = [255, 0]\n\tsuccesses: 41\n\nfailures:\n    parse_never_panics\n\ntest result: FAILED. 2 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out\n";

const LIBFUZZER_CRASH: &str = "INFO: Seed: 3141592\nINFO: Loaded 1 modules\n#2\tINITED cov: 12 ft: 12 corp: 1/1b\n==7== ERROR: libFuzzer: deadly signal\nartifact_prefix='artifacts/decode/'; Test unit written to artifacts/decode/crash-5f3c\n";

const LIBFUZZER_DONE: &str = "INFO: Seed: 27\n#1000\tDONE   cov: 80 ft: 120 corp: 9/88b\nDone 1000 runs in 2 second(s)\n";

// Kani's own form (its documentation's chapter on loops, unwinding and bounds; no Kani runs on the builders' machine,
// so this is written from that form, not recorded here): a check's block states its status and its description on
// two lines, and the summary repeats each failed check after `Failed Checks:`.
const KANI_RUN: &str = "Checking harness wire::proofs::decode_matches_the_wire_policy_up_to_26_bytes...\nSUMMARY:\n ** 0 of 12 failed\n\nVERIFICATION:- SUCCESSFUL\nChecking harness wire::proofs::encode_then_decode_keeps_the_fields...\nRESULTS:\nCheck 1: encode.assertion.1\n\t - Status: UNDETERMINED\n\t - Description: \"assertion failed: back == fields\"\n\nCheck 3: encode.unwind.0\n\t - Status: FAILURE\n\t - Description: \"unwinding assertion loop 0\"\n\t - Location: src/wire.rs:40:5 in function encode\n\nSUMMARY:\n ** 1 of 12 failed (11 undetermined)\nFailed Checks: unwinding assertion loop 0\n File: \"src/wire.rs\", line 40, in encode\n\nVERIFICATION:- FAILED\n[Kani] info: Verification output shows one or more unwinding failures.\nChecking harness deletion::tombstone_kani::proofs::tombstone_outlives_its_row...\nRESULTS:\nCheck 2: check.assertion.1\n\t - Status: FAILURE\n\t - Description: \"assertion failed: check(n)\"\n\nVERIFICATION:- FAILED\nChecking harness wire::proofs::a_wrong_law_past_a_small_bound...\nCheck 1: law.assertion.1\n\t - Status: FAILURE\n\t - Description: \"assertion failed: law(x)\"\nCheck 2: law.unwind.0\n\t - Status: FAILURE\n\t - Description: \"unwinding assertion loop 0\"\nVERIFICATION:- FAILED\n";

#[test]
fn the_runners_output_gives_each_test_its_verdict_and_proptests_minimal_input() {
    let runs = adapters::libtest::read(LIBTEST_RUN);
    let got: Vec<_> = runs.iter().map(|r| (r.path.as_str(), r.verdict, r.failing_input.as_deref())).collect();
    assert_eq!(
        got,
        vec![
            ("frame::tests::decodes_one_frame", Verdict::Holds, None),
            ("parse_never_panics", Verdict::Violated, Some("bytes = [255, 0]")),
            ("slow_one", Verdict::NoVerdict, None),
            ("frame::tests::rejects_a_long_frame", Verdict::Holds, None),
        ],
        "the whole printed path, with the runner's ` - should panic` cut"
    );
}

#[test]
fn libfuzzers_output_gives_a_crash_as_violated_and_a_finished_run_as_its_sample() {
    let crash = adapters::cargo_fuzz::read(LIBFUZZER_CRASH);
    assert_eq!((crash.verdict, crash.seed, crash.artifact.as_deref()), (Verdict::Violated, Some(3_141_592), Some("artifacts/decode/crash-5f3c")));
    let done = adapters::cargo_fuzz::read(LIBFUZZER_DONE);
    assert_eq!((done.verdict, done.runs, done.seed), (Verdict::Holds, Some(1000), Some(27)));
    assert_eq!(adapters::cargo_fuzz::read("INFO: Seed: 1\n").verdict, Verdict::NoVerdict, "a cut run decides nothing");
}

#[test]
fn kanis_output_gives_a_bound_too_small_as_no_verdict_never_a_counterexample() {
    let runs = adapters::kani::read(KANI_RUN);
    let got: Vec<_> = runs.iter().map(|r| (r.path.as_str(), r.verdict)).collect();
    assert_eq!(
        got,
        vec![
            ("wire::proofs::decode_matches_the_wire_policy_up_to_26_bytes", Verdict::Holds),
            ("wire::proofs::encode_then_decode_keeps_the_fields", Verdict::NoVerdict),
            ("deletion::tombstone_kani::proofs::tombstone_outlives_its_row", Verdict::Violated),
            ("wire::proofs::a_wrong_law_past_a_small_bound", Verdict::Violated),
        ],
        "status and description on two lines; a real failed check beside a failed unwinding assertion is a counterexample"
    );
}

#[test]
fn a_runs_readings_and_the_list_make_the_rows_of_the_verdict_file() {
    use adapters::rows::{Pins, RunReadings, verdict_file};
    let tree = [
        ("src/frame.rs".to_owned(), TESTS_ONLY.to_owned()),
        ("tests/parser_props.rs".to_owned(), PROPTEST.to_owned()),
        ("fuzz/fuzz_targets/decode.rs".to_owned(), FUZZ.to_owned()),
        ("src/deletion/tombstone_kani.rs".to_owned(), KANI.to_owned()),
    ];
    let list = adapters::list(&tree, &pins());
    let referee = |tool: &str, class| Referee { tool: tool.into(), version: "1.0".into(), class };
    let pins = Pins {
        runner: referee("cargo test", RefereeClass::Runner),
        proptest: referee("proptest", RefereeClass::Sampler),
        fuzzer: referee("cargo-fuzz", RefereeClass::Sampler),
        kani: referee("kani", RefereeClass::BoundedSearch),
        seed: 7,
    };
    let run = RunReadings {
        tests: adapters::libtest::read(LIBTEST_RUN),
        fuzz: vec![("decode".into(), adapters::cargo_fuzz::read(LIBFUZZER_DONE))],
        kani: adapters::kani::read("Checking harness deletion::tombstone_kani::proofs::tombstone_outlives_its_row...\nVERIFICATION:- SUCCESSFUL\n"),
    };
    let file = verdict_file(&list, &run, &pins);
    let got: Vec<_> = file.rows.iter().map(|r| (r.statement.symbol.as_str(), r.verdict, r.strength.clone())).collect();
    assert_eq!(
        got,
        vec![
            ("decode", Verdict::Holds, Strength::Sample { inputs: 1000, seed: 27 }),
            ("proofs::tombstone_outlives_its_row", Verdict::Holds, Strength::UpToBound { bound: 9 }),
            ("tests::decodes_one_frame", Verdict::Holds, Strength::OneInput),
            ("parse_never_panics", Verdict::Violated, Strength::Sample { inputs: 1000, seed: 7 }),
        ],
        "the property that failed is violated, with no plain test yet"
    );
    let failed = &file.rows[3];
    assert!(failed.counterexample.as_ref().is_some_and(|c| c.test_path.is_empty() && c.input_digest != [0; 32]), "the printed input's digest is carried: {failed:?}");
    assert!(verdict::plain_test_owed(failed) && failed.next == Next::FixOrCorrect);
    // A fuzz target that crashed is violated too, and names the written test unit by its digest.
    let crashed = RunReadings { fuzz: vec![("decode".into(), adapters::cargo_fuzz::read(LIBFUZZER_CRASH))], ..RunReadings::default() };
    let crash = &verdict_file(&list, &crashed, &pins).rows[0];
    assert_eq!((crash.verdict, crash.counterexample.is_some()), (Verdict::Violated, true));
    let kani = &file.rows[1];
    assert_eq!((kani.referee.class, kani.subject, kani.assumptions.len()), (RefereeClass::BoundedSearch, Subject::Source, 2));
    assert_eq!(verdict::read_file(&encode(&file)), Ok(file.clone()), "the file reads back");
    let listed = listing(&list, &file, true);
    assert!(listed.iter().filter(|s| s.verdict == Some(Verdict::Holds)).all(|s| s.not_said.len() == 6));
}

// ---- a statement's identity: its whole path, never the bare name ----

fn one_test(module: &str, name: &str) -> String {
    format!("#[cfg(test)]\nmod {module} {{\n    #[test]\n    fn {name}() {{\n        assert_eq!(1, 1);\n    }}\n}}\n")
}

fn run_pins() -> adapters::rows::Pins {
    let referee = |tool: &str, class| Referee { tool: tool.into(), version: "1.0".into(), class };
    adapters::rows::Pins {
        runner: referee("cargo test", RefereeClass::Runner),
        proptest: referee("proptest", RefereeClass::Sampler),
        fuzzer: referee("cargo-fuzz", RefereeClass::Sampler),
        kani: referee("kani", RefereeClass::BoundedSearch),
        seed: 7,
    }
}

fn verdicts(tree: &[(String, String)], tests: &str, kani: &str) -> Vec<(String, String, Verdict)> {
    let list = adapters::list(tree, &pins());
    assert_eq!(read_list(&encode(&list)).as_ref(), Ok(&list), "the adapter's own list reads");
    let run = adapters::rows::RunReadings { tests: adapters::libtest::read(tests), kani: adapters::kani::read(kani), ..Default::default() };
    adapters::rows::verdict_file(&list, &run, &run_pins()).rows.into_iter().map(|r| (r.statement.file, r.statement.symbol, r.verdict)).collect()
}

/// Two tests of one name are two statements, and a run's reading goes to the statement whose path it prints: the
/// failing one is never written `holds` because a passing one of the same name was printed first.
#[test]
fn a_reading_is_joined_to_its_statement_by_the_whole_printed_path() {
    let tree = [("src/a.rs".to_owned(), one_test("tests", "roundtrip")), ("src/b.rs".to_owned(), one_test("tests", "roundtrip"))];
    for output in ["test a::tests::roundtrip ... ok\ntest b::tests::roundtrip ... FAILED\n", "test b::tests::roundtrip ... FAILED\ntest a::tests::roundtrip ... ok\n"] {
        let got = verdicts(&tree, output, "");
        assert_eq!(got, vec![("src/a.rs".into(), "tests::roundtrip".into(), Verdict::Holds), ("src/b.rs".into(), "tests::roundtrip".into(), Verdict::Violated)]);
    }
    // Two modules of one file: two statements of one list, each with its own reading.
    let two = [("src/a.rs".to_owned(), one_test("first", "roundtrip") + &one_test("second", "roundtrip"))];
    let got = verdicts(&two, "test a::first::roundtrip ... ok\ntest a::second::roundtrip ... FAILED\n", "");
    assert_eq!(got.iter().map(|g| (g.1.as_str(), g.2)).collect::<Vec<_>>(), vec![("first::roundtrip", Verdict::Holds), ("second::roundtrip", Verdict::Violated)]);
    // Two harnesses of one name in two files, the same.
    let harness = |m: &str| format!("#[cfg(kani)]\nmod {m} {{\n    #[kani::proof]\n    fn law() {{\n        assert!(true);\n    }}\n}}\n");
    let kani_tree = [("src/a.rs".to_owned(), harness("proofs")), ("src/b.rs".to_owned(), harness("proofs"))];
    let got = verdicts(&kani_tree, "", "Checking harness a::proofs::law...\nVERIFICATION:- SUCCESSFUL\nChecking harness b::proofs::law...\nCheck 1: law.assertion.1\n\t - Status: FAILURE\n\t - Description: \"assertion failed\"\nVERIFICATION:- FAILED\n");
    assert_eq!(got.iter().map(|g| (g.0.as_str(), g.2)).collect::<Vec<_>>(), vec![("src/a.rs", Verdict::Holds), ("src/b.rs", Verdict::Violated)]);
}

/// A printed path that two statements share (two packages of one workspace), or that the run printed twice, tells
/// no statement apart: every statement of that path is no verdict. A reading no statement is printed under gives
/// no row; a statement no reading names gives none either.
#[test]
fn a_reading_that_matches_no_statement_or_two_is_no_verdict_never_a_pass() {
    let tree = [("one/src/lib.rs".to_owned(), one_test("tests", "roundtrip")), ("two/src/lib.rs".to_owned(), one_test("tests", "roundtrip"))];
    let got = verdicts(&tree, "test tests::roundtrip ... ok\ntest tests::roundtrip ... FAILED\n", "");
    assert_eq!(got.iter().map(|g| g.2).collect::<Vec<_>>(), vec![Verdict::NoVerdict, Verdict::NoVerdict]);
    let got = verdicts(&tree, "test tests::roundtrip ... ok\n", "");
    assert_eq!(got.iter().map(|g| g.2).collect::<Vec<_>>(), vec![Verdict::NoVerdict, Verdict::NoVerdict], "one reading, two statements it could be");
    let single = [("src/a.rs".to_owned(), one_test("tests", "roundtrip"))];
    assert_eq!(verdicts(&single, "test a::tests::roundtrip ... ok\ntest a::tests::roundtrip ... FAILED\n", "").iter().map(|g| g.2).collect::<Vec<_>>(), vec![Verdict::NoVerdict], "printed twice");
    assert!(verdicts(&single, "test b::tests::roundtrip ... ok\ntest roundtrip ... ok\ntest tests::roundtrip ... ok\n", "").is_empty(), "the bare name and another module's path name no statement here");
}

#[test]
fn a_file_prints_its_items_under_its_modules() {
    use adapters::rows::file_modules;
    for (file, modules) in [
        ("src/lib.rs", vec![]),
        ("src/main.rs", vec![]),
        ("src/deletion/tombstone_kani.rs", vec!["deletion", "tombstone_kani"]),
        ("src/deletion/mod.rs", vec!["deletion"]),
        ("crates/wire/src/frame.rs", vec!["frame"]),
        ("src/bin/tool.rs", vec![]),
        ("tests/parser_props.rs", vec![]),
        ("tests/gate/main.rs", vec![]),
        ("tests/gate/owed.rs", vec!["owed"]),
    ] {
        assert_eq!(file_modules(file), modules, "{file}");
    }
}

/// Two `cfg` arms of one test are one statement: the list never holds an identity twice, and a change of either
/// arm changes its text.
#[test]
fn two_functions_of_one_path_in_one_file_are_one_statement() {
    let arms = |second: &str| format!("#[cfg(unix)]\n#[test]\nfn opens() {{\n    assert!(true);\n}}\n#[cfg(windows)]\n#[test]\nfn opens() {{\n    assert!({second});\n}}\n");
    let a = adapters::list(&[("tests/open.rs".into(), arms("true"))], &pins());
    assert_eq!(a.entries.len(), 1);
    assert_eq!(read_list(&encode(&a)).as_ref(), Ok(&a));
    let b = adapters::list(&[("tests/open.rs".into(), arms("false"))], &pins());
    assert_eq!(held(&a, &b), vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()]);
}

// ---- a statement's text: everything that changes what it proves is inside the digest ----

const ATTRIBUTES: [&str; 5] = ["#[ignore]", "#[should_panic]", "#[cfg(any())]", "#[cfg_attr(miri, ignore)]", "#[ignore = \"takes minutes\"]"];

fn test_under(attributes: &[&str]) -> StatementList {
    let above: String = attributes.iter().map(|a| format!("    {a}\n")).collect();
    let text = format!("mod tests {{\n    #[test]\n{above}    fn decodes_one_frame() {{\n        assert_eq!(1, 1);\n    }}\n}}\n");
    adapters::list(&[("src/frame.rs".into(), text)], &pins())
}

fn harness_with(unwind: Option<u64>, extra: &str) -> StatementList {
    let bound = unwind.map(|n| format!("    #[kani::unwind({n})]\n")).unwrap_or_default();
    let text = format!("#[cfg(kani)]\nmod proofs {{\n    #[kani::proof]\n{bound}{extra}    fn law() {{\n        assert!(check(kani::any()));\n    }}\n}}\n");
    adapters::list(&[("src/law.rs".into(), text)], &pins())
}

/// The reading's case: a candidate that adds `#[ignore]` (or any attribute that changes what the test proves) has a
/// list that differs from green's, and is held for a person.
#[test]
fn an_attribute_added_above_a_statement_changes_its_text_and_is_held() {
    let green = test_under(&[]);
    for attribute in ATTRIBUTES {
        let candidate = test_under(&[attribute]);
        assert_eq!(candidate.entries.len(), 1, "{attribute}: still one statement");
        assert_eq!(held(&green, &candidate), vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()], "{attribute}");
        let request = request(Some(id(9)));
        let answer = judge_request(&request, all(), |tree, _| ListRead::Read(if tree == id(9) { green.clone() } else { candidate.clone() }));
        assert_eq!(answer.person_sees, vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()], "{attribute}: held by the entry");
    }
    // The prover's own attributes, a multi-line attribute, the `cfg` of the module and of the file, and the
    // configuration of a `proptest!` block.
    let law = harness_with(Some(9), "");
    for extra in ["    #[kani::should_panic]\n", "    #[kani::solver(minisat)]\n", "    #[cfg_attr(\n        feature = \"slow\",\n        ignore\n    )]\n"] {
        assert!(held(&law, &harness_with(Some(9), extra)).contains(&tokens::STATEMENT_TEXT_CHANGED.to_owned()), "{extra}");
    }
    let listed = |text: String| adapters::list(&[("src/frame.rs".into(), text)], &pins());
    let module = listed(TESTS_ONLY.into());
    assert_eq!(held(&module, &listed(TESTS_ONLY.replace("#[cfg(test)]", "#[cfg(any())]"))), vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()], "the module's cfg");
    assert_eq!(held(&module, &listed(format!("#![cfg(feature = \"never\")]\n{TESTS_ONLY}"))), vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()], "the file's cfg");
    assert!(held(&module, &listed(format!("#![allow(dead_code)]\n{TESTS_ONLY}"))).is_empty(), "an attribute of the file that changes no proof");
    let block = listed(PROPTEST.into());
    let slower = listed(PROPTEST.replace("with_cases(1_000)", "with_cases(1_000).max_shrink_iters(0)"));
    assert_eq!(held(&block, &slower), vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()], "the block's configuration");
    // Other attributed tests are read as tests, so removing one is a statement removed.
    let tokio = listed("#[tokio::test(flavor = \"multi_thread\")]\nasync fn serves() {\n}\n#[rstest]\nfn cases() {\n}\n".into());
    assert_eq!(tokio.entries.iter().map(|e| e.statement.symbol.as_str()).collect::<Vec<_>>(), vec!["serves", "cases"]);
}

proptest! {
    /// Both orders of two lists: the attributes above a test are the same on both sides, or the change is held in
    /// both orders (a changed text is no longer the statement that was judged).
    #[test]
    fn any_change_of_the_attributes_above_a_test_is_held_in_both_orders(a in prop::collection::btree_set(0usize..5, 0..4), b in prop::collection::btree_set(0usize..5, 0..4)) {
        let of = |set: &std::collections::BTreeSet<usize>| test_under(&set.iter().map(|i| ATTRIBUTES[*i]).collect::<Vec<_>>());
        let (la, lb) = (of(&a), of(&b));
        let changed = vec![tokens::STATEMENT_TEXT_CHANGED.to_owned()];
        prop_assert_eq!(held(&la, &lb), if a == b { Vec::new() } else { changed.clone() });
        prop_assert_eq!(held(&lb, &la), if a == b { Vec::new() } else { changed });
    }

    /// Both orders of two lists: a harness's bound. Under a Setting that lists `bound_lowered` alone, only a bound
    /// raised from one stated number to a larger one passes with no person; a bound lowered, a bound removed and a
    /// bound stated where none stood are held. With the default Setting every change of the bound is held as a
    /// changed text as well.
    #[test]
    fn a_bound_that_goes_away_or_appears_is_held_in_both_orders(a in prop::option::of(1u64..6), b in prop::option::of(1u64..6)) {
        let (la, lb) = (harness_with(a, ""), harness_with(b, ""));
        let only_bound = vec![tokens::BOUND_LOWERED.to_owned()];
        let lowered = |from: Option<u64>, to: Option<u64>| match (from, to) {
            (Some(f), Some(t)) => t < f,
            (None, None) => false,
            _ => true,
        };
        for (from, to, lf, lt) in [(a, b, &la, &lb), (b, a, &lb, &la)] {
            let got = held_for_person(&differences(lf, lt), &only_bound);
            prop_assert_eq!(got, if lowered(from, to) { only_bound.clone() } else { Vec::new() });
            prop_assert_eq!(held(lf, lt).contains(&tokens::STATEMENT_TEXT_CHANGED.to_owned()), from != to);
        }
    }
}

#[test]
fn a_harness_that_states_no_bound_is_never_printed_as_every_input() {
    let list = harness_with(None, "");
    let run = adapters::rows::RunReadings { kani: adapters::kani::read("Checking harness law::proofs::law...\nVERIFICATION:- SUCCESSFUL\n"), ..Default::default() };
    let file = adapters::rows::verdict_file(&list, &run, &run_pins());
    assert_eq!((file.rows[0].verdict, file.rows[0].strength.clone()), (Verdict::Holds, Strength::UpToTheCommandsBound));
    let s = sentence::sentence(&file.rows[0]);
    assert!(s.contains("up to the bound the command gave") && !s.contains("holds for every input (") , "{s}");
}

// ---- the body on a bench: a core that answers each nested verb as the test says ----

mod bench {
    use super::*;
    use crate::{leaned, verbs, words};
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::grant::{Holder, HolderKind};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
    use core_pack_api::{ActContext, ActInput, Answer, AnswerNotAtHand, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};
    use std::cell::RefCell;

    struct NoRows;
    impl View for NoRows {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    /// A core that answers each nested verb as the test says and keeps every call's verb and arguments.
    #[derive(Default)]
    struct Scripted {
        answers: Vec<(Name, InnerCall)>,
        calls: RefCell<Vec<(Name, Vec<u8>)>>,
    }

    impl Scripted {
        fn args_of(&self, verb: &Name) -> Vec<Vec<u8>> {
            self.calls.borrow().iter().filter(|(v, _)| v == verb).map(|(_, a)| a.clone()).collect()
        }
    }

    impl CoreCalls for Scripted {
        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            let frame: ActInput = postcard::from_bytes(input).expect("the inner call's frame reads");
            self.calls.borrow_mut().push((verb.clone(), frame.args));
            let scripted = self.answers.iter().find(|(v, _)| v == verb).map(|(_, a)| a.clone());
            scripted.unwrap_or_else(|| InnerCall::Refused(Refusal::new(Name::new("bench.no_such_verb"), format!("the bench answers no {verb}"))))
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(Name::new("bench.no_such_port"), format!("the bench answers no {}", call.port)))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(Name::new("bench.no_bytes"), "the bench stages no bytes"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("bench.no_bytes"), "the bench reads no bytes"))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("the body calls no move of Memory")
        }
    }

    fn act<T: serde::Serialize>(verb: &Name, args: &T, core: &Scripted) -> Result<Answer, Refusal> {
        let person = Holder { kind: HolderKind::Person, id: id(40) };
        let place = Place::whole_world(id(41));
        let cx = ActContext { actor: person, for_whom: person, place, settings: Default::default(), at: Moment(1), act: id(42), scope: ScopeValue::nothing(person.id, Moment(1)) };
        let input = ActInput { place: Some(place), args: encode(args), ..ActInput::default() }.encode();
        crate::body().call(verb, &cx, &NoRows, &input, core)
    }

    fn green_list() -> StatementList {
        adapters::list(&[("src/frame.rs".into(), TESTS_ONLY.into())], &pins())
    }

    /// The queue's two reads, answered: green is the tree 9 and its list holds one plain test.
    fn reads() -> Vec<(Name, InnerCall)> {
        let status = postcard::to_allocvec(&(Some(id(9)), Some(id(9)))).expect("plain data");
        let output = Some(NamedOutput { name: "statements".into(), status: 0, bytes: encode(&green_list()) });
        vec![(leaned::QUEUE_STATUS, InnerCall::Done(status)), (leaned::QUEUE_CONTRACT_OUTPUT, InnerCall::Done(encode(&output)))]
    }

    fn raise_args(from: Rung) -> RaiseArgs {
        RaiseArgs { repository: id(1), statement: green_list().entries[0].statement.clone(), from, cap: "one hour".into() }
    }

    fn keep_args() -> KeepArgs {
        KeepArgs { repository: id(1), found_on: id(7), counterexample: Counterexample { input_digest: [0xab; 32], test_path: "tests/kept/frame_1.rs".into() } }
    }

    /// The guide, part 4: an inner act found applied before, its answer not at hand, is DONE once. The verb answers
    /// done with its receipt word and no id; it never answers a refusal, on which a caller would raise again.
    #[test]
    fn an_inner_act_done_before_is_done_once_and_never_a_refusal() {
        let mut core = Scripted { answers: reads(), ..Scripted::default() };
        core.answers.push((leaned::TASKS_CREATE, InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept)));
        let answer = act(&verbs::RAISE, &raise_args(Rung::Test), &core).expect("done, not refused");
        assert_eq!(answer.ends_in, Some(words::RAISED));
        assert_eq!(postcard::from_bytes::<Started>(&answer.output), Ok(Started { task: None }));
        assert_eq!(core.args_of(&leaned::TASKS_CREATE).len(), 1);
        // A change opened before is never entered under an id this run cannot name, and is never opened again.
        let core = Scripted { answers: vec![(leaned::CODE_CHANGE_OPEN, InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld))], ..Scripted::default() };
        let answer = act(&verbs::KEEP_COUNTEREXAMPLE, &keep_args(), &core).expect("done, not refused");
        assert_eq!((answer.ends_in, postcard::from_bytes::<Kept>(&answer.output)), (Some(words::CHANGE_OPENED_NOT_ENTERED), Ok(Kept { change: None, proposal: None })), "opened, not entered: never said kept");
        assert!(core.args_of(&leaned::QUEUE_ENTER).is_empty());
        let opened = ChangeOpened { change: id(5), base: id(6) };
        let core = Scripted { answers: vec![(leaned::CODE_CHANGE_OPEN, InnerCall::Done(encode(&opened))), (leaned::QUEUE_ENTER, InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept))], ..Scripted::default() };
        let answer = act(&verbs::KEEP_COUNTEREXAMPLE, &keep_args(), &core).expect("done, not refused");
        assert_eq!(postcard::from_bytes::<Kept>(&answer.output), Ok(Kept { change: Some(id(5)), proposal: None }));
    }

    /// A kept counterexample counts only when it fails on the tree where its input was found. The verb runs no
    /// test: it hands the tree and the input's digest on in the change it opens, and the queue's check of that
    /// change is what checks it.
    #[test]
    fn a_kept_counterexample_hands_on_the_tree_and_the_digest_of_its_input() {
        let opened = ChangeOpened { change: id(5), base: id(6) };
        let moved = QueueMoved { proposal: id(8), state: ProposalState::Queued };
        let core = Scripted { answers: vec![(leaned::CODE_CHANGE_OPEN, InnerCall::Done(encode(&opened))), (leaned::QUEUE_ENTER, InnerCall::Done(encode(&moved)))], ..Scripted::default() };
        let answer = act(&verbs::KEEP_COUNTEREXAMPLE, &keep_args(), &core).expect("kept");
        assert_eq!(postcard::from_bytes::<Kept>(&answer.output), Ok(Kept { change: Some(id(5)), proposal: Some(id(8)) }));
        let open: ChangeOpenArgs = postcard::from_bytes(&core.args_of(&leaned::CODE_CHANGE_OPEN)[0]).expect("the published form");
        assert_eq!((open.repository, open.paths), (id(1), vec!["tests/kept/frame_1.rs".to_owned()]));
        assert_eq!(open.counterexample, Some(CounterexampleOrigin { found_on: id(7), input_digest: [0xab; 32] }), "fields a program reads");
        let enter: QueueEnterArgs = postcard::from_bytes(&core.args_of(&leaned::QUEUE_ENTER)[0]).expect("the published form");
        assert_eq!((enter.repository, enter.change, enter.base), (id(1), id(5), id(6)));
    }

    /// A `test_path` that names no file a tree can hold is refused with its declared word before anything starts.
    #[test]
    fn a_test_path_that_names_no_file_is_refused_before_anything_starts() {
        for path in ["", "/tmp/kept.rs", "../kept.rs", "tests//kept.rs", "tests\\kept.rs", "tests/kept/frame_1.txt", "tests/./kept.rs"] {
            let core = Scripted::default();
            let mut args = keep_args();
            args.counterexample.test_path = path.to_owned();
            let refusal = act(&verbs::KEEP_COUNTEREXAMPLE, &args, &core).expect_err("refused");
            assert_eq!(refusal.word, words::TEST_PATH_NOT_IN_TREE, "{path:?}");
            assert!(core.args_of(&leaned::CODE_CHANGE_OPEN).is_empty(), "{path:?}: no change opened");
        }
    }

    /// A read of the repository that is HELD is waited on: the verb answers that it waits on that act and starts
    /// nothing. It never ends refused, which would end the held read with nobody waiting for it.
    #[test]
    fn a_verb_waits_on_a_held_read_of_the_repository_and_starts_nothing() {
        use core_pack_api::HeldAct;
        let held = HeldAct(id(50));
        let created = TaskCreated { task: id(3), state: TaskState::Open };
        for held_verb in [leaned::QUEUE_STATUS, leaned::QUEUE_CONTRACT_OUTPUT] {
            let mut core = Scripted { answers: vec![(held_verb.clone(), InnerCall::Held(held))], ..Scripted::default() };
            core.answers.extend(reads());
            core.answers.push((leaned::TASKS_CREATE, InnerCall::Done(encode(&created))));
            let answer = act(&verbs::RAISE, &raise_args(Rung::Test), &core).expect("it waits, it is not refused");
            assert_eq!((answer.waits_on, answer.ends_in.clone()), (Some(held), None), "{held_verb}");
            assert!(core.args_of(&leaned::TASKS_CREATE).is_empty(), "{held_verb}: no task before the read answers");
            let listed = act(&verbs::LIST, &ListArgs { repository: id(1), tree: None }, &core).expect("it waits");
            assert_eq!(listed.waits_on, Some(held), "{held_verb}");
        }
    }

    /// The three task verbs read the repository: green's tree and its list, at the act's place. The rung is the
    /// list's, never the caller's word; the task names the repository and the tree.
    #[test]
    fn a_task_verb_reads_the_repository_and_takes_the_rung_from_the_list() {
        let created = TaskCreated { task: id(3), state: TaskState::Open };
        let core = || {
            let mut core = Scripted { answers: reads(), ..Scripted::default() };
            core.answers.push((leaned::TASKS_CREATE, InnerCall::Done(encode(&created))));
            core
        };
        let wrong = core();
        assert_eq!(act(&verbs::RAISE, &raise_args(Rung::Specification), &wrong).map_err(|r| r.word).err(), Some(words::NOT_ONE_RUNG_UP));
        assert!(wrong.args_of(&leaned::TASKS_CREATE).is_empty(), "a rung the list does not bear out starts nothing");
        let mut stale = raise_args(Rung::Test);
        stale.statement.text_digest = [0; 32];
        assert_eq!(act(&verbs::RAISE, &stale, &core()).map_err(|r| r.word).err(), Some(words::NOT_CHECKED_HERE), "another text is another statement");
        let unread = Scripted::default();
        assert_eq!(act(&verbs::CAMPAIGN, &CampaignArgs { repository: id(1), statement: raise_args(Rung::Test).statement, budget: "1".into() }, &unread).map_err(|r| r.word).err(), Some(words::NOT_CHECKED_HERE));
        let right = core();
        let faults = FaultArgs { repository: id(1), statement: raise_args(Rung::Test).statement, rung: Rung::Proof, fixing_commits: vec![id(11)] };
        assert_eq!(act(&verbs::TRY_FAULTS, &faults, &right).expect("started").ends_in, Some(words::FAULTS_TRIED));
        assert_eq!(right.args_of(&leaned::QUEUE_STATUS), vec![encode(&id(1))], "the repository the caller named is the one read");
        let task: TaskCreateArgs = postcard::from_bytes(&right.args_of(&leaned::TASKS_CREATE)[0]).expect("the published form");
        let limits = task.brief.limits.join("\n");
        assert!(limits.contains("tried at rung 1 (test)"), "the list's rung, not the caller's: {limits}");
        assert!(limits.contains(&id(1).to_hex()) && limits.contains(&id(9).to_hex()) && limits.contains(&id(11).to_hex()), "{limits}");
    }
}
