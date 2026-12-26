//! Notion 16: **Run** (DESIGN.md 3.15; step 2, 5.1 row 16 and seam 6; step 3, 1.14).
//!
//! The one decision it hides: how it is known that a piece of work is taken, by whom, and when
//! that claim ends: the claim, its lease, the journal on the machine that runs it, and the wait
//! that wakes on the matching signal.
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`WorkId`],
//! [`TryId`], [`SpawnParent`].
//!
//! Two halves, as the docs split a run (step 3 1.14; ARCH-0067 section 6):
//! - **who is doing what travels**: the work's row ([`WorkRow`]) names its one executor, the
//!   executor's lease end and the fence number, the kind's "may be taken again", and the status
//!   of its latest try. Its moves are step 3's first table, [`EXECUTOR_LIFE`] (`executor.rs`),
//!   with [`settle`] for two copies that meet (RN-12) and [`may_act`], the fence check before
//!   every effect outside the vault (RN-13);
//! - **the claim, the lease and the journal stay on the executor's machine**: a try
//!   ([`TryRow`]), its "started" journal, its ready entry, its wait, what its view served it.
//!   Their moves are step 3's second table, [`TRY_LIFE`] (`tries.rs`).
//!
//! Also here: the run's record of seam 6 (`record.rs`: [`RunRecord`], [`read_spawn_parent`],
//! what the view served); the wait that wakes on the matching signal (`wait.rs`: [`waking`]);
//! the join with the Schedule (`due.rs`: [`claim_due`], [`answer_for_schedule`]).
//!
//! Every move reads a view and values and answers with a `Batch`; nothing here writes, reads a
//! clock or starts anything (step 2, 4.1). Time arrives as a `Moment` on this machine's
//! recording clock, inside [`Here`].
//!
//! Second pass (`NOTES.md`, "Second pass"): one batch for the claim and the start
//! (`one_commit.rs`: [`claim_and_start`], [`enqueue_and_start`]; [`claim_due_and_start`],
//! [`close_and_answer`]); a next try after an unknown outcome (`unknown.rs`:
//! [`next_try_after_unknown`], [`outcome_unknown`]); the work of a started occurrence
//! (`occurrence.rs`: [`work_of_occurrence`], [`started_work`], [`answer_for_started`]); Run's
//! Setting keys (`settings.rs`: [`keys`]); the paid claim's one rule (`paid.rs`:
//! [`may_claim_paid`]); the signed end (`signed.rs`: [`check_signed_end`], [`end_signed`]); the two
//! crash cases by the table (`recovery.rs`); dropping what a try was served ([`drop_served`]).
//!
//! Core wave: read coverage (`read_coverage.rs`); what the Gate hands in at a close
//! (`closing.rs`: [`close_read`], [`close_timed`]); the index of open tries ([`open_tries`]); the
//! run tree (`tree.rs`: [`run_tree`], [`children_of`]). Every row is written in the stored form
//! (`rows.rs`: one writer, one reader).
//!
//! Not here (packs): what a job is (workloads, work orders), agents' turns, budget.

use core_base::fingerprint::Id;
use core_base::register::{Invariant, Life, Name, Row as LifeRow};
use core_machine::MachineId;
use core_rows::replica::CopyState;
use core_rows::scope::Moment;
use core_rows::store::KindDecl;
use core_rows::store::kinds::{OverLive, Shape};
use serde::{Deserialize, Serialize};

pub mod activity;
mod closing;
mod due;
mod executor;
mod occurrence;
mod one_commit;
mod owed;
mod pack_work;
mod paid;
mod read_coverage;
mod record;
mod recovery;
mod rows;
mod settings;
mod signed;
mod tree;
mod tries;
mod unknown;
mod wait;

#[cfg(test)]
mod tests;

