//! The life of a row: step 3's table 1.5, as three tables, because "three things move apart from
//! each other. Whether a claim is still believed. Whether it is approved. And whether a row is
//! still there." The fourth state, sealed, is worked out from lineage (see `crate::lineage`).

use core_base::register::{Invariant, Life, Row as LifeRow};
use serde::{Deserialize, Serialize};

/// Whether a claim is still believed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BeliefState {
    Believed,
    Replaced,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeliefMove {
    Replace,
    Withdraw,
}

/// Whether a claim is approved. `Written` is the table's "(a claim is written)": the moment of
/// birth, never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApprovalState {
    Written,
    Approved,
    /// Read for review and not built on.
    Proposed,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalMove {
    ApproveAtBirth,
    HoldForApproval,
    Accept,
    Reject,
}

/// Whether a row is still there, and how far its erase has come. `Born` is the moment of birth,
/// never stored. Worked out from the row, its marks and its lineage by `crate::presence`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresenceState {
    Born,
    Shown,
    Archived,
    Deleted,
    /// The table's "erase begun, purge owed".
    EraseBegun,
    /// The table's "erased, sweep owed".
    ErasedSweepOwed,
    /// The table's "erased, complete on this machine".
    ErasedCompleteOnMachine,
    /// The table's "erased, complete in the vault".
    ErasedCompleteInVault,
    /// The table's "erased, closed with a removed machine".
    ErasedClosedWithRemovedMachine,
    /// Nobody reads it, the Owner included.
    Sealed,
}

