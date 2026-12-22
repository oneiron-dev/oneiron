//! The adapters' tests: the list a tree gives (the engine's own kinds of statement, a statement's identity and its
//! text) and the readers of each tool's output. Moved out of `src/tests.rs` (the third reading's LOW line on its
//! length); the module is not named `adapters`, which `src/tests.rs` imports from the crate.

use super::*;

// ---- the adapters' list: the engine's own kinds of statement (the brief's section 3 cases) ----

pub(super) const TESTS_ONLY: &str = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn decodes_one_frame() {\n        assert_eq!(1, 1);\n    }\n}\n";

const PROPTEST: &str = "proptest! {\n    #![proptest_config(ProptestConfig::with_cases(1_000))]\n    #[test]\n    fn parse_never_panics(bytes in any::<Vec<u8>>()) {\n        let _ = parse(&bytes);\n    }\n}\n";

const FUZZ: &str = "#![no_main]\nuse libfuzzer_sys::fuzz_target;\nfuzz_target!(|data: &[u8]| {\n    let _ = decode(data);\n});\n";

const KANI: &str = "#[cfg(kani)]\nmod proofs {\n    #[kani::proof]\n    #[kani::unwind(9)]\n    #[kani::stub(clock::now, fixed_now)]\n    fn tombstone_outlives_its_row() {\n        let n: u8 = kani::any();\n        kani::assume(n < 8);\n        assert!(check(n));\n    }\n}\n";

// ---- the adapters' readers of a run's output (recorded shapes of each tool's own lines) ----

const LIBTEST_RUN: &str = "running 3 tests\ntest frame::tests::decodes_one_frame ... ok\ntest parse_never_panics ... FAILED\ntest slow_one ... ignored, takes minutes\ntest frame::tests::rejects_a_long_frame - should panic ... ok\n\nfailures:\n\n---- parse_never_panics stdout ----\nthread 'parse_never_panics' panicked at tests/parser_props.rs:9:5:\nTest failed: index out of bounds; minimal failing input: bytes = [255, 0]\n\tsuccesses: 41\n\nfailures:\n    parse_never_panics\n\ntest result: FAILED. 2 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out\n";

const LIBFUZZER_CRASH: &str = "INFO: Seed: 3141592\nINFO: Loaded 1 modules\n#2\tINITED cov: 12 ft: 12 corp: 1/1b\n==7== ERROR: libFuzzer: deadly signal\nartifact_prefix='artifacts/decode/'; Test unit written to artifacts/decode/crash-5f3c\n";

const LIBFUZZER_DONE: &str = "INFO: Seed: 27\n#1000\tDONE   cov: 80 ft: 120 corp: 9/88b\nDone 1000 runs in 2 second(s)\n";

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
