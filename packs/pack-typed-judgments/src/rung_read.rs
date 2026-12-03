//! A rung as a provider (PORT of the old `R/ladder/providers.rs`, `D/adapters.rs`, `D/big_binding.rs`): what a rung
//! sends and how its score is read. Kept: every answer names its rung and the model that served it; a rule row
//! answers by question name and version and abstains on a question it does not know; a read stopped at the token cap
//! is no answer; an answer its contract does not accept is no answer. Replaced: the key lookup at the broker and the
//! admission gates; a model rung calls `model.score` (bound by role) and `model-routing` pays, walks offers and cools.

use crate::model_forms::{Bind, CallAnswered, CallAsked, Finish, Message, Part, Role};
use crate::values::{AnswerContract, DecisionAnswer, DecisionBand, DecisionQuestion, ProviderPin, Rung};
use crate::walk::{Read, RungAnswer};
use core_pack_api::InnerCall;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The candidate a yes/no question is scored against: P(yes).
pub const YES: &str = "yes";
/// The second candidate the head scores.
pub const NO: &str = "no";

/// The candidates a contract is scored over: P(yes) for yes/no, the options of a choice, the caller's levels of a
/// score (old FIX 3269: at least two, none blank, each at most `judge.score_level.max_bytes`); none for a score with
/// no levels, a box or a point (those go to a generating rung; a rung that reads levels abstains on a score with none).
/// The head scores yes and no apart (its two scores need not sum to one) and reads no levels: a numeric verdict needs
/// an exact rule (old `R/local.rs` `labels`).
pub fn candidates(rung: Rung, contract: &AnswerContract, levels: &[String], level_max_bytes: usize) -> Option<Vec<String>> {
    match contract {
        AnswerContract::Noul if rung == Rung::Head => Some(vec![YES.to_string(), NO.to_string()]),
        AnswerContract::Score { .. } if rung == Rung::Head => None,
        AnswerContract::Noul => Some(vec![YES.to_string()]),
        AnswerContract::Choice { options } => Some(options.clone()),
        AnswerContract::Score { .. } => (levels.len() >= 2 && levels.iter().all(|l| !l.trim().is_empty() && l.len() <= level_max_bytes))
            .then(|| levels.to_vec()),
        AnswerContract::Box | AnswerContract::Point => None,
    }
}

/// The score level `index` of `count` stands for on a `min`..`max` scale: the ends exact, the levels between evenly
/// spaced (old `level_score`).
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

/// A label read's probabilities sum to one within this tolerance (old `DISTRIBUTION_TOLERANCE`).
pub const DISTRIBUTION_TOLERANCE: f64 = 1e-6;

/// A label read's readout (old `R/read.rs` with `joint_marginals`): one probability per candidate, or, when it is read
/// jointly with "does this need more thinking?", two per candidate (no, then yes). A readout that is not a
/// distribution of that width is malformed and answers nothing. The top label wins, the first on a tie (so a tied
/// yes/no reads yes); a yes/no's chance is P(yes) whichever way it reads; a score's top level stands for its place on
/// the scale. Answers the answer, its chance in thousandths, and the joint "think more" P(yes).
pub fn read_distribution(contract: &AnswerContract, candidates: &[String], readout: &[f64], joint: bool) -> Option<(DecisionAnswer, u16, Option<u16>)> {
    let width = candidates.len() * if joint { 2 } else { 1 };
    let unit = |p: &f64| p.is_finite() && (0.0..=1.0).contains(p);
    if candidates.is_empty() || readout.len() != width || !readout.iter().all(unit) || (readout.iter().sum::<f64>() - 1.0).abs() > DISTRIBUTION_TOLERANCE {
        return None;
    }
    let (labels, paired): (Vec<f64>, Option<f64>) = if joint {
        (readout.chunks_exact(2).map(|c| c[0] + c[1]).collect(), Some(readout.chunks_exact(2).map(|c| c[1]).sum()))
    } else {
        (readout.to_vec(), None)
    };
    let mut top = 0;
    for (i, p) in labels.iter().enumerate() {
        if *p > labels[top] {
            top = i;
        }
    }
    let chance = |p: f64| (p.clamp(0.0, 1.0) * 1000.0).round() as u16;
    let answer = match contract {
        AnswerContract::Noul => (DecisionAnswer::Noul(top == 0), chance(labels[0])),
        AnswerContract::Score { min, max } => (DecisionAnswer::Score(level_score(*min, *max, top, labels.len())), chance(labels[top])),
        _ => (DecisionAnswer::Choice(candidates[top].clone()), chance(labels[top])),
    };
    Some((answer.0, answer.1, paired.map(chance)))
}

