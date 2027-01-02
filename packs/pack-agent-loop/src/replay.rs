//! The pure rules a run again of a kept program waits on: values in, values out. They pass a sentence only through
//! the base host, once the core gives a call inside a try the id these make (G60) and lets a seat carry the call as
//! the agent's (G34 landed for a bridge's own run; a seat waits on CARRY-SEAT). Until then the run entry calls none
//! of them.
//!
//! Old: `engine_executor/host/deadline_replay.rs`, `resume_divergence.rs`, `record/replay_hash.rs` (DROP: the Gate's
//! replay by the act's id, GA-3, gives a settled call its first answer); `repl/speech.rs` (the post under an id made
//! from the run and the step, a18). Kept: no settled act is made twice (LOOP-I3); a call whose request changed is
//! not made, and the step is cut with the acts that settled, with no ask of the pack's own.

use crate::forms::StepEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};

const CALL_ID: Purpose = Purpose::new("loop.call.id");
const SPEECH_ID: Purpose = Purpose::new("loop.speech.id");
const STAMP_ID: Purpose = Purpose::new("loop.facet_stamp.id");

/// The id a call of a step's program is made under: from the run, the step and the call's number in the step. The
/// same three give the same id on every try, so the Gate's replay by the act's id gives a settled call its first
/// answer (G60's form).
pub fn call_id(run: &Id, step: u64, call: u32) -> Id {
    Id::of(CALL_ID, &[&run.to_stored(), &step.to_be_bytes(), &call.to_be_bytes()])
}

/// The id a step's speech is posted under: from the run and the step. A post made again after a stop between the
/// post and the close is the same act, so the room holds one turn (sentence 5, with G60).
pub fn speech_id(run: &Id, step: u64) -> Id {
    Id::of(SPEECH_ID, &[&run.to_stored(), &step.to_be_bytes()])
}

/// The id the facet of a step's speech is named under, beside [`speech_id`].
pub fn stamp_id(run: &Id, step: u64) -> Id {
    Id::of(STAMP_ID, &[&run.to_stored(), &step.to_be_bytes()])
}

/// What one call of a kept program met when the program ran again, in the program's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallMet {
    /// The call is done: made now, or settled before and handed its first answer (nothing written again).
    Answered { act: Id },
    /// The call was refused: a refused act is an answer to the program, which goes on.
    Refused { act: Id },
    /// The call settled before with another request (a read now answers differently): it is not made.
    RequestChanged,
}

/// What a step that ran its kept program again holds: the ids of the acts made or settled, in order, and its end
/// when a changed call cut it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replayed {
    pub acts: Vec<Id>,
    pub end: Option<StepEnd>,
}

/// The step after the calls met so far: each done or refused call's act is kept in order; the first call whose
/// request changed cuts the step with the acts that settled before it, and no later call counts (none is made).
pub fn replayed(met: &[CallMet]) -> Replayed {
    let mut acts = Vec::new();
    for call in met {
        match call {
            CallMet::Answered { act } | CallMet::Refused { act } => acts.push(*act),
            CallMet::RequestChanged => return Replayed { end: Some(StepEnd::Cut { settled: acts.clone() }), acts },
        }
    }
    Replayed { acts, end: None }
}
