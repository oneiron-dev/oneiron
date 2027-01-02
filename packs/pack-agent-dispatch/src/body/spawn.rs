//! `dispatch.spawn`: resolves a saved, on definition with a resident through authenticated
//! `agentdef.{get,made_from,seat_of}` reads, enforces repeat identity, and enqueues `dispatch.step`.

use super::{decode_exact, encode};
use crate::fork_forms::{ForkSeal, SpawnInput};
use crate::forms::{ChildRecord, ForkSpec, SpawnArgs, Spawned, StepWork};
use crate::{child_id, kinds, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, ContentHash, CoreCalls, InnerCall};
use forms_agentdef::{DefinitionSeen, GetArgs, MadeAs, MadeFromArgs, MadeSeen, SeatOf, SeatOfArgs};
use serde::Serialize;

#[path = "forks.rs"]
mod forks;
#[path = "view_patch.rs"]
mod view_patch;

/// A saved version as `agentdef.get` answers it, and the bytes behind the form: the labels of the version's models. No
/// child needs them; the digest its agent was admitted by covers them.
struct SavedDefinition {
    seen: DefinitionSeen,
    labels: Vec<u8>,
}

pub(super) fn decode(bytes: &[u8]) -> Result<SpawnInput, Refusal> {
    let what = "the arguments of dispatch.spawn";
    match bytes.first() {
        Some(2..=7) => decode_exact(bytes, what),
        _ => decode_exact(bytes, what).map(SpawnInput::Legacy),
    }
}

pub(super) fn conflict() -> Refusal {
    Refusal::new(
        words::SPAWN_CONFLICT,
        "this spawn repeat key is already bound to different start terms",
    )
}

pub(crate) fn run_spawn(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args_bytes: &[u8],
) -> Result<Answer, Refusal> {
    let request = ContentHash::of(args_bytes);
    let (anchor, args, context, spec) = match decode(args_bytes)? {
        SpawnInput::Legacy(args) => {
            let (seen, agent) = resident(core, &args)?;
            let seat = resolve_seat(core, &args, &seen, agent)?;
            return enqueue(cx, view, core, args, seen, agent, seat, None, None);
        }
        SpawnInput::Fork { anchor, args } => (anchor, args, None, None),
        SpawnInput::InContext {
            anchor,
            args,
            context,
        } => (anchor, args, Some(context), None),
        SpawnInput::WithSpec {
            anchor,
            args,
            context,
            spec,
        } => (anchor, args, context, Some(*spec)),
    };
    super::lanes::check(spec.as_ref())?;
    forks::launch(
        cx,
        view,
        core,
        anchor,
        args,
        context.as_deref(),
        spec,
        request,
    )
}

pub(super) fn resident(
    core: &dyn CoreCalls,
    args: &SpawnArgs,
) -> Result<(DefinitionSeen, Id), Refusal> {
    let saved = read_definition(core, args.definition, args.version)?;
    let agent = resolve_admitted_agent(core, args, &saved)?;
    Ok((saved.seen, agent))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn enqueue(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SpawnArgs,
    seen: DefinitionSeen,
    agent: Id,
    seat: Name,
    fork: Option<ForkSeal>,
    fork_spec: Option<ForkSpec>,
) -> Result<Answer, Refusal> {
    let asker = cx.actor.id;
    let child = child_id(&asker, &args.id.unwrap_or(cx.act));
    let parent = core.agent_run().map(|run| run.id);

    let record = ChildRecord {
        child,
        asker,
        parent,
        place: cx.place,
        definition: args.definition,
        requested_version: args.version,
        resolved_version: seen.made.version,
        fork,
        agent,
        seat: seat.clone(),
        need: args.need.clone(),
        prompt: args.prompt.clone(),
        narrowing: args.narrowing.clone(),
        fork_spec,
    };
    let key = RowKey::by_id(kinds::CHILD, child);
    if let Some(existing_row) = view.get(&key) {
        let existing: ChildRecord = existing_row.read_in_form().map_err(|_| {
            Refusal::new(
                words::UNREADABLE,
                "existing child record does not decode in its stored form",
            )
        })?;
        if existing == record {
            return Ok(Answer {
                output: encode(&Spawned { child }),
                ..Answer::default()
            });
        }
        return Err(conflict());
    }

    let draft = Draft::in_form(key.clone(), kinds::CHILD, cx.place, &record).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "child record does not encode in its stored form",
        )
    })?;
    let work_payload = StepWork {
        child,
        asker,
        agent,
        seat,
        definition: args.definition,
        version: seen.made.version,
        need: args.need,
        prompt: args.prompt,
        narrowing: args.narrowing,
        parent,
        fork_spec: record.fork_spec,
    };
    let bytes = work_payload.queued(record.fork.as_ref());
    let batch = Batch::new().expect(key, Expected::Absent).put(draft);
    Ok(Answer {
        output: encode(&Spawned { child }),
        batch,
        ..Answer::default()
    }
    .enqueuing(verbs::STEP, &child.to_stored(), bytes))
}

