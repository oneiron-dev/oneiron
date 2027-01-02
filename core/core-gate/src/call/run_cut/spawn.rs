//! Gate-side authentication and binding for production `dispatch.spawn` calls (`bind_spawn`).
//!
//! Captures live authenticated `agentdef.{get,made_from,seat_of}` inner reads performed during a
//! `dispatch.spawn` flight, checks that hook rewrites never redirect or expand start terms,
//! verifies pins, served row versions, actor chain, live agent standing, and installed seat route
//! on the fresh pre-commit snapshot, and hands the verified restrictions to `run_cut::open_cut`.

#[path = "forks.rs"]
pub(crate) mod forks;

use super::{ActiveCut, RunCutRecord, run_narrowed};
use crate::judge::{self, Judged, ProvedActor};
use crate::types::{CallId, ReadState};
use crate::verbs::VerbRow;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, HolderKind};
use core_decls::setting::Value;
use core_pack_api::carry::RunCut;
use core_pack_api::{ActInput, Callers, ContentHash, EnqueueWork, Pin, PortCall, Reach};
use core_people::{PersonId, PersonKind};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, RowKey, View, Want};
use core_run::WorkId;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeSet;

pub(crate) const DISPATCH_PACK: Name = Name::new("dispatch");
pub(crate) const DISPATCH_SPAWN: Name = Name::new("dispatch.spawn");
pub(crate) const DISPATCH_STEP: Name = Name::new("dispatch.step");
pub(crate) const DISPATCH_SEAT_PORT: Name = Name::new("dispatch.seat");
pub(crate) const DISPATCH_SEAT_RUN: Name = Name::new("dispatch.seat.run");
pub(crate) const DISPATCH_CHILD_TABLE: Name = Name::new("dispatch.child");
pub(crate) const PURPOSE_DISPATCH_RUN_ID: Purpose = Purpose::new("dispatch.run.id");

pub(crate) const AGENTDEF_PACK: Name = Name::new("agentdef");
pub(crate) const AGENTDEF_GET: Name = Name::new("agentdef.get");
pub(crate) const AGENTDEF_MADE_FROM: Name = Name::new("agentdef.made_from");
pub(crate) const AGENTDEF_SEAT_OF: Name = Name::new("agentdef.seat_of");

const MAX_TRACKED_FLIGHTS: usize = 32;

/// Published wire form of `dispatch.spawn` narrowing (read-only Gate decoder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SpawnNarrowing {
    pub(crate) verbs: Vec<Name>,
    pub(crate) places: Vec<Place>,
}

/// Published wire form of `dispatch.spawn` arguments (read-only Gate decoder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SpawnArgs {
    pub(crate) definition: Id,
    pub(crate) version: Option<u32>,
    pub(crate) need: Name,
    pub(crate) prompt: RowKey,
    pub(crate) narrowing: Option<SpawnNarrowing>,
    pub(crate) id: Option<Id>,
}

/// Published wire form of `dispatch.spawn` output (read-only Gate decoder).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Spawned {
    pub(crate) child: Id,
}

/// Published wire form of `dispatch.step` queued work bytes (read-only Gate decoder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StepWork {
    pub(crate) child: Id,
    pub(crate) asker: Id,
    pub(crate) agent: Id,
    pub(crate) seat: Name,
    pub(crate) definition: Id,
    pub(crate) version: u32,
    pub(crate) need: Name,
    pub(crate) prompt: RowKey,
    pub(crate) narrowing: Option<SpawnNarrowing>,
    pub(crate) parent: Option<Id>,
}

/// Published wire form of `dispatch.child` repeat record (read-only Gate decoder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChildRecord {
    pub(crate) child: Id,
    pub(crate) asker: Id,
    pub(crate) parent: Option<Id>,
    pub(crate) place: Place,
    pub(crate) definition: Id,
    pub(crate) requested_version: Option<u32>,
    pub(crate) resolved_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fork: Option<forks::ForkSeal>,
    pub(crate) agent: Id,
    pub(crate) seat: Name,
    pub(crate) need: Name,
    pub(crate) prompt: RowKey,
    pub(crate) narrowing: Option<SpawnNarrowing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fork_spec: Option<forks::ForkSpec>,
}

