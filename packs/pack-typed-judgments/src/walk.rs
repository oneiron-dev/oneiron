//! Rungs run in the caller's order. The caller owns the deadline and asks
//! the person when the walk abstains. Pins survive even when a reply is late.

use crate::values::{
    AnswerContract, DecisionAnswer, DecisionBand, DecisionQuestion, ProviderPin, Reasoning, ReasoningCause, Rung, StopCause,
};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The final quarter of the caller's time is reserved for returning the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub started: Moment,
    pub due: Moment,
}

impl Clock {
    pub fn may_start(self, now: Moment) -> bool {
        let span = self.due.0.saturating_sub(self.started.0);
        now.0 < self.started.0.saturating_add(span - span / 4)
    }
}

/// One rung's answer to one question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RungAnswer {
    pub answer: DecisionAnswer,
    /// The raw chance in thousandths: P(yes) for yes/no, the chance the answer holds for any other.
    pub chance_permille: Option<u16>,
    pub pin: ProviderPin,
    /// The side reading "does this need more thinking?", P(yes); none is no reading, never 0.
    pub think_more_permille: Option<u16>,
    /// The side reading "ask a person?", P(yes); none is no reading, never 0.
    pub ask_up_permille: Option<u16>,
}

/// What one read at a rung gave.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    Answer(RungAnswer),
    /// Its provider stopped at the token cap: no answer; the pin went out.
    TokenCap {
        pin: ProviderPin,
    },
    /// No time was left to start it.
    NotStarted,
    /// The deadline cut it; the pin of a read that went out stays on the receipt.
    Cut {
        pin: Option<ProviderPin>,
    },
    /// With work time left a failure ends the walk. Otherwise it counts as a cut.
    Errored {
        pin: Option<ProviderPin>,
    },
}

/// Why the walk answered nothing: the core asks a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbstainWhy {
    /// No rung of the list takes the question, or none above the one that wanted a step up.
    NoRungFits,
    /// The deadline cut the walk where it could not take what it held.
    Late,
    /// The last rung read stopped at its token cap, or failed with work time left.
    RungRefused,
    /// Every rung that took the question abstained.
    Unsure,
    /// The side reading "ask a person?" reached `judge.side.ask_up_permille`.
    AskUp,
}

/// The thresholds the walk weighs a first answer by (Settings, read at the call).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub band: DecisionBand,
    /// When disabled the receipt still records a hit inside the band.
    pub band_enforced: bool,
    pub more_thought_permille: u16,
    pub ask_up_permille: u16,
    /// The act the question is about cannot be taken back: at a cut it never takes an unfinished answer.
    pub one_way: bool,
}

/// The threshold [`Policy::ask_up_permille`] under the value in force of `judge.side.ask_up_permille`. Below zero is zero,
/// and a number above 1000 is one no reading reaches: nobody is asked up. A value that is no number asks at every
/// reading, as the key's strictest does.
pub fn ask_up_permille(in_force: &Value) -> u16 {
    in_force.as_int().map_or(0, |permille| permille.clamp(0, i64::from(u16::MAX)) as u16)
}

/// The rungs as the walk reads them.
pub trait Reader {
    /// Whether the rung is seated here and takes the question (a choice wider than its bound that a tournament can
    /// narrow is taken).
    fn takes(&self, rung: Rung, question: &DecisionQuestion) -> bool;
    /// One read at the rung. A reply after the due moment is the reader's [`Read::Cut`] with the pin it went to.
    fn read(&mut self, rung: Rung, question: &DecisionQuestion) -> Read;
    /// Whether work time is left to start a read now.
    fn may_start(&self) -> bool;
}

/// What the walk answers, and what its receipt carries.
#[derive(Clone, Debug, PartialEq)]
pub struct Walked {
    pub answer: DecisionAnswer,
    pub chance_permille: Option<u16>,
    /// The rung whose answer stands; none when the walk abstained.
    pub answered: Option<Rung>,
    pub abstained: Option<AbstainWhy>,
    pub in_band: bool,
    pub stop: StopCause,
    pub reasoning: Reasoning,
    /// Every pin a read went out to, in order.
    pub pins: Vec<ProviderPin>,
}

