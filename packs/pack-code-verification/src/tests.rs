//! The pure parts and the declaration.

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
        StatementList { entries }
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
        Difference::SamplesLowered => Difference::SamplesRaised,
        Difference::SamplesRaised => Difference::SamplesLowered,
        Difference::AssumptionAdded(a) => Difference::AssumptionRemoved(a),
        Difference::AssumptionRemoved(a) => Difference::AssumptionAdded(a),
        Difference::PinMoved => Difference::PinMoved,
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
        StatementList { entries: vec![e] }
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
    let twice = StatementList { entries: vec![e.clone(), e.clone()] };
    assert!(matches!(read_list(&encode(&twice)), Err(ListUnreadable::StatementTwice { .. })));
    let mut long = e.clone();
    long.statement.symbol = "s".repeat(direction::TEXT_BYTES_AT_MOST + 1);
    assert_eq!(read_list(&encode(&StatementList { entries: vec![long] })), Err(ListUnreadable::TextTooLong));
    let mut bytes = encode(&StatementList { entries: vec![e] });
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
    let green = StatementList { entries: vec![entry("a.rs", "law", Rung::Proof)] };
    let mut lowered = green.clone();
    lowered.entries[0].rung = Rung::Property;
    let mut added = green.clone();
    added.entries.push(entry("a.rs", "new_law", Rung::Property));
    let read_with = |cand: StatementList| move |tree: Id, _: &str| ListRead::Read(if tree == id(9) { StatementList { entries: vec![entry("a.rs", "law", Rung::Proof)] } } else { cand.clone() });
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

#[test]
fn a_violation_counts_only_with_its_plain_test() {
    let r = row(Rung::Property, Verdict::Violated);
    assert_eq!(verdict::judged(&r).verdict, Verdict::NoVerdict);
    let mut with = r.clone();
    with.counterexample = Some(Counterexample { input_digest: [2; 32], test_path: "tests/kept/merge_1.rs".into() });
    assert_eq!(verdict::judged(&with).verdict, Verdict::Violated);
    assert_eq!(verdict::next(&with, true, true), Next::FixOrCorrect);
}

