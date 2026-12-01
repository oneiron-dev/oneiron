//! Kani (rung 3, a bounded search): a `#[kani::proof]` harness is a specification; its bound is the
//! `#[kani::unwind(N)]` in its header (none: Kani unwinds without a bound); its assumptions are its
//! `kani::assume(..)` calls and its `#[kani::stub(..)]` stubs, as the harness's text holds them.

/// The bound a header line states: `#[kani::unwind(N)]`.
pub fn unwind_bound(line: &str) -> Option<u64> {
    let rest = line.strip_prefix("#[kani::unwind(")?;
    rest.split(')').next()?.trim().replace('_', "").parse().ok()
}

/// A stub a header line states: `#[kani::stub(original, replacement)]`, as `kani::stub original -> replacement`.
pub fn stub(line: &str) -> Option<String> {
    let rest = line.strip_prefix("#[kani::stub(")?;
    let inner = rest.rsplit_once(")]").map_or(rest, |(i, _)| i);
    let (from, to) = inner.split_once(',')?;
    Some(format!("kani::stub {} -> {}", from.trim(), to.trim()))
}

/// The assumptions a line of a harness's body states: each `kani::assume(<condition>)`.
pub fn assumptions(line: &str) -> Vec<String> {
    let cond = |after: &str| after.split_once(");").map_or(after, |(c, _)| c).trim().to_owned();
    line.split("kani::assume(").skip(1).map(|after| format!("kani::assume({})", cond(after))).collect()
}

/// One harness as Kani's run printed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HarnessRun {
    pub name: String,
    pub verdict: crate::forms::Verdict,
    /// An unwinding assertion failed: the bound was too small to decide; it is no verdict, never a counterexample.
    pub bound_too_small: bool,
}

/// Every harness of a run: `Checking harness <path>::<name>...` opens one; its `VERIFICATION:- SUCCESSFUL` or
/// `VERIFICATION:- FAILED` line ends it; an `unwinding assertion` check that failed makes a failure no verdict.
pub fn read(output: &str) -> Vec<HarnessRun> {
    use crate::forms::Verdict;
    let mut runs: Vec<HarnessRun> = Vec::new();
    for line in output.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Checking harness ") {
            let path = rest.trim_end_matches("...");
            let name = path.rsplit("::").next().unwrap_or(path).to_owned();
            runs.push(HarnessRun { name, verdict: Verdict::NoVerdict, bound_too_small: false });
        } else if let Some(run) = runs.last_mut() {
            if line.contains("unwinding assertion") && line.contains("FAILURE") {
                run.bound_too_small = true;
            } else if line == "VERIFICATION:- SUCCESSFUL" {
                run.verdict = Verdict::Holds;
            } else if line == "VERIFICATION:- FAILED" {
                run.verdict = if run.bound_too_small { Verdict::NoVerdict } else { Verdict::Violated };
            }
        }
    }
    runs
}
