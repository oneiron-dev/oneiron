//! The Gate proves payer permission separately from a Grant's hold maximum.
//! A caller can name someone else's line in a Grant without the payer's consent.
//! Its maximum still binds, but only permission from the current payer lets a hold proceed.

use crate::hold::HoldRequest;
use crate::rows::LineRow;
use crate::LineId;
use core_base::fingerprint::Id;
use std::collections::BTreeMap;

/// The payers' permission the Gate proved for one caller: a line, and the payer whose word stands for
/// it. Line checks that the payer named is the line's payer now; a permission proved against another
/// payer is no permission.
pub type PayerPermission = BTreeMap<LineId, Id>;

/// The caller of an act, as the Gate proved it, with the two values the payer is judged on.
#[derive(Clone, Copy, Debug)]
pub struct Caller<'a> {
    /// The caller who acts, as proved: an agent is its own person here, not the person it works
    /// for, so an agent pays from another's line only with that payer's permission.
    pub person: Id,
    /// The lines whose payers permitted that this caller spends from them.
    pub permission: &'a PayerPermission,
    /// Limits only: the maximum of one hold that the caller's Grants carry, line by line (the
    /// lowest per line). An entry here never makes a line spendable.
    pub maxima: &'a BTreeMap<Id, u64>,
}

/// Whether a caller may hold on a line, and the maximum that binds each of its holds there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayerVerdict {
    /// The caller is the line's payer. A maximum its Grants carry on the line still binds.
    OwnLine { maximum: Option<u64> },
    /// The line's payer permitted that this caller spends from it; a maximum still binds.
    Granted { maximum: Option<u64> },
    /// The line is another payer's and that payer's permission does not stand: the payer is asked,
    /// and nothing is held or spent until it answers.
    AskPayer { payer: Id },
}

/// A hold that waits for the line's payer: the full id of the payer to ask (Check-in's ladder asks
/// it), and the hold to ask for again once it answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayerRequest {
    pub payer: Id,
    pub hold: HoldRequest,
}

/// Judges the caller against the line's payer, from the permission and the maxima handed in.
pub fn judge_payer(caller: &Caller, line: &LineRow) -> PayerVerdict {
    let maximum = caller.maxima.get(&line.line.0).copied();
    if line.payer == caller.person {
        return PayerVerdict::OwnLine { maximum };
    }
    match caller.permission.get(&line.line) {
        Some(payer) if *payer == line.payer => PayerVerdict::Granted { maximum },
        _ => PayerVerdict::AskPayer { payer: line.payer },
    }
}
