//! The life of one act: step 3, part 1.17, as a table. Every move in `call.rs`, `tick.rs` and
//! `effect.rs` passes `GATE_LIFE.go` before it builds its commit.

use core_base::register::{Invariant, Life, Row};

/// The states of one act (step 3, 1.17).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActState {
    /// Called (`call`), not judged yet.
    Called,
    Refused,
    /// Judged: the act goes on.
    Go,
    /// It waits for an ask; the held act and its ask are rows.
    Held,
    Dropped,
    Applied,
    /// The body's batch no longer matches the vault.
    Stale,
    /// The effect leaves the Store: the answer is bound and the intent journalled.
    IntentWritten,
    Sent,
    Failed,
    /// An intent with no outcome and no live try: it cannot be told from a send that left.
    Unknown,
    Closed,
}

/// The moves of one act (step 3, 1.17).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActMove {
    ProveAndJudge,
    /// The body answered that it waits on a held inner act (`core_pack_api::Answer::waits_on`).
    WaitOnInner,
    Resume,
    Drop,
    ApplyBatch,
    RefuseStale,
    BindAndJournal,
    Send,
    /// Found at `open` or at `tick` with no outcome and no live try.
    CrashAfterIntent,
    RecordOutcome,
    LookUp,
    SendAgainOrAsk,
}

pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "GA-1", says: "No change to the vault without its receipt, in one commit; a refusal and a drop leave a receipt and change nothing the act asked for." },
    Invariant { id: "GA-2", says: "The power is live at the moment of the write, not only at the call." },
    Invariant { id: "GA-3", says: "The same act sent again after it was applied gives the first answer and writes nothing; the same id with a different request is refused." },
    Invariant { id: "GA-4", says: "A held act is admitted at most once, and only for the exact effect that was asked about." },
    Invariant { id: "GA-5", says: "An effect outside the vault whose outcome is unknown is never sent again blindly." },
    Invariant { id: "GA-6", says: "A batch whose expectations no longer hold is refused, not merged." },
    Invariant { id: "GA-7", says: "(moved to Line: LN-3 and LN-4.)" },
    Invariant { id: "GA-8", says: "A read never waits for an ask." },
    Invariant { id: "GA-9", says: "An answer bound to an act is spent by no other act; after a crash between bind and outcome the act is never started again by itself." },
    Invariant { id: "GA-10", says: "On a copy that has not joined, call lets no send leave and tick claims no work that came with the image." },
];

use ActMove as M;
use ActState as S;

pub static GATE_LIFE: Life<ActState, ActMove> = Life {
    of: "Gate, step 3 1.17: the life of one act",
    rows: &[
        Row { from: S::Called, by: M::ProveAndJudge, to: S::Refused, keeps: &["GA-1"] },
        Row { from: S::Called, by: M::ProveAndJudge, to: S::Go, keeps: &["GA-8", "GA-10"] },
        Row { from: S::Called, by: M::ProveAndJudge, to: S::Held, keeps: &["GA-1"] },
        Row { from: S::Go, by: M::WaitOnInner, to: S::Held, keeps: &["GA-1"] },
        Row { from: S::Held, by: M::Resume, to: S::Go, keeps: &["GA-4"] },
        Row { from: S::Held, by: M::Drop, to: S::Dropped, keeps: &["GA-1"] },
        Row { from: S::Go, by: M::ApplyBatch, to: S::Applied, keeps: &["GA-1", "GA-2", "GA-3", "GA-4"] },
        Row { from: S::Go, by: M::ApplyBatch, to: S::Stale, keeps: &["GA-6"] },
        Row { from: S::Stale, by: M::RefuseStale, to: S::Refused, keeps: &["GA-1", "GA-6"] },
        Row { from: S::Go, by: M::BindAndJournal, to: S::IntentWritten, keeps: &["GA-1", "GA-9"] },
        Row { from: S::IntentWritten, by: M::Send, to: S::Sent, keeps: &["GA-10"] },
        Row { from: S::IntentWritten, by: M::Send, to: S::Failed, keeps: &["GA-10"] },
        Row { from: S::IntentWritten, by: M::Send, to: S::Unknown, keeps: &["GA-5"] },
        Row { from: S::IntentWritten, by: M::CrashAfterIntent, to: S::Unknown, keeps: &["GA-9"] },
        Row { from: S::Sent, by: M::RecordOutcome, to: S::Closed, keeps: &["GA-1", "GA-9"] },
        Row { from: S::Failed, by: M::RecordOutcome, to: S::Closed, keeps: &["GA-1", "GA-9"] },
        Row { from: S::Unknown, by: M::LookUp, to: S::Sent, keeps: &["GA-5"] },
        Row { from: S::Unknown, by: M::LookUp, to: S::IntentWritten, keeps: &["GA-5"] },
        Row { from: S::Unknown, by: M::LookUp, to: S::Unknown, keeps: &["GA-5"] },
        Row { from: S::Unknown, by: M::SendAgainOrAsk, to: S::IntentWritten, keeps: &["GA-5"] },
        Row { from: S::Unknown, by: M::RecordOutcome, to: S::Closed, keeps: &["GA-5", "GA-9"] },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_no_fault_of_form() {
        assert!(GATE_LIFE.faults(INVARIANTS).is_empty());
    }

    #[test]
    fn a_refused_and_a_closed_act_go_nowhere() {
        for end in [S::Refused, S::Dropped, S::Applied, S::Closed] {
            assert!(GATE_LIFE.is_end(end));
        }
        assert!(GATE_LIFE.go(S::Refused, M::ApplyBatch, S::Applied).is_err());
        assert!(GATE_LIFE.go(S::Held, M::ApplyBatch, S::Applied).is_err(), "a held act is applied only after resume");
    }
}
