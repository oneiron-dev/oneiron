//! `dispatch.spawn`: resolves a saved, on, admitted agent definition through authenticated
//! `agentdef.{get,made_from,seat_of}` reads, enforces repeat identity, and enqueues `dispatch.step`.

use super::{decode_exact, encode};
use crate::forms::{ChildRecord, SpawnArgs, Spawned, StepWork};
use crate::{child_id, kinds, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, ContentHash, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};

// Published wire projections of `agentdef` reads (no runtime dependency on pack-agent-definitions).

use crate::fork_forms::{ForkSeal, SpawnInput, VersionRef};
#[path = "forks.rs"]
mod forks;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct GetArgs {
    definition: Id,
    version: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct MadeFromArgs {
    definition: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum MadeAs {
    Resident,
    Run,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct MadeSeen {
    from: VersionRef,
    made: Id,
    made_as: MadeAs,
    by: Id,
    at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SeatOfArgs {
    agent: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SeatOf {
    definition: Id,
    version: u32,
    on: bool,
    retired: bool,
    seat: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SkillRef {
    name: String,
    min_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Bound {
    verbs: Vec<Name>,
    places: Vec<Place>,
    propose_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct DialValue {
    key: Name,
    value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Definition {
    name: String,
    description: String,
    instructions: String,
    skills: Vec<SkillRef>,
    connectors: Vec<String>,
    models: Vec<String>,
    voice: Option<String>,
    persona_hole: Option<String>,
    seat: Option<Name>,
    bound: Bound,
    dials: Vec<DialValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct DefinitionSeen {
    made: VersionRef,
    version_id: Id,
    newest: u32,
    on: bool,
    retired: bool,
    forked_from: Option<VersionRef>,
    place: Place,
    saved_at: Moment,
    saved_by: Id,
    fields: Definition,
    /// The bytes behind the old form: the labels of the version's models. No child needs them; the digest its
    /// agent was admitted by covers them.
    #[serde(skip)]
    labels: Vec<u8>,
}

pub(super) fn decode(bytes: &[u8]) -> Result<SpawnInput, Refusal> {
    let what = "the arguments of dispatch.spawn";
    match bytes.first() {
        Some(2 | 3) => decode_exact(bytes, what),
        _ => decode_exact(bytes, what).map(SpawnInput::Legacy),
    }
}

fn conflict() -> Refusal {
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
    let args = match decode(args_bytes)? {
        SpawnInput::Legacy(args) => args,
        SpawnInput::Fork { anchor, args } => {
            return forks::launch(cx, view, core, anchor, args, ContentHash::of(args_bytes));
        }
    };
    let seen = read_definition(core, args.definition, args.version)?;
    let agent = resolve_admitted_agent(core, &args, &seen)?;
    let seat = resolve_seat(core, &args, &seen, agent)?;
    enqueue(cx, view, core, args, seen, agent, seat, None)
}

#[allow(clippy::too_many_arguments)]
fn enqueue(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SpawnArgs,
    seen: DefinitionSeen,
    agent: Id,
    seat: Name,
    fork: Option<ForkSeal>,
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
    };
    let bytes = match record.fork {
        Some(seal) => encode(&(work_payload, seal)),
        None => encode(&work_payload),
    };
    let batch = Batch::new().expect(key, Expected::Absent).put(draft);
    Ok(Answer {
        output: encode(&Spawned { child }),
        batch,
        ..Answer::default()
    }
    .enqueuing(verbs::STEP, &child.to_stored(), bytes))
}

fn call_read<Req: Serialize, Res: serde::de::DeserializeOwned>(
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
) -> Result<DefinitionSeen, Refusal> {
    let asked = GetArgs {
        definition,
        version,
    };
    let answer = read_bytes(core, &outside::AGENTDEF_GET, &asked)?;
    let (mut seen, labels) =
        postcard::take_from_bytes::<DefinitionSeen>(&answer).map_err(|_| {
            Refusal::new(
                words::UNREADABLE,
                "the answer of agentdef.get does not decode as its form",
            )
        })?;
    seen.labels = labels.to_vec();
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
    Ok(seen)
}

fn resolve_admitted_agent(
    core: &dyn CoreCalls,
    args: &SpawnArgs,
    seen: &DefinitionSeen,
) -> Result<Id, Refusal> {
    let made: Vec<MadeSeen> = call_read(
        core,
        &outside::AGENTDEF_MADE_FROM,
        &MadeFromArgs {
            definition: args.definition,
        },
        "the answer of agentdef.made_from",
    )?;
    let expected = expected_admitted_agent(&args.definition, seen);
    let matches: Vec<&MadeSeen> = made
        .iter()
        .filter(|m| m.from == seen.made && m.made_as == MadeAs::Resident)
        .collect();
    if matches.len() != 1 || matches[0].made != expected.0 {
        return Err(Refusal::new(
            words::NO_SUCH_AGENT,
            "no exact admitted resident matches this saved version of the definition",
        ));
    }
    Ok(expected.0)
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
    let out: SeatOf = call_read(
        core,
        &outside::AGENTDEF_SEAT_OF,
        &SeatOfArgs { agent },
        "the answer of agentdef.seat_of",
    )?;
    if out.definition != args.definition || out.version != seen.made.version {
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

fn expected_admitted_agent(definition: &Id, seen: &DefinitionSeen) -> PersonId {
    let agent_name = format!("agentdef.def_{}", definition.to_hex());
    let digest = ContentHash::of(&[encode(&seen.fields), seen.labels.clone()].concat());
    PersonId::of(&[b"agentdef", agent_name.as_bytes(), &digest.0])
}