pub(super) fn call_read<Req: Serialize, Res: serde::de::DeserializeOwned>(
    core: &dyn CoreCalls,
    verb: &Name,
    req: &Req,
    what: &str,
) -> Result<Res, Refusal> {
    decode_exact(&read_bytes(core, verb, req)?, what)
}

fn read_bytes<Req: Serialize>(
    core: &dyn CoreCalls,
    verb: &Name,
    req: &Req,
) -> Result<Vec<u8>, Refusal> {
    let input = ActInput {
        args: encode(req),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(verb, &input) {
        InnerCall::Done(bytes) => Ok(bytes),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
            words::UNREADABLE,
            format!("{verb} did not return a live answer"),
        )),
    }
}

fn read_definition(
    core: &dyn CoreCalls,
    definition: Id,
    version: Option<u32>,
) -> Result<SavedDefinition, Refusal> {
    let asked = GetArgs {
        definition,
        version,
    };
    let answer = read_bytes(core, &outside::AGENTDEF_GET, &asked)?;
    let (seen, labels) = postcard::take_from_bytes::<DefinitionSeen>(&answer).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "the answer of agentdef.get does not decode as its form",
        )
    })?;
    let version_ok = match version {
        Some(v) => seen.made.version == v,
        None => seen.made.version == seen.newest,
    };
    if seen.made.definition != definition || !version_ok {
        return Err(Refusal::new(
            outside::AGENTDEF_NO_SUCH_DEFINITION,
            "the requested or current newest version of the definition is not shown",
        ));
    }
    if seen.retired {
        return Err(Refusal::new(
            outside::AGENTDEF_RETIRED,
            "the definition is retired and cannot be started",
        ));
    }
    if !seen.on {
        return Err(Refusal::new(
            outside::AGENTDEF_OFF,
            "the definition is off and cannot be started",
        ));
    }
    if seen.fields.bound.propose_only {
        return Err(Refusal::new(
            words::NOT_BUILT,
            "propose-only definition bounds are not supported in dispatch yet",
        ));
    }
    let labels = labels.to_vec();
    Ok(SavedDefinition { seen, labels })
}

fn resolve_admitted_agent(
    core: &dyn CoreCalls,
    args: &SpawnArgs,
    saved: &SavedDefinition,
) -> Result<Id, Refusal> {
    let mut residents: Vec<MadeSeen> = call_read(
        core,
        &outside::AGENTDEF_MADE_FROM,
        &MadeFromArgs {
            definition: args.definition,
        },
        "the answer of agentdef.made_from",
    )?;
    residents.retain(|m| m.from == saved.seen.made && m.made_as == MadeAs::Resident);
    // A unique binding suffices. Only the identity derived at admission can break a tie.
    if residents.len() > 1 {
        let expected = expected_admitted_agent(&args.definition, saved);
        residents.retain(|m| m.made == expected.0);
    }
    let [resident] = residents.as_slice() else {
        return Err(Refusal::new(
            words::NO_SUCH_AGENT,
            "no single resident can be chosen for this saved version of the definition",
        ));
    };
    Ok(resident.made)
}

fn resolve_seat(
    core: &dyn CoreCalls,
    args: &SpawnArgs,
    seen: &DefinitionSeen,
    agent: Id,
) -> Result<Name, Refusal> {
    if let Some(seat) = &seen.fields.seat {
        return Ok(seat.clone());
    }
    read_seat(core, args, seen, agent)
}

pub(super) fn read_seat(
    core: &dyn CoreCalls,
    args: &SpawnArgs,
    seen: &DefinitionSeen,
    agent: Id,
) -> Result<Name, Refusal> {
    let out: SeatOf = call_read(
        core,
        &outside::AGENTDEF_SEAT_OF,
        &SeatOfArgs { agent },
        "the answer of agentdef.seat_of",
    )?;
    if out.definition != args.definition
        || out.version != seen.made.version
        || seen
            .fields
            .seat
            .as_ref()
            .is_some_and(|seat| *seat != out.seat)
    {
        return Err(Refusal::new(
            words::NO_SUCH_AGENT,
            "agentdef.seat_of does not match the resolved definition version",
        ));
    }
    if out.retired {
        return Err(Refusal::new(
            outside::AGENTDEF_RETIRED,
            "the definition is retired and cannot be started",
        ));
    }
    if !out.on {
        return Err(Refusal::new(
            outside::AGENTDEF_OFF,
            "the definition is off and cannot be started",
        ));
    }
    Ok(out.seat)
}

fn expected_admitted_agent(definition: &Id, saved: &SavedDefinition) -> PersonId {
    let agent_name = format!("agentdef.def_{}", definition.to_hex());
    let digest = ContentHash::of(&[encode(&saved.seen.fields), saved.labels.clone()].concat());
    PersonId::of(&[b"agentdef", agent_name.as_bytes(), &digest.0])
}