pub use closing::close_timed;
pub use due::{
    DueClaim, DueStart, ScheduleAnswer, answer_for_schedule, came_with_image, claim_due,
    claim_due_and_start, claimable_here, may_claim, may_claim_here, schedule_answer_batch,
    work_of_due,
};
pub use executor::{
    Home, executor_state, fence_check, give_up, latest_try_stands, may_act, may_act_here,
    renew_executor, settle, stand_down, stood_down, take_again, take_again_as, take_over,
    take_over_as,
};
pub use occurrence::{
    StartedOccurrence, answer_for_started, close_and_answer, started_occurrence, started_work,
    work_of_occurrence,
};
pub use one_commit::{claim_and_start, enqueue_and_start};
pub use owed::{
    KIND_OUTCOME_OWED_WORK, LetGo, OwedOutcome, deliver_outcome, let_go_asked, let_outcome_go,
    outcome_delivered, outcome_no_longer_owed, outcomes_owed, owe_outcome, owed_work,
};
pub use pack_work::{
    CAUSE_TRY_AGAIN, KIND_PACK_WORK, NewPackWork, PackTryEnd, PackWorkRow, TABLE_PACK_WORK,
    enqueue_pack_work, enqueue_pack_work_about, pack_try_ended, pack_work_ended, pack_work_erased,
    pack_work_id, pack_work_left_behind, pack_work_not_asked_again, pack_work_queued,
    read_pack_work,
};
pub use paid::{PaidTry, hold_for, may_claim_paid};
pub use read_coverage::{
    Asked, Parts, ReadCoverage, ReadUnit, close_read, read_coverage_key, read_coverage_of,
};
pub use record::{
    Served, ServedNeed, drop_served, keep_made_with, line_of_tries, own_row, owned_rows,
    read_spawn_parent, record_served, renewals, served,
};
pub use recovery::{reclaim_unstarted, recover_after_restart, take_again_unconfirmed};
pub use rows::{
    ClosedAs, EndHow, Executor, Holder, JournalEntry, NewWork, RunRecord, StartedUnder, TriedAgain,
    TryRef, TryRow, TryStatus, WorkKind, WorkOutcome, WorkRow, made_with_so_far, open_try_of,
    read_try, read_work, try_id_of, try_key, work_body, work_key,
};
pub use settings::{
    KEY_LEASE_MS, KEY_TAKE_OVER_WAIT_MS, LEASE_MS_DEFAULT, TAKE_OVER_WAIT_MS_DEFAULT, keys,
    lease_ms_of, take_over_wait, take_over_wait_ms_of,
};
pub use signed::{
    EndClaim, EndVerdict, SignedEnd, arriving_end_carried, check_signed_end, confirm_signed,
    end_signed,
};
pub use tree::{RunTree, children_of, run_tree};
pub use tries::{
    Asker, GrantNow, Landing, Started, after_restart, cancel, claim, claim_under_grant, confirm,
    end, enqueue, give_back, grant_rechecked, hold_settled, lease_over, next_try, open_tries, park,
    ready, renew, result_lands, revoke, settled_in, start, stop_confirmed, tries_with_a_hold,
    wake_held_by, write_off,
};
pub use unknown::{AfterUnknown, next_try_after_unknown, outcome_unknown};
pub use wait::{WaitFor, WaitRow, read_wait, waking, waking_by_commit};

core_base::typed_id!(
    /// The id of a piece of work.
    pub WorkId, "run.work"
);
core_base::typed_id!(
    /// The id of one try of a piece of work. A closed try stays closed.
    pub TryId, "run.try"
);

/// The proved parent of a spawned agent, as a run keeps it: Check-in's ladder asks it on its
/// second rung (step 2, 4.2). A plain id: People is not below Run in the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnParent {
    /// The agent that was spawned.
    pub agent: Id,
    /// The person that spawned it.
    pub parent: Id,
    /// The work the spawn belongs to.
    pub work: WorkId,
}

/// What the Gate hands every move about the machine it runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Here {
    /// This machine.
    pub machine: MachineId,
    /// This copy of the vault: its storage id and Replica's "joined" (seam 11; RP-12).
    pub copy: CopyState,
    /// This machine's recording clock, read by the Gate inside the write. A lease end written by
    /// another machine is a moment on that machine's clock; see `NOTES.md`, trial point 2.
    pub now: Moment,
}

/// The notion's own name: the prefix of its tables, kinds and words.
pub const NOTION: Name = Name::new("run");

