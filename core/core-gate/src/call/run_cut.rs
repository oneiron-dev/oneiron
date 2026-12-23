//! Private Gate module for narrowed agent runs: immutable run-cut records, resolution, and
//! enforcement (`open_cut`, `cut_for`, `admit_cut`).
//!
//! Plain existing starts with no cut and no parent take the unchanged old path (no `RunCutRecord`,
//! no `PackWorkRow::run_cut`, no `LaunchCeiling`, no `RunSight`).

pub(crate) mod ceiling;
pub(crate) mod layout;
pub(crate) mod spawn;
pub(crate) mod view;

use self::ceiling::{HolderCeiling, LaunchCeiling, PowerCell};
use super::Flight;
use crate::judge::{self, Judged, ProvedActor};
use crate::kinds::{KIND_RUN_CUT, KIND_RUN_CUT_PENDING, TABLE_RUN_CUT, TABLE_RUN_CUT_PENDING};
use crate::types::{CallId, CallReq, Origin, ReadState};
use crate::verbs::VerbRow;
use crate::view::NarrowedView;
use crate::view::case_sources::{self, CaseSourcesFilter};
use crate::view::inputs::InputsOnly;
use crate::view::run_sight::RunSight;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, HolderKind, OwnerAccess};
use core_gate_read::carry::words::RUN_NARROWED;
use core_gate_read::carry::{self, RUN_NARROWED_WHY};
use core_grant::{AgentReach, Reach};
use core_pack_api::body::AgentRun;
use core_pack_api::carry::{CarryLive, CarrySessionId, RunCut};
use core_pack_api::{InputRead, Pin, PortCall};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View, Want};
use core_run::{PackWorkRow, TryState, WorkId};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Purpose of the deterministic binding id connecting a `PackWorkRow` and its `RunCutRecord`.
pub(crate) const PURPOSE_RUN_CUT: Purpose = Purpose::new("gate.run_cut");
/// Purpose of child agent-run ids minted for descendant work without a carry session of its own.
pub(crate) const PURPOSE_AGENT_RUN: Purpose = Purpose::new("gate.agent_run");

struct ForwardCutFrame {
    call: CallId,
    in_pack_body: bool,
    gate_cut_refused: bool,
}

thread_local! {
    static FORWARD_CUT_FRAMES: RefCell<Vec<ForwardCutFrame>> = const { RefCell::new(Vec::new()) };
}

/// Scoped provenance tracker for one forwarded act (`nested::GateCalls::inner_act`).
/// Distinguishes a Gate-raised cut refusal from any refusal returned by a target pack body.
pub(crate) struct ForwardCutScope {
    depth: Option<usize>,
}

impl ForwardCutScope {
    pub(crate) fn enter_if(forwarded: bool, call: CallId) -> Self {
        if !forwarded {
            return Self { depth: None };
        }
        FORWARD_CUT_FRAMES.with_borrow_mut(|frames| {
            frames.push(ForwardCutFrame {
                call,
                in_pack_body: false,
                gate_cut_refused: false,
            });
            Self {
                depth: Some(frames.len()),
            }
        })
    }

    pub(crate) fn into_gate_cut_refused(self) -> bool {
        let Some(depth) = self.depth else {
            return false;
        };
        let refused = FORWARD_CUT_FRAMES.with_borrow(|frames| {
            frames
                .get(depth - 1)
                .is_some_and(|frame| frame.gate_cut_refused)
        });
        refused
    }
}

impl Drop for ForwardCutScope {
    fn drop(&mut self) {
        if let Some(depth) = self.depth.take() {
            FORWARD_CUT_FRAMES.with_borrow_mut(|frames| {
                frames.truncate(depth - 1);
            });
        }
    }
}

/// Marks the live execution span of a pack body (`nested::GateCalls`) so cut refusals raised
/// during nested calls or reads inside a target pack body never masquerade as the forwarded act's
/// own post-body Gate cut refusal.
pub(crate) struct PackBodyScope {
    depth: Option<usize>,
}

impl PackBodyScope {
    pub(crate) fn enter(call: CallId) -> Self {
        FORWARD_CUT_FRAMES.with_borrow_mut(|frames| {
            let Some(top) = frames.last_mut() else {
                return Self { depth: None };
            };
            if top.call != call {
                return Self { depth: None };
            }
            top.in_pack_body = true;
            top.gate_cut_refused = false;
            Self {
                depth: Some(frames.len()),
            }
        })
    }
}

impl Drop for PackBodyScope {
    fn drop(&mut self) {
        if let Some(depth) = self.depth.take() {
            FORWARD_CUT_FRAMES.with_borrow_mut(|frames| {
                if let Some(frame) = frames.get_mut(depth - 1) {
                    frame.in_pack_body = false;
                }
            });
        }
    }
}

fn mark_gate_cut_refused() {
    FORWARD_CUT_FRAMES.with_borrow_mut(|frames| {
        if let Some(frame) = frames.last_mut()
            && !frame.in_pack_body
        {
            frame.gate_cut_refused = true;
        }
    });
}

pub(crate) fn run_narrowed() -> Refusal {
    mark_gate_cut_refused();
    generic_run_narrowed()
}

pub(crate) fn generic_run_narrowed() -> Refusal {
    Refusal::new(RUN_NARROWED, RUN_NARROWED_WHY)
}

fn ceiling_cut<T>(res: Result<T, Refusal>) -> Result<T, Refusal> {
    res.map_err(|_| run_narrowed())
}

/// Deterministic binding id for one `(work, opening_act)` pair.
pub(crate) fn binding_id(work: WorkId, opening_act: Id) -> Id {
    Id::of(
        PURPOSE_RUN_CUT,
        &[&work.0.to_stored(), &opening_act.to_stored()],
    )
}

/// Gate-only storage key of an immutable `RunCutRecord`: keyed by work AND opening act.
pub(crate) fn record_key(work: WorkId, opening_act: Id) -> RowKey {
    let mut k = Vec::with_capacity(66);
    k.extend_from_slice(&work.0.to_stored());
    k.extend_from_slice(&opening_act.to_stored());
    RowKey::new(TABLE_RUN_CUT, k)
}

/// Gate-only storage key of a pending launch cut held across Check-in approval.
pub(crate) fn pending_key(call: CallId) -> RowKey {
    RowKey::by_id(TABLE_RUN_CUT_PENDING, call.0)
}

/// In-memory Gate-only reference carried down nested calls (`FromOuter::run_cut`, `GateCalls`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RunCutRef {
    pub(crate) work: Id,
    pub(crate) opening_act: Id,
    pub(crate) binding: Id,
}

/// Immutable Gate-only record written atomically with a narrowed work start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RunCutRecord {
    pub(crate) binding: Id,
    pub(crate) work: Id,
    pub(crate) opening_act: Id,
    pub(crate) run_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent: Option<Id>,
    pub(crate) agent: Id,
    pub(crate) starter: Holder,
    pub(crate) pack: Name,
    pub(crate) pin: Pin,
    pub(crate) work_kind: Name,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<CarrySessionId>,
    pub(crate) launch_place: Place,
    pub(crate) cut: RunCut,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) powers: Option<BTreeSet<Name>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) seat: Option<Pin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) spawn: Option<spawn::SpawnBinding>,
    /// What this run, and each run above it, reads of Memory where it is input-only (`function`).
    #[serde(default, skip_serializing_if = "InputsOnly::is_empty")]
    pub(crate) inputs: InputsOnly,
    pub(crate) ceilings: Vec<LaunchCeiling>,
    pub(crate) opening_request: Id,
    pub(crate) opening_seq: u64,
    pub(crate) opened_at: Moment,
    /// Sticky writer-run sealed-source filter bound at opening for writer-capable bound runs and
    /// their descendants; absent for non-writer bound runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) case_sources: Option<CaseSourcesFilter>,
    /// Gate-proved person actor lineage (starter, agent, and all ancestor runs' starters/agents).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) ancestor_actors: BTreeSet<Id>,
}

