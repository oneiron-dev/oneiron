// PORTED FROM crates/oneiron/src/campaign/stage/reentry.rs, stage/reply.rs, stage/outcome.rs @ fc850abbb26
//! What a coded reply, a meeting's outcome and a membership's history move, decided over plain values. The reads
//! (the person's current stage, the outcome claim, the membership head) and the writes are the spine's; these
//! functions take what was read and answer what follows.
//!
//! A stage moves only on evidence the ladder names (CRM-I2). Silence about a meeting is never "held": only an
//! outcome read as held may advance, a no-show or a meeting called off before it began routes to the recovery, and
//! an unknown outcome changes nothing.

use crate::ladder::{
    Ladder, NoShowRecoveryRule, ReplyCode, ReplyDisposition, StageEvidenceClass, StageKey, StageTransitionRule,
    evidence_class_rule, reply_disposition, transition_rule,
};
use crate::member_fold::MemberState;

/// When a pause wakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeCondition {
    At(u64),
    NewTrigger,
    AtOrNewTrigger { at: u64 },
}

/// The moment a dated wake falls due; `None` for a wake on a trigger alone.
pub fn wake_due(wake: WakeCondition) -> Option<u64> {
    match wake {
        WakeCondition::At(at) | WakeCondition::AtOrNewTrigger { at } => Some(at),
        WakeCondition::NewTrigger => None,
    }
}

/// The paused state a wake gives: at least one field set, both for `AtOrNewTrigger`.
pub fn paused_state(wake: WakeCondition) -> MemberState {
    match wake {
        WakeCondition::At(until) => MemberState::Paused { until: Some(until), new_trigger: None },
        WakeCondition::NewTrigger => MemberState::Paused { until: None, new_trigger: Some(true) },
        WakeCondition::AtOrNewTrigger { at } => MemberState::Paused { until: Some(at), new_trigger: Some(true) },
    }
}

/// A re-entry restarts at the first touch; any other index is refused.
pub fn check_reentry_touch(restart_touch_index: u32) -> Result<(), &'static str> {
    if restart_touch_index == 0 { Ok(()) } else { Err("campaign re-entry restarts at touch 1") }
}

/// The snooze a "later" reply gives: `crm.reply.snooze_secs` and whether a new trigger also wakes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplySnooze {
    pub snooze_secs: u64,
    pub wake_on_new_trigger: bool,
}

/// The wake of a reply's snooze (FIX 9667): dated from when the reply arrived, not from when it was handled. A sum
/// past the clock's range ends at its last second, which no wake reaches: the pause keeps its length, never wraps.
pub fn reply_snooze_wake(occurred_at: u64, snooze: ReplySnooze) -> WakeCondition {
    let at = occurred_at.saturating_add(snooze.snooze_secs);
    if snooze.wake_on_new_trigger { WakeCondition::AtOrNewTrigger { at } } else { WakeCondition::At(at) }
}

/// What one coded reply does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplyMove<'a> {
    /// Earn a stage under this rule; the reply message is its evidence.
    Promote(&'a StageTransitionRule),
    Snooze(WakeCondition),
    Referral,
    Exit,
    Suppress,
    /// A code the ladder does not route, a record-only route, or a promotion no transition allows from here: a
    /// statement of the ladder's, not an error.
    NoChange,
}

/// The move the ladder gives a coded reply of a person whose stage is `from`. The ladder is checked first.
pub fn reply_move<'a>(
    ladder: &'a Ladder,
    from: Option<&StageKey>,
    code: ReplyCode,
    occurred_at: u64,
    snooze: ReplySnooze,
) -> Result<ReplyMove<'a>, &'static str> {
    crate::ladder::check_ladder(ladder)?;
    Ok(match reply_disposition(ladder, code) {
        None | Some(ReplyDisposition::RecordOnly) => ReplyMove::NoChange,
        Some(ReplyDisposition::Promote { stage }) => {
            transition_rule(ladder, from, stage).map_or(ReplyMove::NoChange, ReplyMove::Promote)
        }
        Some(ReplyDisposition::Snooze) => ReplyMove::Snooze(reply_snooze_wake(occurred_at, snooze)),
        Some(ReplyDisposition::RouteReferral) => ReplyMove::Referral,
        Some(ReplyDisposition::Exit) => ReplyMove::Exit,
        Some(ReplyDisposition::Suppress) => ReplyMove::Suppress,
    })
}

