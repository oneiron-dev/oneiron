//! What is true of a line and of a lease, read from the core and never from a row of a pack.

use crate::not_built;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::Gate;
use core_gate::types::Times;
use core_line::{LineId, Unit};
use core_rows::scope::{Moment, Place};
use forms_compute::{LineRef, MeterLink};

/// Which lines are asked about: those of one place, or some of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedQuery {
    pub place: Place,
    /// Empty: every line of the place.
    pub lines: Vec<LineRef>,
}

/// One line as the core holds it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineStands {
    pub line: LineId,
    pub unit: Unit,
    pub payer: Id,
    pub issuer: Id,
    pub generation: u64,
    /// `None`: no cap is in force, and nothing is admitted on it.
    pub cap: Option<u64>,
    pub held: u64,
    pub spent: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthoritativeView {
    pub at: Moment,
    pub lines: Vec<LineStands>,
    /// The holds that stand open for a lease.
    pub open: Vec<MeterLink>,
}

/// A provider's final word on one lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEvidence {
    /// It posted the charge.
    Posted { evidence: Id, amount: u64 },
    /// It posts none: the time by its own clock, at the pinned tariff.
    Clocked { evidence: Id, billed_ms: u64 },
    /// The create surely never left, or made nothing.
    NeverMade { evidence: Id },
}

pub fn inspect(
    _gate: &Gate,
    _query: ScopedQuery,
    _times: Times,
) -> Result<AuthoritativeView, Refusal> {
    Err(not_built("the reading of the lines"))
}
