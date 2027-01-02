//! The sole caller of the dispatch.seat port: describe, note and run.

use super::{decode_exact, encode};
use crate::forms::{
    ChildRecord, CursorRow, RunRef, SeatDescribed, SeatEnded, SeatInfoArgs, SeatNote, SeatNoted,
    SeatRun,
};
use crate::{kinds, outside, ports, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeldAct, PortAnswer, PortCall};
use forms_agentdef::{FacetResolveArgs, FacetResolvedOut, SeatOf, SeatOfArgs};

/// The seat an agent runs on, with no facet of it named.
pub(super) fn resolve(core: &dyn CoreCalls, agent: Id) -> Result<Name, Refusal> {
    resolve_for_facet(core, agent, None, None).map(|runs_on| runs_on.seat)
}

/// What a run of an agent stands on. The agent is the same whichever facet runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RunsOn {
    pub agent: Id,
    pub seat: Name,
    /// The model the facet names; `None`: as the launch says, or the house routes.
    pub model_slot: Option<String>,
}

/// [`resolve`] for one facet: its own seat where it names one, else its agent's, and its own model. A facet runs its
/// agent's definition, so that one is asked for either way: when it is off or retired, no seat of a facet runs it.
pub(crate) fn resolve_for_facet(
    core: &dyn CoreCalls,
    agent: Id,
    facet_seat: Option<Name>,
    facet_model_slot: Option<String>,
) -> Result<RunsOn, Refusal> {
    let seat = seat_of_agent(core, agent)?;
    Ok(RunsOn {
        agent,
        seat: facet_seat.unwrap_or(seat),
        model_slot: facet_model_slot,
    })
}

/// What a run stands on: the agent's own seat, or what its facet names. `agentdef.facet.resolve` gives a facet only
/// while it is active and a launch may take its definition, so its refusal here leaves the run unreserved.
pub(super) fn resolve_run(
    core: &dyn CoreCalls,
    agent: Id,
    facet_id: Option<&str>,
) -> Result<RunsOn, Refusal> {
    let Some(facet_id) = facet_id else {
        return resolve_for_facet(core, agent, None, None);
    };
    let asked = FacetResolveArgs {
        core_person: agent,
        facet_id: facet_id.to_owned(),
        live: None,
    };
    let facet: FacetResolvedOut = super::spawn::call_read(
        core,
        &outside::AGENTDEF_FACET_RESOLVE,
        &asked,
        "the answer of agentdef.facet.resolve",
    )?;
    resolve_for_facet(core, agent, Some(facet.seat), facet.model_slot)
}

fn seat_of_agent(core: &dyn CoreCalls, agent: Id) -> Result<Name, Refusal> {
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
    let seat = match facet_seat(cx, view, core, agent, &note)? {
        Some(seat) => seat,
        None => resolve(core, agent)?,
    };
    reply::<SeatNoted>(note_seat(core, seat, &note))
}

/// A note for the run of a facet goes to the seat that runs it, which need not be its agent's.
fn facet_seat(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    agent: Id,
    note: &SeatNote,
) -> Result<Option<Name>, Refusal> {
    let row = view.get(&super::wake::run_key(note.id));
    let row = row.filter(|row| row.place.is_inside(&cx.place));
    let Some(Ok(CursorRow::RoomRun(run))) = row.map(|row| row.read_in_form()) else {
        return Ok(None);
    };
    match (&run.facet_id, run.phase.seat()) {
        (Some(_), Some(seat)) if run.agent == agent => Ok(Some(seat)),
        (Some(facet_id), None) if run.agent == agent => {
            resolve_run(core, agent, Some(facet_id)).map(|on| Some(on.seat))
        }
        _ => Ok(None),
    }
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
