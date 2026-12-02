// PORTED FROM crates/oneiron/src/engine_executor/repl.rs @ fc850abbb26 (the moves at an entry and at a step's end)
// PORTED FROM crates/oneiron/src/engine_executor/repl/deadline.rs @ fc850abbb26 (the check of a kept program)
//! The state table of a run's steps: what an entry does first, what a kept program must still match, and what a
//! step's end leads to. The spine reads the rows and acts; these rules choose.
//!
//! No rule here ends a try by a count of steps or by time (LOOP-I5): the old soft step limit is not carried.

/// How a run stood when the entry found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStanding {
    /// Its last step closed with the run complete: nothing runs again.
    Complete,
    /// It is parked on one wait.
    Parked { pause_pending: bool, reply_delivered: bool, teaching_drifted: bool },
    /// A step was opened and its program kept, but the step was not closed (a stop, a deadline).
    StepOpened,
    /// Every step it has is closed and it goes on.
    StepsClosed,
}

/// What an entry does first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryMove {
    /// The run is complete: answer its status, run nothing.
    AnswerComplete,
    /// A person's pause reached the parked run first: it holds at the wait, its reply kept for the resume.
    PauseAtWait,
    /// The wait's reply is there: the run goes on at the step after the parked one.
    ResumeAfterWait,
    /// The run stays parked on its wait.
    StayParked,
    /// The opened step runs its kept program again, under the same ids, before any new model call (LOOP-I3).
    RunKeptProgram,
    /// The next step asks the model.
    AskModel,
}

/// Why an entry is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryRefusal {
    /// A resumed run asks the model again, so under the teaching it committed to.
    TeachingChanged,
    /// The run's steps moved past the kept step's place.
    FrontierMoved,
    /// The kept step's frozen moment or seed changed.
    DeterminismChanged,
    /// The kept program's digest changed.
    ProgramChanged,
}

impl EntryRefusal {
    /// The old executor's words.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::TeachingChanged => "engine executor config changed for existing run",
            Self::FrontierMoved => "the run's record moved past its pending step's frontier",
            Self::DeterminismChanged => "the pending step's frozen clock or RNG seed changed",
            Self::ProgramChanged => "the pending step's stored program changed",
        }
    }
}

/// What an entry does first, in the old order: a complete run runs nothing; a parked run takes a pending pause
/// before its delivered reply, and resumes only under the teaching it committed to; an opened step runs its kept
/// program before any new model call.
///
/// # Errors
///
/// [`EntryRefusal::TeachingChanged`] for a delivered reply whose run's teaching drifted.
pub const fn entry_move(standing: RunStanding) -> Result<EntryMove, EntryRefusal> {
    Ok(match standing {
        RunStanding::Complete => EntryMove::AnswerComplete,
        RunStanding::Parked { pause_pending: true, .. } => EntryMove::PauseAtWait,
        RunStanding::Parked { reply_delivered: true, teaching_drifted: true, .. } => {
            return Err(EntryRefusal::TeachingChanged);
        }
        RunStanding::Parked { reply_delivered: true, .. } => EntryMove::ResumeAfterWait,
        RunStanding::Parked { .. } => EntryMove::StayParked,
        RunStanding::StepOpened => EntryMove::RunKeptProgram,
        RunStanding::StepsClosed => EntryMove::AskModel,
    })
}

/// What an opened step kept, and what the run holds now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptProgramCheck<'a> {
    /// The kept step's number.
    pub kept_step: u64,
    /// How many steps of the run are closed.
    pub closed_steps: u64,
    /// The frozen moment and seed the step kept, and the run's now (opaque bytes to compare).
    pub kept_determinism: &'a [u8],
    pub run_determinism: &'a [u8],
    /// The digest the step kept of its program, and the digest of the program as read again.
    pub kept_program_digest: &'a [u8],
    pub read_program_digest: &'a [u8],
}

/// Whether a kept program may run again, in the old order of its checks: its place, then its moment and seed,
/// then its bytes. A step that does not check out holds: the entry commits nothing.
///
/// # Errors
///
/// The first check that fails.
pub fn check_kept_program(check: &KeptProgramCheck<'_>) -> Result<(), EntryRefusal> {
    if check.kept_step != check.closed_steps {
        return Err(EntryRefusal::FrontierMoved);
    }
    if check.kept_determinism != check.run_determinism {
        return Err(EntryRefusal::DeterminismChanged);
    }
    if check.kept_program_digest != check.read_program_digest {
        return Err(EntryRefusal::ProgramChanged);
    }
    Ok(())
}

/// How a step's program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramEnd {
    /// The program parked on one wait (an act that asks, a reply it waits for).
    pub waits: bool,
    /// The program said it is done.
    pub done: bool,
    /// The agent declined its task (its own refusal).
    pub declined: bool,
}

/// How a step ends: a wait wins over done; done or declined completes the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepEnding {
    Waits,
    /// Complete; `declined` says nothing more is said on the agent's behalf.
    Complete { declined: bool },
    GoesOn,
}

#[must_use]
pub const fn step_ending(end: ProgramEnd) -> StepEnding {
    if end.waits {
        StepEnding::Waits
    } else if end.done || end.declined {
        StepEnding::Complete { declined: end.declined }
    } else {
        StepEnding::GoesOn
    }
}