impl RunCutRecord {
    /// True when `person` is this run's agent, its person starter, or any Gate-proved ancestor
    /// actor recorded on this run or its frozen launch ceilings.
    pub(crate) fn in_actor_lineage(&self, person: Id) -> bool {
        if self.agent == person
            || (self.starter.kind == HolderKind::Person && self.starter.id == person)
            || self.ancestor_actors.contains(&person)
        {
            return true;
        }
        self.ceilings.iter().any(|c| {
            c.holders
                .iter()
                .any(|hc| hc.holder.kind == HolderKind::Person && hc.holder.id == person)
        })
    }
}

/// Pending launch cut stored atomically alongside `HeldAct` so a cut survives launch approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PendingLaunchCut {
    pub(crate) call: Id,
    pub(crate) request: Id,
    pub(crate) verb: Name,
    pub(crate) actor: Holder,
    pub(crate) launch_place: Place,
    pub(crate) cut: RunCut,
    pub(crate) hold_ceiling: LaunchCeiling,
}

/// Resolved, verified active cut for the current snapshot.
#[derive(Clone, Debug)]
pub(crate) struct ActiveCut {
    pub(crate) record: Arc<RunCutRecord>,
    /// Authoritative replica completeness evaluated fresh on the `ReadState` that resolved this cut.
    pub(crate) replica_complete: bool,
}

impl ActiveCut {
    pub(crate) fn reference(&self) -> RunCutRef {
        RunCutRef {
            work: self.record.work,
            opening_act: self.record.opening_act,
            binding: self.record.binding,
        }
    }

    pub(crate) fn agent_run(&self) -> AgentRun {
        AgentRun {
            id: self.record.run_id,
            agent: self.record.agent,
            parent: self.record.parent,
        }
    }

    /// True when this act is the carry bridge's own work try (whose job is to forward/orchestrate
    /// target acts, while its own view, writes, arming, and nested/forwarded calls stay bound).
    pub(crate) fn is_carrier_work_try(&self, f: &Flight) -> bool {
        matches!(
            &f.origin,
            Origin::Work { pack, work }
                if self.record.session.is_some()
                    && self.record.work == *work
                    && self.record.pack == *pack
                    && self.record.work_kind == f.row.entry.decl.name
        )
    }

    /// True when this act is the ONE immediate, verified `dispatch.seat.run` fill of this
    /// dispatch child's work try (its view and writes stay bound; transport entry is not an agent
    /// target power).
    pub(crate) fn is_dispatch_seat_fill(&self, f: &Flight) -> bool {
        let Some(seat_pin) = &self.record.seat else {
            return false;
        };
        let Origin::Nested {
            fills: Some(fill),
            carried: None,
            ..
        } = &f.origin
        else {
            return false;
        };
        let expected_line = PortCall::new(spawn::DISPATCH_SEAT_PORT, spawn::DISPATCH_SEAT_RUN);
        if fill.depth != 1
            || fill.line != expected_line
            || fill.by_pack != self.record.pack
            || fill.by_verb != self.record.work_kind
            || f.row.owner != seat_pin.name
            || f.row.entry.decl.fills.as_ref() != Some(&expected_line)
            || f.from_outer.work_of_try != Some(WorkId(self.record.work))
        {
            return false;
        }
        self.is_seats_own(f, seat_pin)
    }

    /// True when the act stands on the way of the seat this child was bound to, and of nobody else.
    fn is_seats_own(&self, f: &Flight, seat_pin: &Pin) -> bool {
        let expected_chain = [
            judge::pack_holder(&self.record.pack),
            judge::pack_holder(&seat_pin.name),
        ];
        matches!(
            &f.actor,
            ProvedActor::Carried { first, chain, .. }
                if *first == expected_chain[0] && chain.as_slice() == expected_chain
        )
    }

    /// True when this act is the seat of a fork reading what the fork was launched with: its own recorded context, or
    /// one of the exact versions that context names. The seat builds the child's window from it, so the powers left to
    /// the child do not decide it; its place, the live Grants and the launch ceilings are judged as for any act.
    fn is_read_of_own_start(&self, f: &Flight) -> bool {
        let (Some(seat_pin), Some(bound)) = (&self.record.seat, &self.record.spawn) else {
            return false;
        };
        matches!(
            &f.origin,
            Origin::Nested {
                fills: None,
                carried: None,
                ..
            }
        ) && f.from_outer.work_of_try == Some(WorkId(self.record.work))
            && f.row.owner == spawn::AGENTDEF_PACK
            && self.is_seats_own(f, seat_pin)
            && spawn::forks::reads_own_start(bound, &f.row.entry.decl.name, &f.input)
    }

    /// Builds the negative [`RunSight`] filter for `NarrowedView`.
    #[inline(never)]
    pub(crate) fn run_sight(&self) -> RunSight {
        let mut frozen_readers = Vec::new();
        for c in &self.record.ceilings {
            frozen_readers.extend(c.frozen_readers());
        }
        let case_sources = self.record.case_sources.as_ref().map(|cs| {
            if self.replica_complete {
                cs.clone()
            } else {
                CaseSourcesFilter {
                    sticky_excluded: cs.sticky_excluded.clone(),
                    fail_closed: true,
                }
            }
        });
        RunSight {
            places: self.record.cut.places.clone(),
            frozen_readers,
            incarnation: self.record.binding,
            case_sources,
        }
    }
}

/// Consumes an optional `RunCut` wrapper on `req.input` ONLY on the valid declared Run entry path
/// for the proved person acting for themselves (after actor proof and full-byte request binding).
/// Malformed, duplicate, trailing, or misapplied wrappers return `Err(pack.input_frame)` and are
/// never retried as legacy.
#[inline(never)]
pub(crate) fn consume_launch_cut(
    read: &ReadState,
    req: &mut CallReq,
    origin: &Origin,
    actor: &ProvedActor,
    row: &VerbRow,
) -> Result<Option<RunCut>, Refusal> {
    let is_dispatch = spawn::is_production_dispatch_spawn(read, row);
    if !RunCut::is_framed(&req.input) {
        if is_dispatch {
            spawn::record_original_spawn(req.call, &req.input, req.place, actor.holder());
        }
        return Ok(None);
    }
    let is_declared_run = is_declared_run_entry(read, origin, actor, req.for_whom, row);
    if !is_declared_run {
        return Err(Refusal::new(
            core_pack_api::words::INPUT_FRAME,
            "a run cut frame is accepted only at a declared Run entry for the proved caller itself",
        ));
    }
    let Some((cut, inner)) = RunCut::unframe(&req.input)? else {
        return Err(Refusal::new(
            core_pack_api::words::INPUT_FRAME,
            "malformed run cut frame",
        ));
    };
    super::run_proposal::validate_cut_shapes(read, &cut)?;
    req.input = inner;
    if is_dispatch {
        spawn::record_original_spawn(req.call, &req.input, req.place, actor.holder());
    }
    Ok(Some(cut))
}

/// True when the call is a direct host call by a proved person acting for themselves to a declared
/// `CarryLive::Run` entry of `row.owner`, OR a person/agent call to production `dispatch.spawn`.
pub(crate) fn is_declared_run_entry(
    read: &ReadState,
    origin: &Origin,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    row: &VerbRow,
) -> bool {
    if for_whom.is_some() {
        return false;
    }
    if spawn::is_production_dispatch_spawn(read, row) {
        return actor.holder().kind == HolderKind::Person
            && matches!(origin, Origin::Host | Origin::Nested { .. });
    }
    matches!(origin, Origin::Host)
        && matches!(actor, ProvedActor::Person(_))
        && read
            .tables
            .carries
            .get(&row.entry.decl.name)
            .is_some_and(|(owner, carry)| owner == &row.owner && carry.live == CarryLive::Run)
}

