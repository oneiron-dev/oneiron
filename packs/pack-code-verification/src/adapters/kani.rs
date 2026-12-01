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
