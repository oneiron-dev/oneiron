//! Who may name a line to pay from, judged from two values: the caller and the line's payer.
//!
//! The trial let a caller name any line; its Grant's maximum was looked up by the line it named,
//! so naming another payer's line found no maximum and the payer was never asked (draft.md,
//! "Defects found in the trial core", "Money leaving"). The mend: a person who can pay is asked;
//! an agent that can pay decides. Here: a caller pays from a line whose payer it is, or from a
//! line one of its Grants names; any other line answers that its payer must be asked, and
//! nothing is held.

use crate::rows::LineRow;
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use std::collections::BTreeMap;

/// The caller of an act, as the Gate proved it.
#[derive(Clone, Copy, Debug)]
pub struct Caller<'a> {
    /// The caller who acts, as proved: an agent is its own person here, not the person it works
    /// for, so an agent pays from another's line only under a Grant that names the line.
    pub person: Id,
    /// The maximum of one hold that the caller's Grants carry, line by line (the lowest per line,
    /// as Grant's judgement gathers them). A line named here was granted to the caller to pay from.
    pub maxima: &'a BTreeMap<Id, u64>,
}

/// Whether a caller may hold on a line, and the maximum that binds each of its holds there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayerVerdict {
    /// The caller is the line's payer. A maximum its Grants carry on the line still binds.
    OwnLine { maximum: Option<u64> },
    /// A Grant of the caller names this line of another payer: the caller decides, within the
    /// Grant's maximum.
    Granted { maximum: u64 },
    /// The line is another payer's and no Grant of the caller names it: that payer is asked, and
    /// nothing is held or spent until it answers.
    AskPayer { payer: Id },
}

impl PayerVerdict {
    /// The maximum of one hold, when the caller may hold at all.
    pub fn maximum(self) -> Result<Option<u64>, Refusal> {
        match self {
            PayerVerdict::OwnLine { maximum } => Ok(maximum),
            PayerVerdict::Granted { maximum } => Ok(Some(maximum)),
            PayerVerdict::AskPayer { payer } => Err(Refusal::new(
                words::PAYER_MUST_BE_ASKED,
                format!("the line's payer {payer} is not the caller and no Grant of the caller names the line; the payer is asked"),
            )),
        }
    }
}

/// Judges the caller against the line's payer. The maximum is looked up by the line named, and a
/// line that is neither the caller's own nor named by its Grants never passes without the payer.
pub fn judge_payer(caller: &Caller, line: &LineRow) -> PayerVerdict {
    let maximum = caller.maxima.get(&line.line.0).copied();
    match maximum {
        _ if line.payer == caller.person => PayerVerdict::OwnLine { maximum },
        Some(maximum) => PayerVerdict::Granted { maximum },
        None => PayerVerdict::AskPayer { payer: line.payer },
    }
}
