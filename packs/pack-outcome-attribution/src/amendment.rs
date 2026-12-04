// PORTED FROM crates/oneiron/src/edit_distance/attribution/taxonomy.rs @ fc850abbb26
// lapse_agent, lapse_lesson_text: PORTED FROM crates/oneiron/src/edit_distance/attribution/projector.rs @ fc850abbb26
// usable_executor: PORTED FROM crates/oneiron/src/edit_distance/attribution/origin.rs @ fc850abbb26
//! An amended piece of work, routed: why the person amended settles the label of every region, or sends the work to
//! the judge, or holds it as unclear. A failed try is wrong by construction; an amendment rode an approval, so
//! wrongness is a question.

use serde::{Deserialize, Serialize};

use crate::labels::{HunkAnswer, JudgedLane, LabelSplit, OutcomeLabel, TryEnded};
use crate::split::{SplitRefusal, settled_split, split_from_answers};

/// The executor key of a judgment whose drafting executor is not known. Never the model serving now (FIX 9812).
pub const UNKNOWN_EXECUTOR: &str = "unknown";

/// The longest executor stamp read: the old attempt queue's own bound.
pub const MAX_EXECUTOR_BYTES: usize = 256;

/// `stamp` as an executor identity at revision (`id@revision`, both parts present, no control character, at most
/// [`MAX_EXECUTOR_BYTES`]), or `None` when it does not read as one: the judgment then folds under
/// [`UNKNOWN_EXECUTOR`], never under the model serving now (FIX 9812).
#[must_use]
pub fn usable_executor(stamp: &str) -> Option<&str> {
    let usable = stamp.len() <= MAX_EXECUTOR_BYTES
        && !stamp.chars().any(char::is_control)
        && stamp.rsplit_once('@').is_some_and(|(id, revision)| !id.is_empty() && !revision.is_empty());
    usable.then_some(stamp)
}

/// Why the person amended: the one fact the attempt lane never asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmendmentCause {
    /// The work was wrong on its own terms: the judge decides, region by region.
    ProposalWrong,
    /// The work was right when made; a fact outside moved under it.
    ExternalChange,
    /// The work was not wrong; the person wanted it otherwise.
    DeciderPreference,
}

impl AmendmentCause {
    /// The cause's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::ProposalWrong => "proposal_wrong",
            Self::ExternalChange => "external_change",
            Self::DeciderPreference => "decider_preference",
        }
    }

    /// The cause a word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        [Self::ProposalWrong, Self::ExternalChange, Self::DeciderPreference]
            .into_iter()
            .find(|cause| cause.word() == word)
    }
}

/// Where an amendment goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmendmentRoute {
    /// The cause is unsettled: every region is held unclear with the note "cause unsettled", through the normal
    /// unclear path, never withdrawn (FIX 9798).
    HoldUnclear,
    /// A settled cause answers for every region, certain.
    Settled(OutcomeLabel),
    /// The work was wrong: ask the rule tier, then the judge, on the facts of a FAILED try (a piece of work that had
    /// to be corrected did not succeed on its own terms).
    AskJudge(TryEnded),
}

/// The note an unsettled cause holds every region with.
pub const CAUSE_UNSETTLED_NOTE: &str = "cause unsettled";

/// Where an amendment with `cause` goes. An unsettled cause is held, never guessed.
#[must_use]
pub const fn route_amendment(cause: Option<AmendmentCause>) -> AmendmentRoute {
    match cause {
        None => AmendmentRoute::HoldUnclear,
        Some(AmendmentCause::ExternalChange) => AmendmentRoute::Settled(OutcomeLabel::Environment),
        Some(AmendmentCause::DeciderPreference) => AmendmentRoute::Settled(OutcomeLabel::PreferenceShift),
        Some(AmendmentCause::ProposalWrong) => AmendmentRoute::AskJudge(TryEnded::Failed),
    }
}

/// The split of an amendment whose route needs no judge (`HoldUnclear` or `Settled`); `None` for `AskJudge`, whose
/// answers go through [`split_from_answers`] like any judge's. `masses` holds one edit mass per changed region.
///
/// # Errors
///
/// As [`split_from_answers`].
pub fn unjudged_split(route: AmendmentRoute, masses: &[f64], floor: f32) -> Result<Option<LabelSplit>, SplitRefusal> {
    match route {
        AmendmentRoute::HoldUnclear => {
            let answers = vec![
                HunkAnswer { label: OutcomeLabel::Unclear, confidence: 0.0, note: Some(CAUSE_UNSETTLED_NOTE.into()) };
                masses.len().max(1)
            ];
            split_from_answers(JudgedLane::Amendment, masses, answers, floor).map(Some)
        }
        AmendmentRoute::Settled(label) => settled_split(JudgedLane::Amendment, label, masses, floor).map(Some),
        AmendmentRoute::AskJudge(_) => Ok(None),
    }
}

