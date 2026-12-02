//! The adapters' tests: the list a tree gives (the engine's own kinds of statement, a statement's identity and its
//! text) and the readers of each tool's output. Moved out of `src/tests.rs` (the third reading's LOW line on its
//! length); the module is not named `adapters`, which `src/tests.rs` imports from the crate.

use super::*;

// ---- the adapters' list: the engine's own kinds of statement (the brief's section 3 cases) ----

pub(super) const TESTS_ONLY: &str = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn decodes_one_frame() {\n        assert_eq!(1, 1);\n    }\n}\n";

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
            // The run printed 41 successes before the failure: 42 inputs observed, not the 1,000 configured.
            ("parse_never_panics", Verdict::Violated, Strength::Sample { inputs: 42, seed: 7 }),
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
