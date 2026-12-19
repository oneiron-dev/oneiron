//! The pack's input and output forms (postcard), the key of a `budget.told` row and the key of a
//! `budget.limits` row.

use crate::policy::{Change, Entry, Snapshot};
use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verb's declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    /// The core's frame of a try of the work `budget.tell`, whose bytes are a [`super::TellArgs`].
    pub const TELL_ARGS: Name = Name::new("budget.form.tell_args");
    pub const TOLD: Name = Name::new("budget.form.told");
    /// The input of `budget.limits.change`: a [`crate::policy::Change`] as it is, no field added.
    pub const LIMITS_CHANGE: Name = Name::new("budget.form.limits_change");
    /// The output of `budget.limits.change`: the [`crate::policy::Entry`] the vault keeps.
    pub const LIMITS_ENTRY: Name = Name::new("budget.form.limits_entry");
    /// The input of `budget.limits.read`: nothing (`()`).
    pub const NOTHING: Name = Name::new("budget.form.nothing");
    /// The output of `budget.limits.read`: the [`crate::policy::Snapshot`] of every entry kept.
    pub const LIMITS_SNAPSHOT: Name = Name::new("budget.form.limits_snapshot");
}

/// Every form the pack's verbs name, once each, with its Rust type (the FormWalker seam): the door
/// reads the arguments of a verb as JSON text through them.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<TellArgs>(names::TELL_ARGS);
    w.form::<Told>(names::TOLD);
    w.form::<Change>(names::LIMITS_CHANGE);
    w.form::<Entry>(names::LIMITS_ENTRY);
    w.form::<()>(names::NOTHING);
    w.form::<Snapshot>(names::LIMITS_SNAPSHOT);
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

/// Which of the pack's words a telling gives the agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Said {
    /// A level with no words (the old `Silent50`), or one that tells nobody.
    #[default]
    Nothing,
    Plan,
    Land,
}

impl Said {
    /// The words, as the hook's note gives them.
    pub fn text(self) -> Option<&'static str> {
        match self {
            Said::Nothing => None,
            Said::Plan => Some(crate::texts::PLAN),
            Said::Land => Some(crate::texts::LAND),
        }
    }

    /// The word the receipt of the telling ends in.
    pub fn receipt(self) -> Name {
        match self {
            Said::Nothing => crate::receipts::TOLD,
            Said::Plan => crate::receipts::PLAN,
            Said::Land => crate::receipts::LAND,
        }
    }
}

/// One level newly passed: its share of the cap in percent, and who it tells.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passed {
    pub share: u8,
    /// This level's words are the ones the hook gave the agent (of two levels passed in one step, the higher one's).
    pub agent_told: bool,
    /// The level tells the payer.
    pub payer_owed: bool,
}

/// The bytes of one piece of the work `budget.tell`, made by the hook: the line, its period and the cap in force, the
/// levels newly passed (lowest first, no share twice) and the words the hook gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TellArgs {
    pub line: Vec<u8>,
    pub period: u64,
    pub cap: u64,
    pub passed: Vec<Passed>,
    pub said: Said,
}

/// What `budget.tell` answers: a count, never words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub marks_written: u32,
}

/// A row of `budget.told`: when the level was told and to whom (by role, no name). The line, the period, the cap
/// and the level are its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TellRow {
    pub at: Moment,
    pub agent_told: bool,
    /// The level tells the payer and the notice is OWED: no notice that is no ask has a form yet.
    // NEED[G84]: when the notice leaves in the tell's own commit, a field `payer_told` says so.
    pub payer_owed: bool,
}

/// The prefix of the marks of one line in one period under one cap: postcard of (line, period, cap), which is
/// prefix-free (a byte string carries its length, a number is a varint), so it takes in no row of another line,
/// period or cap. A mark names the cap it was told under: a changed cap starts with no marks and deletes none, so
/// the same rows give the same state on every machine.
// CHOICE[cap-in-mark]: the brief says "no amount"; the cap is the one number sentences 2 and 3 need together.
pub fn cap_prefix(line: &[u8], period: u64, cap: u64) -> Vec<u8> {
    postcard::to_allocvec(&(line, period, cap)).expect("a byte string and two numbers encode")
}

/// The key of a mark: the line, the period, the cap, then the level's share in percent.
pub fn told_key(line: &[u8], period: u64, cap: u64, share: u8) -> RowKey {
    let mut key = cap_prefix(line, period, cap);
    key.push(share);
    RowKey::new(crate::kinds::TABLE_TOLD, key)
}

/// The key of the entry at `index` of the history of `budget.limits`: the index in eight bytes,
/// big-endian, so that the table's key order is the order the entries were accepted in, whatever
/// their acts' ids.
pub fn limits_key(index: u64) -> RowKey {
    RowKey::new(crate::kinds::TABLE_LIMITS, index.to_be_bytes().to_vec())
}