/// A meeting's outcome as `meetings` or `calendar` records it. // NAMES[calendar]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventOutcome {
    Held,
    NoShow,
    CancelledPreStart,
    Unknown,
}

/// One leg of a no-show's recovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoShowRecoveryStep {
    SameDayReschedule,
    BumpAfter { delay_secs: u64 },
    Snooze,
}

/// The recovery's legs in their fixed order: a same-day reschedule, the bump, a snooze. Each but the bump is a
/// dial the ladder can drop; the order is not.
pub fn no_show_recovery_steps(rule: &NoShowRecoveryRule) -> Vec<NoShowRecoveryStep> {
    let mut steps = Vec::with_capacity(3);
    if rule.same_day_reschedule {
        steps.push(NoShowRecoveryStep::SameDayReschedule);
    }
    steps.push(NoShowRecoveryStep::BumpAfter { delay_secs: rule.bump_after_secs });
    if rule.snooze_after_failed_bump {
        steps.push(NoShowRecoveryStep::Snooze);
    }
    steps
}

/// What one meeting outcome does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutcomeMove<'a> {
    /// Earn a stage under this rule; the outcome claim is its evidence.
    Promote(&'a StageTransitionRule),
    Recover(Vec<NoShowRecoveryStep>),
    NoChange,
}

/// The move a meeting's outcome gives a person whose stage is `from`. `outcome` is `None` for silence, which is
/// never held. The ladder is checked first.
pub fn outcome_move<'a>(
    ladder: &'a Ladder,
    from: Option<&StageKey>,
    outcome: Option<EventOutcome>,
) -> Result<OutcomeMove<'a>, &'static str> {
    crate::ladder::check_ladder(ladder)?;
    Ok(match outcome {
        Some(EventOutcome::Held) => evidence_class_rule(ladder, from, StageEvidenceClass::CalendarEventOutcome)
            .map_or(OutcomeMove::NoChange, OutcomeMove::Promote),
        Some(EventOutcome::NoShow | EventOutcome::CancelledPreStart) => {
            OutcomeMove::Recover(no_show_recovery_steps(&ladder.no_show_recovery))
        }
        Some(EventOutcome::Unknown) | None => OutcomeMove::NoChange,
    })
}

/// What a membership can honestly claim of an earlier relationship.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MembershipHistory<R> {
    /// When the enrolling trigger was seen.
    pub trigger_observed_at: u64,
    /// A real earlier thread, if one exists.
    pub prior_thread_ref: Option<String>,
    /// A real earlier piece of relationship evidence, if one exists.
    pub prior_relationship_evidence_ref: Option<R>,
    /// When the last earlier touch happened.
    pub prior_touch_at: Option<u64>,
}

/// How fresh a trigger and a touch must be: the campaign's own numbers, never a number of the engine's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneFreshness {
    pub trigger_fresh_for_secs: u64,
    pub prior_touch_warm_for_secs: u64,
}

/// The lane of a first touch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutreachLane<R> {
    Cold,
    /// A real earlier relationship, with the reference that proves it, for the copy to use.
    WarmReconnect { thread_ref: Option<String>, relationship_evidence_ref: Option<R> },
}

