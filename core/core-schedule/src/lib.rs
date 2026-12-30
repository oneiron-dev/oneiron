//! Notion 14: **Schedule** (DESIGN.md 3.14; step 2, 5.1 row 14, parts 4.3 to 4.5, seams 9 and 11;
//! step 3, 1.12).
//!
//! The one decision it hides: how the next due time of a job is kept, and what happens to it after
//! downtime or a restore. It holds no choice: how often is a Setting. A due row keeps a copy of the
//! trigger it was armed with, so that firing reads no Setting ("the runner never reads settings",
//! ARCH-0086 1.4).
//!
//! It fires nothing (step 2, 4.4; SC-6). The Gate's `tick` asks [`due`] what is due at a moment it
//! hands in, claims each as a Run, passes each through `call`, and applies the batches of the moves
//! below. "Once, on one machine" is the Run's promise, not this crate's.
//!
//! What is here:
//! - the declaration of a job ([`JobDecl`]): the pack contract's handle for jobs (DESIGN.md 4.2
//!   item 4), data that Pack holds and the Gate hands down as a table;
//! - the due row ([`DueRow`]) in the table `schedule.due`, and its place in the due index
//!   `schedule.due_index`, keyed by the due time first so that a scan in key order is a scan in
//!   due order; every move writes both in one batch (SC-1);
//! - step 3's table 1.12 as [`DUE_ROW_LIFE`], and its moves as functions that give a `Batch`;
//! - the rule after downtime or a restore ([`after_absence`], [`rebase`]) and the rule for a copy
//!   that has not joined ([`ThisCopy`]);
//! - a retry as a due row ([`arm_retry`]): a one-time row with a reason and a count of tries.
//!
//! FIXED SURFACE: none yet. The lead fixes at the merge what other crates build against.

mod civil;
mod declaration;
mod due;
mod moves;
mod row;
mod trigger;

#[cfg(test)]
mod tests;

pub use core_decls::schedule::{ArgSource, ArmBy, Backoff, JobAction, JobDecl, JobPlace, LapseAfter, Late, RunsOn, When};
pub use declaration::{BackoffRules, JobDeclRules};
pub use due::{AfterAbsence, Away, DueItem, Verdict, after_absence, due, index_faults, next_wake, started};
pub use moves::{
    arm, arm_about, arm_about_by_its_own_firing, arm_about_program, arm_about_program_by_its_own_firing, arm_again_from_changed_key, arm_again_from_changed_key_with_zones, arm_jobs_in_force, due_key_about,
    arm_jobs_in_force_best_effort_with_zones,
    arm_jobs_in_force_with_zones, arm_retry, arm_with_zones, ask_for_run_now, disarm, fail, finish, finish_with_zones,
    first_due_rows, first_due_rows_with_zones, follow_switches, follow_switches_with_zones,
    forget_arming_in_flight, lapse, lapse_with_zones, rebase, rebase_with_zones, refuse, start,
    stop_at_budget, switched_on,
};
pub use row::{ArmedBy, Arming, DueKey, DueRow, Retry, ThisCopy, state_of};
pub use civil::{CivilDate, KnownZones, Weekday, ZoneOffsets};
pub use trigger::{NO_ZONE, RETRY_CAP_MS, RETRY_FIRST_MS, Trigger, TriggerRules, retry_after};

use core_base::register::{Invariant, Life, Name, Row as LifeRow};
use core_decls::setting::Value;
use core_rows::store::KindDecl;
use core_rows::store::kinds::{OverLive, Shape};
use std::collections::BTreeMap;

/// The notion's own name: the prefix of its tables, kinds and words.
pub const NOTION: Name = Name::new("schedule");

/// The due rows: one per armed job and subject.
pub const TABLE_DUE: Name = Name::new("schedule.due");
/// The due index: one entry per due row, keyed by its due time first.
pub const TABLE_DUE_INDEX: Name = Name::new("schedule.due_index");
pub const KIND_DUE: Name = Name::new("schedule.due");
pub const KIND_DUE_INDEX: Name = Name::new("schedule.due_index");

/// Work owed when a firing is refused because its armer no longer holds the power: a notice to
/// the armer and to the project's lead, once (step 3 1.12, the row "refuse"). The marker's key is
/// the due row's key.
pub const WORK_NOTICE_FIRING_REFUSED: Name = Name::new("schedule.notice_firing_refused");

/// The values in force of the Setting keys a job names (its cadence, its lapse window), by key.
/// The Gate reads them and hands them down; this crate reads no Setting row (step 2, 4.1 rule 2).
pub type InForce = BTreeMap<Name, Value>;

