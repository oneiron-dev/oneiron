// PORTED FROM crates/oneiron-store/src/write_envelope/cohort_claims/ladder.rs @ fc850abbb26
//! The stage ladder as data (`crm.ladder`), its validator and the reads over it. The old
//! `crates/oneiron/src/campaign/stage/ladder.rs` re-exported this file.
//!
//! A ladder is stages in order, the transitions that earn a stage on one class of evidence, the route of each coded
//! reply, and the dials of a no-show's recovery. The validator answers "can this ladder be read one way only", not
//! "is this a good sales process": `(from, to)` is unique so a promotion names one rule, and `(from, evidence class)`
//! is unique so evidence chooses its rule from the current stage alone.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The wait after a no-show before the bump, three days: the default of `crm.no_show.bump_after_secs`. A ladder's
/// own `bump_after_secs` is what a recovery reads.
pub const NO_SHOW_BUMP_AFTER_SECS: u64 = 3 * 24 * 60 * 60;
/// Most stages, transitions or reply routes one ladder may hold, each: a ceiling that keeps the process alive.
pub const LADDER_ROWS_CEILING: usize = 4_096;

/// A stage's token.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StageKey(pub String);

/// The class of evidence that moves a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageEvidenceClass {
    /// A real reply of the person's.
    MeaningfulReply,
    CalendarEvent,
    /// An event that resolved to an outcome (held, no-show).
    CalendarEventOutcome,
    /// A document and the receipt that proves it was sent: a proposal.
    DocumentArtifactAndSendReceipt,
    CounterpartyLedger,
    TaskListProgress,
    RecurringCommitment,
}

impl StageEvidenceClass {
    /// The stored word, as serde writes it.
    pub const fn as_str(self) -> &'static str {
        match self {
            StageEvidenceClass::MeaningfulReply => "meaningful_reply",
            StageEvidenceClass::CalendarEvent => "calendar_event",
            StageEvidenceClass::CalendarEventOutcome => "calendar_event_outcome",
            StageEvidenceClass::DocumentArtifactAndSendReceipt => "document_artifact_and_send_receipt",
            StageEvidenceClass::CounterpartyLedger => "counterparty_ledger",
            StageEvidenceClass::TaskListProgress => "task_list_progress",
            StageEvidenceClass::RecurringCommitment => "recurring_commitment",
        }
    }
}

/// Whether earned evidence writes the stage or proposes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromotionMode {
    Auto,
    /// The stage lands proposed, for the owner to rule on.
    Propose,
}

/// One stage; its place in [`Ladder::stages`] is its order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageDefinition {
    pub key: StageKey,
    pub label: String,
}

/// One way to earn a stage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageTransitionRule {
    /// `None`: the person has no stage yet (a membership is no stage).
    pub from: Option<StageKey>,
    pub to: StageKey,
    pub evidence_class: StageEvidenceClass,
    /// Whether the owner's attestation may stand in for evidence, read with the ladder's proposal boundary.
    pub owner_attested_allowed: bool,
}

/// The six coded replies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyCode {
    PositiveNow,
    PositiveLater,
    Referral,
    Objection,
    NotInterested,
    Complaint,
}

/// What a coded reply does. The ladder decides which code lands where; no code holds a fixed action. Tagged
/// outside (`{"promote":{"stage":..}}`), not by a `kind` field as the old JSON was: a stored row's form must read
/// back through the contract's reader, which takes no tag inside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyDisposition {
    Promote { stage: StageKey },
    Snooze,
    RouteReferral,
    RecordOnly,
    Exit,
    Suppress,
}

/// One code and its disposition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyRouteRule {
    pub code: ReplyCode,
    pub disposition: ReplyDisposition,
}

/// A no-show's recovery: a same-day reschedule, then a bump, then a snooze. Each leg is a dial; the order is not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoShowRecoveryRule {
    pub same_day_reschedule: bool,
    pub bump_after_secs: u64,
    pub snooze_after_failed_bump: bool,
}

/// A whole ladder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ladder {
    pub key: String,
    pub stages: Vec<StageDefinition>,
    pub transitions: Vec<StageTransitionRule>,
    pub reply_routes: Vec<ReplyRouteRule>,
    pub no_show_recovery: NoShowRecoveryRule,
}

/// Why a ladder is refused: the old file's words.
pub type LadderRefusal = &'static str;

