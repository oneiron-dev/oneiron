//! A rule can advise on a known input. Model rungs bind by role through
//! `model.score`. Abstentions permit another read. Provider failures do not.

use crate::model_forms::{Bind, CallAnswered, CallAsked, Finish, Message, Part, Role};
use crate::values::{AnswerContract, DecisionAnswer, DecisionBand, DecisionQuestion, ProviderPin, Rung, chance};
use crate::walk::{Read, RungAnswer};
use core_pack_api::InnerCall;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The candidate a yes/no question is scored against: P(yes).
pub const YES: &str = "yes";
/// The second candidate for the head and the label read.
pub const NO: &str = "no";

/// Heads and label reads score yes and no separately. Heads never score levels.
/// A score without usable levels needs a generating rung.
pub fn candidates(rung: Rung, contract: &AnswerContract, levels: &[String], level_max_bytes: usize) -> Option<Vec<String>> {
    match contract {
        AnswerContract::Noul if matches!(rung, Rung::Head | Rung::LabelRead) => Some(vec![YES.to_string(), NO.to_string()]),
        AnswerContract::Score { .. } if rung == Rung::Head => None,
        AnswerContract::Noul => Some(vec![YES.to_string()]),
        AnswerContract::Choice { options } => Some(options.clone()),
        AnswerContract::Score { .. } => (levels.len() >= 2
            && levels.iter().all(|l| !l.trim().is_empty() && l.len() <= level_max_bytes))
        .then(|| levels.to_vec()),
        AnswerContract::Box | AnswerContract::Point => None,
    }
}

/// Evenly spaced levels with exact endpoints.
pub fn level_score(min: f64, max: f64, index: usize, count: usize) -> f64 {
    let ceiling = count.saturating_sub(1).max(1) as f64;
    let t = index as f64 / ceiling;
    if t <= 0.0 {
        min
    } else if t >= 1.0 {
        max
    } else {
        ((1.0 - t) * min + t * max).clamp(min, max)
    }
}

/// The wire carries f32 scores. Sixteen correctly rounded labels fit this tolerance.
pub const DISTRIBUTION_TOLERANCE: f64 = 1e-6;

/// The first candidate wins a tie, including yes on a tied binary question.
pub(crate) fn highest(scores: impl Iterator<Item = f64>) -> Option<(usize, f64)> {
    scores.enumerate().filter(|(_, score)| score.is_finite()).reduce(|a, b| if b.1 > a.1 { b } else { a })
}

/// A joint distribution has two entries per label (no, yes) for the side question.
/// The reported binary chance is always P(yes), including when no wins.
pub fn read_distribution(
    contract: &AnswerContract,
    candidates: &[String],
    readout: &[f64],
    joint: bool,
) -> Option<(DecisionAnswer, u16, Option<u16>)> {
    let width = candidates.len() * if joint { 2 } else { 1 };
    let unit = |p: &f64| p.is_finite() && (0.0..=1.0).contains(p);
    if candidates.is_empty()
        || readout.len() != width
        || !readout.iter().all(unit)
        || (readout.iter().sum::<f64>() - 1.0).abs() > DISTRIBUTION_TOLERANCE
    {
        return None;
    }
    let label = |i: usize| if joint { readout[2 * i] + readout[2 * i + 1] } else { readout[i] };
    let (top, best) = highest((0..candidates.len()).map(label))?;
    let paired = joint.then(|| chance(readout.chunks_exact(2).map(|pair| pair[1]).sum()));
    let (answer, p) = match contract {
        AnswerContract::Noul => (DecisionAnswer::Noul(top == 0), label(0)),
        AnswerContract::Score { min, max } => (DecisionAnswer::Score(level_score(*min, *max, top, candidates.len())), best),
        _ => (DecisionAnswer::Choice(candidates[top].clone()), best),
    };
    Some((answer, chance(p), paired))
}

