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
use core_decls::grant::{Holder, HolderKind};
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
    static ACTIVE_CALL_CONTRIBUTORS: RefCell<Vec<ContributorLedger>> =
        const { RefCell::new(Vec::new()) };
}

/// RAII scope pushing one executing `GateCalls`'s accumulated [`ContributorLedger`] onto the active
/// call stack so nested calls and `open_cut` inherit turn, context, and tool authors automatically.
pub(crate) struct ContributorCallScope {
    depth: usize,
}

impl ContributorCallScope {
    pub(crate) fn enter(initial: ContributorLedger) -> Self {
        ACTIVE_CALL_CONTRIBUTORS.with_borrow_mut(|stack| {
            stack.push(initial);
            Self { depth: stack.len() }
        })
    }
}

impl Drop for ContributorCallScope {
    fn drop(&mut self) {
        ACTIVE_CALL_CONTRIBUTORS.with_borrow_mut(|stack| {
            stack.truncate(self.depth.saturating_sub(1));
        });
    }
}

/// Records an admissible contributor onto the innermost active call scope (if any).
pub(crate) fn record_active_contributor(
    person: Id,
    kind: core_checkin::ContributorKind,
    source: Option<Id>,
    admissible: bool,
) {
    ACTIVE_CALL_CONTRIBUTORS.with_borrow_mut(|stack| {
        if let Some(top) = stack.last_mut() {
            top.record_admissible(person, kind, source, admissible);
        }
    });
}

/// Merges `ledger` into the innermost active call scope (if any).
pub(crate) fn merge_into_active_contributors(ledger: &ContributorLedger) {
    ACTIVE_CALL_CONTRIBUTORS.with_borrow_mut(|stack| {
        if let Some(top) = stack.last_mut() {
            top.merge_from(ledger);
        }
    });
}

/// Snapshot of accumulated contributors across the innermost active call scope.
pub(crate) fn active_contributors_snapshot() -> ContributorLedger {
    ACTIVE_CALL_CONTRIBUTORS.with_borrow(|stack| stack.last().cloned().unwrap_or_default())
}

fn is_internal_engine_table(table: &Name) -> bool {
    const INTERNAL_PREFIXES: &[&str] = &[
        "gate", "setting", "grant", "people", "scope", "pack", "checkin", "schedule", "run",
        "machine", "replica", "line", "secret", "vault", "project",
    ];
    core_rows::store::core_only_table(table).is_some()
        || INTERNAL_PREFIXES
            .iter()
            .any(|p| table.is_under(&Name::new(p)))
}

/// Collects admissible turn, context, and tool authors from served rows into `ledger`.
pub(crate) fn collect_row_contributors(
    read: &ReadState,
    rows: &[(RowKey, Id)],
    ledger: &mut ContributorLedger,
) {
    for (key, version) in rows {
        if is_internal_engine_table(&key.table) {
            continue;
        }
        let Some(row) = read.snapshot.get(key) else {
            continue;
        };
        let author = core_rows::memory::writer_held(key, &row)
            .map(|w| w.id)
            .unwrap_or(row.stamp.who);
        let admissible = read.folded.people.is_in(&core_people::PersonId(author));
        let kind = if core_rows::conversation::KEPT_TABLES.contains(&key.table) {
            core_checkin::ContributorKind::TurnAuthor
        } else if core_memory::shapes::is_content_table(&key.table) {
            core_checkin::ContributorKind::ContextAuthor
        } else {
            core_checkin::ContributorKind::ToolAuthor
        };
        ledger.record_admissible(author, kind, Some(*version), admissible);
    }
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

fn is_zero_u64(n: &u64) -> bool {
    *n == 0
}

/// One admissible contributor recorded on a run cut since the last genuinely clean checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct RunContributor {
    pub(crate) person: Id,
    pub(crate) kind: core_checkin::ContributorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source: Option<Id>,
}

/// Gate-proved checkpoint witness for rehydrating a run cut.
///
/// Only a genuinely clean checkpoint (zero carried turns, context rows, or tool outputs) may reset
/// accumulated contributors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CleanCheckpoint {
    pub(crate) checkpoint_id: Id,
    pub(crate) carried_turns: usize,
    pub(crate) carried_context: usize,
    pub(crate) carried_tool_outputs: usize,
}

impl CleanCheckpoint {
    pub(crate) const fn genuinely_clean(checkpoint_id: Id) -> Self {
        Self {
            checkpoint_id,
            carried_turns: 0,
            carried_context: 0,
            carried_tool_outputs: 0,
        }
    }

    pub(crate) const fn is_genuinely_clean(&self) -> bool {
        self.carried_turns == 0 && self.carried_context == 0 && self.carried_tool_outputs == 0
    }
}

/// Accumulated admissible contributors on a run cut since the last genuinely clean checkpoint.
///
/// Renaming a fork updates only `fork_label` and NEVER clears `contributors`.
/// Only a genuinely clean rehydrate clears `contributors` and advances `checkpoint_epoch`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ContributorLedger {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) contributors: BTreeSet<RunContributor>,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub(crate) checkpoint_epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fork_label: Option<String>,
}

impl ContributorLedger {
    pub(crate) fn is_empty(&self) -> bool {
        self.contributors.is_empty() && self.checkpoint_epoch == 0 && self.fork_label.is_none()
    }

    /// Records a contributor iff `admissible` is true.
    pub(crate) fn record_admissible(
        &mut self,
        person: Id,
        kind: core_checkin::ContributorKind,
        source: Option<Id>,
        admissible: bool,
    ) {
        if admissible {
            self.contributors.insert(RunContributor {
                person,
                kind,
                source,
            });
        }
    }

    /// Merges contributors from a parent or prior cut into this ledger without dropping any entry.
    pub(crate) fn merge_from(&mut self, other: &ContributorLedger) {
        self.contributors.extend(other.contributors.iter().cloned());
        self.checkpoint_epoch = self.checkpoint_epoch.max(other.checkpoint_epoch);
        if self.fork_label.is_none() {
            self.fork_label = other.fork_label.clone();
        }
    }

    /// Renaming a fork updates metadata only and MUST NOT clear accumulated contributors.
    pub(crate) fn rename_fork(&mut self, new_label: impl Into<String>) {
        self.fork_label = Some(new_label.into());
    }

    /// Resets contributors ONLY when `checkpoint.is_genuinely_clean()` holds.
    /// Returns `true` iff a clean reset occurred.
    pub(crate) fn rehydrate(&mut self, checkpoint: &CleanCheckpoint) -> bool {
        if !checkpoint.is_genuinely_clean() {
            return false;
        }
        self.contributors.clear();
        self.checkpoint_epoch = self.checkpoint_epoch.saturating_add(1);
        true
    }

    /// Distinct person ids currently recorded as contributors since the last clean checkpoint.
    pub(crate) fn person_ids(&self) -> BTreeSet<Id> {
        self.contributors.iter().map(|c| c.person).collect()
    }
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
    /// Admissible human, turn, context, and tool authors accumulated on this run cut since the
    /// last genuinely clean checkpoint.
    #[serde(default, skip_serializing_if = "ContributorLedger::is_empty")]
    pub(crate) contributors: ContributorLedger,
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

    /// Records an admissible contributor onto this run cut.
    pub(crate) fn record_contributor(
        &mut self,
        person: Id,
        kind: core_checkin::ContributorKind,
        source: Option<Id>,
        admissible: bool,
    ) {
        self.contributors
            .record_admissible(person, kind, source, admissible);
    }

    /// Renames a fork label without clearing accumulated contributors.
    pub(crate) fn rename_fork(&mut self, new_label: impl Into<String>) {
        self.contributors.rename_fork(new_label);
    }

    /// Resets accumulated contributors ONLY on a genuinely clean rehydrate checkpoint.
    pub(crate) fn rehydrate_if_clean(&mut self, checkpoint: &CleanCheckpoint) -> bool {
        self.contributors.rehydrate(checkpoint)
    }

    /// Propagates accumulated contributors into a nested/child `RunCutRecord`.
    pub(crate) fn propagate_contributors_to(&self, child: &mut RunCutRecord) {
        child.contributors.merge_from(&self.contributors);
    }

    /// Distinct person ids currently contributing on this run cut.
    pub(crate) fn contributor_ids(&self) -> BTreeSet<Id> {
        self.contributors.person_ids()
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
    /// Pack offering `tables::ports::MODEL_SLOT` on the `ReadState` that resolved this cut.
    pub(crate) model_slot_owner: Option<Name>,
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
            || !self.in_this_work(f)
        {
            return false;
        }
        self.is_seats_own(f, seat_pin)
    }

