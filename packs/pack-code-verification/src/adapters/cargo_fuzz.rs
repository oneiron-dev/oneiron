//! cargo-fuzz (rung 2, a sampler): a file under `fuzz/fuzz_targets/` that holds `fuzz_target!(` is one property,
//! "this never crashes", named by the file's stem. Its sample count is the replayed corpus's, which the command
//! pins (none in the file).

use super::entry;
use crate::forms::{ListedEntry, Rung};

/// True for a path of cargo-fuzz's own layout.
pub fn is_fuzz_target_path(path: &str) -> bool {
    path.starts_with("fuzz/fuzz_targets/") || path.contains("/fuzz/fuzz_targets/")
}

pub fn list(path: &str, text: &str) -> Vec<ListedEntry> {
    let Some(at) = text.lines().position(|l| l.trim_start().starts_with("fuzz_target!(")) else { return Vec::new() };
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".rs");
    vec![entry(path, at, stem, text, Rung::Property)]
}

/// One replay or run of a fuzz target, read from libFuzzer's own lines: `INFO: Seed: N`, `Done N runs in S
/// second(s)`, and on a crash `Test unit written to <path>` (the failing input).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzRun {
    pub verdict: crate::forms::Verdict,
    pub runs: Option<u64>,
    pub seed: Option<u64>,
    /// Where libFuzzer wrote the failing input.
    pub artifact: Option<String>,
}

fn number_after(line: &str, marker: &str) -> Option<u64> {
    let rest = line.split_once(marker)?.1.trim_start();
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// The run's verdict: a written test unit is `violated`; `Done N runs` with no crash is `holds` for that sample; an
/// output with neither is no verdict (the run was cut).
pub fn read(output: &str) -> FuzzRun {
    let mut run = FuzzRun { verdict: crate::forms::Verdict::NoVerdict, runs: None, seed: None, artifact: None };
    for line in output.lines() {
        if let Some(seed) = number_after(line, "INFO: Seed:") {
            run.seed = Some(seed);
        } else if line.starts_with("Done ") {
            run.runs = number_after(line, "Done ");
        } else if let Some((_, path)) = line.split_once("Test unit written to ") {
            run.artifact = Some(path.trim().to_owned());
        }
    }
    run.verdict = match (&run.artifact, run.runs) {
        (Some(_), _) => crate::forms::Verdict::Violated,
        (None, Some(_)) => crate::forms::Verdict::Holds,
        (None, None) => crate::forms::Verdict::NoVerdict,
    };
    run
}