/// Published `agentdef` wire forms verified by the Gate (no dependency on pack crates).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct VersionRef {
    definition: Id,
    version: u32,
}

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
    /// The bytes behind the old form: the labels of the version's models. The Gate reads none of them; the digest
    /// its agent was admitted by covers them.
    #[serde(skip)]
    labels: Vec<u8>,
}

/// Immutable Gate-recorded spawn terms stored on a dispatch child's `RunCutRecord`
/// so repeats and changed-term rejections are verified authoritatively across restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SpawnBinding {
    pub(crate) child: Id,
    pub(crate) asker: Holder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent_binding: Option<Id>,
    pub(crate) launch_place: Place,
    pub(crate) definition: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) requested_version: Option<u32>,
    pub(crate) resolved_version: u32,
    pub(crate) agent: Id,
    pub(crate) seat: Name,
    pub(crate) need: Name,
    pub(crate) prompt: RowKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) narrowing: Option<SpawnNarrowing>,
    pub(crate) launch_cut: RunCut,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fork: Option<forks::Record>,
}

/// Verified spawn facts produced by [`bind_spawn`] and handed to `work::batch_of` / `open_cut`.
#[derive(Clone, Debug)]
pub(crate) struct BoundSpawn {
    pub(crate) child: Id,
    pub(crate) work: WorkId,
    pub(crate) agent: Id,
    pub(crate) seat_pin: Pin,
    pub(crate) cut: RunCut,
    pub(crate) powers: BTreeSet<Name>,
    pub(crate) binding: SpawnBinding,
    pub(crate) sign_in_alone: bool,
    pub(crate) child_draft: Option<ChildRecord>,
    pub(crate) inline: Option<forks::Inline>,
}

/// Authenticated inner read observation captured inside `GateCalls::inner_act`.
#[derive(Clone, Debug)]
pub(crate) struct CapturedRead {
    pub(crate) verb: Name,
    pub(crate) input: Vec<u8>,
    pub(crate) place: Place,
    pub(crate) chain: Vec<Holder>,
    pub(crate) output: Vec<u8>,
    pub(crate) agentdef_pin: Pin,
    pub(crate) served: Vec<(RowKey, Id)>,
}

#[derive(Clone, Debug)]
struct OriginalStart {
    input: Vec<u8>,
    place: Place,
    actor: Holder,
}

#[derive(Clone, Debug, Default)]
struct FlightTrack {
    original: Option<OriginalStart>,
    reads: Vec<CapturedRead>,
    unsaved: Vec<Vec<u8>>,
    blind_submitted: bool,
    child_draft: Option<ChildRecord>,
}

thread_local! {
    static FLIGHTS: RefCell<Vec<(CallId, FlightTrack)>> = const { RefCell::new(Vec::new()) };
}

fn with_flight_mut<R>(call: CallId, f: impl FnOnce(&mut FlightTrack) -> R) -> R {
    FLIGHTS.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some((_, entry)) = list.iter_mut().find(|(id, _)| *id == call) {
            return f(entry);
        }
        if list.len() >= MAX_TRACKED_FLIGHTS {
            list.remove(0);
        }
        list.push((call, FlightTrack::default()));
        f(&mut list.last_mut().expect("just pushed").1)
    })
}

fn with_flight_ref<R>(call: CallId, f: impl FnOnce(Option<&FlightTrack>) -> R) -> R {
    FLIGHTS.with(|cell| {
        let list = cell.borrow();
        let entry = list.iter().find(|(id, _)| *id == call).map(|(_, t)| t);
        f(entry)
    })
}

pub(crate) fn clear_flight(call: CallId) {
    FLIGHTS.with(|cell| {
        cell.borrow_mut().retain(|(id, _)| *id != call);
    });
}

/// Records the original unwrapped start terms of a production `dispatch.spawn` flight before hooks.
pub(crate) fn record_original_spawn(call: CallId, input: &[u8], place: Place, actor: Holder) {
    clear_flight(call);
    with_flight_mut(call, |t| {
        t.original = Some(OriginalStart {
            input: input.to_vec(),
            place,
            actor,
        });
    });
}

/// Records one authenticated live `agentdef` read executed by `dispatch.spawn` during this flight.
pub(crate) fn record_inner_read(outer: CallId, read: CapturedRead) {
    with_flight_mut(outer, |t| {
        t.reads.push(read);
    });
}