/// Whether the step's trailing speech is posted as its implicit speak: only when the run completes and the agent
/// did not decline.
#[must_use]
pub const fn posts_trailing_speech(ending: StepEnding) -> bool {
    matches!(ending, StepEnding::Complete { declined: false })
}

/// What the run does once the step closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepMove {
    /// The run is complete.
    Complete,
    /// A person's pause holds it (at its wait, or before the next model call).
    Pause,
    /// A reply landed while the step ran: the run goes on here, with no round trip through its host.
    ResumeAfterWait,
    /// The run parks on its wait.
    Park,
    /// The next step.
    NextStep,
}

/// What a closed step leads to, in the old order: a waiting step takes a pending pause first, then a reply already
/// delivered, else parks; a complete run ends; a step that goes on stops at a pause it took, else goes on.
#[must_use]
pub const fn step_move(ending: StepEnding, pause_taken: bool, reply_delivered: bool) -> StepMove {
    match ending {
        StepEnding::Waits if pause_taken => StepMove::Pause,
        StepEnding::Waits if reply_delivered => StepMove::ResumeAfterWait,
        StepEnding::Waits => StepMove::Park,
        StepEnding::Complete { .. } => StepMove::Complete,
        StepEnding::GoesOn if pause_taken => StepMove::Pause,
        StepEnding::GoesOn => StepMove::NextStep,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn parked(pause_pending: bool, reply_delivered: bool, teaching_drifted: bool) -> RunStanding {
        RunStanding::Parked { pause_pending, reply_delivered, teaching_drifted }
    }

    #[test]
    fn an_entry_runs_nothing_again_for_a_complete_run_and_the_kept_program_before_a_model_call() {
        assert_eq!(entry_move(RunStanding::Complete), Ok(EntryMove::AnswerComplete));
        assert_eq!(entry_move(RunStanding::StepOpened), Ok(EntryMove::RunKeptProgram));
        assert_eq!(entry_move(RunStanding::StepsClosed), Ok(EntryMove::AskModel));
    }

    #[test]
    fn a_parked_entry_takes_the_pause_before_the_reply_and_refuses_a_drifted_teaching() {
        assert_eq!(entry_move(parked(true, true, true)), Ok(EntryMove::PauseAtWait));
        assert_eq!(entry_move(parked(false, true, true)), Err(EntryRefusal::TeachingChanged));
        assert_eq!(entry_move(parked(false, true, false)), Ok(EntryMove::ResumeAfterWait));
        assert_eq!(entry_move(parked(false, false, true)), Ok(EntryMove::StayParked));
        assert_eq!(EntryRefusal::TeachingChanged.reason(), "engine executor config changed for existing run");
    }

    #[test]
    fn a_kept_program_is_checked_place_then_seed_then_bytes() {
        let ok = KeptProgramCheck {
            kept_step: 3,
            closed_steps: 3,
            kept_determinism: b"seed-1",
            run_determinism: b"seed-1",
            kept_program_digest: b"d1",
            read_program_digest: b"d1",
        };
        assert_eq!(check_kept_program(&ok), Ok(()));
        let all_wrong = KeptProgramCheck { closed_steps: 4, run_determinism: b"seed-2", read_program_digest: b"d2", ..ok };
        assert_eq!(check_kept_program(&all_wrong), Err(EntryRefusal::FrontierMoved));
        assert_eq!(check_kept_program(&KeptProgramCheck { closed_steps: 3, ..all_wrong }), Err(EntryRefusal::DeterminismChanged));
        assert_eq!(check_kept_program(&KeptProgramCheck { read_program_digest: b"d2", ..ok }), Err(EntryRefusal::ProgramChanged));
    }

    #[test]
    fn a_wait_wins_over_done_and_a_decline_speaks_nothing() {
        let end = |waits, done, declined| step_ending(ProgramEnd { waits, done, declined });
        assert_eq!(end(true, true, true), StepEnding::Waits);
        assert_eq!(end(false, true, false), StepEnding::Complete { declined: false });
        assert_eq!(end(false, false, true), StepEnding::Complete { declined: true });
        assert_eq!(end(false, false, false), StepEnding::GoesOn);
        assert!(posts_trailing_speech(end(false, true, false)));
        assert!(!posts_trailing_speech(end(false, true, true)));
        assert!(!posts_trailing_speech(end(true, true, false)));
        assert!(!posts_trailing_speech(end(false, false, false)));
    }

    #[test]
    fn a_closed_step_moves_by_the_old_precedence_and_never_by_a_count() {
        assert_eq!(step_move(StepEnding::Waits, true, true), StepMove::Pause);
        assert_eq!(step_move(StepEnding::Waits, false, true), StepMove::ResumeAfterWait);
        assert_eq!(step_move(StepEnding::Waits, false, false), StepMove::Park);
        assert_eq!(step_move(StepEnding::Complete { declined: false }, true, true), StepMove::Complete);
        assert_eq!(step_move(StepEnding::GoesOn, true, false), StepMove::Pause);
        assert_eq!(step_move(StepEnding::GoesOn, false, false), StepMove::NextStep);
    }
}