/// The work's row: one per piece of work. It travels (RN-11).
pub const TABLE_WORK: Name = Name::new("run.work");
/// The tries: one row per try, on the executor's machine.
pub const TABLE_TRY: Name = Name::new("run.try");
/// The journal: "started" before the work, then each renewal (#10501). Key: try id, entry number.
pub const TABLE_JOURNAL: Name = Name::new("run.journal");
/// The ready entries: one per try that waits for a worker. Key: try id.
pub const TABLE_READY: Name = Name::new("run.ready");
/// The waits of parked tries. Key: try id.
pub const TABLE_WAIT: Name = Name::new("run.wait");
/// The waits by the signal they wait for, so that a feed entry finds its waits by a prefix.
pub const TABLE_WAIT_INDEX: Name = Name::new("run.wait_index");
/// What a try's view served it (seam 6, R7). Key: try id, then the served row's key.
pub const TABLE_SERVED: Name = Name::new("run.served");
/// The proved parent of each spawned agent. Key: the agent's id.
pub const TABLE_SPAWN: Name = Name::new("run.spawn");
/// Rows a pack declared as ending with one try (RN-17). Key: try id, then the row's key.
pub const TABLE_OWNED: Name = Name::new("run.owned");
/// The read coverage of each source by each try that was asked to read it. It travels. Key: the
/// source, its version, the try.
pub const TABLE_READ_COVERAGE: Name = Name::new("run.read_coverage");
/// The index of the tries that are not closed, so that a restart, the recheck of Grants and the
/// tick read the open tries and never the closed ones. Key: try id.
pub const TABLE_OPEN_TRY: Name = Name::new("run.open_try");
/// The index of the tries that ended done and carry a hold, so that the late settlement of a hold
/// reads those and never every try. An entry is written in the commit of the end and removed when
/// the hold is settled. Key: try id.
pub const TABLE_DONE_WITH_A_HOLD: Name = Name::new("run.done_with_a_hold");
/// The outcomes owed to a pack's entry, by the request's key (card T12). It travels with the work's
/// row, so that the next executor finds what it owes. Key: the request's key.
pub const TABLE_OUTCOME_OWED: Name = Name::new("run.outcome_owed");
/// The index from a root to the work its tries started. It travels with the child's row. Key: the
/// root's id, then the child's.
pub const TABLE_CHILD: Name = Name::new("run.child");

pub const KIND_WORK: Name = Name::new("run.work");
pub const KIND_TRY: Name = Name::new("run.try");
pub const KIND_JOURNAL: Name = Name::new("run.journal");
pub const KIND_READY: Name = Name::new("run.ready");
pub const KIND_WAIT: Name = Name::new("run.wait");
pub const KIND_WAIT_INDEX: Name = Name::new("run.wait_index");
pub const KIND_SERVED: Name = Name::new("run.served");
pub const KIND_SPAWN: Name = Name::new("run.spawn");
pub const KIND_OWNED: Name = Name::new("run.owned");
pub const KIND_READ_COVERAGE: Name = Name::new("run.read_coverage");
pub const KIND_OPEN_TRY: Name = Name::new("run.open_try");
pub const KIND_DONE_WITH_A_HOLD: Name = Name::new("run.done_with_a_hold");
pub const KIND_CHILD: Name = Name::new("run.child");
pub const KIND_OUTCOME_OWED: Name = Name::new("run.outcome_owed");

/// Work owed when a running try must be asked to stop (a cancel, a take-back). The marker's key
/// is the try's stored id; `tick` sends the stop to the holder.
pub const WORK_ASK_STOP: Name = Name::new("run.ask_stop");