/// Records the frame of a fork choice that `agentdef` answered with "there is no such definition".
pub(crate) fn record_unsaved_choice(outer: CallId, input: Vec<u8>) {
    with_flight_mut(outer, |t| {
        t.unsaved.push(input);
    });
}

/// Marks a `dispatch.seat.run` fill call as having performed a blind submission.
pub(crate) fn mark_blind_submitted(call: CallId) {
    with_flight_mut(call, |t| {
        t.blind_submitted = true;
    });
}

pub(crate) fn is_blind_submitted(call: CallId) -> bool {
    with_flight_ref(call, |t| t.is_some_and(|e| e.blind_submitted))
}

fn record_child_draft(call: CallId, draft: Option<ChildRecord>) {
    with_flight_mut(call, |t| {
        t.child_draft = draft;
    });
}

fn decode_exact<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (val, rest) = postcard::take_from_bytes::<T>(bytes).ok()?;
    rest.is_empty().then_some(val)
}

fn decode_spawn_args(input: &[u8]) -> Option<SpawnArgs> {
    let frame: ActInput = decode_exact(input)?;
    if frame.place.is_some() {
        return None;
    }
    decode_exact(&frame.args)
}

fn decode_fork(input: &[u8]) -> Option<forks::Launch> {
    let frame: ActInput = decode_exact(input)?;
    if frame.place.is_some() {
        return None;
    }
    forks::decode(&frame.args).ok().flatten()
}

pub(crate) fn child_id(asker: Id, id_or_act: Id) -> Id {
    Id::of(
        PURPOSE_DISPATCH_RUN_ID,
        &[&asker.to_stored(), &id_or_act.to_stored()],
    )
}

fn expected_admitted_agent(definition: &Id, seen: &DefinitionSeen) -> Option<PersonId> {
    let agent_name = format!("agentdef.def_{}", definition.to_hex());
    let mut encoded = postcard::to_allocvec(&seen.fields).ok()?;
    encoded.extend_from_slice(&seen.labels);
    let digest = ContentHash::of(&encoded);
    Some(PersonId::of(&[
        b"agentdef",
        agent_name.as_bytes(),
        &digest.0,
    ]))
}

/// Recognizes the production `dispatch` pack by verified active declaration, Work/port pairing,
/// and active pin. A legacy test fixture that only declares `dispatch.spawn` returns `false`.
pub(crate) fn is_production_dispatch(read: &ReadState, pack: &Name) -> bool {
    if *pack != DISPATCH_PACK {
        return false;
    }
    if !read.tables.pins.iter().any(|p| p.name == DISPATCH_PACK) {
        return false;
    }
    let spawn_ok = read.tables.verbs.get(&DISPATCH_SPAWN).is_some_and(|v| {
        read.verbs
            .get(&DISPATCH_SPAWN)
            .is_some_and(|r| r.owner == DISPATCH_PACK)
            && v.decl.is_write()
            && v.decl.callers != Callers::CoreOnly
    });
    let work_ok = read
        .tables
        .work
        .get(&DISPATCH_STEP)
        .is_some_and(|(owner, _)| *owner == DISPATCH_PACK);
    let seat_call = PortCall::new(DISPATCH_SEAT_PORT, DISPATCH_SEAT_RUN);
    let step_ok = read.tables.verbs.get(&DISPATCH_STEP).is_some_and(|v| {
        read.verbs
            .get(&DISPATCH_STEP)
            .is_some_and(|r| r.owner == DISPATCH_PACK)
            && v.decl.is_write()
            && v.decl.callers == Callers::CoreOnly
            && v.decl.ports.contains(&seat_call)
    });
    let port_ok = read
        .tables
        .ports
        .declared(&DISPATCH_SEAT_PORT)
        .is_some_and(|entry| entry.owner == DISPATCH_PACK)
        && read.tables.ports.get(&DISPATCH_SEAT_PORT).is_some_and(|p| {
            p.operation(&DISPATCH_SEAT_RUN)
                .is_some_and(|op| op.reach == Reach::Inside)
        });
    spawn_ok && work_ok && step_ok && port_ok
}

pub(crate) fn is_production_dispatch_spawn(read: &ReadState, row: &VerbRow) -> bool {
    row.entry.decl.name == DISPATCH_SPAWN
        && row.owner == DISPATCH_PACK
        && is_production_dispatch(read, &row.owner)
}

