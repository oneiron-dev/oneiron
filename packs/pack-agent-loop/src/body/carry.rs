//! One step of an agent's program, carried as its caller's own (need G34, ruling B; the core's page "Carried calls").
//! ONE FORWARD A STEP (the chief's word of Sun 6 Dec 2026, 11:46): a program of two calls runs as two steps, each its
//! own act. A step handed an answer (any Done, and after c-carried-1c any refusal, read by nothing but its end)
//! forwards nothing more, calls no verb or port, stages nothing, writes no row, enqueues nothing, leaves nothing and
//! answers nothing: its work ends `NextMove::Done`. The caller is the session's: this code names none, and this
//! pack's Grant is never read for the call. The forward's id is the Gate's (the session, the step's act, the n-th
//! forward): a body names none, so `replay::call_id` waits for G60.
//! NEEDS[CARRY-SEAT]: no try of a seat reaches a session yet; a bridge's own run drives this step (the doors).
//! NEEDS[CARRY-WITHHELD-WRITES]: a forward whose answer is withheld may later let one step make several writes.

use crate::{PACK, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, Answer, CoreCalls, Narrowing, NextMove};
use serde::{Deserialize, Serialize};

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
        return Ok(Answer { next: NextMove::GiveUp { word: words::CARRY_OWN_PACK }, ..Answer::default() });
    }
    let _ended = core.forward(&call.verb, &ActInput { args: call.args.clone(), place: call.place, ..ActInput::default() }.encode(), &Narrowing::default());
    Ok(Answer { next: NextMove::Done, ..Answer::default() })
}