impl PresenceState {
    /// True for the states of an erase that has begun.
    pub fn is_erase(self) -> bool {
        matches!(
            self,
            PresenceState::EraseBegun
                | PresenceState::ErasedSweepOwed
                | PresenceState::ErasedCompleteOnMachine
                | PresenceState::ErasedCompleteInVault
                | PresenceState::ErasedClosedWithRemovedMachine
        )
    }
    /// How far an erase has come, in the order of table 1.5's rows: begun 1, swept owed 2,
    /// complete on a machine 3, complete in the vault 4, closed with a removed machine 5; 0 for a
    /// state that is no erase (third pass: Replica's merge of two erase marks copied this order).
    pub fn erase_order(self) -> u8 {
        match self {
            PresenceState::EraseBegun => 1,
            PresenceState::ErasedSweepOwed => 2,
            PresenceState::ErasedCompleteOnMachine => 3,
            PresenceState::ErasedCompleteInVault => 4,
            PresenceState::ErasedClosedWithRemovedMachine => 5,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceMove {
    Write,
    Seal,
    Archive,
    Restore,
    Delete,
    Redact,
    EraseBegin,
    Purge,
    Sweep,
    Confirm,
    CloseCase,
}

use ApprovalMove as AM;
use ApprovalState as AS;
use BeliefMove as BM;
use BeliefState as BS;
use PresenceMove as PM;
use PresenceState as PS;

/// A claim's belief: the rows "believed, replace" and "believed, withdraw" of table 1.5.
pub static BELIEF_LIFE: Life<BeliefState, BeliefMove> = Life {
    of: "Memory, step 3 1.5 (whether a claim is believed)",
    rows: &[
        LifeRow { from: BS::Believed, by: BM::Replace, to: BS::Replaced, keeps: &["ME-1", "ME-2"] },
        LifeRow { from: BS::Believed, by: BM::Withdraw, to: BS::Withdrawn, keeps: &["ME-1"] },
    ],
};

/// A claim's approval: the rows "(a claim is written)" and "proposed" of table 1.5.
pub static APPROVAL_LIFE: Life<ApprovalState, ApprovalMove> = Life {
    of: "Memory, step 3 1.5 (whether a claim is approved)",
    rows: &[
        LifeRow { from: AS::Written, by: AM::ApproveAtBirth, to: AS::Approved, keeps: &["ME-2"] },
        LifeRow { from: AS::Written, by: AM::HoldForApproval, to: AS::Proposed, keeps: &["ME-2"] },
        LifeRow { from: AS::Proposed, by: AM::Accept, to: AS::Approved, keeps: &[] },
        LifeRow { from: AS::Proposed, by: AM::Reject, to: AS::Rejected, keeps: &[] },
    ],
};

const ERASE_BEGIN_KEEPS: &[&str] = &["ME-3", "ME-11", "ME-12"];
const DELETE_KEEPS: &[&str] = &["ME-4", "ME-9", "ME-10", "ME-13"];

/// A row's presence: the rows "shown" to "a derived row" of table 1.5, in the table's order.
/// The last five rows are not in table 1.5; R5 and ME-13 need them.
pub static PRESENCE_LIFE: Life<PresenceState, PresenceMove> = Life {
    of: "Memory, step 3 1.5 (whether a row is still there)",
    rows: &[
        LifeRow { from: PS::Born, by: PM::Write, to: PS::Shown, keeps: &[] },
        LifeRow { from: PS::Shown, by: PM::Archive, to: PS::Archived, keeps: &["ME-9"] },
        LifeRow { from: PS::Archived, by: PM::Restore, to: PS::Shown, keeps: &["ME-9"] },
        LifeRow { from: PS::Shown, by: PM::Delete, to: PS::Deleted, keeps: DELETE_KEEPS },
        LifeRow { from: PS::Archived, by: PM::Delete, to: PS::Deleted, keeps: DELETE_KEEPS },
        LifeRow { from: PS::Shown, by: PM::EraseBegin, to: PS::EraseBegun, keeps: ERASE_BEGIN_KEEPS },
        LifeRow { from: PS::Archived, by: PM::EraseBegin, to: PS::EraseBegun, keeps: ERASE_BEGIN_KEEPS },
        LifeRow { from: PS::Deleted, by: PM::EraseBegin, to: PS::EraseBegun, keeps: ERASE_BEGIN_KEEPS },
        LifeRow { from: PS::Sealed, by: PM::EraseBegin, to: PS::EraseBegun, keeps: ERASE_BEGIN_KEEPS },
        LifeRow { from: PS::EraseBegun, by: PM::Purge, to: PS::ErasedSweepOwed, keeps: &["ME-3", "ME-5", "ME-8", "ME-12"] },
        LifeRow { from: PS::ErasedSweepOwed, by: PM::Sweep, to: PS::ErasedCompleteOnMachine, keeps: &["ME-5"] },
        LifeRow { from: PS::ErasedCompleteOnMachine, by: PM::Confirm, to: PS::ErasedCompleteOnMachine, keeps: &["ME-6"] },
        LifeRow { from: PS::ErasedCompleteOnMachine, by: PM::Confirm, to: PS::ErasedCompleteInVault, keeps: &["ME-6"] },
        LifeRow { from: PS::ErasedCompleteOnMachine, by: PM::CloseCase, to: PS::ErasedClosedWithRemovedMachine, keeps: &["ME-6"] },
        LifeRow { from: PS::Born, by: PM::Seal, to: PS::Sealed, keeps: &["ME-7", "ME-13"] },
        // TRIAL[memory-3]: not rows of table 1.5; a redaction, the seal of a row already there (R5, ME-13), the delete of a sealed row.
        LifeRow { from: PS::Shown, by: PM::Redact, to: PS::Shown, keeps: &["ME-13"] },
        LifeRow { from: PS::Archived, by: PM::Redact, to: PS::Archived, keeps: &["ME-13"] },
        LifeRow { from: PS::Shown, by: PM::Seal, to: PS::Sealed, keeps: &["ME-13"] },
        LifeRow { from: PS::Archived, by: PM::Seal, to: PS::Sealed, keeps: &["ME-13"] },
        LifeRow { from: PS::Sealed, by: PM::Delete, to: PS::Deleted, keeps: DELETE_KEEPS },
    ],
};

/// Every invariant of Memory, by step 3's id (1.5).
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "ME-1", says: "Replacing a belief never rewrites the old claim; only a correction of wording, an edge's weight and a close change in place." },
    Invariant { id: "ME-2", says: "A model's output never replaces what a person stated." },
    Invariant { id: "ME-3", says: "A mark that keeps the row from coming back is written before anything is purged: the soft mark first, the permanent mark with the purge." },
    Invariant { id: "ME-4", says: "A deleted row is never made again by something that arrives later." },
    Invariant { id: "ME-5", says: "The erase's receipt and its sweep job commit with the purge, not before it; the receipt holds none of what was erased." },
    Invariant { id: "ME-6", says: "An erase is complete in the vault only when every machine that held the bytes has confirmed; one that cannot be reached is unknown." },
    Invariant { id: "ME-7", says: "A derived row is read only where every source admits the reader; one born or arriving after its source was erased is sealed." },
    Invariant { id: "ME-8", says: "On each machine the erase removes the row from every index in the same transaction as the purge." },
    Invariant { id: "ME-9", says: "Archive is never erase, and delete is never erase: a deleted row can come back from a backup; an erased one cannot." },
    Invariant { id: "ME-10", says: "Applying a delete that was already applied changes nothing." },
    Invariant { id: "ME-11", says: "Before any act that destroys bytes, the core says whether they are recoverable elsewhere, intentionally the last, or unknown." },
    Invariant { id: "ME-12", says: "A purge that is owed is never lost: the first commit records it, and it is tried again until it lands." },
    Invariant { id: "ME-13", says: "A derived row whose source is redacted or dropped by retention is sealed in the commit that redacts or drops." },
];
