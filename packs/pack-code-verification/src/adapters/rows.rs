//! The adapter's `run`, its last pure step: the readings of one run joined with the tree's statement list into the
//! rows of the verdict file. A statement no reading names gets no row ("not checked on this tree").

use super::{cargo_fuzz, kani, libtest};
use crate::forms::{Counterexample, ListedEntry, Referee, Rung, StatementList, Strength, Subject, Verdict, VerdictFile, VerdictRow};
use crate::verdict;

/// What one run of the tools printed, read by each tool's module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunReadings {
    pub tests: Vec<libtest::TestRun>,
    /// Each fuzz target's run, by the target's name.
    pub fuzz: Vec<(String, cargo_fuzz::FuzzRun)>,
    pub kani: Vec<kani::HarnessRun>,
}

/// The referees of the run as its command pinned them, and the seed a sampled check pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pins {
    pub runner: Referee,
    pub proptest: Referee,
    pub fuzzer: Referee,
    pub kani: Referee,
    pub seed: u64,
}

fn row(e: &ListedEntry, verdict: Verdict, strength: Strength, subject: Subject, referee: &Referee, counterexample: Option<Counterexample>) -> VerdictRow {
    let mut r = VerdictRow {
        statement: e.statement.clone(),
        promise: None,
        rung: e.rung,
        verdict,
        strength,
        subject,
        entry_points: Vec::new(),
        assumptions: e.assumptions.clone(),
        referee: referee.clone(),
        counterexample,
        bites: None,
        next: crate::forms::Next::RunTheCheck,
    };
    r.next = verdict::next(&r, e.statement.file.ends_with(".rs"), false);
    r
}

/// The verdict file of one run: one row per statement a reading names, judged ([`verdict::judged`]).
/// - a plain test that fails is its own plain test: its counterexample is the test itself;
/// - a property that fails has its minimal input, and no plain test until `replay` writes one: it reads as no
///   verdict until then;
/// - a Kani harness holds for every input up to its bound (none stated: every input of its symbolic values).
pub fn verdict_file(list: &StatementList, run: &RunReadings, pins: &Pins) -> VerdictFile {
    use std::collections::BTreeMap;
    // One map per tool, by name (the first of a name wins, as the runner printed them).
    let mut tests: BTreeMap<&str, &libtest::TestRun> = BTreeMap::new();
    run.tests.iter().for_each(|t| _ = tests.entry(t.name.as_str()).or_insert(t));
    let mut fuzz: BTreeMap<&str, &cargo_fuzz::FuzzRun> = BTreeMap::new();
    run.fuzz.iter().for_each(|(n, f)| _ = fuzz.entry(n.as_str()).or_insert(f));
    let mut harnesses: BTreeMap<&str, &kani::HarnessRun> = BTreeMap::new();
    run.kani.iter().for_each(|k| _ = harnesses.entry(k.name.as_str()).or_insert(k));
    let mut rows = Vec::new();
    for e in &list.entries {
        let name = e.statement.symbol.as_str();
        let made = match e.rung {
            Rung::Test => tests.get(name).map(|t| {
                let own = (t.verdict == Verdict::Violated).then(|| Counterexample { input_digest: e.statement.text_digest, test_path: e.statement.file.clone() });
                row(e, t.verdict, Strength::OneInput, Subject::Binary, &pins.runner, own)
            }),
            Rung::Property if cargo_fuzz::is_fuzz_target_path(&e.statement.file) => fuzz.get(name).map(|f| {
                let strength = Strength::Sample { inputs: f.runs.unwrap_or(0), seed: f.seed.unwrap_or(pins.seed) };
                row(e, f.verdict, strength, Subject::Binary, &pins.fuzzer, None)
            }),
            Rung::Property => tests.get(name).map(|t| {
                let strength = Strength::Sample { inputs: e.samples.unwrap_or(0), seed: pins.seed };
                row(e, t.verdict, strength, Subject::Binary, &pins.proptest, None)
            }),
            Rung::Specification => harnesses.get(name).map(|k| {
                let strength = e.bound.map_or(Strength::EveryInput, |bound| Strength::UpToBound { bound });
                row(e, k.verdict, strength, Subject::Source, &pins.kani, None)
            }),
            Rung::Proof => None,
        };
        rows.extend(made.map(|r| verdict::judged(&r)));
    }
    VerdictFile { rows }
}
