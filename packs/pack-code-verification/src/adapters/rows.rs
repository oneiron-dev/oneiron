//! The adapter's `run`, its last pure step: the readings of one run joined with the tree's statement list into the
//! rows of the verdict file. A statement no reading names gets no row ("not checked on this tree").
//!
//! THE JOIN IS BY THE WHOLE PATH: a reading is its statement's when the path the tool printed is the path that
//! statement is printed under (the file's modules, then the statement's own path inside the file). A printed path
//! that two statements share, or that the run printed twice, tells no statement apart: every statement of that path
//! reads `no_verdict`, never a pass handed to the wrong one.

use super::{cargo_fuzz, kani, libtest};
use crate::forms::{Counterexample, ListedEntry, Referee, Rung, StatementList, Strength, Subject, Verdict, VerdictFile, VerdictRow};
use core_pack_api::base::fingerprint::{Id, Purpose};
use std::collections::BTreeMap;

/// The purpose of the digest of a failing input as its tool printed it (proptest's minimal input, the path of
/// libFuzzer's written test unit).
pub const PURPOSE_FAILING_INPUT: Purpose = Purpose::new("verification.failing_input_as_printed");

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

/// The modules a file's items are printed under by the test runner and by Kani: below the package's `src/`, the
/// folders and the file's stem (`src/deletion/tombstone.rs`: `deletion::tombstone`); a crate's root file (`lib.rs`,
/// `main.rs`, a file of `src/bin/`, a file or a `main.rs` right under `tests/`, `benches/` or `examples/`) prints
/// none.
pub fn file_modules(file: &str) -> Vec<&str> {
    let stem = file.strip_suffix(".rs").unwrap_or(file);
    let below = |dir: &str| stem.rsplit_once(&format!("/{dir}/")).map(|(_, r)| r).or_else(|| stem.strip_prefix(&format!("{dir}/")));
    let mut parts: Vec<&str> = if let Some(rest) = below("src") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.first() == Some(&"bin") { parts[parts.len().min(2)..].to_vec() } else { parts }
    } else if let Some(rest) = ["tests", "benches", "examples"].into_iter().find_map(below) {
        rest.split('/').skip(1).collect()
    } else {
        stem.split('/').collect()
    };
    if parts.last() == Some(&"mod") || (parts.len() == 1 && ["lib", "main"].contains(&parts[0])) {
        parts.pop();
    }
    parts
}

/// The path a statement is printed under: its file's modules, then its own path inside the file. A fuzz target is
/// named by its target (the file's stem).
pub fn printed_path(e: &ListedEntry) -> String {
    if cargo_fuzz::is_fuzz_target_path(&e.statement.file) {
        return e.statement.symbol.clone();
    }
    file_modules(&e.statement.file).into_iter().chain([e.statement.symbol.as_str()]).collect::<Vec<_>>().join("::")
}

/// The tool whose output names a statement.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tool {
    Runner,
    Fuzzer,
    Kani,
}

fn tool_of(e: &ListedEntry) -> Option<Tool> {
    match e.rung {
        Rung::Property if cargo_fuzz::is_fuzz_target_path(&e.statement.file) => Some(Tool::Fuzzer),
        Rung::Test | Rung::Property => Some(Tool::Runner),
        Rung::Specification => Some(Tool::Kani),
        Rung::Proof => None,
    }
}

/// The readings of one tool by printed path: every reading of a path, so that two are seen as two.
fn by_path<'a, T>(readings: impl Iterator<Item = (&'a str, T)>) -> BTreeMap<&'a str, Vec<T>> {
    let mut map: BTreeMap<&str, Vec<T>> = BTreeMap::new();
    readings.for_each(|(path, r)| map.entry(path).or_default().push(r));
    map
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
    r.next = crate::verdict::next(&r, e.statement.file.ends_with(".rs"), false);
    r
}

/// A failing input as its tool printed it: its digest, and no plain test yet (`replay` writes it; an empty
/// `test_path` says the plain test is owed). The failure stands as `violated` with it or without it.
fn printed_input(printed: Option<&String>) -> Option<Counterexample> {
    printed.map(|p| Counterexample { input_digest: *Id::of(PURPOSE_FAILING_INPUT, &[p.as_bytes()]).as_bytes(), test_path: String::new() })
}

