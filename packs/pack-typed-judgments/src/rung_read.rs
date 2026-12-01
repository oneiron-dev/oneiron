//! A rung as a provider (PORT of the old `R/ladder/providers.rs`, `D/adapters.rs`, `D/big_binding.rs`): what a rung
//! sends and how its score is read. Kept: every answer names its rung and the model that served it; a rule row
//! answers by question name and version and abstains on a question it does not know; a read stopped at the token cap
//! is no answer; an answer its contract does not accept is no answer. Replaced: the key lookup at the broker and the
//! admission gates; a model rung calls `model.score` (bound by role) and `model-routing` pays, walks offers and cools.

use crate::model_forms::{Bind, CallAnswered, CallAsked, Finish, Message, Part, Role};
use crate::values::{AnswerContract, DecisionAnswer, DecisionQuestion, ProviderPin, Rung};
use crate::walk::{Read, RungAnswer};
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The candidate a yes/no question is scored against: P(yes).
pub const YES: &str = "yes";

/// The candidates a contract is scored over; none for a contract `model.score` cannot answer (a number, a box, a
/// point: those go to a generating rung).
pub fn candidates(contract: &AnswerContract) -> Option<Vec<String>> {
    match contract {
        AnswerContract::Noul => Some(vec![YES.to_string()]),
        AnswerContract::Choice { options } => Some(options.clone()),
        AnswerContract::Score { .. } | AnswerContract::Box | AnswerContract::Point => None,
    }
}

/// The request of one score read: message 0 the question's text then the state, each further message one candidate
/// (the form `model.score` publishes). The deadline is the caller's.
pub fn score_request(question: &DecisionQuestion, state: &str, role: &str, deadline: Option<Moment>) -> Option<CallAsked> {
    let text = |t: String| Message { role: Role::User, parts: vec![Part::Text { text: t, signature: None }] };
    let mut messages = vec![text(format!("{}\n\n{}", question.text, state))];
    messages.extend(candidates(&question.contract)?.into_iter().map(text));
    Some(CallAsked {
        bind: Bind::Role(role.to_string()),
        messages,
        tools: Vec::new(),
        params: Default::default(),
        schema: None,
        deadline,
        nobody_waits: false,
    })
}

fn permille(score: f32) -> u16 {
    (f64::from(score).clamp(0.0, 1.0) * 1000.0).round() as u16
}

/// A rung that answered nothing (an error, a refusal, no offer, the payer's line at its cap): it abstains, and the
/// walk goes on to the next rung.
pub fn abstained(pin: ProviderPin) -> Read {
    Read::Answer(RungAnswer { answer: DecisionAnswer::Abstain, chance_permille: None, pin, think_more_permille: None, ask_up_permille: None })
}

/// How `answered` (the answer of `model.score`) reads for `question` at `rung`. The pin names the model that served.
pub fn read_scores(question: &DecisionQuestion, rung: Rung, answered: &CallAnswered) -> Read {
    let pin = ProviderPin { rung, model: answered.served.model.clone(), version: answered.served.offer.clone() };
    if answered.finish == Finish::Length {
        return Read::TokenCap { pin };
    }
    let Some(candidates) = candidates(&question.contract) else {
        return abstained(pin);
    };
    let mut scores: Vec<Option<f32>> = vec![None; candidates.len()];
    for part in &answered.parts {
        if let Part::Score { index, score } = part
            && let Some(slot) = scores.get_mut(*index as usize)
            && score.is_finite()
        {
            *slot = Some(*score);
        }
    }
    let answer = match &question.contract {
        AnswerContract::Noul => scores[0].map(|p| (DecisionAnswer::Noul(permille(p) >= 500), permille(p))),
        _ => scores
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.map(|s| (i, s)))
            // The highest score wins; of equal scores the first.
            .fold(None, |best: Option<(usize, f32)>, (i, s)| if best.is_none_or(|(_, b)| s > b) { Some((i, s)) } else { best })
            .map(|(i, s)| (DecisionAnswer::Choice(candidates[i].clone()), permille(s))),
    };
    match answer {
        Some((answer, chance)) if question.contract.accepts(&answer) => Read::Answer(RungAnswer {
            answer,
            chance_permille: Some(chance),
            pin,
            think_more_permille: None,
            ask_up_permille: None,
        }),
        _ => abstained(pin),
    }
}

/// One row of the rule rung's rules (data, not code): the answer it gives to one question at one version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleRow {
    pub question: String,
    pub version: u32,
    pub answer: DecisionAnswer,
    pub chance_permille: u16,
    /// The rule's own revision, named on the pin.
    pub revision: u32,
}

/// The rule rung: the row of the question's name and version answers; a question it does not know abstains.
pub fn read_rules(rules: &[RuleRow], question: &DecisionQuestion) -> Read {
    let found = rules.iter().find(|r| r.question == question.name && r.version == question.version);
    let pin = |revision: u32| ProviderPin { rung: Rung::Rule, model: crate::rungs::RULE.to_string(), version: revision.to_string() };
    match found {
        Some(row) if question.contract.accepts(&row.answer) => Read::Answer(RungAnswer {
            answer: row.answer.clone(),
            chance_permille: Some(row.chance_permille.min(1000)),
            pin: pin(row.revision),
            think_more_permille: None,
            ask_up_permille: None,
        }),
        _ => abstained(pin(0)),
    }
}
