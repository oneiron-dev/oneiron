// PORTED FROM crates/oneiron/src/llm/decision/questions/arrival.rs @ fc850abbb26
//! The label a later fact gives an answer, and how an answer's window closes. Also ported here: the window's end and
//! its close from `windows.rs` (lines 52-113 and 344-370) and the silence label's standing from `outcomes.rs`
//! (lines 319-383). Pure: whether the asker may read the fact, the unit, the fact's subject and sources, whether the
//! answer still stands and whether the fact's subject is linked to the unit are read by the spine (the Gate's view)
//! before these rules run, and each is a plain argument here.

use crate::outcome_binding::{OutcomeBinding, OutcomeSource};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Moment;

/// Milliseconds in a second: a binding's horizon is written in seconds, a moment is in milliseconds.
const MILLISECONDS_IN_A_SECOND: u64 = 1_000;

/// What a fact's row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactSubject<'a> {
    /// A row (an entity).
    Row,
    /// An edge of this relation.
    Edge { relation: &'a str },
}

/// The status an edge's provenance fact gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeStatus {
    Proposed,
    Confirmed,
    Disputed,
    Retracted,
}

/// A fact's value as the rule reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactValue<'a> {
    /// A plain value as text: a text value as itself, any other value as its display text.
    Text(&'a str),
    /// A stage of a person in a campaign.
    Stage { campaign: &'a str, stage: &'a str },
    /// An edge's provenance.
    Provenance(EdgeStatus),
}

/// One fact as the label rule reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactSeen<'a> {
    pub predicate: &'a str,
    pub subject: FactSubject<'a>,
    pub value: FactValue<'a>,
    /// When the fact happened.
    pub occurred_at: Moment,
    /// The question the fact is itself an answer of, when it is one.
    pub answer_of_question: Option<EntityId>,
}

/// The label `fact` gives an answer of `question` answered at `answered_at` under `binding`, or none. In the old
/// rule's order: a fact that is an answer of the same question never labels it (a classifier's reading is never the
/// outcome of its own prediction); the predicate must be the source's; the fact must fall in the window, no earlier
/// than the answer and at most the horizon after it; its value must be the source's (a stage of the bound campaign,
/// a settled provenance of an edge of the bound relation, a plain value of a fact about a row); and the mapping must
/// name that value.
pub fn label_for_fact(question: EntityId, binding: &OutcomeBinding, answered_at: Moment, fact: &FactSeen<'_>) -> Option<bool> {
    if fact.answer_of_question == Some(question) {
        return None;
    }
    if binding.source.fact_predicate() != fact.predicate
        || fact.occurred_at < answered_at
        || fact.occurred_at.0 - answered_at.0 > horizon_milliseconds(binding.horizon)
    {
        return None;
    }
    let value = match (&binding.source, fact.subject, fact.value) {
        (OutcomeSource::Stage { campaign }, _, FactValue::Stage { campaign: of_fact, stage }) => {
            if of_fact != campaign {
                return None;
            }
            stage
        }
        (OutcomeSource::Stage { .. }, _, _) => return None,
        (OutcomeSource::Edge { relation }, FactSubject::Edge { relation: of_fact }, FactValue::Provenance(status)) => {
            if of_fact != relation {
                return None;
            }
            match status {
                EdgeStatus::Confirmed => "confirmed",
                EdgeStatus::Disputed => "disputed",
                EdgeStatus::Retracted => "retracted",
                EdgeStatus::Proposed => return None,
            }
        }
        (OutcomeSource::Edge { .. }, _, _) => return None,
        (_, FactSubject::Edge { .. }, _) => return None,
        (_, FactSubject::Row, FactValue::Text(text)) => text,
        (_, FactSubject::Row, _) => return None,
    };
    binding.mapping.get(value).copied()
}

/// A horizon of seconds in milliseconds; a horizon too large for a moment reaches the end of time.
fn horizon_milliseconds(horizon_seconds: u64) -> u64 {
    horizon_seconds.saturating_mul(MILLISECONDS_IN_A_SECOND)
}