/// The verdict file of one run: one row per statement a reading names, judged ([`crate::verdict::judged`]).
/// - a plain test that fails is its own plain test: its counterexample is the test itself;
/// - a property that fails, a fuzz target that crashes and a harness with a counterexample are `violated`, whether
///   or not the failing input's bytes were kept; the input's digest is carried when the tool printed one;
/// - a Kani harness holds for every input up to the bound it states; with none stated the bound is the command's.
pub fn verdict_file(list: &StatementList, run: &RunReadings, pins: &Pins) -> VerdictFile {
    let tests = by_path(run.tests.iter().map(|t| (t.path.as_str(), t)));
    let fuzz = by_path(run.fuzz.iter().map(|(n, f)| (n.as_str(), f)));
    let harnesses = by_path(run.kani.iter().map(|k| (k.path.as_str(), k)));
    // How many statements each tool prints under one path.
    let mut printed: BTreeMap<(Tool, String), u32> = BTreeMap::new();
    for e in &list.entries {
        if let Some(tool) = tool_of(e) {
            *printed.entry((tool, printed_path(e))).or_default() += 1;
        }
    }
    let mut rows = Vec::new();
    for e in &list.entries {
        let Some(tool) = tool_of(e) else { continue };
        let path = printed_path(e);
        let alone = printed.get(&(tool, path.clone())) == Some(&1);
        // The one reading of this statement: `None` when no reading names its path; `Some(None)` when the path does
        // not tell one statement and one reading apart.
        fn one<'a, T: Copy>(map: &BTreeMap<&'a str, Vec<T>>, path: &str, alone: bool) -> Option<Option<T>> {
            map.get(path).map(|found| if alone && found.len() == 1 { Some(found[0]) } else { None })
        }
        let sample = |inputs, seed| Strength::Sample { inputs, seed };
        let made = match (tool, e.rung) {
            (Tool::Runner, Rung::Test) => one(&tests, &path, alone).map(|t| match t {
                Some(t) => {
                    let own = (t.verdict == Verdict::Violated).then(|| Counterexample { input_digest: e.statement.text_digest, test_path: e.statement.file.clone() });
                    row(e, t.verdict, Strength::OneInput, Subject::Binary, &pins.runner, own)
                }
                None => row(e, Verdict::NoVerdict, Strength::OneInput, Subject::Binary, &pins.runner, None),
            }),
            (Tool::Runner, _) => one(&tests, &path, alone).map(|t| {
                // A property that failed claims the inputs the run OBSERVED (the cases that passed, then the one that
                // failed), or none where it printed no count; one that holds ran the count its source configures
                // (a Cargo file that thins it is held apart: `cargo_file_changed`).
                let observed = t.filter(|t| t.verdict == Verdict::Violated).map(|t| t.successes.map_or(0, |n| n.saturating_add(1)));
                let strength = sample(observed.unwrap_or(e.samples.unwrap_or(0)), pins.seed);
                let failed = t.filter(|t| t.verdict == Verdict::Violated).and_then(|t| printed_input(t.failing_input.as_ref()));
                row(e, t.map_or(Verdict::NoVerdict, |t| t.verdict), strength, Subject::Binary, &pins.proptest, failed)
            }),
            (Tool::Fuzzer, _) => one(&fuzz, &path, alone).map(|f| {
                let strength = sample(f.and_then(|f| f.runs).unwrap_or(0), f.and_then(|f| f.seed).unwrap_or(pins.seed));
                row(e, f.map_or(Verdict::NoVerdict, |f| f.verdict), strength, Subject::Binary, &pins.fuzzer, f.and_then(|f| printed_input(f.artifact.as_ref())))
            }),
            (Tool::Kani, _) => one(&harnesses, &path, alone).map(|k| {
                let strength = e.bound.map_or(Strength::UpToTheCommandsBound, |bound| Strength::UpToBound { bound });
                row(e, k.map_or(Verdict::NoVerdict, |k| k.verdict), strength, Subject::Source, &pins.kani, None)
            }),
        };
        rows.extend(made.map(|r| crate::verdict::judged(&r)));
    }
    VerdictFile { rows }
}
