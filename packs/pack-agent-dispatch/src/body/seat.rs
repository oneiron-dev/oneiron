//! The sole caller of the dispatch.seat port: describe, note and run.

use super::{decode_exact, encode};
use crate::forms::{
    ChildRecord, RunRef, SeatDescribed, SeatEnded, SeatInfoArgs, SeatNote, SeatNoted, SeatRun,
};
use crate::{kinds, outside, ports, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeldAct, PortAnswer, PortCall};
use forms_agentdef::{SeatOf, SeatOfArgs};

pub(super) fn resolve(core: &dyn CoreCalls, agent: Id) -> Result<Name, Refusal> {
    let binding = super::spawn::call_read::<_, SeatOf>(
        core,
        &outside::AGENTDEF_SEAT_OF,
        &SeatOfArgs { agent },
        "the answer of agentdef.seat_of",
    );
    match binding {
        // An admitted person with no definition is agentdef.no_such_agent.
        Err(r)
            if r.word == outside::AGENTDEF_NO_SUCH_AGENT
                || r.word == outside::AGENTDEF_NO_SUCH_DEFINITION
                || r.word == outside::AGENTDEF_NO_SUCH_VERSION =>
        {
            Ok(outside::LOOP_PACK)
        }
        Err(r) => Err(r),
        Ok(b) if b.retired => Err(Refusal::new(
            outside::AGENTDEF_RETIRED,
            "definition retired",
        )),
        Ok(b) if !b.on => Err(Refusal::new(outside::AGENTDEF_OFF, "definition off")),
        Ok(b) => Ok(b.seat),
    }
}

pub(super) fn describe_seat(core: &dyn CoreCalls, seat: Name) -> PortAnswer {
    let call = PortCall::new(ports::SEAT, ports::SEAT_DESCRIBE).filled_by(seat);
    core.call_port(&call, &encode(&()), None)
}

pub(super) fn note_seat(core: &dyn CoreCalls, seat: Name, note: &SeatNote) -> PortAnswer {
    let call = PortCall::new(ports::SEAT, ports::SEAT_NOTE).filled_by(seat);
    core.call_port(&call, &encode(note), None)
}

fn reply<T: serde::de::DeserializeOwned>(answer: PortAnswer) -> Result<Answer, Refusal> {
    if let PortAnswer::Held(held) = answer {
        return Ok(Answer::waiting_on(held));
    }
    let output = answer.answered()?;
    decode_exact::<T>(&output, "the answer of dispatch.seat")?;
    Ok(Answer {
        output,
        ..Answer::default()
    })
}

pub(super) fn info(
    cx: &ActContext,
    core: &dyn CoreCalls,
    args: SeatInfoArgs,
) -> Result<Answer, Refusal> {
    super::inbox::may_read(cx, core, args.agent)?;
    reply::<SeatDescribed>(describe_seat(core, resolve(core, args.agent)?))
}

pub(super) fn note(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    note: SeatNote,
) -> Result<Answer, Refusal> {
    let agent = match note.run {
        RunRef::OfAgent { agent, .. } => agent,
        RunRef::Child { child, asker } => {
            let record = view
                .get(&RowKey::by_id(kinds::CHILD, child))
                .filter(|row| row.place.is_inside(&cx.place))
                .and_then(|row| row.read_in_form::<ChildRecord>().ok())
                .filter(|r| r.child == child && r.asker == asker && note.id == child)
                .ok_or_else(|| Refusal::new(words::NOT_ALLOWED, "no such child at this place"))?;
            record.agent
        }
    };
    super::inbox::may_read(cx, core, agent)?;
    reply::<SeatNoted>(note_seat(core, resolve(core, agent)?, &note))
}

pub(crate) enum SeatHandover {
    Ended(SeatEnded),
    Held(HeldAct),
    Refused(Refusal),
    // The seat answered, so a reserved try cannot be sent again or treated as refused.
    Undecodable(Refusal),
    Unrecoverable,
}

fn seat_run_call(seat: Name) -> PortCall {
    PortCall::new(ports::SEAT, ports::SEAT_RUN).filled_by(seat)
}

fn decode_answer(answer: PortAnswer) -> SeatHandover {
    match answer {
        PortAnswer::Answered(bytes) => decode_exact(&bytes, "the answer of dispatch.seat.run")
            .map(SeatHandover::Ended)
            .unwrap_or_else(SeatHandover::Undecodable),
        PortAnswer::Held(held) => SeatHandover::Held(held),
        PortAnswer::Refused(refusal) => SeatHandover::Refused(refusal),
        PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => SeatHandover::Unrecoverable,
    }
}

/// Hands one try to the named seat filler over `dispatch.seat.run`.
pub(crate) fn run_seat(core: &dyn CoreCalls, seat: Name, request: &SeatRun) -> SeatHandover {
    let call = seat_run_call(seat);
    decode_answer(core.call_port(&call, &encode(request), None))
}

/// Checks whether this act already started a `dispatch.seat.run` fill and reads its Gate outcome
/// without starting a new fill or consuming a slot.
pub(crate) fn prior_seat_outcome(core: &dyn CoreCalls, seat: Name) -> Option<SeatHandover> {
    core.fill_outcome(&seat_run_call(seat)).map(decode_answer)
}
