//! The test runner's own output (`cargo test`, libtest's plain format), for plain tests (rung 1, a runner) and
//! proptest's properties (rung 2, a sampler), read from the lines the runner prints:
//! `test <path>::<name> ... ok | FAILED | ignored`, and for a property that failed, proptest's panic text
//! `Test failed: <why>; minimal failing input: <input>` in the test's captured output.

use crate::forms::Verdict;

/// One test as the run printed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestRun {
    /// The function's name (the last segment of the printed path).
    pub name: String,
    pub verdict: Verdict,
    /// proptest's minimal failing input, when the property failed and printed one.
    pub failing_input: Option<String>,
}

/// Every test line of a run, in the order printed. An ignored test ran no check: it is no verdict.
pub fn read(output: &str) -> Vec<TestRun> {
    let mut runs: Vec<TestRun> = Vec::new();
    // The last result of each name, by name: the captured output after the results explains that one.
    let mut by_name: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut section: Option<usize> = None;
    for line in output.lines() {
        if let Some((path, result)) = line.strip_prefix("test ").and_then(|rest| rest.rsplit_once(" ... ")) {
            let verdict = match result.trim() {
                "ok" => Verdict::Holds,
                "FAILED" => Verdict::Violated,
                r if r.starts_with("ignored") => Verdict::NoVerdict,
                _ => continue,
            };
            let name = path.rsplit("::").next().unwrap_or(path).to_owned();
            by_name.insert(name.clone(), runs.len());
            runs.push(TestRun { name, verdict, failing_input: None });
        } else if let Some(name) = line.strip_prefix("---- ").and_then(|l| l.strip_suffix(" stdout ----")) {
            section = by_name.get(name.rsplit("::").next().unwrap_or(name)).copied();
        } else if let (Some(at), Some((_, input))) = (section, line.split_once("minimal failing input: ")) {
            runs[at].failing_input = Some(input.trim().to_owned());
        }
    }
    runs
}
