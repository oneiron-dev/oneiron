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
    let mut section: Option<String> = None;
    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("test ") {
            if let Some((path, result)) = rest.rsplit_once(" ... ") {
                let verdict = match result.trim() {
                    "ok" => Verdict::Holds,
                    "FAILED" => Verdict::Violated,
                    r if r.starts_with("ignored") => Verdict::NoVerdict,
                    _ => continue,
                };
                let name = path.rsplit("::").next().unwrap_or(path).to_owned();
                runs.push(TestRun { name, verdict, failing_input: None });
                continue;
            }
        }
        if let Some(name) = line.strip_prefix("---- ").and_then(|l| l.strip_suffix(" stdout ----")) {
            section = Some(name.rsplit("::").next().unwrap_or(name).to_owned());
        } else if let (Some(name), Some((_, input))) = (&section, line.split_once("minimal failing input: ")) {
            if let Some(run) = runs.iter_mut().find(|r| &r.name == name) {
                run.failing_input = Some(input.trim().to_owned());
            }
        }
    }
    runs
}