/// Re-validates launch-cut eligibility right before enqueue on the fresh pre-commit state.
pub(crate) fn validate_launch_before_enqueue(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<Pin, Refusal> {
    if !is_declared_run_entry(read, &f.origin, &f.actor, f.for_whom, &f.row) {
        return Err(run_narrowed());
    }
    if let Some(orig) = f.from_outer.original_launch_place
        && !judged.input.place.is_inside(&orig)
    {
        return Err(run_narrowed());
    }
    read.tables
        .pins
        .iter()
        .find(|p| p.name == judged.owner)
        .cloned()
        .ok_or_else(run_narrowed)
}

/// Builds the atomic `PendingLaunchCut` draft when a launch call carrying a `RunCut` is held for
/// approval.
#[inline(never)]
pub(crate) fn pending_launch_draft(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    cut: &RunCut,
) -> Result<Draft, Refusal> {
    let hold_ceiling = ceiling_cut(LaunchCeiling::freeze(
        read,
        f.actor.holder(),
        f.actor.holder(),
        Some(&judged.owner),
    ))?;
    let pending = PendingLaunchCut {
        call: f.call.0,
        request: f.request,
        verb: judged.verb.name.clone(),
        actor: f.actor.holder(),
        launch_place: f
            .from_outer
            .original_launch_place
            .unwrap_or(judged.input.place),
        cut: cut.clone(),
        hold_ceiling,
    };
    Draft::in_form(
        pending_key(f.call),
        KIND_RUN_CUT_PENDING,
        judged.input.place,
        &pending,
    )
    .map_err(|_| run_narrowed())
}

/// Reads and verifies a pending launch cut for a held act on resume. Returns `Ok(None)` when no
/// pending cut row exists; returns `Err` on corrupt or mismatched binding (never resumes bare).
pub(crate) fn read_pending_launch(
    view: &dyn View,
    call: CallId,
    request: Id,
    verb: &Name,
    actor: Holder,
) -> Result<Option<PendingLaunchCut>, Refusal> {
    let Some(row) = view.get(&pending_key(call)) else {
        return Ok(None);
    };
    let pending: PendingLaunchCut = row.read_in_form().map_err(|_| run_narrowed())?;
    if pending.call != call.0
        || pending.request != request
        || pending.verb != *verb
        || pending.actor != actor
    {
        return Err(run_narrowed());
    }
    Ok(Some(pending))
}

/// Deletes any pending launch cut row for `call` in the commit that closes or applies the held act.
pub(crate) fn delete_pending_launch(view: &dyn View, call: CallId) -> Batch {
    let key = pending_key(call);
    match view.get(&key) {
        Some(row) => Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key),
        None => Batch::new(),
    }
}

/// Returns the most recent existing `RunCutRecord` for `work` (if any prior start of `work` had a
/// cut), or fails closed if a corrupt record exists under `work`'s prefix.
pub(crate) fn prior_cut_for_work(
    view: &dyn View,
    work: WorkId,
) -> Result<Option<RunCutRecord>, Refusal> {
    let prefix = work.0.to_stored();
    let rows = view.scan(&TABLE_RUN_CUT, &prefix);
    let mut latest: Option<RunCutRecord> = None;
    for (_, row) in rows {
        let rec: RunCutRecord = row.read_in_form().map_err(|_| run_narrowed())?;
        if rec.work != work.0 {
            return Err(run_narrowed());
        }
        let newer = latest
            .as_ref()
            .is_none_or(|prev| rec.opening_seq >= prev.opening_seq);
        if newer {
            latest = Some(rec);
        }
    }
    Ok(latest)
}

/// Parameters for [`open_cut`] when constructing an immutable `RunCutRecord` at fresh enqueue.
pub(crate) struct OpenCutArgs<'a> {
    pub(crate) work: WorkId,
    pub(crate) opening_act: Id,
    pub(crate) opening_request: Id,
    pub(crate) pack: &'a Name,
    pub(crate) work_kind: &'a Name,
    pub(crate) launch_place: Place,
    pub(crate) starter: Holder,
    pub(crate) agent: Id,
    pub(crate) session: Option<CarrySessionId>,
    pub(crate) cut: RunCut,
    pub(crate) powers: Option<BTreeSet<Name>>,
    pub(crate) seat: Option<Pin>,
    pub(crate) run_id_override: Option<Id>,
    pub(crate) spawn: Option<spawn::SpawnBinding>,
    pub(crate) preserve_child_agent: bool,
    pub(crate) parent: Option<&'a ActiveCut>,
    pub(crate) prior: Option<&'a RunCutRecord>,
    pub(crate) hold_ceiling: Option<LaunchCeiling>,
}

fn meet_opt_sets(a: Option<&BTreeSet<Name>>, b: Option<BTreeSet<Name>>) -> Option<BTreeSet<Name>> {
    match (a, b) {
        (None, None) => None,
        (Some(sa), None) => Some(sa.clone()),
        (None, Some(sb)) => Some(sb),
        (Some(sa), Some(sb)) => Some(sa.intersection(&sb).cloned().collect()),
    }
}

/// Constructs and drafts an immutable Gate-only [`RunCutRecord`] at fresh enqueue, bound by
/// `Expected::Absent` so a live record is never overwritten.
#[inline(never)]
pub(crate) fn open_cut(read: &ReadState, args: OpenCutArgs<'_>) -> Result<Batch, Refusal> {
    let pin = read
        .tables
        .pins
        .iter()
        .find(|p| p.name == *args.pack)
        .cloned()
        .ok_or_else(run_narrowed)?;
    let mut effective_cut = args.cut;
    let mut effective_powers = args.powers;
    let mut inputs = args
        .spawn
        .as_ref()
        .map(|spawn| spawn::forks::inputs_only(read, spawn))
        .transpose()?
        .unwrap_or_default();
    let mut ceilings = Vec::new();
    let mut parent_id = None;
    let mut starter = args.starter;
    let mut agent = args.agent;

    if let Some(parent) = args.parent {
        effective_cut = parent.record.cut.meet(&effective_cut);
        effective_powers = meet_opt_sets(parent.record.powers.as_ref(), effective_powers);
        inputs = inputs.meet(&parent.record.inputs);
        ceilings.extend(parent.record.ceilings.iter().cloned());
        parent_id = Some(parent.record.run_id);
        if !args.preserve_child_agent {
            starter = parent.record.starter;
            agent = parent.record.agent;
        }
    }
    if let Some(prev) = args.prior {
        // A retry cannot rebase or shed the old cut or switch starter/agent.
        if prev.starter != starter || prev.agent != agent {
            return Err(run_narrowed());
        }
        effective_cut = prev.cut.meet(&effective_cut);
        effective_powers = meet_opt_sets(prev.powers.as_ref(), effective_powers);
        inputs = inputs.meet(&prev.inputs);
        ceilings.extend(prev.ceilings.iter().cloned());
        if parent_id.is_none() {
            parent_id = prev.parent;
        }
    }
    super::run_proposal::validate_cut_shapes(read, &effective_cut).map_err(|_| run_narrowed())?;
    if let Some(hc) = args.hold_ceiling {
        ceilings.push(hc);
    }
    let agent_holder = Holder::person(core_people::PersonId(agent));
    ceilings.push(ceiling_cut(LaunchCeiling::freeze(
        read,
        starter,
        agent_holder,
        Some(args.pack),
    ))?);

    let mut ancestor_actors = BTreeSet::new();
    if let Some(parent) = args.parent {
        collect_record_actors(&parent.record, &mut ancestor_actors);
    }
    if let Some(prev) = args.prior {
        collect_record_actors(prev, &mut ancestor_actors);
    }
    if starter.kind == HolderKind::Person {
        ancestor_actors.insert(starter.id);
    }
    ancestor_actors.insert(agent);

    let case_sources = opening_case_sources(
        read,
        &effective_cut,
        effective_powers.as_ref(),
        &ceilings,
        &ancestor_actors,
        args.parent.and_then(|p| p.record.case_sources.as_ref()),
        args.prior.and_then(|p| p.case_sources.as_ref()),
    );

    let binding = binding_id(args.work, args.opening_act);
    let run_id = args.run_id_override.unwrap_or_else(|| match args.session {
        Some(sid) => sid.0,
        None => Id::of(
            PURPOSE_AGENT_RUN,
            &[&args.work.0.to_stored(), &args.opening_act.to_stored()],
        ),
    });
    let rec = RunCutRecord {
        binding,
        work: args.work.0,
        opening_act: args.opening_act,
        run_id,
        parent: parent_id,
        agent,
        starter,
        pack: args.pack.clone(),
        pin,
        work_kind: args.work_kind.clone(),
        session: args.session,
        launch_place: args.launch_place,
        cut: effective_cut,
        powers: effective_powers,
        seat: args.seat,
        spawn: args.spawn,
        inputs,
        ceilings,
        opening_request: args.opening_request,
        opening_seq: read.snapshot.seq(),
        opened_at: read.times.authority,
        case_sources,
        ancestor_actors,
    };
    let key = record_key(args.work, args.opening_act);
    let draft = Draft::in_form(key.clone(), KIND_RUN_CUT, args.launch_place, &rec)
        .map_err(|_| run_narrowed())?;
    Ok(Batch::new().expect(key, Expected::Absent).put(draft))
}

