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
    use crate::call::FromOuter;
    use crate::call::tests::{
        at, done, encode, refused,
        rooted::{Caller, Vault, open_args},
    };
    use crate::core_body::part_b::grant::{GIVE, GIVE_ROLE, Give, MAKE_OWNER, RoleArgs};
    use crate::open::vault_place;
    use crate::tick::TickBudget;
    use crate::types::{CarriedBy, Fill, OnTheWay};
    use crate::walk::verbs::{Call, verbs};
    use core_checkin::GoBasis;
    use core_decls::grant::{GrantBasis, GrantKind, act_power_name, roles};
    use core_grant::Allowed;
    use core_grant::judge::is_owner_grant;
    use core_machine::MachineId;
    use core_pack_api::{
        ActContext, ActInput, ActPowerDecl, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
        EffectDecl, HookOutcome, HookPoint, RolePreset, SettingsInForce, Undo, VerbDecl, Version,
        Words,
    };
    use core_people::{
        PersonId, PersonKind, Presented, ProofKind as PeopleProofKind, Proved, Strength,
    };
    use core_rows::store::View;
    use core_scope::Roster;
    use core_secret::Keystore;
    use serde::Serialize;

    const P: Purpose = Purpose::new("test.gate.run_cut.owner_act_power");
    pub(super) const PACK: Name = Name::new("runcutact");
    pub(super) const VERB_SHIPPED: Name = Name::new("runcutact.shipped");
    pub(super) const VERB_SHUT: Name = Name::new("runcutact.shut");
    const VERB_RUNNER: Name = Name::new("runcutact.runner");
    const EFFECT_ROWS: Name = Name::new("runcutact.rows");

    fn tid(label: &str) -> Id {
        Id::of(P, &[label.as_bytes()])
    }

    fn pack_decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: EFFECT_ROWS,
            guarded: false,
        }];
        d.verbs = [VERB_SHIPPED, VERB_SHUT]
            .map(|verb| {
                VerbDecl::write(
                    verb,
                    Name::new("runcutact.none"),
                    Name::new("runcutact.none"),
                    core_checkin::classes::REVERSIBLE_WORK,
                    Undo::Unstated,
                    &[EFFECT_ROWS],
                )
            })
            .into();
        d.act_powers = vec![
            ActPowerDecl::open(VERB_SHIPPED),
            ActPowerDecl::shut(VERB_SHUT, core_decls::setting::Loss::SecretLeaving),
        ];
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

    pub(super) fn fixture() -> Vault {
        let decl = pack_decl();
        let body = Arc::new(verbs(decl.pin(), |_| Ok(Answer::default())));
        Vault::installed(open_args(vec![decl], vec![body]))
    }

    #[track_caller]
    fn assert_ask(wait: &judge::Waits) {
        let judge::Waits::Ask { plan, .. } = wait else {
            panic!("expected hold, got {wait:?}")
        };
        assert_eq!(plan.mode, core_checkin::Mode::AlwaysAsk);
        assert_eq!(plan.silence, core_checkin::Silence::Hold);
    }

    impl Vault {
        fn additional_owner(&mut self, kind: PersonKind, label: &str) -> PersonId {
            let mut keys = Keystore::in_memory();
            let key = keys.generate();
            let person = self.join(kind, label, &keys, &key);
            if kind == PersonKind::Agent {
                self.name_agent(person);
            }
            self.settle(MAKE_OWNER, &Holder::person(person));
            person
        }

        pub(super) fn give_member(&mut self, person: PersonId) -> core_grant::GrantId {
            let holder = Holder::person(person);
            self.settle(
                GIVE_ROLE,
                &RoleArgs {
                    holder,
                    role: roles::MEMBER,
                    reach: Reach::Vault,
                },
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
            self.grant(Holder::person(person), &[power])
        }

        fn give_holder(
            &mut self,
            holder: Holder,
            powers: &[Name],
            reach: Reach,
            line_maxima: BTreeMap<Id, u64>,
        ) -> core_grant::GrantId {
            let mut grant = Give::new(
                holder,
                None,
                powers.iter().cloned().collect(),
                reach,
                GrantKind::Ordinary,
            );
            grant.line_maxima = line_maxima;
            self.issue_grant(grant)
        }

        fn widen_grant(
            &mut self,
            grant: core_grant::GrantId,
            holder: Holder,
            powers: &[Name],
            reach: Reach,
            line_maxima: BTreeMap<Id, u64>,
        ) {
            let mut wider = Give::new(
                holder,
                None,
                powers.iter().cloned().collect(),
                reach,
                GrantKind::Ordinary,
            );
            wider.line_maxima = line_maxima;
            wider.widens = Some(grant);
            self.settle(GIVE, &wider);
        }
    }

    pub(super) fn make_power(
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

    use core_grant::{Basis, GrantId, Under};
    use judge::ActPowerJudgedRoute::{self as Route, *};

    fn owner_grant(read: &ReadState, owner: Holder) -> GrantId {
        read.folded
            .grant
            .standing_of(&owner)
            .into_iter()
            .find(|g| is_owner_grant(g))
            .expect("owner grant")
            .id
    }

    fn freeze_owner(read: &ReadState, owner: Holder, agent: Holder) -> LaunchCeiling {
        let ceiling = LaunchCeiling::freeze(read, owner, agent, None).expect("freeze owner");
        let cells = &ceiling
            .holders
            .iter()
            .find(|c| c.holder == owner)
            .expect("owner in ceiling")
            .cells;
        assert_eq!(cells.len(), 1);
        assert!(cells[0].is_owner);
        ceiling
    }

    fn shipped_power() -> Name {
        act_power_name(VERB_SHIPPED.as_str()).expect("shipped power")
    }

    impl Admission {
        fn shipped(
            read: &ReadState,
            actor: ProvedActor,
            origin: Origin,
            holder: Holder,
            place: Place,
            power: judge::Power,
        ) -> Self {
            let flight = make_flight(read, &VERB_SHIPPED, origin, actor.clone(), place);
            let judged = make_judged(read, &VERB_SHIPPED, actor, holder, place, power);
            Self { flight, judged }
        }

        fn member(
            read: &ReadState,
            agent: Holder,
            place: Place,
            grant: GrantId,
            route: Route,
            owner: PersonId,
        ) -> Self {
            let origin = match route {
                Forwarded => forwarded_origin(&pack_decl(), agent),
                NestedNonForwarded { .. } => Origin::Nested {
                    outer: CallId::of(&[b"nested"]),
                    chain: vec![agent],
                    fills: None,
                    in_fill: 0,
                    audience: Vec::new(),
                    bound: Vec::new(),
                    read: Vec::new(),
                    carried: None,
                    ordinal: 0,
                },
                CarriedOrForAnother => Origin::Work {
                    pack: PACK,
                    work: tid("descendant-work"),
                },
                Direct { .. } => panic!("expected a carried route"),
            };
            let basis = if route == CarriedOrForAnother {
                GrantBasis::Explicit {
                    grant,
                    giver: Some(owner),
                }
            } else {
                GrantBasis::Role {
                    role: roles::MEMBER,
                    membership_grant: grant,
                    giver: None,
                    from_default: true,
                }
            };
            let allowed = Allowed {
                under: vec![Under {
                    holder: agent,
                    basis: Basis::Grant(grant),
                }],
                line_maxima: BTreeMap::new(),
            };
            let power = make_power(
                read,
                shipped_power(),
                vec![agent],
                place,
                allowed,
                basis,
                route,
            );
            Self::shipped(read, carried_actor(agent), origin, agent, place, power)
        }

        #[track_caller]
        fn check_layer(&self, read: &ReadState, cut: &ActiveCut, expected: Result<(), Name>) {
            let Self { flight, judged } = self;
            let layer = &cut.record.ceilings[0];
            let admitted = admit_ceiling_layer(read, layer, flight, judged, &judged.power.allowed);
            assert_eq!(admitted.map_err(|e| e.word), expected);
            self.check(read, cut, expected);
        }
    }

    #[test]
    fn owner_launched_run_admits_agent_act_power_on_non_direct_routes() {
        let mut fx = fixture();
        let owner = Holder::person(fx.owner);
        let agent = fx.agent("Agent");
        let holder = Holder::person(agent);
        let role = fx.give_member(agent);
        let explicit = fx.give_explicit(agent, shipped_power());
        let place = Place::whole_world(tid("world"));
        let read = fx.read_state();
        let ceiling = freeze_owner(&read, owner, holder);
        let active = make_active_cut(&read, &pack_decl(), vec![ceiling], owner, agent, place);
        for (route, grant) in [
            (Forwarded, role),
            (NestedNonForwarded { for_self: true }, role),
            (NestedNonForwarded { for_self: false }, role),
            (CarriedOrForAnother, explicit),
        ] {
            Admission::member(&read, holder, place, grant, route, fx.owner).check_layer(
                &read,
                &active,
                Ok(()),
            );
        }
    }

    #[test]
    fn descendant_run_admits_via_ancestor_owner_until_owner_grant_revoked() {
        let mut fx = fixture();
        let parent = fx.agent("Parent");
        let child = fx.agent("Child");
        let parent_grant = fx.give_member(parent);
        let child_grant = fx.give_member(child);
        let launching = fx.additional_owner(PersonKind::Human, "LaunchingOwner");
        let [owner, a, b] = [launching, parent, child].map(Holder::person);
        let place = Place::whole_world(tid("descendant-world"));
        let live = fx.read_state();
        let ancestor = freeze_owner(&live, owner, a);
        let inner = LaunchCeiling::freeze(&live, a, b, None).expect("freeze child");
        let cut = make_active_cut(&live, &pack_decl(), vec![ancestor, inner], a, child, place);
        let call = |read| Admission::member(read, b, place, child_grant, Forwarded, launching);
        let before = call(&live);
        assert!(!layer_holds_all_persons(
            &cut.record.ceilings[0],
            &before.flight.origin,
            &before.judged.power
        ));
        before.check_layer(&live, &cut, Ok(()));

        fx.take_back(owner_grant(&live, owner));
        assert!(!fx.gate.folded.owners().contains(&launching));
        let after = fx.read_state();
        for (holder, grant) in [(a, parent_grant), (b, child_grant)] {
            assert!(
                after
                    .folded
                    .grant
                    .standing_of(&holder)
                    .iter()
                    .any(|g| g.id == grant)
            );
        }
        call(&after).check_layer(&after, &cut, Err(RUN_NARROWED));
    }

    #[test]
    fn non_owner_grade_owner_in_asked_still_refused_in_ancestor_layer() {
        let mut fx = fixture();
        let agent = fx.agent("Agent");
        let other = fx.agent("Other");
        fx.give_member(agent);
        let grant = fx.give_member(other);
        let [owner, a, b] = [fx.owner, agent, other].map(Holder::person);
        let place = Place::whole_world(tid("owner-grade-world"));
        let read = fx.read_state();
        let owner_id = owner_grant(&read, owner);
        let ceiling = freeze_owner(&read, owner, a);
        let cut = make_active_cut(&read, &pack_decl(), vec![ceiling], owner, agent, place);
        let basis = GrantBasis::Owner { grant: owner_id };
        let mut allowed = Allowed {
            under: vec![
                Under {
                    holder: owner,
                    basis: Basis::Owner(owner_id),
                },
                Under {
                    holder: b,
                    basis: Basis::Grant(grant),
                },
            ],
            line_maxima: BTreeMap::new(),
        };
        let low = Direct {
            direct_owner_eligible: false,
        };
        for (origin, route, owner_grade, expected) in [
            (Origin::Host, low.clone(), false, Err(RUN_NARROWED)),
            (
                forwarded_origin(&pack_decl(), owner),
                Forwarded,
                false,
                Err(RUN_NARROWED),
            ),
            (
                Origin::Host,
                Direct {
                    direct_owner_eligible: true,
                },
                true,
                Ok(()),
            ),
        ] {
            let power = make_power(
                &read,
                shipped_power(),
                vec![owner, b],
                place,
                allowed.clone(),
                basis.clone(),
                route,
            );
            assert!(!layer_holds_all_persons(
                &cut.record.ceilings[0],
                &origin,
                &power
            ));
            let actor = ProvedActor::Person(Proved {
                person: fx.owner,
                kind: PeopleProofKind::SignIn,
                strength: Strength::HostWord,
                owner_grade,
            });
            Admission::shipped(&read, actor, origin, owner, place, power)
                .check_layer(&read, &cut, expected);
        }

        let pack = core_decls::grant::pack_holder(&PACK);
        allowed.under.insert(
            0,
            Under {
                holder: pack,
                basis: Basis::Itself,
            },
        );
        let mut power = make_power(
            &read,
            shipped_power(),
            vec![pack],
            place,
            allowed,
            basis,
            low,
        );
        let way = OnTheWay {
            asked: vec![owner, b],
            power: shipped_power(),
            reach: Reach::At(place),
        };
        power.on_the_way = Some(way.clone());
        let origin = Origin::Nested {
            outer: CallId::of(&[b"outer-fill"]),
            chain: vec![owner, b],
            in_fill: 1,
            fills: Some(Fill {
                line: PortCall::new(Name::new("runcutact.port"), Name::new("op")),
                by_pack: PACK,
                by_verb: VERB_SHIPPED,
                depth: 1,
                on_the_way: way,
            }),
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: None,
            ordinal: 0,
        };
        Admission::shipped(&read, carried_actor(owner), origin, owner, place, power).check_layer(
            &read,
            &cut,
            Err(RUN_NARROWED),
        );
    }

    #[test]
    fn p10_contributors_propagate_through_nested_calls_and_reset_only_on_clean_rehydrate() {
        use crate::call::nested::tests::with_nested_call;
        use crate::core_body::part_a::scope::RELEASE;
        use crate::judge::{self, Waits};
        use core_checkin::port::Sureness;
        use core_checkin::{
            Act, Actor, AskTo, ContributorBasis, ContributorKind, ContributorSubject, DecideIn,
            Decision, GoBasis, Guards, Mode, ModeInForce, Silence, Start, Undo, Whom, act_classes,
            classes, decide_with_contributors,
        };
        use core_decls::grant::powers;
        use core_decls::setting::Value;
        use core_grant::{Allowed, Verdict};
        use core_rows::store::{Change, Stamp};
        use core_setting::SettingPlace;

        let mut fixture = fixture();
        let world = vault_place();
        let owner_p = fixture.owner;
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let runner_p = fixture.join(PersonKind::Agent, "trusted-runner", &keys, &key);
        fixture.name_agent(runner_p);
        fixture.give_explicit(runner_p, VERB_SHIPPED);
        fixture.give_explicit(runner_p, shipped_power());
        let guest_p = fixture.admit(PersonKind::Human, "guest-author");
        let ctx_p = fixture.admit(PersonKind::Human, "context-author");
        let tool_p = fixture.admit(PersonKind::Human, "tool-author");
        let inadmissible_p = PersonId(tid("inadmissible-spam"));

        fixture.give_explicit(runner_p, powers::SHARE_OWN);
        fixture.give_explicit(runner_p, powers::WORK);
        fixture.set_mode(
            classes::OUTBOUND_SEND,
            Whom::Person(runner_p),
            Mode::NeverAsk,
        );
        let apply_as = |fixture: &mut Vault, who: Id, batch: Batch| {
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
        let open = |read: &ReadState, scope: RunCutRef, parent: Option<&ActiveCut>, starter| {
            open_cut(
                read,
                OpenCutArgs {
                    work: WorkId(scope.work),
                    opening_act: scope.opening_act,
                    opening_request: scope.binding,
                    pack: &PACK,
                    work_kind: &VERB_SHIPPED,
                    launch_place: world,
                    starter: Holder::person(starter),
                    agent: runner_p.0,
                    session: None,
                    cut: RunCut::default(),
                    powers: None,
                    seat: None,
                    run_id_override: None,
                    spawn: None,
                    preserve_child_agent: false,
                    parent,
                    prior: None,
                    hold_ceiling: None,
                },
            )
            .expect("open cut")
        };
        let scope = |label: &str| {
            let work = WorkId(tid(&format!("{label}-work")));
            let opening_act = tid(&format!("{label}-act"));
            RunCutRef {
                work: work.0,
                opening_act,
                binding: binding_id(work, opening_act),
            }
        };
        let read_root = fixture.read_state();
        let root_ref = scope("root");
        let root_act = root_ref.opening_act;
        apply_as(
            &mut fixture,
            owner_p.0,
            open(&read_root, root_ref, None, owner_p),
        );
        let root_rec = read_verified_record(&fixture.gate.store.snapshot(), &root_ref)
            .expect("root RunCutRecord verifies");
        assert!(root_rec.contributor_ids().contains(&owner_p.0));
        assert!(root_rec.contributor_ids().contains(&runner_p.0));

        let read = fixture.read_state();
        let active_root = active_cut(&read, root_rec);
        let child_ref = scope("child");
        let req = Caller::Device(&keys, &key).request(
            &fixture.gate,
            CallId(root_act),
            VERB_SHIPPED,
            ActInput::default().encode(),
            read.times,
        );
        let (child_batch, ledger) =
            with_nested_call(&mut fixture.gate, req, read.times, None, |calls, _| {
                calls.with_run_cut(Some(root_ref), None, None);
                for (person, kind, source, admitted) in [
                    (guest_p, ContributorKind::TurnAuthor, "turn", true),
                    (ctx_p, ContributorKind::ContextAuthor, "context", true),
                    (tool_p, ContributorKind::ToolAuthor, "tool", true),
                    (inadmissible_p, ContributorKind::TurnAuthor, "spam", false),
                ] {
                    calls.record_contributor(person.0, kind, Some(tid(source)), admitted);
                }
                (
                    open(&read, child_ref, Some(&active_root), runner_p),
                    calls.contributor_ledger(),
                )
            });
        apply_as(&mut fixture, runner_p.0, child_batch);
        let mut child_rec = read_verified_record(&fixture.gate.store.snapshot(), &child_ref)
            .expect("child RunCutRecord verifies");

        let expected = BTreeSet::from([owner_p.0, runner_p.0, guest_p.0, ctx_p.0, tool_p.0]);
        assert_eq!(ledger.person_ids(), expected);
        assert_eq!(child_rec.contributor_ids(), expected);
        child_rec.rename_fork("fork");
        let mut leaf = (*active_root.record).clone();
        let local = tid("leaf author");
        leaf.record_contributor(local, ContributorKind::ContextAuthor, None, true);
        child_rec.propagate_contributors_to(&mut leaf);
        let mut inherited = expected.clone();
        inherited.insert(local);
        assert_eq!(leaf.contributor_ids(), inherited);
        assert_eq!(leaf.contributors.fork_label.as_deref(), Some("fork"));
        assert_eq!(child_rec.contributors.fork_label.as_deref(), Some("fork"));
        for (carried_turns, carried_context, carried_tool_outputs) in [
            (1, 0, 0),
            (0, 1, 0),
            (0, 0, 1),
            (1, 1, 1),
            (usize::MAX, 0, 1),
        ] {
            let dirty = CleanCheckpoint {
                checkpoint_id: tid("dirty"),
                carried_turns,
                carried_context,
                carried_tool_outputs,
            };
            assert!(!child_rec.rehydrate_if_clean(&dirty));
            assert_eq!(child_rec.contributor_ids(), expected);
            assert_eq!(child_rec.contributors.checkpoint_epoch, 0);
        }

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

        let subjects = |read: &ReadState, record: &RunCutRecord| {
            let pairs = record
                .contributors
                .contributors
                .iter()
                .map(|c| (PersonId(c.person), c.kind))
                .collect::<Vec<_>>();
            judge::contributor_subjects_for(read, &runner_facts, &runner_power, &pairs)
        };
        let live_subjects = subjects(&read_seed, &child_rec);
        for (person, mode) in [(guest_p, Mode::AlwaysAsk), (owner_p, Mode::NeverAsk)] {
            assert!(
                live_subjects
                    .iter()
                    .any(|s| s.person == person && s.mode == mode)
            );
        }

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
        assert_ask(&judged_seed.wait);
        assert_eq!(ev_seed.effective_basis, ContributorBasis::Contributors);
        assert!(!ev_seed.basis_override_authorized);
        assert!(ev_seed.triggered_by_ask);
        assert!(ev_seed.triggering_contributors.contains(&guest_p));
        assert!(ev_seed.evaluated_subjects.contains(&guest_p));

        let mut set_basis = |person: PersonId, basis: &str| {
            let batch = core_setting::set(
                &fixture.gate.store.snapshot(),
                &fixture.gate.tables.keys,
                &core_scope::KEY_CONTRIBUTOR_BASIS,
                SettingPlace::Vault,
                Value::Text(basis.into()),
            )
            .expect("setting");
            apply_as(&mut fixture, person.0, batch);
            fixture.read_state()
        };
        let wait = |read: &ReadState, subjects: &[ContributorSubject]| {
            judge::does_it_wait_with_contributors(
                read,
                &runner_facts,
                &runner_power,
                None,
                None,
                subjects,
            )
            .expect("contributor judgment")
        };
        let unauthorized = set_basis(guest_p, "acting_only");
        let (guest_wait, guest) = wait(&unauthorized, &live_subjects);
        assert!(matches!(guest_wait, Waits::Ask { .. }));
        assert_eq!(guest.requested_basis, ContributorBasis::ActingOnly);
        assert_eq!(guest.effective_basis, ContributorBasis::Contributors);
        assert!(!guest.basis_override_authorized);

        let authorized = set_basis(owner_p, "acting_only");
        let (owner_wait, ev_override) = wait(&authorized, &live_subjects);
        assert!(matches!(owner_wait, Waits::Go(GoBasis::NeverAskByRow(_))));
        assert_eq!(ev_override.effective_basis, ContributorBasis::ActingOnly);
        assert!(ev_override.basis_override_authorized);
        assert!(ev_override.recorded_contributors.contains(&guest_p));
        assert_eq!(ev_override.evaluated_subjects, vec![runner_p]);
        assert!(ev_override.triggering_contributors.is_empty());
        for (person, rate, spend) in [
            (guest_p, true, true),
            (runner_p, true, false),
            (runner_p, false, true),
        ] {
            let mut varied = live_subjects.clone();
            let subject = varied
                .iter_mut()
                .find(|s| s.person == person)
                .expect("subject");
            subject.rate_exceeded = rate;
            subject.spend_exceeded = spend;
            let (decision, evidence) = wait(&authorized, &varied);
            assert!(evidence.basis_override_authorized);
            if person == guest_p {
                assert!(matches!(decision, Waits::Go(_)));
                assert!(evidence.triggering_contributors.is_empty());
            } else {
                assert_ask(&decision);
                assert_eq!(evidence.triggered_by_rate, rate);
                assert_eq!(evidence.triggered_by_spend, spend);
                assert_eq!(evidence.triggering_contributors, [runner_p]);
            }
        }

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

        for (class, model, owners, window, asks) in [
            (
                classes::WIDEN_OTHERS_GRANT,
                Some(Sureness::Sure),
                1,
                0,
                true,
            ),
            (classes::REVERSIBLE_WORK, Some(Sureness::Sure), 1, 0, true),
            (classes::OUTBOUND_SEND, Some(Sureness::Sure), 1, 0, false),
            (classes::ERASE, None, 2, 5_000, true),
        ] {
            let act = Act {
                held_act: tid(class.as_str()),
                effect: tid(&format!("eff-{class}")),
                class: class.clone(),
                reaches: BTreeSet::new(),
                undo: if window > 0 {
                    Undo::OneWay
                } else {
                    Undo::Undoable
                },
                reach: Reach::Vault,
                place: world,
                reads_only: false,
                own_data: None,
                owner_own: None,
                statutory_request: false,
            };
            let input = DecideIn {
                act: &act,
                actor: &trusted_runner_actor,
                power: &power_yes,
                mode: &never_mode,
                class: all_classes.iter().find(|c| c.class == class),
                standing: None,
                model,
                live_owners: owners,
                veto_window_ms: window,
                quorum_holders: None,
            };
            if window > 0 {
                let base = core_checkin::decide_with_guards(&input, &guards);
                assert!(
                    matches!(base,Decision::Ask(p) if p.mode==Mode::NeverAsk && p.proof.answer.is_none())
                );
            }
            let (decision, evidence) = decide_with_contributors(
                &input,
                &guards,
                ContributorBasis::Contributors,
                false,
                &guest_unsure_subject,
            );
            assert_eq!(evidence.triggered_by_ask, asks, "{class}");
            if !asks {
                assert!(matches!(decision, Decision::Go(_)));
                continue;
            }
            let Decision::Ask(plan) = decision else {
                panic!("{class} must ask")
            };
            assert_eq!(plan.mode, Mode::AskWhenUnsure);
            if window > 0 {
                assert_eq!(plan.to, AskTo::Ladder);
                assert!(plan.proof.answer.is_some());
                assert_eq!(plan.proof.window_ms, Some(window));
                assert_eq!(plan.silence, Silence::Hold);
            }
        }

        let read_clean = set_basis(owner_p, "contributors");
        assert!(child_rec.rehydrate_if_clean(&CleanCheckpoint::genuinely_clean(tid("clean"))));
        assert!(child_rec.contributor_ids().is_empty());
        assert_eq!(child_rec.contributors.checkpoint_epoch, 1);
        let (wait_clean, ev_clean) = wait(&read_clean, &subjects(&read_clean, &child_rec));
        assert!(matches!(wait_clean, Waits::Go(GoBasis::NeverAskByRow(_))));
        assert_eq!(ev_clean.effective_basis, ContributorBasis::Contributors);
        assert!(!ev_clean.basis_override_authorized);
        assert!(ev_clean.recorded_contributors.is_empty());
        assert!(ev_clean.triggering_contributors.is_empty());
        assert_ne!(ev_clean, ev_override);
    }

    #[test]
    fn p10_outcome_standing_grant_bookkeeping_not_held_while_outbound_still_asks() {
        use crate::call::{judge_flight, run_clearing};
        use crate::judge::{self, Waits};
        use core_checkin::{Mode, Whom, classes};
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

        let key = book_key.clone();
        let body = Arc::new(verbs(
            d.pin(),
            move |Call {
                      verb: name,
                      view,
                      input,
                      core,
                      ..
                  }| {
                if *name == V_ON_OUTCOME {
                    assert!(
                        view.get(&key).is_some(),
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
            },
        ));
        let mut vault = Vault::installed(open_args(vec![d], vec![body]));
        let world = vault_place();
        let carrier_p = vault.admit(PersonKind::Human, "carrier");
        let runner_p = vault.agent("agent-runner");
        let ai_owner_p = vault.additional_owner(PersonKind::Agent, "ai-owner");
        vault.give_explicit(runner_p, V_PLAIN);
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
            vault.set_mode(class_name, whom, mode);
        }
        let Vault {
            mut gate,
            mut seq,
            owner: owner_p,
        } = vault;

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

        let outcome = |gate: &mut Gate, ms: u64, tag: &[u8], args: &[u8]| {
            run_clearing(
                gate,
                CallReq {
                    call: CallId::of(&[tag]),
                    verb: V_ON_OUTCOME,
                    input: ActInput {
                        args: args.to_vec(),
                        ..ActInput::default()
                    }
                    .encode(),
                    presented: Presented::OneMachine,
                    for_whom: None,
                    place: world,
                },
                Origin::Outcome { pack: OPACK },
                Vec::new(),
                at(ms),
            )
        };
        let book =
            |value: u64| Batch::new().put(Draft::of(book_key.clone(), BOOK_TABLE, world, &value));
        apply_as(&mut gate, &mut seq, owner_p.0, book(41));
        seq += 10;
        assert_eq!(
            done(outcome(&mut gate, seq, b"control", b"outbound")).0,
            b"answered"
        );
        apply_as(&mut gate, &mut seq, carrier_p.0, book(42));
        let book_ver = gate
            .store
            .snapshot()
            .get(&book_key)
            .expect("book row stored")
            .version();

        seq += 10;
        assert_eq!(
            done(outcome(&mut gate, seq, b"book", b"bookkeep")).0,
            b"answered"
        );
        seq += 10;
        let (held, _) = refused(outcome(&mut gate, seq, b"send", b"outbound"));
        assert_eq!(held.word, Name::new("outcomebook.port_held"));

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

        for (in_outcome, heard_rows) in [(false, None), (true, Some(Arc::new(Vec::new())))] {
            let mut call = make_flight(
                &read,
                &V_PLAIN,
                nested_pack_origin.clone(),
                pack_actor.clone(),
                world,
            );
            call.from_outer = FromOuter {
                inside_own_work: true,
                in_outcome,
                heard_rows,
                ..FromOuter::default()
            };
            assert_ask(
                &judge_flight(&gate, &read, &call, true)
                    .expect("pack check-in")
                    .wait,
            );
        }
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

        for (person, grade, can_go) in [
            (owner_p, true, true),
            (ai_owner_p, true, false),
            (runner_p, false, false),
        ] {
            let call = nested_for(person, grade);
            let judged = judge_flight(&gate, &read, &call, true).expect("person check-in");
            if can_go {
                assert!(matches!(judged.wait, Waits::Go(_)));
            } else {
                assert_ask(&judged.wait);
            }
        }
    }

    #[test]
    fn p10_hearing_spawned_job_preserves_heard_rows_contributors_in_checkin_and_nested_calls() {
        use crate::call::held::FrozenOrigin;
        use crate::call::{judge_flight_or_shortfall, run_body_with_input};
        use crate::core_body::part_a::scope::{ADD_TO_ROOM, MAKE_ROOM, Nothing, RoomAdd};
        use crate::judge::{ProvedActor, Waits};
        use crate::tick::{CoreCommit, land};
        use core_checkin::{ContributorKind, Mode, Whom, classes};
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
        let child_cut_req = Arc::new(Mutex::new(
            None::<(ReadState, WorkId, Id, PersonId, PersonId)>,
        ));
        let requested = child_cut_req.clone();
        let observed = obs.clone();
        let body = Arc::new(verbs(
            decl.pin(),
            move |Call {
                      verb: name,
                      context: cx,
                      view,
                      input,
                      core,
                  }| {
                if *name == H_HEAR {
                    let heard = HeardChanges::read(input)?;
                    let mut obs = observed.lock().unwrap();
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
                    observed.lock().unwrap().nested_held.push(was_held);
                    if let Some((read_snap, child_work, child_act, owner_p, runner_p)) =
                        requested.lock().unwrap().take()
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
                        observed.lock().unwrap().child_cut_batch = Some(batch);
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
            },
        ));
        let mut vault = Vault::installed(open_args(vec![decl], vec![body]));
        vault.tick();
        let owner_p = vault.owner;
        let guest_p = vault.admit(PersonKind::Human, "hear-guest");
        let runner_p = vault.admit(PersonKind::Agent, "hear-runner");

        for (whom, mode) in [
            (Whom::Everyone, Mode::NeverAsk),
            (Whom::Person(guest_p), Mode::AlwaysAsk),
        ] {
            vault.set_mode(classes::REVERSIBLE_WORK, whom, mode);
        }

        let whole = vault_place();
        let room_place = Place {
            relationship: Axis::One(tid("p10-hear-room-place")),
            ..whole
        };
        let room_args = |args| ActInput {
            place: Some(room_place),
            args,
            ..ActInput::default()
        };
        let (out, _) = done(vault.call_at(MAKE_ROOM, room_args(encode(&Nothing)), whole));
        let room_id = postcard::from_bytes::<Id>(&out).expect("room id");
        let add = RoomAdd {
            room: room_id,
            who: guest_p.0,
            history: History::Full,
            role: None,
        };
        done(vault.call_at(ADD_TO_ROOM, room_args(encode(&add)), whole));

        let Vault {
            mut gate, mut seq, ..
        } = vault;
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

        for _ in 0..3 {
            seq += 10;
            gate.tick(at(seq), TickBudget::default());
        }
        assert!(
            obs.lock().unwrap().heard_keys.contains(&t_key),
            "real hearing must fire on guest-authored turn row"
        );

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

        let child_work = WorkId(tid("p10-hear-child-work"));
        let child_act = tid("p10-hear-child-act");
        for (tag, from_outer, held) in [
            ("control", FromOuter::default(), false),
            ("deferred", restored_outer, true),
        ] {
            seq += 10;
            let read = gate.read_state(at(seq));
            let mut flight = make_flight(
                &read,
                &H_JOB,
                frozen.thaw(),
                ProvedActor::Pack(HPACK),
                whole,
            );
            flight.call = CallId(tid(tag));
            flight.request = tid(tag);
            flight.from_outer = from_outer;
            assert!(flight.heard.is_none());
            let checked = judge_flight_or_shortfall(&gate, &read, &flight, true)
                .ok()
                .expect("job check-in");
            if held {
                assert_ask(&checked.wait);
                *child_cut_req.lock().unwrap() = Some((
                    gate.read_state(at(seq)),
                    child_work,
                    child_act,
                    owner_p,
                    runner_p,
                ));
            } else {
                assert!(matches!(checked.wait, Waits::Go(_)));
            }

            // Run the same body under both contributor histories, independently of its outer hold.
            let judged = judge_flight_or_shortfall(&gate, &read, &flight, false)
                .ok()
                .expect("job execution");
            run_body_with_input(&mut gate, &flight, &judged, at(seq), &flight.input)
                .expect("job body");
            assert_eq!(obs.lock().unwrap().nested_held.last(), Some(&held), "{tag}");
        }
        assert_eq!(obs.lock().unwrap().nested_held, [false, true]);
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

        let mut vault = Vault::installed(open_args(vec![decl], vec![body]));
        vault.tick();
        let owner_p = vault.owner;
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

        for (label, launch, initial_read, cut) in [
            (
                "places",
                alpha,
                world,
                RunCut {
                    places: Some([alpha].into()),
                    ..RunCut::default()
                },
            ),
            ("frozen", world, alpha, RunCut::default()),
        ] {
            let agent = vault.agent(label);
            let holder = Holder::person(agent);
            vault.give_holder(holder, &verb_powers, Reach::At(world), BTreeMap::new());
            vault.give_holder(
                holder,
                &[powers::READ],
                Reach::At(initial_read),
                BTreeMap::new(),
            );
            let run = open_running_cut(&mut vault.gate, &mut vault.seq, label, agent, launch, cut);
            if initial_read == alpha {
                vault.give_holder(holder, &[powers::READ], Reach::At(beta), BTreeMap::new());
            }

            let read = vault.read_state();
            let gate = &mut vault.gate;
            let before = gate.seq();
            for (place, scope, coverage, sight) in [
                (beta, None, (true, true), true),
                (alpha, Some(run), (true, false), true),
                (beta, Some(run), (true, false), false),
            ] {
                let body = nested_flight(&read, "sight", &V_SIGHT, agent, place, scope);
                let select = nested_flight(&read, "select", &V_SELECT, agent, place, scope);
                if sight {
                    let judged = judge_flight_or_shortfall(gate, &read, &body, false)
                        .ok()
                        .expect("read allowed");
                    run_body_with_input(gate, &body, &judged, read.times, &body.input)
                        .expect("sight body");
                    assert_eq!(
                        obs.lock().unwrap().port_cover.pop(),
                        Some(coverage),
                        "{label}"
                    );
                } else {
                    let Err(required_power::JudgePowerOutcome::Refused(r)) =
                        judge_flight_or_shortfall(gate, &read, &body, false)
                    else {
                        panic!("{label} read must be refused")
                    };
                    if initial_read == alpha {
                        assert_eq!(r.word, core_grant::words::MISSING_POWER);
                        assert_eq!(
                            r.why,
                            "the readers of this act lack read sight at its place"
                        );
                    } else {
                        assert_eq!(r.word, RUN_NARROWED);
                    }
                    assert!(obs.lock().unwrap().port_cover.is_empty());
                }

                if !sight && launch == alpha {
                    // A denied place short-circuits before selection. Exercise the selector
                    // with this same active cut to check the nested facts it can observe.
                    let active = resolve_ref(&read, &run).expect("running cut");
                    let decl = &select.row.entry.decl;
                    let input = judge::read_input(decl, &select.as_request()).expect("read input");
                    required_power::judge_power_for_flight(
                        gate,
                        &read,
                        &select,
                        decl,
                        &input,
                        Some(&active),
                    );
                } else {
                    assert!(judge_flight_or_shortfall(gate, &read, &select, false).is_ok());
                }
                let mut observed = obs.lock().unwrap();
                assert_eq!(
                    observed.selector_fact_plain.pop(),
                    Some(Some(coverage)),
                    "{label}"
                );
                assert_eq!(observed.selector_fact_sight.pop(), Some(sight), "{label}");
                assert_eq!(gate.seq(), before, "{label} checks must not commit");
            }
        }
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

    fn seat_fixture() -> Vault {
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
            dispatch_decl,
            seat_decl,
            model_decl,
            wirefill_decl,
            agentdef_decl,
        ];
        let bodies = decls
            .iter()
            .map(|d| {
                Arc::new(verbs(d.pin(), |_| Ok(Answer::default())))
                    as Arc<dyn CompiledBody + Send + Sync>
            })
            .collect();
        Vault::installed(open_args(decls, bodies))
    }

    struct SeatRun {
        vault: Vault,
        starter: PersonId,
        agent: PersonId,
        home: Place,
    }

    impl SeatRun {
        fn new() -> Self {
            let mut vault = seat_fixture();
            let starter = vault.admit(PersonKind::Human, "starter");
            let agent = vault.agent("agent");
            let home = Place {
                facet: Axis::One(tid("seat-home")),
                ..vault_place()
            };
            Self {
                vault,
                starter,
                agent,
                home,
            }
        }

        fn grant(&mut self, pack: Name, powers: &[Name]) -> core_grant::GrantId {
            self.vault.grant(judge::pack_holder(&pack), powers)
        }

        fn freeze(&self, read: &ReadState) -> LaunchCeiling {
            LaunchCeiling::freeze(
                read,
                Holder::person(self.starter),
                Holder::person(self.agent),
                None,
            )
            .expect("launch")
        }

        fn cut(&self) -> RunCut {
            RunCut {
                verbs: Some(BTreeSet::new()),
                places: Some([self.home].into()),
                ..RunCut::default()
            }
        }

        fn active(
            &self,
            read: &ReadState,
            ceilings: Vec<LaunchCeiling>,
            spawn: Option<spawn::SpawnBinding>,
        ) -> ActiveCut {
            let pin = |name: Name| {
                self.vault
                    .gate
                    .compiled
                    .iter()
                    .find(|d| d.name == name)
                    .expect("compiled pack")
                    .pin()
            };
            active_cut(
                read,
                RunCutRecord {
                    binding: tid("seat-inner-binding"),
                    work: tid("seat-inner-work"),
                    opening_act: tid("seat-inner-opening"),
                    run_id: tid("seat-inner-run"),
                    parent: None,
                    agent: self.agent.0,
                    starter: Holder::person(self.starter),
                    pack: spawn::DISPATCH_PACK,
                    pin: pin(spawn::DISPATCH_PACK),
                    work_kind: spawn::DISPATCH_STEP,
                    session: None,
                    launch_place: self.home,
                    cut: self.cut(),
                    powers: Some(BTreeSet::new()),
                    seat: Some(pin(SEAT_PACK)),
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

        fn call(&self, read: &ReadState, verb: Name, for_whom: Option<Holder>) -> Admission {
            let outer = CallId::of(&[b"seat-inner-outer"]);
            let dispatch = judge::pack_holder(&spawn::DISPATCH_PACK);
            let mut chain = vec![dispatch, judge::pack_holder(&SEAT_PACK)];
            let fills = (verb == WIREFILL_SERVE).then(|| {
                chain.push(judge::pack_holder(&MODEL_PACK));
                Fill {
                    line: PortCall::new(crate::tables::ports::MODEL_SLOT, MODEL_SLOT_SERVE),
                    by_pack: MODEL_PACK,
                    by_verb: MODEL_GENERATE,
                    depth: 1,
                    on_the_way: OnTheWay {
                        asked: chain.clone(),
                        power: MODEL_GENERATE,
                        reach: Reach::At(self.home),
                    },
                }
            });
            let origin = Origin::Nested {
                outer,
                chain: chain.clone(),
                in_fill: u8::from(fills.is_some()),
                fills,
                audience: Vec::new(),
                bound: Vec::new(),
                read: Vec::new(),
                carried: None,
                ordinal: 0,
            };
            let actor = ProvedActor::Carried {
                outer,
                first: dispatch,
                chain,
                owner_grade: false,
                sign_in_alone: false,
            };
            let mut flight = make_flight(read, &verb, origin, actor, self.home);
            flight.call = CallId::of(&[b"seat-inner-call", verb.as_str().as_bytes()]);
            flight.for_whom = for_whom;
            if verb == spawn::AGENTDEF_GET {
                flight.input = encode_agentdef_get_input(tid("seat-fork-def"), 1);
            }
            flight.from_outer.work_of_try = Some(WorkId(tid("seat-inner-work")));
            let decl = &flight.row.entry.decl;
            let power = match &flight.origin {
                Origin::Nested {
                    fills: Some(fill), ..
                } => judge::judge_fill_power(
                    read,
                    decl,
                    judge::pack_holder(&WIREFILL_PACK),
                    &fill.on_the_way,
                    &flight.actor,
                    for_whom,
                    &self.home,
                ),
                _ => judge::judge_power(read, decl, &flight.actor, for_whom, &self.home),
            }
            .expect("live grants cover this call");
            if let Some(holder) = for_whom {
                assert!(power.asked.contains(&holder));
            }
            let judged = make_judged(
                read,
                &verb,
                flight.actor.clone(),
                for_whom.unwrap_or(dispatch),
                self.home,
                power,
            );
            Admission { flight, judged }
        }
    }

    struct Admission {
        flight: Flight,
        judged: Judged,
    }

    impl Admission {
        #[track_caller]
        fn check(&self, read: &ReadState, cut: &ActiveCut, expected: Result<(), Name>) {
            let Self { flight, judged } = self;
            let allowed = &judged.power.allowed;
            let admission = admit_cut_after_power(read, cut, flight, judged);
            let commit = admit_cut_pre_commit(read, cut, flight, judged, allowed, &Batch::new());
            assert_eq!(
                admission.map_err(|e| e.word),
                expected,
                "admission: {:?}",
                judged.verb.name
            );
            assert_eq!(
                commit.map_err(|e| e.word),
                expected,
                "pre-commit: {:?}",
                judged.verb.name
            );
        }

        #[track_caller]
        fn seat(&self, read: &ReadState, cut: &ActiveCut, expected: Result<(), Name>) {
            let Self { flight, judged } = self;
            assert!(cut.is_seat_inner_read_or_model_call(flight, &judged.owner, &judged.verb));
            admit_cut(cut, flight, &judged.input, None).expect("inner call");
            assert_eq!(
                allows_power_at(
                    read,
                    cut,
                    flight,
                    judged,
                    &flight.row,
                    &judged.power,
                    flight.place
                ),
                expected.is_ok(),
                "auxiliary power: {:?}",
                judged.verb.name
            );
            self.check(read, cut, expected);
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
        let mut run = SeatRun::new();
        let other = Place {
            facet: Axis::One(tid("seat-other")),
            ..vault_place()
        };
        let wire = judge::pack_holder(&WIREFILL_PACK);
        for pack in [spawn::DISPATCH_PACK, MODEL_PACK] {
            run.grant(pack, &[MODEL_OFFERS, MODEL_GENERATE]);
        }
        let generate = run.grant(SEAT_PACK, &[MODEL_GENERATE]);
        run.vault
            .give_holder(wire, &[WIREFILL_SERVE], Reach::At(other), BTreeMap::new());
        let launch = run.vault.read_state();
        let parent = run.freeze(&launch);
        let initial = run.active(&launch, vec![parent.clone()], None);

        let offers = run.grant(SEAT_PACK, &[MODEL_OFFERS]);
        run.vault.give_holder(
            wire,
            &[WIREFILL_SERVE],
            Reach::At(run.home),
            BTreeMap::new(),
        );
        let live = run.vault.read_state();
        let child = run.freeze(&live);
        let both = run.active(&live, vec![parent, child.clone()], None);
        let current = run.active(&live, vec![child], None);
        for verb in [MODEL_OFFERS, WIREFILL_SERVE] {
            let call = run.call(&live, verb, None);
            call.seat(&live, &initial, Err(RUN_NARROWED));
            call.seat(&live, &both, Err(RUN_NARROWED));
            call.seat(&live, &current, Ok(()));
        }

        run.vault.take_back(offers);
        run.vault.take_back(generate);
        let replacement = run.grant(SEAT_PACK, &[MODEL_OFFERS, MODEL_GENERATE]);
        assert!(![offers, generate].contains(&replacement));
        let regranted = run.vault.read_state();
        for verb in [MODEL_OFFERS, WIREFILL_SERVE] {
            run.call(&regranted, verb, None)
                .seat(&regranted, &current, Err(RUN_NARROWED));
        }
    }

    #[test]
    fn seat_inner_ceiling_blocks_post_launch_budget_line_maxima_raise() {
        let mut run = SeatRun::new();
        let machine = Holder::machine(run.vault.gate.machine());
        let seat = judge::pack_holder(&SEAT_PACK);
        let line_id = core_line::LineId(tid("seat-budget-line"));
        let line = core_line::LineRow {
            line: line_id,
            payer: run.starter.0,
            unit: core_line::Unit::new(core_line::UnitClass::Cash, Name::new("usd")),
            place: run.home,
            issuer: MachineId(run.vault.gate.machine()),
            generation: 0,
        };
        let powers = [MODEL_OFFERS, MODEL_GENERATE];
        run.grant(spawn::DISPATCH_PACK, &powers);
        let seat_grant =
            run.vault
                .give_holder(seat, &powers, Reach::Vault, [(line_id.0, 100)].into());
        let machine_grant = run.vault.give_holder(
            machine,
            &[MODEL_GENERATE],
            Reach::Vault,
            [(line_id.0, 50)].into(),
        );
        let launch = run.vault.read_state();
        let active = run.active(&launch, vec![run.freeze(&launch)], None);

        for (grant, holder) in [(seat_grant, seat), (machine_grant, machine)] {
            run.vault.widen_grant(
                grant,
                holder,
                &powers,
                Reach::Vault,
                [(line_id.0, 500)].into(),
            );
        }
        let raised = run.vault.read_state();
        for (verb, holder, max) in [
            (MODEL_GENERATE, None, 100),
            (MODEL_OFFERS, None, 100),
            (MODEL_GENERATE, Some(machine), 50),
        ] {
            let mut call = run.call(&raised, verb, holder);
            call.seat(&raised, &active, Ok(()));
            for amount in [1, max - 1, max, max + 1, 500] {
                call.judged.money = judge::Money::Hold {
                    line: line.clone(),
                    amount,
                    unit: Name::new("usd"),
                    cap: core_line::Cap::AtMost(1000),
                    person: run.starter.0,
                };
                call.check(
                    &raised,
                    &active,
                    if amount <= max {
                        Ok(())
                    } else {
                        Err(RUN_NARROWED)
                    },
                );
            }
        }
        run.call(&raised, MODEL_OFFERS, Some(machine))
            .seat(&raised, &active, Err(RUN_NARROWED));
    }

    #[test]
    fn seat_inner_ceiling_preserves_launch_time_pack_grants_and_read_of_own_start() {
        let mut run = SeatRun::new();
        let powers = [MODEL_OFFERS, MODEL_GENERATE, spawn::AGENTDEF_GET];
        run.grant(spawn::DISPATCH_PACK, &powers);
        let grant = run.grant(SEAT_PACK, &powers);
        run.grant(MODEL_PACK, &[MODEL_OFFERS, MODEL_GENERATE]);
        run.grant(WIREFILL_PACK, &[WIREFILL_SERVE]);
        let launch = run.vault.read_state();
        let starter = Holder::person(run.starter);
        let def = tid("seat-fork-def");
        let spawn = spawn::SpawnBinding {
            child: tid("seat-fork-child"),
            asker: starter,
            parent_binding: None,
            launch_place: run.home,
            definition: def,
            requested_version: Some(1),
            resolved_version: 1,
            agent: run.agent.0,
            seat: SEAT_PACK,
            need: Name::new("seat.need"),
            prompt: RowKey::by_id(Name::new("notes.note"), tid("seat-prompt")),
            narrowing: None,
            launch_cut: run.cut(),
            fork: Some(make_fork_record(def, 1)),
        };
        let active = run.active(&launch, vec![run.freeze(&launch)], Some(spawn));
        for verb in [MODEL_OFFERS, MODEL_GENERATE, WIREFILL_SERVE] {
            run.call(&launch, verb, None).seat(&launch, &active, Ok(()));
        }

        // Reading the run's own start bypasses the verb cut for the read alone.
        let own = run.call(&launch, spawn::AGENTDEF_GET, None);
        assert!(active.is_read_of_own_start(&own.flight));
        assert!(!active.is_seat_inner_read_or_model_call(
            &own.flight,
            &own.judged.owner,
            &own.judged.verb
        ));
        admit_cut(&active, &own.flight, &own.judged.input, None).expect("own start");
        own.check(&launch, &active, Ok(()));
        let aux = run.call(&launch, MODEL_OFFERS, None);
        assert!(!allows_power_at(
            &launch,
            &active,
            &own.flight,
            &own.judged,
            &aux.flight.row,
            &aux.judged.power,
            run.home
        ));

        run.vault.give_holder(
            starter,
            &[spawn::AGENTDEF_GET],
            Reach::Vault,
            BTreeMap::new(),
        );
        let widened = run.vault.read_state();
        let other = run.call(&widened, spawn::AGENTDEF_GET, Some(starter));
        assert!(active.is_read_of_own_start(&other.flight));
        other.check(&widened, &active, Err(RUN_NARROWED));

        run.vault.take_back(grant);
        assert_ne!(grant, run.grant(SEAT_PACK, &powers));
        let replaced = run.vault.read_state();
        run.call(&replaced, spawn::AGENTDEF_GET, None)
            .check(&replaced, &active, Err(RUN_NARROWED));
    }
}
