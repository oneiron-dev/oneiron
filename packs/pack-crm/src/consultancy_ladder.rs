// PORTED FROM crates/oneiron/src/campaign/presets/validate.rs, presets/content.rs lines 12-53 @ fc850abbb26
//! The checks a shipped consultancy ladder must pass before it is put: the eight stages in their order, each earned
//! from the one before by its one class of evidence and by nothing else; every coded reply on its disposition; a
//! no-show's recovery whole; the lane's clocks; the snooze of a "later" reply (FIX 9665). The ladder's rows are a
//! file (need G93); the chain they must equal and the checks stay code.
//!
//! The bump delay and three dispositions are the owner's Settings (`crm.no_show.bump_after_secs`,
//! `crm.reply.referral`, `crm.reply.objection`, `crm.reply.not_interested`): the check holds a ladder to their
//! values, today's defaults in [`ConsultancyDials::default`].

use crate::ladder::{
    Ladder, NO_SHOW_BUMP_AFTER_SECS, NoShowRecoveryRule, ReplyCode, ReplyDisposition, StageEvidenceClass, StageKey,
    check_ladder,
};
use crate::stage_moves::LaneFreshness;

/// The stage a "now" reply earns.
pub const STAGE_REPLIED: &str = "replied";

/// The pipeline: the stage order and the one class of evidence that earns each. A membership is no stage, so
/// `member` and `cold` are not in it.
pub const CONSULTANCY_STAGE_EVIDENCE: [(&str, StageEvidenceClass); 8] = [
    (STAGE_REPLIED, StageEvidenceClass::MeaningfulReply),
    ("call_booked", StageEvidenceClass::CalendarEvent),
    ("call_held", StageEvidenceClass::CalendarEventOutcome),
    ("proposal_sent", StageEvidenceClass::DocumentArtifactAndSendReceipt),
    ("deposit_paid", StageEvidenceClass::CounterpartyLedger),
    ("audit_active", StageEvidenceClass::TaskListProgress),
    ("audit_complete", StageEvidenceClass::TaskListProgress),
    ("desk_client", StageEvidenceClass::RecurringCommitment),
];

/// Every coded reply, each of which a consultancy ladder routes.
pub const REPLY_CODES: [ReplyCode; 6] = [
    ReplyCode::PositiveNow,
    ReplyCode::PositiveLater,
    ReplyCode::Referral,
    ReplyCode::Objection,
    ReplyCode::NotInterested,
    ReplyCode::Complaint,
];

/// The owner's values the check holds a ladder to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsultancyDials {
    pub bump_after_secs: u64,
    pub referral: ReplyDisposition,
    pub objection: ReplyDisposition,
    pub not_interested: ReplyDisposition,
}

impl Default for ConsultancyDials {
    fn default() -> Self {
        ConsultancyDials {
            bump_after_secs: NO_SHOW_BUMP_AFTER_SECS,
            referral: ReplyDisposition::RouteReferral,
            objection: ReplyDisposition::RecordOnly,
            not_interested: ReplyDisposition::Exit,
        }
    }
}

/// The disposition `code` must route to under `dials`.
pub fn consultancy_disposition(code: ReplyCode, dials: &ConsultancyDials) -> ReplyDisposition {
    match code {
        ReplyCode::PositiveNow => ReplyDisposition::Promote { stage: StageKey(STAGE_REPLIED.to_owned()) },
        ReplyCode::PositiveLater => ReplyDisposition::Snooze,
        ReplyCode::Referral => dials.referral.clone(),
        ReplyCode::Objection => dials.objection.clone(),
        ReplyCode::NotInterested => dials.not_interested.clone(),
        ReplyCode::Complaint => ReplyDisposition::Suppress,
    }
}

/// The snooze of a "later" reply as dials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnoozePolicy {
    pub min_secs: u64,
    pub default_secs: u64,
    pub max_secs: u64,
    pub wake_on_new_trigger: bool,
    pub restart_touch_index: u32,
}