/// Resolves and verifies the active [`ActiveCut`] for `f` in snapshot `read`.
///
/// Returns `Ok(None)` for genuinely plain acts (no cut binding and no cut record).
/// Fails closed with `Err(gate.run_narrowed)` on any missing, corrupt, mismatched, superseded,
/// ended, unpinned, or unfenced cut context.
#[inline(never)]
pub(crate) fn cut_for(read: &ReadState, f: &Flight) -> Result<Option<ActiveCut>, Refusal> {
    if spawn::is_production_dispatch_spawn(read, &f.row) {
        spawn::verify_no_spawn_rewrite(f)?;
    }
    if let Some(bound) = &f.from_outer.frozen_run_bound {
        return super::run_proposal::resolve_frozen_cut_for_flight(read, f, bound).map(Some);
    }
    match &f.origin {
        Origin::Work { pack, work } => resolve_work_cut(read, WorkId(*work), Some(pack)),
        Origin::Nested { carried, .. } => resolve_nested_cut(read, f, carried.as_ref()),
        _ => match f.from_outer.run_cut {
            Some(cut_ref) => resolve_ref(read, &cut_ref).map(Some),
            None => Ok(None),
        },
    }
}

/// Verifies a [`RunCutRef`] directly in snapshot `read` (used by runner guest calls).
pub(crate) fn verify_ref(read: &ReadState, cut_ref: &RunCutRef) -> Result<ActiveCut, Refusal> {
    resolve_ref(read, cut_ref)
}

fn resolve_nested_cut(
    read: &ReadState,
    f: &Flight,
    carried: Option<&crate::types::CarriedBy>,
) -> Result<Option<ActiveCut>, Refusal> {
    let from_outer = match f.from_outer.run_cut {
        Some(cut_ref) => Some(resolve_ref(read, &cut_ref)?),
        None => None,
    };
    let Some(carried_by) = carried else {
        return Ok(from_outer);
    };
    let work_cut = resolve_work_cut(read, WorkId(carried_by.work), None)?;
    if let Some(work_c) = &work_cut {
        let carrier_matches = match &work_c.record.seat {
            Some(seat_pin) => carried_by.bridge == seat_pin.name && carried_by.pin == *seat_pin,
            None => work_c.record.pack == carried_by.bridge && work_c.record.pin == carried_by.pin,
        };
        if !carrier_matches {
            return Err(run_narrowed());
        }
    }
    match (from_outer, work_cut) {
        (None, None) => Ok(None),
        (Some(outer), Some(work_c)) if outer.record.binding == work_c.record.binding => {
            Ok(Some(work_c))
        }
        // Mismatch or missing outer ref when carried work has a cut: fail closed.
        _ => Err(run_narrowed()),
    }
}

fn resolve_work_cut(
    read: &ReadState,
    work: WorkId,
    expected_pack: Option<&Name>,
) -> Result<Option<ActiveCut>, Refusal> {
    let view = &read.snapshot;
    let pack_work: Option<PackWorkRow> = core_run::read_pack_work(view, work);
    let run = core_run::read_work(view, work);
    let started_act = run.as_ref().map(|r| r.started_under().act);
    let has_record_row = started_act.is_some_and(|act| view.get(&record_key(work, act)).is_some());
    let bound_ref = pack_work.as_ref().and_then(|pw| pw.run_cut);

    if bound_ref.is_none() && !has_record_row {
        // Also ensure no undecodable queued row hid a binding when a cut record exists for this work.
        if pack_work.is_none() && prior_cut_for_work(view, work)?.is_some() {
            return Err(run_narrowed());
        }
        return Ok(None);
    }
    let Some(expected_binding) = bound_ref else {
        return Err(run_narrowed());
    };
    let Some(opening_act) = started_act else {
        return Err(run_narrowed());
    };
    let cut_ref = RunCutRef {
        work: work.0,
        opening_act,
        binding: expected_binding,
    };
    let active = resolve_ref(read, &cut_ref)?;
    if let Some(pack) = expected_pack
        && active.record.pack != *pack
    {
        return Err(run_narrowed());
    }
    Ok(Some(active))
}

fn resolve_ref(read: &ReadState, cut_ref: &RunCutRef) -> Result<ActiveCut, Refusal> {
    let view = &read.snapshot;
    let work = WorkId(cut_ref.work);
    let expected = binding_id(work, cut_ref.opening_act);
    if cut_ref.binding != expected {
        return Err(run_narrowed());
    }
    let Some(row) = view.get(&record_key(work, cut_ref.opening_act)) else {
        return Err(run_narrowed());
    };
    let rec: RunCutRecord = row.read_in_form().map_err(|_| run_narrowed())?;
    if rec.binding != expected || rec.work != cut_ref.work || rec.opening_act != cut_ref.opening_act
    {
        return Err(run_narrowed());
    }
    let Some(pw) = core_run::read_pack_work(view, work) else {
        return Err(run_narrowed());
    };
    if pw.run_cut != Some(expected) || pw.pack != rec.pack || pw.kind != rec.work_kind {
        return Err(run_narrowed());
    }
    let Some(work_row) = core_run::read_work(view, work) else {
        return Err(run_narrowed());
    };
    let finished = matches!(
        work_row.outcome(),
        Some(core_run::WorkOutcome::Done | core_run::WorkOutcome::Cancelled)
    );
    if finished || work_row.started_under().act != rec.opening_act {
        return Err(run_narrowed());
    }
    // Compare live try and executor fence before use.
    let Some(open_try) = core_run::open_try_of(view, work) else {
        return Err(run_narrowed());
    };
    let Some(executor) = work_row.executor() else {
        return Err(run_narrowed());
    };
    if open_try.state() != TryState::Running
        || open_try.work() != work
        || open_try.fence() != executor.fence
    {
        return Err(run_narrowed());
    }
    verify_cut_pins_and_session(read, work, &rec)?;
    if rec.ceilings.is_empty() {
        return Err(run_narrowed());
    }
    Ok(active_cut(read, rec))
}

/// Builds an [`ActiveCut`] with fresh replica completeness evaluated on `read`.
pub(crate) fn active_cut(read: &ReadState, rec: RunCutRecord) -> ActiveCut {
    let replica_complete = if rec.case_sources.is_some() {
        case_sources::replica_is_complete(read)
    } else {
        true
    };
    ActiveCut {
        record: Arc::new(rec),
        replica_complete,
    }
}