/// The last moment of an answer's window: its answer's moment plus the binding's horizon. An answer keeps the
/// binding of the version it answered.
pub fn window_ends_at(answered_at: Moment, horizon_seconds: u64) -> Moment {
    Moment(answered_at.0.saturating_add(horizon_milliseconds(horizon_seconds)))
}

/// Whether a window is due to close at `now`: the first moment after its end.
pub fn window_due(ends_at: Moment, now: Moment) -> bool {
    ends_at < now
}

/// How a bound answer's window closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowOutcome {
    /// A fact had labelled the answer by the close.
    Observed,
    /// No fact had, and the binding maps silence to this label.
    Silence(bool),
    /// No fact had and the binding maps no silence, or the answer no longer stands: nothing is learned from it.
    Unknown,
}

/// How a window closes: observed when a stored fact still labels its answer; else the binding's silence label when it
/// has one and `silence_stands` (the answer and its unit still read as its asker's); else unknown. `silence_stands`
/// is asked only when the binding maps silence.
pub fn window_outcome(fact_labelled: bool, binding: &OutcomeBinding, silence_stands: impl FnOnce() -> bool) -> WindowOutcome {
    if fact_labelled {
        return WindowOutcome::Observed;
    }
    match binding.silence_label() {
        Some(label) if silence_stands() => WindowOutcome::Silence(label),
        _ => WindowOutcome::Unknown,
    }
}