pub(crate) fn is_production_dispatch_spawn_judged(read: &ReadState, judged: &Judged) -> bool {
    judged.verb.name == DISPATCH_SPAWN
        && judged.owner == DISPATCH_PACK
        && is_production_dispatch(read, &judged.owner)
}

/// Checks that no before-hook redirected the definition, version, need, prompt, repeat id,
/// or expanded narrowing/place on a production `dispatch.spawn` flight.
pub(crate) fn verify_no_spawn_rewrite(f: &super::super::Flight) -> Result<(), Refusal> {
    if f.resumed.is_some() {
        return Ok(());
    }
    let orig = with_flight_ref(f.call, |t| t.and_then(|e| e.original.clone()));
    let Some(orig) = orig else {
        return Ok(());
    };
    if orig.actor != f.actor.holder() || !f.place.is_inside(&orig.place) {
        return Err(run_narrowed());
    }
    if f.input == orig.input {
        return Ok(());
    }
    if let (Some(original), Some(now)) = (decode_fork(&orig.input), decode_fork(&f.input)) {
        return match now.only_narrows(&original, orig.place, f.place) {
            true => Ok(()),
            false => Err(run_narrowed()),
        };
    }
    let (Some(o_args), Some(c_args)) =
        (decode_spawn_args(&orig.input), decode_spawn_args(&f.input))
    else {
        return Err(run_narrowed());
    };
    if o_args.definition != c_args.definition
        || o_args.version != c_args.version
        || o_args.need != c_args.need
        || o_args.prompt != c_args.prompt
        || o_args.id != c_args.id
        || !narrowing_not_wider(
            o_args.narrowing.as_ref(),
            c_args.narrowing.as_ref(),
            orig.place,
            f.place,
        )
    {
        return Err(run_narrowed());
    }
    Ok(())
}

fn narrowing_not_wider(
    orig: Option<&SpawnNarrowing>,
    cur: Option<&SpawnNarrowing>,
    orig_place: Place,
    cur_place: Place,
) -> bool {
    let Some(o) = orig else {
        return true;
    };
    let Some(c) = cur else {
        return false;
    };
    if !c.verbs.iter().all(|v| o.verbs.contains(v)) {
        return false;
    }
    let o_places: Vec<Place> = if o.places.is_empty() {
        vec![orig_place]
    } else {
        o.places.clone()
    };
    let c_places: Vec<Place> = if c.places.is_empty() {
        vec![cur_place]
    } else {
        c.places.clone()
    };
    c_places
        .iter()
        .all(|cp| o_places.iter().any(|op| cp.is_inside(op)))
}

/// Validates the body's batch on a production `dispatch.spawn` pre-commit check and records
/// whether a fresh `dispatch.child` row was written (cross-checked against `enqueued` in `work`).
pub(crate) fn check_spawn_batch(
    f: &super::super::Flight,
    judged: &Judged,
    batch: &Batch,
    output: &[u8],
) -> Result<(), Refusal> {
    let fork = forks::decode(&judged.input.args)?;
    let id = match &fork {
        Some(fork) => fork.id(),
        None => decode_spawn_args(&f.input).ok_or_else(run_narrowed)?.id,
    };
    let expected_child = child_id(f.actor.holder().id, id.unwrap_or(f.call.0));
    let reported: Spawned = decode_exact(output).ok_or_else(run_narrowed)?;
    if reported.child != expected_child || !batch.uses.is_empty() {
        return Err(run_narrowed());
    }
    let expected_key = RowKey::by_id(DISPATCH_CHILD_TABLE, expected_child);
    if batch.wants.is_empty() {
        record_child_draft(f.call, None);
        return Ok(());
    }
    if batch.wants.len() != 1 {
        return Err(run_narrowed());
    }
    let Want::Put(draft) = &batch.wants[0] else {
        return Err(run_narrowed());
    };
    if draft.key != expected_key
        || draft.kind != DISPATCH_CHILD_TABLE
        || draft.place != judged.input.place
    {
        return Err(run_narrowed());
    }
    let rec: ChildRecord = core_rows::form::decode(&draft.body).map_err(|_| run_narrowed())?;
    if rec.child != expected_child
        || rec.asker != f.actor.holder().id
        || rec.place != judged.input.place
        || !match &fork {
            Some(fork) => fork.matches(&rec),
            None => {
                let args = decode_spawn_args(&f.input).ok_or_else(run_narrowed)?;
                rec.fork.is_none()
                    && rec.fork_spec.is_none()
                    && rec.definition == args.definition
                    && rec.requested_version == args.version
                    && rec.need == args.need
                    && rec.prompt == args.prompt
                    && rec.narrowing == args.narrowing
            }
        }
    {
        return Err(run_narrowed());
    }
    record_child_draft(f.call, Some(rec));
    Ok(())
}

