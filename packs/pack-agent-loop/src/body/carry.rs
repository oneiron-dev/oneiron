//! One step of an agent's program, carried as its caller's own (need G34, ruling B; the core's page "Carried calls").
//! ONE FORWARD A STEP (the chief's word of Sun 6 Dec 2026, 11:46): a program of two calls runs as two steps, each its
//! own act. A step handed an answer (any Done, and after c-carried-1c any refusal, read by nothing but its end)
//! forwards nothing more, calls no verb or port, stages nothing, writes no row, enqueues nothing, leaves nothing and
//! answers nothing: its work ends `NextMove::Done`. The caller is the session's: this code names none, and this
//! pack's Grant is never read for the call. The forward's id is the Gate's (the session, the step's act, the n-th
//! forward): a body names none, so `replay::call_id` waits for G60.
//! NEEDS[CARRY-SEAT]: no try of a seat reaches a session yet; a bridge's own run drives this step (the doors).
//! NEEDS[CARRY-WITHHELD-WRITES]: a forward whose answer is withheld may later let one step make several writes.

use crate::forms::{SeatEnd, SeatEnded, SeatRun};
use crate::{PACK, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, Narrowing, NextMove};
use serde::{Deserialize, Serialize};

/// Pure step data handed to a host-installed local step source during a live Gate-proved
/// `dispatch.seat.run` fill: never a key, Gate, judged state, `CoreCalls`, or authority selector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalStepInput {
    pub run: SeatRun,
    pub place: Place,
}

/// One proposed local step supplied by a host-installed pure step source: optional verb call to
/// forward blindly as the bound agent, optional place narrowing, and the seat's continuation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalStepPlan {
    pub call: Option<CarriedCall>,
    pub narrowing_place: Option<Place>,
    pub end: SeatEnd,
}

/// Pure host-installed step source for [`super::body_with_local_steps`].
pub trait LocalStepSource: Send + Sync {
    fn next_step(&self, input: &LocalStepInput) -> LocalStepPlan;
}

impl<F> LocalStepSource for F
where
    F: Fn(&LocalStepInput) -> LocalStepPlan + Send + Sync,
{
    fn next_step(&self, input: &LocalStepInput) -> LocalStepPlan {
        self(input)
    }
}

/// Runs one local step inside a live Gate-proved `dispatch.seat.run` fill: submits at most one
/// call through `CoreCalls::forward` in blind mode and answers `SeatEnded` with no extra writes.
pub(crate) fn run_local_step(
    cx: &ActContext,
    core: &dyn CoreCalls,
    args: &[u8],
    source: &dyn LocalStepSource,
) -> Result<Answer, Refusal> {
    let run: SeatRun = super::decode(args, "the request of dispatch.seat.run")?;
    let plan = source.next_step(&LocalStepInput {
        run,
        place: cx.place,
    });
    if let Some(call) = plan.call {
        let frame = ActInput {
            args: call.args,
            place: call.place,
            ..ActInput::default()
        }
        .encode();
        let narrowing = Narrowing {
            verbs: None,
            place: plan.narrowing_place,
        };
        let _ack = core.forward(&call.verb, &frame, &narrowing);
    }
    let ended = SeatEnded {
        end: plan.end,
        undone: Vec::new(),
        streams: Vec::new(),
    };
    Ok(Answer {
        output: super::encode(&ended),
        ..Answer::default()
    })
}

/// One call of a program as the try's own bytes carry it: the verb, the call's arguments, and the place its frame
/// names: `Some` for a verb that reads its place from its input (`PlaceFrom::Input`, talk's writes), whose frame
/// with no place the core refuses (`pack.input_frame`); `None` for a verb that acts at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedCall {
    pub verb: Name,
    pub args: Vec<u8>,
    pub place: Option<Place>,
}

/// The step. A verb of this pack's own is never forwarded (an answer handed to it would land where this pack's own
/// acts read under its Grant): the step gives its work up with `loop.carry_own_pack` and an empty answer, before any
/// forward, so a work not taken again ends instead of standing failed for a person. Otherwise the one call is
/// forwarded and the step ends with nothing, whatever the forward answered.
pub fn carried_step(core: &dyn CoreCalls, call: &CarriedCall) -> Result<Answer, Refusal> {
    if call.verb.is_under(&PACK) {
        return Ok(Answer {
            next: NextMove::GiveUp {
                word: words::CARRY_OWN_PACK,
            },
            ..Answer::default()
        });
    }
    let _ended = core.forward(
        &call.verb,
        &ActInput {
            args: call.args.clone(),
            place: call.place,
            ..ActInput::default()
        }
        .encode(),
        &Narrowing::default(),
    );
    Ok(Answer {
        next: NextMove::Done,
        ..Answer::default()
    })
}