/// The request of one score read: message 0 the question's text then the state, each further message one candidate
/// (the form `model.score` publishes). The deadline is the caller's.
pub fn score_request(
    rung: Rung,
    question: &DecisionQuestion,
    levels: &[String],
    level_max_bytes: usize,
    state: &str,
    role: &str,
    deadline: Option<Moment>,
) -> Option<CallAsked> {
    let text = |t: String| Message { role: Role::User, parts: vec![Part::Text { text: t, signature: None }] };
    let mut messages = vec![text(format!("{}\n\n{}", question.text, state))];
    messages.extend(candidates(rung, &question.contract, levels, level_max_bytes)?.into_iter().map(text));
    Some(CallAsked {
        bind: Bind::Role(role.to_string()),
        messages,
        tools: Vec::new(),
        params: Default::default(),
        schema: None,
        deadline,
        nobody_waits: false,
        voice: None,
    })
}

/// A missing slot stays NaN: `read_distribution` fails and `read_head` abstains.
/// Only a label read requires each index exactly once, with a finite score.
fn score_readout(rung: Rung, parts: &[Part], width: usize) -> Option<Vec<f64>> {
    let mut scores = vec![f64::NAN; width];
    for part in parts {
        let Part::Score { index, score } = *part else {
            continue;
        };
        let slot = match (rung, scores.get_mut(index as usize)) {
            (Rung::Head, Some(slot)) => slot,
            (Rung::LabelRead, Some(slot)) if slot.is_nan() && score.is_finite() => slot,
            (Rung::LabelRead, _) => return None,
            (_, Some(slot)) if score.is_finite() => slot,
            _ => continue,
        };
        *slot = f64::from(score);
    }
    Some(scores)
}

fn scored(pin: ProviderPin, answer: DecisionAnswer, chance_permille: Option<u16>) -> Read {
    Read::Answer(RungAnswer { answer, chance_permille, pin, think_more_permille: None, ask_up_permille: None })
}

/// A rung with no usable evidence leaves the question open.
pub fn abstained(pin: ProviderPin) -> Read {
    scored(pin, DecisionAnswer::Abstain, None)
}

/// Both model verbs pin even a truncated reply. Partial results are provider
/// failures, including when the provider also reports reaching its token cap.
pub(crate) fn provider(rung: Rung, answered: &CallAnswered) -> Result<ProviderPin, Read> {
    let pin = ProviderPin { rung, model: answered.served.model.clone(), version: answered.served.offer.clone() };
    if answered.partial.is_some() {
        Err(Read::Errored { pin: Some(pin) })
    } else if answered.finish == Finish::Length {
        Err(Read::TokenCap { pin })
    } else {
        Ok(pin)
    }
}

/// A held call is pending. Refusals, unavailable results and unreadable
/// results are failures, regardless of the provider's refusal word.
pub fn read_call(call: &InnerCall, read: impl FnOnce(&CallAnswered) -> Read) -> Option<Read> {
    match call {
        InnerCall::Done(bytes) => {
            Some(postcard::from_bytes::<CallAnswered>(bytes).map_or(Read::Errored { pin: None }, |answered| read(&answered)))
        }
        InnerCall::Held(_) => None,
        InnerCall::DoneNotAtHand(_) | InnerCall::Refused(_) => Some(Read::Errored { pin: None }),
    }
}

/// A malformed label distribution fails the read. Other scorers may abstain.
pub fn read_scores(
    question: &DecisionQuestion,
    levels: &[String],
    level_max_bytes: usize,
    band: DecisionBand,
    rung: Rung,
    answered: &CallAnswered,
) -> Read {
    let pin = match provider(rung, answered) {
        Ok(pin) => pin,
        Err(stop) => return stop,
    };
    let Some(candidates) = candidates(rung, &question.contract, levels, level_max_bytes) else {
        return abstained(pin);
    };
    let Some(readout) = score_readout(rung, &answered.parts, candidates.len()) else {
        return Read::Errored { pin: Some(pin) };
    };
    if rung == Rung::Head {
        let (answer, p) = read_head(question, &readout, band);
        return scored(pin, answer, p);
    }
    if rung == Rung::LabelRead {
        return match read_distribution(&question.contract, &candidates, &readout, false) {
            Some((answer, p, _)) if question.contract.accepts(&answer) => scored(pin, answer, Some(p)),
            _ => Read::Errored { pin: Some(pin) },
        };
    }
    let Some((index, score)) = highest(readout.into_iter()) else {
        return abstained(pin);
    };
    let p = chance(score);
    let answer = match &question.contract {
        AnswerContract::Noul => DecisionAnswer::Noul(p >= 500),
        AnswerContract::Score { min, max } => DecisionAnswer::Score(level_score(*min, *max, index, candidates.len())),
        _ => DecisionAnswer::Choice(candidates[index].clone()),
    };
    if question.contract.accepts(&answer) { scored(pin, answer, Some(p)) } else { abstained(pin) }
}

