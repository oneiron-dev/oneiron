//! The verdict file: read strictly, and judged by the rules a row cannot talk its way past.

use crate::audit;
use crate::direction::{ASSUMPTIONS_AT_MOST, STATEMENTS_AT_MOST, TEXT_BYTES_AT_MOST};
use crate::forms::{Next, Rung, VerdictFile, VerdictRow, Verdict};

/// Why a verdict file does not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileUnreadable {
    NotTheForm,
    TrailingBytes,
    OverACeiling,
}

/// Reads a verdict file strictly: the whole bytes and every ceiling.
pub fn read_file(bytes: &[u8]) -> Result<VerdictFile, FileUnreadable> {
    let (file, rest) = postcard::take_from_bytes::<VerdictFile>(bytes).map_err(|_| FileUnreadable::NotTheForm)?;
    if !rest.is_empty() {
        return Err(FileUnreadable::TrailingBytes);
    }
    let long = |t: &String| t.len() > TEXT_BYTES_AT_MOST;
    let over = file.rows.len() > STATEMENTS_AT_MOST
        || file.rows.iter().any(|r| {
            r.assumptions.len() > ASSUMPTIONS_AT_MOST
                || r.entry_points.len() > ASSUMPTIONS_AT_MOST
                || r.assumptions.iter().chain(&r.entry_points).chain([&r.statement.file, &r.statement.symbol, &r.referee.tool, &r.referee.version]).any(long)
        });
    if over {
        return Err(FileUnreadable::OverACeiling);
    }
    Ok(file)
}

/// The row as it stands after the rules no adapter can talk past:
/// - a proof (rung 4) with any gap (`sorry`, `admit`, `Admitted`) is no `holds`: it is no verdict.
///
/// A FAILURE IS A FAILURE: nothing here judges a `violated` down. A failed property, a fuzz crash and a prover's
/// counterexample are `violated` whether or not the failing input's bytes were kept; the plain test that replays it
/// is owed apart from the verdict ([`plain_test_owed`]).
pub fn judged(row: &VerdictRow) -> VerdictRow {
    let mut row = row.clone();
    let gap = row.rung == Rung::Proof && row.assumptions.iter().any(|a| audit::is_proof_gap(a));
    if row.verdict == Verdict::Holds && gap {
        row.verdict = Verdict::NoVerdict;
    }
    row
}

/// True for a failure whose plain test `replay` has not written yet (no counterexample, or one with no test path).
pub fn plain_test_owed(row: &VerdictRow) -> bool {
    row.verdict == Verdict::Violated && row.counterexample.as_ref().is_none_or(|c| c.test_path.is_empty())
}

/// The one step open from where the row stands (the design, part 3.3). `rust` and `autoharness`: Kani's
/// autoharness is offered for a Rust property that holds when `verification.offer.autoharness` is on.
pub fn next(row: &VerdictRow, rust: bool, autoharness: bool) -> Next {
    match row.verdict {
        Verdict::Violated => Next::FixOrCorrect,
        // No verdict at rung 1 has no rung below it: the check is run again.
        Verdict::NoVerdict => row.rung.down().map_or(Next::RunTheCheck, Next::StepDownTo),
        Verdict::Error => Next::MendTheChecker,
        Verdict::Holds => {
            if row.bites.is_some_and(|b| b.tried > 0 && b.caught == 0) {
                return Next::SayMore;
            }
            match row.rung.up() {
                None => Next::RemoveAnAssumption,
                Some(Rung::Specification) if rust && autoharness => Next::Autoharness,
                Some(up) => Next::RaiseTo(up),
            }
        }
    }
}
