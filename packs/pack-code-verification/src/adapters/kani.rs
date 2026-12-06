//! Kani (rung 3, a bounded search): a `#[kani::proof]` harness is a specification; its bound is the
//! `#[kani::unwind(N)]` in its header (none: the command's or the package's own, outside the statement); its assumptions are its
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
    /// The whole path Kani printed (`deletion::tombstone_kani::proofs::tombstone_outlives_its_row`).
    pub path: String,
    pub verdict: crate::forms::Verdict,
    /// Every failed check was an unwinding assertion: the bound was too small to decide; it is no verdict, never a
    /// counterexample. A failed check of any other kind is a counterexample inside the bound: `violated`.
    pub bound_too_small: bool,
}

/// Every harness of a run: `Checking harness <path>...` opens one; its `VERIFICATION:- SUCCESSFUL` or
/// `VERIFICATION:- FAILED` line ends it. A failed check is read as Kani prints it, in a check's block on two lines
/// (`- Status: FAILURE`, then `- Description: "<what>"`) and in the summary (`Failed Checks: <what>`).
pub fn read(output: &str) -> Vec<HarnessRun> {
    use crate::forms::Verdict;
    let mut runs: Vec<HarnessRun> = Vec::new();
    // Of the harness being read: a check's status line said FAILURE; failed unwinding assertions; other failed checks.
    let (mut failure, mut unwinding, mut other) = (false, 0u32, 0u32);
    for line in output.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Checking harness ") {
            runs.push(HarnessRun { path: rest.trim_end_matches("...").to_owned(), verdict: Verdict::NoVerdict, bound_too_small: false });
            (failure, unwinding, other) = (false, 0, 0);
            continue;
        }
        let Some(run) = runs.last_mut() else { continue };
        let failed_check = if let Some(status) = line.strip_prefix("- Status:") {
            failure = status.trim() == "FAILURE";
            None
        } else if let Some(what) = line.strip_prefix("- Description:") {
            std::mem::take(&mut failure).then_some(what)
        } else {
            line.strip_prefix("Failed Checks:")
        };
        if let Some(what) = failed_check {
            if what.contains("unwinding assertion") { unwinding += 1 } else { other += 1 }
        }
        // A `#[kani::should_panic]` harness adds a parenthesis to its verdict line. Any line that starts as a failure
        // is one; a success is read only in the two forms known (any other suffix stays `NoVerdict`, never `Holds`).
        if line == "VERIFICATION:- SUCCESSFUL" || line == "VERIFICATION:- SUCCESSFUL (encountered one or more panics as expected)" {
            run.verdict = Verdict::Holds;
        } else if line.starts_with("VERIFICATION:- FAILED") {
            run.bound_too_small = unwinding > 0 && other == 0;
            run.verdict = if run.bound_too_small { Verdict::NoVerdict } else { Verdict::Violated };
        }
    }
    runs
}