/// The words a refusal of the Run can end in.
pub mod words {
    use core_base::register::Name;
    /// No work row under this id.
    pub const NO_SUCH_WORK: Name = Name::new("run.no_such_work");
    /// No try under this id on this machine.
    pub const NO_SUCH_TRY: Name = Name::new("run.no_such_try");
    /// A stored row of the Run could not be read.
    pub const UNREADABLE_ROW: Name = Name::new("run.unreadable_row");
    /// A row of the Run has no canonical bytes: it is not written, and its move writes nothing.
    pub const NO_STORED_FORM: Name = Name::new("run.no_stored_form");
    /// This machine is not the work's executor; the call goes to the executor's machine.
    pub const NOT_THE_EXECUTOR: Name = Name::new("run.not_the_executor");
    /// The fence number the move names no longer stands (RN-3, RN-13).
    pub const FENCE_STOOD_DOWN: Name = Name::new("run.fence_stood_down");
    /// The lease has run out (RN-13); take the work again first.
    pub const LEASE_OVER: Name = Name::new("run.lease_over");
    /// The lease has not run out yet: no take-over, no reclaim.
    pub const LEASE_LIVE: Name = Name::new("run.lease_live");
    /// The try is closed; a closed try changes nothing (RN-1, RN-3).
    pub const TRY_CLOSED: Name = Name::new("run.try_closed");
    /// The move names a holder that is not the try's.
    pub const NOT_THE_HOLDER: Name = Name::new("run.not_the_holder");
    /// The work has a try that is not closed (RN-2).
    pub const OPEN_TRY: Name = Name::new("run.open_try");
    /// An unconfirmed try blocks the next try until a receipt or an Owner's write-off (RN-4).
    pub const UNCONFIRMED: Name = Name::new("run.unconfirmed");
    /// This kind of work is not declared "may be taken again": a person asks (RN-5).
    pub const NEEDS_A_PERSON: Name = Name::new("run.needs_a_person");
    /// The work was cancelled: no try follows (RN-14).
    pub const CANCELLED: Name = Name::new("run.cancelled");
    /// The work has an outcome already.
    pub const HAS_OUTCOME: Name = Name::new("run.has_outcome");
    /// This machine is not named for the work, or is not in the vault.
    pub const NOT_NAMED: Name = Name::new("run.not_named");
    /// The work came with a restored image and this copy has not joined (RP-12).
    pub const WAITS_FOR_JOIN: Name = Name::new("run.waits_for_join");
    /// The job runs only on the home machine, and this is not it.
    pub const HOME_MACHINE_ONLY: Name = Name::new("run.home_machine_only");
    /// Paid work and no hold, or a hold that is not held (step 2, seam 1; LN-1).
    pub const HOLD_NOT_HELD: Name = Name::new("run.hold_not_held");
    /// The Grant the work started under is gone (RN-10).
    pub const GRANT_GONE: Name = Name::new("run.grant_gone");
    /// A child runs under its root's executor and has none of its own.
    pub const CHILD_HAS_NO_EXECUTOR: Name = Name::new("run.child_has_no_executor");
    /// The end is signed on the machine that ran the work, and only there (RN-6).
    pub const NOT_THE_RUNNING_MACHINE: Name = Name::new("run.not_the_running_machine");
    /// The wake does not match what the try waits for (RN-8).
    pub const NOT_ITS_SIGNAL: Name = Name::new("run.not_its_signal");
    /// The due item may not be claimed while its firing is in flight.
    pub const IN_FLIGHT: Name = Name::new("run.in_flight");
    /// Only a running try makes an effect.
    pub const NOT_RUNNING: Name = Name::new("run.not_running");
    /// This machine is the executor already: it takes its own work again, it does not take it over.
    pub const ALREADY_THE_EXECUTOR: Name = Name::new("run.already_the_executor");
    /// The try's fence still stands here: it is not stood down.
    pub const FENCE_STANDS: Name = Name::new("run.fence_stands");
    /// Scheduled work is tried again by the Schedule's back-off, not by the Run (schedule-10).
    pub const RETRIED_BY_THE_SCHEDULE: Name = Name::new("run.retried_by_the_schedule");
    /// The work exists already: its ready try is claimed and started, or its next try asked for.
    pub const WORK_EXISTS: Name = Name::new("run.work_exists");
    /// An idempotent effect is sent again only under the act's own id.
    pub const NOT_THE_SAME_ACT: Name = Name::new("run.not_the_same_act");
    /// The end is not carried by a signed end of the machine that ran the try (RN-6).
    pub const END_NOT_SIGNED: Name = Name::new("run.end_not_signed");
    /// What the try was served is still read: by the try, a send's floor, or a replay.
    pub const STILL_NEEDED: Name = Name::new("run.still_needed");
    /// A Setting's value is not a number of milliseconds the key admits.
    pub const NOT_A_DURATION: Name = Name::new("run.not_a_duration");
    /// The journal holds "started" for the try: it may have acted (RN-9).
    pub const HAS_STARTED: Name = Name::new("run.has_started");
    /// The move is for a claimed try.
    pub const NOT_CLAIMED: Name = Name::new("run.not_claimed");
    /// The move is for an unconfirmed try.
    pub const NOT_UNCONFIRMED: Name = Name::new("run.not_unconfirmed");
    /// The declaration handed in is of another kind of work.
    pub const ANOTHER_KIND: Name = Name::new("run.another_kind");
    /// The cause a try is closed with when a check could not tell how its effect ended.
    pub const OUTCOME_UNKNOWN: Name = Name::new("run.outcome_unknown");
    /// The batch does not leave the try closed: read coverage is written only at the close.
    pub const NOT_A_CLOSE: Name = Name::new("run.not_a_close");
    /// A try of this work of a pack landed and asked for a next one, which its kind (not taken again) does not
    /// allow: the work keeps what that try left, and its kind and key enqueue nothing. A reason given as a value
    /// (`pack_work_not_asked_again`), never the refusal of the act that enqueues.
    pub const NOT_SAFE_TO_REPEAT: Name = Name::new("run.not_safe_to_repeat");
}

/// Every word a refusal of the Run can end in.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NO_SUCH_WORK,
        NO_SUCH_TRY,
        UNREADABLE_ROW,
        NO_STORED_FORM,
        NOT_THE_EXECUTOR,
        FENCE_STOOD_DOWN,
        LEASE_OVER,
        LEASE_LIVE,
        TRY_CLOSED,
        NOT_THE_HOLDER,
        OPEN_TRY,
        UNCONFIRMED,
        NEEDS_A_PERSON,
        CANCELLED,
        HAS_OUTCOME,
        NOT_NAMED,
        WAITS_FOR_JOIN,
        HOME_MACHINE_ONLY,
        HOLD_NOT_HELD,
        GRANT_GONE,
        CHILD_HAS_NO_EXECUTOR,
        NOT_THE_RUNNING_MACHINE,
        NOT_ITS_SIGNAL,
        IN_FLIGHT,
        NOT_RUNNING,
        ALREADY_THE_EXECUTOR,
        FENCE_STANDS,
        RETRIED_BY_THE_SCHEDULE,
        WORK_EXISTS,
        NOT_THE_SAME_ACT,
        END_NOT_SIGNED,
        STILL_NEEDED,
        NOT_A_DURATION,
        HAS_STARTED,
        NOT_CLAIMED,
        NOT_UNCONFIRMED,
        ANOTHER_KIND,
        OUTCOME_UNKNOWN,
        NOT_A_CLOSE,
        NOT_SAFE_TO_REPEAT,
    ]
}