    /// True when `f` runs inside this cut's work try, either live (`work_of_try`) or resumed from
    /// a Gate-frozen waiting/held act of this exact non-carried work cut (e.g. an awaited outside
    /// model send inside a `MODEL_SLOT` filler).
    fn in_this_work(&self, f: &Flight) -> bool {
        f.from_outer.work_of_try == Some(WorkId(self.record.work))
            || matches!(
                f.from_outer.scope,
                Some(super::session::RunScope::Work { work, .. }) if work == self.record.work
            )
            || f.from_outer
                .frozen_run_bound
                .as_ref()
                .is_some_and(|b| b.run_cut == self.reference() && b.carried.is_none())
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
        ) && self.in_this_work(f)
            && f.row.owner == spawn::AGENTDEF_PACK
            && self.is_seats_own(f, seat_pin)
            && spawn::forks::reads_own_start(bound, &f.row.entry.decl.name, &f.input)
    }

    /// True when this act is an internal pack-chain read or model-slot call originating inside
    /// this dispatch child's verified bound seat work try (zero person holders in the actor chain
    /// or `for_whom`, not a carried forward, not after a blind forward submission, and not
    /// `is_read_of_own_start`, which keeps full `admit_ceiling_layer` admission).
    pub(crate) fn is_seat_inner_read_or_model_call(
        &self,
        f: &Flight,
        owner: &Name,
        verb: &core_pack_api::VerbDecl,
    ) -> bool {
        let Origin::Nested {
            outer,
            carried: None,
            ..
        } = &f.origin
        else {
            return false;
        };
        if !self.in_this_work(f) {
            return false;
        }
        if spawn::is_blind_submitted(f.call) || spawn::is_blind_submitted(*outer) {
            return false;
        }
        let Some(seat_pin) = &self.record.seat else {
            return false;
        };
        if f.for_whom.is_some_and(|h| h.kind == HolderKind::Person) {
            return false;
        }
        let pack_h = judge::pack_holder(&self.record.pack);
        let seat_h = judge::pack_holder(&seat_pin.name);
        let ProvedActor::Carried { first, chain, .. } = &f.actor else {
            return false;
        };
        if *first != pack_h
            || chain.len() < 2
            || chain[0] != pack_h
            || chain[1] != seat_h
            || !chain.iter().all(|h| h.kind == HolderKind::Pack)
        {
            return false;
        }
        if self.is_read_of_own_start(f) {
            return false;
        }
        if !verb.is_write() {
            return true;
        }
        let Some(slot_owner) = &self.model_slot_owner else {
            return false;
        };
        let slot = crate::tables::ports::MODEL_SLOT;
        let is_slot_fill = matches!(
            &f.origin,
            Origin::Nested {
                fills: Some(fill),
                ..
            } if fill.line.port == slot && fill.by_pack == *slot_owner
        );
        let at_slot = *owner == *slot_owner || is_slot_fill;
        if !at_slot {
            return false;
        }
        if verb
            .effects
            .contains(&core_pack_api::body::EFFECT_A_MODEL_ANSWERS)
            || is_slot_fill
        {
            return true;
        }
        *owner == *slot_owner
            && f.from_outer.by_pack.as_ref() == Some(slot_owner)
            && chain.contains(&judge::pack_holder(slot_owner))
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
    let mut contributors = ContributorLedger::default();
    if let Some(parent) = args.parent {
        collect_record_actors(&parent.record, &mut ancestor_actors);
        contributors.merge_from(&parent.record.contributors);
    }
    if let Some(prev) = args.prior {
        collect_record_actors(prev, &mut ancestor_actors);
        contributors.merge_from(&prev.contributors);
    }
    contributors.merge_from(&active_contributors_snapshot());
    if let Some(spawn) = args.spawn.as_ref() {
        if spawn.asker.kind == HolderKind::Person {
            let asker_p = core_people::PersonId(spawn.asker.id);
            let is_human =
                read.folded.people.kind(&asker_p) == Some(core_people::PersonKind::Human);
            contributors.record_admissible(
                spawn.asker.id,
                if is_human {
                    core_checkin::ContributorKind::Human
                } else {
                    core_checkin::ContributorKind::TurnAuthor
                },
                Some(args.opening_act),
                read.folded.people.is_in(&asker_p),
            );
        }
        if let Some(prompt_row) = read.snapshot.get(&spawn.prompt) {
            collect_row_contributors(
                read,
                &[(spawn.prompt.clone(), prompt_row.version())],
                &mut contributors,
            );
        }
    }
    if starter.kind == HolderKind::Person {
        ancestor_actors.insert(starter.id);
        let starter_p = core_people::PersonId(starter.id);
        let is_human = read.folded.people.kind(&starter_p) == Some(core_people::PersonKind::Human);
        contributors.record_admissible(
            starter.id,
            if is_human {
                core_checkin::ContributorKind::Human
            } else {
                core_checkin::ContributorKind::TurnAuthor
            },
            Some(args.opening_act),
            read.folded.people.is_in(&starter_p),
        );
    }
    if read.folded.people.is_in(&core_people::PersonId(agent)) {
        contributors.record_admissible(
            agent,
            core_checkin::ContributorKind::TurnAuthor,
            Some(args.opening_act),
            true,
        );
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
        contributors,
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
    let model_slot_owner = read
        .tables
        .ports
        .owner_of(&crate::tables::ports::MODEL_SLOT)
        .cloned();
    ActiveCut {
        record: Arc::new(rec),
        replica_complete,
        model_slot_owner,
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
    let skip_verb_cut = active.is_read_of_own_start(f)
        || active.is_seat_inner_read_or_model_call(f, &f.row.owner, &f.row.entry.decl);
    if !skip_verb_cut && !active.record.cut.allows_verb(verb) {
        return Err(run_narrowed());
    }
    if let Some(allowed_powers) = active.record.powers.as_ref().filter(|_| !skip_verb_cut) {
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
    if active.is_seat_inner_read_or_model_call(f, &judged.owner, &judged.verb) {
        return admit_seat_inner_ceilings(
            read,
            active,
            f,
            &judged.owner,
            &judged.verb,
            &judged.power,
            &judged.power.allowed,
            &judged.money,
        );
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

/// Checks whether an active run cut also admits an auxiliary verb power check (such as the read of
/// a pack that keeps files, for picture faces) at `place`: explicit verb/power/place cut and every
/// frozen launch ceiling layer.
pub(crate) fn allows_power_at(
    read: &ReadState,
    active: &ActiveCut,
    f: &Flight,
    judged: &Judged,
    row: &VerbRow,
    power: &judge::Power,
    place: Place,
) -> bool {
    if active.is_carrier_work_try(f) || active.is_dispatch_seat_fill(f) {
        return true;
    }
    if active.is_seat_inner_read_or_model_call(f, &row.owner, &row.entry.decl) {
        return admit_cut_reach(&active.record.cut, &Reach::At(place)).is_ok()
            && admit_seat_inner_ceilings(
                read,
                active,
                f,
                &row.owner,
                &row.entry.decl,
                power,
                &power.allowed,
                &judge::Money::None,
            )
            .is_ok();
    }
    if !active.record.cut.allows_verb(&row.entry.decl.name) {
        return false;
    }
    if let Some(allowed_powers) = &active.record.powers
        && !allowed_powers.contains(&row.entry.decl.power)
    {
        return false;
    }
    if admit_cut_reach(&active.record.cut, &Reach::At(place)).is_err() {
        return false;
    }
    let mut check = judged.clone();
    check.verb = row.entry.decl.clone();
    check.owner = row.owner.clone();
    check.input.place = place;
    check.power = power.clone();
    check.money = judge::Money::None;
    active
        .record
        .ceilings
        .iter()
        .all(|c| admit_ceiling_layer(read, c, f, &check, &power.allowed).is_ok())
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
        if a.is_dispatch_seat_fill(f)
            && !batch.is_empty()
            && !seat_fill_writes_allowed(read, f, batch)
        {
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
        admit_cut_pre_commit(read, a, f, judged, allowed, batch)?;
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

/// Declaration-driven write admission for a non-forwarded `dispatch.seat.run` fill: permits only
/// plain `Shape::Table` puts owned by `f.row.owner` with `ReaderRule::ReadersOfSources` (plus
/// core Memory lineage/holders side rows strictly belonging to those primary puts in the same
/// batch), with zero deletes, zero owed work, and zero large-bytes bindings.
fn seat_fill_writes_allowed(read: &ReadState, f: &Flight, batch: &Batch) -> bool {
    if spawn::is_blind_submitted(f.call) || !batch.uses.is_empty() {
        return false;
    }
    let mut primary_keys: BTreeSet<RowKey> = BTreeSet::new();
    let mut side_targets: Vec<RowKey> = Vec::new();
    for want in &batch.wants {
        let Want::Put(draft) = want else {
            return false;
        };
        let is_provenance_side = (draft.key.table == core_memory::shapes::TABLE_LINEAGE
            && draft.kind == core_rows::memory::KIND_LINEAGE)
            || (draft.key.table == core_rows::memory::TABLE_HOLDERS
                && draft.kind == core_rows::memory::KIND_HOLDERS);
        if is_provenance_side {
            let Some(about) = core_memory::keys::row_of_side_key(&draft.key) else {
                return false;
            };
            side_targets.push(about);
            continue;
        }
        if read.tables.kinds.owner_of(&draft.kind) != Some(&f.row.owner) {
            return false;
        }
        let Some(kind_decl) = read.tables.kinds.get(&draft.kind) else {
            return false;
        };
        if kind_decl.shape != core_rows::store::Shape::Table
            || draft.key.table != kind_decl.table
            || kind_decl.readers != core_rows::store::ReaderRule::ReadersOfSources
        {
            return false;
        }
        primary_keys.insert(draft.key.clone());
    }
    !primary_keys.is_empty()
        && side_targets
            .iter()
            .all(|about| primary_keys.contains(about))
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
) -> Result<(), Refusal> {
    if active.is_dispatch_seat_fill(f) {
        if !batch.is_empty() && !seat_fill_writes_allowed(read, f, batch) {
            spawn::clear_flight(f.call);
            return Err(Refusal::new(
                carry::words::CARRY_ANSWER_NOT_KEPT,
                "a bound seat fill writes no rows",
            ));
        }
        check_write_places(&read.snapshot, active, batch)?;
        return check_seat_fill_pins(read, active);
    }
    check_write_places(&read.snapshot, active, batch)?;
    let firing = judge::firing_power(read, &f.origin, &judged.verb, &judged.input.place);
    admit_cut(active, f, &judged.input, firing.as_ref())?;
    super::run_proposal::check_pre_commit_subject(read, active, f, judged)?;
    if active.is_carrier_work_try(f) {
        return Ok(());
    }
    if active.is_seat_inner_read_or_model_call(f, &judged.owner, &judged.verb) {
        return admit_seat_inner_ceilings(
            read,
            active,
            f,
            &judged.owner,
            &judged.verb,
            &judged.power,
            allowed,
            &judged.money,
        );
    }
    if (judged.verb.name == case_sources::VERB_FORK || judged.verb.name == case_sources::VERB_WEAVE)
        && active.record.case_sources.is_none()
    {
        return Err(run_narrowed());
    }
    for c in &active.record.ceilings {
        admit_ceiling_layer(read, c, f, judged, allowed)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn admit_seat_inner_ceilings(
    read: &ReadState,
    active: &ActiveCut,
    f: &Flight,
    owner: &Name,
    verb: &core_pack_api::VerbDecl,
    power: &judge::Power,
    allowed: &core_grant::Allowed,
    money: &judge::Money,
) -> Result<(), Refusal> {
    check_seat_inner_pins(read, active, f, owner)?;
    let require_non_proposal = verb.is_write() && !power.is_proposal_grant();
    for c in &active.record.ceilings {
        check_ancestor_non_persons(
            read,
            c,
            &f.origin,
            power,
            allowed,
            money,
            require_non_proposal,
        )?;
    }
    Ok(())
}

fn check_seat_inner_pins(
    read: &ReadState,
    active: &ActiveCut,
    f: &Flight,
    owner: &Name,
) -> Result<(), Refusal> {
    check_seat_fill_pins(read, active)?;
    let ProvedActor::Carried { chain, .. } = &f.actor else {
        return Err(run_narrowed());
    };
    let core_h = judge::pack_holder(&core_pack::CORE);
    for c in &active.record.ceilings {
        check_pinned_pack(read, c, owner)?;
        if let Origin::Nested {
            fills: Some(fill), ..
        } = &f.origin
        {
            check_pinned_pack(read, c, &fill.by_pack)?;
        }
        for holder in chain {
            if *holder == core_h {
                continue;
            }
            let Some(pack_name) = c
                .pins
                .keys()
                .find(|name| judge::pack_holder(name) == *holder)
            else {
                return Err(run_narrowed());
            };
            check_pinned_pack(read, c, pack_name)?;
        }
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
    let (asked, check_power, check_reach) = match &f.origin {
        Origin::Nested {
            fills: Some(fill), ..
        } => {
            let way = judged.power.on_the_way.as_ref().unwrap_or(&fill.on_the_way);
            (&way.asked, &way.power, &way.reach)
        }
        _ => (
            &judged.power.asked,
            &judged.power.power,
            &judged.power.reach,
        ),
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
            asked.contains(&hc.holder),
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
            true,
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
                true,
            )?;
        }
        check_fill_packs_on_the_way_reach(c, power)?;
    }
    Ok(())
}

fn check_fill_packs_on_the_way_reach(
    c: &LaunchCeiling,
    power: &judge::Power,
) -> Result<(), Refusal> {
    let filler = power.asked.first();
    let core_h = judge::pack_holder(&core_pack::CORE);
    for pack in power
        .holders
        .iter()
        .filter(|h| h.kind == HolderKind::Pack && Some(*h) != filler && **h != core_h)
    {
        let cells = non_person_cells(c, pack).ok_or_else(run_narrowed)?;
        let covered = cells.is_empty()
            || cells.iter().any(|cell| {
                cell.reaches
                    .iter()
                    .all(|r| reach_covers_at(r, &power.reach, &c.project_ancestors))
            });
        if !covered {
            return Err(run_narrowed());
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
            false,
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
    is_asked_holder: bool,
) -> Result<(), Refusal> {
    let live_table = core_grant::RoleTable::read(&power.role_table);
    let act_desc = judge::act_power_descriptor_for_power(read, check_power);
    let pause_live = pause_value_at(read, &power.chain);
    let direct_owner_eligible = if is_asked_holder {
        matches!(
            power.act_power_route,
            Some(judge::ActPowerJudgedRoute::Direct {
                direct_owner_eligible: true,
            })
        )
    } else {
        true
    };
    for cell in cells {
        if (require_non_proposal && cell.is_proposal)
            || !cell.covers(check_power, check_reach, &c.project_ancestors)
            || !line_maxima_ok(cell, money)
        {
            continue;
        }
        let gid = core_grant::GrantId(cell.base_grant);
        if !ceiling::live_grant_covers(
            read,
            gid,
            holder,
            check_power,
            check_reach,
            &power.chain,
            act_desc.as_ref(),
            live_table.as_ref(),
            &pause_live,
            require_non_proposal,
            direct_owner_eligible,
        ) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gate;
    use crate::call::held::read_held;
    use crate::call::invitee::accept_on_own_proof;
    use crate::call::{FromOuter, HandedValue};
    use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
    use crate::core_body::part_b::grant::{
        GIVE, GIVE_ROLE, Give, MAKE_OWNER, RoleArgs, TAKE_BACK, TakeBack,
    };
    use crate::core_body::part_b::machine::NAME_AGENT;
    use crate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::{CallAnswer, CarriedBy, Fill, OnTheWay, Ports, Times};
    use core_checkin::{GoBasis, ProofKind as CheckinProofKind, Reply};
    use core_decls::grant::{GrantBasis, GrantKind, act_power_name, roles};
    use core_grant::Allowed;
    use core_grant::judge::is_owner_grant;
    use core_machine::MachineId;
    use core_machine::acts::AgentNamed;
    use core_pack_api::{
        ActContext, ActInput, ActPowerDecl, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
        EffectDecl, HookOutcome, HookPoint, PlaceFrom, RolePreset, SettingsInForce, Undo, VerbDecl,
        Version, Words,
    };
    use core_people::{
        PersonId, PersonKind, Presented, ProofKind as PeopleProofKind, Proved, Strength,
    };
    use core_rows::store::View;
    use core_scope::Roster;
    use core_secret::{KeyHandle, Keystore};
    use serde::Serialize;

    const P: Purpose = Purpose::new("test.gate.run_cut.owner_act_power");
    const PACK: Name = Name::new("runcutact");
    const VERB_SHIPPED: Name = Name::new("runcutact.shipped");
    const VERB_RUNNER: Name = Name::new("runcutact.runner");
    const EFFECT_ROWS: Name = Name::new("runcutact.rows");

    fn tid(label: &str) -> Id {
        Id::of(P, &[label.as_bytes()])
    }

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    struct RunCutActBody {
        pin: Pin,
    }

    impl CompiledBody for RunCutActBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }

        fn call(
            &self,
            _name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn pack_decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: EFFECT_ROWS,
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            VERB_SHIPPED,
            Name::new("runcutact.none"),
            Name::new("runcutact.none"),
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_ROWS],
        )];
        d.act_powers = vec![ActPowerDecl::open(VERB_SHIPPED)];
        d.words = Words {
            role_presets: vec![RolePreset {
                role: roles::MEMBER,
                powers: [
                    VERB_SHIPPED,
                    act_power_name(VERB_SHIPPED.as_str()).expect("shipped act power"),
                ]
                .into_iter()
                .collect(),
            }],
            ..Words::default()
        };
        d
    }

    fn call_owner<T: Serialize>(
        gate: &mut Gate,
        owner: KeyHandle,
        seq: &mut u64,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        *seq += 10;
        let t = at(*seq);
        let call = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
        let msg = gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: gate.keystore.public(&owner).expect("pub"),
            signature: gate
                .keystore
                .sign(&owner, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                .expect("sig"),
        };
        let from_input = gate
            .tables
            .verbs
            .get(&verb)
            .is_some_and(|e| e.decl.place == PlaceFrom::Input);
        let input = ActInput {
            place: from_input.then_some(place),
            args: postcard::to_allocvec(args).expect("args"),
            ..ActInput::default()
        }
        .encode();
        let req = CallReq {
            call,
            verb,
            input,
            presented,
            for_whom: None,
            place,
        };
        gate.call(req, t)
    }

    fn call_owner_settled<T: Serialize>(
        gate: &mut Gate,
        owner: KeyHandle,
        seq: &mut u64,
        verb: Name,
        args: &T,
        place: Place,
    ) -> Vec<u8> {
        match call_owner(gate, owner, seq, verb, args, place) {
            CallAnswer::Done { output, .. } => output,
            CallAnswer::Held { held, .. } => {
                let (act, _) = read_held(&gate.store.snapshot(), &held).expect("held act");
                let ans = call_owner(
                    gate,
                    owner,
                    seq,
                    ANSWER,
                    &AnswerArgs {
                        ask: act.ask,
                        reply: Reply::ApproveOnce,
                        proof: CheckinProofKind::HolderKey,
                        effect: act.effect,
                    },
                    act.place,
                );
                assert!(
                    matches!(ans, CallAnswer::Done { .. }),
                    "answer failed: {ans:?}"
                );
                *seq += 10;
                let report = gate.tick(at(*seq), TickBudget::default());
                assert!(
                    report.refused.is_empty(),
                    "tick refused: {:?}",
                    report.refused
                );
                Vec::new()
            }
            other => panic!("unexpected call answer: {other:?}"),
        }
    }

    struct Fixture {
        _folder: tempfile::TempDir,
        gate: Gate,
        decl: Declaration,
        owner_key: KeyHandle,
        owner_person: PersonId,
        seq: u64,
    }

    impl Fixture {
        fn open() -> Self {
            let decl = pack_decl();
            let body: Arc<dyn CompiledBody + Send + Sync> =
                Arc::new(RunCutActBody { pin: decl.pin() });
            let folder = tempfile::tempdir().expect("tempdir");
            let mut gate = Gate::open(OpenArgs {
                store: StoreAt::Folder(folder.path().join("vault")),
                keystore: Keystore::open(&folder.path().join("keys")).expect("keystore"),
                compiled: vec![decl.clone()],
                bodies: vec![body],
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Owner".into(),
                times: at(1_000),
            })
            .expect("gate opens");
            let owner_key = gate.signing_key.expect("owner key");
            let mut seq = 2_000u64;

            seq += 10;
            let t = at(seq);
            let install_call = CallId::of(&[b"install"]);
            let msg = gate.challenge_for(install_call, t).message();
            let install_req = CallReq {
                call: install_call,
                verb: core_pack::verbs::INSTALL,
                input: ActInput {
                    place: None,
                    args: decl.encode(),
                    ..ActInput::default()
                }
                .encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place: vault_place(),
            };
            assert!(matches!(gate.call(install_req, t), CallAnswer::Done { .. }));
            seq += 10;
            let _ = gate.tick(at(seq), TickBudget::default());
            let owner_person = gate.folded.owners()[0];
            Self {
                _folder: folder,
                gate,
                decl,
                owner_key,
                owner_person,
                seq,
            }
        }

        fn admit(&mut self, kind: PersonKind, label: &str) -> PersonId {
            let out = call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                INVITE,
                &InviteArgs {
                    kind,
                    label: label.into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                },
                vault_place(),
            );
            let invited: Invited = postcard::from_bytes(&out).expect("invited");
            call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                ACCEPT,
                &InvitationArgs {
                    invitation: invited.invitation,
                },
                vault_place(),
            );
            if kind == PersonKind::Agent {
                let machine = MachineId(self.gate.machine());
                call_owner_settled(
                    &mut self.gate,
                    self.owner_key,
                    &mut self.seq,
                    NAME_AGENT,
                    &AgentNamed {
                        agent: invited.person,
                        machine,
                        moved_from: None,
                    },
                    vault_place(),
                );
            }
            invited.person
        }

        fn admit_human_with_key(&mut self, label: &str) -> PersonId {
            let out = call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                INVITE,
                &InviteArgs {
                    kind: PersonKind::Human,
                    label: label.into(),
                    lasts: 60_000,
                    by_link: true,
                    asks_account: false,
                },
                vault_place(),
            );
            let handed: HandedValue = postcard::from_bytes(&out).expect("handed invite");
            let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
            let secret: [u8; 32] = handed.value.as_slice().try_into().expect("invite secret");
            let mut keys = Keystore::in_memory();
            let key = keys.generate();
            self.seq += 10;
            let ans = accept_on_own_proof(
                &mut self.gate,
                &keys,
                &key,
                invited.invitation,
                secret,
                label,
                vault_place(),
                at(self.seq),
            )
            .expect("accept_on_own_proof");
            assert!(
                matches!(ans, CallAnswer::Done { .. }),
                "join failed: {ans:?}"
            );
            invited.person
        }

        fn give_member(&mut self, person: PersonId) -> core_grant::GrantId {
            let holder = Holder::person(person);
            call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                GIVE_ROLE,
                &RoleArgs {
                    holder,
                    role: roles::MEMBER,
                    reach: Reach::Vault,
                },
                vault_place(),
            );
            self.gate
                .folded
                .grant
                .standing_of(&holder)
                .into_iter()
                .find(|g| g.role == Some(roles::MEMBER))
                .expect("member grant")
                .id
        }

        fn give_explicit(&mut self, person: PersonId, power: Name) -> core_grant::GrantId {
            let holder = Holder::person(person);
            call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                GIVE,
                &Give::new(
                    holder,
                    None,
                    [power.clone()].into_iter().collect(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                ),
                vault_place(),
            );
            self.gate
                .folded
                .grant
                .standing_of(&holder)
                .into_iter()
                .find(|g| g.role.is_none() && g.powers.contains(&power))
                .expect("explicit grant")
                .id
        }

        fn read_state(&mut self) -> ReadState {
            self.seq += 10;
            self.gate.read_state(at(self.seq))
        }
    }

    fn make_power(
        read: &ReadState,
        power_name: Name,
        asked: Vec<Holder>,
        place: Place,
        allowed: Allowed,
        basis: GrantBasis,
        route: judge::ActPowerJudgedRoute,
    ) -> judge::Power {
        let chain = judge::parent_chain_of(read, &place).expect("chain");
        let role_table = judge::role_table_in_force(read, &chain).expect("role_table");
        let agent_reach = judge::agent_reach_of(read, &asked);
        judge::Power::from_act_power(
            power_name,
            asked,
            place,
            Reach::At(place),
            chain,
            role_table,
            allowed,
            agent_reach,
            false,
            basis,
            route,
            Vec::new(),
        )
    }

    fn make_flight(
        read: &ReadState,
        verb: &Name,
        origin: Origin,
        actor: ProvedActor,
        place: Place,
    ) -> Flight {
        let row = read.verbs.get(verb).expect("verb row").clone();
        Flight {
            call: CallId::of(&[verb.as_str().as_bytes()]),
            row,
            origin,
            actor,
            request: tid("request"),
            input: ActInput::default().encode(),
            place,
            for_whom: None,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer: FromOuter::default(),
            heard: None,
            hooks_floor: None,
        }
    }

    fn make_judged(
        read: &ReadState,
        verb: &Name,
        actor: ProvedActor,
        for_whom: Holder,
        place: Place,
        power: judge::Power,
    ) -> Judged {
        let row = read.verbs.get(verb).expect("verb row");
        Judged {
            call: CallId::of(&[verb.as_str().as_bytes()]),
            verb: row.entry.decl.clone(),
            owner: row.owner.clone(),
            actor,
            for_whom,
            input: InputRead {
                place,
                audience: Vec::new(),
                money: None,
                args: Vec::new(),
                recipients: Vec::new(),
            },
            power,
            settings: SettingsInForce::new(),
            readers: Vec::new(),
            audience: judge::Audience {
                destination: Roster {
                    of: tid("dest"),
                    members: Vec::new(),
                },
                contacts: Vec::new(),
                readers: Vec::new(),
                route: None,
                proved_members: BTreeSet::new(),
            },
            wait: judge::Waits::Go(GoBasis::NeverAsk {
                bypassed_by: Vec::new(),
            }),
            money: judge::Money::None,
            times: read.times,
            seq: read.snapshot.seq(),
        }
    }

    fn make_active_cut(
        read: &ReadState,
        decl: &Declaration,
        ceilings: Vec<LaunchCeiling>,
        starter: Holder,
        agent: PersonId,
        place: Place,
    ) -> ActiveCut {
        active_cut(
            read,
            RunCutRecord {
                binding: tid("binding"),
                work: tid("run-work"),
                opening_act: tid("opening-act"),
                run_id: tid("run-id"),
                parent: None,
                agent: agent.0,
                starter,
                pack: PACK,
                pin: decl.pin(),
                work_kind: VERB_RUNNER,
                session: None,
                launch_place: place,
                cut: RunCut::default(),
                powers: None,
                seat: None,
                spawn: None,
                inputs: InputsOnly::default(),
                ceilings,
                opening_request: tid("opening-req"),
                opening_seq: read.snapshot.seq(),
                opened_at: read.times.recording,
                case_sources: None,
                ancestor_actors: BTreeSet::new(),
                contributors: ContributorLedger::default(),
            },
        )
    }

    fn forwarded_origin(decl: &Declaration, holder: Holder) -> Origin {
        Origin::Nested {
            outer: CallId::of(&[b"outer-forwarded"]),
            chain: vec![holder],
            fills: None,
            in_fill: 0,
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: Some(CarriedBy {
                session: CarrySessionId(tid("session")),
                bridge: PACK,
                pin: decl.pin(),
                step: CallId::of(&[b"step"]),
                work: tid("carry-work"),
            }),
            ordinal: 0,
        }
    }

    fn carried_actor(holder: Holder) -> ProvedActor {
        ProvedActor::Carried {
            outer: CallId::of(&[b"outer"]),
            first: holder,
            chain: vec![holder],
            owner_grade: false,
            sign_in_alone: false,
        }
    }

    #[test]
    fn owner_launched_run_admits_agent_act_power_on_non_direct_routes() {
        let mut fx = Fixture::open();
        let owner_holder = Holder::person(fx.owner_person);
        let agent = fx.admit(PersonKind::Agent, "Agent");
        let agent_holder = Holder::person(agent);
        let member_grant = fx.give_member(agent);
        let shipped_power = act_power_name(VERB_SHIPPED.as_str()).expect("shipped power");
        let explicit_grant = fx.give_explicit(agent, shipped_power.clone());
        let place = Place::whole_world(tid("world"));

        let read = fx.read_state();
        let ceiling =
            LaunchCeiling::freeze(&read, owner_holder, agent_holder, None).expect("freeze");
        // Owner's only frozen cell is their structural Owner grant.
        let owner_cells = &ceiling
            .holders
            .iter()
            .find(|hc| hc.holder == owner_holder)
            .expect("owner in ceiling")
            .cells;
        assert_eq!(owner_cells.len(), 1);
        assert!(owner_cells[0].is_owner);

        let active = make_active_cut(
            &read,
            &fx.decl,
            vec![ceiling.clone()],
            owner_holder,
            agent,
            place,
        );

        let cases = [
            (
                "Forwarded",
                forwarded_origin(&fx.decl, agent_holder),
                member_grant,
                GrantBasis::Role {
                    role: roles::MEMBER,
                    membership_grant: member_grant,
                    giver: None,
                    from_default: true,
                },
                judge::ActPowerJudgedRoute::Forwarded,
            ),
            (
                "NestedNonForwarded(for_self=true)",
                Origin::Nested {
                    outer: CallId::of(&[b"outer-nested-self"]),
                    chain: vec![agent_holder],
                    fills: None,
                    in_fill: 0,
                    audience: Vec::new(),
                    bound: Vec::new(),
                    read: Vec::new(),
                    carried: None,
                    ordinal: 0,
                },
                member_grant,
                GrantBasis::Role {
                    role: roles::MEMBER,
                    membership_grant: member_grant,
                    giver: None,
                    from_default: true,
                },
                judge::ActPowerJudgedRoute::NestedNonForwarded { for_self: true },
            ),
            (
                "NestedNonForwarded(for_self=false)",
                Origin::Nested {
                    outer: CallId::of(&[b"outer-nested-other"]),
                    chain: vec![agent_holder],
                    fills: None,
                    in_fill: 0,
                    audience: Vec::new(),
                    bound: Vec::new(),
                    read: Vec::new(),
                    carried: None,
                    ordinal: 0,
                },
                member_grant,
                GrantBasis::Role {
                    role: roles::MEMBER,
                    membership_grant: member_grant,
                    giver: None,
                    from_default: true,
                },
                judge::ActPowerJudgedRoute::NestedNonForwarded { for_self: false },
            ),
            (
                "CarriedOrForAnother(Origin::Work)",
                Origin::Work {
                    pack: PACK,
                    work: tid("descendant-work"),
                },
                explicit_grant,
                GrantBasis::Explicit {
                    grant: explicit_grant,
                    giver: Some(fx.owner_person),
                },
                judge::ActPowerJudgedRoute::CarriedOrForAnother,
            ),
        ];

        for (label, origin, cited_grant, basis, route) in cases {
            let allowed = Allowed {
                under: vec![core_grant::Under {
                    holder: agent_holder,
                    basis: core_grant::Basis::Grant(cited_grant),
                }],
                line_maxima: BTreeMap::new(),
            };
            let power = make_power(
                &read,
                shipped_power.clone(),
                vec![agent_holder],
                place,
                allowed.clone(),
                basis,
                route,
            );
            let actor = carried_actor(agent_holder);
            let flight = make_flight(&read, &VERB_SHIPPED, origin, actor.clone(), place);
            let judged = make_judged(&read, &VERB_SHIPPED, actor, agent_holder, place, power);

            admit_ceiling_layer(&read, &ceiling, &flight, &judged, &allowed)
                .unwrap_or_else(|e| panic!("admit_ceiling_layer refused {label}: {e:?}"));
            admit_cut_after_power(&read, &active, &flight, &judged)
                .unwrap_or_else(|e| panic!("admit_cut_after_power refused {label}: {e:?}"));
            admit_cut_pre_commit(&read, &active, &flight, &judged, &allowed, &Batch::new())
                .unwrap_or_else(|e| panic!("admit_cut_pre_commit refused {label}: {e:?}"));
        }
    }

    #[test]
    fn descendant_run_admits_via_ancestor_owner_until_owner_grant_revoked() {
        let mut fx = Fixture::open();
        let agent_a = fx.admit(PersonKind::Agent, "AgentA");
        let agent_a_holder = Holder::person(agent_a);
        let _grant_a = fx.give_member(agent_a);

        let agent_b = fx.admit(PersonKind::Agent, "AgentB");
        let agent_b_holder = Holder::person(agent_b);
        let grant_b = fx.give_member(agent_b);

        // Admit a second Owner with a device key as the run's launching Owner so their structural
        // Owner grant can be taken back later while the vault's original Owner (holding the
        // recovery root) remains standing.
        let launching_owner = fx.admit_human_with_key("LaunchingOwner");
        let launching_owner_holder = Holder::person(launching_owner);
        call_owner_settled(
            &mut fx.gate,
            fx.owner_key,
            &mut fx.seq,
            MAKE_OWNER,
            &launching_owner_holder,
            vault_place(),
        );

        let shipped_power = act_power_name(VERB_SHIPPED.as_str()).expect("shipped power");
        let place = Place::whole_world(tid("descendant-world"));

        let read_live = fx.read_state();
        let ancestor_ceiling =
            LaunchCeiling::freeze(&read_live, launching_owner_holder, agent_a_holder, None)
                .expect("freeze ancestor");
        let owner_cells = &ancestor_ceiling
            .holders
            .iter()
            .find(|hc| hc.holder == launching_owner_holder)
            .expect("launching owner in ancestor ceiling")
            .cells;
        assert_eq!(owner_cells.len(), 1);
        assert!(owner_cells[0].is_owner);

        let child_ceiling = LaunchCeiling::freeze(&read_live, agent_a_holder, agent_b_holder, None)
            .expect("freeze child");
        let active = make_active_cut(
            &read_live,
            &fx.decl,
            vec![ancestor_ceiling.clone(), child_ceiling],
            agent_a_holder,
            agent_b,
            place,
        );

        let decl = fx.decl.clone();
        let build_call = |read: &ReadState| {
            let allowed = Allowed {
                under: vec![core_grant::Under {
                    holder: agent_b_holder,
                    basis: core_grant::Basis::Grant(grant_b),
                }],
                line_maxima: BTreeMap::new(),
            };
            let power = make_power(
                read,
                shipped_power.clone(),
                vec![agent_b_holder],
                place,
                allowed.clone(),
                GrantBasis::Role {
                    role: roles::MEMBER,
                    membership_grant: grant_b,
                    giver: None,
                    from_default: true,
                },
                judge::ActPowerJudgedRoute::Forwarded,
            );
            let actor = carried_actor(agent_b_holder);
            let flight = make_flight(
                read,
                &VERB_SHIPPED,
                forwarded_origin(&decl, agent_b_holder),
                actor.clone(),
                place,
            );
            let judged = make_judged(read, &VERB_SHIPPED, actor, agent_b_holder, place, power);
            (flight, judged, allowed)
        };

        // While Owner still stands as Owner, ancestor ceiling layer admits Agent B's act-power call.
        let (flight_live, judged_live, allowed_live) = build_call(&read_live);
        assert!(
            !layer_holds_all_persons(&ancestor_ceiling, &flight_live.origin, &judged_live.power),
            "ancestor layer must route through admit_ancestor_layer"
        );
        admit_ceiling_layer(
            &read_live,
            &ancestor_ceiling,
            &flight_live,
            &judged_live,
            &allowed_live,
        )
        .expect("admit_ancestor_layer must admit while Owner still stands");
        admit_cut_after_power(&read_live, &active, &flight_live, &judged_live)
            .expect("admit_cut_after_power must admit while Owner still stands");
        admit_cut_pre_commit(
            &read_live,
            &active,
            &flight_live,
            &judged_live,
            &allowed_live,
            &Batch::new(),
        )
        .expect("admit_cut_pre_commit must admit while Owner still stands");

        // Revoke the launching Owner's structural Owner grant after launch.
        let owner_grant_id = fx
            .gate
            .folded
            .grant
            .standing_of(&launching_owner_holder)
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("launching owner grant")
            .id;
        call_owner_settled(
            &mut fx.gate,
            fx.owner_key,
            &mut fx.seq,
            TAKE_BACK,
            &TakeBack {
                grant: owner_grant_id,
            },
            vault_place(),
        );
        assert!(!fx.gate.folded.owners().contains(&launching_owner));

        let read_revoked = fx.read_state();
        assert!(
            !read_revoked
                .folded
                .grant
                .standing_of(&agent_a_holder)
                .is_empty()
                && !read_revoked
                    .folded
                    .grant
                    .standing_of(&agent_b_holder)
                    .is_empty(),
            "agents' grants must remain standing so refusal is strictly due to revoked Owner"
        );
        let (flight_rev, judged_rev, allowed_rev) = build_call(&read_revoked);

        let err_layer = admit_ceiling_layer(
            &read_revoked,
            &ancestor_ceiling,
            &flight_rev,
            &judged_rev,
            &allowed_rev,
        )
        .expect_err("revoked Owner must be refused by admit_ancestor_layer");
        assert_eq!(err_layer.word, RUN_NARROWED);

        let err_after = admit_cut_after_power(&read_revoked, &active, &flight_rev, &judged_rev)
            .expect_err("revoked Owner must be refused by admit_cut_after_power");
        assert_eq!(err_after.word, RUN_NARROWED);

        let err_pre = admit_cut_pre_commit(
            &read_revoked,
            &active,
            &flight_rev,
            &judged_rev,
            &allowed_rev,
            &Batch::new(),
        )
        .expect_err("revoked Owner must be refused by admit_cut_pre_commit");
        assert_eq!(err_pre.word, RUN_NARROWED);
    }

    #[test]
    fn non_owner_grade_owner_in_asked_still_refused_in_ancestor_layer() {
        let mut fx = Fixture::open();
        let owner_holder = Holder::person(fx.owner_person);
        let agent_a = fx.admit(PersonKind::Agent, "AgentA");
        let agent_a_holder = Holder::person(agent_a);
        let _grant_a = fx.give_member(agent_a);

        let agent_b = fx.admit(PersonKind::Agent, "AgentB");
        let agent_b_holder = Holder::person(agent_b);
        let grant_b = fx.give_member(agent_b);

        let owner_grant_id = fx
            .gate
            .folded
            .grant
            .standing_of(&owner_holder)
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("owner grant")
            .id;

        let shipped_power = act_power_name(VERB_SHIPPED.as_str()).expect("shipped power");
        let place = Place::whole_world(tid("owner-grade-world"));

        let read = fx.read_state();
        let ancestor_ceiling = LaunchCeiling::freeze(&read, owner_holder, agent_a_holder, None)
            .expect("freeze ancestor");
        let active = make_active_cut(
            &read,
            &fx.decl,
            vec![ancestor_ceiling.clone()],
            owner_holder,
            agent_a,
            place,
        );

        let make_non_owner_grade_call =
            |origin: Origin, route: judge::ActPowerJudgedRoute, owner_grade: bool| {
                let allowed = Allowed {
                    under: vec![
                        core_grant::Under {
                            holder: owner_holder,
                            basis: core_grant::Basis::Owner(owner_grant_id),
                        },
                        core_grant::Under {
                            holder: agent_b_holder,
                            basis: core_grant::Basis::Grant(grant_b),
                        },
                    ],
                    line_maxima: BTreeMap::new(),
                };
                // `asked` includes both `owner_holder` (in `ancestor_ceiling`) and `agent_b_holder`
                // (NOT in `ancestor_ceiling`), forcing `admit_ancestor_layer` with
                // `is_asked_holder == true` for `owner_holder`.
                let power = make_power(
                    &read,
                    shipped_power.clone(),
                    vec![owner_holder, agent_b_holder],
                    place,
                    allowed.clone(),
                    GrantBasis::Owner {
                        grant: owner_grant_id,
                    },
                    route,
                );
                let actor = ProvedActor::Person(Proved {
                    person: fx.owner_person,
                    kind: PeopleProofKind::SignIn,
                    strength: Strength::HostWord,
                    owner_grade,
                });
                let flight = make_flight(&read, &VERB_SHIPPED, origin, actor.clone(), place);
                let judged = make_judged(&read, &VERB_SHIPPED, actor, owner_holder, place, power);
                (flight, judged, allowed)
            };

        // 1. Direct non-Owner-grade Owner in `asked` -> refused `RUN_NARROWED` across all entry points.
        let (flight_low, judged_low, allowed_low) = make_non_owner_grade_call(
            Origin::Host,
            judge::ActPowerJudgedRoute::Direct {
                direct_owner_eligible: false,
            },
            false,
        );
        assert!(
            !layer_holds_all_persons(&ancestor_ceiling, &flight_low.origin, &judged_low.power),
            "must exercise admit_ancestor_layer"
        );
        let err_layer = admit_ceiling_layer(
            &read,
            &ancestor_ceiling,
            &flight_low,
            &judged_low,
            &allowed_low,
        )
        .expect_err("non-Owner-grade Owner in asked must be refused in admit_ancestor_layer");
        assert_eq!(err_layer.word, RUN_NARROWED);

        let err_after = admit_cut_after_power(&read, &active, &flight_low, &judged_low)
            .expect_err("non-Owner-grade Owner in asked must be refused in admit_cut_after_power");
        assert_eq!(err_after.word, RUN_NARROWED);

        let err_pre = admit_cut_pre_commit(
            &read,
            &active,
            &flight_low,
            &judged_low,
            &allowed_low,
            &Batch::new(),
        )
        .expect_err("non-Owner-grade Owner in asked must be refused in admit_cut_pre_commit");
        assert_eq!(err_pre.word, RUN_NARROWED);

        // 2. Non-Direct route (Forwarded) with Owner in `asked` -> also refused `RUN_NARROWED`.
        let (flight_fwd, judged_fwd, allowed_fwd) = make_non_owner_grade_call(
            forwarded_origin(&fx.decl, owner_holder),
            judge::ActPowerJudgedRoute::Forwarded,
            false,
        );
        let err_fwd = admit_ceiling_layer(
            &read,
            &ancestor_ceiling,
            &flight_fwd,
            &judged_fwd,
            &allowed_fwd,
        )
        .expect_err("Forwarded route with Owner in asked must not use G_owner in ancestor layer");
        assert_eq!(err_fwd.word, RUN_NARROWED);

        // 3. Nested fill with Owner in `on_the_way.asked` and non-Owner-grade route -> refused.
        let fill_origin = Origin::Nested {
            outer: CallId::of(&[b"outer-fill"]),
            chain: vec![owner_holder, agent_b_holder],
            fills: Some(Fill {
                line: PortCall::new(Name::new("runcutact.port"), Name::new("op")),
                by_pack: PACK,
                by_verb: VERB_SHIPPED,
                depth: 1,
                on_the_way: OnTheWay {
                    asked: vec![owner_holder, agent_b_holder],
                    power: shipped_power.clone(),
                    reach: Reach::At(place),
                },
            }),
            in_fill: 1,
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: None,
            ordinal: 0,
        };
        let pack_holder = core_decls::grant::pack_holder(&PACK);
        let allowed_fill = Allowed {
            under: vec![
                core_grant::Under {
                    holder: pack_holder,
                    basis: core_grant::Basis::Itself,
                },
                core_grant::Under {
                    holder: owner_holder,
                    basis: core_grant::Basis::Owner(owner_grant_id),
                },
                core_grant::Under {
                    holder: agent_b_holder,
                    basis: core_grant::Basis::Grant(grant_b),
                },
            ],
            line_maxima: BTreeMap::new(),
        };
        let mut power_fill = make_power(
            &read,
            shipped_power.clone(),
            vec![pack_holder],
            place,
            allowed_fill.clone(),
            GrantBasis::Owner {
                grant: owner_grant_id,
            },
            judge::ActPowerJudgedRoute::Direct {
                direct_owner_eligible: false,
            },
        );
        power_fill.on_the_way = Some(OnTheWay {
            asked: vec![owner_holder, agent_b_holder],
            power: shipped_power.clone(),
            reach: Reach::At(place),
        });
        let fill_actor = carried_actor(owner_holder);
        let flight_fill = make_flight(&read, &VERB_SHIPPED, fill_origin, fill_actor.clone(), place);
        let judged_fill = make_judged(
            &read,
            &VERB_SHIPPED,
            fill_actor,
            owner_holder,
            place,
            power_fill,
        );
        let err_fill = admit_ceiling_layer(
            &read,
            &ancestor_ceiling,
            &flight_fill,
            &judged_fill,
            &allowed_fill,
        )
        .expect_err("non-Owner-grade Owner in fill on_the_way.asked must be refused");
        assert_eq!(err_fill.word, RUN_NARROWED);

        // 4. Control: Owner-grade Direct route admits under the exact same ancestor ceiling.
        let (flight_ok, judged_ok, allowed_ok) = make_non_owner_grade_call(
            Origin::Host,
            judge::ActPowerJudgedRoute::Direct {
                direct_owner_eligible: true,
            },
            true,
        );
        admit_ceiling_layer(
            &read,
            &ancestor_ceiling,
            &flight_ok,
            &judged_ok,
            &allowed_ok,
        )
        .expect("Owner-grade Direct call in asked must still be admitted in ancestor layer");
    }

    #[test]
    fn p10_contributors_propagate_through_nested_calls_and_reset_only_on_clean_rehydrate() {
        use crate::call::nested::{GateCalls, PortFacts};
        use crate::core_body::part_a::scope::RELEASE;
        use crate::judge::{self, FirstProof, Waits};
        use crate::types::{ActHeader, HeldId};
        use core_checkin::port::Sureness;
        use core_checkin::{
            Act, Actor, AskTo, Author, ContributorBasis, ContributorKind, ContributorSubject,
            DecideIn, Decision, GoBasis, Guards, Mode, ModeInForce, ModeRow, Silence, Start,
            Subject, Undo, Whom, act_classes, classes, decide_with_contributors, mode_row_id,
            mode_row_key,
        };
        use core_decls::grant::powers;
        use core_decls::setting::Value;
        use core_grant::{Allowed, Verdict};
        use core_rows::store::{Change, Stamp};
        use core_setting::SettingPlace;

        let mut fixture = Fixture::open();
        let world = vault_place();
        let owner_p = fixture.owner_person;
        let runner_p = fixture.admit(PersonKind::Agent, "trusted-runner");
        let guest_p = fixture.admit(PersonKind::Human, "guest-author");
        let ctx_p = fixture.admit(PersonKind::Human, "context-author");
        let tool_p = fixture.admit(PersonKind::Human, "tool-author");
        let inadmissible_p = PersonId(tid("inadmissible-spam"));

        // Grant trusted runner explicit SHARE_OWN + WORK powers and write a real Owner ModeRow
        // setting runner's own mode on OUTBOUND_SEND to NeverAsk so base Check-in says Go.
        fixture.give_explicit(runner_p, powers::SHARE_OWN);
        fixture.give_explicit(runner_p, powers::WORK);

        let runner_never_row = ModeRow {
            id: mode_row_id(
                &Subject::Class(classes::OUTBOUND_SEND),
                &Reach::Vault,
                &Whom::Person(runner_p),
                &Author::PolicyHolder(owner_p),
            ),
            about: Subject::Class(classes::OUTBOUND_SEND),
            at: Reach::Vault,
            whom: Whom::Person(runner_p),
            mode: Mode::NeverAsk,
            author: Author::PolicyHolder(owner_p),
        };
        let apply_as = |fixture: &mut Fixture, who: Id, batch: Batch| {
            fixture.seq += 10;
            let stamp = Stamp {
                who,
                when: Moment(fixture.seq),
                basis: tid(&format!("p10-apply-{}", fixture.seq)),
                machine: fixture.gate.machine,
            };
            fixture
                .gate
                .writer
                .handle
                .apply(Change::from_batch(batch, &stamp))
                .expect("apply batch");
        };
        apply_as(
            &mut fixture,
            owner_p.0,
            Batch::new().put(Draft::of(
                mode_row_key(runner_never_row.id),
                core_checkin::KIND_MODE_ROW,
                world,
                &runner_never_row,
            )),
        );

        // 1. Open a REAL root RunCutRecord through `open_cut`, persist it, and verify it records
        //    admissible starter + agent.
        let read_root = fixture.read_state();
        let root_work = WorkId(tid("p10-root-work"));
        let root_act = tid("p10-root-act");
        let root_batch = open_cut(
            &read_root,
            OpenCutArgs {
                work: root_work,
                opening_act: root_act,
                opening_request: tid("p10-root-req"),
                pack: &PACK,
                work_kind: &VERB_SHIPPED,
                launch_place: world,
                starter: Holder::person(owner_p),
                agent: runner_p.0,
                session: None,
                cut: RunCut::default(),
                powers: None,
                seat: None,
                run_id_override: None,
                spawn: None,
                preserve_child_agent: false,
                parent: None,
                prior: None,
                hold_ceiling: None,
            },
        )
        .expect("real open_cut succeeds for root");
        apply_as(&mut fixture, owner_p.0, root_batch);

        let root_ref = RunCutRef {
            work: root_work.0,
            opening_act: root_act,
            binding: binding_id(root_work, root_act),
        };
        let root_rec = read_verified_record(&fixture.gate.store.snapshot(), &root_ref)
            .expect("root RunCutRecord verifies");
        assert!(root_rec.contributor_ids().contains(&owner_p.0));
        assert!(root_rec.contributor_ids().contains(&runner_p.0));

        // 2. Drive a REAL `GateCalls` attached to `root_ref`:
        //    - `record_contributor` records admissible turn, context, and tool authors (ignoring inadmissible).
        //    - `contributor_ledger()` returns the complete accumulated ledger.
        //    - Calling real `open_cut` for a nested child while `GateCalls` is active inherits all
        //      accumulated contributors automatically; `propagate_contributors_to` also propagates into `leaf`.
        let active_root = ActiveCut {
            record: Arc::new(root_rec.clone()),
            replica_complete: true,
            model_slot_owner: None,
        };
        let read_for_child = fixture.read_state();
        let child_work = WorkId(tid("p10-child-work"));
        let child_act = tid("p10-child-act");
        let holders = [Holder::person(runner_p)];
        let dummy_view = NarrowedView::new(
            &read_for_child,
            crate::view::BodyOf::Pack(PACK),
            crate::view::Reader::Everything {
                reader: owner_p.0,
                at: Moment(fixture.seq),
            },
            Vec::new(),
        );
        let port_facts = Box::new(PortFacts {
            act: ActHeader {
                call: CallId(root_act),
                verb: VERB_SHIPPED,
                actor: Holder::person(runner_p),
                for_whom: Holder::person(runner_p),
                origin: Origin::Host,
                place: world,
                under: Vec::new(),
                proved: None,
            },
            clock_enrolled: false,
            declared: Vec::new(),
            route: None,
            shown: Box::new(Vec::new),
            read: Box::new(Vec::new),
            gives: Box::new(|_| false),
            own_work: false,
            in_outcome: false,
            on_the_way: OnTheWay {
                asked: holders.to_vec(),
                power: powers::WORK,
                reach: Reach::Vault,
            },
            audience: Vec::new(),
            proved_destination_places: Vec::new(),
            memory: dummy_view.memory_admitting(crate::memory_door::ImportFacts {
                machine: fixture.gate.machine,
                owners: vec![owner_p.0],
                judged: powers::WORK,
                by_a_body: false,
                decides_owners_texts: false,
            }),
            owners: Box::new(move || vec![owner_p.0]),
            cover: None,
            hold: None,
            pricing: None,
            pack_holds_people_read: Box::new(|| false),
            artifact_file_place: Box::new(|_, _| None),
            readers_cover_place: Box::new(move |place| {
                judge::effective_readers_cover_place(
                    &[crate::view::Reader::Everything {
                        reader: owner_p.0,
                        at: Moment(fixture.seq),
                    }],
                    &[],
                    place,
                )
            }),
        });
        let mut leaf = root_rec.clone();
        let (child_batch, calls_ledger) = {
            let mut calls = GateCalls::new(
                &mut fixture.gate,
                PACK,
                CallId(root_act),
                tid("p10-outer-req"),
                &holders,
                false,
                FirstProof {
                    owner_grade: false,
                    sign_in_alone: false,
                },
                None,
                world,
                at(fixture.seq),
                None::<(HeldId, Refusal)>,
                None,
                port_facts,
            );
            calls.with_run_cut(Some(root_ref), None, None);
            calls.record_contributor(
                guest_p.0,
                ContributorKind::TurnAuthor,
                Some(tid("turn-1")),
                true,
            );
            calls.record_contributor(
                ctx_p.0,
                ContributorKind::ContextAuthor,
                Some(tid("ctx-1")),
                true,
            );
            calls.record_contributor(
                tool_p.0,
                ContributorKind::ToolAuthor,
                Some(tid("tool-1")),
                true,
            );
            calls.record_contributor(
                inadmissible_p.0,
                ContributorKind::TurnAuthor,
                Some(tid("spam-1")),
                false,
            );
            let ledger = calls.contributor_ledger();
            calls.propagate_contributors_to(&mut leaf);

            // Real child `open_cut` invoked while `GateCalls` is live inherits all contributors!
            let child_batch = open_cut(
                &read_for_child,
                OpenCutArgs {
                    work: child_work,
                    opening_act: child_act,
                    opening_request: tid("p10-child-req"),
                    pack: &PACK,
                    work_kind: &VERB_SHIPPED,
                    launch_place: world,
                    starter: Holder::person(runner_p),
                    agent: runner_p.0,
                    session: None,
                    cut: RunCut::default(),
                    powers: None,
                    seat: None,
                    run_id_override: None,
                    spawn: None,
                    preserve_child_agent: false,
                    parent: Some(&active_root),
                    prior: None,
                    hold_ceiling: None,
                },
            )
            .expect("real nested child open_cut succeeds");
            (child_batch, ledger)
        };
        apply_as(&mut fixture, runner_p.0, child_batch);

        let child_ref = RunCutRef {
            work: child_work.0,
            opening_act: child_act,
            binding: binding_id(child_work, child_act),
        };
        let mut child_rec = read_verified_record(&fixture.gate.store.snapshot(), &child_ref)
            .expect("child RunCutRecord verifies");

        for id_check in [owner_p.0, runner_p.0, guest_p.0, ctx_p.0, tool_p.0] {
            assert!(
                calls_ledger.person_ids().contains(&id_check),
                "GateCalls::contributor_ledger must include {id_check}"
            );
            assert!(
                child_rec.contributor_ids().contains(&id_check),
                "real child open_cut must inherit {id_check} from parent + live GateCalls"
            );
            assert!(
                leaf.contributor_ids().contains(&id_check),
                "GateCalls::propagate_contributors_to must copy {id_check}"
            );
        }
        assert!(
            !child_rec.contributor_ids().contains(&inadmissible_p.0),
            "inadmissible authors must never enter RunCutRecord contributors"
        );
        let propagated_ids = child_rec.contributor_ids();

        // 3. Fork rename and dirty rehydrate MUST NOT clear accumulated contributors.
        child_rec.rename_fork("renamed-clean-looking-fork");
        assert_eq!(
            child_rec.contributors.fork_label.as_deref(),
            Some("renamed-clean-looking-fork")
        );
        assert_eq!(
            child_rec.contributor_ids(),
            propagated_ids,
            "fork rename must never clear accumulated contributors"
        );
        assert_eq!(child_rec.contributors.checkpoint_epoch, 0);

        for dirty in [
            CleanCheckpoint {
                checkpoint_id: tid("dirty-turn"),
                carried_turns: 1,
                carried_context: 0,
                carried_tool_outputs: 0,
            },
            CleanCheckpoint {
                checkpoint_id: tid("dirty-ctx"),
                carried_turns: 0,
                carried_context: 1,
                carried_tool_outputs: 0,
            },
            CleanCheckpoint {
                checkpoint_id: tid("dirty-tool"),
                carried_turns: 0,
                carried_context: 0,
                carried_tool_outputs: 1,
            },
        ] {
            assert!(
                !child_rec.rehydrate_if_clean(&dirty),
                "dirty rehydrate must refuse to reset contributors"
            );
            assert_eq!(child_rec.contributor_ids(), propagated_ids);
            assert_eq!(child_rec.contributors.checkpoint_epoch, 0);
        }

        // 4. Derive ContributorSubjects LIVE from `child_rec.contributors` (NO hardcoded
        //    `guest_ask_subjects`!) and drive REAL `judge::does_it_wait_with_contributors` &
        //    `judge::judge_call_with_contributors` against `scope.release` (`OUTBOUND_SEND`).
        let release_verb = fixture
            .gate
            .verbs
            .get(&RELEASE)
            .expect("scope.release verb")
            .entry
            .decl
            .clone();
        let release_input_bytes = ActInput {
            place: Some(world),
            args: Vec::new(),
            ..ActInput::default()
        }
        .encode();
        let runner_req = CallReq {
            call: CallId(tid("p10-runner-release")),
            verb: RELEASE,
            input: release_input_bytes.clone(),
            presented: Presented::OneMachine,
            for_whom: None,
            place: world,
        };
        let nested_origin = Origin::Nested {
            outer: CallId(root_act),
            chain: vec![Holder::person(runner_p)],
            fills: None,
            in_fill: 0,
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: None,
            ordinal: 1,
        };

        let read_seed = fixture.read_state();
        let challenge = fixture.gate.challenge_for(runner_req.call, read_seed.times);
        let proved_runner = judge::prove_actor(&read_seed, &runner_req, &nested_origin, &challenge)
            .expect("runner proves");
        let parsed_in = judge::read_input(&release_verb, &runner_req).expect("input parses");
        let runner_power = judge::judge_power_of_call_at(
            &read_seed,
            &release_verb,
            &proved_runner,
            &nested_origin,
            None,
            &parsed_in,
        )
        .expect("runner has SHARE_OWN");
        let runner_facts = judge::wait_facts_reaching(
            &read_seed,
            runner_req.call,
            &release_verb,
            &release_input_bytes,
            &proved_runner,
            &runner_power,
            &BTreeSet::new(),
            None,
        );

        let live_pairs: Vec<(PersonId, ContributorKind)> = child_rec
            .contributors
            .contributors
            .iter()
            .map(|c| (PersonId(c.person), c.kind))
            .collect();
        let live_subjects =
            judge::contributor_subjects_for(&read_seed, &runner_facts, &runner_power, &live_pairs);
        assert!(
            live_subjects
                .iter()
                .any(|s| s.person == guest_p && s.mode == Mode::AlwaysAsk),
            "live contributor_subjects_for must derive AlwaysAsk for guest on OUTBOUND_SEND"
        );
        assert!(
            live_subjects
                .iter()
                .any(|s| s.person == owner_p && s.mode == Mode::NeverAsk),
            "live contributor_subjects_for must derive NeverAsk for Owner on OUTBOUND_SEND"
        );

        // (a) Seed default (`contributors`): guest contributor steering trusted runner triggers Ask
        //     through REAL `judge_call_with_contributors`!
        let (judged_seed, ev_seed) = judge::judge_call_with_contributors(
            &read_seed,
            &runner_req,
            &nested_origin,
            &challenge,
            None,
            None,
            &[],
            &live_subjects,
        )
        .expect("judge_call_with_contributors succeeds");
        match &judged_seed.wait {
            Waits::Ask { plan, .. } => {
                assert_eq!(plan.mode, Mode::AlwaysAsk);
                assert_eq!(plan.silence, Silence::Hold);
            }
            other => {
                panic!("guest-steered seed default must trigger contributor Ask, got {other:?}")
            }
        }
        assert_eq!(ev_seed.effective_basis, ContributorBasis::Contributors);
        assert!(!ev_seed.basis_override_authorized);
        assert!(ev_seed.triggered_by_ask);
        assert!(ev_seed.triggering_contributors.contains(&guest_p));
        assert!(ev_seed.evaluated_subjects.contains(&guest_p));

        // (b) Unauthorized `scope.contributor_basis = "acting_only"` stamped by non-Owner `guest_p`
        //     MUST fail closed to `Contributors` inside `does_it_wait_with_contributors` (derived
        //     strictly from `ReadState`, never a caller boolean!).
        let unauth_basis_batch = core_setting::set(
            &fixture.gate.store.snapshot(),
            &fixture.gate.tables.keys,
            &core_scope::KEY_CONTRIBUTOR_BASIS,
            SettingPlace::Vault,
            Value::Text("acting_only".into()),
        )
        .expect("build acting_only setting row");
        apply_as(&mut fixture, guest_p.0, unauth_basis_batch);
        let read_unauth = fixture.read_state();
        let (wait_unauth, ev_unauth) = judge::does_it_wait_with_contributors(
            &read_unauth,
            &runner_facts,
            &runner_power,
            None,
            None,
            &live_subjects,
        )
        .expect("does_it_wait_with_contributors succeeds");
        assert!(
            matches!(wait_unauth, Waits::Ask { .. }),
            "unauthorized non-Owner acting_only must fail closed to Contributors and still Ask"
        );
        assert_eq!(ev_unauth.requested_basis, ContributorBasis::ActingOnly);
        assert_eq!(ev_unauth.effective_basis, ContributorBasis::Contributors);
        assert!(!ev_unauth.basis_override_authorized);

        // (c) Authorized Owner-stamped `scope.contributor_basis = "acting_only"` succeeds with
        //     truthful evidence, while STILL enforcing `rate_exceeded` and `spend_exceeded` on
        //     the acting caller (`runner_p`)!
        let auth_basis_batch = core_setting::set(
            &fixture.gate.store.snapshot(),
            &fixture.gate.tables.keys,
            &core_scope::KEY_CONTRIBUTOR_BASIS,
            SettingPlace::Vault,
            Value::Text("acting_only".into()),
        )
        .expect("build Owner acting_only setting row");
        apply_as(&mut fixture, owner_p.0, auth_basis_batch);
        let read_auth = fixture.read_state();
        let (wait_auth, ev_override) = judge::does_it_wait_with_contributors(
            &read_auth,
            &runner_facts,
            &runner_power,
            None,
            None,
            &live_subjects,
        )
        .expect("authorized Owner acting_only succeeds");
        assert!(
            matches!(wait_auth, Waits::Go(GoBasis::NeverAskByRow(_))),
            "authorized Owner acting_only lets trusted runner Go, got {wait_auth:?}"
        );
        assert_eq!(ev_override.effective_basis, ContributorBasis::ActingOnly);
        assert!(ev_override.basis_override_authorized);
        assert!(ev_override.recorded_contributors.contains(&guest_p));
        assert_eq!(ev_override.evaluated_subjects, vec![runner_p]);
        assert!(ev_override.triggering_contributors.is_empty());

        // Under authorized `ActingOnly`: non-acting guest rate/spend is ignored, while acting caller
        // (`runner_p`) `rate_exceeded` and `spend_exceeded` STILL promote to AlwaysAsk / Hold!
        let mut guest_rate_only = live_subjects.clone();
        for s in &mut guest_rate_only {
            if s.person == guest_p {
                s.rate_exceeded = true;
                s.spend_exceeded = true;
            }
        }
        let (wait_guest_rs, ev_guest_rs) = judge::does_it_wait_with_contributors(
            &read_auth,
            &runner_facts,
            &runner_power,
            None,
            None,
            &guest_rate_only,
        )
        .expect("ActingOnly ignores non-acting contributor rate/spend");
        assert!(matches!(wait_guest_rs, Waits::Go(_)));
        assert!(ev_guest_rs.triggering_contributors.is_empty());

        let mut actor_rate_subjects = live_subjects.clone();
        for s in &mut actor_rate_subjects {
            if s.person == runner_p {
                s.rate_exceeded = true;
            }
        }
        let (wait_actor_rate, ev_actor_rate) = judge::does_it_wait_with_contributors(
            &read_auth,
            &runner_facts,
            &runner_power,
            None,
            None,
            &actor_rate_subjects,
        )
        .expect("ActingOnly still checks acting caller rate_exceeded");
        match wait_actor_rate {
            Waits::Ask { plan, .. } => {
                assert_eq!(plan.mode, Mode::AlwaysAsk);
                assert_eq!(plan.silence, Silence::Hold);
            }
            other => {
                panic!("ActingOnly must promote acting caller rate_exceeded to Ask, got {other:?}")
            }
        }
        assert!(ev_actor_rate.triggered_by_rate);
        assert!(ev_actor_rate.basis_override_authorized);
        assert_eq!(ev_actor_rate.triggering_contributors, vec![runner_p]);

        let mut actor_spend_subjects = live_subjects.clone();
        for s in &mut actor_spend_subjects {
            if s.person == runner_p {
                s.spend_exceeded = true;
            }
        }
        let (wait_actor_spend, ev_actor_spend) = judge::does_it_wait_with_contributors(
            &read_auth,
            &runner_facts,
            &runner_power,
            None,
            None,
            &actor_spend_subjects,
        )
        .expect("ActingOnly still checks acting caller spend_exceeded");
        match wait_actor_spend {
            Waits::Ask { plan, .. } => {
                assert_eq!(plan.mode, Mode::AlwaysAsk);
                assert_eq!(plan.silence, Silence::Hold);
            }
            other => {
                panic!("ActingOnly must promote acting caller spend_exceeded to Ask, got {other:?}")
            }
        }
        assert!(ev_actor_spend.triggered_by_spend);
        assert_eq!(ev_actor_spend.triggering_contributors, vec![runner_p]);

        // 5. Check-in decision semantics directly verified:
        //    (a) `ModelUse::Never` (`WIDEN_OTHERS_GRANT`) and `ModelUse::SampledAuditAfter`
        //        (`REVERSIBLE_WORK`) prevent `Some(Sureness::Sure)` from suppressing a
        //        contributor's `Mode::AskWhenUnsure`, while `ModelUse::UnsureTest` (`OUTBOUND_SEND`) allows it.
        let all_classes = act_classes();
        let power_yes = Verdict::Yes(Allowed {
            under: Vec::new(),
            line_maxima: BTreeMap::new(),
        });
        let trusted_runner_actor = Actor {
            person: runner_p,
            kind: PersonKind::Agent,
            role: None,
            is_owner: false,
        };
        let never_mode = ModeInForce {
            mode: Mode::NeverAsk,
            start: Start::NoDefault,
            narrowed_by: Vec::new(),
            bypassed_by: Vec::new(),
            floor: false,
            unreadable: false,
            without_widening: None,
        };
        let guest_unsure_subject = vec![ContributorSubject {
            person: guest_p,
            kind: ContributorKind::TurnAuthor,
            mode: Mode::AskWhenUnsure,
            rate_exceeded: false,
            spend_exceeded: false,
        }];
        let guards = Guards::default();

        for (cls_name, expect_ask) in [
            (classes::WIDEN_OTHERS_GRANT, true), // ModelUse::Never
            (classes::REVERSIBLE_WORK, true),    // ModelUse::SampledAuditAfter
            (classes::OUTBOUND_SEND, false),     // ModelUse::UnsureTest
        ] {
            let class = all_classes.iter().find(|c| c.class == cls_name);
            let act = Act {
                held_act: tid(cls_name.as_str()),
                effect: tid(&format!("eff-{}", cls_name.as_str())),
                class: cls_name.clone(),
                reaches: BTreeSet::new(),
                undo: Undo::Undoable,
                reach: Reach::Vault,
                place: world,
                reads_only: false,
                own_data: None,
                owner_own: None,
                statutory_request: false,
            };
            let din = DecideIn {
                act: &act,
                actor: &trusted_runner_actor,
                power: &power_yes,
                mode: &never_mode,
                class,
                standing: None,
                model: Some(Sureness::Sure),
                live_owners: 1,
                veto_window_ms: 0,
                quorum_holders: None,
            };
            let (dec, ev) = decide_with_contributors(
                &din,
                &guards,
                ContributorBasis::Contributors,
                false,
                &guest_unsure_subject,
            );
            if expect_ask {
                assert!(
                    matches!(dec, Decision::Ask(ref p) if p.mode == Mode::AskWhenUnsure),
                    "{cls_name}: Sure model MUST NOT suppress contributor AskWhenUnsure, got {dec:?}"
                );
                assert!(ev.triggered_by_ask);
            } else {
                assert!(
                    matches!(dec, Decision::Go(_)),
                    "{cls_name}: ModelUse::UnsureTest allows Sure model, got {dec:?}"
                );
                assert!(!ev.triggered_by_ask);
            }
        }

        //    (b) Window-only `Decision::Ask` (`plan.mode == Mode::NeverAsk`, `plan.proof.answer == None`)
        //        upgrades to `plan.mode == Mode::AskWhenUnsure`, `plan.to == AskTo::Ladder`,
        //        `plan.proof.answer.is_some()`, and `Silence::Hold` when triggered by a contributor!
        let erase_class = all_classes.iter().find(|c| c.class == classes::ERASE);
        let erase_act = Act {
            held_act: tid("held-erase"),
            effect: tid("eff-erase"),
            class: classes::ERASE,
            reaches: BTreeSet::new(),
            undo: Undo::OneWay,
            reach: Reach::Vault,
            place: world,
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let window_only_in = DecideIn {
            act: &erase_act,
            actor: &trusted_runner_actor,
            power: &power_yes,
            mode: &never_mode,
            class: erase_class,
            standing: None,
            model: None,
            live_owners: 2,
            veto_window_ms: 5_000,
            quorum_holders: None,
        };
        // Verify base alone produces a window-only Ask with Mode::NeverAsk and proof.answer == None.
        let base_window = core_checkin::decide_with_guards(&window_only_in, &guards);
        assert!(matches!(
            base_window,
            Decision::Ask(ref p) if p.mode == Mode::NeverAsk && p.proof.answer.is_none()
        ));
        let (dec_upgraded, ev_upgraded) = decide_with_contributors(
            &window_only_in,
            &guards,
            ContributorBasis::Contributors,
            false,
            &guest_unsure_subject,
        );
        match dec_upgraded {
            Decision::Ask(plan) => {
                assert_eq!(plan.mode, Mode::AskWhenUnsure);
                assert_eq!(plan.to, AskTo::Ladder);
                assert!(plan.proof.answer.is_some());
                assert_eq!(plan.proof.window_ms, Some(5_000));
                assert_eq!(plan.silence, Silence::Hold);
            }
            other => panic!("window-only Ask must upgrade to AskWhenUnsure, got {other:?}"),
        }
        assert!(ev_upgraded.triggered_by_ask);

        // 6. Genuinely clean rehydrate DOES reset contributors and produces a clean thread
        //    even back under `scope.contributor_basis = "contributors"`.
        let reset_basis_batch = core_setting::set(
            &fixture.gate.store.snapshot(),
            &fixture.gate.tables.keys,
            &core_scope::KEY_CONTRIBUTOR_BASIS,
            SettingPlace::Vault,
            Value::Text("contributors".into()),
        )
        .expect("restore contributors basis");
        apply_as(&mut fixture, owner_p.0, reset_basis_batch);

        assert!(child_rec.rehydrate_if_clean(&CleanCheckpoint::genuinely_clean(tid("clean-cp-1"))));
        assert!(child_rec.contributor_ids().is_empty());
        assert_eq!(child_rec.contributors.checkpoint_epoch, 1);

        let read_clean = fixture.read_state();
        let clean_pairs: Vec<(PersonId, ContributorKind)> = child_rec
            .contributors
            .contributors
            .iter()
            .map(|c| (PersonId(c.person), c.kind))
            .collect();
        let clean_subjects = judge::contributor_subjects_for(
            &read_clean,
            &runner_facts,
            &runner_power,
            &clean_pairs,
        );
        let (wait_clean, ev_clean) = judge::does_it_wait_with_contributors(
            &read_clean,
            &runner_facts,
            &runner_power,
            None,
            None,
            &clean_subjects,
        )
        .expect("clean thread succeeds under contributors basis");
        assert!(matches!(wait_clean, Waits::Go(GoBasis::NeverAskByRow(_))));
        assert_eq!(ev_clean.effective_basis, ContributorBasis::Contributors);
        assert!(!ev_clean.basis_override_authorized);
        assert!(ev_clean.recorded_contributors.is_empty());
        assert!(ev_clean.triggering_contributors.is_empty());
        // Truthful evidence clearly distinguishes clean thread vs authorized `acting_only` override.
        assert_ne!(ev_clean, ev_override);
    }

    #[test]
    fn p10_outcome_standing_grant_bookkeeping_not_held_while_outbound_still_asks() {
        use crate::call::{judge_flight, run_clearing};
        use crate::judge::{self, Waits};
        use core_checkin::{
            Author, Mode, ModeRow, Silence, Subject, Whom, classes, mode_row_id, mode_row_key,
        };
        use core_pack_api::{
            Callers, PortAnswer, PortCall, PortDecl, PortOperation, Reach as PortReach,
        };
        use core_rows::store::{Change, KindDecl, Shape, Stamp};

        const OPACK: Name = Name::new("outcomebook");
        const BOOK_TABLE: Name = Name::new("outcomebook.book");
        const O_EFFECT: Name = Name::new("outcomebook.rows");
        const O_FORM: Name = Name::new("outcomebook.none");
        const O_PORT: Name = Name::new("outcomebook.port");
        const OP_BOOKKEEP: Name = Name::new("outcomebook.op_bookkeep");
        const OP_OUTBOUND: Name = Name::new("outcomebook.op_outbound");
        const V_ON_OUTCOME: Name = Name::new("outcomebook.on_outcome");
        const V_BOOKKEEP: Name = Name::new("outcomebook.bookkeep");
        const V_OUTBOUND: Name = Name::new("outcomebook.outbound");
        const V_PLAIN: Name = Name::new("outcomebook.plain");

        let book_key = RowKey::by_id(BOOK_TABLE, tid("outcome-book-row"));

        struct OutcomeBookBody {
            pin: Pin,
            book_key: RowKey,
        }

        impl CompiledBody for OutcomeBookBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }

            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == V_ON_OUTCOME {
                    assert!(
                        view.get(&self.book_key).is_some(),
                        "outcome callback reads bookkeeping row"
                    );
                    let frame: ActInput = postcard::from_bytes(input).expect("decode ActInput");
                    let op = if frame.args.as_slice() == b"outbound" {
                        OP_OUTBOUND
                    } else {
                        OP_BOOKKEEP
                    };
                    let call = PortCall::new(O_PORT, op).filled_by(OPACK);
                    return match core.call_port(&call, &[], None) {
                        PortAnswer::Answered(_) => Ok(Answer {
                            output: b"answered".to_vec(),
                            ..Answer::default()
                        }),
                        PortAnswer::Held(_) => Err(Refusal::new(
                            Name::new("outcomebook.port_held"),
                            "nested port fill held",
                        )),
                        other => Err(Refusal::new(
                            Name::new("outcomebook.unexpected"),
                            format!("unexpected port answer: {other:?}"),
                        )),
                    };
                }
                Ok(Answer::default())
            }

            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let mut d = Declaration::new(OPACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(BOOK_TABLE, BOOK_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: O_EFFECT,
            guarded: false,
        }];
        d.ports_offered = vec![
            PortDecl::new(O_PORT, O_FORM, O_FORM)
                .with(PortOperation::new(
                    OP_BOOKKEEP,
                    PortReach::Inside,
                    O_FORM,
                    O_FORM,
                ))
                .with(PortOperation::new(
                    OP_OUTBOUND,
                    PortReach::Inside,
                    O_FORM,
                    O_FORM,
                )),
        ];
        d.ports_filled = vec![O_PORT];
        let v_on_outcome = VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                V_ON_OUTCOME,
                O_FORM,
                O_FORM,
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[O_EFFECT],
            )
        }
        .calling(O_PORT, OP_BOOKKEEP)
        .calling(O_PORT, OP_OUTBOUND);
        let v_bookkeep = VerbDecl::write(
            V_BOOKKEEP,
            O_FORM,
            O_FORM,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[O_EFFECT],
        )
        .filling(O_PORT, OP_BOOKKEEP);
        let v_outbound = VerbDecl::write(
            V_OUTBOUND,
            O_FORM,
            O_FORM,
            classes::OUTBOUND_SEND,
            Undo::Unstated,
            &[O_EFFECT],
        )
        .filling(O_PORT, OP_OUTBOUND);
        let v_plain = VerbDecl::write(
            V_PLAIN,
            O_FORM,
            O_FORM,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[O_EFFECT],
        );
        d.verbs = vec![v_on_outcome, v_bookkeep, v_outbound, v_plain];
        d.grant_asked
            .powers
            .extend([V_ON_OUTCOME, V_BOOKKEEP, V_OUTBOUND, V_PLAIN]);

        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(OutcomeBookBody {
            pin: d.pin(),
            book_key: book_key.clone(),
        });
        let folder = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(folder.path().join("vault")),
            keystore: Keystore::open(&folder.path().join("keys")).expect("keystore"),
            compiled: vec![d.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let mut seq = 2_000u64;
        let world = vault_place();

        seq += 10;
        let t = at(seq);
        let install_call = CallId::of(&[b"install-outcomebook"]);
        let msg = gate.challenge_for(install_call, t).message();
        let install_req = CallReq {
            call: install_call,
            verb: core_pack::verbs::INSTALL,
            input: ActInput {
                place: None,
                args: d.encode(),
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::Key {
                key: gate.keystore.public(&owner_key).expect("pub"),
                signature: gate
                    .keystore
                    .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                    .expect("sig"),
            },
            for_whom: None,
            place: world,
        };
        assert!(matches!(gate.call(install_req, t), CallAnswer::Done { .. }));
        seq += 10;
        let _ = gate.tick(at(seq), TickBudget::default());
        let owner_p = gate.folded.owners()[0];

        let admit = |gate: &mut Gate, seq: &mut u64, kind: PersonKind, label: &str| -> PersonId {
            let out = call_owner_settled(
                gate,
                owner_key,
                seq,
                INVITE,
                &InviteArgs {
                    kind,
                    label: label.into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                },
                world,
            );
            let invited: Invited = postcard::from_bytes(&out).expect("invited");
            call_owner_settled(
                gate,
                owner_key,
                seq,
                ACCEPT,
                &InvitationArgs {
                    invitation: invited.invitation,
                },
                world,
            );
            if kind == PersonKind::Agent {
                let machine = MachineId(gate.machine());
                call_owner_settled(
                    gate,
                    owner_key,
                    seq,
                    NAME_AGENT,
                    &AgentNamed {
                        agent: invited.person,
                        machine,
                        moved_from: None,
                    },
                    world,
                );
            }
            invited.person
        };

        let carrier_p = admit(&mut gate, &mut seq, PersonKind::Human, "carrier");
        let runner_p = admit(&mut gate, &mut seq, PersonKind::Agent, "agent-runner");
        // Admit AI Owner with its own enrolled key so MAKE_OWNER succeeds.
        let ai_owner_p = {
            let out = call_owner_settled(
                &mut gate,
                owner_key,
                &mut seq,
                INVITE,
                &InviteArgs {
                    kind: PersonKind::Agent,
                    label: "ai-owner".into(),
                    lasts: 60_000,
                    by_link: true,
                    asks_account: false,
                },
                world,
            );
            let handed: HandedValue = postcard::from_bytes(&out).expect("handed invite");
            let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
            let secret: [u8; 32] = handed.value.as_slice().try_into().expect("invite secret");
            let mut keys = Keystore::in_memory();
            let key = keys.generate();
            seq += 10;
            let ans = accept_on_own_proof(
                &mut gate,
                &keys,
                &key,
                invited.invitation,
                secret,
                "ai-owner",
                world,
                at(seq),
            )
            .expect("accept_on_own_proof");
            assert!(
                matches!(ans, CallAnswer::Done { .. }),
                "join failed: {ans:?}"
            );
            let machine = MachineId(gate.machine());
            call_owner_settled(
                &mut gate,
                owner_key,
                &mut seq,
                NAME_AGENT,
                &AgentNamed {
                    agent: invited.person,
                    machine,
                    moved_from: None,
                },
                world,
            );
            invited.person
        };
        call_owner_settled(
            &mut gate,
            owner_key,
            &mut seq,
            MAKE_OWNER,
            &Holder::person(ai_owner_p),
            world,
        );
        call_owner_settled(
            &mut gate,
            owner_key,
            &mut seq,
            GIVE,
            &Give::new(
                Holder::person(runner_p),
                None,
                [V_PLAIN].into_iter().collect(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
            world,
        );

        let apply_as = |gate: &mut Gate, seq: &mut u64, who: Id, batch: Batch| {
            *seq += 10;
            let stamp = Stamp {
                who,
                when: Moment(*seq),
                basis: tid(&format!("ob-apply-{}", *seq)),
                machine: gate.machine,
            };
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(batch, &stamp))
                .expect("apply batch");
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        };

        // Everyone has NeverAsk on OUTBOUND_SEND so `V_OUTBOUND`'s own base decision is Go
        // without `carrier_p`; `carrier_p` keeps AlwaysAsk for REVERSIBLE_WORK and OUTBOUND_SEND
        // under strictest-wins composition; `runner_p` has NeverAsk on REVERSIBLE_WORK.
        let mut mode_batch = Batch::new();
        for (class_name, whom, mode) in [
            (
                classes::REVERSIBLE_WORK,
                Whom::Person(carrier_p),
                Mode::AlwaysAsk,
            ),
            (
                classes::OUTBOUND_SEND,
                Whom::Person(carrier_p),
                Mode::AlwaysAsk,
            ),
            (classes::OUTBOUND_SEND, Whom::Everyone, Mode::NeverAsk),
            (
                classes::REVERSIBLE_WORK,
                Whom::Person(runner_p),
                Mode::NeverAsk,
            ),
        ] {
            let row = ModeRow {
                id: mode_row_id(
                    &Subject::Class(class_name.clone()),
                    &Reach::Vault,
                    &whom,
                    &Author::PolicyHolder(owner_p),
                ),
                about: Subject::Class(class_name),
                at: Reach::Vault,
                whom,
                mode,
                author: Author::PolicyHolder(owner_p),
            };
            mode_batch = mode_batch.put(Draft::of(
                mode_row_key(row.id),
                core_checkin::KIND_MODE_ROW,
                world,
                &row,
            ));
        }
        apply_as(&mut gate, &mut seq, owner_p.0, mode_batch);

        // Control: stamp the bookkeeping row as `owner_p` (not AlwaysAsk on OUTBOUND_SEND) and
        // prove `V_OUTBOUND`'s own base decision inside `Origin::Outcome` is Go without `carrier_p`.
        apply_as(
            &mut gate,
            &mut seq,
            owner_p.0,
            Batch::new().put(Draft::of(book_key.clone(), BOOK_TABLE, world, &41u64)),
        );
        seq += 10;
        let outcome_outbound_control = run_clearing(
            &mut gate,
            CallReq {
                call: CallId::of(&[b"outcome-outbound-control"]),
                verb: V_ON_OUTCOME,
                input: ActInput {
                    args: b"outbound".to_vec(),
                    ..ActInput::default()
                }
                .encode(),
                presented: Presented::OneMachine,
                for_whom: None,
                place: world,
            },
            Origin::Outcome { pack: OPACK },
            Vec::new(),
            at(seq),
        );
        match outcome_outbound_control {
            CallAnswer::Done { output, .. } => assert_eq!(output, b"answered"),
            other => panic!(
                "OUTBOUND_SEND inside Origin::Outcome must go without carrier_p, got {other:?}"
            ),
        }

        // Overwrite the bookkeeping row stamped as `carrier_p` (just like `rec-rent.book`).
        apply_as(
            &mut gate,
            &mut seq,
            carrier_p.0,
            Batch::new().put(Draft::of(book_key.clone(), BOOK_TABLE, world, &42u64)),
        );
        let book_ver = gate
            .store
            .snapshot()
            .get(&book_key)
            .expect("book row stored")
            .version();

        // 1. REAL Origin::Outcome -> reversible StandingGrant port fill succeeds without holding.
        seq += 10;
        let outcome_ok = run_clearing(
            &mut gate,
            CallReq {
                call: CallId::of(&[b"outcome-bookkeep"]),
                verb: V_ON_OUTCOME,
                input: ActInput {
                    args: b"bookkeep".to_vec(),
                    ..ActInput::default()
                }
                .encode(),
                presented: Presented::OneMachine,
                for_whom: None,
                place: world,
            },
            Origin::Outcome { pack: OPACK },
            Vec::new(),
            at(seq),
        );
        match outcome_ok {
            CallAnswer::Done { output, .. } => assert_eq!(output, b"answered"),
            other => {
                panic!("Origin::Outcome standing-grant bookkeeping must succeed, got {other:?}")
            }
        }

        // 2. REAL Origin::Outcome -> OUTBOUND_SEND port fill (facts.standing_grant == false)
        //    with the same carrier-stamped row MUST STILL hold.
        seq += 10;
        let outcome_outbound = run_clearing(
            &mut gate,
            CallReq {
                call: CallId::of(&[b"outcome-outbound"]),
                verb: V_ON_OUTCOME,
                input: ActInput {
                    args: b"outbound".to_vec(),
                    ..ActInput::default()
                }
                .encode(),
                presented: Presented::OneMachine,
                for_whom: None,
                place: world,
            },
            Origin::Outcome { pack: OPACK },
            Vec::new(),
            at(seq),
        );
        match outcome_outbound {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, Name::new("outcomebook.port_held"));
            }
            other => panic!("OUTBOUND_SEND inside Origin::Outcome must hold, got {other:?}"),
        }

        // 3. Non-outcome pack own work (`in_outcome: false`, `inside_own_work: true`,
        //    `facts.standing_grant == true`) with the same carrier-stamped row MUST STILL hold.
        seq += 10;
        let read = gate.read_state(at(seq));
        let pack_h = judge::pack_holder(&OPACK);
        let nested_pack_origin = Origin::Nested {
            outer: CallId::of(&[b"outer-pack-work"]),
            chain: vec![pack_h],
            fills: None,
            in_fill: 0,
            audience: Vec::new(),
            bound: Vec::new(),
            read: vec![(book_key.clone(), book_ver)],
            carried: None,
            ordinal: 0,
        };
        let pack_actor = ProvedActor::Carried {
            outer: CallId::of(&[b"outer-pack-work"]),
            first: pack_h,
            chain: vec![pack_h],
            owner_grade: false,
            sign_in_alone: false,
        };

        let mut non_outcome_flight = make_flight(
            &read,
            &V_PLAIN,
            nested_pack_origin.clone(),
            pack_actor.clone(),
            world,
        );
        non_outcome_flight.from_outer = FromOuter {
            inside_own_work: true,
            in_outcome: false,
            ..FromOuter::default()
        };
        let non_outcome_judged =
            judge_flight(&gate, &read, &non_outcome_flight, true).expect("judge non-outcome");
        match non_outcome_judged.wait {
            Waits::Ask { plan, .. } => {
                assert_eq!(plan.mode, Mode::AlwaysAsk);
                assert_eq!(plan.silence, Silence::Hold);
            }
            other => panic!("non-outcome pack work must still hold on carrier, got {other:?}"),
        }

        // 4. Hearing-attached rows (`heard_rows: Some(...)`) MUST STILL hold even if `in_outcome`
        //    and `inside_own_work` are true.
        let mut heard_flight = make_flight(&read, &V_PLAIN, nested_pack_origin, pack_actor, world);
        heard_flight.from_outer = FromOuter {
            inside_own_work: true,
            in_outcome: true,
            heard_rows: Some(Arc::new(Vec::new())),
            ..FromOuter::default()
        };
        let heard_judged = judge_flight(&gate, &read, &heard_flight, true).expect("judge heard");
        match heard_judged.wait {
            Waits::Ask { plan, .. } => {
                assert_eq!(plan.mode, Mode::AlwaysAsk);
                assert_eq!(plan.silence, Silence::Hold);
            }
            other => panic!("heard_rows.is_some() must still hold on carrier, got {other:?}"),
        }

        // 5. Direct nested pack call by a human Owner (`owner_grade: true`, `carried: None`) goes,
        //    while AI Owner (`PersonKind::Agent`) and non-Owner agent runner still hold on carrier.
        let nested_for = |person: PersonId, owner_grade: bool| -> Flight {
            let chain = vec![Holder::person(person), pack_h];
            let origin = Origin::Nested {
                outer: CallId::of(&[b"outer-person"]),
                chain: chain.clone(),
                fills: None,
                in_fill: 0,
                audience: Vec::new(),
                bound: Vec::new(),
                read: vec![(book_key.clone(), book_ver)],
                carried: None,
                ordinal: 0,
            };
            let actor = ProvedActor::Carried {
                outer: CallId::of(&[b"outer-person"]),
                first: Holder::person(person),
                chain,
                owner_grade,
                sign_in_alone: false,
            };
            make_flight(&read, &V_PLAIN, origin, actor, world)
        };

        let owner_nested = nested_for(owner_p, true);
        let owner_judged = judge_flight(&gate, &read, &owner_nested, true).expect("judge owner");
        assert!(
            matches!(owner_judged.wait, Waits::Go(_)),
            "human Owner direct nested call must not be held by carrier, got {:?}",
            owner_judged.wait
        );

        for (label, person, grade) in [
            ("ai-owner", ai_owner_p, true),
            ("agent-runner", runner_p, false),
        ] {
            let f = nested_for(person, grade);
            let j = judge_flight(&gate, &read, &f, true).expect("judge agent");
            match j.wait {
                Waits::Ask { plan, .. } => {
                    assert_eq!(plan.mode, Mode::AlwaysAsk, "{label}");
                    assert_eq!(plan.silence, Silence::Hold, "{label}");
                }
                other => panic!("{label} nested call must still hold on carrier, got {other:?}"),
            }
        }
    }

    #[test]
    fn p10_hearing_spawned_job_preserves_heard_rows_contributors_in_checkin_and_nested_calls() {
        use crate::call::held::FrozenOrigin;
        use crate::call::{Flight, judge_flight_or_shortfall, run_body_with_input};
        use crate::core_body::part_a::scope::{ADD_TO_ROOM, MAKE_ROOM, Nothing, RoomAdd};
        use crate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
        use crate::judge::{ProvedActor, Waits};
        use crate::tick::{CoreCommit, land};
        use core_checkin::{
            Author, ContributorKind, Mode, ModeRow, Silence, Subject, Whom, classes, mode_row_id,
        };
        use core_decls::grant::powers;
        use core_decls::schedule::{JobDecl, When};
        use core_pack_api::{Callers, HeardChanges, InnerCall};
        use core_rows::conversation::{
            ConversationBody, ConversationId, SessionBody, SessionId, TABLE_CONVERSATION,
            TABLE_SESSION, TABLE_TURN, TurnBody, TurnId, Within, conversation_key, session_key,
            turn_key,
        };
        use core_rows::scope::{Axis, level};
        use core_rows::store::{Batch, Draft, Expected, RowKey};
        use core_scope::log::History;
        use std::sync::{Arc, Mutex};

        const HPACK: Name = Name::new("p10hearjob");
        const H_HEAR: Name = Name::new("p10hearjob.hear");
        const H_JOB: Name = Name::new("p10hearjob.job");
        const H_INNER: Name = Name::new("p10hearjob.inner");
        const H_FORM: Name = Name::new("p10hearjob.form");
        const H_EFF: Name = Name::new("p10hearjob.eff");

        #[derive(Default)]
        struct HearObs {
            heard_keys: Vec<RowKey>,
            nested_held: Vec<bool>,
            child_cut_batch: Option<Batch>,
        }

        struct HearJobBody {
            pin: Pin,
            obs: Arc<Mutex<HearObs>>,
            child_cut_req: Arc<Mutex<Option<(ReadState, WorkId, Id, PersonId, PersonId)>>>,
        }

        impl CompiledBody for HearJobBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }

            fn call(
                &self,
                name: &Name,
                cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == H_HEAR {
                    let heard = HeardChanges::read(input)?;
                    let mut obs = self.obs.lock().unwrap();
                    for ch in heard.changes {
                        if view.get(&ch.key).is_some() {
                            obs.heard_keys.push(ch.key);
                        }
                    }
                    return Ok(Answer::default());
                }
                if *name == H_JOB {
                    let inner_res = core.call_verb(&H_INNER, &ActInput::default().encode());
                    let was_held = match inner_res {
                        InnerCall::Held(_) => true,
                        InnerCall::Done(_) => false,
                        other => panic!("unexpected H_INNER result: {other:?}"),
                    };
                    self.obs.lock().unwrap().nested_held.push(was_held);

                    // Invoke real `open_cut` while `GateCalls` is active so its child `RunCutRecord`
                    // inherits contributors accumulated on this hearing-spawned job!
                    if let Some((read_snap, child_work, child_act, owner_p, runner_p)) =
                        self.child_cut_req.lock().unwrap().take()
                    {
                        let batch = open_cut(
                            &read_snap,
                            OpenCutArgs {
                                work: child_work,
                                opening_act: child_act,
                                opening_request: tid("p10-hear-child-req"),
                                pack: &HPACK,
                                work_kind: &H_JOB,
                                launch_place: cx.place,
                                starter: Holder::person(owner_p),
                                agent: runner_p.0,
                                session: None,
                                cut: RunCut::default(),
                                powers: None,
                                seat: None,
                                run_id_override: None,
                                spawn: None,
                                preserve_child_agent: false,
                                parent: None,
                                prior: None,
                                hold_ceiling: None,
                            },
                        )
                        .expect("real child open_cut inside hearing-spawned job succeeds");
                        self.obs.lock().unwrap().child_cut_batch = Some(batch);
                    }
                    return Ok(Answer::default());
                }
                if *name == H_INNER {
                    return Ok(Answer::default());
                }
                Err(Refusal::new(
                    Name::new("p10hearjob.unknown"),
                    "unknown verb",
                ))
            }

            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let mut decl = Declaration::new(HPACK, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.hears = vec![TABLE_TURN];
        decl.effects = vec![EffectDecl {
            name: H_EFF,
            guarded: false,
        }];
        decl.verbs = vec![
            VerbDecl {
                callers: Callers::CoreOnly,
                ..VerbDecl::write(
                    H_HEAR,
                    H_FORM,
                    H_FORM,
                    classes::STANDING_GRANT_WORK,
                    Undo::Unstated,
                    &[H_EFF],
                )
            },
            VerbDecl::write(
                H_JOB,
                H_FORM,
                H_FORM,
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[H_EFF],
            ),
            VerbDecl::write(
                H_INNER,
                H_FORM,
                H_FORM,
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[H_EFF],
            ),
        ];
        decl.jobs = vec![
            JobDecl::hearing(H_HEAR).under_power(H_HEAR),
            JobDecl::new(H_JOB, When::PerArming).under_power(H_JOB),
        ];
        decl.grant_asked
            .powers
            .extend([H_HEAR, H_JOB, H_INNER, powers::READ]);

        let obs = Arc::new(Mutex::new(HearObs::default()));
        let child_cut_req = Arc::new(Mutex::new(None));
        let body = Arc::new(HearJobBody {
            pin: decl.pin(),
            obs: obs.clone(),
            child_cut_req: child_cut_req.clone(),
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_p = gate.folded.owners()[0];
        let mut seq = 1_100u64;

        let owner_call = |gate: &mut Gate,
                          seq: &mut u64,
                          verb: Name,
                          place: Place,
                          input: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = at(*seq);
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place,
            };
            gate.call(req, t)
        };

        // Install pack and initialize hearing cursor.
        let inst = owner_call(
            &mut gate,
            &mut seq,
            core_pack::verbs::INSTALL,
            vault_place(),
            ActInput {
                args: decl.encode(),
                ..ActInput::default()
            },
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        for _ in 0..2 {
            seq += 10;
            gate.tick(at(seq), TickBudget::default());
        }

        // Admit `guest_p` (Human) and `runner_p` (Agent).
        let admit = |gate: &mut Gate, seq: &mut u64, kind: PersonKind, label: &str| -> PersonId {
            let out = match owner_call(
                gate,
                seq,
                INVITE,
                vault_place(),
                ActInput {
                    args: postcard::to_allocvec(&InviteArgs {
                        kind,
                        label: label.into(),
                        lasts: 60_000,
                        by_link: false,
                        asks_account: false,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("invite {label}: {other:?}"),
            };
            let inv: Invited = postcard::from_bytes(&out).expect("invited");
            let acc = owner_call(
                gate,
                seq,
                ACCEPT,
                vault_place(),
                ActInput {
                    args: postcard::to_allocvec(&InvitationArgs {
                        invitation: inv.invitation,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(acc, CallAnswer::Done { .. }),
                "accept {label}: {acc:?}"
            );
            inv.person
        };
        let guest_p = admit(&mut gate, &mut seq, PersonKind::Human, "hear-guest");
        let runner_p = admit(&mut gate, &mut seq, PersonKind::Agent, "hear-runner");

        // Configure Check-in on `REVERSIBLE_WORK`: NeverAsk for Everyone, AlwaysAsk for `guest_p`.
        // Thus pack jobs / nested calls go without asking when NO guest contributor is present,
        // and MUST ask/hold under `scope.contributor_basis = "contributors"` whenever `guest_p`
        // is recorded as a contributor!
        let put_mode = |gate: &mut Gate, seq: &mut u64, whom: Whom, mode: Mode| {
            let author = Author::PolicyHolder(owner_p);
            let about = Subject::Class(classes::REVERSIBLE_WORK);
            let row = ModeRow {
                id: mode_row_id(&about, &Reach::Vault, &whom, &author),
                about,
                at: Reach::Vault,
                whom,
                mode,
                author,
            };
            let ans = owner_call(
                gate,
                seq,
                WRITE_MODE_ROW,
                vault_place(),
                ActInput {
                    args: postcard::to_allocvec(&ModeChange::Put(row)).unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(ans, CallAnswer::Done { .. }),
                "write_mode_row: {ans:?}"
            );
        };
        put_mode(&mut gate, &mut seq, Whom::Everyone, Mode::NeverAsk);
        put_mode(&mut gate, &mut seq, Whom::Person(guest_p), Mode::AlwaysAsk);

        // Create room with `[owner_p, guest_p]` and commit a guest-authored `TABLE_TURN` row.
        let whole = vault_place();
        let room_place = Place {
            relationship: Axis::One(tid("p10-hear-room-place")),
            ..whole
        };
        let mk_out = match owner_call(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("make_room: {other:?}"),
        };
        let room_id: Id = postcard::from_bytes(&mk_out).expect("room id");
        let add_guest = owner_call(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&RoomAdd {
                    room: room_id,
                    who: guest_p.0,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(add_guest, CallAnswer::Done { .. }),
            "add guest: {add_guest:?}"
        );

        seq += 10;
        let conv_id = ConversationId::of(&[b"p10-hear-conv", &room_id.to_stored()]);
        let conv_key = conversation_key(conv_id);
        let sess_id = SessionId::of(&[b"p10-hear-sess"]);
        let sess_key = session_key(conv_id, sess_id);
        let turn_id = TurnId::of(&[b"p10-hear-turn"]);
        let t_key = turn_key(conv_id, turn_id);
        let turn_batch = Batch::new()
            .expect(conv_key.clone(), Expected::Absent)
            .put(
                Draft::in_form(
                    conv_key,
                    TABLE_CONVERSATION,
                    room_place,
                    &ConversationBody {
                        person: guest_p.0,
                        at: Moment(seq),
                        level: level::PUBLIC,
                        within: Some(Within::Room(room_id)),
                        kept: Vec::new(),
                    },
                )
                .unwrap(),
            )
            .expect(sess_key.clone(), Expected::Absent)
            .put(
                Draft::in_form(
                    sess_key,
                    TABLE_SESSION,
                    room_place,
                    &SessionBody {
                        conversation: conv_id,
                        at: Moment(seq),
                        anchor: None,
                        seated: None,
                        level: level::PRIVATE,
                        kept: Vec::new(),
                    },
                )
                .unwrap(),
            )
            .expect(t_key.clone(), Expected::Absent)
            .put(
                Draft::in_form(
                    t_key.clone(),
                    TABLE_TURN,
                    room_place,
                    &TurnBody {
                        conversation: conv_id,
                        session: sess_id,
                        author: guest_p.0,
                        at: Moment(seq),
                        follows: None,
                        thread: None,
                        text: "guest steering prompt".into(),
                        level: level::PRIVATE,
                        kept: Vec::new(),
                    },
                )
                .unwrap(),
            );
        let mut turn_commit =
            CoreCommit::new(&gate, Name::new("test.p10_turn"), b"guest-turn").batch(turn_batch);
        turn_commit.actor = Holder::person(guest_p);
        turn_commit.place = room_place;
        land(&mut gate, turn_commit, at(seq)).expect("guest turn lands");

        // Fire the REAL hearing via `gate.tick` and confirm `H_HEAR` heard the guest-authored turn!
        for _ in 0..3 {
            seq += 10;
            gate.tick(at(seq), TickBudget::default());
        }
        assert!(
            obs.lock().unwrap().heard_keys.contains(&t_key),
            "real hearing must fire on guest-authored turn row"
        );

        // Build deferred `Origin::Job` carrying `heard_rows` in `FrozenOrigin` and restore it via
        // `FromOuter::of_row_in(&frozen, &read)` so `f.heard == None` while
        // `f.from_outer.heard_rows == Some([guest_heard_row])`.
        seq += 10;
        let read = gate.read_state(at(seq));
        let turn_row = read.snapshot.get(&t_key).expect("guest turn in snapshot");
        let heard_row = core_gate_read::types::HeardRow::of_kept(&read, &t_key, &turn_row)
            .expect("guest turn builds real HeardRow");
        assert_eq!(heard_row.writer, guest_p.0);

        let job_origin = Origin::Job {
            pack: HPACK,
            job: H_JOB,
            work: tid("p10-hear-spawned-job-work"),
        };
        let frozen = FrozenOrigin::freeze(&job_origin).with_heard_rows(Some(&[heard_row]));
        let restored_outer = FromOuter::of_row_in(&frozen, &read);
        assert!(
            restored_outer
                .heard_rows
                .as_ref()
                .is_some_and(|rows| rows.len() == 1 && rows[0].writer == guest_p.0),
            "FromOuter::of_row_in must restore guest HeardRow from FrozenOrigin"
        );

        let job_verb_row = read.verbs.get(&H_JOB).expect("H_JOB verb row").clone();
        let make_job_flight = |call_tag: &str, from_outer: FromOuter| Flight {
            call: CallId(tid(call_tag)),
            row: job_verb_row.clone(),
            origin: frozen.thaw(),
            actor: ProvedActor::Pack(HPACK),
            request: tid(call_tag),
            input: ActInput::default().encode(),
            place: whole,
            for_whom: None,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer,
            heard: None,
            hooks_floor: None,
        };

        // (a) Control job WITHOUT `from_outer.heard_rows` gets `Waits::Go`.
        let ctrl_flight = make_job_flight("p10-hear-ctrl-job", FromOuter::default());
        let ctrl_judged = judge_flight_or_shortfall(&gate, &read, &ctrl_flight, true)
            .ok()
            .expect("control job judges cleanly");
        assert!(
            matches!(ctrl_judged.wait, Waits::Go(_)),
            "control job without heard_rows must Go, got {:?}",
            ctrl_judged.wait
        );

        // (a) Hearing-spawned `Origin::Job` with `f.heard == None` and `f.from_outer.heard_rows`
        //     populated MUST include guest `TurnAuthor` contributor and ASK/HOLD under
        //     `scope.contributor_basis = "contributors"`!
        let job_flight = make_job_flight("p10-hear-spawned-job", restored_outer);
        assert!(job_flight.heard.is_none());
        let job_judged_wait = judge_flight_or_shortfall(&gate, &read, &job_flight, true)
            .ok()
            .expect("hearing-spawned job judges cleanly");
        match &job_judged_wait.wait {
            Waits::Ask { plan, .. } => {
                assert_eq!(plan.mode, Mode::AlwaysAsk);
                assert_eq!(plan.silence, Silence::Hold);
            }
            other => panic!(
                "hearing-spawned Origin::Job carrying from_outer.heard_rows must Ask/Hold on guest TurnAuthor contributor, got {other:?}"
            ),
        }

        // (b) Control execution: nested `H_INNER` returns `InnerCall::Done` when no `heard_rows`.
        let ctrl_exec_judged = judge_flight_or_shortfall(&gate, &read, &ctrl_flight, false)
            .ok()
            .expect("control exec judged");
        run_body_with_input(
            &mut gate,
            &ctrl_flight,
            &ctrl_exec_judged,
            at(seq),
            &ctrl_flight.input,
        )
        .expect("control job body runs");
        assert_eq!(
            obs.lock().unwrap().nested_held,
            vec![false],
            "control job without guest contributor must let nested H_INNER finish Done"
        );

        // (b) Hearing-spawned job execution (`f.heard == None`, `f.from_outer.heard_rows` set):
        //     - `GateCalls` records guest `TurnAuthor` from `f.effective_heard_rows()`,
        //     - `prepare_inner_act` propagates `contributors` into nested `H_INNER` -> `InnerCall::Held`!
        //     - real child `open_cut` invoked while `GateCalls` is active inherits guest `TurnAuthor`!
        seq += 10;
        let read_exec = gate.read_state(at(seq));
        let child_work = WorkId(tid("p10-hear-child-work"));
        let child_act = tid("p10-hear-child-act");
        *child_cut_req.lock().unwrap() = Some((
            gate.read_state(at(seq)),
            child_work,
            child_act,
            owner_p,
            runner_p,
        ));
        let job_exec_judged = judge_flight_or_shortfall(&gate, &read_exec, &job_flight, false)
            .ok()
            .expect("hearing-spawned job exec judged");
        run_body_with_input(
            &mut gate,
            &job_flight,
            &job_exec_judged,
            at(seq),
            &job_flight.input,
        )
        .expect("hearing-spawned job body runs");

        assert_eq!(
            obs.lock().unwrap().nested_held,
            vec![false, true],
            "hearing-spawned job must propagate guest TurnAuthor contributor into nested H_INNER Check-in (InnerCall::Held)"
        );

        let child_batch = obs
            .lock()
            .unwrap()
            .child_cut_batch
            .take()
            .expect("child open_cut batch must be produced inside executing job");
        let mut child_commit =
            CoreCommit::new(&gate, Name::new("test.p10_hear_child_cut"), b"child-cut")
                .batch(child_batch);
        child_commit.actor = Holder::person(owner_p);
        land(&mut gate, child_commit, at(seq + 5)).expect("child open_cut batch lands");

        let child_ref = RunCutRef {
            work: child_work.0,
            opening_act: child_act,
            binding: binding_id(child_work, child_act),
        };
        let child_rec = read_verified_record(&gate.store.snapshot(), &child_ref)
            .expect("child RunCutRecord verifies");
        assert!(
            child_rec
                .contributors
                .contributors
                .iter()
                .any(|c| c.person == guest_p.0 && c.kind == ContributorKind::TurnAuthor),
            "child open_cut from hearing-spawned job must inherit guest TurnAuthor contributor, got {:?}",
            child_rec.contributors
        );
    }

    #[test]
    fn run_cut_requires_read_sight_and_readers_cover_place_enforce_cut_places_and_frozen_readers() {
        use crate::call::{Flight, judge_flight_or_shortfall, required_power, run_body_with_input};
        use crate::tick::{CoreCommit, land};
        use core_decls::grant::powers;
        use core_pack_api::{PowerRequirement, PowerSelect, VerbMark};
        use core_rows::scope::Axis;
        use std::sync::{Arc, Mutex};

        const SPACK: Name = Name::new("runcutsight");
        const V_SIGHT: Name = Name::new("runcutsight.sight");
        const V_FACT_PLAIN: Name = Name::new("runcutsight.fact_plain");
        const V_FACT_SIGHT: Name = Name::new("runcutsight.fact_sight");
        const V_SELECT: Name = Name::new("runcutsight.select");
        const S_FORM: Name = Name::new("runcutsight.form");

        let world = Place::whole_world(tid("sight-world"));
        let alpha = Place {
            facet: Axis::One(tid("sight-alpha")),
            ..world
        };
        let beta = Place {
            facet: Axis::One(tid("sight-beta")),
            ..world
        };

        #[derive(Default)]
        struct SightObs {
            port_cover: Vec<(bool, bool)>,
            selector_fact_plain: Vec<Option<(bool, bool)>>,
            selector_fact_sight: Vec<bool>,
        }

        struct SightBody {
            pin: Pin,
            alpha: Place,
            beta: Place,
            obs: Arc<Mutex<SightObs>>,
        }

        impl CompiledBody for SightBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }

            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                _view: &dyn View,
                _input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == V_SIGHT {
                    let cov = (
                        core.readers_cover_place(&self.alpha),
                        core.readers_cover_place(&self.beta),
                    );
                    self.obs.lock().unwrap().port_cover.push(cov);
                    return Ok(Answer::default());
                }
                if *name == V_FACT_PLAIN {
                    let cov = [
                        u8::from(core.readers_cover_place(&self.alpha)),
                        u8::from(core.readers_cover_place(&self.beta)),
                    ];
                    return Ok(Answer {
                        output: cov.to_vec(),
                        ..Answer::default()
                    });
                }
                if *name == V_FACT_SIGHT {
                    return Ok(Answer {
                        output: vec![1],
                        ..Answer::default()
                    });
                }
                if *name == V_SELECT {
                    return Ok(Answer::default());
                }
                Err(Refusal::new(
                    Name::new("runcutsight.unknown"),
                    "unknown verb",
                ))
            }

            fn select_power(
                &self,
                name: &Name,
                _cx: &ActContext,
                _view: &dyn View,
                _input: &[u8],
                pick: &dyn PowerSelect,
            ) -> Result<PowerRequirement, Refusal> {
                if *name == V_SELECT {
                    let plain = pick.read_declared_fact(&V_FACT_PLAIN, &[]).map(|res| {
                        let (bytes, _) = res.expect("fact_plain read succeeds");
                        (bytes[0] != 0, bytes[1] != 0)
                    });
                    let sight_ok = pick.read_declared_fact(&V_FACT_SIGHT, &[]).is_some();
                    let mut obs = self.obs.lock().unwrap();
                    obs.selector_fact_plain.push(plain);
                    obs.selector_fact_sight.push(sight_ok);
                }
                Ok(PowerRequirement::act_power())
            }

            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let mut decl = Declaration::new(SPACK, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.verbs = vec![
            VerbDecl::read(V_SIGHT, S_FORM, S_FORM),
            VerbDecl::read(V_FACT_PLAIN, S_FORM, S_FORM),
            VerbDecl::read(V_FACT_SIGHT, S_FORM, S_FORM),
            VerbDecl::read(V_SELECT, S_FORM, S_FORM),
        ];
        decl.verb_marks = vec![
            (V_SIGHT, VerbMark::RequiresReadSight),
            (V_FACT_SIGHT, VerbMark::RequiresReadSight),
        ];
        decl.act_powers = vec![ActPowerDecl::open(V_SELECT)];

        let obs = Arc::new(Mutex::new(SightObs::default()));
        let body = Arc::new(SightBody {
            pin: decl.pin(),
            alpha,
            beta,
            obs: obs.clone(),
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_p = gate.folded.owners()[0];
        let mut seq = 1_100u64;

        // Install pack.
        seq += 10;
        let t = at(seq);
        let install_cid = CallId::of(&[b"runcutsight-install"]);
        let msg = gate.challenge_for(install_cid, t).message();
        let inst = gate.call(
            CallReq {
                call: install_cid,
                verb: core_pack::verbs::INSTALL,
                input: ActInput {
                    args: decl.encode(),
                    ..ActInput::default()
                }
                .encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place: vault_place(),
            },
            t,
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        for _ in 0..2 {
            seq += 10;
            gate.tick(at(seq), TickBudget::default());
        }

        let admit_agent = |gate: &mut Gate, seq: &mut u64, label: &str| -> PersonId {
            let out = call_owner_settled(
                gate,
                owner_key,
                seq,
                INVITE,
                &InviteArgs {
                    kind: PersonKind::Agent,
                    label: label.into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                },
                vault_place(),
            );
            let invited: Invited = postcard::from_bytes(&out).expect("invited");
            call_owner_settled(
                gate,
                owner_key,
                seq,
                ACCEPT,
                &InvitationArgs {
                    invitation: invited.invitation,
                },
                vault_place(),
            );
            let machine = MachineId(gate.machine());
            call_owner_settled(
                gate,
                owner_key,
                seq,
                NAME_AGENT,
                &AgentNamed {
                    agent: invited.person,
                    machine,
                    moved_from: None,
                },
                vault_place(),
            );
            invited.person
        };

        let give_powers =
            |gate: &mut Gate, seq: &mut u64, person: PersonId, granted: &[Name], reach: Reach| {
                call_owner_settled(
                    gate,
                    owner_key,
                    seq,
                    GIVE,
                    &Give::new(
                        Holder::person(person),
                        None,
                        granted.iter().cloned().collect(),
                        reach,
                        GrantKind::Ordinary,
                    ),
                    vault_place(),
                );
            };

        let select_act_power = act_power_name(V_SELECT.as_str()).expect("select act power");
        let verb_powers = [
            V_SIGHT,
            V_FACT_PLAIN,
            V_FACT_SIGHT,
            V_SELECT,
            select_act_power,
        ];

        let nested_flight = |read: &ReadState,
                             tag: &str,
                             verb: &Name,
                             agent: PersonId,
                             place: Place,
                             cut_ref: Option<RunCutRef>|
         -> Flight {
            let agent_h = Holder::person(agent);
            let origin = Origin::Nested {
                outer: CallId(tid(tag)),
                chain: vec![agent_h],
                fills: None,
                in_fill: 0,
                audience: Vec::new(),
                bound: Vec::new(),
                read: Vec::new(),
                carried: None,
                ordinal: 0,
            };
            let mut f = make_flight(read, verb, origin, carried_actor(agent_h), place);
            f.call = CallId(tid(tag));
            f.request = tid(tag);
            f.from_outer.run_cut = cut_ref;
            f
        };

        let open_running_cut = |gate: &mut Gate,
                                seq: &mut u64,
                                label: &str,
                                agent: PersonId,
                                launch_place: Place,
                                cut: RunCut|
         -> RunCutRef {
            *seq += 10;
            let t = at(*seq);
            let read = gate.read_state(t);
            let opening_act = tid(&format!("act-{label}"));
            let work = core_run::pack_work_id(&SPACK, &V_SIGHT, label.as_bytes());
            let binding = binding_id(work, opening_act);
            let here = crate::open::run_here(gate, t);
            let cut_batch = open_cut(
                &read,
                OpenCutArgs {
                    work,
                    opening_act,
                    opening_request: tid(&format!("req-{label}")),
                    pack: &SPACK,
                    work_kind: &V_SIGHT,
                    launch_place,
                    starter: Holder::person(owner_p),
                    agent: agent.0,
                    session: None,
                    cut,
                    powers: None,
                    seat: None,
                    run_id_override: None,
                    spawn: None,
                    preserve_child_agent: false,
                    parent: None,
                    prior: None,
                    hold_ceiling: None,
                },
            )
            .expect("open_cut");
            let enq_batch = core_run::NewPackWork {
                pack: &SPACK,
                kind: &V_SIGHT,
                may_be_taken_again: false,
                tried_again_on: &[],
                key: label.as_bytes(),
                bytes: &[],
                place: launch_place,
                started_under: core_run::StartedUnder {
                    act: opening_act,
                    grant: None,
                },
                asker: None,
                started_by: Some(Holder::person(owner_p)),
            }
            .enqueue_about_with_cut(&read.snapshot, &here, &[], Some(binding), 60_000)
            .expect("enqueue_about_with_cut");
            let mut commit_enq = CoreCommit::new(
                gate,
                Name::new("test.sight_cut_enq"),
                format!("enq-{label}").as_bytes(),
            )
            .batch(cut_batch.and(enq_batch));
            commit_enq.actor = Holder::person(owner_p);
            commit_enq.place = launch_place;
            land(gate, commit_enq, at(*seq + 2)).expect("land cut enqueue");

            *seq += 10;
            let t2 = at(*seq);
            let snap_after = gate.store.snapshot();
            let try_id = core_run::open_try_of(&snap_after, work)
                .expect("ready try")
                .id();
            let claim_batch = core_run::claim_and_start(
                &snap_after,
                &crate::open::run_here(gate, t2),
                try_id,
                core_run::Holder::worker(MachineId(gate.machine), agent.0, gate.boot),
                60_000,
                true,
                None,
            )
            .expect("claim_and_start");
            let mut commit_start = CoreCommit::new(
                gate,
                Name::new("test.sight_cut_start"),
                format!("start-{label}").as_bytes(),
            )
            .batch(claim_batch);
            commit_start.actor = Holder::person(owner_p);
            commit_start.place = launch_place;
            land(gate, commit_start, at(*seq + 2)).expect("land cut start");

            RunCutRef {
                work: work.0,
                opening_act,
                binding,
            }
        };

        // --- Part 1: Active RunCut with `cut.places = Some({alpha})` where live readers hold
        // `memory.read` at both `alpha` and `beta` (via `world`). ---
        let agent_places = admit_agent(&mut gate, &mut seq, "agent-places");
        give_powers(
            &mut gate,
            &mut seq,
            agent_places,
            &verb_powers,
            Reach::At(world),
        );
        give_powers(
            &mut gate,
            &mut seq,
            agent_places,
            &[powers::READ],
            Reach::At(world),
        );

        let cut_ref_places = open_running_cut(
            &mut gate,
            &mut seq,
            "places",
            agent_places,
            alpha,
            RunCut {
                places: Some(BTreeSet::from([alpha])),
                ..RunCut::default()
            },
        );

        seq += 10;
        let read_a = gate.read_state(at(seq));
        let f_sight_a = nested_flight(
            &read_a,
            "sight-places-alpha",
            &V_SIGHT,
            agent_places,
            alpha,
            Some(cut_ref_places),
        );
        let j_sight_a = judge_flight_or_shortfall(&gate, &read_a, &f_sight_a, false)
            .ok()
            .expect("V_SIGHT at alpha under cut.places={alpha} succeeds");
        run_body_with_input(&mut gate, &f_sight_a, &j_sight_a, at(seq), &f_sight_a.input)
            .expect("V_SIGHT body runs under cut.places={alpha}");
        assert_eq!(
            obs.lock().unwrap().port_cover.pop(),
            Some((true, false)),
            "PortFacts::readers_cover_place must return true at alpha and false at beta under cut.places={{alpha}}"
        );

        // Selector path (`PurePowerSelect::read_declared_fact` & `ReadOnlyFactCore::readers_cover_place`)
        // under `cut.places = Some({alpha})`: at `alpha`, fact_sight is admitted and fact_plain sees (true, false).
        let f_sel_a = nested_flight(
            &read_a,
            "sel-places-alpha",
            &V_SELECT,
            agent_places,
            alpha,
            Some(cut_ref_places),
        );
        assert!(
            judge_flight_or_shortfall(&gate, &read_a, &f_sel_a, false).is_ok(),
            "V_SELECT at alpha under cut.places={{alpha}} succeeds"
        );
        assert_eq!(
            obs.lock().unwrap().selector_fact_plain.pop(),
            Some(Some((true, false)))
        );
        assert_eq!(obs.lock().unwrap().selector_fact_sight.pop(), Some(true));

        // Selector path framed at `beta` under `cut.places = Some({alpha})`:
        // `PurePowerSelect::read_declared_fact` refuses `RequiresReadSight` V_FACT_SIGHT (`None`),
        // while `ReadOnlyFactCore::readers_cover_place` still returns (true, false).
        let active_places = resolve_ref(&read_a, &cut_ref_places).expect("resolve cut_ref_places");
        let f_sel_beta_places = nested_flight(
            &read_a,
            "sel-places-beta",
            &V_SELECT,
            agent_places,
            beta,
            Some(cut_ref_places),
        );
        let v_select_decl = f_sel_beta_places.row.entry.decl.clone();
        let input_beta = judge::read_input(&v_select_decl, &f_sel_beta_places.as_request())
            .expect("read input beta");
        let _ = required_power::judge_power_for_flight(
            &gate,
            &read_a,
            &f_sel_beta_places,
            &v_select_decl,
            &input_beta,
            Some(&active_places),
        );
        assert_eq!(
            obs.lock().unwrap().selector_fact_plain.pop(),
            Some(Some((true, false)))
        );
        assert_eq!(
            obs.lock().unwrap().selector_fact_sight.pop(),
            Some(false),
            "PurePowerSelect::read_declared_fact must reject RequiresReadSight at beta under cut.places={{alpha}}"
        );

        // --- Part 2: Active RunCut with `cut.places = None` and launch-time `frozen_readers`
        // covering ONLY `alpha`; AFTER launch, live readers gain `memory.read` at `beta`! ---
        let agent_frozen = admit_agent(&mut gate, &mut seq, "agent-frozen");
        give_powers(
            &mut gate,
            &mut seq,
            agent_frozen,
            &verb_powers,
            Reach::At(world),
        );
        give_powers(
            &mut gate,
            &mut seq,
            agent_frozen,
            &[powers::READ],
            Reach::At(alpha),
        );

        let cut_ref_frozen = open_running_cut(
            &mut gate,
            &mut seq,
            "frozen",
            agent_frozen,
            world,
            RunCut::default(),
        );

        // Grant post-launch live `memory.read` at `beta`!
        give_powers(
            &mut gate,
            &mut seq,
            agent_frozen,
            &[powers::READ],
            Reach::At(beta),
        );

        seq += 10;
        let read_b = gate.read_state(at(seq));

        // Control: WITHOUT `run_cut`, post-launch live `memory.read` at `beta` lets V_SIGHT succeed
        // and `PortFacts::readers_cover_place` sees (true, true).
        let f_beta_plain = nested_flight(
            &read_b,
            "sight-frozen-ctrl-beta",
            &V_SIGHT,
            agent_frozen,
            beta,
            None,
        );
        let j_beta_plain = judge_flight_or_shortfall(&gate, &read_b, &f_beta_plain, false)
            .ok()
            .expect("control V_SIGHT at beta without run_cut succeeds");
        run_body_with_input(
            &mut gate,
            &f_beta_plain,
            &j_beta_plain,
            at(seq),
            &f_beta_plain.input,
        )
        .expect("control V_SIGHT body runs");
        assert_eq!(obs.lock().unwrap().port_cover.pop(), Some((true, true)));

        // WITH `cut_ref_frozen` (`cut.places = None`, launch-time `frozen_readers` only cover `alpha`):
        // V_SIGHT (`RequiresReadSight`) framed at `beta` MUST refuse with `grant.missing_power`!
        let f_beta_frozen = nested_flight(
            &read_b,
            "sight-frozen-beta",
            &V_SIGHT,
            agent_frozen,
            beta,
            Some(cut_ref_frozen),
        );
        match judge_flight_or_shortfall(&gate, &read_b, &f_beta_frozen, false) {
            Err(required_power::JudgePowerOutcome::Refused(r)) => {
                assert_eq!(r.word, core_grant::words::MISSING_POWER);
                assert_eq!(
                    r.why,
                    "the readers of this act lack read sight at its place"
                );
            }
            Ok(_) => panic!(
                "RequiresReadSight at beta under launch-time frozen_readers(alpha) must refuse even after post-launch memory.read grant at beta"
            ),
            Err(required_power::JudgePowerOutcome::Shortfall(s)) => {
                panic!(
                    "expected Refused(grant.missing_power), got Shortfall({:?})",
                    s.refusal
                );
            }
            Err(required_power::JudgePowerOutcome::Power(_)) => unreachable!(),
        }

        // Framed at `alpha` WITH `cut_ref_frozen`, V_SIGHT succeeds and `PortFacts::readers_cover_place`
        // still enforces launch-time `frozen_readers`: alpha=true, beta=false.
        let f_alpha_frozen = nested_flight(
            &read_b,
            "sight-frozen-alpha",
            &V_SIGHT,
            agent_frozen,
            alpha,
            Some(cut_ref_frozen),
        );
        let j_alpha_frozen = judge_flight_or_shortfall(&gate, &read_b, &f_alpha_frozen, false)
            .ok()
            .expect("V_SIGHT at alpha under frozen_readers(alpha) succeeds");
        run_body_with_input(
            &mut gate,
            &f_alpha_frozen,
            &j_alpha_frozen,
            at(seq),
            &f_alpha_frozen.input,
        )
        .expect("V_SIGHT at alpha body runs");
        assert_eq!(obs.lock().unwrap().port_cover.pop(), Some((true, false)));

        // Selector path (`PurePowerSelect::read_declared_fact` & `ReadOnlyFactCore::readers_cover_place`)
        // at `beta`: WITHOUT `run_cut` fact_sight=true & fact_plain=(true, true);
        // WITH `cut_ref_frozen` fact_sight=false & fact_plain=(true, false).
        let f_sel_ctrl = nested_flight(
            &read_b,
            "sel-frozen-ctrl-beta",
            &V_SELECT,
            agent_frozen,
            beta,
            None,
        );
        assert!(judge_flight_or_shortfall(&gate, &read_b, &f_sel_ctrl, false).is_ok());
        assert_eq!(
            obs.lock().unwrap().selector_fact_plain.pop(),
            Some(Some((true, true)))
        );
        assert_eq!(obs.lock().unwrap().selector_fact_sight.pop(), Some(true));

        let f_sel_frozen = nested_flight(
            &read_b,
            "sel-frozen-beta",
            &V_SELECT,
            agent_frozen,
            beta,
            Some(cut_ref_frozen),
        );
        assert!(judge_flight_or_shortfall(&gate, &read_b, &f_sel_frozen, false).is_ok());
        assert_eq!(
            obs.lock().unwrap().selector_fact_plain.pop(),
            Some(Some((true, false))),
            "ReadOnlyFactCore::readers_cover_place must enforce launch-time frozen_readers"
        );
        assert_eq!(
            obs.lock().unwrap().selector_fact_sight.pop(),
            Some(false),
            "PurePowerSelect::read_declared_fact must reject RequiresReadSight at beta under launch-time frozen_readers(alpha)"
        );
    }
    const SEAT_PACK: Name = Name::new("seat");
    const SEAT_READ: Name = Name::new("seat.read");
    const MODEL_PACK: Name = Name::new("model");
    const MODEL_SLOT_SERVE: Name = Name::new("model.slot.serve");
    const MODEL_OFFERS: Name = Name::new("model.offers");
    const MODEL_GENERATE: Name = Name::new("model.generate");
    const MODEL_FX_ROWS: Name = Name::new("model.rows");
    const WIREFILL_PACK: Name = Name::new("wirefill");
    const WIREFILL_SERVE: Name = Name::new("wirefill.serve");
    const WIREFILL_FX_ROWS: Name = Name::new("wirefill.rows");

    struct SeatInnerFixture {
        _folder: tempfile::TempDir,
        gate: Gate,
        dispatch_decl: Declaration,
        seat_decl: Declaration,
        owner_key: KeyHandle,
        seq: u64,
    }

    impl SeatInnerFixture {
        fn open() -> Self {
            let mut dispatch_decl = Declaration::new(spawn::DISPATCH_PACK, Version::new(0, 1, 0));
            dispatch_decl.body = BodyForm::Compiled;
            dispatch_decl.verbs = vec![VerbDecl::read(
                spawn::DISPATCH_STEP,
                Name::new("dispatch.req"),
                Name::new("dispatch.ans"),
            )];

            let mut seat_decl = Declaration::new(SEAT_PACK, Version::new(0, 1, 0));
            seat_decl.body = BodyForm::Compiled;
            seat_decl.verbs = vec![VerbDecl::read(
                SEAT_READ,
                Name::new("seat.req"),
                Name::new("seat.ans"),
            )];

            let mut model_decl = Declaration::new(MODEL_PACK, Version::new(0, 1, 0));
            model_decl.body = BodyForm::Compiled;
            model_decl.effects = vec![EffectDecl {
                name: MODEL_FX_ROWS,
                guarded: false,
            }];
            model_decl.ports_offered = vec![
                core_pack_api::PortDecl::new(
                    crate::tables::ports::MODEL_SLOT,
                    Name::new("model.req"),
                    Name::new("model.ans"),
                )
                .with(core_pack_api::PortOperation::new(
                    MODEL_SLOT_SERVE,
                    core_pack_api::Reach::Inside,
                    Name::new("model.req"),
                    Name::new("model.ans"),
                )),
            ];
            model_decl.verbs = vec![
                VerbDecl::read(MODEL_OFFERS, Name::new("model.req"), Name::new("model.ans")),
                VerbDecl::write(
                    MODEL_GENERATE,
                    Name::new("model.req"),
                    Name::new("model.ans"),
                    core_checkin::classes::REVERSIBLE_WORK,
                    Undo::Unstated,
                    &[MODEL_FX_ROWS, core_pack_api::body::EFFECT_A_MODEL_ANSWERS],
                )
                .calling(crate::tables::ports::MODEL_SLOT, MODEL_SLOT_SERVE),
            ];

            let mut wirefill_decl = Declaration::new(WIREFILL_PACK, Version::new(0, 1, 0));
            wirefill_decl.body = BodyForm::Compiled;
            wirefill_decl.effects = vec![EffectDecl {
                name: WIREFILL_FX_ROWS,
                guarded: false,
            }];
            wirefill_decl.ports_filled = vec![crate::tables::ports::MODEL_SLOT];
            wirefill_decl.verbs = vec![
                VerbDecl::write(
                    WIREFILL_SERVE,
                    Name::new("model.req"),
                    Name::new("model.ans"),
                    core_checkin::classes::REVERSIBLE_WORK,
                    Undo::Unstated,
                    &[WIREFILL_FX_ROWS],
                )
                .filling(crate::tables::ports::MODEL_SLOT, MODEL_SLOT_SERVE),
            ];

            let mut agentdef_decl = Declaration::new(spawn::AGENTDEF_PACK, Version::new(0, 1, 0));
            agentdef_decl.body = BodyForm::Compiled;
            agentdef_decl.verbs = vec![VerbDecl::read(
                spawn::AGENTDEF_GET,
                Name::new("agentdef.req"),
                Name::new("agentdef.ans"),
            )];

            let decls = vec![
                dispatch_decl.clone(),
                seat_decl.clone(),
                model_decl,
                wirefill_decl,
                agentdef_decl,
            ];
            let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = decls
                .iter()
                .map(|d| -> Arc<dyn CompiledBody + Send + Sync> {
                    Arc::new(RunCutActBody { pin: d.pin() })
                })
                .collect();

            let folder = tempfile::tempdir().expect("tempdir");
            let mut gate = Gate::open(OpenArgs {
                store: StoreAt::Folder(folder.path().join("vault")),
                keystore: Keystore::open(&folder.path().join("keys")).expect("keystore"),
                compiled: decls.clone(),
                bodies,
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Owner".into(),
                times: at(1_000),
            })
            .expect("gate opens");
            let owner_key = gate.signing_key.expect("owner key");
            let mut seq = 2_000u64;

            for decl in &decls {
                seq += 10;
                let t = at(seq);
                let install_call =
                    CallId::of(&[b"seat-inner-install", decl.name.as_str().as_bytes()]);
                let msg = gate.challenge_for(install_call, t).message();
                let req = CallReq {
                    call: install_call,
                    verb: core_pack::verbs::INSTALL,
                    input: ActInput {
                        place: None,
                        args: decl.encode(),
                        ..ActInput::default()
                    }
                    .encode(),
                    presented: Presented::Key {
                        key: gate.keystore.public(&owner_key).expect("pub"),
                        signature: gate
                            .keystore
                            .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                            .expect("sig"),
                    },
                    for_whom: None,
                    place: vault_place(),
                };
                assert!(
                    matches!(gate.call(req, t), CallAnswer::Done { .. }),
                    "install {} failed",
                    decl.name
                );
                seq += 10;
                let _ = gate.tick(at(seq), TickBudget::default());
            }

            Self {
                _folder: folder,
                gate,
                dispatch_decl,
                seat_decl,
                owner_key,
                seq,
            }
        }

        fn admit(&mut self, kind: PersonKind, label: &str) -> PersonId {
            let out = call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                INVITE,
                &InviteArgs {
                    kind,
                    label: label.into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                },
                vault_place(),
            );
            let invited: Invited = postcard::from_bytes(&out).expect("invited");
            call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                ACCEPT,
                &InvitationArgs {
                    invitation: invited.invitation,
                },
                vault_place(),
            );
            if kind == PersonKind::Agent {
                let machine = MachineId(self.gate.machine());
                call_owner_settled(
                    &mut self.gate,
                    self.owner_key,
                    &mut self.seq,
                    NAME_AGENT,
                    &AgentNamed {
                        agent: invited.person,
                        machine,
                        moved_from: None,
                    },
                    vault_place(),
                );
            }
            invited.person
        }

        fn give_holder(
            &mut self,
            holder: Holder,
            powers: &[Name],
            reach: Reach,
            line_maxima: BTreeMap<Id, u64>,
        ) -> core_grant::GrantId {
            let before: BTreeSet<core_grant::GrantId> = self
                .gate
                .folded
                .grant
                .standing_of(&holder)
                .into_iter()
                .map(|g| g.id)
                .collect();
            call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                GIVE,
                &Give {
                    holder,
                    role: None,
                    powers: powers.iter().cloned().collect(),
                    reach,
                    kind: GrantKind::Ordinary,
                    line_maxima,
                    widens: None,
                },
                vault_place(),
            );
            self.gate
                .folded
                .grant
                .standing_of(&holder)
                .into_iter()
                .map(|g| g.id)
                .find(|id| !before.contains(id))
                .expect("new grant for holder")
        }

        fn widen_grant(
            &mut self,
            grant: core_grant::GrantId,
            holder: Holder,
            powers: &[Name],
            reach: Reach,
            line_maxima: BTreeMap<Id, u64>,
        ) {
            call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                GIVE,
                &Give {
                    holder,
                    role: None,
                    powers: powers.iter().cloned().collect(),
                    reach,
                    kind: GrantKind::Ordinary,
                    line_maxima,
                    widens: Some(grant),
                },
                vault_place(),
            );
        }

        fn take_back(&mut self, grant: core_grant::GrantId) {
            call_owner_settled(
                &mut self.gate,
                self.owner_key,
                &mut self.seq,
                TAKE_BACK,
                &TakeBack { grant },
                vault_place(),
            );
        }

        fn read_state(&mut self) -> ReadState {
            self.seq += 10;
            self.gate.read_state(at(self.seq))
        }

        #[allow(clippy::too_many_arguments)]
        fn bound_seat_cut(
            &self,
            read: &ReadState,
            ceilings: Vec<LaunchCeiling>,
            starter: Holder,
            agent: PersonId,
            launch_place: Place,
            cut: RunCut,
            powers: Option<BTreeSet<Name>>,
            spawn: Option<spawn::SpawnBinding>,
        ) -> ActiveCut {
            active_cut(
                read,
                RunCutRecord {
                    binding: tid("seat-inner-binding"),
                    work: tid("seat-inner-work"),
                    opening_act: tid("seat-inner-opening"),
                    run_id: tid("seat-inner-run"),
                    parent: None,
                    agent: agent.0,
                    starter,
                    pack: spawn::DISPATCH_PACK,
                    pin: self.dispatch_decl.pin(),
                    work_kind: spawn::DISPATCH_STEP,
                    session: None,
                    launch_place,
                    cut,
                    powers,
                    seat: Some(self.seat_decl.pin()),
                    spawn,
                    inputs: InputsOnly::default(),
                    ceilings,
                    opening_request: tid("seat-inner-opening-req"),
                    opening_seq: read.snapshot.seq(),
                    opened_at: read.times.recording,
                    case_sources: None,
                    ancestor_actors: BTreeSet::new(),
                    contributors: ContributorLedger::default(),
                },
            )
        }

        fn seat_flight(
            read: &ReadState,
            verb: &Name,
            chain: Vec<Holder>,
            fills: Option<Fill>,
            for_whom: Option<Holder>,
            place: Place,
            input: Vec<u8>,
        ) -> Flight {
            let outer = CallId::of(&[b"seat-inner-outer"]);
            let in_fill = u8::from(fills.is_some());
            let origin = Origin::Nested {
                outer,
                chain: chain.clone(),
                fills,
                in_fill,
                audience: Vec::new(),
                bound: Vec::new(),
                read: Vec::new(),
                carried: None,
                ordinal: 0,
            };
            let actor = ProvedActor::Carried {
                outer,
                first: chain[0],
                chain,
                owner_grade: false,
                sign_in_alone: false,
            };
            let mut f = make_flight(read, verb, origin, actor, place);
            f.call = CallId::of(&[b"seat-inner-call", verb.as_str().as_bytes()]);
            f.for_whom = for_whom;
            f.input = input;
            f.from_outer.work_of_try = Some(WorkId(tid("seat-inner-work")));
            f
        }
    }

    fn make_fork_record(def: Id, version: u32) -> spawn::forks::Record {
        #[derive(Serialize)]
        struct MirrorForkSeal {
            request: core_pack_api::ContentHash,
            resolution: core_pack_api::ContentHash,
        }
        #[derive(Serialize)]
        struct MirrorVersionRef {
            definition: Id,
            version: u32,
        }
        #[derive(Serialize)]
        struct MirrorForkRecord {
            seal: MirrorForkSeal,
            kind: String,
            chain: Vec<MirrorVersionRef>,
            inline: Option<core_pack_api::ContentHash>,
            digest: core_pack_api::ContentHash,
            view: Option<()>,
        }
        let mirror = MirrorForkRecord {
            seal: MirrorForkSeal {
                request: core_pack_api::ContentHash::of(b"fork-req"),
                resolution: core_pack_api::ContentHash::of(b"fork-res"),
            },
            kind: "fork".into(),
            chain: vec![MirrorVersionRef {
                definition: def,
                version,
            }],
            inline: None,
            digest: core_pack_api::ContentHash::of(b"fork-digest"),
            view: None,
        };
        let bytes = postcard::to_allocvec(&mirror).expect("encode mirror fork record");
        postcard::from_bytes(&bytes).expect("decode spawn::forks::Record")
    }

    fn encode_agentdef_get_input(definition: Id, version: u32) -> Vec<u8> {
        #[derive(Serialize)]
        struct MirrorGetArgs {
            definition: Id,
            version: Option<u32>,
        }
        ActInput {
            place: None,
            args: postcard::to_allocvec(&MirrorGetArgs {
                definition,
                version: Some(version),
            })
            .expect("encode GetArgs"),
            ..ActInput::default()
        }
        .encode()
    }

    #[test]
    fn seat_inner_ceiling_blocks_post_launch_pack_grant_widening_and_regrant() {
        let mut fx = SeatInnerFixture::open();
        let starter = fx.admit(PersonKind::Human, "SeatStarter");
        let agent = fx.admit(PersonKind::Agent, "SeatAgent");
        let starter_h = Holder::person(starter);
        let agent_h = Holder::person(agent);
        let dispatch_h = judge::pack_holder(&spawn::DISPATCH_PACK);
        let seat_h = judge::pack_holder(&SEAT_PACK);
        let model_h = judge::pack_holder(&MODEL_PACK);
        let wirefill_h = judge::pack_holder(&WIREFILL_PACK);

        let home_place = Place {
            facet: Axis::One(tid("seat-home")),
            ..vault_place()
        };
        let other_place = Place {
            facet: Axis::One(tid("seat-other")),
            ..vault_place()
        };
        let narrow_cut = RunCut {
            verbs: Some(BTreeSet::new()),
            places: Some(BTreeSet::from([home_place])),
            ..RunCut::default()
        };

        // At launch:
        // - `dispatch` and `model` have `model.offers` + `model.generate` at Vault.
        // - `seat` has ONLY `model.generate` (missing `model.offers`).
        // - `wirefill` has `wirefill.serve` ONLY at `other_place` (narrower place).
        fx.give_holder(
            dispatch_h,
            &[MODEL_OFFERS, MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::new(),
        );
        fx.give_holder(
            model_h,
            &[MODEL_OFFERS, MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::new(),
        );
        let seat_gen_grant =
            fx.give_holder(seat_h, &[MODEL_GENERATE], Reach::Vault, BTreeMap::new());
        fx.give_holder(
            wirefill_h,
            &[WIREFILL_SERVE],
            Reach::At(other_place),
            BTreeMap::new(),
        );

        let read_launch = fx.read_state();
        let ceiling_launch =
            LaunchCeiling::freeze(&read_launch, starter_h, agent_h, None).expect("freeze launch");
        let active_launch = fx.bound_seat_cut(
            &read_launch,
            vec![ceiling_launch.clone()],
            starter_h,
            agent,
            home_place,
            narrow_cut.clone(),
            Some(BTreeSet::new()),
            None,
        );

        // Post-launch widening while child run is in flight:
        // 1) Grant missing `model.offers` to `seat`.
        // 2) Widen `wirefill.serve` to `home_place`.
        let seat_offers_grant =
            fx.give_holder(seat_h, &[MODEL_OFFERS], Reach::Vault, BTreeMap::new());
        fx.give_holder(
            wirefill_h,
            &[WIREFILL_SERVE],
            Reach::At(home_place),
            BTreeMap::new(),
        );
        let read_widened = fx.read_state();

        // 1a. Seat inner read (`model.offers`) widened after launch -> refused at all 3 sites.
        let offers_row = read_widened
            .verbs
            .get(&MODEL_OFFERS)
            .expect("offers row")
            .clone();
        let offers_flight = SeatInnerFixture::seat_flight(
            &read_widened,
            &MODEL_OFFERS,
            vec![dispatch_h, seat_h],
            None,
            None,
            home_place,
            ActInput::default().encode(),
        );
        let offers_power = judge::judge_power(
            &read_widened,
            &offers_row.entry.decl,
            &offers_flight.actor,
            None,
            &home_place,
        )
        .expect("live judge_power succeeds after post-launch grant");
        let offers_judged = make_judged(
            &read_widened,
            &MODEL_OFFERS,
            offers_flight.actor.clone(),
            dispatch_h,
            home_place,
            offers_power.clone(),
        );
        assert!(active_launch.is_seat_inner_read_or_model_call(
            &offers_flight,
            &offers_judged.owner,
            &offers_judged.verb,
        ));
        assert_eq!(
            admit_cut_after_power(
                &read_widened,
                &active_launch,
                &offers_flight,
                &offers_judged
            )
            .expect_err("post-launch pack read grant widening must be refused")
            .word,
            RUN_NARROWED
        );
        assert!(
            !allows_power_at(
                &read_widened,
                &active_launch,
                &offers_flight,
                &offers_judged,
                &offers_row,
                &offers_power,
                home_place,
            ),
            "allows_power_at must refuse post-launch pack read grant widening"
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_widened,
                &active_launch,
                &offers_flight,
                &offers_judged,
                &offers_power.allowed,
                &Batch::new(),
            )
            .expect_err("admit_cut_pre_commit must refuse post-launch pack read grant widening")
            .word,
            RUN_NARROWED
        );

        // 1b. `MODEL_SLOT` fill (`wirefill.serve`) widened from narrower place -> refused at all 3 sites.
        let serve_row = read_widened
            .verbs
            .get(&WIREFILL_SERVE)
            .expect("wirefill.serve row")
            .clone();
        let on_the_way = OnTheWay {
            asked: vec![dispatch_h, seat_h, model_h],
            power: MODEL_GENERATE,
            reach: Reach::At(home_place),
        };
        let fill = Fill {
            line: PortCall::new(crate::tables::ports::MODEL_SLOT, MODEL_SLOT_SERVE),
            by_pack: MODEL_PACK,
            by_verb: MODEL_GENERATE,
            depth: 1,
            on_the_way: on_the_way.clone(),
        };
        let fill_flight = SeatInnerFixture::seat_flight(
            &read_widened,
            &WIREFILL_SERVE,
            vec![dispatch_h, seat_h, model_h],
            Some(fill),
            None,
            home_place,
            ActInput::default().encode(),
        );
        let fill_power = judge::judge_fill_power(
            &read_widened,
            &serve_row.entry.decl,
            wirefill_h,
            &on_the_way,
            &fill_flight.actor,
            None,
            &home_place,
        )
        .expect("live judge_fill_power succeeds after post-launch place widening");
        let fill_judged = make_judged(
            &read_widened,
            &WIREFILL_SERVE,
            fill_flight.actor.clone(),
            dispatch_h,
            home_place,
            fill_power.clone(),
        );
        assert!(active_launch.is_seat_inner_read_or_model_call(
            &fill_flight,
            &fill_judged.owner,
            &fill_judged.verb,
        ));
        assert_eq!(
            admit_cut_after_power(&read_widened, &active_launch, &fill_flight, &fill_judged)
                .expect_err("post-launch narrower-place fill grant widening must be refused")
                .word,
            RUN_NARROWED
        );
        assert!(
            !allows_power_at(
                &read_widened,
                &active_launch,
                &fill_flight,
                &fill_judged,
                &serve_row,
                &fill_power,
                home_place,
            ),
            "allows_power_at must refuse post-launch narrower-place fill grant widening"
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_widened,
                &active_launch,
                &fill_flight,
                &fill_judged,
                &fill_power.allowed,
                &Batch::new(),
            )
            .expect_err("admit_cut_pre_commit must refuse post-launch narrower-place fill widening")
            .word,
            RUN_NARROWED
        );

        // 1c. Multi-hop ancestor ceiling: child ceiling has post-launch grants, ancestor does not.
        let ceiling_child =
            LaunchCeiling::freeze(&read_widened, starter_h, agent_h, None).expect("freeze child");
        let active_multi = fx.bound_seat_cut(
            &read_widened,
            vec![ceiling_launch, ceiling_child.clone()],
            starter_h,
            agent,
            home_place,
            narrow_cut.clone(),
            Some(BTreeSet::new()),
            None,
        );
        assert_eq!(
            admit_cut_after_power(&read_widened, &active_multi, &offers_flight, &offers_judged)
                .expect_err("ancestor ceiling must refuse post-ancestor-launch pack grant widening")
                .word,
            RUN_NARROWED
        );
        assert!(
            !allows_power_at(
                &read_widened,
                &active_multi,
                &offers_flight,
                &offers_judged,
                &offers_row,
                &offers_power,
                home_place,
            ),
            "allows_power_at must enforce ancestor ceiling pack cells"
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_widened,
                &active_multi,
                &offers_flight,
                &offers_judged,
                &offers_power.allowed,
                &Batch::new(),
            )
            .expect_err("admit_cut_pre_commit must enforce ancestor ceiling pack cells")
            .word,
            RUN_NARROWED
        );

        // 2. Revoke launch-time Grants of `seat` and issue brand-new Grants while run is in flight:
        //    pinned `live_grant_covers` MUST refuse both read (`model.offers`) and fill (`wirefill.serve`).
        let active_standing = fx.bound_seat_cut(
            &read_widened,
            vec![ceiling_child],
            starter_h,
            agent,
            home_place,
            narrow_cut,
            Some(BTreeSet::new()),
            None,
        );
        admit_cut_after_power(
            &read_widened,
            &active_standing,
            &offers_flight,
            &offers_judged,
        )
        .expect("baseline read passes while launch-time grant stands");
        admit_cut_after_power(&read_widened, &active_standing, &fill_flight, &fill_judged)
            .expect("baseline fill passes while launch-time grants stand");

        fx.take_back(seat_offers_grant);
        fx.take_back(seat_gen_grant);
        fx.give_holder(
            seat_h,
            &[MODEL_OFFERS, MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::new(),
        );
        let read_regranted = fx.read_state();

        let offers_power_re = judge::judge_power(
            &read_regranted,
            &offers_row.entry.decl,
            &offers_flight.actor,
            None,
            &home_place,
        )
        .expect("live judge_power succeeds under re-granted pack grant");
        let offers_judged_re = make_judged(
            &read_regranted,
            &MODEL_OFFERS,
            offers_flight.actor.clone(),
            dispatch_h,
            home_place,
            offers_power_re.clone(),
        );
        assert_eq!(
            admit_cut_after_power(
                &read_regranted,
                &active_standing,
                &offers_flight,
                &offers_judged_re,
            )
            .expect_err("revoked-and-regranted pack read must be refused")
            .word,
            RUN_NARROWED
        );
        assert!(
            !allows_power_at(
                &read_regranted,
                &active_standing,
                &offers_flight,
                &offers_judged_re,
                &offers_row,
                &offers_power_re,
                home_place,
            ),
            "allows_power_at must refuse revoked-and-regranted pack grant"
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_regranted,
                &active_standing,
                &offers_flight,
                &offers_judged_re,
                &offers_power_re.allowed,
                &Batch::new(),
            )
            .expect_err("admit_cut_pre_commit must refuse revoked-and-regranted pack grant")
            .word,
            RUN_NARROWED
        );

        let fill_power_re = judge::judge_fill_power(
            &read_regranted,
            &serve_row.entry.decl,
            wirefill_h,
            &on_the_way,
            &fill_flight.actor,
            None,
            &home_place,
        )
        .expect("live judge_fill_power succeeds under re-granted on_the_way pack grant");
        let fill_judged_re = make_judged(
            &read_regranted,
            &WIREFILL_SERVE,
            fill_flight.actor.clone(),
            dispatch_h,
            home_place,
            fill_power_re.clone(),
        );
        assert_eq!(
            admit_cut_after_power(
                &read_regranted,
                &active_standing,
                &fill_flight,
                &fill_judged_re,
            )
            .expect_err("revoked-and-regranted on_the_way pack grant must refuse fill")
            .word,
            RUN_NARROWED
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_regranted,
                &active_standing,
                &fill_flight,
                &fill_judged_re,
                &fill_power_re.allowed,
                &Batch::new(),
            )
            .expect_err("admit_cut_pre_commit must refuse revoked-and-regranted fill way grant")
            .word,
            RUN_NARROWED
        );
    }

    #[test]
    fn seat_inner_ceiling_blocks_post_launch_budget_line_maxima_raise() {
        let mut fx = SeatInnerFixture::open();
        let starter = fx.admit(PersonKind::Human, "BudgetStarter");
        let agent = fx.admit(PersonKind::Agent, "BudgetAgent");
        let starter_h = Holder::person(starter);
        let agent_h = Holder::person(agent);
        let dispatch_h = judge::pack_holder(&spawn::DISPATCH_PACK);
        let seat_h = judge::pack_holder(&SEAT_PACK);
        let machine_h = Holder::machine(fx.gate.machine());

        let home_place = Place {
            facet: Axis::One(tid("seat-budget-home")),
            ..vault_place()
        };
        let line_id = core_line::LineId(tid("seat-budget-line"));
        let line_row = core_line::LineRow {
            line: line_id,
            payer: starter.0,
            unit: core_line::Unit::new(core_line::UnitClass::Cash, Name::new("usd")),
            place: home_place,
            issuer: MachineId(fx.gate.machine()),
            generation: 0,
        };
        let hold_money = |amount: u64| judge::Money::Hold {
            line: line_row.clone(),
            amount,
            unit: Name::new("usd"),
            cap: core_line::Cap::AtMost(1_000),
            person: starter.0,
        };
        let narrow_cut = RunCut {
            verbs: Some(BTreeSet::new()),
            places: Some(BTreeSet::from([home_place])),
            ..RunCut::default()
        };

        // At launch:
        // - `dispatch` has uncapped `model.offers` + `model.generate`.
        // - `seat` has `model.offers` + `model.generate` capped at `line_maxima = 100`.
        // - `machine` has `model.generate` capped at `line_maxima = 50`.
        fx.give_holder(
            dispatch_h,
            &[MODEL_OFFERS, MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::new(),
        );
        let seat_grant = fx.give_holder(
            seat_h,
            &[MODEL_OFFERS, MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::from([(line_id.0, 100)]),
        );
        let machine_grant = fx.give_holder(
            machine_h,
            &[MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::from([(line_id.0, 50)]),
        );

        let read_launch = fx.read_state();
        let ceiling =
            LaunchCeiling::freeze(&read_launch, starter_h, agent_h, None).expect("freeze launch");
        let active = fx.bound_seat_cut(
            &read_launch,
            vec![ceiling],
            starter_h,
            agent,
            home_place,
            narrow_cut,
            Some(BTreeSet::new()),
            None,
        );

        // Raise BOTH pack and machine `line_maxima` after launch (in-place widening keeping GrantId
        // live, AND granting `model.offers` to machine after launch).
        fx.widen_grant(
            seat_grant,
            seat_h,
            &[MODEL_OFFERS, MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::from([(line_id.0, 500)]),
        );
        fx.widen_grant(
            machine_grant,
            machine_h,
            &[MODEL_GENERATE, MODEL_OFFERS],
            Reach::Vault,
            BTreeMap::from([(line_id.0, 500)]),
        );
        let read_raised = fx.read_state();

        // 1. Paid `MODEL_SLOT` write (`model.generate`) and paid seat inner read (`model.offers`)
        //    under frozen pack `line_maxima = 100`: amount <= 100 passes, amount > 100 refused.
        for verb in [MODEL_GENERATE, MODEL_OFFERS] {
            let row = read_raised.verbs.get(&verb).expect("verb row").clone();
            let flight = SeatInnerFixture::seat_flight(
                &read_raised,
                &verb,
                vec![dispatch_h, seat_h],
                None,
                None,
                home_place,
                ActInput::default().encode(),
            );
            let power = judge::judge_power(
                &read_raised,
                &row.entry.decl,
                &flight.actor,
                None,
                &home_place,
            )
            .expect("live judge_power succeeds");
            assert!(active.is_seat_inner_read_or_model_call(&flight, &row.owner, &row.entry.decl,));

            let mut judged_ok = make_judged(
                &read_raised,
                &verb,
                flight.actor.clone(),
                dispatch_h,
                home_place,
                power.clone(),
            );
            judged_ok.money = hold_money(100);
            admit_cut_after_power(&read_raised, &active, &flight, &judged_ok)
                .expect("amount within launch-time pack line_maxima must succeed");
            admit_cut_pre_commit(
                &read_raised,
                &active,
                &flight,
                &judged_ok,
                &power.allowed,
                &Batch::new(),
            )
            .expect("pre-commit within launch-time pack line_maxima must succeed");

            let mut judged_over = judged_ok.clone();
            judged_over.money = hold_money(101);
            assert_eq!(
                admit_cut_after_power(&read_raised, &active, &flight, &judged_over)
                    .expect_err("amount exceeding launch-time pack line_maxima must be refused")
                    .word,
                RUN_NARROWED
            );
            assert_eq!(
                admit_cut_pre_commit(
                    &read_raised,
                    &active,
                    &flight,
                    &judged_over,
                    &power.allowed,
                    &Batch::new(),
                )
                .expect_err("pre-commit exceeding launch-time pack line_maxima must be refused")
                .word,
                RUN_NARROWED
            );
        }

        // 2. Frozen `c.machine_cells`: machine `line_maxima = 50` enforced even after raise to 500,
        //    and post-launch machine widening to `model.offers` is refused.
        let gen_row = read_raised
            .verbs
            .get(&MODEL_GENERATE)
            .expect("gen row")
            .clone();
        let machine_flight = SeatInnerFixture::seat_flight(
            &read_raised,
            &MODEL_GENERATE,
            vec![dispatch_h, seat_h],
            None,
            Some(machine_h),
            home_place,
            ActInput::default().encode(),
        );
        let machine_power = judge::judge_power(
            &read_raised,
            &gen_row.entry.decl,
            &machine_flight.actor,
            Some(machine_h),
            &home_place,
        )
        .expect("live judge_power with machine holder succeeds");
        assert!(machine_power.asked.contains(&machine_h));

        let mut machine_ok = make_judged(
            &read_raised,
            &MODEL_GENERATE,
            machine_flight.actor.clone(),
            machine_h,
            home_place,
            machine_power.clone(),
        );
        machine_ok.money = hold_money(50);
        admit_cut_after_power(&read_raised, &active, &machine_flight, &machine_ok)
            .expect("amount within launch-time machine line_maxima must succeed");
        admit_cut_pre_commit(
            &read_raised,
            &active,
            &machine_flight,
            &machine_ok,
            &machine_power.allowed,
            &Batch::new(),
        )
        .expect("pre-commit within launch-time machine line_maxima must succeed");

        let mut machine_over = machine_ok.clone();
        machine_over.money = hold_money(51);
        assert_eq!(
            admit_cut_after_power(&read_raised, &active, &machine_flight, &machine_over)
                .expect_err("amount exceeding launch-time machine line_maxima must be refused")
                .word,
            RUN_NARROWED
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_raised,
                &active,
                &machine_flight,
                &machine_over,
                &machine_power.allowed,
                &Batch::new(),
            )
            .expect_err("pre-commit exceeding launch-time machine line_maxima must be refused")
            .word,
            RUN_NARROWED
        );

        let offers_row = read_raised
            .verbs
            .get(&MODEL_OFFERS)
            .expect("offers row")
            .clone();
        let machine_offers_flight = SeatInnerFixture::seat_flight(
            &read_raised,
            &MODEL_OFFERS,
            vec![dispatch_h, seat_h],
            None,
            Some(machine_h),
            home_place,
            ActInput::default().encode(),
        );
        let machine_offers_power = judge::judge_power(
            &read_raised,
            &offers_row.entry.decl,
            &machine_offers_flight.actor,
            Some(machine_h),
            &home_place,
        )
        .expect("live judge_power succeeds after post-launch machine widening");
        let machine_offers_judged = make_judged(
            &read_raised,
            &MODEL_OFFERS,
            machine_offers_flight.actor.clone(),
            machine_h,
            home_place,
            machine_offers_power.clone(),
        );
        assert_eq!(
            admit_cut_after_power(
                &read_raised,
                &active,
                &machine_offers_flight,
                &machine_offers_judged,
            )
            .expect_err("post-launch machine grant widening must be refused")
            .word,
            RUN_NARROWED
        );
        assert!(
            !allows_power_at(
                &read_raised,
                &active,
                &machine_offers_flight,
                &machine_offers_judged,
                &offers_row,
                &machine_offers_power,
                home_place,
            ),
            "allows_power_at must refuse post-launch machine grant widening"
        );
    }

    #[test]
    fn seat_inner_ceiling_preserves_launch_time_pack_grants_and_read_of_own_start() {
        let mut fx = SeatInnerFixture::open();
        let starter = fx.admit(PersonKind::Human, "LegitStarter");
        let agent = fx.admit(PersonKind::Agent, "LegitAgent");
        let starter_h = Holder::person(starter);
        let agent_h = Holder::person(agent);
        let dispatch_h = judge::pack_holder(&spawn::DISPATCH_PACK);
        let seat_h = judge::pack_holder(&SEAT_PACK);
        let model_h = judge::pack_holder(&MODEL_PACK);
        let wirefill_h = judge::pack_holder(&WIREFILL_PACK);

        let home_place = Place {
            facet: Axis::One(tid("seat-legit-home")),
            ..vault_place()
        };
        let def_id = tid("seat-fork-def");
        let empty_cut = RunCut {
            verbs: Some(BTreeSet::new()),
            places: Some(BTreeSet::from([home_place])),
            ..RunCut::default()
        };

        // Starter and agent hold ZERO `model.*`, `wirefill.*`, or `agentdef.*` powers.
        // Only the packs hold their launch-time Grants at Vault.
        fx.give_holder(
            dispatch_h,
            &[MODEL_OFFERS, MODEL_GENERATE, spawn::AGENTDEF_GET],
            Reach::Vault,
            BTreeMap::new(),
        );
        let seat_grant = fx.give_holder(
            seat_h,
            &[MODEL_OFFERS, MODEL_GENERATE, spawn::AGENTDEF_GET],
            Reach::Vault,
            BTreeMap::new(),
        );
        fx.give_holder(
            model_h,
            &[MODEL_OFFERS, MODEL_GENERATE],
            Reach::Vault,
            BTreeMap::new(),
        );
        fx.give_holder(wirefill_h, &[WIREFILL_SERVE], Reach::Vault, BTreeMap::new());

        let read_launch = fx.read_state();
        let ceiling =
            LaunchCeiling::freeze(&read_launch, starter_h, agent_h, None).expect("freeze launch");
        let spawn_binding = spawn::SpawnBinding {
            child: tid("seat-fork-child"),
            asker: starter_h,
            parent_binding: None,
            launch_place: home_place,
            definition: def_id,
            requested_version: Some(1),
            resolved_version: 1,
            agent: agent.0,
            seat: SEAT_PACK,
            need: Name::new("seat.need"),
            prompt: RowKey::by_id(Name::new("notes.note"), tid("seat-prompt")),
            narrowing: None,
            launch_cut: empty_cut.clone(),
            fork: Some(make_fork_record(def_id, 1)),
        };
        let active = fx.bound_seat_cut(
            &read_launch,
            vec![ceiling],
            starter_h,
            agent,
            home_place,
            empty_cut,
            Some(BTreeSet::new()),
            Some(spawn_binding),
        );

        // 1. Legitimate bound seat inner read (`model.offers`), `MODEL_SLOT` call (`model.generate`),
        //    and `MODEL_SLOT` fill (`wirefill.serve`) succeed cleanly despite starter/agent lacking
        //    those powers and despite the empty verb/power cut.
        for verb in [MODEL_OFFERS, MODEL_GENERATE] {
            let row = read_launch.verbs.get(&verb).expect("verb row").clone();
            let flight = SeatInnerFixture::seat_flight(
                &read_launch,
                &verb,
                vec![dispatch_h, seat_h],
                None,
                None,
                home_place,
                ActInput::default().encode(),
            );
            let power = judge::judge_power(
                &read_launch,
                &row.entry.decl,
                &flight.actor,
                None,
                &home_place,
            )
            .expect("launch-time pack grants cover seat inner call");
            let judged = make_judged(
                &read_launch,
                &verb,
                flight.actor.clone(),
                dispatch_h,
                home_place,
                power.clone(),
            );
            admit_cut(&active, &flight, &judged.input, None)
                .expect("admit_cut allows legitimate seat inner call");
            admit_cut_after_power(&read_launch, &active, &flight, &judged)
                .expect("admit_cut_after_power allows legitimate seat inner call");
            assert!(
                allows_power_at(
                    &read_launch,
                    &active,
                    &flight,
                    &judged,
                    &row,
                    &power,
                    home_place,
                ),
                "allows_power_at allows legitimate seat inner call"
            );
            admit_cut_pre_commit(
                &read_launch,
                &active,
                &flight,
                &judged,
                &power.allowed,
                &Batch::new(),
            )
            .expect("admit_cut_pre_commit allows legitimate seat inner call");
        }

        let serve_row = read_launch
            .verbs
            .get(&WIREFILL_SERVE)
            .expect("wirefill.serve row")
            .clone();
        let on_the_way = OnTheWay {
            asked: vec![dispatch_h, seat_h, model_h],
            power: MODEL_GENERATE,
            reach: Reach::At(home_place),
        };
        let fill_flight = SeatInnerFixture::seat_flight(
            &read_launch,
            &WIREFILL_SERVE,
            vec![dispatch_h, seat_h, model_h],
            Some(Fill {
                line: PortCall::new(crate::tables::ports::MODEL_SLOT, MODEL_SLOT_SERVE),
                by_pack: MODEL_PACK,
                by_verb: MODEL_GENERATE,
                depth: 1,
                on_the_way: on_the_way.clone(),
            }),
            None,
            home_place,
            ActInput::default().encode(),
        );
        let fill_power = judge::judge_fill_power(
            &read_launch,
            &serve_row.entry.decl,
            wirefill_h,
            &on_the_way,
            &fill_flight.actor,
            None,
            &home_place,
        )
        .expect("launch-time pack grants cover MODEL_SLOT fill");
        let fill_judged = make_judged(
            &read_launch,
            &WIREFILL_SERVE,
            fill_flight.actor.clone(),
            dispatch_h,
            home_place,
            fill_power.clone(),
        );
        admit_cut(&active, &fill_flight, &fill_judged.input, None)
            .expect("admit_cut allows legitimate MODEL_SLOT fill");
        admit_cut_after_power(&read_launch, &active, &fill_flight, &fill_judged)
            .expect("admit_cut_after_power allows legitimate MODEL_SLOT fill");
        admit_cut_pre_commit(
            &read_launch,
            &active,
            &fill_flight,
            &fill_judged,
            &fill_power.allowed,
            &Batch::new(),
        )
        .expect("admit_cut_pre_commit allows legitimate MODEL_SLOT fill");

        // 2. `is_read_of_own_start` keeps exact pre-66e2c211cd semantics:
        //    - excluded from `is_seat_inner_read_or_model_call`
        //    - still skips verb/power cut in `admit_cut`
        //    - still enforces verb/power cut in `allows_power_at` (no seat-inner shortcut)
        //    - runs full `admit_ceiling_layer` at `admit_cut_after_power` and `admit_cut_pre_commit`.
        let get_row = read_launch
            .verbs
            .get(&spawn::AGENTDEF_GET)
            .expect("agentdef.get row")
            .clone();
        let own_start_flight = SeatInnerFixture::seat_flight(
            &read_launch,
            &spawn::AGENTDEF_GET,
            vec![dispatch_h, seat_h],
            None,
            None,
            home_place,
            encode_agentdef_get_input(def_id, 1),
        );
        assert!(active.is_read_of_own_start(&own_start_flight));
        assert!(
            !active.is_seat_inner_read_or_model_call(
                &own_start_flight,
                &get_row.owner,
                &get_row.entry.decl,
            ),
            "is_seat_inner_read_or_model_call must not short-circuit is_read_of_own_start"
        );
        let own_start_power = judge::judge_power(
            &read_launch,
            &get_row.entry.decl,
            &own_start_flight.actor,
            None,
            &home_place,
        )
        .expect("launch-time pack grants cover agentdef.get");
        let own_start_judged = make_judged(
            &read_launch,
            &spawn::AGENTDEF_GET,
            own_start_flight.actor.clone(),
            dispatch_h,
            home_place,
            own_start_power.clone(),
        );
        admit_cut(&active, &own_start_flight, &own_start_judged.input, None)
            .expect("admit_cut still admits is_read_of_own_start via skip_verb_cut");
        admit_cut_after_power(&read_launch, &active, &own_start_flight, &own_start_judged)
            .expect("is_read_of_own_start succeeds under full admit_ceiling_layer at launch");
        admit_cut_pre_commit(
            &read_launch,
            &active,
            &own_start_flight,
            &own_start_judged,
            &own_start_power.allowed,
            &Batch::new(),
        )
        .expect("pre-commit is_read_of_own_start succeeds under full admit_ceiling_layer");

        // In `allows_power_at`, pre-66e2c211cd `is_read_of_own_start` did NOT bypass `cut.allows_verb`:
        let offers_row = read_launch
            .verbs
            .get(&MODEL_OFFERS)
            .expect("offers row")
            .clone();
        let aux_power = judge::judge_power(
            &read_launch,
            &offers_row.entry.decl,
            &own_start_flight.actor,
            None,
            &home_place,
        )
        .expect("aux power");
        assert!(
            !allows_power_at(
                &read_launch,
                &active,
                &own_start_flight,
                &own_start_judged,
                &offers_row,
                &aux_power,
                home_place,
            ),
            "allows_power_at on is_read_of_own_start must NOT bypass cut.allows_verb"
        );

        // Prove full `admit_ceiling_layer` (including person `c.holders` checks AND pack grant pin)
        // runs for `is_read_of_own_start`:
        // (a) Give `starter` `agentdef.get` AFTER launch; an `is_read_of_own_start` flight carrying
        //     `for_whom = Some(starter_h)` MUST be refused by `admit_ceiling_layer` on `c.holders`.
        fx.give_holder(
            starter_h,
            &[spawn::AGENTDEF_GET],
            Reach::Vault,
            BTreeMap::new(),
        );
        let read_starter_widened = fx.read_state();
        let own_start_for_starter = SeatInnerFixture::seat_flight(
            &read_starter_widened,
            &spawn::AGENTDEF_GET,
            vec![dispatch_h, seat_h],
            None,
            Some(starter_h),
            home_place,
            encode_agentdef_get_input(def_id, 1),
        );
        assert!(active.is_read_of_own_start(&own_start_for_starter));
        let own_start_starter_power = judge::judge_power(
            &read_starter_widened,
            &get_row.entry.decl,
            &own_start_for_starter.actor,
            Some(starter_h),
            &home_place,
        )
        .expect("live judge_power succeeds after post-launch starter grant");
        let own_start_starter_judged = make_judged(
            &read_starter_widened,
            &spawn::AGENTDEF_GET,
            own_start_for_starter.actor.clone(),
            starter_h,
            home_place,
            own_start_starter_power.clone(),
        );
        assert_eq!(
            admit_cut_after_power(
                &read_starter_widened,
                &active,
                &own_start_for_starter,
                &own_start_starter_judged,
            )
            .expect_err("is_read_of_own_start must enforce person ceiling in admit_ceiling_layer")
            .word,
            RUN_NARROWED
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_starter_widened,
                &active,
                &own_start_for_starter,
                &own_start_starter_judged,
                &own_start_starter_power.allowed,
                &Batch::new(),
            )
            .expect_err("pre-commit is_read_of_own_start must enforce person ceiling")
            .word,
            RUN_NARROWED
        );

        // (b) Revoke `seat`'s launch-time `agentdef.get` Grant and re-grant after launch:
        //     `is_read_of_own_start` is refused by `admit_ceiling_layer`.
        fx.take_back(seat_grant);
        fx.give_holder(
            seat_h,
            &[spawn::AGENTDEF_GET],
            Reach::Vault,
            BTreeMap::new(),
        );
        let read_seat_regranted = fx.read_state();
        let own_start_re_power = judge::judge_power(
            &read_seat_regranted,
            &get_row.entry.decl,
            &own_start_flight.actor,
            None,
            &home_place,
        )
        .expect("live judge_power succeeds under re-granted seat grant");
        let own_start_re_judged = make_judged(
            &read_seat_regranted,
            &spawn::AGENTDEF_GET,
            own_start_flight.actor.clone(),
            dispatch_h,
            home_place,
            own_start_re_power.clone(),
        );
        assert_eq!(
            admit_cut_after_power(
                &read_seat_regranted,
                &active,
                &own_start_flight,
                &own_start_re_judged,
            )
            .expect_err("is_read_of_own_start must refuse revoked-and-regranted pack grant")
            .word,
            RUN_NARROWED
        );
        assert_eq!(
            admit_cut_pre_commit(
                &read_seat_regranted,
                &active,
                &own_start_flight,
                &own_start_re_judged,
                &own_start_re_power.allowed,
                &Batch::new(),
            )
            .expect_err("pre-commit is_read_of_own_start must refuse re-granted pack grant")
            .word,
            RUN_NARROWED
        );
    }
}