/// The words a refusal of the Schedule can end in.
pub mod words {
    use core_base::register::Name;
    /// No due row under this key.
    pub const NOT_ARMED: Name = Name::new("schedule.not_armed");
    /// The row's due time has not come by the moment handed in (SC-8).
    pub const NOT_DUE: Name = Name::new("schedule.not_due");
    /// A trigger that can never fire: an interval of zero.
    pub const NEVER_FIRES: Name = Name::new("schedule.never_fires");
    /// A Setting value that is not a cadence (`Trigger::from_value`) or not a lapse window.
    pub const NOT_A_CADENCE: Name = Name::new("schedule.not_a_cadence");
    /// The job names a Setting key and no value in force was handed in for it.
    pub const NO_VALUE_IN_FORCE: Name = Name::new("schedule.no_value_in_force");
    /// The trigger given does not fit the job's declared `When`.
    pub const WRONG_TRIGGER: Name = Name::new("schedule.wrong_trigger");
    /// A declaration that breaks a rule of the Schedule.
    pub const BAD_DECLARATION: Name = Name::new("schedule.bad_declaration");
    /// The row came with a restored image and this copy has not joined a live machine (SC-5).
    pub const WAITS_FOR_JOIN: Name = Name::new("schedule.waits_for_join");
    /// The occurrence is later than its job allows: it lapses and never runs (SC-3).
    pub const PAST_ITS_WINDOW: Name = Name::new("schedule.past_its_window");
    /// A lapse was asked for an occurrence that is still inside its window.
    pub const WITHIN_ITS_WINDOW: Name = Name::new("schedule.within_its_window");
    /// The row carries another armer's authority; that one, or a holder of the power, disarms it first.
    pub const ARMED_BY_ANOTHER: Name = Name::new("schedule.armed_by_another");
    /// A run of this row is in flight.
    pub const RUNNING: Name = Name::new("schedule.running");
    /// A stored due row or index entry could not be read.
    pub const UNREADABLE_ROW: Name = Name::new("schedule.unreadable_row");
    /// A stored wall time's zone has no rules here: the move leaves the row as it is.
    pub const ZONE_NOT_KNOWN: Name = Name::new("schedule.zone_not_known");
    /// The job's switch (a Bool key of its pack's) is off in force: it is not armed and nothing fires.
    pub const SWITCHED_OFF: Name = Name::new("schedule.switched_off");
    /// Need G22: a firing's call is not the one its job declares (a target not in force, a power or a payer the job
    /// does not declare), or a source of its input cannot be filled (no subject, no admitted agent, no such file).
    pub const CALL_NOT_DECLARED: Name = Name::new("schedule.call_not_declared");
    /// Need G22: the job is armed only through the core, or the caller does not hold the power that arms it here.
    pub const NOT_ARMABLE: Name = Name::new("schedule.not_armable");
}

/// Every word a refusal of the Schedule can end in.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NOT_ARMED,
        NOT_DUE,
        NEVER_FIRES,
        NOT_A_CADENCE,
        NO_VALUE_IN_FORCE,
        WRONG_TRIGGER,
        BAD_DECLARATION,
        WAITS_FOR_JOIN,
        PAST_ITS_WINDOW,
        WITHIN_ITS_WINDOW,
        ARMED_BY_ANOTHER,
        RUNNING,
        UNREADABLE_ROW,
        ZONE_NOT_KNOWN,
        SWITCHED_OFF,
        CALL_NOT_DECLARED,
        NOT_ARMABLE,
    ]
}

/// The kinds of row the Schedule keeps.
pub fn kinds() -> Vec<KindDecl> {
    // OPEN[B2-02]: if every kind travels unless a reason is written, these two keep their reason.
    let mut due = KindDecl::new(KIND_DUE, TABLE_DUE, Shape::Table)
        .stays_on_one_machine("a due row never leaves the install that runs the job (ARCH-0086 1.1; step 3 1.12)");
    // ARCH-0086 1.3: SCHEDULE is `live`; the restore then rebases it (SC-4).
    due.over_live = OverLive::Live;
    let mut index = KindDecl::new(KIND_DUE_INDEX, TABLE_DUE_INDEX, Shape::Table)
        .stays_on_one_machine("derived from this machine's due rows in the same commit (SC-1)");
    // ARCH-0086 1.3: SCHEDULE_DUE is `not_imaged`; `rebase` builds it again from the rows.
    index.over_live = OverLive::NotImaged;
    vec![due, index]
}

/// The states of a due row (step 3 1.12). A due row has no state field: its state is read from
/// its times and the moment handed in ([`state_of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Absent,
    /// Armed, its due time not come yet.
    Armed,
    /// Armed, and its due time has come (or a run was asked for now).
    Due,
    /// Its start marker is written: a run is in flight, or was cut short.
    Started,
}

