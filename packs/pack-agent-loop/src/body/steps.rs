//! The read `loop.steps`: the steps of one run the reader's view gives, paged, in one projection (#8992). The
//! view cuts the rows to the readers of the message each step was made from; nothing else decides who reads.

use super::{decode, encode};
use crate::forms::*;
use crate::keys;
use crate::steps::{cut_to, kept_steps, page_size};
use core_pack_api::ActContext;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;

fn int(cx: &ActContext, key: &core_pack_api::base::register::Name, default: i64) -> i64 {
    match cx.settings.get(key) {
        Some(Value::Int(value)) => *value,
        _ => default,
    }
}

/// The most bytes a page shows of one text; a key that is not set cuts nothing.
pub(super) fn most(cx: &ActContext, key: &core_pack_api::base::register::Name) -> usize {
    match cx.settings.get(key) {
        None | Some(Value::Absent) => usize::MAX,
        Some(value) => {
            let most = value.as_int().and_then(|most| usize::try_from(most).ok());
            most.unwrap_or(0)
        }
    }
}

/// A closed part as a page shows it: the reply, the program and the speech each cut to the most bytes of a kept
/// reply, the console to the most bytes shown inline. No text of a page passes a bound that is set.
pub fn shown_closed(closed: StepClosed, reply_most: usize, console_most: usize) -> StepClosed {
    let replied = closed.replied.map(|replied| Replied {
        reply: cut_to(&replied.reply, reply_most),
        program: replied.program.map(|program| cut_to(&program, reply_most)),
        speech: replied.speech.map(|speech| cut_to(&speech, reply_most)),
        ..replied
    });
    StepClosed { replied, console: cut_to(&closed.console, console_most), ..closed }
}

pub(super) fn steps(cx: &ActContext, view: &dyn View, args: &[u8]) -> Result<Vec<u8>, Refusal> {
    use crate::declaration::{STEPS_PAGE_DEFAULT, STEPS_PAGE_MAX};
    let asked: StepsAsked = decode(args, "the input of loop.steps")?;
    let kept = kept_steps(view, &asked.run);
    let size = page_size(asked.size, int(cx, &keys::STEPS_PAGE_DEFAULT, STEPS_PAGE_DEFAULT), int(cx, &keys::STEPS_PAGE_MAX, STEPS_PAGE_MAX));
    let reply_most = most(cx, &keys::REPLY_KEPT_BYTES_MAX);
    let console_most = most(cx, &keys::CONSOLE_INLINE_BYTES);
    let from_here: Vec<_> = kept.iter().filter(|step| step.step >= asked.from).collect();
    let page: Vec<_> = from_here.iter().take(usize::try_from(size).unwrap_or(usize::MAX)).collect();
    let next = from_here.get(page.len()).map(|step| step.step);
    let steps = match asked.projection {
        Projection::CountOnly => Vec::new(),
        Projection::Whole => page
            .iter()
            .map(|kept| {
                let (step, opened) = (kept.step, kept.opened.clone());
                let closed = kept.closed.clone();
                let closed = closed.map(|closed| shown_closed(closed, reply_most, console_most));
                match kept.context.clone() {
                    Some(context) => StepShown::InContext { step, opened, closed, context },
                    None => StepShown::Whole { step, opened, closed },
                }
            })
            .collect(),
        Projection::ConsolesOnly => page.iter().map(|step| StepShown::Console { step: step.step, console: step.closed.as_ref().map(|closed| cut_to(&closed.console, console_most)) }).collect(),
        Projection::BoardsOnly => page
            .iter()
            .filter_map(|kept| {
                let (step, board) = (kept.step, kept.board.clone()?);
                Some(StepShown::Board { step, board })
            })
            .collect(),
        Projection::ActsOnly => page
            .iter()
            .map(|step| StepShown::Acts { step: step.step, acts: step.closed.as_ref().map(|closed| closed.acts.clone()).unwrap_or_default(), turn: step.closed.as_ref().and_then(|closed| closed.turn) })
            .collect(),
    };
    Ok(encode(&StepsShown { run: asked.run, count: kept.len() as u64, steps, next: if matches!(asked.projection, Projection::CountOnly) { None } else { next } }))
}
