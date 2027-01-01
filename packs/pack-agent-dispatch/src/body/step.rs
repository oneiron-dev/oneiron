//! `dispatch.step`: CoreOnly work entry that hands one child try to the resolved seat filler
//! through the shared `seat` hand-over and advances, parks, or ends the work from `SeatEnded`.

use super::seat::{self, SeatHandover};
use super::{decode_exact, encode, exhaust, lanes, wake};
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
            fork_spec: work.fork_spec,
        }),
        left,
    }
}

pub(crate) fn run_step(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    tried: &WorkTry,
) -> Result<Answer, Refusal> {
    let mut work = StepWork::of_queue(&tried.bytes)?;
    let fork = lanes::of_child(view, &work, cx.at)?;
    if let Some(fork) = &fork {
        work.fork_spec = Some(fork.spec().clone());
    }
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
    wake::redeliver(cx, view, agent, &undone, &mut wakes)?;
    let request = request(work, landed, seat_left, wakes);
    let outcome = if fork.as_ref().is_some_and(|fork| fork.stopped(child)) {
        SeatHandover::Refused(Refusal::new(words::FORK_STOPPED, "the fork was stopped"))
    } else {
        seat::run_seat(core, seat, &request)
    };
    let attempt = ExhaustArgs {
        agent,
        run: child,
        landed: u64::from(landed) + 1,
    };
    let ended = match &outcome {
        SeatHandover::Ended(ended) => Some(ended.clone()),
        _ => None,
    };
    let exhaust = match &ended {
        Some(ended) => exhaust::record(cx, core, attempt, ended)?,
        None => Batch::new(),
    };
    let next = next_move(outcome, landed, attached)?;
    let class = fork.as_ref().map(lanes::OfChild::class);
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
                cause: cause(kind.clone()),
                line: None,
                class: class.filter(|_| kind == kinds::CHILD),
                job: None,
                from: Some(start.prompt.clone()),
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
    let settled = match fork {
        Some(fork) => {
            let prompt = request.child.as_ref().map(|start| &start.prompt);
            let shown = prompt.is_some_and(|prompt| view.get(prompt).is_some());
            let ended = ended.as_ref();
            lanes::settle_child(cx, fork, &next, attempt, attached, ended, shown)?
        }
        None => Batch::new(),
    };
    Ok(Answer {
        next,
        batch: batch.and(exhaust).and(settled),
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