/// FIX 9665: the default sits inside its own range, and a re-entry restarts at the first touch. Zero is an
/// immediate wake; the shipped 60 to 90 days are where a ladder starts, not a range it must match.
pub fn check_snooze_policy(policy: &SnoozePolicy) -> Result<(), String> {
    if !(policy.min_secs..=policy.max_secs).contains(&policy.default_secs) {
        return Err(format!(
            "default snooze {} is outside its range {}..={}",
            policy.default_secs, policy.min_secs, policy.max_secs
        ));
    }
    crate::stage_moves::check_reentry_touch(policy.restart_touch_index).map_err(str::to_owned)
}

/// A warm reconnect needs a real earlier reference, and the lane's clocks are not zero.
pub fn check_lane_policy(warm_requires_evidence: bool, freshness: LaneFreshness) -> Result<(), String> {
    if !warm_requires_evidence {
        return Err("warm reconnect must require prior-thread or relationship evidence".into());
    }
    if freshness.trigger_fresh_for_secs == 0 || freshness.prior_touch_warm_for_secs == 0 {
        return Err("lane clocks must be non-zero".into());
    }
    Ok(())
}

/// The ladder's checks in the old order: the ladder reads one way, the pipeline is the chain, every reply is on
/// its disposition, the recovery is whole.
pub fn check_consultancy_ladder(ladder: &Ladder, dials: &ConsultancyDials) -> Result<(), String> {
    check_ladder(ladder).map_err(|err| format!("stage ladder: {err}"))?;
    check_pipeline(ladder)?;
    for code in REPLY_CODES {
        let Some(route) = ladder.reply_routes.iter().find(|route| route.code == code) else {
            return Err(format!("reply code {code:?} is not routed"));
        };
        let wanted = consultancy_disposition(code, dials);
        if route.disposition != wanted {
            return Err(format!("reply code {code:?} must route to {wanted:?}, found {:?}", route.disposition));
        }
    }
    check_no_show_recovery(&ladder.no_show_recovery, dials.bump_after_secs)
}

/// The eight stages in order, each earned from the one before by its class, and exactly eight transitions: a
/// ninth would be a second way into a stage or one that skips a stage (a repeated pair is refused already).
fn check_pipeline(ladder: &Ladder) -> Result<(), String> {
    let declared: Vec<&str> = ladder.stages.iter().map(|stage| stage.key.0.as_str()).collect();
    let chain = CONSULTANCY_STAGE_EVIDENCE.map(|(stage, _)| stage);
    if declared != chain {
        return Err(format!("stage order must be {chain:?}, found {declared:?}"));
    }
    for (index, (stage, class)) in CONSULTANCY_STAGE_EVIDENCE.into_iter().enumerate() {
        let from = index.checked_sub(1).map(|previous| CONSULTANCY_STAGE_EVIDENCE[previous].0);
        let earned = ladder.transitions.iter().any(|rule| {
            rule.to.0 == stage && rule.from.as_ref().map(|key| key.0.as_str()) == from && rule.evidence_class == class
        });
        if !earned {
            return Err(format!(
                "stage {stage} must be earned from {} by {} evidence",
                from.unwrap_or("no prior stage"),
                class.as_str()
            ));
        }
    }
    if ladder.transitions.len() != CONSULTANCY_STAGE_EVIDENCE.len() {
        return Err(format!(
            "the pipeline is exactly {} transitions, found {}",
            CONSULTANCY_STAGE_EVIDENCE.len(),
            ladder.transitions.len()
        ));
    }
    Ok(())
}

