//! The walk of the rungs (PORT of the old `R/ladder/runner.rs` `route`, `R/ladder/mod.rs` `take`, `step_cause`,
//! `asks_person`, and `R/ladder/slots.rs` `next_available`). Values in, values out: the rungs are read through
//! [`Reader`]; the clock is [`Clock`], the caller's deadline (need G176: the context carries none yet).
//!
//! Kept: the order of the list; a rung that does not take the question is skipped; a rung that abstains answered
//! nothing and the question goes on; the first real answer is weighed once and may step up one rung (inside the band
//! when the band is enforced, or "think more" at its threshold); a read capped at its token cap goes on as past an
//! abstaining rung; a rung's error with work time left ends the call (only a cap and a cut are passed over); a stronger
//! rung starts only while work time is left; at a cut an irreversible step, an answer inside its band, or no answer
//! abstains; a reply after the due moment is cut, its pin kept and its answer dropped. Replaced: the rung of people
//! (the walk abstains with its reason and the core asks), the run admission and the borrowed deadline type.

use crate::values::{AnswerContract, DecisionAnswer, DecisionBand, DecisionQuestion, ProviderPin, Reasoning, ReasoningCause, Rung, StopCause};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The call's clock: when it started and when its answer is due. The last quarter of the time stays the answer's: no
/// read starts in it (old `RetrievalDeadline::decision_may_start`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub started: Moment,
    pub due: Moment,
}

impl Clock {
    /// Whether a read may start at `now`: before the last quarter of the time.
    pub fn may_start(self, now: Moment) -> bool {
        let span = self.due.0.saturating_sub(self.started.0);
        now.0 < self.started.0.saturating_add(span - span / 4)
    }

    /// Whether the answer is due at `now`: a reply from then on is cut.
    pub fn answer_due(self, now: Moment) -> bool {
        now.0 >= self.due.0
    }
}

/// One rung's answer to one question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RungAnswer {
    pub answer: DecisionAnswer,
    /// The raw chance in thousandths: P(yes) for yes/no, the chance the answer holds for any other.
    pub chance_permille: Option<u16>,
    /// The model that served the answer measured it (old FIX 2730).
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
    TokenCap { pin: ProviderPin },
    /// No time was left to start it.
    NotStarted,
    /// The deadline cut it; the pin of a read that went out stays on the receipt.
    Cut { pin: Option<ProviderPin> },
    /// The rung failed (its call was refused or errored). With work time left it ends the walk, as the old `take`
    /// failed the call; once the work time is spent it is the cut. The pin of a read that went out stays.
    Errored { pin: Option<ProviderPin> },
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
    /// Whether a first answer inside the band steps up (old `BandMode::Enforce`). False is the old shadow mode, which
    /// today's policy is built in: the band is measured and written on the receipt, and it steps nothing.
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
    in_force
        .as_int()
        .map_or(0, |permille| permille.clamp(0, i64::from(u16::MAX)) as u16)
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

/// The next rung of `list` after the one at `from` that takes the question.
fn next_taking(list: &[Rung], from: usize, question: &DecisionQuestion, reader: &dyn Reader) -> Option<usize> {
    (from + 1..list.len()).find(|&i| reader.takes(list[i], question))
}