/// Authenticates and binds a production `dispatch.spawn` call on the fresh pre-commit state,
/// verifying captured `agentdef` reads, active pins, served revisions, actor chain, live agent
/// standing, read rights, and installed seat route, and returning the verified restrictions for R.
pub(crate) fn bind_spawn(
    read: &ReadState,
    f: &super::super::Flight,
    judged: &Judged,
    parent: Option<&ActiveCut>,
) -> Result<BoundSpawn, Refusal> {
    if !is_production_dispatch_spawn_judged(read, judged)
        || f.for_whom.is_some()
        || f.actor.holder().kind != HolderKind::Person
    {
        return Err(run_narrowed());
    }
    verify_no_spawn_rewrite(f)?;
    let fork = forks::decode(&judged.input.args)?;
    let asker = f.actor.holder();
    let expected_chain = expected_inner_chain(judged);
    let agentdef_pin = verify_active_pack(read, &AGENTDEF_PACK)?;
    let _dispatch_pin = verify_active_pack(read, &DISPATCH_PACK)?;

    let (reads, child_draft) = with_flight_ref(f.call, |t| {
        t.map_or((Vec::new(), None), |e| {
            (e.reads.clone(), e.child_draft.clone())
        })
    });

    let proof = forks::Proof {
        read,
        flight: f,
        judged,
        parent,
        reads: &reads,
        chain: &expected_chain,
        pin: &agentdef_pin,
    };
    let (args, inherited) = match &fork {
        Some(start) => proof.anchor(start)?,
        None => (decode_spawn_args(&f.input).ok_or_else(run_narrowed)?, None),
    };
    let child = child_id(asker.id, args.id.unwrap_or(f.call.0));
    let work = core_run::pack_work_id(&DISPATCH_PACK, &DISPATCH_STEP, &child.to_stored());
    verify_live_read_power(read, f, &expected_chain, &AGENTDEF_GET, judged.input.place)?;
    let seen = verify_get_capture(
        read,
        &reads,
        &expected_chain,
        &agentdef_pin,
        judged.input.place,
        &args,
    )?;
    let agent = verify_made_from_capture(
        read,
        &reads,
        &expected_chain,
        &agentdef_pin,
        judged.input.place,
        &args,
        &seen,
    )?;
    if inherited.is_some() && agent.0 != asker.id {
        return Err(run_narrowed());
    }
    let seat_name = match inherited.or_else(|| seen.fields.seat.clone()) {
        Some(name) => name,
        None => {
            verify_live_read_power(
                read,
                f,
                &expected_chain,
                &AGENTDEF_SEAT_OF,
                judged.input.place,
            )?;
            verify_seat_of_capture(
                read,
                &reads,
                &expected_chain,
                &agentdef_pin,
                judged.input.place,
                &args,
                &seen,
                agent,
            )?
        }
    };
    let seat_pin = verify_installed_seat(read, &seat_name)?;
    let mut cut = compute_spawn_cut(
        &seen,
        &args,
        judged.input.place,
        f.from_outer.launch_cut.as_ref(),
    );
    let mut powers: BTreeSet<Name> = seen.fields.bound.verbs.iter().cloned().collect();
    let selection = fork
        .as_ref()
        .map(|start| proof.resolve(start, &seen, &mut cut, &mut powers))
        .transpose()?;
    let binding = SpawnBinding {
        child,
        asker,
        parent_binding: parent.map(|p| p.record.binding),
        launch_place: judged.input.place,
        definition: args.definition,
        requested_version: args.version,
        resolved_version: seen.made.version,
        agent: agent.0,
        seat: seat_pin.name.clone(),
        need: args.need,
        prompt: args.prompt,
        narrowing: args.narrowing,
        launch_cut: f.from_outer.launch_cut.clone().unwrap_or_default(),
        fork: selection,
    };
    let sign_in_alone = match &f.actor {
        ProvedActor::Person(p) => matches!(p.kind, core_people::ProofKind::SignIn),
        ProvedActor::Carried { sign_in_alone, .. } => *sign_in_alone,
        _ => false,
    };
    Ok(BoundSpawn {
        child,
        work,
        agent: agent.0,
        seat_pin,
        cut,
        powers,
        binding,
        sign_in_alone,
        child_draft,
        inline: fork.and_then(forks::Launch::inline),
    })
}

