//! The pack's input and output forms (postcard), and the key of a `budget.told` row.

use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const LEFT_ARGS: Name = Name::new("budget.form.left_args");
    pub const LEFT: Name = Name::new("budget.form.left");
    pub const TELL_ARGS: Name = Name::new("budget.form.tell_args");
    pub const TOLD: Name = Name::new("budget.form.told");
}

/// `budget.left` takes nothing: the line is the one the caller's own work is paid on, never one named in the input.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftArgs {}

/// What `budget.left` answers: one read of the line (PORT of `crates/oneiron/src/dreamer_wake/legibility.rs`: what
/// is left and the limit come from ONE read, with no second signal path).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub cap: u64,
    pub held: u64,
    pub spent: u64,
    /// The cap minus held and spent, never below zero.
    pub left: u64,
}

impl Left {
    pub fn of(cap: u64, held: u64, spent: u64) -> Left {
        Left { cap, held, spent, left: cap.saturating_sub(held.saturating_add(spent)) }
    }
}

/// The line's numbers at the host moment `BudgetHit`, as the hook reads them from its point's `args`.
// NEED[G54]: the moment is in the contract and fired by nothing; this is the form the brief names (the line, its
// period, held, spent and the cap). The core's own form replaces it when G54 lands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetHit {
    /// The line's stored key, as Line names it.
    pub line: Vec<u8>,
    /// The line's period: a new period starts with no marks.
    pub period: u64,
    pub held: u64,
    pub spent: u64,
    pub cap: u64,
}

/// `budget.tell`'s arguments, put by the hook: the line, its period and the cap in force, the levels newly passed
/// (shares in percent, lowest first), whether the payer is told, the marks above the present share to remove (the cap
/// was raised) and the marks measured again at this cap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TellArgs {
    pub line: Vec<u8>,
    pub period: u64,
    pub cap: u64,
    pub passed: Vec<u8>,
    pub payer_told: bool,
    pub removed: Vec<u8>,
    pub remeasured: Vec<u8>,
}

/// What `budget.tell` answers: counts, never words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub marks_written: u32,
    pub marks_removed: u32,
}

/// A row of `budget.told`: when the level was told and to whom (by role, no name), and the cap it was measured
/// against, so that a hold given back tells nothing again and a raised cap does (the trial's `climb` kept it too).
// CHOICE[cap-in-mark]: the brief says "no amount"; the cap is the one number sentences 2 and 3 need together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TellRow {
    pub at: Moment,
    pub cap: u64,
    pub agent_told: bool,
    pub payer_told: bool,
}

/// The prefix of one line's marks in one period: postcard of (line, period), which is prefix-free (a byte string
/// carries its length, a number is a varint), so one line's prefix never takes in another line's rows.
pub fn period_prefix(line: &[u8], period: u64) -> Vec<u8> {
    postcard::to_allocvec(&(line, period)).expect("a byte string and a number encode")
}

/// The key of a mark: the line, the period, then the level's share in percent.
pub fn told_key(line: &[u8], period: u64, share: u8) -> RowKey {
    let mut key = period_prefix(line, period);
    key.push(share);
    RowKey::new(crate::kinds::TABLE_TOLD, key)
}
