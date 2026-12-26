//! `dispatch.step`: CoreOnly work entry that hands one child try to the resolved seat filler
//! through the shared `seat` hand-over and advances, parks, or ends the work from `SeatEnded`.

use super::seat::{self, SeatHandover};
use super::{decode_exact, encode};
use crate::forms::{ChildStart, RunRef, SeatEnd, SeatRun, StepLeft, StepWork};
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::{Answer, CoreCalls, NextMove, WorkTry};

pub(crate) fn run_step(tried: &WorkTry, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let what = "the queued bytes of dispatch.step";
    let work: StepWork = decode_exact(&tried.bytes, what).or_else(|_| {
        decode_exact::<(StepWork, crate::fork_forms::ForkSeal)>(&tried.bytes, what)
            .map(|(work, _)| work)
    })?;
    let (landed, seat_left) = match &tried.left {
        None => (0, None),
        Some(bytes) => {
            let prev: StepLeft = decode_exact(bytes, "the parked state of dispatch.step")?;
            (prev.landed, Some(prev.seat_left))
        }
    };
    let request = SeatRun {
        run: RunRef::Child {
            asker: work.asker,
            child: work.child,
        },
        id: work.child,
        agent: work.agent,
        landed,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: Some(ChildStart {
            definition: work.definition,
            version: work.version,
            need: work.need,
            prompt: work.prompt,
            narrowing: work.narrowing,
            parent: work.parent,
        }),
        left: seat_left,
    };
    let ended = match seat::run_seat(core, work.seat, &request) {
        SeatHandover::Ended(ended) => ended,
        SeatHandover::Undecodable(err) => return Err(err),
        SeatHandover::Refused(refusal) => {
            return Ok(Answer {
                next: NextMove::GiveUp { word: refusal.word },
                ..Answer::default()
            });
        }
        SeatHandover::Held(_) => {
            return Ok(Answer {
                next: NextMove::GiveUp {
                    word: words::SEAT_HELD,
                },
                ..Answer::default()
            });
        }
        SeatHandover::Unrecoverable => {
            return Ok(Answer {
                next: NextMove::GiveUp {
                    word: words::SEAT_UNREADABLE,
                },
                ..Answer::default()
            });
        }
    };
    if !ended.streams.is_empty() || !ended.undone.is_empty() {
        return Ok(Answer {
            next: NextMove::GiveUp {
                word: words::SEAT_UNREADABLE,
            },
            ..Answer::default()
        });
    }
    let next = match ended.end {
        SeatEnd::Ended => NextMove::Done,
        SeatEnd::Parked { after_ms, left } => NextMove::TryAgainAfter {
            after_ms,
            left: encode(&StepLeft {
                landed: landed.saturating_add(1),
                seat_left: left,
            }),
        },
        SeatEnd::Failed { word } => NextMove::GiveUp { word },
        SeatEnd::GaveBack => NextMove::GiveUp {
            word: words::SEAT_GAVE_BACK,
        },
    };
    Ok(Answer {
        next,
        ..Answer::default()
    })
}