/// Why the first answer needs more thinking: inside an enforced band, or the side reading at its threshold. A missing
/// side reading is no reading.
fn step_cause(answer: &RungAnswer, in_band: bool, policy: &Policy) -> Option<ReasoningCause> {
    if in_band && policy.band_enforced {
        return Some(ReasoningCause::SmallMargin);
    }
    answer.think_more_permille.is_some_and(|p| p >= policy.more_thought_permille).then_some(ReasoningCause::PairedHigh)
}

/// Whether a first answer's chance sits in the band: for yes/no inside it; for any other contract below its high end
/// (only yes/no has a confident negative below the low end).
fn in_band(contract: &AnswerContract, band: DecisionBand, chance: Option<u16>) -> bool {
    chance.is_some_and(|p| match contract {
        AnswerContract::Noul => band.contains(p),
        _ => p < band.high_permille,
    })
}

impl Walked {
    pub(crate) fn no_rung() -> Self {
        Self {
            answer: DecisionAnswer::Abstain,
            chance_permille: None,
            answered: None,
            abstained: Some(AbstainWhy::NoRungFits),
            in_band: false,
            stop: StopCause::Done,
            reasoning: Reasoning::NotNeeded,
            pins: Vec::new(),
        }
    }

    pub(crate) fn abstain(mut self, why: AbstainWhy) -> Self {
        self.answer = DecisionAnswer::Abstain;
        self.chance_permille = None;
        self.answered = None;
        self.abstained = Some(why);
        self
    }

    fn deadline(mut self, policy: &Policy) -> Self {
        self.stop = StopCause::Deadline;
        if self.answered.is_none() || policy.one_way || self.in_band { self.abstain(AbstainWhy::Late) } else { self }
    }
}

/// Only the first non-abstaining answer can ask for a stronger rung. A token
/// cap keeps that request pending; a stronger answer, even an abstention, spends it.
pub fn walk(list: &[Rung], question: &DecisionQuestion, policy: &Policy, reader: &mut dyn Reader) -> Walked {
    let mut receipt = Walked::no_rung();
    let mut step = None;
    for &rung in list {
        if !reader.takes(rung, question) {
            continue;
        }
        if !reader.may_start() {
            return receipt.deadline(policy);
        }
        let read = reader.read(rung, question);
        let failed = matches!(read, Read::Errored { .. }) && reader.may_start();
        match read {
            Read::Answer(answer) => {
                receipt.stop = StopCause::Done;
                if let Some(cause) = step.take() {
                    receipt.reasoning = Reasoning::Ran(cause);
                }
                if receipt.reasoning == Reasoning::NotNeeded && answer.answer != DecisionAnswer::Abstain {
                    receipt.in_band = in_band(&question.contract, policy.band, answer.chance_permille);
                    step = step_cause(&answer, receipt.in_band, policy);
                }
                receipt.pins.push(answer.pin);
                if answer.ask_up_permille.is_some_and(|p| p >= policy.ask_up_permille) {
                    return receipt.abstain(AbstainWhy::AskUp);
                }
                if answer.answer == DecisionAnswer::Abstain {
                    receipt = receipt.abstain(AbstainWhy::Unsure);
                    continue;
                }
                receipt.answer = answer.answer;
                receipt.chance_permille = answer.chance_permille;
                receipt.answered = Some(rung);
                receipt.abstained = None;
                let Some(cause) = step else {
                    return receipt;
                };
                receipt.reasoning = Reasoning::Skipped(cause);
            }
            Read::TokenCap { pin } => {
                receipt.pins.push(pin);
                receipt.stop = StopCause::TokenCap;
                if let Some(cause) = step {
                    receipt.reasoning = Reasoning::Cut(cause);
                }
            }
            Read::NotStarted => {
                if let Some(cause) = step {
                    receipt.reasoning = Reasoning::Skipped(cause);
                }
                return receipt.deadline(policy);
            }
            Read::Cut { pin } | Read::Errored { pin } => {
                receipt.pins.extend(pin);
                if let Some(cause) = step {
                    receipt.reasoning = Reasoning::Cut(cause);
                }
                if failed {
                    receipt.stop = StopCause::ProviderFailure;
                    return receipt.abstain(AbstainWhy::RungRefused);
                }
                return receipt.deadline(policy);
            }
        }
    }
    if receipt.stop == StopCause::TokenCap {
        receipt.abstain(AbstainWhy::RungRefused)
    } else if step.is_some() {
        receipt.abstain(AbstainWhy::NoRungFits)
    } else {
        receipt
    }
}