/// The moves of step 3's table 1.12, with its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Arm,
    AskForRunNow,
    Disarm,
    Start,
    /// The armer no longer holds the power: the firing is refused (SC-7; CHOICE C35).
    Refuse,
    Finish,
    StopAtBudget,
    /// A run failed; also: its start marker was found with no end (SC-9).
    Fail,
    Lapse,
    /// An owner's restore lands (SC-4).
    Rebase,
}

/// Step 3's table 1.12, row by row, in the table's order; then the rows the table lacks.
///
/// The `to` of a row is the state the move writes, as the table names it. A row written "armed"
/// whose due time has already come reads as due at once: time, and not a move, takes a row from
/// armed to due ("Its state is read from its times").
pub static DUE_ROW_LIFE: Life<State, Move> = Life {
    of: "Schedule, step 3 1.12",
    rows: &[
        LifeRow { from: State::Absent, by: Move::Arm, to: State::Armed, keeps: &["SC-1"] },
        LifeRow { from: State::Armed, by: Move::AskForRunNow, to: State::Due, keeps: &["SC-1"] },
        LifeRow { from: State::Armed, by: Move::Disarm, to: State::Absent, keeps: &["SC-1"] },
        LifeRow { from: State::Due, by: Move::Start, to: State::Started, keeps: &["SC-1", "SC-5", "SC-6", "SC-8"] },
        LifeRow { from: State::Due, by: Move::Refuse, to: State::Armed, keeps: &["SC-1", "SC-7", "SC-9"] },
        LifeRow { from: State::Started, by: Move::Finish, to: State::Armed, keeps: &["SC-1", "SC-2", "SC-8"] },
        LifeRow { from: State::Started, by: Move::Finish, to: State::Absent, keeps: &["SC-1"] },
        LifeRow { from: State::Started, by: Move::StopAtBudget, to: State::Due, keeps: &["SC-1"] },
        LifeRow { from: State::Started, by: Move::Fail, to: State::Armed, keeps: &["SC-1", "SC-9"] },
        LifeRow { from: State::Due, by: Move::Lapse, to: State::Armed, keeps: &["SC-1", "SC-3"] },
        LifeRow { from: State::Due, by: Move::Lapse, to: State::Absent, keeps: &["SC-1", "SC-3"] },
        // "any, when an owner's restore lands": every state a stored row can be in.
        LifeRow { from: State::Armed, by: Move::Rebase, to: State::Armed, keeps: &["SC-1", "SC-4"] },
        LifeRow { from: State::Due, by: Move::Rebase, to: State::Armed, keeps: &["SC-1", "SC-4"] },
        LifeRow { from: State::Started, by: Move::Rebase, to: State::Armed, keeps: &["SC-1", "SC-4"] },
        // TRIAL[schedule-1]: the table arms only from absent; a key's hook arms again a row that exists, in any state.
        LifeRow { from: State::Armed, by: Move::Arm, to: State::Armed, keeps: &["SC-1"] },
        LifeRow { from: State::Due, by: Move::Arm, to: State::Armed, keeps: &["SC-1"] },
        LifeRow { from: State::Started, by: Move::Arm, to: State::Started, keeps: &["SC-1"] },
        // TRIAL[schedule-1]: the table disarms only an armed row; a row whose time has come is disarmed the same way.
        LifeRow { from: State::Due, by: Move::Disarm, to: State::Absent, keeps: &["SC-1"] },
        // TRIAL[schedule-2]: `call` judges the armer after the start marker is written, so a refusal also comes from started.
        LifeRow { from: State::Started, by: Move::Refuse, to: State::Armed, keeps: &["SC-1", "SC-7", "SC-9"] },
    ],
};

/// Every invariant of step 3 1.12, by id.
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "SC-1", says: "A row and its place in the due index change together." },
    Invariant { id: "SC-2", says: "A repeating job that is late runs once and then counts on from now." },
    Invariant {
        id: "SC-3",
        says: "A one-time deadline still fires, late, in due order, unless its own rule lets it lapse; an occurrence that lapsed never runs.",
    },
    Invariant { id: "SC-4", says: "After an owner's restore, no missed repeat runs, not even once; a one-time deadline stands." },
    Invariant { id: "SC-5", says: "On a restored copy that has not joined, no due row that came with the image is started." },
    Invariant {
        id: "SC-6",
        says: "The Schedule holds time only and starts nothing: tick asks it what is due, claims each as a Run and passes each through call.",
    },
    Invariant { id: "SC-7", says: "Each firing is judged again: the armer's Grant is looked up when it fires." },
    Invariant {
        id: "SC-8",
        says: "Nothing fires before its due time by the recording clock, and a clock set back does not make a fired job fire again.",
    },
    Invariant {
        id: "SC-9",
        says: "A failure, also a start that was cut short, makes the next due time later; it never makes the job fire in a loop.",
    },
];