/// Validates a fresh `dispatch.step` enqueue against the Gate-verified [`BoundSpawn`].
pub(crate) fn validate_spawn_enqueue(
    piece: &EnqueueWork,
    bound: &BoundSpawn,
    parent: Option<&ActiveCut>,
    output: &[u8],
) -> Result<(), Refusal> {
    let reported: Spawned = decode_exact(output).ok_or_else(run_narrowed)?;
    if piece.kind != DISPATCH_STEP || piece.key != bound.child.to_stored() {
        return Err(run_narrowed());
    }
    let spec = bound
        .child_draft
        .as_ref()
        .and_then(|rec| rec.fork_spec.as_ref());
    let sw: StepWork = if let Some(fork) = &bound.binding.fork {
        let (sw, seal): (StepWork, forks::ForkSeal) = match spec {
            None => decode_exact(&piece.bytes).ok_or_else(run_narrowed)?,
            Some(spec) => {
                let (sw, seal, queued): (_, _, forks::ForkSpec) =
                    decode_exact(&piece.bytes).ok_or_else(run_narrowed)?;
                if queued != *spec {
                    return Err(run_narrowed());
                }
                (sw, seal)
            }
        };
        if seal != fork.seal {
            return Err(run_narrowed());
        }
        sw
    } else {
        decode_exact(&piece.bytes).ok_or_else(run_narrowed)?
    };
    let expected_parent = parent.map(|p| p.record.run_id);
    if sw.child != bound.child
        || reported.child != sw.child
        || sw.asker != bound.binding.asker.id
        || sw.agent != bound.agent
        || sw.seat != bound.seat_pin.name
        || sw.definition != bound.binding.definition
        || sw.version != bound.binding.resolved_version
        || sw.need != bound.binding.need
        || sw.prompt != bound.binding.prompt
        || sw.narrowing != bound.binding.narrowing
        || sw.parent != expected_parent
    {
        return Err(run_narrowed());
    }
    let Some(rec) = &bound.child_draft else {
        return Err(run_narrowed());
    };
    if rec.fork.as_ref() != bound.binding.fork.as_ref().map(|r| &r.seal)
        || rec.child != sw.child
        || rec.asker != sw.asker
        || rec.parent != sw.parent
        || rec.place != bound.binding.launch_place
        || rec.definition != sw.definition
        || rec.requested_version != bound.binding.requested_version
        || rec.resolved_version != sw.version
        || rec.agent != sw.agent
        || rec.seat != sw.seat
        || rec.need != sw.need
        || rec.prompt != sw.prompt
        || rec.narrowing != sw.narrowing
    {
        return Err(run_narrowed());
    }
    Ok(())
}

/// Validates an empty-enqueue repeat `dispatch.spawn` against the existing immutable `RunCutRecord`.
pub(crate) fn validate_spawn_repeat(
    prior: Option<&RunCutRecord>,
    bound: &BoundSpawn,
    output: &[u8],
) -> Result<(), Refusal> {
    if bound.child_draft.is_some() {
        return Err(run_narrowed());
    }
    let reported: Spawned = decode_exact(output).ok_or_else(run_narrowed)?;
    let Some(rec) = prior else {
        return Err(run_narrowed());
    };
    if rec.run_id != bound.child
        || reported.child != rec.run_id
        || rec.agent != bound.agent
        || rec.seat.as_ref() != Some(&bound.seat_pin)
        || rec.spawn.as_ref() != Some(&bound.binding)
    {
        return Err(run_narrowed());
    }
    Ok(())
}