/// The silence label a closed window gives its answer when read, or none: only a window that closed in silence, while
/// that silence still stands and no fact has labelled the answer since (a fact in the window that lands after the
/// close outranks the silence).
pub fn silence_label_read(closed: WindowOutcome, silence_stands: bool, fact_labelled_since: bool) -> Option<bool> {
    match closed {
        WindowOutcome::Silence(label) if silence_stands && !fact_labelled_since => Some(label),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome_binding::SILENCE_OUTCOME;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    fn question() -> EntityId {
        EntityId::of(&[b"question-1"])
    }

    fn bound(source: OutcomeSource) -> OutcomeBinding {
        OutcomeBinding {
            source,
            horizon: 60,
            mapping: BTreeMap::from([
                ("won".to_owned(), true),
                ("lost".to_owned(), false),
                ("confirmed".to_owned(), true),
                ("retracted".to_owned(), false),
            ]),
            weight_permille: 1000,
            linked_by: None,
        }
    }

    fn fact<'a>(predicate: &'a str, value: FactValue<'a>, at: u64) -> FactSeen<'a> {
        FactSeen { predicate, subject: FactSubject::Row, value, occurred_at: Moment(at), answer_of_question: None }
    }

    #[test]
    fn a_fact_in_the_window_labels_by_the_mapping() {
        let binding = bound(OutcomeSource::Claim { predicate: "deal.result".into() });
        let at = Moment(1_000_000);
        assert_eq!(label_for_fact(question(), &binding, at, &fact("deal.result", FactValue::Text("won"), 1_000_000)), Some(true));
        assert_eq!(label_for_fact(question(), &binding, at, &fact("deal.result", FactValue::Text("lost"), 1_060_000)), Some(false));
        assert_eq!(label_for_fact(question(), &binding, at, &fact("deal.result", FactValue::Text("maybe"), 1_000_001)), None);
        assert_eq!(label_for_fact(question(), &binding, at, &fact("deal.other", FactValue::Text("won"), 1_000_001)), None);
    }

    #[test]
    fn a_fact_before_the_answer_or_after_the_horizon_labels_nothing() {
        let binding = bound(OutcomeSource::Event { predicate: "meeting".into() });
        let at = Moment(1_000_000);
        assert_eq!(label_for_fact(question(), &binding, at, &fact("meeting", FactValue::Text("won"), 999_999)), None);
        assert_eq!(label_for_fact(question(), &binding, at, &fact("meeting", FactValue::Text("won"), 1_060_001)), None);
    }

    #[test]
    fn an_answer_of_the_same_question_is_never_its_label() {
        let binding = bound(OutcomeSource::Claim { predicate: "deal.result".into() });
        let mut own = fact("deal.result", FactValue::Text("won"), 1);
        own.answer_of_question = Some(question());
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &own), None);
        own.answer_of_question = Some(EntityId::of(&[b"question-2"]));
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &own), Some(true));
    }

    #[test]
    fn a_stage_labels_only_in_its_campaign() {
        let binding = bound(OutcomeSource::Stage { campaign: "spring".into() });
        let stage = |campaign| fact("crm.stage", FactValue::Stage { campaign, stage: "won" }, 1);
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &stage("spring")), Some(true));
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &stage("autumn")), None);
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &fact("crm.stage", FactValue::Text("won"), 1)), None);
    }

    #[test]
    fn an_edge_labels_only_by_a_settled_provenance_of_its_relation() {
        let binding = bound(OutcomeSource::Edge { relation: "works_at".into() });
        let edge = |relation, status| FactSeen {
            subject: FactSubject::Edge { relation },
            ..fact("edge.provenance", FactValue::Provenance(status), 1)
        };
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &edge("works_at", EdgeStatus::Confirmed)), Some(true));
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &edge("works_at", EdgeStatus::Retracted)), Some(false));
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &edge("works_at", EdgeStatus::Proposed)), None);
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &edge("knows", EdgeStatus::Confirmed)), None);
        let on_a_row = fact("edge.provenance", FactValue::Provenance(EdgeStatus::Confirmed), 1);
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &on_a_row), None);
    }

    #[test]
    fn a_claim_source_takes_no_fact_about_an_edge() {
        let binding = bound(OutcomeSource::Claim { predicate: "deal.result".into() });
        let on_edge = FactSeen { subject: FactSubject::Edge { relation: "works_at" }, ..fact("deal.result", FactValue::Text("won"), 1) };
        assert_eq!(label_for_fact(question(), &binding, Moment(0), &on_edge), None);
    }

    #[test]
    fn a_window_closes_observed_in_silence_or_unknown() {
        let mut binding = bound(OutcomeSource::Claim { predicate: "p".into() });
        assert_eq!(window_outcome(true, &binding, || panic!("not asked when a fact labelled")), WindowOutcome::Observed);
        assert_eq!(window_outcome(false, &binding, || panic!("not asked without a silence label")), WindowOutcome::Unknown);
        binding.mapping.insert(SILENCE_OUTCOME.into(), false);
        assert_eq!(window_outcome(false, &binding, || true), WindowOutcome::Silence(false));
        assert_eq!(window_outcome(false, &binding, || false), WindowOutcome::Unknown);
    }

    #[test]
    fn a_later_fact_outranks_a_silence_label() {
        assert_eq!(silence_label_read(WindowOutcome::Silence(true), true, false), Some(true));
        assert_eq!(silence_label_read(WindowOutcome::Silence(true), true, true), None);
        assert_eq!(silence_label_read(WindowOutcome::Silence(true), false, false), None);
        assert_eq!(silence_label_read(WindowOutcome::Observed, true, false), None);
        assert_eq!(silence_label_read(WindowOutcome::Unknown, true, false), None);
    }

    #[test]
    fn the_window_ends_the_horizon_after_the_answer_and_is_due_after_its_end() {
        let ends = window_ends_at(Moment(5_000), 60);
        assert_eq!(ends, Moment(65_000));
        assert!(!window_due(ends, Moment(65_000)));
        assert!(window_due(ends, Moment(65_001)));
        assert_eq!(window_ends_at(Moment(u64::MAX - 1), u64::MAX), Moment(u64::MAX));
    }

    proptest! {
        #[test]
        fn a_fact_labels_exactly_inside_the_window(answered in 0u64..1 << 40, horizon in 1u64..1 << 20, offset in 0u64..1 << 41) {
            let binding = OutcomeBinding { horizon, ..bound(OutcomeSource::Claim { predicate: "p".into() }) };
            let at = answered + offset;
            let labelled = label_for_fact(question(), &binding, Moment(answered), &fact("p", FactValue::Text("won"), at));
            let inside = at <= window_ends_at(Moment(answered), horizon).0;
            prop_assert_eq!(labelled.is_some(), inside);
        }
    }
}