/// Reads and verifies the immutable [`RunCutRecord`] identified by `cut_ref` from `view`.
pub(crate) fn read_verified_record(view: &dyn View, cut_ref: &RunCutRef) -> Option<RunCutRecord> {
    let work = WorkId(cut_ref.work);
    let expected = binding_id(work, cut_ref.opening_act);
    if cut_ref.binding != expected {
        return None;
    }
    let row = view.get(&record_key(work, cut_ref.opening_act))?;
    let rec: RunCutRecord = row.read_in_form().ok()?;
    if rec.binding != expected || rec.work != cut_ref.work || rec.opening_act != cut_ref.opening_act
    {
        return None;
    }
    Some(rec)
}

fn verify_cut_pins_and_session(
    read: &ReadState,
    work: WorkId,
    rec: &RunCutRecord,
) -> Result<(), Refusal> {
    if !read.tables.pins.contains(&rec.pin) {
        return Err(run_narrowed());
    }
    if let Some(seat_pin) = &rec.seat
        && !read.tables.pins.contains(seat_pin)
    {
        return Err(run_narrowed());
    }
    if let Some(sid) = rec.session {
        let session = carry::live_session(read, work).map_err(|_| run_narrowed())?;
        let expected_caller = Holder::person(core_people::PersonId(rec.agent));
        let matches = session.id == sid
            && session.work == rec.work
            && session.opened_by == rec.opening_act
            && session.bridge == rec.pack
            && session.pin == rec.pin
            && session.caller == expected_caller
            && session.seat == rec.seat
            && session.place == rec.launch_place;
        if !matches {
            return Err(run_narrowed());
        }
    }
    Ok(())
}

/// Step 1 of meeting the cut for one act (`judge_flight`): checks the explicit `RunCut` (exact
/// verbs, definition powers, and union of places via `Place::is_inside`, rejecting vault-level
/// acts under an `At`-only cut) BEFORE ordinary Grant power judgement and BEFORE any hook, ask,
/// reserve, or effect.
#[inline(never)]
pub(crate) fn admit_cut(
    active: &ActiveCut,
    f: &Flight,
    input: &InputRead,
    firing: Option<&judge::FiringPower>,
) -> Result<(), Refusal> {
    if active.is_carrier_work_try(f) || active.is_dispatch_seat_fill(f) {
        return Ok(());
    }
    let verb = &f.row.entry.decl.name;
    let own_start = active.is_read_of_own_start(f);
    if !own_start && !active.record.cut.allows_verb(verb) {
        return Err(run_narrowed());
    }
    if let Some(allowed_powers) = active.record.powers.as_ref().filter(|_| !own_start) {
        let required = match (&f.origin, firing) {
            (
                Origin::Nested {
                    fills: Some(fill), ..
                },
                None,
            ) => &fill.on_the_way.power,
            (_, Some(fp)) => &fp.power,
            (_, None) => &f.row.entry.decl.power,
        };
        if !allowed_powers.contains(required) {
            return Err(run_narrowed());
        }
    }
    let reach = firing.map_or(core_grant::Reach::At(input.place), |fp| fp.reach.clone());
    admit_cut_reach(&active.record.cut, &reach)?;
    if let Origin::Nested {
        fills: Some(fill), ..
    } = &f.origin
    {
        admit_cut_reach(&active.record.cut, &fill.on_the_way.reach)?;
    }
    super::run_proposal::admit_cut_proposals(active, f, input)?;
    Ok(())
}

fn admit_cut_reach(cut: &RunCut, reach: &core_grant::Reach) -> Result<(), Refusal> {
    let Some(allowed) = &cut.places else {
        return Ok(());
    };
    match reach {
        // No vault-level act through an `At`-only cut.
        core_grant::Reach::Vault => Err(run_narrowed()),
        core_grant::Reach::At(place) => {
            if allowed.iter().any(|outer| place.is_inside(outer)) {
                Ok(())
            } else {
                Err(run_narrowed())
            }
        }
    }
}

/// Step 2 of meeting the cut (`judge_flight`, AFTER ordinary live power/money verdict succeeded):
/// verifies coverage under EVERY frozen launch-time ceiling layer (including starter and all
/// ancestor layers when targeting a different agent).
#[inline(never)]
pub(crate) fn admit_cut_after_power(
    read: &ReadState,
    active: &ActiveCut,
    f: &Flight,
    judged: &Judged,
) -> Result<(), Refusal> {
    if active.is_carrier_work_try(f) {
        return Ok(());
    }
    if active.is_dispatch_seat_fill(f) {
        return check_seat_fill_pins(read, active);
    }
    if (judged.verb.name == case_sources::VERB_FORK || judged.verb.name == case_sources::VERB_WEAVE)
        && active.record.case_sources.is_none()
    {
        return Err(run_narrowed());
    }
    for c in &active.record.ceilings {
        admit_ceiling_layer(read, c, f, judged, &judged.power.allowed)?;
    }
    Ok(())
}

/// Step 3 of meeting the cut (`judge_flight`, AFTER live Check-in wait decision): rejects writes
/// that went without asking solely because of post-launch wider mode/guard settings.
pub(crate) fn admit_cut_wait(
    active: &ActiveCut,
    f: &Flight,
    facts: &judge::WaitFacts,
    judged: &Judged,
) -> Result<(), Refusal> {
    if active.is_carrier_work_try(f) || active.is_dispatch_seat_fill(f) {
        return Ok(());
    }
    for c in &active.record.ceilings {
        ceiling_cut(c.admit_wait(facts, &judged.power, &judged.wait))?;
    }
    Ok(())
}

/// Checks every data write in `batch` against the cut's allowed places, including both new draft
/// places AND existing old rows' places on overwrite or delete.
pub(crate) fn check_write_places(
    seen: &dyn View,
    active: &ActiveCut,
    batch: &Batch,
) -> Result<(), Refusal> {
    if active.record.cut.places.is_none() {
        return Ok(());
    }
    for want in &batch.wants {
        match want {
            Want::Put(draft) => {
                if !active.record.cut.allows_place(&draft.place) {
                    return Err(run_narrowed());
                }
                if let Some(old) = seen.get(&draft.key)
                    && !active.record.cut.allows_place(&old.place)
                {
                    return Err(run_narrowed());
                }
            }
            Want::Delete(key) => {
                if let Some(old) = seen.get(key)
                    && !active.record.cut.allows_place(&old.place)
                {
                    return Err(run_narrowed());
                }
                if let Some(about) = core_memory::keys::row_of_side_key(key)
                    && let Some(old_about) = seen.get(&about)
                    && !active.record.cut.allows_place(&old_about.place)
                {
                    return Err(run_narrowed());
                }
            }
            Want::Owe { .. } => {}
        }
    }
    for used in &batch.uses {
        if let Some(old) = seen.get(&used.key)
            && !active.record.cut.allows_place(&old.place)
        {
            return Err(run_narrowed());
        }
    }
    Ok(())
}

/// Resolves the active cut for `f` on `read` and checks all body writes against its place cut.
#[inline(never)]
pub(crate) fn check_body_writes(
    read: &ReadState,
    f: &Flight,
    batch: &Batch,
) -> Result<Option<ActiveCut>, Refusal> {
    if spawn::is_blind_submitted(f.call) && !batch.is_empty() {
        spawn::clear_flight(f.call);
        return Err(Refusal::new(
            carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill writes no rows",
        ));
    }
    let active = cut_for(read, f)?;
    if let Some(a) = &active {
        if a.is_dispatch_seat_fill(f) && !batch.is_empty() {
            spawn::clear_flight(f.call);
            return Err(Refusal::new(
                carry::words::CARRY_ANSWER_NOT_KEPT,
                "a bound seat fill writes no rows",
            ));
        }
        check_write_places(&read.snapshot, a, batch)?;
    }
    Ok(active)
}