fn expected_inner_chain(judged: &Judged) -> Vec<Holder> {
    let mut chain = judged.power.holders.clone();
    let dispatch = judge::pack_holder(&DISPATCH_PACK);
    if !chain.contains(&dispatch) {
        chain.push(dispatch);
    }
    chain
}

pub(crate) fn verify_active_pack(read: &ReadState, pack: &Name) -> Result<Pin, Refusal> {
    let pin = read
        .tables
        .pins
        .iter()
        .find(|p| p.name == *pack)
        .cloned()
        .ok_or_else(|| {
            Refusal::new(
                core_pack::words::ROUTE_HALTED,
                format!("pack {pack} is not active in this vault"),
            )
        })?;
    let cat = core_pack::read_row(&read.snapshot, pack)?;
    core_pack::route_open(cat.as_ref().map(|(_, row)| row), &pin)?;
    Ok(pin)
}

fn verify_installed_seat(read: &ReadState, seat: &Name) -> Result<Pin, Refusal> {
    let pin = verify_active_pack(read, seat)?;
    let line = PortCall::new(DISPATCH_SEAT_PORT, DISPATCH_SEAT_RUN);
    let fills = read
        .tables
        .verbs_of(seat)
        .any(|v| v.decl.fills.as_ref() == Some(&line));
    if !fills {
        return Err(Refusal::new(
            super::super::words::NOT_A_FILLER,
            format!("the pack {seat} does not fill dispatch.seat.run"),
        ));
    }
    Ok(pin)
}

fn verify_live_read_power(
    read: &ReadState,
    f: &super::super::Flight,
    chain: &[Holder],
    verb: &Name,
    place: Place,
) -> Result<(), Refusal> {
    let row = read.verbs.get(verb).ok_or_else(run_narrowed)?;
    if row.owner != AGENTDEF_PACK {
        return Err(run_narrowed());
    }
    let actor = ProvedActor::Carried {
        outer: f.call,
        first: f.actor.holder(),
        chain: chain.to_vec(),
        owner_grade: false,
        sign_in_alone: false,
    };
    let _ = judge::judge_power(read, &row.entry.decl, &actor, None, &place)?;
    Ok(())
}

fn capture_base_valid(
    read: &ReadState,
    cap: &CapturedRead,
    verb: &Name,
    chain: &[Holder],
    agentdef_pin: &Pin,
    place: Place,
) -> bool {
    if cap.verb != *verb
        || cap.place != place
        || cap.chain != chain
        || cap.agentdef_pin != *agentdef_pin
    {
        return false;
    }
    cap.served.iter().all(|(key, ver)| {
        read.snapshot
            .get(key)
            .is_some_and(|row| row.version() == *ver)
    })
}

/// Only a visible definition may be taken from above the spawn. Its place is not the
/// launch place: the child's cut still meets the latter.
fn is_at_or_enclosing(row_place: Place, call_place: Place) -> bool {
    row_place.is_inside(&call_place) || call_place.is_inside(&row_place)
}

fn verify_get_capture(
    read: &ReadState,
    reads: &[CapturedRead],
    chain: &[Holder],
    agentdef_pin: &Pin,
    place: Place,
    args: &SpawnArgs,
) -> Result<DefinitionSeen, Refusal> {
    let mut matched = None;
    for cap in reads {
        if !capture_base_valid(read, cap, &AGENTDEF_GET, chain, agentdef_pin, place) {
            continue;
        }
        let Some(frame) = decode_exact::<ActInput>(&cap.input) else {
            continue;
        };
        if frame.place.is_some() {
            continue;
        }
        let Some(req) = decode_exact::<GetArgs>(&frame.args) else {
            continue;
        };
        if req.definition != args.definition || req.version != args.version {
            continue;
        }
        let (mut seen, labels) =
            postcard::take_from_bytes::<DefinitionSeen>(&cap.output).map_err(|_| run_narrowed())?;
        seen.labels = labels.to_vec();
        matched = Some(seen);
    }
    let seen = matched.ok_or_else(run_narrowed)?;
    let version_ok = match args.version {
        Some(v) => seen.made.version == v,
        None => seen.made.version == seen.newest,
    };
    if seen.made.definition != args.definition
        || !version_ok
        || !seen.on
        || seen.retired
        || !is_at_or_enclosing(seen.place, place)
        || seen.fields.bound.propose_only
    {
        return Err(run_narrowed());
    }
    Ok(seen)
}