/// The kinds of row the Run keeps. The work's row travels; everything of a try stays on the
/// executor's machine and never merges.
pub fn kinds() -> Vec<KindDecl> {
    // OPEN[B2-02]: whether every kind travels unless a reason is written is his; these keep their reasons either way.
    let one = |name: Name, table: Name, reason: &str| {
        let mut kind = KindDecl::new(name, table, Shape::Table).stays_on_one_machine(reason);
        // A restore over a live vault never brings back an old try, claim or journal entry: the
        // live rows stand, so no try starts twice (RN-1). The design does not name the class.
        kind.over_live = OverLive::Live;
        kind
    };
    // RN-11: who the executor is, at which fence number and until when, travels to every machine.
    let mut work = KindDecl::new(KIND_WORK, TABLE_WORK, Shape::Table);
    work.over_live = OverLive::Live;
    // The proved parent is a fact of who is doing what (his, 23 Jul 2026: "stamp who's-doing-what on everything").
    let spawn = KindDecl::new(KIND_SPAWN, TABLE_SPAWN, Shape::Table);
    // What a try was asked to read and what it was served travels with the work's row: a lens on
    // any machine sums it by source. Written once, so a restore over a live vault keeps the live row.
    let mut read_coverage = KindDecl::new(KIND_READ_COVERAGE, TABLE_READ_COVERAGE, Shape::Table);
    read_coverage.over_live = OverLive::Live;
    // Which work a root's tries started is part of who is doing what: it travels with the child's row.
    let mut child = KindDecl::new(KIND_CHILD, TABLE_CHILD, Shape::Table);
    child.over_live = OverLive::Live;
    // Which outcome is owed to a pack travels with the owed work's row: the machine that takes the
    // work over reads the request's key here. Removed in the commit that ends the owed work.
    let mut outcome_owed = KindDecl::new(KIND_OUTCOME_OWED, TABLE_OUTCOME_OWED, Shape::Table);
    outcome_owed.over_live = OverLive::Live;
    // What a pack's queued work is handed travels with the work's row, as an owed outcome does (need G4).
    let mut pack_work = KindDecl::new(KIND_PACK_WORK, TABLE_PACK_WORK, Shape::Table);
    pack_work.over_live = OverLive::Live;
    vec![
        pack_work,
        work,
        spawn,
        read_coverage,
        child,
        outcome_owed,
        one(
            KIND_OPEN_TRY,
            TABLE_OPEN_TRY,
            "derived from this machine's tries, in the commit that makes or closes each",
        ),
        one(
            KIND_DONE_WITH_A_HOLD,
            TABLE_DONE_WITH_A_HOLD,
            "derived from this machine's tries, in the commit that ends each done; only the machine that ran a try settles its hold late",
        ),
        one(
            KIND_TRY,
            TABLE_TRY,
            "a try and its claim's lease are local lock mechanics: a lease claimed on one machine must not sync, merging invites claim races (ARCH-0067 section 6)",
        ),
        one(
            KIND_JOURNAL,
            TABLE_JOURNAL,
            "the journal is what proves on the machine that runs the work that a try started before its effect; a merged copy would prove nothing there and invite a second start (ARCH-0019 #tables; RN-1, RN-9)",
        ),
        one(
            KIND_READY,
            TABLE_READY,
            "a ready entry is a try that waits for a worker of this machine (RN-2)",
        ),
        one(
            KIND_WAIT,
            TABLE_WAIT,
            "a wait belongs to a parked try, which stays on its machine (RN-8)",
        ),
        one(
            KIND_WAIT_INDEX,
            TABLE_WAIT_INDEX,
            "derived from this machine's waits in the same commit",
        ),
        one(
            KIND_SERVED,
            TABLE_SERVED,
            "what a try's view served is read by the Gate of the machine that sends for the try, which is the executor's",
        ),
        one(
            KIND_OWNED,
            TABLE_OWNED,
            "the rows that end with a try are closed in the commit that ends it, on its machine (RN-17)",
        ),
    ]
}