#[test]
fn next_follows_the_ladder() {
    assert_eq!(verdict::next(&row(Rung::Test, Verdict::Holds), true, true), Next::RaiseTo(Rung::Property));
    assert_eq!(verdict::next(&row(Rung::Property, Verdict::Holds), true, true), Next::Autoharness);
    assert_eq!(verdict::next(&row(Rung::Property, Verdict::Holds), true, false), Next::RaiseTo(Rung::Specification));
    assert_eq!(verdict::next(&row(Rung::Proof, Verdict::Holds), true, true), Next::RemoveAnAssumption);
    assert_eq!(verdict::next(&row(Rung::Proof, Verdict::NoVerdict), true, true), Next::StepDownTo(Rung::Specification));
    assert_eq!(verdict::next(&row(Rung::Proof, Verdict::Error), true, true), Next::MendTheChecker);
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
    let list = StatementList { entries: vec![entry("src/a.rs", "law", Rung::Property)] };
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
    assert_eq!(only.entries.iter().map(|e| (e.statement.symbol.as_str(), e.rung)).collect::<Vec<_>>(), vec![("decodes_one_frame", Rung::Test)]);
    let tree = [
        ("src/frame.rs".to_owned(), TESTS_ONLY.to_owned()),
        ("tests/parser_props.rs".to_owned(), PROPTEST.to_owned()),
        ("fuzz/fuzz_targets/decode.rs".to_owned(), FUZZ.to_owned()),
        ("src/deletion/tombstone_kani.rs".to_owned(), KANI.to_owned()),
        ("README.md".to_owned(), "#[test]\nfn not_code() {}".to_owned()),
    ];
    let list = adapters::list(&tree, &pins());
    let got: Vec<_> = list.entries.iter().map(|e| (e.statement.symbol.as_str(), e.rung)).collect();
    assert_eq!(got, vec![("decode", Rung::Property), ("tombstone_outlives_its_row", Rung::Specification), ("decodes_one_frame", Rung::Test), ("parse_never_panics", Rung::Property)]);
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

const LIBTEST_RUN: &str = "running 3 tests\ntest tests::decodes_one_frame ... ok\ntest parse_never_panics ... FAILED\ntest slow_one ... ignored, takes minutes\n\nfailures:\n\n---- parse_never_panics stdout ----\nthread 'parse_never_panics' panicked at tests/parser_props.rs:9:5:\nTest failed: index out of bounds; minimal failing input: bytes = [255, 0]\n\tsuccesses: 41\n\nfailures:\n    parse_never_panics\n\ntest result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out\n";

const LIBFUZZER_CRASH: &str = "INFO: Seed: 3141592\nINFO: Loaded 1 modules\n#2\tINITED cov: 12 ft: 12 corp: 1/1b\n==7== ERROR: libFuzzer: deadly signal\nartifact_prefix='artifacts/decode/'; Test unit written to artifacts/decode/crash-5f3c\n";

const LIBFUZZER_DONE: &str = "INFO: Seed: 27\n#1000\tDONE   cov: 80 ft: 120 corp: 9/88b\nDone 1000 runs in 2 second(s)\n";

const KANI_RUN: &str = "Checking harness proofs::decode_matches_the_wire_policy_up_to_26_bytes...\nSUMMARY:\n ** 0 of 12 failed\nVERIFICATION:- SUCCESSFUL\nChecking harness proofs::encode_then_decode_keeps_the_fields...\nCheck 3: encode.unwind.0\n\t - Status: FAILURE\n\t - Description: \"unwinding assertion loop 0\"\nunwinding assertion loop 0: FAILURE\nVERIFICATION:- FAILED\nChecking harness proofs::tombstone_outlives_its_row...\nVERIFICATION:- FAILED\n";

#[test]
fn the_runners_output_gives_each_test_its_verdict_and_proptests_minimal_input() {
    let runs = adapters::libtest::read(LIBTEST_RUN);
    let got: Vec<_> = runs.iter().map(|r| (r.name.as_str(), r.verdict, r.failing_input.as_deref())).collect();
    assert_eq!(
        got,
        vec![("decodes_one_frame", Verdict::Holds, None), ("parse_never_panics", Verdict::Violated, Some("bytes = [255, 0]")), ("slow_one", Verdict::NoVerdict, None)]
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
    let got: Vec<_> = runs.iter().map(|r| (r.name.as_str(), r.verdict)).collect();
    assert_eq!(
        got,
        vec![
            ("decode_matches_the_wire_policy_up_to_26_bytes", Verdict::Holds),
            ("encode_then_decode_keeps_the_fields", Verdict::NoVerdict),
            ("tombstone_outlives_its_row", Verdict::Violated),
        ]
    );
}

#[test]
fn a_runs_readings_and_the_list_make_the_verdict_file_with_every_field() {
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
        kani: adapters::kani::read("Checking harness proofs::tombstone_outlives_its_row...\nVERIFICATION:- SUCCESSFUL\n"),
    };
    let file = verdict_file(&list, &run, &pins);
    let got: Vec<_> = file.rows.iter().map(|r| (r.statement.symbol.as_str(), r.verdict, r.strength.clone())).collect();
    assert_eq!(
        got,
        vec![
            ("decode", Verdict::Holds, Strength::Sample { inputs: 1000, seed: 27 }),
            ("tombstone_outlives_its_row", Verdict::Holds, Strength::UpToBound { bound: 9 }),
            ("decodes_one_frame", Verdict::Holds, Strength::OneInput),
            ("parse_never_panics", Verdict::NoVerdict, Strength::Sample { inputs: 1000, seed: 7 }),
        ],
        "the property that failed has no plain test yet: no verdict until replay writes one"
    );
    let kani = &file.rows[1];
    assert_eq!((kani.referee.class, kani.subject, kani.assumptions.len()), (RefereeClass::BoundedSearch, Subject::Source, 2));
    assert_eq!(verdict::read_file(&encode(&file)), Ok(file.clone()), "the file reads back");
    let listed = listing(&list, &file, true);
    assert!(listed.iter().filter(|s| s.verdict == Some(Verdict::Holds)).all(|s| s.not_said.len() == 6));
}
