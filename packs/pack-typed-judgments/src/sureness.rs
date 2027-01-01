//! Translate Check-in's names to a judge contract and back. The gate, not the walk,
//! decides whether the chance of the returned label is high enough to act.

use crate::declaration::{DEFAULT_RUNGS, defaults};
use crate::values::{
    AnswerContract, DecisionAnswer, DecisionBand, DecisionClass, DecisionQuestion, Rung, StopCause,
};
use crate::walk::{self, Policy, Reader, Walked};
use core_pack_api::base::fingerprint::Id;

pub const ASK_UP_QUESTION: &str = "checkin.question.ask_up";
pub const LABEL_GO: &str = "checkin.label.go";
pub const LABEL_ASK: &str = "checkin.label.ask";

pub struct TypedInput<'a> {
    pub asks: &'a str,
    pub about: Id,
    pub context: &'a [&'a str],
    pub labels: &'a [&'a str],
}

pub fn default_rungs() -> Vec<Rung> {
    DEFAULT_RUNGS
        .into_iter()
        .filter_map(Rung::from_name)
        .collect()
}

pub fn default_policy() -> Policy {
    Policy {
        band: DecisionBand::default(),
        band_enforced: defaults::BAND_ENFORCED,
        more_thought_permille: defaults::MORE_THOUGHT_PERMILLE as u16,
        ask_up_permille: defaults::ASK_UP_PERMILLE as u16,
        one_way: true,
    }
}

pub fn to_decision_question(input: &TypedInput<'_>) -> Option<DecisionQuestion> {
    if input.asks.trim().is_empty()
        || input.labels.len() < 2
        || input.labels.iter().any(|s| s.trim().is_empty())
    {
        return None;
    }
    let contract = if input.asks == ASK_UP_QUESTION && input.labels == [LABEL_GO, LABEL_ASK] {
        AnswerContract::Noul
    } else {
        AnswerContract::Choice {
            options: input.labels.iter().map(|s| s.to_string()).collect(),
        }
    };
    contract.validate().ok()?;
    Some(DecisionQuestion {
        name: input.asks.to_string(),
        version: 1,
        text: format!("{}: {}", input.asks, input.context.join(", ")),
        class: DecisionClass::Judgment,
        contract,
        accept_type: false,
    })
}

/// A no on the binary contract still carries P(yes); Check-in needs P(no) for that label.
fn chosen(labels: &[&str], contract: &AnswerContract, walked: &Walked) -> Option<(String, u16)> {
    if walked.stop != StopCause::Done
        || walked.abstained.is_some()
        || walked.answered.is_none()
        || !contract.accepts(&walked.answer)
    {
        return None;
    }
    let Some(p @ 0..=1000) = walked.chance_permille else {
        return None;
    };
    match &walked.answer {
        DecisionAnswer::Noul(true) => Some((labels[0].to_string(), p)),
        DecisionAnswer::Noul(false) => Some((labels[1].to_string(), 1000 - p)),
        DecisionAnswer::Choice(opt) if labels.contains(&opt.as_str()) => Some((opt.clone(), p)),
        _ => None,
    }
}

pub fn decide_typed(
    input: &TypedInput<'_>,
    rungs: &[Rung],
    policy: &Policy,
    reader: &mut dyn Reader,
) -> (Option<(String, u16)>, Walked) {
    let Some(question) = to_decision_question(input) else {
        return (None, Walked::no_rung());
    };
    let effective_policy = Policy {
        one_way: policy.one_way || input.asks == ASK_UP_QUESTION,
        ..*policy
    };
    let walked = walk::walk(rungs, &question, &effective_policy, reader);
    (chosen(input.labels, &question.contract, &walked), walked)
}