/// The executor key a judgment folds and charges under: its frozen stamp, or [`UNKNOWN_EXECUTOR`] (FIX 9812).
#[must_use]
pub fn executor_key(executor: Option<&str>) -> &str {
    executor.unwrap_or(UNKNOWN_EXECUTOR)
}

/// Whether the work was drafted on the judge's own model: such judgments are flagged, because a judge favours its
/// own model's work. The executor's stamp is compared with the judge's ANSWERING model, never with its pin, which
/// also names the provider's version; an unknown executor is never on the judge's model.
#[must_use]
pub fn drafted_on_judge_model(executor: Option<&str>, judge_model: Option<&str>) -> bool {
    executor.is_some() && executor == judge_model
}

/// A changed preference's share, as the proposal it becomes: the share of the edit it speaks for, or `None` when
/// the split holds none. It names no one to charge: the work was not wrong.
#[must_use]
pub fn preference_share(split: &LabelSplit) -> Option<f32> {
    let share = split.share_of(OutcomeLabel::PreferenceShift);
    (share > 0.0).then_some(share)
}

/// The agent an amendment's `execution_lapse` share charges, when a share above zero charges one.
#[must_use]
pub fn lapse_agent<Id: Copy>(shares: &[(crate::labels::LabelShare, Option<Id>)]) -> Option<Id> {
    shares
        .iter()
        .find(|(share, _)| share.label == OutcomeLabel::ExecutionLapse && share.share > 0.0)
        .and_then(|(_, agent)| *agent)
}

/// The text of the lesson a lapse on piece of work `receipt` proposes about the agent: the label, then the piece.
#[must_use]
pub fn lapse_lesson_text(receipt: &str) -> String {
    format!("{}:{receipt}", OutcomeLabel::ExecutionLapse.word())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::UnclearReason;

    #[test]
    fn an_unsettled_cause_holds_every_region_unclear_with_its_note() {
        let split = unjudged_split(route_amendment(None), &[2.0, 1.0], 0.6).unwrap().unwrap();
        assert!(split.held());
        assert_eq!(split.unclear.len(), 2);
        assert!(split.unclear.iter().all(|n| n.reason == UnclearReason::NoLabelFits
            && n.leaning.is_none()
            && n.note.as_deref() == Some(CAUSE_UNSETTLED_NOTE)));
    }

    #[test]
    fn a_settled_cause_labels_every_region_and_a_wrong_proposal_goes_to_the_judge() {
        let env = unjudged_split(route_amendment(Some(AmendmentCause::ExternalChange)), &[], 0.6).unwrap().unwrap();
        assert_eq!(env.sole(), Some(OutcomeLabel::Environment));
        let pref = unjudged_split(route_amendment(Some(AmendmentCause::DeciderPreference)), &[1.0, 3.0], 0.6)
            .unwrap()
            .unwrap();
        assert_eq!(pref.sole(), Some(OutcomeLabel::PreferenceShift));
        assert_eq!(preference_share(&pref), Some(1.0));
        assert_eq!(preference_share(&env), None);
        let route = route_amendment(Some(AmendmentCause::ProposalWrong));
        assert_eq!(route, AmendmentRoute::AskJudge(TryEnded::Failed));
        assert_eq!(unjudged_split(route, &[], 0.6), Ok(None));
        assert_eq!(AmendmentCause::from_word("external_change"), Some(AmendmentCause::ExternalChange));
        assert_eq!(AmendmentCause::from_word("other"), None);
    }

    #[test]
    fn a_lapse_names_its_agent_and_its_lesson_names_the_piece() {
        use crate::labels::LabelShare;
        let shares = [
            (LabelShare { label: OutcomeLabel::ExecutionLapse, share: 0.0 }, Some(1u8)),
            (LabelShare { label: OutcomeLabel::ExecutionLapse, share: 0.5 }, Some(2u8)),
        ];
        assert_eq!(lapse_agent(&shares), Some(2));
        assert_eq!(lapse_agent::<u8>(&[]), None);
        assert_eq!(lapse_lesson_text("piece-1"), "execution_lapse:piece-1");
    }

    /// FIX 9812: a judgment folds under its frozen executor, never the model serving now; the judge's own model is
    /// compared by its answering identity.
    #[test]
    fn fix_9812_the_executor_key_is_the_frozen_stamp_or_unknown() {
        assert_eq!(executor_key(None), UNKNOWN_EXECUTOR);
        assert_eq!(executor_key(Some("model-a@3")), "model-a@3");
        assert!(drafted_on_judge_model(Some("p/m@1"), Some("p/m@1")));
        assert!(!drafted_on_judge_model(None, None));
        assert!(!drafted_on_judge_model(Some("p/m@1"), Some("p/m@2")));
        assert_eq!(usable_executor("agent-7@3"), Some("agent-7@3"));
        assert_eq!(usable_executor("agent-7@"), None);
        assert_eq!(usable_executor("@3"), None);
        assert_eq!(usable_executor("agent\n7@3"), None);
        assert_eq!(usable_executor(&format!("{}@1", "a".repeat(MAX_EXECUTOR_BYTES))), None);
    }
}
