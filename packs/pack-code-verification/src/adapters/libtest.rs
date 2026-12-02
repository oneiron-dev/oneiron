//! The test runner's own output (`cargo test`, libtest's plain format), for plain tests (rung 1, a runner) and
//! proptest's properties (rung 2, a sampler), read from the lines the runner prints:
//! `test <path>::<name> ... ok | FAILED | ignored` (`<path> - should panic` for a test that must panic), and for a
//! property that failed, proptest's panic text `Test failed: <why>; minimal failing input: <input>` and its count
//! `successes: <n>` in the test's captured output.

use crate::forms::Verdict;

/// One test as the run printed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestRun {
    /// The whole path the runner printed (`frame::tests::roundtrip`): a reading is joined to its statement by it,
    /// never by its last segment.
    pub path: String,
    pub verdict: Verdict,
    /// proptest's minimal failing input, when the property failed and printed one.
    pub failing_input: Option<String>,
    /// The cases that passed before the failure, as proptest printed them (`successes: <n>`): what the run
    /// observed, not the count the source configures.
    pub successes: Option<u64>,
}

/// Every test line of a run, in the order printed. An ignored test ran no check: it is no verdict.
pub fn read(output: &str) -> Vec<TestRun> {
    let mut runs: Vec<TestRun> = Vec::new();
    // The last result of each path: the captured output after the results explains that one.
    let mut by_path: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut section: Option<usize> = None;
    for line in output.lines() {
        if let Some((path, result)) = line.strip_prefix("test ").and_then(|rest| rest.rsplit_once(" ... ")) {
            let verdict = match result.trim() {
                "ok" => Verdict::Holds,
                "FAILED" => Verdict::Violated,
                r if r.starts_with("ignored") => Verdict::NoVerdict,
                _ => continue,
            };
            let path = path.trim().trim_end_matches(" - should panic").to_owned();
            by_path.insert(path.clone(), runs.len());
            runs.push(TestRun { path, verdict, failing_input: None, successes: None });
        } else if let Some(path) = line.strip_prefix("---- ").and_then(|l| l.strip_suffix(" stdout ----")) {
            section = by_path.get(path).copied();
        } else if let (Some(at), Some((_, input))) = (section, line.split_once("minimal failing input: ")) {
            runs[at].failing_input = Some(input.trim().to_owned());
        } else if let (Some(at), Some(count)) = (section, line.trim().strip_prefix("successes: ")) {
            runs[at].successes = count.trim().parse().ok();
        }
    }
    runs
}