// ---------------------------------------------------------------------------------------------
// Step 3, 1.14, first table: the executor of a piece of work
// ---------------------------------------------------------------------------------------------

/// The states of the executor named on a work's row. "Free" is read from the lease end and the
/// moment handed in: the executor gave the work up (the lease end set to now) or its lease end
/// has passed. Step 3's "free, or the lease end has passed" is one state here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecutorState {
    NoExecutor,
    /// Held by one machine, its lease end still ahead by this machine's clock.
    Held,
    Free,
}

/// The moves of the first table, with its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutorMove {
    NameTheExecutor,
    Renew,
    GiveUp,
    TakeOver,
    TakeAgain,
    /// Two executors of one piece of work meet (RN-12).
    Settle,
}

/// Step 3's table 1.14 "The executor of a piece of work", row by row, in the table's order.
pub static EXECUTOR_LIFE: Life<ExecutorState, ExecutorMove> = Life {
    of: "Run, step 3 1.14, the executor of a piece of work",
    rows: &[
        LifeRow {
            from: ExecutorState::NoExecutor,
            by: ExecutorMove::NameTheExecutor,
            to: ExecutorState::Held,
            keeps: &["RN-11"],
        },
        LifeRow {
            from: ExecutorState::Held,
            by: ExecutorMove::Renew,
            to: ExecutorState::Held,
            keeps: &["RN-11", "RN-13"],
        },
        LifeRow {
            from: ExecutorState::Held,
            by: ExecutorMove::GiveUp,
            to: ExecutorState::Free,
            keeps: &["RN-11"],
        },
        LifeRow {
            from: ExecutorState::Free,
            by: ExecutorMove::TakeOver,
            to: ExecutorState::Held,
            keeps: &["RN-5", "RN-7", "RN-11"],
        },
        LifeRow {
            from: ExecutorState::Free,
            by: ExecutorMove::TakeAgain,
            to: ExecutorState::Held,
            keeps: &["RN-1", "RN-5", "RN-7"],
        },
        // "two executors of one piece of work meet | settle | ... | one executor": the copy here
        // may be in any state, and the one executor that stands may be held or free by now.
        LifeRow {
            from: ExecutorState::Held,
            by: ExecutorMove::Settle,
            to: ExecutorState::Held,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: ExecutorState::Held,
            by: ExecutorMove::Settle,
            to: ExecutorState::Free,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: ExecutorState::Free,
            by: ExecutorMove::Settle,
            to: ExecutorState::Held,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: ExecutorState::Free,
            by: ExecutorMove::Settle,
            to: ExecutorState::Free,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: ExecutorState::NoExecutor,
            by: ExecutorMove::Settle,
            to: ExecutorState::Held,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: ExecutorState::NoExecutor,
            by: ExecutorMove::Settle,
            to: ExecutorState::Free,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: ExecutorState::NoExecutor,
            by: ExecutorMove::Settle,
            to: ExecutorState::NoExecutor,
            keeps: &["RN-12"],
        },
    ],
};

// ---------------------------------------------------------------------------------------------
// Step 3, 1.14, second table: one try
// ---------------------------------------------------------------------------------------------

/// The states of one try. `None` is a try not yet made. How a closed try was closed is the field
/// [`ClosedAs`] beside the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TryState {
    None,
    Ready,
    Claimed,
    Running,
    Parked,
    /// A cancel reached a running try: a stop is asked for.
    Stopping,
    /// Its holder cannot be asked and nobody has signed its end (RN-4).
    Unconfirmed,
    Closed,
    WrittenOff,
}

impl TryState {
    /// True for a try that is not closed: it blocks the next try (RN-2, RN-4).
    pub fn is_open(self) -> bool {
        !matches!(
            self,
            TryState::None | TryState::Closed | TryState::WrittenOff
        )
    }
}

/// The moves of the second table, with its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TryMove {
    Enqueue,
    Claim,
    Start,
    Renew,
    Park,
    Wake,
    GiveBack,
    End,
    NextTry,
    Reclaim,
    MarkUnconfirmed,
    /// "a late receipt; or a check" (GA-5).
    LateReceipt,
    WriteOff,
    Cancel,
    /// "the stop is confirmed; or the lease runs out".
    StopConfirmed,
    /// The Grant the try started under is taken back.
    Stop,
    LandTheResult,
    /// The loser of two executors closes its open try (first table, row "settle"; RN-12).
    StandDown,
}