/// The lane one membership earns at `now`. A warm reconnect needs a real reference (a thread that is not blank, or
/// relationship evidence), a trigger still fresh, and an earlier touch still warm; a touch with no date is carried
/// by its reference alone. A lane is no stage: nothing here is evidence.
pub fn outreach_lane<R: Clone>(history: &MembershipHistory<R>, fresh: LaneFreshness, now: u64) -> OutreachLane<R> {
    let thread_ref = history.prior_thread_ref.as_deref().map(str::trim).filter(|thread| !thread.is_empty());
    let relationship_evidence_ref = history.prior_relationship_evidence_ref.clone();
    if thread_ref.is_none() && relationship_evidence_ref.is_none() {
        return OutreachLane::Cold;
    }
    if now.saturating_sub(history.trigger_observed_at) > fresh.trigger_fresh_for_secs {
        return OutreachLane::Cold;
    }
    if history.prior_touch_at.is_some_and(|at| now.saturating_sub(at) > fresh.prior_touch_warm_for_secs) {
        return OutreachLane::Cold;
    }
    OutreachLane::WarmReconnect { thread_ref: thread_ref.map(str::to_owned), relationship_evidence_ref }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::{NO_SHOW_BUMP_AFTER_SECS, ReplyRouteRule, StageDefinition};
    use proptest::prelude::*;

    fn key(k: &str) -> StageKey {
        StageKey(k.into())
    }

    fn ladder() -> Ladder {
        use StageEvidenceClass::*;
        let rule = |from: Option<&str>, to: &str, evidence_class| StageTransitionRule {
            from: from.map(key),
            to: key(to),
            evidence_class,
            owner_attested_allowed: false,
        };
        let route = |code, disposition| ReplyRouteRule { code, disposition };
        Ladder {
            key: "consultancy".into(),
            stages: ["replied", "call_held"].map(|k| StageDefinition { key: key(k), label: k.into() }).to_vec(),
            transitions: vec![rule(None, "replied", MeaningfulReply), rule(Some("replied"), "call_held", CalendarEventOutcome)],
            reply_routes: vec![
                route(ReplyCode::PositiveNow, ReplyDisposition::Promote { stage: key("replied") }),
                route(ReplyCode::PositiveLater, ReplyDisposition::Snooze),
                route(ReplyCode::Referral, ReplyDisposition::RouteReferral),
                route(ReplyCode::Objection, ReplyDisposition::RecordOnly),
                route(ReplyCode::NotInterested, ReplyDisposition::Exit),
                route(ReplyCode::Complaint, ReplyDisposition::Suppress),
            ],
            no_show_recovery: NoShowRecoveryRule { same_day_reschedule: true, bump_after_secs: NO_SHOW_BUMP_AFTER_SECS, snooze_after_failed_bump: true },
        }
    }

    const SNOOZE: ReplySnooze = ReplySnooze { snooze_secs: 5_184_000, wake_on_new_trigger: false };

    #[test]
    fn the_ladder_routes_each_coded_reply_and_a_promotion_needs_a_transition() {
        let l = ladder();
        let m = |from: Option<&str>, code| reply_move(&l, from.map(key).as_ref(), code, 100, SNOOZE).unwrap();
        assert_eq!(m(None, ReplyCode::PositiveNow), ReplyMove::Promote(&l.transitions[0]));
        assert_eq!(m(Some("replied"), ReplyCode::PositiveNow), ReplyMove::NoChange, "a stage does not go back");
        assert_eq!(m(None, ReplyCode::PositiveLater), ReplyMove::Snooze(WakeCondition::At(5_184_100)));
        assert_eq!(m(None, ReplyCode::Referral), ReplyMove::Referral);
        assert_eq!(m(None, ReplyCode::Objection), ReplyMove::NoChange);
        assert_eq!(m(None, ReplyCode::NotInterested), ReplyMove::Exit);
        assert_eq!(m(None, ReplyCode::Complaint), ReplyMove::Suppress);
        let mut broken = ladder();
        broken.stages.clear();
        assert!(reply_move(&broken, None, ReplyCode::PositiveNow, 0, SNOOZE).is_err());
    }

    #[test]
    fn fix_9667_a_snooze_is_dated_from_the_reply_and_never_wraps() {
        assert_eq!(reply_snooze_wake(u64::MAX - 1, SNOOZE), WakeCondition::At(u64::MAX));
        let both = ReplySnooze { wake_on_new_trigger: true, ..SNOOZE };
        assert_eq!(reply_snooze_wake(10, both), WakeCondition::AtOrNewTrigger { at: 5_184_010 });
        assert_eq!(paused_state(WakeCondition::AtOrNewTrigger { at: 3 }), MemberState::Paused { until: Some(3), new_trigger: Some(true) });
        assert_eq!(paused_state(WakeCondition::NewTrigger), MemberState::Paused { until: None, new_trigger: Some(true) });
        assert_eq!(wake_due(WakeCondition::NewTrigger), None);
        assert_eq!(check_reentry_touch(1), Err("campaign re-entry restarts at touch 1"));
    }

    #[test]
    fn silence_is_never_held_and_a_no_show_routes_to_the_recovery_in_order() {
        let l = ladder();
        let from = Some(key("replied"));
        assert_eq!(outcome_move(&l, from.as_ref(), None).unwrap(), OutcomeMove::NoChange);
        assert_eq!(outcome_move(&l, from.as_ref(), Some(EventOutcome::Unknown)).unwrap(), OutcomeMove::NoChange);
        assert_eq!(outcome_move(&l, from.as_ref(), Some(EventOutcome::Held)).unwrap(), OutcomeMove::Promote(&l.transitions[1]));
        assert_eq!(outcome_move(&l, None, Some(EventOutcome::Held)).unwrap(), OutcomeMove::NoChange);
        let steps = vec![
            NoShowRecoveryStep::SameDayReschedule,
            NoShowRecoveryStep::BumpAfter { delay_secs: 259_200 },
            NoShowRecoveryStep::Snooze,
        ];
        assert_eq!(outcome_move(&l, None, Some(EventOutcome::CancelledPreStart)).unwrap(), OutcomeMove::Recover(steps));
        let mut bare = ladder();
        bare.no_show_recovery = NoShowRecoveryRule { same_day_reschedule: false, bump_after_secs: 7, snooze_after_failed_bump: false };
        assert_eq!(outcome_move(&bare, None, Some(EventOutcome::NoShow)).unwrap(), OutcomeMove::Recover(vec![NoShowRecoveryStep::BumpAfter { delay_secs: 7 }]));
    }

    #[test]
    fn a_warm_lane_needs_a_real_reference_a_fresh_trigger_and_a_warm_touch() {
        let fresh = LaneFreshness { trigger_fresh_for_secs: 10, prior_touch_warm_for_secs: 50 };
        let history = MembershipHistory { trigger_observed_at: 50, prior_thread_ref: Some(" t-1 ".into()), prior_relationship_evidence_ref: None::<u8>, prior_touch_at: None };
        assert_eq!(outreach_lane(&history, fresh, 60), OutreachLane::WarmReconnect { thread_ref: Some("t-1".into()), relationship_evidence_ref: None });
        assert_eq!(outreach_lane(&history, fresh, 61), OutreachLane::Cold, "a stale trigger is cold");
        let blank = MembershipHistory { prior_thread_ref: Some("  ".into()), ..history.clone() };
        assert_eq!(outreach_lane(&blank, fresh, 55), OutreachLane::Cold);
        let cold_touch = MembershipHistory { prior_touch_at: Some(0), ..history.clone() };
        assert_eq!(outreach_lane(&cold_touch, fresh, 55), OutreachLane::Cold, "a touch 55 s old is past a warm window of 50");
        let evidence = MembershipHistory { prior_thread_ref: None, prior_relationship_evidence_ref: Some(7u8), ..history };
        assert_eq!(outreach_lane(&evidence, fresh, 55), OutreachLane::WarmReconnect { thread_ref: None, relationship_evidence_ref: Some(7) });
    }

    proptest! {
        #[test]
        fn a_recovery_always_holds_the_bump_and_keeps_the_order(r in any::<bool>(), s in any::<bool>(), secs in any::<u64>()) {
            let steps = no_show_recovery_steps(&NoShowRecoveryRule { same_day_reschedule: r, bump_after_secs: secs, snooze_after_failed_bump: s });
            let bump = steps.iter().position(|x| *x == NoShowRecoveryStep::BumpAfter { delay_secs: secs }).unwrap();
            prop_assert_eq!(bump, usize::from(r));
            prop_assert_eq!(steps.len(), 1 + usize::from(r) + usize::from(s));
        }
    }
}