/// Resolves the active cut on fresh pre-commit `read` and enforces full pre-commit cut admission.
#[inline(never)]
pub(crate) fn check_pre_commit_cut(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    allowed: &core_grant::Allowed,
    batch: &Batch,
    output: &[u8],
    owner_access_used: Option<OwnerAccess>,
) -> Result<Option<ActiveCut>, Refusal> {
    if spawn::is_blind_submitted(f.call) && !batch.is_empty() {
        spawn::clear_flight(f.call);
        return Err(Refusal::new(
            carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill writes no rows",
        ));
    }
    if spawn::is_production_dispatch_spawn_judged(read, judged) {
        spawn::check_spawn_batch(f, judged, batch, output)?;
    }
    let active = cut_for(read, f)?;
    if let Some(a) = &active {
        admit_cut_pre_commit(read, a, f, judged, allowed, batch, owner_access_used)?;
    }
    Ok(active)
}

/// Deletes any pending launch cut row for `f.call` when `f` is resuming from a hold or wait.
pub(crate) fn delete_pending_if_resumed(view: &dyn View, f: &Flight) -> Batch {
    if f.resumed.is_some() || f.waited.is_some() {
        delete_pending_launch(view, f.call)
    } else {
        Batch::new()
    }
}

/// Fresh pre-commit recheck (`call::write`, on fresh pre-commit `read`): re-verifies explicit cut,
/// all frozen ceiling layers against the freshly re-judged `allowed`, `owner_access_used`, and
/// actual touched write places on the fresh snapshot.
pub(crate) fn admit_cut_pre_commit(
    read: &ReadState,
    active: &ActiveCut,
    f: &Flight,
    judged: &Judged,
    allowed: &core_grant::Allowed,
    batch: &Batch,
    owner_access_used: Option<OwnerAccess>,
) -> Result<(), Refusal> {
    check_write_places(&read.snapshot, active, batch)?;
    let firing = judge::firing_power(read, &f.origin, &judged.verb, &judged.input.place);
    admit_cut(active, f, &judged.input, firing.as_ref())?;
    super::run_proposal::check_pre_commit_subject(read, active, f, judged)?;
    if active.is_carrier_work_try(f) {
        return Ok(());
    }
    if active.is_dispatch_seat_fill(f) {
        if !batch.is_empty() {
            spawn::clear_flight(f.call);
            return Err(Refusal::new(
                carry::words::CARRY_ANSWER_NOT_KEPT,
                "a bound seat fill writes no rows",
            ));
        }
        return check_seat_fill_pins(read, active);
    }
    if (judged.verb.name == case_sources::VERB_FORK || judged.verb.name == case_sources::VERB_WEAVE)
        && active.record.case_sources.is_none()
    {
        return Err(run_narrowed());
    }
    for c in &active.record.ceilings {
        admit_ceiling_layer(read, c, f, judged, allowed)?;
        ceiling_cut(c.admit_owner_open(&judged.verb.name, owner_access_used))?;
    }
    Ok(())
}

fn check_seat_fill_pins(read: &ReadState, active: &ActiveCut) -> Result<(), Refusal> {
    let seat_name = active.record.seat.as_ref().map(|p| &p.name);
    for c in &active.record.ceilings {
        check_pinned_pack(read, c, &active.record.pack)?;
        if let Some(seat) = seat_name {
            check_pinned_pack(read, c, seat)?;
        }
    }
    Ok(())
}

fn check_pinned_pack(read: &ReadState, c: &LaunchCeiling, pack: &Name) -> Result<(), Refusal> {
    if *pack == core_pack::CORE {
        return Ok(());
    }
    let Some(frozen) = c.pins.get(pack) else {
        return Err(run_narrowed());
    };
    let live = read.tables.pins.iter().find(|p| p.name == *pack);
    if live != Some(frozen) {
        return Err(run_narrowed());
    }
    Ok(())
}

fn layer_holds_all_persons(c: &LaunchCeiling, origin: &Origin, power: &judge::Power) -> bool {
    let check_list = |asked: &[Holder]| {
        asked
            .iter()
            .filter(|h| h.kind == HolderKind::Person)
            .all(|h| c.holders.iter().any(|hc| hc.holder == *h))
    };
    if !check_list(&power.asked) {
        return false;
    }
    if let Origin::Nested {
        fills: Some(fill), ..
    } = origin
    {
        let way = power.on_the_way.as_ref().unwrap_or(&fill.on_the_way);
        if !check_list(&way.asked) {
            return false;
        }
    }
    true
}

fn admit_ceiling_layer(
    read: &ReadState,
    c: &LaunchCeiling,
    f: &Flight,
    judged: &Judged,
    allowed: &core_grant::Allowed,
) -> Result<(), Refusal> {
    if layer_holds_all_persons(c, &f.origin, &judged.power) {
        ceiling_cut(c.admit_act(
            read,
            &judged.owner,
            &judged.verb,
            &f.origin,
            &judged.power,
            allowed,
            &judged.money,
        ))?;
        check_extra_layer_holders(
            read,
            c,
            &f.origin,
            &judged.power,
            &judged.money,
            &judged.verb,
        )
    } else {
        admit_ancestor_layer(read, c, f, judged, allowed)
    }
}

fn admit_ancestor_layer(
    read: &ReadState,
    c: &LaunchCeiling,
    f: &Flight,
    judged: &Judged,
    allowed: &core_grant::Allowed,
) -> Result<(), Refusal> {
    check_pinned_pack(read, c, &judged.owner)?;
    if let Origin::Nested {
        fills: Some(fill), ..
    } = &f.origin
    {
        check_pinned_pack(read, c, &fill.by_pack)?;
    }
    if judged.verb.is_write()
        && c.agent_reach == AgentReach::Proposes
        && judged.power.agent == core_machine::AgentReach::Acts
    {
        return Err(run_narrowed());
    }
    let require_non_proposal = judged.verb.is_write() && !judged.power.is_proposal_grant();
    let (check_power, check_reach) = match &f.origin {
        Origin::Nested {
            fills: Some(fill), ..
        } => {
            let way = judged.power.on_the_way.as_ref().unwrap_or(&fill.on_the_way);
            (&way.power, &way.reach)
        }
        _ => (&judged.power.power, &judged.power.reach),
    };
    for hc in &c.holders {
        check_frozen_and_live(
            read,
            c,
            &hc.holder,
            &hc.cells,
            check_power,
            check_reach,
            &judged.power,
            &judged.money,
            require_non_proposal,
        )?;
    }
    check_ancestor_non_persons(
        read,
        c,
        &f.origin,
        &judged.power,
        allowed,
        &judged.money,
        require_non_proposal,
    )
}

fn check_ancestor_non_persons(
    read: &ReadState,
    c: &LaunchCeiling,
    origin: &Origin,
    power: &judge::Power,
    allowed: &core_grant::Allowed,
    money: &judge::Money,
    require_non_proposal: bool,
) -> Result<(), Refusal> {
    let is_itself = |h: &Holder| {
        allowed
            .under
            .iter()
            .any(|u| u.holder == *h && matches!(u.basis, core_grant::Basis::Itself))
    };
    for h in power.asked.iter().filter(|h| h.kind != HolderKind::Person) {
        if is_itself(h) {
            continue;
        }
        let cells = non_person_cells(c, h).ok_or_else(run_narrowed)?;
        check_frozen_and_live(
            read,
            c,
            h,
            cells,
            &power.power,
            &power.reach,
            power,
            money,
            require_non_proposal,
        )?;
    }
    if let Origin::Nested {
        fills: Some(fill), ..
    } = origin
    {
        let way = power.on_the_way.as_ref().unwrap_or(&fill.on_the_way);
        for h in way.asked.iter().filter(|h| h.kind != HolderKind::Person) {
            if is_itself(h) {
                continue;
            }
            let cells = non_person_cells(c, h).ok_or_else(run_narrowed)?;
            check_frozen_and_live(
                read,
                c,
                h,
                cells,
                &way.power,
                &way.reach,
                power,
                money,
                require_non_proposal,
            )?;
        }
    }
    Ok(())
}