/// Step 3's table 1.14 "One try", row by row, in the table's order; then the rows the table
/// lacks, each marked `CHOICE[T7]` (card T7: the tables lack rows the code needs; nine rows added).
///
/// For "next try" (and the next try a reclaim or a give-back makes) `from` is the state of try n
/// and `to` the state of try n+1, which is a row of its own; try n is not written again.
// OPEN[B18]: the tries gain "interrupted" and "steered" (chapter 8, "What the tables still owe, by your later words": designed, not built). A pause at the boundary of a unit with a grace window waits for those states; here a pause parks the try.
pub static TRY_LIFE: Life<TryState, TryMove> = Life {
    of: "Run, step 3 1.14, one try",
    rows: &[
        LifeRow {
            from: TryState::None,
            by: TryMove::Enqueue,
            to: TryState::Ready,
            keeps: &["RN-2"],
        },
        LifeRow {
            from: TryState::Ready,
            by: TryMove::Claim,
            to: TryState::Claimed,
            keeps: &["RN-2", "RN-10"],
        },
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::Start,
            to: TryState::Running,
            keeps: &["RN-1", "RN-9", "RN-10"],
        },
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::Start,
            to: TryState::Closed,
            keeps: &["RN-10"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::Renew,
            to: TryState::Running,
            keeps: &["RN-3"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::Park,
            to: TryState::Parked,
            keeps: &["RN-8", "RN-15"],
        },
        LifeRow {
            from: TryState::Parked,
            by: TryMove::Wake,
            to: TryState::Running,
            keeps: &["RN-8"],
        },
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::GiveBack,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-2"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::GiveBack,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-2"],
        },
        LifeRow {
            from: TryState::Parked,
            by: TryMove::GiveBack,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-2"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::End,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-3", "RN-6", "RN-17"],
        },
        LifeRow {
            from: TryState::Closed,
            by: TryMove::NextTry,
            to: TryState::Ready,
            keeps: &["RN-2", "RN-5", "RN-7"],
        },
        LifeRow {
            from: TryState::WrittenOff,
            by: TryMove::NextTry,
            to: TryState::Ready,
            keeps: &["RN-4", "RN-5"],
        },
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::Reclaim,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-5"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::Reclaim,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-5"],
        },
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::MarkUnconfirmed,
            to: TryState::Unconfirmed,
            keeps: &["RN-4", "RN-5"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::MarkUnconfirmed,
            to: TryState::Unconfirmed,
            keeps: &["RN-4", "RN-5", "RN-9"],
        },
        LifeRow {
            from: TryState::Unconfirmed,
            by: TryMove::LateReceipt,
            to: TryState::Closed,
            keeps: &["RN-4", "RN-6"],
        },
        LifeRow {
            from: TryState::Unconfirmed,
            by: TryMove::WriteOff,
            to: TryState::WrittenOff,
            keeps: &["RN-4"],
        },
        LifeRow {
            from: TryState::Ready,
            by: TryMove::Cancel,
            to: TryState::Closed,
            keeps: &["RN-14"],
        },
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::Cancel,
            to: TryState::Closed,
            keeps: &["RN-14"],
        },
        LifeRow {
            from: TryState::Parked,
            by: TryMove::Cancel,
            to: TryState::Closed,
            keeps: &["RN-14"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::Cancel,
            to: TryState::Stopping,
            keeps: &["RN-14"],
        },
        LifeRow {
            from: TryState::Unconfirmed,
            by: TryMove::Cancel,
            to: TryState::Unconfirmed,
            keeps: &["RN-4", "RN-14"],
        },
        LifeRow {
            from: TryState::Stopping,
            by: TryMove::StopConfirmed,
            to: TryState::Closed,
            keeps: &["RN-14"],
        },
        // A Grant taken back ends a reserved job as it ends a running one (ruling of 1 Dec 2026): the claimed try has a row of its own.
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::Stop,
            to: TryState::Closed,
            keeps: &["RN-10", "RN-16"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::Stop,
            to: TryState::Closed,
            keeps: &["RN-10", "RN-16"],
        },
        LifeRow {
            from: TryState::Parked,
            by: TryMove::Stop,
            to: TryState::Closed,
            keeps: &["RN-10", "RN-16"],
        },
        LifeRow {
            from: TryState::Closed,
            by: TryMove::LandTheResult,
            to: TryState::Closed,
            keeps: &["RN-16"],
        },
        // CHOICE[T7]: step 3 closes the loser's open try in the first table's "settle" row; the second table has no row for it. Added: stand down, five rows.
        LifeRow {
            from: TryState::Ready,
            by: TryMove::StandDown,
            to: TryState::Closed,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: TryState::Claimed,
            by: TryMove::StandDown,
            to: TryState::Closed,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: TryState::Running,
            by: TryMove::StandDown,
            to: TryState::Closed,
            keeps: &["RN-12", "RN-13"],
        },
        LifeRow {
            from: TryState::Parked,
            by: TryMove::StandDown,
            to: TryState::Closed,
            keeps: &["RN-12"],
        },
        LifeRow {
            from: TryState::Stopping,
            by: TryMove::StandDown,
            to: TryState::Closed,
            keeps: &["RN-12", "RN-14"],
        },
        // CHOICE[T7]: the executor's own "take again" closes its old try as lapsed; a ready or parked try is closed so too (RN-15 keeps its own machine from a reclaim, not from this). Added: two rows.
        LifeRow {
            from: TryState::Ready,
            by: TryMove::Reclaim,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-5"],
        },
        LifeRow {
            from: TryState::Parked,
            by: TryMove::Reclaim,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-5", "RN-15"],
        },
        // CHOICE[T7]: "give up" closes the executor's try first; a try still ready has no holder to give it back, so the executor closes it. Added: one row.
        LifeRow {
            from: TryState::Ready,
            by: TryMove::GiveBack,
            to: TryState::Closed,
            keeps: &["RN-1", "RN-2"],
        },
        // CHOICE[T7]: an unconfirmed try of a kind declared "may be taken again" ends as RN-9 says for that kind: closed as lapsed. Added: one row.
        LifeRow {
            from: TryState::Unconfirmed,
            by: TryMove::Reclaim,
            to: TryState::Closed,
            keeps: &["RN-4", "RN-5", "RN-9"],
        },
    ],
};