/// Advice for a single question version and input digest. A rule never grants a power.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleRow {
    pub question: String,
    pub version: u32,
    pub about: core_pack_api::base::fingerprint::Id,
    pub answer: DecisionAnswer,
    pub chance_permille: u16,
    /// The rule's own revision, named on the pin.
    pub revision: u32,
    /// A revoked row stops answering, and the question goes up the walk again.
    pub revoked: bool,
}

/// The latest revision binds the input digest, never an image. A revoked row
/// abstains. An invalid standing row fails the read.
pub fn read_rules(rules: &[RuleRow], question: &DecisionQuestion, about: core_pack_api::base::fingerprint::Id) -> Read {
    let found = rules
        .iter()
        .filter(|r| {
            r.question == question.name && r.version == question.version && r.about == about && !question.contract.locates()
        })
        .max_by_key(|r| r.revision)
        .filter(|r| !r.revoked);
    let pin =
        |revision: u32| ProviderPin { rung: Rung::Rule, model: crate::rungs::RULE.to_string(), version: revision.to_string() };
    match found {
        Some(row)
            if question.contract.accepts(&row.answer) && row.answer != DecisionAnswer::Abstain && row.chance_permille <= 1000 =>
        {
            scored(pin(row.revision), row.answer.clone(), Some(row.chance_permille))
        }
        Some(row) => Read::Errored { pin: Some(pin(row.revision)) },
        None => abstained(pin(0)),
    }
}

/// Head scores are independent. A unique best label still needs to clear
/// the band. Negative accept-type answers need a second measurement.
pub fn read_head(question: &DecisionQuestion, scores: &[f64], band: DecisionBand) -> (DecisionAnswer, Option<u16>) {
    let labels = match &question.contract {
        AnswerContract::Noul => 2,
        AnswerContract::Choice { options } => options.len(),
        _ => return (DecisionAnswer::Abstain, None),
    };
    if scores.len() != labels || !scores.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
        return (DecisionAnswer::Abstain, None);
    }
    let Some((index, &best)) = scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)) else {
        return (DecisionAnswer::Abstain, None);
    };
    let noul = matches!(question.contract, AnswerContract::Noul);
    let p = if noul { scores[0] } else { best };
    let (low, high) = (f64::from(band.low_permille) / 1000.0, f64::from(band.high_permille) / 1000.0);
    let mut answer = DecisionAnswer::Abstain;
    if scores.iter().filter(|&&s| s == best).count() == 1 {
        answer = match (&question.contract, index) {
            (AnswerContract::Noul, 0) if scores[0] > high => DecisionAnswer::Noul(true),
            (AnswerContract::Noul, 1) if scores[0] < low => DecisionAnswer::Noul(false),
            (AnswerContract::Choice { options }, i) => DecisionAnswer::Choice(options[i].clone()),
            _ => DecisionAnswer::Abstain,
        };
    }
    let in_band = (low..=high).contains(&p);
    if in_band
        || (matches!(answer, DecisionAnswer::Choice(_)) && p < low)
        || (question.accept_type && answer == DecisionAnswer::Noul(false))
    {
        answer = DecisionAnswer::Abstain;
    }
    (answer, Some(chance(p)))
}