fn non_person_cells<'a>(c: &'a LaunchCeiling, holder: &Holder) -> Option<&'a [PowerCell]> {
    if let Some((_, cells)) = c
        .pack_cells
        .iter()
        .find(|(pname, _)| core_decls::grant::pack_holder(pname) == *holder)
    {
        return Some(cells.as_slice());
    }
    if *holder == Holder::machine(c.machine) {
        return Some(c.machine_cells.as_slice());
    }
    None
}

fn check_extra_layer_holders(
    read: &ReadState,
    c: &LaunchCeiling,
    origin: &Origin,
    power: &judge::Power,
    money: &judge::Money,
    verb: &core_pack_api::VerbDecl,
) -> Result<(), Refusal> {
    let (asked, check_power, check_reach) = match origin {
        Origin::Nested {
            fills: Some(fill), ..
        } => {
            let way = power.on_the_way.as_ref().unwrap_or(&fill.on_the_way);
            (&way.asked, &way.power, &way.reach)
        }
        _ => (&power.asked, &power.power, &power.reach),
    };
    if !asked.iter().any(|h| h.kind == HolderKind::Person) {
        return Ok(());
    }
    let require_non_proposal = verb.is_write() && !power.is_proposal_grant();
    for hc in &c.holders {
        if asked.contains(&hc.holder) {
            continue;
        }
        check_frozen_and_live(
            read,
            c,
            &hc.holder,
            &hc.cells,
            check_power,
            check_reach,
            power,
            money,
            require_non_proposal,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_frozen_and_live(
    read: &ReadState,
    c: &LaunchCeiling,
    holder: &Holder,
    cells: &[PowerCell],
    check_power: &Name,
    check_reach: &Reach,
    power: &judge::Power,
    money: &judge::Money,
    require_non_proposal: bool,
) -> Result<(), Refusal> {
    let live_table = core_grant::RoleTable::read(&power.role_table);
    let pause_live = pause_value_at(read, &power.chain);
    for cell in cells {
        if (require_non_proposal && cell.is_proposal)
            || !power_cell_covers(cell, check_power, check_reach, &c.project_ancestors)
            || !line_maxima_ok(cell, money)
        {
            continue;
        }
        let gid = core_grant::GrantId(cell.base_grant);
        let live_ok = core_grant::judge::judge_under(
            gid,
            holder,
            check_power,
            check_reach,
            &read.folded.grant,
            live_table.as_ref(),
            &read.folded.people,
            &power.chain,
            read.times.authority,
        )
        .is_yes();
        if !live_ok {
            continue;
        }
        if let Some((g, _)) = read.folded.grant.grant(&gid)
            && core_grant::access::paused(
                g,
                core_grant::access::last_use_of(&read.snapshot, &gid),
                &pause_live,
                &read.folded.people,
                read.times.recording,
            )
            .is_err()
        {
            continue;
        }
        return Ok(());
    }
    Err(run_narrowed())
}

fn pause_value_at(read: &ReadState, chain: &core_scope::ParentChain) -> core_decls::setting::Value {
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    if read.tables.keys.get(&key).is_none() {
        return core_decls::setting::Value::Absent;
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    core_setting::value_in_force(&read.snapshot, &read.tables.keys, &key, &at)
        .map_or(core_decls::setting::Value::Absent, |v| v.value)
}

fn line_maxima_ok(cell: &PowerCell, money: &judge::Money) -> bool {
    if let judge::Money::Hold { line, amount, .. } = money
        && let Some(max) = cell.line_maxima.get(&line.line.0)
        && amount > max
    {
        return false;
    }
    true
}

fn power_cell_covers(
    cell: &PowerCell,
    power: &Name,
    target: &Reach,
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
) -> bool {
    let has_power = cell.is_owner
        || cell.powers.contains(power)
        || cell.role_added_at.iter().any(|(at, added)| {
            added.contains(power) && reach_covers_at(&Reach::At(*at), target, project_ancestors)
        });
    if !has_power {
        return false;
    }
    if !cell
        .reaches
        .iter()
        .all(|r| reach_covers_at(r, target, project_ancestors))
    {
        return false;
    }
    if cell.narrowings.iter().any(|(at, removed)| {
        removed.contains(power) && reach_covers_at(at, target, project_ancestors)
    }) {
        return false;
    }
    if cell.role_removed_at.iter().any(|(at, removed)| {
        removed.contains(power) && reach_covers_at(&Reach::At(*at), target, project_ancestors)
    }) {
        return false;
    }
    true
}

fn reach_covers_at(
    outer: &Reach,
    target: &Reach,
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
) -> bool {
    match (outer, target) {
        (Reach::Vault, _) => true,
        (Reach::At(_), Reach::Vault) => false,
        (Reach::At(outer_place), Reach::At(target_place)) => {
            if target_place.is_inside(outer_place) {
                return true;
            }
            if let Axis::One(proj) = target_place.project
                && let Some(ancestors) = project_ancestors.get(&proj)
            {
                return ancestors.iter().any(|a| a.is_inside(outer_place));
            }
            false
        }
    }
}

/// Applies the negative [`RunSight`] filter to a [`NarrowedView`] when an active cut is present;
/// returns `view` unchanged on plain paths.
#[inline(never)]
pub(crate) fn apply_sight(view: NarrowedView, active: Option<&ActiveCut>) -> NarrowedView {
    match active {
        Some(active) => view
            .with_run_sight(active.run_sight())
            .with_inputs_only(active.record.inputs.clone()),
        None => view,
    }
}

/// Computes `CoreCalls::agent_run` from Gate-only context:
/// - For a cut run (carrier try, forwarded act, nested/fill act, descendant work): returns
///   `Some(active.agent_run())`.
/// - For a plain run started via a declared `CarryLive::Run` entry (no cut, no parent): returns
///   `Some(AgentRun { id: session.id.0, agent: session.caller.id, parent: None })` after verifying
///   the live carry session.
/// - For direct calls, lookalike work enqueued by a non-entry verb, and unrelated work: `None`.
#[inline(never)]
pub(crate) fn agent_run_of(
    read: &ReadState,
    f: &Flight,
    active: Option<&ActiveCut>,
) -> Option<AgentRun> {
    if let Some(active) = active {
        return Some(active.agent_run());
    }
    let work = match &f.origin {
        Origin::Work { work, .. } => Some(WorkId(*work)),
        Origin::Nested {
            carried: Some(c), ..
        } => Some(WorkId(c.work)),
        Origin::Nested { .. } => f.from_outer.plain_carry_work,
        _ => None,
    }?;
    let session = carry::live_session(read, work).ok()?;
    Some(AgentRun {
        id: session.id.0,
        agent: session.caller.id,
        parent: None,
    })
}

/// The plain carry work id to hand down to nested acts when no cut is active (so `agent_run` is
/// still observed accurately inside nested/fill acts of a plain Run carry session).
#[inline(never)]
pub(crate) fn plain_carry_work_of(read: &ReadState, f: &Flight) -> Option<WorkId> {
    let work = match &f.origin {
        Origin::Work { work, .. } => Some(WorkId(*work)),
        Origin::Nested {
            carried: Some(c), ..
        } => Some(WorkId(c.work)),
        Origin::Nested { .. } => f.from_outer.plain_carry_work,
        _ => None,
    }?;
    carry::live_session(read, work).ok().map(|_| work)
}

fn collect_record_actors(rec: &RunCutRecord, into: &mut BTreeSet<Id>) {
    into.extend(rec.ancestor_actors.iter().copied());
    into.insert(rec.agent);
    if rec.starter.kind == HolderKind::Person {
        into.insert(rec.starter.id);
    }
    for c in &rec.ceilings {
        for hc in &c.holders {
            if hc.holder.kind == HolderKind::Person {
                into.insert(hc.holder.id);
            }
        }
    }
}

/// Determines at bound run opening whether the experiment writer sealed-source restriction applies
/// (from parent/prior inheritance, actual capability under definition/cut/ceilings to invoke
/// `experiment.fork` or `experiment.weave` including a permitted descendant, actual recorded
/// candidate writers, or partial-replica incompleteness when experiment state/pack is present).
fn opening_case_sources(
    read: &ReadState,
    effective_cut: &RunCut,
    effective_powers: Option<&BTreeSet<Name>>,
    ceilings: &[LaunchCeiling],
    ancestor_actors: &BTreeSet<Id>,
    parent_cs: Option<&CaseSourcesFilter>,
    prior_cs: Option<&CaseSourcesFilter>,
) -> Option<CaseSourcesFilter> {
    let inherited = parent_cs.is_some() || prior_cs.is_some();
    let experiment_pinned = !ceilings.is_empty()
        && ceilings
            .iter()
            .all(|c| c.pins.contains_key(&case_sources::PACK_EXPERIMENT));
    let can_fork_or_weave =
        experiment_pinned && can_run_fork_or_weave(read, effective_cut, effective_powers, ceilings);
    let cand_scan = case_sources::scan_candidate_writers(&read.snapshot);
    let recorded_writer = cand_scan.incomplete
        || ancestor_actors
            .iter()
            .any(|a| cand_scan.writers.contains(a));
    let has_experiment_state = experiment_pinned
        || inherited
        || recorded_writer
        || !cand_scan.writers.is_empty()
        || !read
            .snapshot
            .scan(&case_sources::TABLE_CASES, b"")
            .is_empty()
        || !read
            .snapshot
            .scan(&case_sources::TABLE_CASE, b"")
            .is_empty();
    let replica_complete = if has_experiment_state {
        case_sources::replica_is_complete(read)
    } else {
        true
    };
    let partial_experiment_replica = has_experiment_state && !replica_complete;

    if !inherited && !can_fork_or_weave && !recorded_writer && !partial_experiment_replica {
        return None;
    }

    let initial_scan = case_sources::scan_snapshot(&read.snapshot);
    let mut sticky_excluded = BTreeSet::new();
    if let Some(p) = parent_cs {
        sticky_excluded.extend(p.sticky_excluded.iter().cloned());
    }
    if let Some(p) = prior_cs {
        sticky_excluded.extend(p.sticky_excluded.iter().cloned());
    }
    sticky_excluded.extend(initial_scan.excluded);
    let fail_closed = parent_cs.is_some_and(|p| p.fail_closed)
        || prior_cs.is_some_and(|p| p.fail_closed)
        || cand_scan.incomplete
        || initial_scan.incomplete
        || !replica_complete;

    Some(CaseSourcesFilter {
        sticky_excluded,
        fail_closed,
    })
}

fn can_run_fork_or_weave(
    read: &ReadState,
    cut: &RunCut,
    powers: Option<&BTreeSet<Name>>,
    ceilings: &[LaunchCeiling],
) -> bool {
    if cut.places.as_ref().is_some_and(BTreeSet::is_empty) {
        return false;
    }
    for verb in [case_sources::VERB_FORK, case_sources::VERB_WEAVE] {
        if !cut.allows_verb(&verb) {
            continue;
        }
        let power = read
            .tables
            .verbs
            .get(&verb)
            .map_or_else(|| verb.clone(), |entry| entry.decl.power.clone());
        if powers.is_some_and(|allowed| !allowed.contains(&power)) {
            continue;
        }
        let every_layer_admits = ceilings.iter().all(|c| {
            !c.holders.is_empty()
                && c.holders
                    .iter()
                    .all(|hc| holder_can_reach_power(c, hc, &power, cut.places.as_ref()))
        });
        if every_layer_admits {
            return true;
        }
    }
    false
}

fn holder_can_reach_power(
    c: &LaunchCeiling,
    hc: &HolderCeiling,
    power: &Name,
    cut_places: Option<&BTreeSet<Place>>,
) -> bool {
    hc.cells
        .iter()
        .any(|cell| power_cell_may_reach(cell, power, cut_places, &c.project_ancestors))
}

fn power_cell_may_reach(
    cell: &PowerCell,
    power: &Name,
    cut_places: Option<&BTreeSet<Place>>,
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
) -> bool {
    let direct_power = cell.is_owner || cell.powers.contains(power);
    let role_places: Vec<Place> = cell
        .role_added_at
        .iter()
        .filter(|(_, added)| added.contains(power))
        .map(|(at, _)| *at)
        .collect();
    if !direct_power && role_places.is_empty() {
        return false;
    }
    if cell
        .narrowings
        .iter()
        .any(|(at, removed)| matches!(at, Reach::Vault) && removed.contains(power))
    {
        return false;
    }
    if cell.narrowings.iter().any(|(at, removed)| {
        removed.contains(power)
            && cell
                .reaches
                .iter()
                .any(|r| reach_covers_at(at, r, project_ancestors))
    }) {
        return false;
    }
    if cell.role_removed_at.iter().any(|(at, removed)| {
        removed.contains(power)
            && cell
                .reaches
                .iter()
                .any(|r| reach_covers_at(&Reach::At(*at), r, project_ancestors))
    }) {
        return false;
    }
    match cut_places {
        None => true,
        Some(allowed) => allowed.iter().any(|outer| {
            let outer_narrowed = cell.narrowings.iter().any(|(at, removed)| {
                removed.contains(power)
                    && reach_covers_at(at, &Reach::At(*outer), project_ancestors)
            }) || cell.role_removed_at.iter().any(|(at, removed)| {
                removed.contains(power)
                    && reach_covers_at(&Reach::At(*at), &Reach::At(*outer), project_ancestors)
            });
            if outer_narrowed {
                return false;
            }
            let reaches_overlap = cell
                .reaches
                .iter()
                .all(|r| reach_overlaps_place(r, outer, project_ancestors));
            if !reaches_overlap {
                return false;
            }
            direct_power
                || role_places
                    .iter()
                    .any(|rp| reach_overlaps_place(&Reach::At(*rp), outer, project_ancestors))
        }),
    }
}

fn reach_overlaps_place(
    reach: &Reach,
    target: &Place,
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
) -> bool {
    match reach {
        Reach::Vault => true,
        Reach::At(r) => {
            if r.stricter(target).is_some() {
                return true;
            }
            if let Axis::One(proj) = target.project
                && let Some(ancestors) = project_ancestors.get(&proj)
                && ancestors.iter().any(|a| a.stricter(r).is_some())
            {
                return true;
            }
            if let Axis::One(proj) = r.project
                && let Some(ancestors) = project_ancestors.get(&proj)
                && ancestors.iter().any(|a| a.stricter(target).is_some())
            {
                return true;
            }
            project_ancestors.iter().any(|(&proj, ancestors)| {
                let target_covers = target.project == Axis::Whole
                    || target.project == Axis::One(proj)
                    || ancestors.iter().any(|a| a.is_inside(target));
                let r_covers = r.project == Axis::Whole
                    || r.project == Axis::One(proj)
                    || ancestors.iter().any(|a| a.is_inside(r));
                target_covers
                    && r_covers
                    && Place {
                        project: Axis::Whole,
                        ..*r
                    }
                    .stricter(&Place {
                        project: Axis::Whole,
                        ..*target
                    })
                    .is_some()
            })
        }
    }
}