/// Refuses a ladder that contradicts itself, in the old order: its key, at least one stage, each stage's key and
/// no stage twice, then the transitions, then the reply routes.
pub fn check_ladder(ladder: &Ladder) -> Result<(), LadderRefusal> {
    if [ladder.stages.len(), ladder.transitions.len(), ladder.reply_routes.len()].iter().any(|n| *n > LADDER_ROWS_CEILING) {
        return Err("stage ladder holds over the ceiling of 4096 stages, transitions or reply routes");
    }
    if ladder.key.trim().is_empty() {
        return Err("stage ladder key must not be empty");
    }
    if ladder.stages.is_empty() {
        return Err("stage ladder must declare at least one stage");
    }
    let mut seen = BTreeSet::new();
    for stage in &ladder.stages {
        if stage.key.0.trim().is_empty() {
            return Err("stage key must not be empty");
        }
        if !seen.insert(&stage.key) {
            return Err("stage ladder declares a duplicate stage");
        }
    }
    let mut pairs = BTreeSet::new();
    let mut classes = BTreeSet::new();
    for rule in &ladder.transitions {
        if rule.from.as_ref().is_some_and(|from| !seen.contains(from)) {
            return Err("stage transition leaves an undeclared stage");
        }
        if !seen.contains(&rule.to) {
            return Err("stage transition enters an undeclared stage");
        }
        if !pairs.insert((&rule.from, &rule.to)) {
            return Err("stage ladder declares a duplicate transition");
        }
        if !classes.insert((&rule.from, rule.evidence_class)) {
            return Err("stage ladder declares an ambiguous evidence class");
        }
    }
    let mut codes = BTreeSet::new();
    for route in &ladder.reply_routes {
        if !codes.insert(route.code) {
            return Err("stage ladder routes one reply code twice");
        }
        if let ReplyDisposition::Promote { stage } = &route.disposition
            && !seen.contains(stage)
        {
            return Err("reply route promotes into an undeclared stage");
        }
    }
    Ok(())
}

/// The place of `key` in the ladder's order.
pub fn stage_index(ladder: &Ladder, key: &StageKey) -> Option<usize> {
    ladder.stages.iter().position(|stage| stage.key == *key)
}

/// The rule that moves `from` to `to`.
pub fn transition_rule<'a>(ladder: &'a Ladder, from: Option<&StageKey>, to: &StageKey) -> Option<&'a StageTransitionRule> {
    ladder.transitions.iter().find(|rule| rule.from.as_ref() == from && rule.to == *to)
}

/// The rule that evidence of `class` earns from `from`.
pub fn evidence_class_rule<'a>(
    ladder: &'a Ladder,
    from: Option<&StageKey>,
    class: StageEvidenceClass,
) -> Option<&'a StageTransitionRule> {
    ladder.transitions.iter().find(|rule| rule.from.as_ref() == from && rule.evidence_class == class)
}

/// The earliest stage a sent proposal earns: from there on an owner's attestation is read with the boundary.
pub fn proposal_boundary_index(ladder: &Ladder) -> Option<usize> {
    let places: BTreeMap<&StageKey, usize> = ladder.stages.iter().enumerate().map(|(n, s)| (&s.key, n)).collect();
    ladder
        .transitions
        .iter()
        .filter(|rule| rule.evidence_class == StageEvidenceClass::DocumentArtifactAndSendReceipt)
        .filter_map(|rule| places.get(&rule.to).copied())
        .min()
}

