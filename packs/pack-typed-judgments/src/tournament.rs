//! A choice wider than a rung's option bound, read as a tournament (PORT of the old `R/ladder/tournament.rs`,
//! FIX 11235).
//!
//! Kept: the options split into as few chunks as the bound allows, sized evenly; each chunk is one read, its pin on
//! the receipt; a chunk's choice is its winner; a chunk that abstains sends none on; a read that is not an answer
//! (cut, capped, not started) ends the tournament as it is; one winner stands with its chunk's answer; two or more
//! meet in a final read among the winners, in rounds while they are more than the bound. The bound sets the chunk
//! count; nothing caps it. A read past the first that finds no work time left is the tournament's cut. A bound below
//! `judge.tournament.chunk_min` cannot narrow the field: the rung does not take the question.

use crate::values::{AnswerContract, DecisionAnswer, DecisionQuestion};
use crate::walk::Read;

/// Whether a rung of option bound `bound` reads `question` as a tournament.
pub fn chunks(question: &DecisionQuestion, bound: usize, chunk_min: usize) -> bool {
    matches!(&question.contract, AnswerContract::Choice { options } if options.len() > bound) && bound >= chunk_min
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
    let AnswerContract::Choice { options } = &question.contract else {
        return read(question);
    };
    let mut field = options.clone();
    let mut started = false;
    let mut chunk = |options: &[String], started: bool, pins: &mut Vec<_>| -> Read {
        if started && !may_start() {
            return Read::Cut { pin: None };
        }
        let mut one = question.clone();
        one.contract = AnswerContract::Choice { options: options.to_vec() };
        let r = read(&one);
        match &r {
            Read::Answer(a) => pins.push(a.pin.clone()),
            Read::TokenCap { pin } | Read::Cut { pin: Some(pin) } => pins.push(pin.clone()),
            _ => {}
        }
        r
    };
    loop {
        if field.len() <= bound {
            return chunk(&field, started, pins);
        }
        let (_, size) = round_sizes(field.len(), bound);
        let mut winners = Vec::new();
        let mut abstained = None;
        for part in field.chunks(size) {
            let r = chunk(part, started, pins);
            let Read::Answer(answer) = r else {
                return r;
            };
            started = true;
            match answer.answer.clone() {
                DecisionAnswer::Choice(winner) => winners.push((winner, answer)),
                _ => abstained = Some(answer),
            }
        }
        match winners.len() {
            0 => return abstained.map_or(Read::Cut { pin: None }, Read::Answer),
            1 => return Read::Answer(winners.remove(0).1),
            _ => field = winners.into_iter().map(|(w, _)| w).collect(),
        }
    }
}