fn verify_made_from_capture(
    read: &ReadState,
    reads: &[CapturedRead],
    chain: &[Holder],
    agentdef_pin: &Pin,
    place: Place,
    args: &SpawnArgs,
    seen: &DefinitionSeen,
) -> Result<PersonId, Refusal> {
    let mut matched = None;
    for cap in reads {
        if !capture_base_valid(read, cap, &AGENTDEF_MADE_FROM, chain, agentdef_pin, place) {
            continue;
        }
        let Some(frame) = decode_exact::<ActInput>(&cap.input) else {
            continue;
        };
        if frame.place.is_some() {
            continue;
        }
        let Some(req) = decode_exact::<MadeFromArgs>(&frame.args) else {
            continue;
        };
        if req.definition != args.definition {
            continue;
        }
        let rows: Vec<MadeSeen> = decode_exact(&cap.output).ok_or_else(run_narrowed)?;
        matched = Some(rows);
    }
    let mut residents = matched.ok_or_else(run_narrowed)?;
    residents.retain(|m| m.from == seen.made && m.made_as == MadeAs::Resident);
    if residents.len() > 1 {
        let expected = expected_admitted_agent(&args.definition, seen).ok_or_else(run_narrowed)?;
        residents.retain(|m| m.made == expected.0);
    }
    let [resident] = residents.as_slice() else {
        return Err(run_narrowed());
    };
    let agent = PersonId(resident.made);
    if !read.folded.people.is_in(&agent)
        || read.folded.people.kind(&agent) != Some(PersonKind::Agent)
    {
        return Err(run_narrowed());
    }
    Ok(agent)
}

#[allow(clippy::too_many_arguments)]
fn verify_seat_of_capture(
    read: &ReadState,
    reads: &[CapturedRead],
    chain: &[Holder],
    agentdef_pin: &Pin,
    place: Place,
    args: &SpawnArgs,
    seen: &DefinitionSeen,
    agent: PersonId,
) -> Result<Name, Refusal> {
    let mut matched = None;
    for cap in reads {
        if !capture_base_valid(read, cap, &AGENTDEF_SEAT_OF, chain, agentdef_pin, place) {
            continue;
        }
        let Some(frame) = decode_exact::<ActInput>(&cap.input) else {
            continue;
        };
        if frame.place.is_some() {
            continue;
        }
        let Some(req) = decode_exact::<SeatOfArgs>(&frame.args) else {
            continue;
        };
        if req.agent != agent.0 {
            continue;
        }
        let out: SeatOf = decode_exact(&cap.output).ok_or_else(run_narrowed)?;
        matched = Some(out);
    }
    let out = matched.ok_or_else(run_narrowed)?;
    if out.definition != args.definition
        || out.version != seen.made.version
        || !out.on
        || out.retired
    {
        return Err(run_narrowed());
    }
    Ok(out.seat)
}

fn compute_spawn_cut(
    seen: &DefinitionSeen,
    args: &SpawnArgs,
    spawn_place: Place,
    launch_cut: Option<&RunCut>,
) -> RunCut {
    let bound_places: BTreeSet<Place> = if seen.fields.bound.places.is_empty() {
        BTreeSet::from([seen.place])
    } else {
        seen.fields.bound.places.iter().copied().collect()
    };
    let bound_cut = RunCut {
        verbs: None,
        places: Some(bound_places),
        ..RunCut::default()
    };
    let narrowing_cut = match &args.narrowing {
        None => RunCut::default(),
        Some(n) => {
            let places: BTreeSet<Place> = if n.places.is_empty() {
                BTreeSet::from([spawn_place])
            } else {
                n.places.iter().copied().collect()
            };
            RunCut {
                verbs: Some(n.verbs.iter().cloned().collect()),
                places: Some(places),
                ..RunCut::default()
            }
        }
    };
    let spawn_place_cut = RunCut {
        verbs: None,
        places: Some(BTreeSet::from([spawn_place])),
        ..RunCut::default()
    };
    let mut cut = bound_cut.meet(&narrowing_cut).meet(&spawn_place_cut);
    if let Some(lc) = launch_cut {
        cut = cut.meet(lc);
    }
    cut
}