/// The disposition the ladder gives `code`, if it routes it.
pub fn reply_disposition(ladder: &Ladder, code: ReplyCode) -> Option<&ReplyDisposition> {
    ladder.reply_routes.iter().find(|route| route.code == code).map(|route| &route.disposition)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key(k: &str) -> StageKey {
        StageKey(k.into())
    }

    fn rule(from: Option<&str>, to: &str, class: StageEvidenceClass) -> StageTransitionRule {
        StageTransitionRule { from: from.map(key), to: key(to), evidence_class: class, owner_attested_allowed: false }
    }

    fn ladder() -> Ladder {
        use StageEvidenceClass::*;
        Ladder {
            key: "consultancy".into(),
            stages: ["replied", "met", "proposed", "won"].map(|k| StageDefinition { key: key(k), label: k.into() }).to_vec(),
            transitions: vec![
                rule(None, "replied", MeaningfulReply),
                rule(Some("replied"), "met", CalendarEventOutcome),
                rule(Some("met"), "proposed", DocumentArtifactAndSendReceipt),
                rule(Some("proposed"), "won", CounterpartyLedger),
            ],
            reply_routes: vec![
                ReplyRouteRule { code: ReplyCode::PositiveNow, disposition: ReplyDisposition::Promote { stage: key("replied") } },
                ReplyRouteRule { code: ReplyCode::NotInterested, disposition: ReplyDisposition::Exit },
            ],
            no_show_recovery: NoShowRecoveryRule { same_day_reschedule: true, bump_after_secs: NO_SHOW_BUMP_AFTER_SECS, snooze_after_failed_bump: true },
        }
    }

    #[test]
    fn a_ladder_that_contradicts_itself_is_refused_with_the_old_words() {
        assert_eq!(check_ladder(&ladder()), Ok(()));
        let mut l = ladder();
        l.key = " ".into();
        assert_eq!(check_ladder(&l), Err("stage ladder key must not be empty"));
        let mut l = ladder();
        l.stages.push(StageDefinition { key: key("met"), label: String::new() });
        assert_eq!(check_ladder(&l), Err("stage ladder declares a duplicate stage"));
        let mut l = ladder();
        l.transitions.push(rule(Some("lost"), "won", StageEvidenceClass::TaskListProgress));
        assert_eq!(check_ladder(&l), Err("stage transition leaves an undeclared stage"));
        let mut l = ladder();
        l.transitions.push(rule(Some("met"), "proposed", StageEvidenceClass::TaskListProgress));
        assert_eq!(check_ladder(&l), Err("stage ladder declares a duplicate transition"));
        let mut l = ladder();
        l.transitions.push(rule(Some("met"), "won", StageEvidenceClass::DocumentArtifactAndSendReceipt));
        assert_eq!(check_ladder(&l), Err("stage ladder declares an ambiguous evidence class"));
        let mut l = ladder();
        l.reply_routes.push(ReplyRouteRule { code: ReplyCode::NotInterested, disposition: ReplyDisposition::Suppress });
        assert_eq!(check_ladder(&l), Err("stage ladder routes one reply code twice"));
        let mut l = ladder();
        l.reply_routes[0].disposition = ReplyDisposition::Promote { stage: key("lost") };
        assert_eq!(check_ladder(&l), Err("reply route promotes into an undeclared stage"));
        let mut l = ladder();
        l.stages.clear();
        assert_eq!(check_ladder(&l), Err("stage ladder must declare at least one stage"));
    }

    #[test]
    fn the_reads_find_one_rule_and_the_proposal_boundary() {
        let l = ladder();
        assert_eq!(stage_index(&l, &key("proposed")), Some(2));
        assert_eq!(transition_rule(&l, Some(&key("replied")), &key("met")).map(|r| r.evidence_class), Some(StageEvidenceClass::CalendarEventOutcome));
        assert_eq!(evidence_class_rule(&l, None, StageEvidenceClass::MeaningfulReply).map(|r| r.to.clone()), Some(key("replied")));
        assert_eq!(evidence_class_rule(&l, None, StageEvidenceClass::CalendarEvent), None);
        assert_eq!(proposal_boundary_index(&l), Some(2));
        assert_eq!(reply_disposition(&l, ReplyCode::NotInterested), Some(&ReplyDisposition::Exit));
        assert_eq!(reply_disposition(&l, ReplyCode::Complaint), None);
    }

    #[test]
    fn a_ladder_reads_back_from_its_file_form() {
        let bytes = postcard::to_allocvec(&ladder()).unwrap();
        assert_eq!(postcard::from_bytes::<Ladder>(&bytes).unwrap(), ladder());
    }

    proptest! {
        #[test]
        fn a_checked_ladder_names_one_rule_for_each_stage_and_class(
            rows in proptest::collection::vec((0usize..5, 0usize..4, 0usize..7), 0..20),
        ) {
            use StageEvidenceClass::*;
            let classes = [MeaningfulReply, CalendarEvent, CalendarEventOutcome, DocumentArtifactAndSendReceipt, CounterpartyLedger, TaskListProgress, RecurringCommitment];
            let mut l = ladder();
            l.transitions = rows.iter().map(|(from, to, c)| {
                let from = (*from < 4).then(|| l.stages[*from].key.0.clone());
                rule(from.as_deref(), &l.stages[*to].key.0, classes[*c])
            }).collect();
            if check_ladder(&l).is_ok() {
                for r in &l.transitions {
                    prop_assert_eq!(transition_rule(&l, r.from.as_ref(), &r.to), Some(r));
                    prop_assert_eq!(evidence_class_rule(&l, r.from.as_ref(), r.evidence_class), Some(r));
                }
            }
        }
    }
}