/// Every invariant of step 3 1.14, by id.
pub const INVARIANTS: &[Invariant] = &[
    Invariant {
        id: "RN-1",
        says: "A try starts at most once, and a closed try stays closed.",
    },
    Invariant {
        id: "RN-2",
        says: "On one machine a try has at most one holder, and a piece of work has at most one try that is not closed: try n+1 is made only after try n is closed. The claim is one transaction.",
    },
    Invariant {
        id: "RN-3",
        says: "A holder's move names its try and the fence number it was made under. A closed try, or a try under a fence number that no longer stands, changes nothing.",
    },
    Invariant {
        id: "RN-4",
        says: "Unknown is never read as stopped, and never as did not run. An unconfirmed try blocks the next try until a receipt or an Owner's write-off.",
    },
    Invariant {
        id: "RN-5",
        says: "Only a kind of work declared \"may be taken again\" gets a next try without a person.",
    },
    Invariant {
        id: "RN-6",
        says: "The receipt is signed by the machine that ran the work. It proves who ran it and how it ended, not that the result is good.",
    },
    Invariant {
        id: "RN-7",
        says: "Running work is never moved silently. A try on another machine is a new try that names what it goes on from, under the next fence number.",
    },
    Invariant {
        id: "RN-8",
        says: "A parked try wakes only on the one thing it waits for, once for each wait. A restart alone wakes nothing that waits for a person.",
    },
    Invariant {
        id: "RN-9",
        says: "A try found started with no end after a restart is not started again: closed as lapsed when its kind may be taken again, unconfirmed when it may not.",
    },
    Invariant {
        id: "RN-10",
        says: "Every start traces to a yes that is live at the claim and at the start. A run uses the Grant it started under and never swaps it; a take-back stops it at the next recheck.",
    },
    Invariant {
        id: "RN-11",
        says: "Who the executor is, at which fence number and until when, travels to every machine that may see the work.",
    },
    Invariant {
        id: "RN-12",
        says: "Once two machines have exchanged, they name the same executor: the higher fence number, then the row's own merge. The loser closes its open try of that work, and no other try is closed for it.",
    },
    Invariant {
        id: "RN-13",
        says: "Before an effect outside the vault a machine checks on its own copy that it is still the executor at its try's fence number and that its lease has not run out; if not, it sends nothing.",
    },
    Invariant {
        id: "RN-14",
        says: "A cancel is never followed by a next try, also when the lease runs out before the stop is confirmed.",
    },
    Invariant {
        id: "RN-15",
        says: "A parked try needs no worker and is not reclaimed on its own machine. If that machine is gone, the executor's lease runs out and the work is taken over.",
    },
    Invariant {
        id: "RN-16",
        says: "The result of a try that ended by itself lands, also when its starter's Grant has run out by time. A try that a take-back stopped lands nothing.",
    },
    Invariant {
        id: "RN-17",
        says: "Rows that a pack declared as belonging to one run are closed in the commit that ends the try, however it ends.",
    },
];

/// The Gate's [`CopyState`] as the Schedule's own value of this copy.
pub(crate) fn this_copy(copy: CopyState) -> core_schedule::ThisCopy {
    core_schedule::ThisCopy {
        id: copy.storage,
        joined: copy.joined,
    }
}