/// Walks `question` up `list` (the rungs of `judge.rungs`, in order).
pub fn walk(list: &[Rung], question: &DecisionQuestion, policy: &Policy, reader: &mut dyn Reader) -> Walked {
    let mut pins = Vec::new();
    let abstain = |why, stop, reasoning, pins| Walked {
        answer: DecisionAnswer::Abstain,
        chance_permille: None,
        answered: None,
        abstained: Some(why),
        in_band: false,
        stop,
        reasoning,
        pins,
    };
    let Some(mut at) = (0..list.len()).find(|&i| reader.takes(list[i], question)) else {
        return abstain(AbstainWhy::NoRungFits, StopCause::Done, Reasoning::NotNeeded, pins);
    };
    // No read starts once the work time is spent, the first one included (old `runner.rs` `read`).
    let mut next_read = Some(if reader.may_start() { reader.read(list[at], question) } else { Read::NotStarted });
    let mut prior: Option<RungAnswer> = None;
    let mut answered = None;
    let mut band_hit = false;
    let mut needs_person = false;
    let mut unavailable = false;
    let mut errored = false;
    let mut stop = StopCause::Done;
    let mut reasoning = Reasoning::NotNeeded;
    let mut weighed = false;
    let mut stepping: Option<ReasoningCause> = None;
    while let Some(read) = next_read.take() {
        // A failure once the work time is spent is the cut (old `take`, its first arm).
        let read = match read {
            Read::Errored { pin } if !reader.may_start() => Read::Cut { pin },
            other => other,
        };
        let (passes, cause, carried) = match read {
            Read::Answer(answer) => {
                // A later rung answered past a capped read: the walk did not stop there.
                stop = StopCause::Done;
                if let Some(cause) = stepping.take() {
                    reasoning = Reasoning::Ran(cause);
                }
                answered = Some(list[at]);
                pins.push(answer.pin.clone());
                needs_person = answer.ask_up_permille.is_some_and(|p| p >= policy.ask_up_permille);
                let passes = answer.answer == DecisionAnswer::Abstain;
                let cause = if passes || weighed {
                    None
                } else {
                    weighed = true;
                    band_hit = in_band(&question.contract, policy.band, answer.chance_permille);
                    step_cause(&answer, band_hit, policy)
                };
                prior = Some(answer);
                if needs_person {
                    break;
                }
                (passes, cause, cause)
            }
            Read::TokenCap { pin } => {
                pins.push(pin);
                stop = StopCause::TokenCap;
                let carried = stepping.take();
                if let Some(cause) = carried {
                    reasoning = Reasoning::Cut(cause);
                }
                (true, None, carried)
            }
            Read::NotStarted => {
                stop = StopCause::Deadline;
                if let Some(cause) = stepping {
                    reasoning = Reasoning::Skipped(cause);
                }
                break;
            }
            Read::Cut { pin } => {
                pins.extend(pin);
                stop = StopCause::Deadline;
                if let Some(cause) = stepping {
                    reasoning = Reasoning::Cut(cause);
                }
                break;
            }
            Read::Errored { pin } => {
                // Any other failure with time left fails the call: no rung above is read, and nothing held stands.
                pins.extend(pin);
                stop = StopCause::ProviderFailure;
                errored = true;
                if let Some(cause) = stepping {
                    reasoning = Reasoning::Cut(cause);
                }
                break;
            }
        };
        if (!passes && cause.is_none()) || at + 1 >= list.len() {
            break;
        }
        match next_taking(list, at, question, reader) {
            None => {
                unavailable = true;
                if let Some(cause) = cause {
                    reasoning = Reasoning::Skipped(cause);
                }
            }
            Some(_) if !reader.may_start() => {
                stop = StopCause::Deadline;
                if let Some(cause) = cause {
                    reasoning = Reasoning::Skipped(cause);
                }
            }
            Some(next) => {
                next_read = Some(reader.read(list[next], question));
                at = next;
                stepping = carried;
            }
        }
    }
    // At a cut an irreversible step never takes an unfinished answer, and no step takes an answer the walk does not
    // have, or one inside its band.
    let abstains_at_cut = stop == StopCause::Deadline
        && (prior.as_ref().is_none_or(|p| p.answer == DecisionAnswer::Abstain) || policy.one_way || band_hit);
    let why = if errored {
        Some(AbstainWhy::RungRefused)
    } else if needs_person {
        Some(AbstainWhy::AskUp)
    } else if abstains_at_cut {
        Some(AbstainWhy::Late)
    } else if stop == StopCause::TokenCap {
        Some(AbstainWhy::RungRefused)
    } else if unavailable {
        Some(if prior.as_ref().is_some_and(|p| p.answer != DecisionAnswer::Abstain) { AbstainWhy::NoRungFits } else { AbstainWhy::Unsure })
    } else {
        None
    };
    match (why, prior) {
        (None, Some(prior)) if prior.answer != DecisionAnswer::Abstain => Walked {
            answer: prior.answer,
            chance_permille: prior.chance_permille,
            answered,
            abstained: None,
            in_band: band_hit,
            stop,
            reasoning,
            pins,
        },
        (why, _) => Walked { in_band: band_hit, ..abstain(why.unwrap_or(AbstainWhy::Unsure), stop, reasoning, pins) },
    }
}