/// A same-day reschedule, the bump at the owner's delay, then a snooze.
fn check_no_show_recovery(rule: &NoShowRecoveryRule, bump_after_secs: u64) -> Result<(), String> {
    if !rule.same_day_reschedule {
        return Err("no-show recovery must offer a same-day reschedule".into());
    }
    if rule.bump_after_secs != bump_after_secs {
        return Err(format!("no-show bump must be {bump_after_secs} seconds, found {}", rule.bump_after_secs));
    }
    if !rule.snooze_after_failed_bump {
        return Err("no-show recovery must snooze after a failed bump".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::{ReplyRouteRule, StageDefinition, StageTransitionRule};

    fn consultancy() -> Ladder {
        let dials = ConsultancyDials::default();
        Ladder {
            key: "consultancy".into(),
            stages: CONSULTANCY_STAGE_EVIDENCE
                .map(|(k, _)| StageDefinition { key: StageKey(k.into()), label: k.into() })
                .to_vec(),
            transitions: CONSULTANCY_STAGE_EVIDENCE
                .iter()
                .enumerate()
                .map(|(n, (to, class))| StageTransitionRule {
                    from: n.checked_sub(1).map(|p| StageKey(CONSULTANCY_STAGE_EVIDENCE[p].0.into())),
                    to: StageKey((*to).into()),
                    evidence_class: *class,
                    owner_attested_allowed: false,
                })
                .collect(),
            reply_routes: REPLY_CODES
                .map(|code| ReplyRouteRule { code, disposition: consultancy_disposition(code, &dials) })
                .to_vec(),
            no_show_recovery: NoShowRecoveryRule { same_day_reschedule: true, bump_after_secs: NO_SHOW_BUMP_AFTER_SECS, snooze_after_failed_bump: true },
        }
    }

    #[test]
    fn the_consultancy_ladder_is_the_chain_and_nothing_beside_it() {
        let dials = ConsultancyDials::default();
        assert_eq!(check_consultancy_ladder(&consultancy(), &dials), Ok(()));
        let mut skip = consultancy();
        skip.transitions.push(StageTransitionRule {
            from: Some(StageKey("replied".into())),
            to: StageKey("proposal_sent".into()),
            evidence_class: StageEvidenceClass::MeaningfulReply,
            owner_attested_allowed: false,
        });
        assert_eq!(check_consultancy_ladder(&skip, &dials), Err("the pipeline is exactly 8 transitions, found 9".into()));
        let mut order = consultancy();
        order.stages.swap(0, 1);
        assert!(check_consultancy_ladder(&order, &dials).unwrap_err().starts_with("stage order must be"));
        let mut class = consultancy();
        class.transitions[1].evidence_class = StageEvidenceClass::MeaningfulReply;
        assert_eq!(check_consultancy_ladder(&class, &dials), Err("stage call_booked must be earned from replied by calendar_event evidence".into()));
    }

    #[test]
    fn replies_and_the_recovery_are_held_to_the_owners_settings() {
        let mut dials = ConsultancyDials::default();
        dials.not_interested = ReplyDisposition::Suppress;
        assert!(check_consultancy_ladder(&consultancy(), &dials).unwrap_err().starts_with("reply code NotInterested must route to"));
        let mut missing = consultancy();
        missing.reply_routes.pop();
        assert_eq!(check_consultancy_ladder(&missing, &ConsultancyDials::default()), Err("reply code Complaint is not routed".into()));
        let slow = ConsultancyDials { bump_after_secs: 60, ..ConsultancyDials::default() };
        assert_eq!(check_consultancy_ladder(&consultancy(), &slow), Err("no-show bump must be 60 seconds, found 259200".into()));
        let mut bare = consultancy();
        bare.no_show_recovery.snooze_after_failed_bump = false;
        assert_eq!(check_consultancy_ladder(&bare, &ConsultancyDials::default()), Err("no-show recovery must snooze after a failed bump".into()));
    }

    #[test]
    fn fix_9665_a_snooze_default_sits_inside_its_range_and_restarts_at_touch_one() {
        let ok = SnoozePolicy { min_secs: 0, default_secs: 0, max_secs: 10, wake_on_new_trigger: false, restart_touch_index: 0 };
        assert_eq!(check_snooze_policy(&ok), Ok(()));
        assert_eq!(check_snooze_policy(&SnoozePolicy { default_secs: 11, ..ok }), Err("default snooze 11 is outside its range 0..=10".into()));
        assert_eq!(check_snooze_policy(&SnoozePolicy { restart_touch_index: 2, ..ok }), Err("campaign re-entry restarts at touch 1".into()));
        let fresh = LaneFreshness { trigger_fresh_for_secs: 1, prior_touch_warm_for_secs: 0 };
        assert_eq!(check_lane_policy(true, fresh), Err("lane clocks must be non-zero".into()));
        assert!(check_lane_policy(false, LaneFreshness { prior_touch_warm_for_secs: 1, ..fresh }).is_err());
    }
}
