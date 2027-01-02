//! `dispatch.step`: CoreOnly work entry that hands one child try to the resolved seat filler
//! through the shared `seat` hand-over and advances, parks, or ends the work from `SeatEnded`.

use super::seat::{self, SeatHandover};
use super::{decode_exact, encode, exhaust, wake};
use crate::forms::{
    Cause, ChildStart, ExhaustArgs, MessageClass, RunRef, SeatEnd, SeatRun, StepLeft, StepWork,
    WakeArgs, WakeCarried,
};
use crate::{kinds, verbs, wake_id, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Expected, KindDecl, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, NextMove, WorkTry};

// A harness posts its result independently of the work clock. Check for it (or a free
// attachment) within a second, without shortening the seat's own heartbeat lease.
const ATTACHED_POLL_MS: u64 = 1_000;

fn request(work: StepWork, landed: u32, left: Option<Vec<u8>>, wakes: Vec<WakeCarried>) -> SeatRun {
    SeatRun {
        run: RunRef::Child {
            asker: work.asker,
            child: work.child,
        },
        id: work.child,
        agent: work.agent,
        landed,
        wakes,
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
        left,
        facet_id: None,
        model_slot: None,
    }
}

pub(crate) fn run_step(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    tried: &WorkTry,
) -> Result<Answer, Refusal> {
    let what = "the queued bytes of dispatch.step";
    let work: StepWork = decode_exact(&tried.bytes, what).or_else(|_| {
        decode_exact::<(StepWork, crate::fork_forms::ForkSeal)>(&tried.bytes, what)
            .map(|(work, _)| work)
    })?;
    let (landed, seat_left, undone) = match &tried.left {
        None => (0, None, Vec::new()),
        Some(bytes) => {
            let what = "the parked state of dispatch.step";
            // Already parked work predating undone ids has just the first two fields.
            let prev: StepLeft = decode_exact(bytes, what).or_else(|_| {
                decode_exact::<(u32, Vec<u8>)>(bytes, what).map(|(landed, seat_left)| StepLeft {
                    landed,
                    seat_left,
                    undone: Vec::new(),
                })
            })?;
            (prev.landed, Some(prev.seat_left), prev.undone)
        }
    };
    let attached = work.seat.as_str() == "seatattach";
    let seat = work.seat.clone();
    let (agent, asker, child) = (work.agent, work.asker, work.child);
    // Only this work entry may originate a wake on dispatch.child. Distinguish the start
    // from completion even for a resident forking itself. Both depend on the prompt.
    let cause = |kind| Cause {
        kind,
        row: RowKey::by_id(kinds::CHILD, child),
    };
    let mut wakes = if attached {
        let cause = cause(verbs::SPAWN);
        vec![WakeCarried {
            wake: wake_id(&agent, &cause),
            cause,
            class: MessageClass::FollowUp,
            caused_by: asker,
        }]
    } else {
        Vec::new()
    };
    wake::redeliver(cx, view, agent, None, &undone, &mut wakes)?;
    let request = request(work, landed, seat_left, wakes);
    let outcome = seat::run_seat(core, seat, &request);
    let exhaust = match &outcome {
        SeatHandover::Ended(ended) => {
            let attempt = ExhaustArgs {
                agent,
                run: child,
                landed: u64::from(landed) + 1,
            };
            exhaust::record(cx, core, attempt, ended)?
        }
        _ => Batch::new(),
    };
    let next = next_move(outcome, landed, attached)?;
    let mut batch = Batch::new();
    if let Some(start) = &request.child {
        let signal = match next {
            NextMove::TryAgainAfter { .. } if attached && landed == 0 => {
                Some((agent, verbs::SPAWN))
            }
            NextMove::Done | NextMove::GiveUp { .. } if view.get(&start.prompt).is_some() => {
                Some((asker, kinds::CHILD))
            }
            _ => None,
        };
        if let Some((agent, kind)) = signal {
            let args = WakeArgs {
                agent,
                cause: cause(kind),
                line: None,
                class: None,
                job: None,
                from: Some(start.prompt.clone()),
                facet_id: None,
            };
            (_, batch) = wake::record(cx, view, core, cursor_kind, args, &start.prompt)?;
        }
        // Retire the attached start even if the prompt is no longer shown and there is no reply.
        if attached && landed > 0 && !matches!(next, NextMove::TryAgainAfter { .. }) {
            let key = wake::wake_key(request.wakes[0].wake);
            if let Some(row) = view.get(&key) {
                batch = batch
                    .expect(key.clone(), Expected::Version(row.version()))
                    .delete(key);
            }
        }
    }
    Ok(Answer {
        next,
        batch: batch.and(exhaust),
        ..Answer::default()
    })
}

fn next_move(outcome: SeatHandover, landed: u32, attached: bool) -> Result<NextMove, Refusal> {
    let give_up = |word: Name| Ok(NextMove::GiveUp { word });
    let ended = match outcome {
        SeatHandover::Ended(ended) => ended,
        SeatHandover::Undecodable(err) => return Err(err),
        SeatHandover::Refused(refusal) => return give_up(refusal.word),
        SeatHandover::Held(_) => return give_up(words::SEAT_HELD),
        SeatHandover::Unrecoverable => return give_up(words::SEAT_UNREADABLE),
    };
    let park = |after_ms, seat_left| NextMove::TryAgainAfter {
        after_ms,
        left: encode(&StepLeft {
            landed: landed.saturating_add(1),
            seat_left,
            undone: ended.undone,
        }),
    };
    match ended.end {
        SeatEnd::Ended => Ok(NextMove::Done),
        SeatEnd::Parked { after_ms, left } if attached => {
            Ok(park(after_ms.min(ATTACHED_POLL_MS), left))
        }
        SeatEnd::Parked { after_ms, left } => Ok(park(after_ms, left)),
        SeatEnd::Failed { word } => give_up(word),
        SeatEnd::GaveBack if attached => Ok(park(ATTACHED_POLL_MS, Vec::new())),
        SeatEnd::GaveBack => give_up(words::SEAT_GAVE_BACK),
    }
}
