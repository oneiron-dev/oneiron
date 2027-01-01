//! Wide choices advance one winner per chunk. A single winner keeps its
//! original answer. A later read can start only while work time remains.

use crate::values::{AnswerContract, DecisionAnswer, DecisionQuestion};
use crate::walk::Read;

/// Single-option chunks would never narrow the field.
pub const CHUNK_FLOOR: usize = 2;

/// Whether a rung of option bound `bound` reads `question` as a tournament.
pub fn chunks(question: &DecisionQuestion, bound: usize, chunk_min: usize) -> bool {
    matches!(&question.contract, AnswerContract::Choice { options } if options.len() > bound)
        && bound >= chunk_min.max(CHUNK_FLOOR)
}

/// The sizes of one round: as few chunks as `bound` allows, sized evenly.
pub fn round_sizes(field: usize, bound: usize) -> (usize, usize) {
    let count = field.div_ceil(bound.max(1));
    (count, field.div_ceil(count.max(1)))
}

/// Reads `question` (a choice) in rounds of chunks within `bound`. `read` reads the question over the options it is
/// handed; `may_start` says whether work time is left. Every read's pin goes to `pins` in order.
pub fn tournament(
    question: &DecisionQuestion,
    bound: usize,
    may_start: &dyn Fn() -> bool,
    read: &mut dyn FnMut(&DecisionQuestion) -> Read,
    pins: &mut Vec<crate::values::ProviderPin>,
) -> Read {
    let mut one = question.clone();
    let AnswerContract::Choice { options } = &mut one.contract else {
        return read(question);
    };
    let mut field = std::mem::take(options);
    let mut started = false;
    let mut chunk = |options| {
        if started && !may_start() {
            return Read::Cut { pin: None };
        }
        started = true;
        one.contract = AnswerContract::Choice { options };
        let result = read(&one);
        match &result {
            Read::Answer(a) => pins.push(a.pin.clone()),
            Read::TokenCap { pin } | Read::Cut { pin: Some(pin) } | Read::Errored { pin: Some(pin) } => pins.push(pin.clone()),
            _ => {}
        }
        result
    };
    while field.len() > bound {
        let (count, size) = round_sizes(field.len(), bound);
        let mut winners = Vec::with_capacity(count);
        // Keep the last abstention until a winner replaces it. A lone
        // winner carries the confidence and pin from its original chunk.
        let mut held = None;
        let mut round = field.into_iter();
        while round.len() > 0 {
            let result = chunk(round.by_ref().take(size).collect());
            let Read::Answer(answer) = &result else {
                return result;
            };
            if let DecisionAnswer::Choice(label) = &answer.answer {
                winners.push(label.clone());
                held = Some(result);
            } else if winners.is_empty() {
                held = Some(result);
            }
        }
        if winners.len() < 2 {
            return held.expect("a nonempty field produced at least one answer");
        }
        field = winners;
    }
    chunk(field)
}
