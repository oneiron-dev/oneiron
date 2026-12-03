// PORTED FROM crates/oneiron/src/voice_cascade/cancellation.rs @ fc850abbb26
//! One stop, fanned out: a cut by the person, a verdict, a roster change, a
//! failed output and the end of the call all give one [`StopPlan`], which
//! the spine runs step by step before another chunk is played.

/// Why the output stopped; each has its word in the declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The person took the floor.
    Speaker,
    /// A verdict of `egress.judge` said stop.
    Verdict,
    /// The audience changed mid-output: what was being said was made for
    /// the old one. Stop and hand off; nothing runs again on its own.
    RosterChanged,
    /// The output broke off: a clause could not be spoken, its verdict
    /// could not run, or a part was refused. What was said stays said.
    OutputFailed,
    /// The call ended; never presented as a cut by the person.
    Ended,
}

impl StopReason {
    /// The word the act's receipt ends in for this stop.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Speaker => "voice.cut_by_speaker",
            Self::Verdict => "voice.cut_by_verdict",
            Self::RosterChanged => "voice.cut_roster_changed",
            Self::OutputFailed => "voice.cut_output_failed",
            Self::Ended => "voice.ended",
        }
    }
}

/// One step of a stop, in the order the spine runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopStep {
    /// Drop every queued chunk of the reply.
    DropQueuedSound { epoch: u64 },
    /// Cut the nested model call that writes the reply.
    CancelReply { epoch: u64 },
    /// Cut the nested render of the reply's clauses.
    CancelRender { epoch: u64 },
    /// Tell the player to stop, with the reason.
    TellPlayerStop { epoch: u64, reason: StopReason },
    /// Tell the player the call ended.
    TellCallEnded,
}

/// What a stop must do. The floor's state is already moved when it is
/// made. Every step is run even when one before it failed (one broken
/// provider must not keep the player playing), and running a step again
/// is harmless: a step names its reply's epoch.
#[must_use = "run the stop's steps before another chunk is played"]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StopPlan {
    epoch: Option<u64>,
    reason: StopReason,
    cancel_reply: bool,
}

impl StopPlan {
    pub(crate) fn new(epoch: Option<u64>, reason: StopReason, cancel_reply: bool) -> Self {
        Self { epoch, reason, cancel_reply }
    }

    /// The reply stopped, if one was live.
    #[must_use]
    pub fn epoch(&self) -> Option<u64> {
        self.epoch
    }

    /// Why.
    #[must_use]
    pub fn reason(&self) -> StopReason {
        self.reason
    }

    /// The steps, in order: drop the queue, cut the model call (unless a
    /// verdict let it drain), cut the render, tell the player to stop
    /// (never for the end of the call); then, at the end, tell the player
    /// the call ended.
    #[must_use]
    pub fn steps(&self) -> Vec<StopStep> {
        let mut steps = Vec::with_capacity(4);
        if let Some(epoch) = self.epoch {
            steps.push(StopStep::DropQueuedSound { epoch });
            if self.cancel_reply {
                steps.push(StopStep::CancelReply { epoch });
            }
            steps.push(StopStep::CancelRender { epoch });
            if self.reason != StopReason::Ended {
                steps.push(StopStep::TellPlayerStop { epoch, reason: self.reason });
            }
        }
        if self.reason == StopReason::Ended {
            steps.push(StopStep::TellCallEnded);
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_drops_the_queue_then_cuts_the_call_and_the_render_then_tells_the_player() {
        let plan = StopPlan::new(Some(3), StopReason::Speaker, true);
        assert_eq!(
            plan.steps(),
            vec![
                StopStep::DropQueuedSound { epoch: 3 },
                StopStep::CancelReply { epoch: 3 },
                StopStep::CancelRender { epoch: 3 },
                StopStep::TellPlayerStop { epoch: 3, reason: StopReason::Speaker },
            ]
        );
        assert_eq!(plan.reason().word(), "voice.cut_by_speaker");
    }

    #[test]
    fn the_end_is_never_a_cut_and_is_told_with_or_without_a_reply() {
        assert_eq!(StopPlan::new(None, StopReason::Ended, true).steps(), vec![StopStep::TellCallEnded]);
        let steps = StopPlan::new(Some(1), StopReason::Ended, true).steps();
        assert_eq!(steps.last(), Some(&StopStep::TellCallEnded));
        assert!(!steps.iter().any(|step| matches!(step, StopStep::TellPlayerStop { .. })));
    }

    #[test]
    fn a_verdict_that_lets_the_call_drain_does_not_cut_it() {
        let steps = StopPlan::new(Some(2), StopReason::Verdict, false).steps();
        assert!(!steps.contains(&StopStep::CancelReply { epoch: 2 }));
        assert!(steps.contains(&StopStep::DropQueuedSound { epoch: 2 }));
    }
}