/// The request of one score read: message 0 the question's text then the state, each further message one candidate
/// (the form `model.score` publishes). The deadline is the caller's.
pub fn score_request(rung: Rung, question: &DecisionQuestion, levels: &[String], level_max_bytes: usize, state: &str, role: &str, deadline: Option<Moment>) -> Option<CallAsked> {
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

fn permille(score: f32) -> u16 {
    (f64::from(score).clamp(0.0, 1.0) * 1000.0).round() as u16
}

fn answer_of(read: Read) -> RungAnswer {
    match read {
        Read::Answer(answer) => answer,
        other => unreachable!("an abstention is an answer: {other:?}"),
    }
}

/// A rung that answered nothing it can stand on (no offer, the payer's line at its cap, a contract it does not read,
/// a reading its contract does not accept): it abstains, and the walk goes on to the next rung. A call that FAILED is
/// not this: it is [`Read::Errored`], which ends the walk while work time is left.
pub fn abstained(pin: ProviderPin) -> Read {
    Read::Answer(RungAnswer { answer: DecisionAnswer::Abstain, chance_permille: None, pin, think_more_permille: None, ask_up_permille: None })
}

/// How a model call's outcome reads at a rung: a call done reads its answer with `read`; a call REFUSED, one done with
/// its answer not at hand and an answer that does not decode are a FAILED rung (`Read::Errored`, as a failed call in
/// old `decision_host/adapters.rs`), never a decision and never an abstention. `None`: the call is held, and the entry
/// answers `waiting_on` it.
pub fn read_call(call: &InnerCall, read: impl FnOnce(&CallAnswered) -> Read) -> Option<Read> {
    match call {
        InnerCall::Done(bytes) => Some(postcard::from_bytes::<CallAnswered>(bytes).map_or(Read::Errored { pin: None }, |answered| read(&answered))),
        InnerCall::Held(_) => None,
        InnerCall::DoneNotAtHand(_) | InnerCall::Refused(_) => Some(Read::Errored { pin: None }),
    }
}

/// How `answered` (the answer of `model.score`) reads for `question` at `rung`, over the caller's score `levels`. The
/// pin names the model that served. The label read's scores must be a distribution ([`read_distribution`]); any other
/// rung's scores are not an order, and the highest wins.
pub fn read_scores(question: &DecisionQuestion, levels: &[String], level_max_bytes: usize, band: DecisionBand, rung: Rung, answered: &CallAnswered) -> Read {
    let pin = ProviderPin { rung, model: answered.served.model.clone(), version: answered.served.offer.clone() };
    // A call answered in part is a failed call, never a choice among the options that answered: old `read.rs` failed a
    // read whose readout was not of its width ("malformed decision read"), and the lead's ruling for every rung.
    if answered.partial.is_some() {
        return Read::Errored { pin: Some(pin) };
    }
    if answered.finish == Finish::Length {
        return Read::TokenCap { pin };
    }
    let Some(candidates) = candidates(rung, &question.contract, levels, level_max_bytes) else {
        return abstained(pin);
    };
    if rung == Rung::Head {
        // A score that is missing reads as none, and a reading of another width is no reading.
        let mut readout = vec![f64::NAN; candidates.len()];
        for part in &answered.parts {
            if let Part::Score { index, score } = part
                && let Some(slot) = readout.get_mut(*index as usize)
            {
                *slot = f64::from(*score);
            }
        }
        return match read_head(question, &readout, band) {
            (DecisionAnswer::Abstain, chance) => Read::Answer(RungAnswer { chance_permille: chance, ..answer_of(abstained(pin)) }),
            (answer, chance) => Read::Answer(RungAnswer { answer, chance_permille: chance, pin, think_more_permille: None, ask_up_permille: None }),
        };
    }
    if rung == Rung::LabelRead {
        let mut readout = vec![f64::NAN; candidates.len()];
        for part in &answered.parts {
            if let Part::Score { index, score } = part
                && let Some(slot) = readout.get_mut(*index as usize)
            {
                *slot = f64::from(*score);
            }
        }
        // The old bound stands on the wire's f32 scores too: nothing is divided back to one. One f32 score is within
        // 6e-8 of its value, so a true distribution of up to 16 labels always sums inside `DISTRIBUTION_TOLERANCE`.
        // A readout that is not a distribution of its width is a failed read, not an abstention: the old label read
        // failed the call on it (old `read.rs`, "malformed decision read"), and no rung above was asked.
        return match read_distribution(&question.contract, &candidates, &readout, false) {
            Some((answer, chance, _)) if question.contract.accepts(&answer) => {
                Read::Answer(RungAnswer { answer, chance_permille: Some(chance), pin, think_more_permille: None, ask_up_permille: None })
            }
            _ => Read::Errored { pin: Some(pin) },
        };
    }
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
        AnswerContract::Score { min, max } => {
            let top = scores.iter().enumerate().filter_map(|(i, s)| s.map(|s| (i, s))).fold(None, |best: Option<(usize, f32)>, (i, s)| if best.is_none_or(|(_, b)| s > b) { Some((i, s)) } else { best });
            top.map(|(i, s)| (DecisionAnswer::Score(level_score(*min, *max, i, candidates.len())), permille(s)))
        }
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

/// One row of the rule rung's rules (data, not code; old `R/rules.rs`): the answer to one question at one version
/// about one input (the digest the core's question carries as `about`). A row is advice, never a grant. It keeps no
/// reason's words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleRow {
    pub question: String,
    pub version: u32,
    pub about: core_pack_api::base::fingerprint::Id,
    pub answer: DecisionAnswer,
    pub chance_permille: u16,
    /// The rule's own revision, named on the pin (old "id@revision").
    pub revision: u32,
    /// A revoked row stops answering, and the question goes up the walk again.
    pub revoked: bool,
}

/// The rule rung: the standing row of the question's name, version and input answers; a question it does not know,
/// or a revoked row, abstains. A row binds no image: an answer found in an image (a box, a point) is never a rule's.
/// A standing row whose answer its question's contract does not accept, or whose chance is over one, is a failed
/// read, not an abstention and not a chance cut to fit: the old walk checked every provider's answer and failed the
/// call on one that was not valid (old `ladder/mod.rs` `take`, `answer.validate(question)?`).
pub fn read_rules(rules: &[RuleRow], question: &DecisionQuestion, about: core_pack_api::base::fingerprint::Id) -> Read {
    let found = rules
        .iter()
        .filter(|r| r.question == question.name && r.version == question.version && r.about == about && !question.contract.locates())
        .max_by_key(|r| r.revision)
        .filter(|r| !r.revoked);
    let pin = |revision: u32| ProviderPin { rung: Rung::Rule, model: crate::rungs::RULE.to_string(), version: revision.to_string() };
    match found {
        Some(row) if question.contract.accepts(&row.answer) && row.answer != DecisionAnswer::Abstain && row.chance_permille <= 1000 => Read::Answer(RungAnswer {
            answer: row.answer.clone(),
            chance_permille: Some(row.chance_permille),
            pin: pin(row.revision),
            think_more_permille: None,
            ask_up_permille: None,
        }),
        Some(row) => Read::Errored { pin: Some(pin(row.revision)) },
        None => abstained(pin(0)),
    }
}

/// The head's reading (PORT of the old `R/local.rs` `answer`): one score per label (yes and no, or the options) in
/// 0..=1, need not sum to one. Kept: a reading of another width or out of range is none; only a unique best label
/// answers; a yes/no's chance is P(yes), and it answers yes only above the band's high end with yes best, no only below
/// its low end with no best; a choice's chance is its best score; a chance inside the band, a choice below the band's
/// low end, and a confident no on an accept-type question abstain (a head's weak label is never an affirmative
/// answer; an accept-type negative needs a second measurement). A score, a box or a point has no labels: it abstains.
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
    let chance = (p * 1000.0).round() as u16;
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
    if in_band || (matches!(answer, DecisionAnswer::Choice(_)) && p < low) || (question.accept_type && answer == DecisionAnswer::Noul(false)) {
        answer = DecisionAnswer::Abstain;
    }
    (answer, Some(chance))
}
