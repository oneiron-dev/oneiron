//! Keyed point-index joins for `gate.run_measure`:
//! - `b'r'`: `run_id -> work_id` from committed `gate.run_cut` records;
//! - `b'k'`: `work_id -> WorkBindingEntry` (work kind, task/plan/team/expected spend, active try);
//! - `b'w'`: `try_id -> TryIndexEntry` (running `core_run::activity::Transition` history + fold);
//! - `b'h'`: `(hold_id, take) -> HoldTakeEntry` (disjoint real `core_line::HoldRow` by matched take);
//! - `b'o'`: `slot_id -> OpeningBindingEntry` (opening reservation bound at `reserve`, denied at `deny`);
//! - `b'c'`: `call_id -> CallBindingEntry` (held/intent lifecycle binding across distinct receipts);
//! - `b't'`: `(exact place, task_id) -> TaskStandingEntry` (owner-checked task standing Done);
//! - `b's'`: `(exact place, producer_pack, locator) -> StartBindingEntry` (Start/Finish join);
//! - `b'p'`: `(exact place, task_id) -> PlanBindingEntry` (owner-checked plan/team/expectation).
//!
//! All lookups are O(1) point lookups against `TABLE_RUN_MEASURE_INDEX`; no historical scan per act.
//! Any corrupt, stale, or source-lost index entry is ignored and swept before reuse.

use super::sources::{
    CommitView, DepRole, OpsMask, SourceWitness, all_witnesses_stand, dep_key_for_index,
    index_dep_ops, normalize_witnesses, witness_stands,
};
use super::{
    ActivitySpan, CallContext, CheckOutcome, ExpectedSpend, OpeningDenialMeasure, ProducerMeasure,
    ProducerWitness, RequiredSupport, SettlementBinding, SettlementStage, TeamBinding,
    TeamRedundancy, TryBinding, TryTransitionMeasure, WaitClass, WaitTransition,
};
use crate::Gate;
use crate::kinds::{KIND_RUN_MEASURE_INDEX, TABLE_RUN_MEASURE_INDEX};
use crate::types::{ActHeader, CallId, HeldId, Origin, Receipt, ReceiptEnd, ReceiptId};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::AskId;
use core_line::{HeldFor, HoldId, HoldRow, HoldStage, LineId, LineRow, UnitClass};
use core_pack_api::run_evidence::{
    AttemptRef, FinishFact, PlanFact, ProducerFact, StartFact, TaskFact,
};
use core_people::PersonId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Op, Row, RowKey, Stamp, View};
use core_run::activity::{Life, Observation, Transition, fold, transition};
use core_run::{Executor, JournalEntry, TryId, TryRef, TryRow, WaitRow, WorkId, WorkRow};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const PURPOSE_TASK_KEY: Purpose = Purpose::new("gate.run_measure.task_key");
pub(crate) const PURPOSE_START_KEY: Purpose = Purpose::new("gate.run_measure.start_key");
pub(crate) const PURPOSE_PLAN_KEY: Purpose = Purpose::new("gate.run_measure.plan_key");

const PREFIX_RUN_CUT: u8 = b'r';
const PREFIX_WORK: u8 = b'k';
const PREFIX_TRY: u8 = b'w';
const PREFIX_HOLD: u8 = b'h';
const PREFIX_OPENING: u8 = b'o';
const PREFIX_CALL: u8 = b'c';
const PREFIX_TASK: u8 = b't';
const PREFIX_START: u8 = b's';
const PREFIX_PLAN: u8 = b'p';

// Program producer fragment tags (`pack-program/src/body/run_fact.rs` Part enum).
const PART_REQUEST: u64 = 1;
const PART_REQUIREMENT: u64 = 2;
const PART_ACTION: u64 = 3;
const PART_RESULT: u64 = 4;
const PART_CUT: u64 = 5;
const PART_NOT_STARTED: u64 = 6;
const PART_ORDINARY: u64 = 7;
const PART_CANDIDATE_PASSED: u64 = 8;
const PART_CANDIDATE_FAILED: u64 = 9;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RunCutIndexEntry {
    work: WorkId,
    agent: Id,
    work_kind: Name,
    place: Place,
    opening_act: Id,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WorkBindingEntry {
    work: WorkId,
    work_kind: Option<Name>,
    agent: Option<Id>,
    place: Place,
    current_try: Option<TryRef>,
    current_try_number: Option<u32>,
    task: Option<Id>,
    plan: Option<Id>,
    team: TeamBinding,
    team_conflict: bool,
    expected_spend: Option<ExpectedSpend>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TryIndexEntry {
    try_ref: TryRef,
    work: WorkId,
    number: u32,
    work_kind: Option<Name>,
    governing_fence: u64,
    last_at: Moment,
    last_journal_entries: u32,
    transitions: Vec<Transition>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct HoldTakeEntry {
    hold: HoldId,
    take: u32,
    line: LineId,
    generation: u64,
    unit_class: UnitClass,
    unit: Name,
    payer: Id,
    held_for: HeldFor,
    amount: u64,
    hold_receipt: ReceiptId,
    try_id: Option<TryId>,
    settled_receipt: Option<ReceiptId>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OpeningBindingEntry {
    slot_id: Id,
    ask: AskId,
    held: HeldId,
    requester: PersonId,
    key: Name,
    reach: core_grant::Reach,
    place: Place,
    request_receipt: ReceiptId,
    requester_try: Option<TryBinding>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CallBindingEntry {
    pub call: CallId,
    pub open_receipt: ReceiptId,
    pub latest_receipt: ReceiptId,
    pub request_digest: Id,
    pub try_binding: Option<TryBinding>,
    pub work: Option<WorkId>,
    pub held_id: Option<HeldId>,
    pub ask_id: Option<AskId>,
    pub served_deps: Vec<SourceWitness>,
    pub sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TaskStandingEntry {
    place: Place,
    task: Id,
    owner_pack: Name,
    receipt: ReceiptId,
    at: Moment,
    attempt: Option<AttemptRef>,
    closing_result: Option<Id>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StartBindingEntry {
    place: Place,
    producer: ProducerWitness,
    locator: Id,
    attempt: AttemptRef,
    start_receipt: ReceiptId,
    start_at: Moment,
    task: Option<Id>,
    plan: Option<Id>,
    request_digest: Option<Id>,
    requirement_digests: Vec<Id>,
    try_binding: Option<TryBinding>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PlanBindingEntry {
    place: Place,
    task: Id,
    owner_pack: Name,
    plan: Id,
    team: TeamBinding,
    team_conflict: bool,
    expected_spend: Option<ExpectedSpend>,
    receipt: ReceiptId,
    sources: Vec<SourceWitness>,
}

fn id_key(prefix: u8, id: Id) -> Vec<u8> {
    let mut out = Vec::with_capacity(34);
    out.push(prefix);
    out.extend_from_slice(&id.to_stored());
    out
}

pub(super) fn hold_take_key(hold: HoldId, take: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(38);
    out.push(PREFIX_HOLD);
    out.extend_from_slice(&hold.0.to_stored());
    out.extend_from_slice(&take.to_be_bytes());
    out
}

pub(super) fn task_standing_key(place: Place, task: Id) -> Vec<u8> {
    let encoded_place = postcard::to_allocvec(&place).unwrap_or_default();
    let digest = Id::of(PURPOSE_TASK_KEY, &[&encoded_place, &task.to_stored()]);
    id_key(PREFIX_TASK, digest)
}

pub(super) fn start_binding_key(place: Place, pack: &Name, locator: Id) -> Vec<u8> {
    let encoded_place = postcard::to_allocvec(&place).unwrap_or_default();
    let digest = Id::of(
        PURPOSE_START_KEY,
        &[
            &encoded_place,
            pack.as_str().as_bytes(),
            &locator.to_stored(),
        ],
    );
    id_key(PREFIX_START, digest)
}

fn plan_binding_key(place: Place, task: Id) -> Vec<u8> {
    let encoded_place = postcard::to_allocvec(&place).unwrap_or_default();
    let digest = Id::of(PURPOSE_PLAN_KEY, &[&encoded_place, &task.to_stored()]);
    id_key(PREFIX_PLAN, digest)
}

/// Extracts source witnesses recorded inside any pending index row so invalidation sweeps can delete
/// all of its reverse dependency entries without leaving stale references.
pub(super) fn sources_of_index_row(key_bytes: &[u8], row: &Row) -> Vec<SourceWitness> {
    let Some(&prefix) = key_bytes.first() else {
        return Vec::new();
    };
    match prefix {
        PREFIX_RUN_CUT => row
            .read::<RunCutIndexEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_WORK => row
            .read::<WorkBindingEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_TRY => row
            .read::<TryIndexEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_HOLD => row
            .read::<HoldTakeEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_OPENING => row
            .read::<OpeningBindingEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_CALL => row
            .read::<CallBindingEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_TASK => row
            .read::<TaskStandingEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_START => row
            .read::<StartBindingEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        PREFIX_PLAN => row
            .read::<PlanBindingEntry>()
            .map(|e| e.sources)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Buffered index mutations emitted within a single commit. Keeps an overlay of pending writes so
/// multiple joins in the same commit see each other's updates in O(1) without rescanning.
pub(super) struct IndexBook<'a> {
    before: &'a dyn View,
    after: &'a CommitView<'a>,
    swept: &'a BTreeSet<Vec<u8>>,
    staged: BTreeMap<Vec<u8>, Option<(Row, Vec<SourceWitness>)>>,
    removed_deps: BTreeSet<RowKey>,
    place: Place,
    stamp: Stamp,
}

impl<'a> IndexBook<'a> {
    pub(super) fn new(
        before: &'a dyn View,
        after: &'a CommitView<'a>,
        swept: &'a BTreeSet<Vec<u8>>,
        place: Place,
        stamp: Stamp,
    ) -> Self {
        Self {
            before,
            after,
            swept,
            staged: BTreeMap::new(),
            removed_deps: BTreeSet::new(),
            place,
            stamp,
        }
    }

    fn get_raw(&self, key_bytes: &[u8]) -> Option<Row> {
        if let Some(entry) = self.staged.get(key_bytes) {
            return entry.as_ref().map(|(r, _)| r.clone());
        }
        if self.swept.contains(key_bytes) {
            return None;
        }
        self.before
            .get(&RowKey::new(TABLE_RUN_MEASURE_INDEX, key_bytes.to_vec()))
    }

    fn load_checked<T>(
        &mut self,
        key_bytes: &[u8],
        sources_of: fn(&T) -> &[SourceWitness],
    ) -> Option<T>
    where
        T: serde::de::DeserializeOwned,
    {
        let row = self.get_raw(key_bytes)?;
        let Some(val) = row.read::<T>() else {
            self.remove(key_bytes);
            return None;
        };
        if !all_witnesses_stand(self.after, sources_of(&val)) {
            self.remove(key_bytes);
            return None;
        }
        Some(val)
    }

    fn put<T: Serialize>(&mut self, key_bytes: Vec<u8>, value: &T, sources: Vec<SourceWitness>) {
        if !self.staged.contains_key(&key_bytes)
            && !self.swept.contains(&key_bytes)
            && let Some(row) = self
                .before
                .get(&RowKey::new(TABLE_RUN_MEASURE_INDEX, key_bytes.clone()))
        {
            for dep in sources_of_index_row(&key_bytes, &row) {
                if dep.required_live {
                    self.removed_deps
                        .insert(dep_key_for_index(&dep.key, &key_bytes));
                }
            }
        }
        let Ok(body) = postcard::to_allocvec(value) else {
            return;
        };
        let row = Row::new(KIND_RUN_MEASURE_INDEX, self.place, self.stamp, body);
        let deps = normalize_witnesses(sources);
        self.staged.insert(key_bytes, Some((row, deps)));
    }

    fn remove(&mut self, key_bytes: &[u8]) {
        if !self.staged.contains_key(key_bytes)
            && !self.swept.contains(key_bytes)
            && let Some(row) = self
                .before
                .get(&RowKey::new(TABLE_RUN_MEASURE_INDEX, key_bytes.to_vec()))
        {
            for dep in sources_of_index_row(key_bytes, &row) {
                if dep.required_live {
                    self.removed_deps
                        .insert(dep_key_for_index(&dep.key, key_bytes));
                }
            }
        }
        if self.staged.contains_key(key_bytes)
            || (!self.swept.contains(key_bytes)
                && self
                    .before
                    .get(&RowKey::new(TABLE_RUN_MEASURE_INDEX, key_bytes.to_vec()))
                    .is_some())
        {
            self.staged.insert(key_bytes.to_vec(), None);
        }
    }

    pub(super) fn into_ops(self) -> Vec<Op> {
        let mut ops = Vec::new();
        let mut added_deps: BTreeMap<RowKey, Row> = BTreeMap::new();
        for (key_bytes, state) in self.staged {
            let key = RowKey::new(TABLE_RUN_MEASURE_INDEX, key_bytes.clone());
            match state {
                Some((row, deps)) => {
                    ops.push(Op::Put { key, row });
                    for op in index_dep_ops(&key_bytes, &deps, self.place, &self.stamp) {
                        if let Op::Put { key: dk, row: dr } = op {
                            added_deps.insert(dk, dr);
                        }
                    }
                }
                None => {
                    if self.before.get(&key).is_some() && !self.swept.contains(&key_bytes) {
                        ops.push(Op::Delete { key });
                    }
                }
            }
        }
        for dk in self.removed_deps {
            if !added_deps.contains_key(&dk) && self.before.get(&dk).is_some() {
                ops.push(Op::Delete { key: dk });
            }
        }
        for (key, row) in added_deps {
            ops.push(Op::Put { key, row });
        }
        ops
    }
}

/// Result of running all keyed joins for one receipt commit.
pub(super) struct JoinOutcome {
    pub try_binding: Option<TryBinding>,
    pub settlement: Option<SettlementBinding>,
    pub transitions: Vec<TryTransitionMeasure>,
    pub producer_facts: Vec<ProducerMeasure>,
    pub opening_denial: Option<OpeningDenialMeasure>,
    pub inherited_call: Option<CallBindingEntry>,
    pub supporting_receipts: BTreeSet<ReceiptId>,
    pub dependencies: Vec<SourceWitness>,
    pub resolved_agent: Option<Id>,
    pub action_digest_override: Option<Id>,
    pub result_digest_override: Option<Id>,
    pub failure_digest_override: Option<Id>,
}

impl JoinOutcome {
    pub(super) fn new() -> Self {
        Self {
            try_binding: None,
            settlement: None,
            transitions: Vec::new(),
            producer_facts: Vec::new(),
            opening_denial: None,
            inherited_call: None,
            supporting_receipts: BTreeSet::new(),
            dependencies: Vec::new(),
            resolved_agent: None,
            action_digest_override: None,
            result_digest_override: None,
            failure_digest_override: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Read-only join path for plain reads (`read_wait` batching): binds `try_binding` if this read
/// runs inside a Run try, without emitting any shared index writes or deletes.
pub(super) fn run_plain_read_joins(
    before: &dyn View,
    after: &CommitView<'_>,
    header: &ActHeader,
    ctx: Option<&CallContext>,
    book: &mut IndexBook<'_>,
) -> JoinOutcome {
    let mut out = JoinOutcome::new();
    if let Some(work_id) = ctx
        .and_then(|c| c.work_of_try)
        .or_else(|| work_from_origin(&header.origin))
    {
        out.try_binding = resolve_try_binding(
            before,
            after,
            work_id,
            book,
            &mut out.dependencies,
            &mut out.supporting_receipts,
        );
    }
    if let Some(ctx) = ctx
        && let Some(agent) = ctx.agent_id
    {
        out.resolved_agent = Some(agent);
    } else if let Some(tb) = &out.try_binding {
        let wk = id_key(PREFIX_WORK, tb.work.0);
        if let Some(wb) = book.load_checked::<WorkBindingEntry>(&wk, |e| &e.sources) {
            out.resolved_agent = wb.agent;
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_joins(
    gate: &Gate,
    before: &dyn View,
    after: &CommitView<'_>,
    header: &ActHeader,
    end: ReceiptEnd,
    clear: &[core_rows::store::Marker],
    local_ops: &[Op],
    mask: OpsMask,
    may_have_call_entry: bool,
    receipt: &Receipt,
    stamp: &Stamp,
    ctx: Option<&CallContext>,
    book: &mut IndexBook<'_>,
) -> JoinOutcome {
    let mut out = JoinOutcome::new();

    // 1. Index any newly committed gate.run_cut records (`b'r'`, `b'k'`).
    if mask.has_run_cut {
        index_run_cuts(local_ops, book);
    }

    // 2. Index any committed `run.work` rows (`b'k'`).
    let committed_works = if mask.has_run_work {
        index_work_rows(local_ops, book)
    } else {
        Vec::new()
    };

    // 3. Inherit open call binding (`b'c'`) when continuing a held call, intent outcome, or drop.
    // Keep `fallback_try_binding` separate so a new try transitioned in THIS commit takes precedence.
    let mut fallback_try_binding: Option<TryBinding> = None;
    if may_have_call_entry {
        let call_key = id_key(PREFIX_CALL, receipt.call.0);
        if let Some(prev_call) = book.load_checked::<CallBindingEntry>(&call_key, |e| &e.sources) {
            out.supporting_receipts.insert(prev_call.open_receipt);
            out.supporting_receipts.insert(prev_call.latest_receipt);
            for dep in &prev_call.served_deps {
                out.dependencies.push(SourceWitness {
                    role: DepRole::JoinedSource,
                    ..dep.clone()
                });
            }
            fallback_try_binding = prev_call.try_binding.clone();
            out.inherited_call = Some(prev_call);
        }
    }

    // 4. For Origin::Outcome (`on_outcome` entry), bind back to the original intent's call id
    // carried via `OutcomeTold.act` (or cleared `WORK_OUTCOME_OWED` marker).
    let outcome_orig_call = outcome_original_call(header, clear, ctx);
    if let Some(orig_call) = outcome_orig_call
        && orig_call != receipt.call
    {
        let orig_key = id_key(PREFIX_CALL, orig_call.0);
        if let Some(prev_call) = book.load_checked::<CallBindingEntry>(&orig_key, |e| &e.sources) {
            out.supporting_receipts.insert(prev_call.open_receipt);
            out.supporting_receipts.insert(prev_call.latest_receipt);
            if fallback_try_binding.is_none() {
                fallback_try_binding = prev_call.try_binding.clone();
            }
            for dep in &prev_call.served_deps {
                out.dependencies.push(SourceWitness {
                    role: DepRole::JoinedSource,
                    ..dep.clone()
                });
            }
        }
    }

    // 5a. Validate producer notes and consume `Plan` facts FIRST so Plan launches in this commit
    // attach plan/team/expected_spend to committed works before try transitions read `b'k'`.
    let verified_producer = if let Some(ctx) = ctx
        && !ctx.run_facts.is_empty()
        && matches!(end, ReceiptEnd::Applied | ReceiptEnd::IntentWritten)
    {
        prepare_producer_inputs(gate, before, after, local_ops, receipt, ctx)
    } else {
        None
    };
    if let Some(ref inputs) = verified_producer {
        for &pf in &inputs.plan_facts {
            consume_plan_fact(
                after,
                receipt,
                inputs.producer,
                &inputs.owning_puts,
                &inputs.owning_served,
                &inputs.ctx_reads,
                &committed_works,
                pf,
                book,
                &mut out,
            );
        }
    }

    // 5b. Fold Run `TryRow` transition deltas via `core_run::activity::{transition, fold}` (L).
    if mask.has_run_try {
        fold_try_transitions(before, after, local_ops, stamp, book, &mut out);
    }

    // 6. If this call ran inside an open try without mutating `run.try`, resolve `TryBinding` via
    // O(1) index, falling back to `fallback_try_binding` (held resume / outcome / drop) only after
    // checking the active work.
    if out.try_binding.is_none() {
        let work_id = ctx
            .and_then(|c| c.work_of_try)
            .or_else(|| work_from_origin(&header.origin))
            .or_else(|| out.inherited_call.as_ref().and_then(|c| c.work));
        if let Some(work_id) = work_id {
            out.try_binding = resolve_try_binding(
                before,
                after,
                work_id,
                book,
                &mut out.dependencies,
                &mut out.supporting_receipts,
            );
        }
    }
    if out.try_binding.is_none() {
        out.try_binding = fallback_try_binding;
    }

    // 7. Consume `Task`, `Start`, and `Finish` producer notes now that `out.try_binding` is known
    // so `StartBindingEntry` captures the active try binding for late `Finish` callbacks.
    if let Some(inputs) = verified_producer {
        for tf in inputs.task_facts {
            consume_task_fact(
                gate,
                after,
                receipt,
                stamp,
                inputs.producer,
                &inputs.owning_puts,
                &inputs.owning_served,
                &inputs.ctx_reads,
                tf,
                book,
                &mut out,
            );
        }
        for (locator, group) in inputs.starts_by_locator {
            consume_start_group(
                receipt,
                stamp,
                inputs.producer,
                &inputs.owning_puts,
                &inputs.owning_served,
                &inputs.ctx_reads,
                locator,
                &group,
                book,
                &mut out,
            );
        }
        for (locator, group) in inputs.finishes_by_locator {
            consume_finish_group(
                receipt,
                inputs.producer,
                &inputs.owning_puts,
                &inputs.owning_served,
                &inputs.ctx_reads,
                locator,
                &group,
                book,
                &mut out,
            );
        }
    }

    // Resolve proved agent id from RunCut / WorkBinding / CallContext when available.
    if let Some(ctx) = ctx
        && let Some(agent) = ctx.agent_id
    {
        out.resolved_agent = Some(agent);
    } else if let Some(tb) = &out.try_binding {
        let wk = id_key(PREFIX_WORK, tb.work.0);
        if let Some(wb) = book.load_checked::<WorkBindingEntry>(&wk, |e| &e.sources) {
            out.resolved_agent = wb.agent;
        }
    }

    // 8. Bind real `core_line::HoldRow` by matched `(hold_id, take)` + `Meter::closed` check.
    if mask.has_line_hold {
        bind_hold_settlement(before, after, local_ops, receipt, book, &mut out);
    }

    // 9. Bind opening reservations at `reserve` and opening denials EXCLUSIVELY at `kinds::opening::deny`.
    if mask.has_opening {
        bind_openings(before, after, local_ops, receipt, book, &mut out);
    }

    // 10. Maintain call lifecycle binding (`b'c'`) for held / intent-written / outcome / money-hold acts.
    maintain_call_binding(
        end,
        mask.has_outcome_owed,
        receipt,
        ctx,
        outcome_orig_call,
        book,
        &out,
    );

    // Ensure supporting receipts never self-reference this receipt.
    out.supporting_receipts.remove(&receipt.id);

    out
}

fn outcome_original_call(
    header: &ActHeader,
    clear: &[core_rows::store::Marker],
    ctx: Option<&CallContext>,
) -> Option<CallId> {
    if !matches!(header.origin, Origin::Outcome { .. }) {
        return None;
    }
    if let Some(orig) = ctx.and_then(|c| c.outcome_of_call) {
        return Some(orig);
    }
    clear
        .iter()
        .find(|m| m.work == crate::kinds::WORK_OUTCOME_OWED)
        .and_then(|m| crate::effect::IntentKey::from_bytes(&m.key))
        .map(|k| k.call)
}

pub(super) fn work_from_origin(origin: &Origin) -> Option<WorkId> {
    match origin {
        Origin::Job { work, .. } | Origin::Work { work, .. } => Some(WorkId(*work)),
        Origin::Nested {
            carried: Some(c), ..
        } => Some(WorkId(c.work)),
        _ => None,
    }
}

fn index_run_cuts(local_ops: &[Op], book: &mut IndexBook<'_>) {
    for op in local_ops {
        let Op::Put { key, row } = op else { continue };
        if key.table != crate::kinds::TABLE_RUN_CUT {
            continue;
        }
        let Ok(rec) = row.read_in_form::<crate::call::run_cut::RunCutRecord>() else {
            continue;
        };
        let witness = SourceWitness {
            key: key.clone(),
            version: row.version(),
            place: row.place,
            role: DepRole::JoinedSource,
            required_live: true,
        };
        let entry = RunCutIndexEntry {
            work: WorkId(rec.work),
            agent: rec.agent,
            work_kind: rec.work_kind.clone(),
            place: rec.launch_place,
            opening_act: rec.opening_act,
            sources: vec![witness.clone()],
        };
        book.put(
            id_key(PREFIX_RUN_CUT, rec.run_id),
            &entry,
            entry.sources.clone(),
        );

        let wk = id_key(PREFIX_WORK, rec.work);
        let mut wb = book
            .load_checked::<WorkBindingEntry>(&wk, |e| &e.sources)
            .unwrap_or_else(|| WorkBindingEntry {
                work: WorkId(rec.work),
                work_kind: Some(rec.work_kind.clone()),
                agent: Some(rec.agent),
                place: rec.launch_place,
                current_try: None,
                current_try_number: None,
                task: None,
                plan: None,
                team: TeamBinding::default(),
                team_conflict: false,
                expected_spend: None,
                sources: Vec::new(),
            });
        wb.agent = Some(rec.agent);
        wb.work_kind = Some(rec.work_kind);
        wb.sources.push(witness);
        wb.sources = normalize_witnesses(wb.sources);
        let deps = wb.sources.clone();
        book.put(wk, &wb, deps);
    }
}

fn index_work_rows(local_ops: &[Op], book: &mut IndexBook<'_>) -> Vec<WorkId> {
    let mut works = Vec::new();
    for op in local_ops {
        let Op::Put { key, row } = op else { continue };
        if key.table != core_run::TABLE_WORK {
            continue;
        }
        let Ok(work_row) = row.read_in_form::<WorkRow>() else {
            continue;
        };
        let work_id = work_row.work();
        works.push(work_id);
        let witness = SourceWitness {
            key: key.clone(),
            version: row.version(),
            place: row.place,
            role: DepRole::Changed,
            required_live: true,
        };
        let wk = id_key(PREFIX_WORK, work_id.0);
        let mut wb = book
            .load_checked::<WorkBindingEntry>(&wk, |e| &e.sources)
            .unwrap_or_else(|| WorkBindingEntry {
                work: work_id,
                work_kind: Some(work_row.kind().name.clone()),
                agent: None,
                place: row.place,
                current_try: None,
                current_try_number: None,
                task: None,
                plan: None,
                team: TeamBinding::default(),
                team_conflict: false,
                expected_spend: None,
                sources: Vec::new(),
            });
        wb.work_kind = Some(work_row.kind().name.clone());
        wb.place = row.place;
        wb.sources.push(witness);
        wb.sources = normalize_witnesses(wb.sources);
        let deps = wb.sources.clone();
        book.put(wk, &wb, deps);
    }
    works
}

fn governing_executor(view: &dyn View, work: Option<&WorkRow>) -> Option<Executor> {
    let work = work?;
    match work.root() {
        Some(root_id) => core_run::read_work(view, root_id).and_then(|r| r.executor()),
        None => work.executor(),
    }
}

fn wait_class_of(life: Life) -> Option<WaitClass> {
    match life {
        Life::Ready => Some(WaitClass::Queue),
        Life::PersonWait => Some(WaitClass::Person),
        Life::OtherWait => Some(WaitClass::Other),
        Life::Unknown => Some(WaitClass::Unknown),
        _ => None,
    }
}

pub(super) fn classify_wait_event(prev: Option<Life>, curr: Life) -> Option<WaitTransition> {
    let prev_w = prev
        .and_then(wait_class_of)
        .filter(|w| *w != WaitClass::Unknown);
    let curr_w = wait_class_of(curr).filter(|w| *w != WaitClass::Unknown);
    match (prev_w, curr_w) {
        (None, Some(open)) => Some(WaitTransition::Opened(open)),
        (Some(close), None) => Some(WaitTransition::Closed(close)),
        (Some(close), Some(open)) if close != open => Some(WaitTransition::Switched {
            closed: close,
            opened: open,
        }),
        _ => None,
    }
}

fn read_wait_stamped(view: &dyn View, try_id: TryId) -> Option<(WaitRow, Moment)> {
    let row = view.get(&RowKey::by_id(core_run::TABLE_WAIT, try_id.0))?;
    let wait: WaitRow = row.read_in_form().ok()?;
    Some((wait, row.stamp.when))
}

fn find_committed_journal(local_ops: &[Op], try_id: TryId) -> Option<(u32, JournalEntry, Moment)> {
    let prefix = try_id.0.to_stored();
    let mut best: Option<(u32, JournalEntry, Moment)> = None;
    for op in local_ops {
        let Op::Put { key, row } = op else { continue };
        if key.table != core_run::TABLE_JOURNAL || key.key.len() != 37 || key.key[..33] != prefix {
            continue;
        }
        let Ok(idx_bytes) = <[u8; 4]>::try_from(&key.key[33..37]) else {
            continue;
        };
        let idx = u32::from_be_bytes(idx_bytes);
        let Ok(entry) = row.read_in_form::<JournalEntry>() else {
            continue;
        };
        if best.as_ref().is_none_or(|(b_idx, _, _)| idx >= *b_idx) {
            best = Some((idx, entry, row.stamp.when));
        }
    }
    best
}

fn fold_try_transitions(
    before: &dyn View,
    after: &CommitView<'_>,
    local_ops: &[Op],
    stamp: &Stamp,
    book: &mut IndexBook<'_>,
    out: &mut JoinOutcome,
) {
    for op in local_ops {
        let Op::Put { key, row } = op else { continue };
        if key.table != core_run::TABLE_TRY {
            continue;
        }
        let Ok(after_try) = row.read_in_form::<TryRow>() else {
            continue;
        };
        let try_id = after_try.id();
        let try_ref = after_try.reference();
        let work_id = after_try.work();

        let before_try_stamped: Option<(TryRow, Moment)> = before
            .get(key)
            .and_then(|r| Some((r.read_in_form::<TryRow>().ok()?, r.stamp.when)));
        let before_wait = read_wait_stamped(before, try_id);
        let after_wait = read_wait_stamped(after, try_id);
        let after_journal = find_committed_journal(local_ops, try_id);

        let before_obs = before_try_stamped.as_ref().map(|(tr, at)| Observation {
            row: tr,
            at: Some(*at),
            wait: before_wait.as_ref().map(|(w, wat)| (w, Some(*wat))),
            journal: None,
        });
        let after_obs = Observation {
            row: &after_try,
            at: Some(row.stamp.when),
            wait: after_wait.as_ref().map(|(w, wat)| (w, Some(*wat))),
            journal: after_journal.as_ref().map(|(_, j, jat)| (j, Some(*jat))),
        };

        let after_work = core_run::read_work(after, work_id);
        let governing_fence =
            governing_executor(after, after_work.as_ref()).map_or(after_try.fence(), |e| e.fence);

        let delta = transition(before_obs, after_obs, governing_fence);

        let tk = id_key(PREFIX_TRY, try_id.0);
        let prev_entry = book.load_checked::<TryIndexEntry>(&tk, |e| &e.sources);
        let started = prev_entry.is_none() && before_try_stamped.is_none();
        let prev_activity = prev_entry
            .as_ref()
            .map(|e| fold(try_ref, Some(e.last_at), &e.transitions));
        let prev_journal_entries = prev_entry.as_ref().map_or(0, |e| e.last_journal_entries);

        let mut transitions = prev_entry
            .as_ref()
            .map(|e| e.transitions.clone())
            .unwrap_or_default();
        if transitions.last() != Some(&delta) {
            transitions.push(delta.clone());
        }
        let activity = fold(try_ref, Some(stamp.when), &transitions);

        let current_journal_count = after_journal
            .as_ref()
            .map_or(prev_journal_entries, |(idx, _, _)| {
                idx.saturating_add(1).max(prev_journal_entries)
            });

        let prev_life = prev_activity.as_ref().map(|a| a.life);
        let wait_event = classify_wait_event(prev_life, activity.life);
        let activity_signal = activity.last_signal.is_some()
            && (prev_activity.as_ref().and_then(|a| a.last_signal) != activity.last_signal
                || current_journal_count > prev_journal_entries
                || (prev_life != Some(activity.life) && activity.life != Life::Unknown));
        let blocked = matches!(activity.life, Life::PersonWait | Life::OtherWait);

        // Merge with WorkBindingEntry (`b'k'`) for work_kind, task, plan, team, expected_spend.
        let wk = id_key(PREFIX_WORK, work_id.0);
        let mut wb = book
            .load_checked::<WorkBindingEntry>(&wk, |e| &e.sources)
            .unwrap_or_else(|| WorkBindingEntry {
                work: work_id,
                work_kind: after_work.as_ref().map(|w| w.kind().name.clone()),
                agent: None,
                place: row.place,
                current_try: None,
                current_try_number: None,
                task: None,
                plan: None,
                team: TeamBinding::default(),
                team_conflict: false,
                expected_spend: None,
                sources: Vec::new(),
            });
        if wb.work_kind.is_none() {
            wb.work_kind = after_work.as_ref().map(|w| w.kind().name.clone());
        }
        // Pull plan/team/expectation from `b'p'` if work is bound to a task, propagating sources & receipt.
        if let Some(task_id) = wb.task {
            let pk = plan_binding_key(wb.place, task_id);
            if let Some(pb) = book.load_checked::<PlanBindingEntry>(&pk, |e| &e.sources) {
                merge_plan_into_work(&mut wb, &pb);
                out.supporting_receipts.insert(pb.receipt);
                for dep in &pb.sources {
                    let jw = SourceWitness {
                        role: DepRole::JoinedSource,
                        ..dep.clone()
                    };
                    wb.sources.push(jw.clone());
                    out.dependencies.push(jw);
                }
            }
        }
        if after_try.state().is_open()
            || wb
                .current_try_number
                .is_none_or(|n| after_try.number() >= n)
        {
            wb.current_try = Some(try_ref);
            wb.current_try_number = Some(after_try.number());
        }

        let try_witness = SourceWitness {
            key: key.clone(),
            version: row.version(),
            place: row.place,
            role: DepRole::Changed,
            required_live: true,
        };
        let mut try_sources = prev_entry
            .as_ref()
            .map(|e| e.sources.clone())
            .unwrap_or_default();
        try_sources.push(try_witness.clone());
        if let Some(wrow) = after.get(&core_run::work_key(work_id)) {
            let ww = SourceWitness {
                key: core_run::work_key(work_id),
                version: wrow.version(),
                place: wrow.place,
                role: DepRole::JoinedSource,
                required_live: true,
            };
            try_sources.push(ww.clone());
            wb.sources.push(ww);
        }
        try_sources = normalize_witnesses(try_sources);
        wb.sources = normalize_witnesses(wb.sources);
        let wb_deps = wb.sources.clone();
        book.put(wk, &wb, wb_deps);

        let next_try_entry = TryIndexEntry {
            try_ref,
            work: work_id,
            number: after_try.number(),
            work_kind: wb.work_kind.clone(),
            governing_fence,
            last_at: stamp.when,
            last_journal_entries: current_journal_count,
            transitions,
            sources: try_sources.clone(),
        };
        book.put(tk, &next_try_entry, try_sources);

        let effective_team = if wb.team_conflict {
            TeamBinding::default()
        } else {
            wb.team.clone()
        };

        let spans: Vec<ActivitySpan> = activity
            .spans
            .iter()
            .map(|s| ActivitySpan {
                life: s.life,
                wait_class: wait_class_of(s.life),
                from: s.from,
                until: s.until,
            })
            .collect();

        out.transitions.push(TryTransitionMeasure {
            try_ref,
            work: work_id,
            number: after_try.number(),
            work_kind: wb.work_kind.clone(),
            governing_fence,
            transition: delta,
            life: activity.life,
            previous_life: prev_life,
            wait_class: wait_class_of(activity.life),
            wait_event,
            started,
            activity_signal,
            last_signal: activity.last_signal,
            lease_end: activity.lease_end,
            blocked,
            ended_at: activity.ended_at,
            complete: activity.complete,
            spans,
            plan: wb.plan,
            team: effective_team.clone(),
            expected_spend: wb.expected_spend.clone(),
        });

        let should_bind = match &out.try_binding {
            None => true,
            Some(existing) => after_try.state().is_open() && after_try.number() >= existing.number,
        };
        if should_bind {
            out.try_binding = Some(TryBinding {
                try_id,
                work: work_id,
                fence: try_ref.fence,
                number: after_try.number(),
                work_kind: wb.work_kind.clone(),
                governing_fence,
                task: wb.task,
                plan: wb.plan,
                team: effective_team,
                expected_spend: wb.expected_spend.clone(),
            });
        }
        for dep in &wb.sources {
            out.dependencies.push(SourceWitness {
                role: DepRole::JoinedSource,
                ..dep.clone()
            });
        }
        out.dependencies.push(try_witness);
    }
}

fn resolve_try_binding(
    before: &dyn View,
    after: &CommitView<'_>,
    work_id: WorkId,
    book: &mut IndexBook<'_>,
    deps: &mut Vec<SourceWitness>,
    supporting: &mut BTreeSet<ReceiptId>,
) -> Option<TryBinding> {
    let wk = id_key(PREFIX_WORK, work_id.0);
    let mut wb = book.load_checked::<WorkBindingEntry>(&wk, |e| &e.sources);
    let work_row =
        core_run::read_work(after, work_id).or_else(|| core_run::read_work(before, work_id));
    let open_try =
        core_run::open_try_of(after, work_id).or_else(|| core_run::open_try_of(before, work_id));

    let (try_ref, number, governing_fence) = if let Some(tr) = open_try {
        let gf = governing_executor(after, work_row.as_ref()).map_or(tr.fence(), |e| e.fence);
        if let Some(trow) = after.get(&core_run::try_key(tr.id())) {
            deps.push(SourceWitness {
                key: core_run::try_key(tr.id()),
                version: trow.version(),
                place: trow.place,
                role: DepRole::JoinedSource,
                required_live: true,
            });
        }
        (tr.reference(), tr.number(), gf)
    } else if let Some(wb_ref) = &wb
        && let Some(tr) = wb_ref.current_try
    {
        let tk = id_key(PREFIX_TRY, tr.try_id.0);
        let te = book.load_checked::<TryIndexEntry>(&tk, |e| &e.sources);
        let num = te
            .as_ref()
            .map(|e| e.number)
            .or(wb_ref.current_try_number)
            .unwrap_or(0);
        let gf = te.as_ref().map_or(tr.fence, |e| e.governing_fence);
        (tr, num, gf)
    } else {
        return None;
    };

    if let Some(wrow) = after.get(&core_run::work_key(work_id)) {
        deps.push(SourceWitness {
            key: core_run::work_key(work_id),
            version: wrow.version(),
            place: wrow.place,
            role: DepRole::JoinedSource,
            required_live: true,
        });
    }

    if let Some(w) = wb.as_mut() {
        if let Some(task_id) = w.task {
            let pk = plan_binding_key(w.place, task_id);
            if let Some(pb) = book.load_checked::<PlanBindingEntry>(&pk, |e| &e.sources) {
                merge_plan_into_work(w, &pb);
                supporting.insert(pb.receipt);
                for dep in &pb.sources {
                    deps.push(SourceWitness {
                        role: DepRole::JoinedSource,
                        ..dep.clone()
                    });
                }
            }
        }
        for dep in &w.sources {
            deps.push(SourceWitness {
                role: DepRole::JoinedSource,
                ..dep.clone()
            });
        }
    }

    let work_kind = wb
        .as_ref()
        .and_then(|w| w.work_kind.clone())
        .or_else(|| work_row.as_ref().map(|w| w.kind().name.clone()));
    let (task, plan, team, expected_spend) = match wb {
        Some(w) => {
            let team = if w.team_conflict {
                TeamBinding::default()
            } else {
                w.team
            };
            (w.task, w.plan, team, w.expected_spend)
        }
        None => (None, None, TeamBinding::default(), None),
    };
    Some(TryBinding {
        try_id: try_ref.try_id,
        work: work_id,
        fence: try_ref.fence,
        number,
        work_kind,
        governing_fence,
        task,
        plan,
        team,
        expected_spend,
    })
}

fn bind_hold_settlement(
    before: &dyn View,
    after: &CommitView<'_>,
    local_ops: &[Op],
    receipt: &Receipt,
    book: &mut IndexBook<'_>,
    out: &mut JoinOutcome,
) {
    // Collect any closed `gate.meter` row committed in this same commit, keyed by `(hold, take)`.
    let mut closed_meters: BTreeMap<(HoldId, u32), (Id, HoldRow, bool)> = BTreeMap::new();
    for op in local_ops {
        let Op::Put { key, row } = op else { continue };
        if key.table != crate::meter::TABLE {
            continue;
        }
        if let Some((effect, hold_row, is_measured)) = crate::meter::inspect_closed(row) {
            closed_meters.insert(
                (hold_row.hold, hold_row.take),
                (effect, hold_row, is_measured),
            );
        }
    }

    for op in local_ops {
        let Op::Put { key, row } = op else { continue };
        if key.table != core_line::TABLE_HOLD || row.kind != core_line::KIND_HOLD {
            continue;
        }
        let Ok(hold_row) = row.read_in_form::<HoldRow>() else {
            continue;
        };
        if *key != core_line::hold_key(&hold_row.hold) {
            continue;
        }
        let line_key = core_line::line_key(&hold_row.line);
        let Some(line_stored) = after.get(&line_key) else {
            continue;
        };
        let Some(line_row) = line_stored.read::<LineRow>() else {
            continue;
        };

        let before_hold: Option<HoldRow> = before
            .get(key)
            .and_then(|r| r.read_in_form::<HoldRow>().ok());

        let stage = match hold_row.stage {
            HoldStage::Held => SettlementStage::Held,
            HoldStage::Spent => SettlementStage::Spent,
            HoldStage::GivenBack => SettlementStage::GivenBack,
            HoldStage::WrittenOff => SettlementStage::WrittenOff,
            _ => continue,
        };

        // Ignore no-op rewrites of the exact same `(take, stage)`.
        if let Some(prev) = &before_hold
            && prev.take == hold_row.take
            && prev.stage == hold_row.stage
        {
            continue;
        }

        // Verify optional `Meter::closed` matches this exact real `HoldRow` by `(hold, take, line, generation, stage, charged)`.
        let meter_effect =
            closed_meters
                .get(&(hold_row.hold, hold_row.take))
                .and_then(|(effect, m_hold, _)| {
                    (m_hold.line == hold_row.line
                        && m_hold.generation == hold_row.generation
                        && m_hold.stage == hold_row.stage
                        && m_hold.charged == hold_row.charged)
                        .then_some(*effect)
                });

        let hold_witness = SourceWitness {
            key: key.clone(),
            version: row.version(),
            place: row.place,
            role: DepRole::Changed,
            required_live: true,
        };
        let line_witness = SourceWitness {
            key: line_key,
            version: line_stored.version(),
            place: line_stored.place,
            role: DepRole::JoinedSource,
            required_live: true,
        };

        let hk = hold_take_key(hold_row.hold, hold_row.take);
        let existing = book.load_checked::<HoldTakeEntry>(&hk, |e| &e.sources);

        let inferred_try = match hold_row.held_for {
            HeldFor::Try { try_id, .. } => Some(TryId(try_id)),
            HeldFor::Act(_) => out.try_binding.as_ref().map(|t| t.try_id),
        };

        match stage {
            SettlementStage::Held => {
                // Disjoint by `(hold, take)`: do not clobber an already settled take of the same number.
                if existing
                    .as_ref()
                    .is_some_and(|e| e.settled_receipt.is_some())
                {
                    continue;
                }
                let entry = HoldTakeEntry {
                    hold: hold_row.hold,
                    take: hold_row.take,
                    line: hold_row.line,
                    generation: hold_row.generation,
                    unit_class: line_row.unit.class,
                    unit: line_row.unit.name.clone(),
                    payer: hold_row.payer,
                    held_for: hold_row.held_for,
                    amount: hold_row.amount,
                    hold_receipt: receipt.id,
                    try_id: inferred_try,
                    settled_receipt: None,
                    sources: vec![hold_witness.clone(), line_witness.clone()],
                };
                let deps = entry.sources.clone();
                book.put(hk, &entry, deps);

                out.settlement = Some(SettlementBinding {
                    hold: hold_row.hold,
                    take: hold_row.take,
                    line: hold_row.line,
                    generation: hold_row.generation,
                    unit_class: line_row.unit.class,
                    unit: line_row.unit.name,
                    payer: hold_row.payer,
                    held_for: hold_row.held_for,
                    stage,
                    amount: hold_row.amount,
                    settled_spend: None,
                    reported: hold_row.reported,
                    hold_receipt: Some(receipt.id),
                    meter_effect,
                    try_id: inferred_try,
                    hold_row_version: row.version(),
                });
                out.dependencies.push(hold_witness);
                out.dependencies.push(line_witness);
            }
            SettlementStage::Spent | SettlementStage::GivenBack | SettlementStage::WrittenOff => {
                // Disjoint matched take check: if we tracked this `(hold, take)`, verify exact
                // `(line, generation, take)` match and no prior terminal settlement of this take.
                let (hold_receipt, try_id) = match existing {
                    Some(mut entry) => {
                        if entry.line != hold_row.line
                            || entry.generation != hold_row.generation
                            || entry.take != hold_row.take
                            || entry.settled_receipt.is_some()
                        {
                            continue;
                        }
                        let hr = entry.hold_receipt;
                        let tid = entry.try_id.or(inferred_try);
                        entry.settled_receipt = Some(receipt.id);
                        entry.sources.push(hold_witness.clone());
                        entry.sources = normalize_witnesses(entry.sources);
                        let deps = entry.sources.clone();
                        book.put(hk, &entry, deps);
                        out.supporting_receipts.insert(hr);
                        (Some(hr), tid)
                    }
                    None => {
                        // Require a real live `Held` prior row of the exact same `(hold, take, line, generation)`
                        // when no local `HoldTakeEntry` existed.
                        let Some(prev) = &before_hold else {
                            continue;
                        };
                        if prev.stage != HoldStage::Held
                            || prev.take != hold_row.take
                            || prev.line != hold_row.line
                            || prev.generation != hold_row.generation
                        {
                            continue;
                        }
                        let entry = HoldTakeEntry {
                            hold: hold_row.hold,
                            take: hold_row.take,
                            line: hold_row.line,
                            generation: hold_row.generation,
                            unit_class: line_row.unit.class,
                            unit: line_row.unit.name.clone(),
                            payer: hold_row.payer,
                            held_for: hold_row.held_for,
                            amount: hold_row.amount,
                            hold_receipt: receipt.id,
                            try_id: inferred_try,
                            settled_receipt: Some(receipt.id),
                            sources: vec![hold_witness.clone(), line_witness.clone()],
                        };
                        let deps = entry.sources.clone();
                        book.put(hk, &entry, deps);
                        (None, inferred_try)
                    }
                };

                // Separate zero (`Some(0)` when Spent with charged == 0) from absent (`None` when not Spent).
                let settled_spend = (stage == SettlementStage::Spent).then_some(hold_row.charged);
                out.settlement = Some(SettlementBinding {
                    hold: hold_row.hold,
                    take: hold_row.take,
                    line: hold_row.line,
                    generation: hold_row.generation,
                    unit_class: line_row.unit.class,
                    unit: line_row.unit.name,
                    payer: hold_row.payer,
                    held_for: hold_row.held_for,
                    stage,
                    amount: hold_row.amount,
                    settled_spend,
                    reported: hold_row.reported,
                    hold_receipt,
                    meter_effect,
                    try_id,
                    hold_row_version: row.version(),
                });
                out.dependencies.push(hold_witness);
                out.dependencies.push(line_witness);
            }
        }
    }
}

fn bind_openings(
    before: &dyn View,
    after: &CommitView<'_>,
    local_ops: &[Op],
    receipt: &Receipt,
    book: &mut IndexBook<'_>,
    out: &mut JoinOutcome,
) {
    use crate::kinds::opening::{OPENING_TABLE, SlotSnapshot, inspect_slot};

    for op in local_ops {
        let (key, after_slot) = match op {
            Op::Put { key, row } if key.table == OPENING_TABLE => (key, inspect_slot(row)),
            Op::Delete { key } if key.table == OPENING_TABLE => (key, None),
            _ => continue,
        };
        let Some(slot_id) = Id::from_stored(&key.key) else {
            continue;
        };
        let before_slot = before.get(key).and_then(|r| inspect_slot(&r));
        let ok = id_key(PREFIX_OPENING, slot_id);

        match (before_slot, after_slot) {
            // `kinds::opening::reserve`: None or Released -> Waiting.
            (None | Some(SlotSnapshot::Released(_)), Some(SlotSnapshot::Waiting(binding))) => {
                let mut sources = Vec::new();
                let req_entity =
                    RowKey::by_id(core_rows::memory::TABLE_ENTITY, binding.requester.0);
                if let Some(erow) = after.get(&req_entity) {
                    sources.push(SourceWitness {
                        key: req_entity,
                        version: erow.version(),
                        place: erow.place,
                        role: DepRole::JoinedSource,
                        required_live: false,
                    });
                }
                if let Some(orow) = after.get(key) {
                    sources.push(SourceWitness {
                        key: key.clone(),
                        version: orow.version(),
                        place: orow.place,
                        role: DepRole::Changed,
                        required_live: false,
                    });
                }
                let entry = OpeningBindingEntry {
                    slot_id,
                    ask: binding.ask,
                    held: binding.held,
                    requester: binding.requester,
                    key: binding.key,
                    reach: binding.reach,
                    place: receipt.place,
                    request_receipt: receipt.id,
                    requester_try: out.try_binding.clone(),
                    sources: sources.clone(),
                };
                book.put(ok, &entry, sources);
            }
            // EXCLUSIVELY `kinds::opening::deny`: Waiting(b) -> Denied(b, at) with matching binding.
            (Some(SlotSnapshot::Waiting(old_b)), Some(SlotSnapshot::Denied(new_b, _at)))
                if old_b == new_b =>
            {
                let prior = book.load_checked::<OpeningBindingEntry>(&ok, |e| &e.sources);
                let matched_prior = prior.filter(|e| {
                    e.ask == new_b.ask && e.held == new_b.held && e.requester == new_b.requester
                });
                let request_receipt = matched_prior.as_ref().map(|e| e.request_receipt);
                let requester_try = matched_prior.as_ref().and_then(|e| e.requester_try.clone());
                if let Some(rr) = request_receipt {
                    out.supporting_receipts.insert(rr);
                }
                let req_entity = RowKey::by_id(core_rows::memory::TABLE_ENTITY, new_b.requester.0);
                if let Some(erow) = after.get(&req_entity) {
                    out.dependencies.push(SourceWitness {
                        key: req_entity,
                        version: erow.version(),
                        place: erow.place,
                        role: DepRole::JoinedSource,
                        required_live: false,
                    });
                }
                out.opening_denial = Some(OpeningDenialMeasure {
                    ask: new_b.ask,
                    held: new_b.held,
                    requester: new_b.requester,
                    key: new_b.key,
                    reach: new_b.reach,
                    word: Name::new("opening.denied"),
                    request_receipt,
                    requester_try,
                    slot_id,
                });
                // Consume pending opening binding so it cannot emit a second denial.
                book.remove(&ok);
            }
            // Approved, Released, Deleted, or any other non-deny transition: clean up pending entry,
            // emit NO opening denial (generic ask closure never fabricates an opening denial).
            _ => {
                book.remove(&ok);
            }
        }
    }
}

fn maintain_call_binding(
    end: ReceiptEnd,
    owes_outcome: bool,
    receipt: &Receipt,
    ctx: Option<&CallContext>,
    outcome_orig_call: Option<CallId>,
    book: &mut IndexBook<'_>,
    out: &JoinOutcome,
) {
    if let Some(orig_call) = outcome_orig_call
        && end == ReceiptEnd::Applied
    {
        book.remove(&id_key(PREFIX_CALL, orig_call.0));
    }
    let ck = id_key(PREFIX_CALL, receipt.call.0);
    let opens_lifecycle = matches!(end, ReceiptEnd::Held | ReceiptEnd::IntentWritten)
        || (end == ReceiptEnd::OutcomeRecorded && owes_outcome)
        || (end == ReceiptEnd::Applied && ctx.is_some_and(|c| c.is_money_hold));
    if opens_lifecycle {
        let request_digest = ctx
            .map(|c| c.request_digest)
            .or_else(|| out.inherited_call.as_ref().map(|c| c.request_digest))
            .unwrap_or_else(|| super::fallback_request_digest(receipt));
        let work = out
            .try_binding
            .as_ref()
            .map(|t| t.work)
            .or_else(|| ctx.and_then(|c| c.work_of_try))
            .or_else(|| out.inherited_call.as_ref().and_then(|c| c.work));
        let mut served_deps = out
            .inherited_call
            .as_ref()
            .map(|c| c.served_deps.clone())
            .unwrap_or_default();
        if let Some(c) = ctx {
            for (k, v, p) in &c.served {
                served_deps.push(SourceWitness {
                    key: k.clone(),
                    version: *v,
                    place: *p,
                    role: DepRole::Served,
                    required_live: false,
                });
            }
            for (k, v, p) in &c.inner_read {
                served_deps.push(SourceWitness {
                    key: k.clone(),
                    version: *v,
                    place: *p,
                    role: DepRole::InnerRead,
                    required_live: false,
                });
            }
            for (k, v, p) in &c.outer_read {
                served_deps.push(SourceWitness {
                    key: k.clone(),
                    version: *v,
                    place: *p,
                    role: DepRole::OuterRead,
                    required_live: false,
                });
            }
        }
        served_deps = normalize_witnesses(served_deps);
        let sources = served_deps.clone();
        let open_receipt = out
            .inherited_call
            .as_ref()
            .map_or(receipt.id, |c| c.open_receipt);
        let entry = CallBindingEntry {
            call: receipt.call,
            open_receipt,
            latest_receipt: receipt.id,
            request_digest,
            try_binding: out.try_binding.clone(),
            work,
            held_id: ctx
                .and_then(|c| c.held_id)
                .or_else(|| out.inherited_call.as_ref().and_then(|c| c.held_id)),
            ask_id: ctx
                .and_then(|c| c.ask_id)
                .or_else(|| out.inherited_call.as_ref().and_then(|c| c.ask_id)),
            served_deps,
            sources: sources.clone(),
        };
        book.put(ck, &entry, sources);
    } else if matches!(
        end,
        ReceiptEnd::Applied
            | ReceiptEnd::OutcomeRecorded
            | ReceiptEnd::Dropped
            | ReceiptEnd::Refused
    ) && out.inherited_call.is_some()
    {
        book.remove(&ck);
    }
}

// -------------------------------------------------------------------------------------------------
// Verified ProducerFact consumption (`Task`, `Start`, `Finish`, `Plan`)
// -------------------------------------------------------------------------------------------------

struct VerifiedProducerInputs<'a> {
    producer: &'a ProducerWitness,
    owning_puts: Vec<(RowKey, Row)>,
    owning_served: Vec<SourceWitness>,
    ctx_reads: Vec<SourceWitness>,
    task_facts: Vec<TaskFact>,
    starts_by_locator: BTreeMap<Id, Vec<StartFact>>,
    finishes_by_locator: BTreeMap<Id, Vec<FinishFact>>,
    plan_facts: Vec<PlanFact>,
}

fn prepare_producer_inputs<'a>(
    gate: &Gate,
    before: &dyn View,
    after: &CommitView<'_>,
    local_ops: &[Op],
    receipt: &Receipt,
    ctx: &'a CallContext,
) -> Option<VerifiedProducerInputs<'a>> {
    // 1. Require active compiled non-core producer, declared Write verb owned by that producer.
    let producer = ctx.producer.as_ref()?;
    if producer.pack == core_pack::CORE || ctx.is_read {
        return None;
    }
    if gate.tables.verbs.owner_of(&producer.verb) != Some(&producer.pack) {
        return None;
    }
    if producer.verb != receipt.verb {
        return None;
    }

    // 2. Collect owning rows ACTUALLY put in this commit at `receipt.place` (exact place + owner).
    let owning_puts: Vec<(RowKey, Row)> = local_ops
        .iter()
        .filter_map(|op| match op {
            Op::Put { key, row }
                if row.place == receipt.place
                    && gate.tables.kinds.owner_of(&row.kind) == Some(&producer.pack) =>
            {
                Some((key.clone(), row.clone()))
            }
            _ => None,
        })
        .collect();
    if owning_puts.is_empty() {
        return None;
    }

    // Collect owning rows served at `receipt.place` (required_live: true) plus all served/inner/outer
    // reads of this act (required_live: false) so pending index entries sweep on erase/redaction of
    // any backing source read by the producer act.
    let owning_served: Vec<SourceWitness> = ctx
        .served
        .iter()
        .filter_map(|(k, v, p)| {
            let (version, place, owned) = match after.staged.get(k) {
                Some(Some(row)) => (
                    row.version(),
                    row.place,
                    gate.tables.kinds.owner_of(&row.kind) == Some(&producer.pack),
                ),
                Some(None) => return None,
                None => {
                    let row = before.get(k)?;
                    (
                        *v,
                        *p,
                        gate.tables.kinds.owner_of(&row.kind) == Some(&producer.pack),
                    )
                }
            };
            if place != receipt.place || !owned {
                return None;
            }
            let w = SourceWitness {
                key: k.clone(),
                version,
                place,
                role: DepRole::ProducerSource,
                required_live: true,
            };
            witness_stands(after, &w).then_some(w)
        })
        .collect();

    let mut ctx_reads = Vec::new();
    for (k, v, p) in &ctx.served {
        let w = SourceWitness {
            key: k.clone(),
            version: *v,
            place: *p,
            role: DepRole::Served,
            required_live: false,
        };
        if witness_stands(after, &w) {
            ctx_reads.push(w);
        }
    }
    for (k, v, p) in &ctx.inner_read {
        let w = SourceWitness {
            key: k.clone(),
            version: *v,
            place: *p,
            role: DepRole::InnerRead,
            required_live: false,
        };
        if witness_stands(after, &w) {
            ctx_reads.push(w);
        }
    }
    for (k, v, p) in &ctx.outer_read {
        let w = SourceWitness {
            key: k.clone(),
            version: *v,
            place: *p,
            role: DepRole::OuterRead,
            required_live: false,
        };
        if witness_stands(after, &w) {
            ctx_reads.push(w);
        }
    }

    let mut task_facts: Vec<TaskFact> = Vec::new();
    let mut starts_by_locator: BTreeMap<Id, Vec<StartFact>> = BTreeMap::new();
    let mut finishes_by_locator: BTreeMap<Id, Vec<FinishFact>> = BTreeMap::new();
    let mut plan_facts: Vec<PlanFact> = Vec::new();

    for fact in &ctx.run_facts {
        match *fact {
            ProducerFact::Task(tf) => task_facts.push(tf),
            ProducerFact::Start(sf) => starts_by_locator
                .entry(sf.attempt.attempt)
                .or_default()
                .push(sf),
            ProducerFact::Finish(ff) => finishes_by_locator
                .entry(ff.attempt.attempt)
                .or_default()
                .push(ff),
            ProducerFact::Plan(pf) => plan_facts.push(pf),
        }
    }

    Some(VerifiedProducerInputs {
        producer,
        owning_puts,
        owning_served,
        ctx_reads,
        task_facts,
        starts_by_locator,
        finishes_by_locator,
        plan_facts,
    })
}

#[allow(clippy::too_many_arguments)]
fn consume_task_fact(
    gate: &Gate,
    after: &CommitView<'_>,
    receipt: &Receipt,
    stamp: &Stamp,
    producer: &ProducerWitness,
    owning_puts: &[(RowKey, Row)],
    owning_served: &[SourceWitness],
    ctx_reads: &[SourceWitness],
    tf: TaskFact,
    book: &mut IndexBook<'_>,
    out: &mut JoinOutcome,
) {
    // If a `memory.entity` row stands for `tf.task`, it MUST be owned by `producer.pack` at `receipt.place`.
    let entity_key = RowKey::by_id(core_rows::memory::TABLE_ENTITY, tf.task);
    let entity_row = after.get(&entity_key);
    if let Some(ent) = &entity_row {
        if ent.place != receipt.place
            || gate.tables.kinds.owner_of(&ent.kind) != Some(&producer.pack)
        {
            return;
        }
    }

    // Prevent cross-producer hijacking of an existing standing task entry at `(exact place, task)`.
    let tk = task_standing_key(receipt.place, tf.task);
    if let Some(existing) = book.load_checked::<TaskStandingEntry>(&tk, |e| &e.sources)
        && existing.owner_pack != producer.pack
    {
        return;
    }

    let task_bytes = tf.task.to_stored();
    let mut sources: Vec<SourceWitness> = owning_puts
        .iter()
        .filter(|(k, _)| *k == entity_key || k.key.starts_with(&task_bytes))
        .map(|(k, r)| SourceWitness {
            key: k.clone(),
            version: r.version(),
            place: r.place,
            role: DepRole::ProducerSource,
            required_live: true,
        })
        .collect();
    if sources.is_empty() {
        // Pure stand-in producer whose table keys do not embed `tf.task`.
        sources = owning_puts
            .iter()
            .map(|(k, r)| SourceWitness {
                key: k.clone(),
                version: r.version(),
                place: r.place,
                role: DepRole::ProducerSource,
                required_live: true,
            })
            .collect();
    }
    if let Some(ent) = entity_row {
        sources.push(SourceWitness {
            key: entity_key,
            version: ent.version(),
            place: ent.place,
            role: DepRole::ProducerSource,
            required_live: true,
        });
    }
    if let Some(res_id) = tf.result {
        let res_bytes = res_id.to_stored();
        for (k, r) in owning_puts {
            if k.key.windows(res_bytes.len()).any(|w| w == res_bytes) {
                sources.push(SourceWitness {
                    key: k.clone(),
                    version: r.version(),
                    place: r.place,
                    role: DepRole::ProducerSource,
                    required_live: true,
                });
            }
        }
    }
    sources.extend(owning_served.iter().cloned());
    let mut entry_sources = ctx_reads.to_vec();
    entry_sources.extend(sources.iter().cloned());
    let entry_sources = normalize_witnesses(entry_sources);
    sources = normalize_witnesses(sources);

    let entry = TaskStandingEntry {
        place: receipt.place,
        task: tf.task,
        owner_pack: producer.pack.clone(),
        receipt: receipt.id,
        at: stamp.when,
        attempt: tf.attempt,
        closing_result: tf.result,
        sources: entry_sources.clone(),
    };
    book.put(tk, &entry, entry_sources);

    out.dependencies.extend(sources.iter().cloned());
    out.producer_facts.push(ProducerMeasure::Task {
        producer: producer.clone(),
        task: tf.task,
        attempt: tf.attempt,
        closing_result: tf.result,
        required_support: RequiredSupport::Unknown,
        sources,
    });
}

#[allow(clippy::too_many_arguments)]
fn consume_start_group(
    receipt: &Receipt,
    stamp: &Stamp,
    producer: &ProducerWitness,
    owning_puts: &[(RowKey, Row)],
    owning_served: &[SourceWitness],
    ctx_reads: &[SourceWitness],
    locator: Id,
    group: &[StartFact],
    book: &mut IndexBook<'_>,
    out: &mut JoinOutcome,
) {
    let Some(first) = group.first() else { return };
    // Task is valid only if every fragment in the group agrees on it.
    let task = if group.iter().all(|sf| sf.task == first.task) {
        first.task
    } else {
        None
    };

    let mut request_digest: Option<Id> = None;
    let mut requirement_digests: Vec<Id> = Vec::new();
    let mut plan: Option<Id> = None;

    let looks_like_fragments = group.iter().all(|sf| {
        sf.attempt.work.is_none()
            && matches!(sf.attempt.generation, PART_REQUEST | PART_REQUIREMENT)
    });
    if looks_like_fragments && group.iter().any(|sf| sf.attempt.generation == PART_REQUEST) {
        for sf in group {
            match sf.attempt.generation {
                PART_REQUEST => {
                    if request_digest.is_none() {
                        request_digest = sf.plan;
                    }
                }
                PART_REQUIREMENT => {
                    if let Some(d) = sf.plan
                        && !requirement_digests.contains(&d)
                    {
                        requirement_digests.push(d);
                    }
                }
                _ => {}
            }
        }
    } else {
        plan = first.plan;
        request_digest = first.plan;
    }

    let mut sources: Vec<SourceWitness> = owning_puts
        .iter()
        .map(|(k, r)| SourceWitness {
            key: k.clone(),
            version: r.version(),
            place: r.place,
            role: DepRole::ProducerSource,
            required_live: true,
        })
        .chain(owning_served.iter().cloned())
        .collect();

    // As-of standing Done check at `(exact place, task)` via O(1) point lookup.
    let mut standing_done: Option<(Id, Id)> = None;
    let mut standing_done_receipt: Option<ReceiptId> = None;
    if let Some(task_id) = task {
        let tk = task_standing_key(receipt.place, task_id);
        if let Some(standing) = book.load_checked::<TaskStandingEntry>(&tk, |e| &e.sources)
            && let Some(res_id) = standing.closing_result
        {
            standing_done = Some((task_id, res_id));
            standing_done_receipt = Some(standing.receipt);
            out.supporting_receipts.insert(standing.receipt);
            for dep in &standing.sources {
                out.dependencies.push(SourceWitness {
                    role: DepRole::JoinedSource,
                    ..dep.clone()
                });
            }
        }
    }

    let mut entry_sources = ctx_reads.to_vec();
    entry_sources.extend(sources.iter().cloned());
    let entry_sources = normalize_witnesses(entry_sources);
    sources = normalize_witnesses(sources);
    let sk = start_binding_key(receipt.place, &producer.pack, locator);
    let entry = StartBindingEntry {
        place: receipt.place,
        producer: producer.clone(),
        locator,
        attempt: first.attempt,
        start_receipt: receipt.id,
        start_at: stamp.when,
        task,
        plan,
        request_digest,
        requirement_digests: requirement_digests.clone(),
        try_binding: out.try_binding.clone(),
        sources: entry_sources.clone(),
    };
    book.put(sk, &entry, entry_sources);

    out.dependencies.extend(sources.iter().cloned());
    out.producer_facts.push(ProducerMeasure::Start {
        producer: producer.clone(),
        locator,
        attempt: first.attempt,
        task,
        plan,
        request_digest,
        requirement_digests,
        standing_done,
        standing_done_receipt,
        sources,
    });
}

#[allow(clippy::too_many_arguments)]
fn consume_finish_group(
    receipt: &Receipt,
    producer: &ProducerWitness,
    owning_puts: &[(RowKey, Row)],
    owning_served: &[SourceWitness],
    ctx_reads: &[SourceWitness],
    locator: Id,
    group: &[FinishFact],
    book: &mut IndexBook<'_>,
    out: &mut JoinOutcome,
) {
    let Some(first) = group.first() else { return };
    let sk = start_binding_key(receipt.place, &producer.pack, locator);
    let start_entry = book.load_checked::<StartBindingEntry>(&sk, |e| &e.sources);

    let mut action_digest: Option<Id> = None;
    let mut result_digest: Option<Id> = None;
    let mut failure_digest: Option<Id> = None;
    let mut check_outcome = CheckOutcome::Unknown;

    let looks_like_fragments = group.iter().all(|ff| {
        ff.attempt.work.is_none()
            && (PART_ACTION..=PART_CANDIDATE_FAILED).contains(&ff.attempt.generation)
    });

    if looks_like_fragments {
        let has_pinned_requirement = start_entry
            .as_ref()
            .is_some_and(|s| !s.requirement_digests.is_empty());
        for ff in group {
            match ff.attempt.generation {
                PART_ACTION => action_digest = ff.result,
                PART_RESULT => result_digest = ff.result,
                PART_CUT => check_outcome = CheckOutcome::Cut,
                PART_NOT_STARTED => check_outcome = CheckOutcome::NotStarted,
                PART_ORDINARY => check_outcome = CheckOutcome::Ordinary,
                PART_CANDIDATE_PASSED => {
                    check_outcome = if has_pinned_requirement {
                        CheckOutcome::Passed
                    } else {
                        CheckOutcome::Unknown
                    };
                }
                PART_CANDIDATE_FAILED => {
                    if has_pinned_requirement {
                        check_outcome = CheckOutcome::Failed;
                        failure_digest = ff.result;
                    } else {
                        check_outcome = CheckOutcome::Unknown;
                    }
                }
                _ => {}
            }
        }
    } else {
        // Generic / stand-in FinishFact. Never trust `ff.spent` as paid money!
        result_digest = first.result;
        check_outcome = if start_entry.is_some() {
            CheckOutcome::Ordinary
        } else {
            CheckOutcome::Unknown
        };
    }

    let mut sources: Vec<SourceWitness> = owning_puts
        .iter()
        .map(|(k, r)| SourceWitness {
            key: k.clone(),
            version: r.version(),
            place: r.place,
            role: DepRole::ProducerSource,
            required_live: true,
        })
        .chain(owning_served.iter().cloned())
        .collect();

    let (start_receipt, request_digest, task) = if let Some(start) = start_entry {
        out.supporting_receipts.insert(start.start_receipt);
        for dep in &start.sources {
            out.dependencies.push(SourceWitness {
                role: DepRole::JoinedSource,
                ..dep.clone()
            });
        }
        if out.try_binding.is_none() {
            out.try_binding = start.try_binding.clone();
        }
        // Finish consumes the pending Start locator binding.
        book.remove(&sk);
        (
            Some(start.start_receipt),
            start.request_digest,
            first.task.or(start.task),
        )
    } else {
        (None, None, first.task)
    };

    if action_digest.is_some() && out.action_digest_override.is_none() {
        out.action_digest_override = action_digest;
    }
    if result_digest.is_some() && out.result_digest_override.is_none() {
        out.result_digest_override = result_digest;
    }
    if failure_digest.is_some() && out.failure_digest_override.is_none() {
        out.failure_digest_override = failure_digest;
    }

    let _ = ctx_reads;
    sources = normalize_witnesses(sources);
    out.dependencies.extend(sources.iter().cloned());
    out.producer_facts.push(ProducerMeasure::Finish {
        producer: producer.clone(),
        locator,
        attempt: first.attempt,
        task,
        start_receipt,
        request_digest,
        action_digest,
        result_digest,
        failure_digest,
        check_outcome,
        sources,
    });
}

#[allow(clippy::too_many_arguments)]
fn consume_plan_fact(
    after: &CommitView<'_>,
    receipt: &Receipt,
    producer: &ProducerWitness,
    owning_puts: &[(RowKey, Row)],
    owning_served: &[SourceWitness],
    ctx_reads: &[SourceWitness],
    committed_works: &[WorkId],
    pf: PlanFact,
    book: &mut IndexBook<'_>,
    out: &mut JoinOutcome,
) {
    // Inspect owning `in_form` rows for optional typed team pattern, members, positive solo witness,
    // expected unit, and launched child ids — never keeping any raw string or payload!
    let inspected = inspect_plan_rows(owning_puts, pf);

    let team = match pf.team {
        Some(team_id) => TeamBinding {
            team: Some(team_id),
            redundancy: inspected.team_redundancy,
            members: inspected.members,
        },
        None => {
            // CRITICAL: Never assign `Alone` for lack of a team row. Only explicit positive solo proof!
            if inspected.positive_solo {
                TeamBinding {
                    team: None,
                    redundancy: TeamRedundancy::Alone,
                    members: Vec::new(),
                }
            } else {
                TeamBinding {
                    team: None,
                    redundancy: TeamRedundancy::Unknown,
                    members: Vec::new(),
                }
            }
        }
    };

    let expected_spend = pf.expected_spend.map(|amount| {
        let unit = inspected
            .expected_unit
            .or_else(|| (producer.pack.as_str() == "plan").then_some(Name::new("tokens")));
        ExpectedSpend {
            plan: pf.plan,
            amount,
            unit,
        }
    });

    let mut sources: Vec<SourceWitness> = owning_puts
        .iter()
        .map(|(k, r)| SourceWitness {
            key: k.clone(),
            version: r.version(),
            place: r.place,
            role: DepRole::ProducerSource,
            required_live: true,
        })
        .chain(owning_served.iter().cloned())
        .collect();
    // Also depend on the plan record in `memory.record` if present at this place.
    let plan_record_key = RowKey::by_id(core_rows::memory::TABLE_RECORD, pf.plan);
    if let Some(prow) = after.get(&plan_record_key)
        && prow.place == receipt.place
    {
        sources.push(SourceWitness {
            key: plan_record_key,
            version: prow.version(),
            place: prow.place,
            role: DepRole::JoinedSource,
            required_live: true,
        });
    }
    sources = normalize_witnesses(sources);

    // Update `(exact place, task)` plan binding index `b'p'`.
    let mut effective_team = team.clone();
    let mut effective_expected = expected_spend.clone();
    if let Some(task_id) = pf.task {
        let pk = plan_binding_key(receipt.place, task_id);
        let existing = book.load_checked::<PlanBindingEntry>(&pk, |e| &e.sources);
        if existing
            .as_ref()
            .is_some_and(|e| e.owner_pack != producer.pack)
        {
            // Never allow another pack to hijack a task's plan binding.
            return;
        }
        let mut entry = existing.unwrap_or_else(|| PlanBindingEntry {
            place: receipt.place,
            task: task_id,
            owner_pack: producer.pack.clone(),
            plan: pf.plan,
            team: TeamBinding::default(),
            team_conflict: false,
            expected_spend: None,
            receipt: receipt.id,
            sources: Vec::new(),
        });
        entry.plan = pf.plan;
        entry.receipt = receipt.id;
        merge_team(&mut entry.team, &mut entry.team_conflict, &team);
        if let Some(exp) = &expected_spend {
            entry.expected_spend = Some(exp.clone());
        }
        entry.sources.extend(ctx_reads.iter().cloned());
        entry.sources.extend(sources.iter().cloned());
        entry.sources = normalize_witnesses(entry.sources);
        let deps = entry.sources.clone();
        effective_team = if entry.team_conflict {
            TeamBinding::default()
        } else {
            entry.team.clone()
        };
        effective_expected = entry.expected_spend.clone();
        book.put(pk, &entry, deps);
    }

    // Resolve launched child work ids from `LaunchRow` children (via `b'r'`) or direct `run.work`
    // rows committed in this same act.
    let mut launched_works: Vec<WorkId> = Vec::new();
    for child_id in inspected.launched_children {
        let rk = id_key(PREFIX_RUN_CUT, child_id);
        if let Some(rc) = book.load_checked::<RunCutIndexEntry>(&rk, |e| &e.sources)
            && rc.place == receipt.place
            && !launched_works.contains(&rc.work)
        {
            launched_works.push(rc.work);
        }
    }
    if launched_works.is_empty() && committed_works.len() == 1 {
        launched_works.push(committed_works[0]);
    }

    for &work_id in &launched_works {
        let wk = id_key(PREFIX_WORK, work_id.0);
        if let Some(mut wb) = book.load_checked::<WorkBindingEntry>(&wk, |e| &e.sources) {
            if wb.task.is_none() {
                wb.task = pf.task;
            }
            if wb.plan.is_none() || wb.plan == Some(pf.plan) {
                wb.plan = Some(pf.plan);
                merge_team(&mut wb.team, &mut wb.team_conflict, &effective_team);
                if let Some(exp) = &effective_expected {
                    wb.expected_spend = Some(exp.clone());
                }
            } else {
                // Conflicting plan binding on the same work stays unknown.
                wb.team_conflict = true;
                wb.team = TeamBinding::default();
                wb.expected_spend = None;
            }
            wb.sources.extend(ctx_reads.iter().cloned());
            wb.sources.extend(sources.iter().cloned());
            wb.sources = normalize_witnesses(wb.sources);
            let deps = wb.sources.clone();
            book.put(wk, &wb, deps);
        }
    }

    out.dependencies.extend(sources.iter().cloned());
    out.producer_facts.push(ProducerMeasure::Plan {
        producer: producer.clone(),
        plan: pf.plan,
        task: pf.task,
        team: effective_team,
        expected_spend: effective_expected,
        launched_works,
        sources,
    });
}

fn merge_team(dst: &mut TeamBinding, conflict: &mut bool, incoming: &TeamBinding) {
    if *conflict || incoming.redundancy == TeamRedundancy::Unknown && incoming.team.is_none() {
        return;
    }
    if dst.redundancy == TeamRedundancy::Unknown && dst.team.is_none() {
        *dst = incoming.clone();
        return;
    }
    // An explicit team overrides a prior Alone; two distinct teams or conflicting patterns mark conflict.
    if dst.redundancy == TeamRedundancy::Alone && incoming.team.is_some() {
        *dst = incoming.clone();
        return;
    }
    if dst.team == incoming.team && dst.redundancy == incoming.redundancy {
        if dst.members.is_empty() && !incoming.members.is_empty() {
            dst.members = incoming.members.clone();
        }
        return;
    }
    *conflict = true;
    *dst = TeamBinding::default();
}

fn merge_plan_into_work(wb: &mut WorkBindingEntry, pb: &PlanBindingEntry) {
    if wb.plan.is_none() || wb.plan == Some(pb.plan) {
        wb.plan = Some(pb.plan);
        if pb.team_conflict {
            wb.team_conflict = true;
            wb.team = TeamBinding::default();
        } else {
            merge_team(&mut wb.team, &mut wb.team_conflict, &pb.team);
        }
        if wb.expected_spend.is_none() {
            wb.expected_spend = pb.expected_spend.clone();
        }
    }
}

// -------------------------------------------------------------------------------------------------
// Read-only bounded MessagePack `core_rows::form` inspector for optional typed Plan/Team/Launch
// fields (zero external deps, zero raw strings retained).
// -------------------------------------------------------------------------------------------------

#[derive(Default)]
struct InspectedPlan {
    team_redundancy: TeamRedundancy,
    members: Vec<Id>,
    positive_solo: bool,
    expected_unit: Option<Name>,
    launched_children: Vec<Id>,
}

fn classify_pattern_token(token: &str) -> Option<TeamRedundancy> {
    let trimmed = token.trim().to_ascii_lowercase();
    let (head, width) = match trimmed.split_once(':') {
        Some((h, w)) => (h.trim(), Some(w.trim())),
        None => (trimmed.as_str(), None),
    };
    match head {
        "solo" if width.is_none() || width == Some("1") => Some(TeamRedundancy::Alone),
        "committee" | "council" | "vote" | "market" => Some(TeamRedundancy::Planned),
        "ceo_decides" | "ceo" | "rotation" | "peer" => Some(TeamRedundancy::Exclusive),
        _ => None,
    }
}

fn inspect_plan_rows(owning_puts: &[(RowKey, Row)], pf: PlanFact) -> InspectedPlan {
    let mut res = InspectedPlan::default();
    for (_, row) in owning_puts {
        let Some(fields) = decode_form_top_map(&row.body) else {
            continue;
        };
        // 1. Team row shape: `{ task, team, pattern, members }`
        if let Some(team_id) = pf.team {
            let row_team = fields.get("team").and_then(FormVal::as_id);
            let row_task = fields.get("task").and_then(FormVal::as_id);
            if row_team == Some(team_id) && (pf.task.is_none() || row_task == pf.task) {
                if let Some(pat) = fields.get("pattern").and_then(FormVal::as_str)
                    && let Some(red) = classify_pattern_token(pat)
                    && red != TeamRedundancy::Alone
                {
                    res.team_redundancy = red;
                }
                if let Some(FormVal::Array(items)) = fields.get("members") {
                    let members: Vec<Id> = items.iter().filter_map(FormVal::as_id).collect();
                    if members.len() == items.len() {
                        res.members = members;
                    }
                }
            }
        } else {
            // Positive solo witness ONLY: explicit `solo: true` or `pattern: "solo"` (matching task/plan).
            let matches_plan = fields
                .get("plan")
                .and_then(FormVal::as_id)
                .is_none_or(|p| p == pf.plan);
            let matches_task = pf.task.is_none()
                || fields
                    .get("task")
                    .and_then(FormVal::as_id)
                    .is_none_or(|t| Some(t) == pf.task);
            if matches_plan && matches_task {
                if fields.get("solo").and_then(FormVal::as_bool) == Some(true) {
                    res.positive_solo = true;
                }
                if let Some(pat) = fields.get("pattern").and_then(FormVal::as_str)
                    && classify_pattern_token(pat) == Some(TeamRedundancy::Alone)
                {
                    res.positive_solo = true;
                }
            }
        }

        // 2. Optional typed `unit` name on a forecast/launch row.
        if res.expected_unit.is_none()
            && let Some(u) = fields.get("unit").and_then(FormVal::as_str)
            && let Ok(name) = Name::parse(u)
        {
            res.expected_unit = Some(name);
        }

        // 3. Launch row shape: `{ plan, children: [{ task, child }, ...] }`
        if fields.get("plan").and_then(FormVal::as_id) == Some(pf.plan)
            && let Some(FormVal::Array(children)) = fields.get("children")
        {
            for child in children {
                let FormVal::Map(cmap) = child else { continue };
                let c_task = cmap.get("task").and_then(FormVal::as_id);
                let c_child = cmap.get("child").and_then(FormVal::as_id);
                if let (Some(ct), Some(cc)) = (c_task, c_child)
                    && (pf.task.is_none() || pf.task == Some(ct))
                    && !res.launched_children.contains(&cc)
                {
                    res.launched_children.push(cc);
                }
            }
        }
    }
    res
}

pub(super) enum FormVal<'a> {
    Bool(bool),
    Str(&'a str),
    Bin(&'a [u8]),
    Array(Vec<FormVal<'a>>),
    Map(BTreeMap<&'a str, FormVal<'a>>),
    Other,
}

impl<'a> FormVal<'a> {
    fn as_bool(&self) -> Option<bool> {
        match *self {
            FormVal::Bool(b) => Some(b),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&'a str> {
        match *self {
            FormVal::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_id(&self) -> Option<Id> {
        match *self {
            FormVal::Bin(b) => Id::from_stored(b),
            _ => None,
        }
    }
}

pub(super) fn decode_form_top_map(stored: &[u8]) -> Option<BTreeMap<&str, FormVal<'_>>> {
    let (&version, rest) = stored.split_first()?;
    if version != core_rows::form::FORM_V1 {
        return None;
    }
    let mut cur = rest;
    match read_mp(&mut cur, 0)? {
        FormVal::Map(m) if cur.is_empty() => Some(m),
        _ => None,
    }
}

fn take<'a>(cur: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    if cur.len() < n {
        return None;
    }
    let (head, tail) = cur.split_at(n);
    *cur = tail;
    Some(head)
}

fn read_u8(cur: &mut &[u8]) -> Option<u8> {
    Some(take(cur, 1)?[0])
}

fn read_u16(cur: &mut &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes(take(cur, 2)?.try_into().ok()?))
}

fn read_u32(cur: &mut &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(take(cur, 4)?.try_into().ok()?))
}

fn read_mp<'a>(cur: &mut &'a [u8], depth: u8) -> Option<FormVal<'a>> {
    if depth > 6 {
        return None;
    }
    let tag = read_u8(cur)?;
    match tag {
        0x00..=0x7f | 0xe0..=0xff => Some(FormVal::Other),
        0xc0 => Some(FormVal::Other),
        0xc2 => Some(FormVal::Bool(false)),
        0xc3 => Some(FormVal::Bool(true)),
        0xcc | 0xd0 => {
            take(cur, 1)?;
            Some(FormVal::Other)
        }
        0xcd | 0xd1 => {
            take(cur, 2)?;
            Some(FormVal::Other)
        }
        0xca | 0xce | 0xd2 => {
            take(cur, 4)?;
            Some(FormVal::Other)
        }
        0xcb | 0xcf | 0xd3 => {
            take(cur, 8)?;
            Some(FormVal::Other)
        }
        0xa0..=0xbf => {
            let len = usize::from(tag & 0x1f);
            let s = std::str::from_utf8(take(cur, len)?).ok()?;
            Some(FormVal::Str(s))
        }
        0xd9 => {
            let len = usize::from(read_u8(cur)?);
            let s = std::str::from_utf8(take(cur, len)?).ok()?;
            Some(FormVal::Str(s))
        }
        0xda => {
            let len = usize::from(read_u16(cur)?);
            let s = std::str::from_utf8(take(cur, len)?).ok()?;
            Some(FormVal::Str(s))
        }
        0xdb => {
            let len = usize::try_from(read_u32(cur)?).ok()?;
            let s = std::str::from_utf8(take(cur, len)?).ok()?;
            Some(FormVal::Str(s))
        }
        0xc4 => {
            let len = usize::from(read_u8(cur)?);
            Some(FormVal::Bin(take(cur, len)?))
        }
        0xc5 => {
            let len = usize::from(read_u16(cur)?);
            Some(FormVal::Bin(take(cur, len)?))
        }
        0xc6 => {
            let len = usize::try_from(read_u32(cur)?).ok()?;
            Some(FormVal::Bin(take(cur, len)?))
        }
        0x90..=0x9f => read_array(cur, usize::from(tag & 0x0f), depth + 1),
        0xdc => {
            let len = usize::from(read_u16(cur)?);
            read_array(cur, len, depth + 1)
        }
        0xdd => {
            let len = usize::try_from(read_u32(cur)?).ok()?;
            read_array(cur, len, depth + 1)
        }
        0x80..=0x8f => read_map(cur, usize::from(tag & 0x0f), depth + 1),
        0xde => {
            let len = usize::from(read_u16(cur)?);
            read_map(cur, len, depth + 1)
        }
        0xdf => {
            let len = usize::try_from(read_u32(cur)?).ok()?;
            read_map(cur, len, depth + 1)
        }
        // Ext types (fixext1..16, ext8/16/32)
        0xd4 => {
            take(cur, 2)?;
            Some(FormVal::Other)
        }
        0xd5 => {
            take(cur, 3)?;
            Some(FormVal::Other)
        }
        0xd6 => {
            take(cur, 5)?;
            Some(FormVal::Other)
        }
        0xd7 => {
            take(cur, 9)?;
            Some(FormVal::Other)
        }
        0xd8 => {
            take(cur, 17)?;
            Some(FormVal::Other)
        }
        0xc7 => {
            let len = usize::from(read_u8(cur)?);
            take(cur, 1 + len)?;
            Some(FormVal::Other)
        }
        0xc8 => {
            let len = usize::from(read_u16(cur)?);
            take(cur, 1 + len)?;
            Some(FormVal::Other)
        }
        0xc9 => {
            let len = usize::try_from(read_u32(cur)?).ok()?;
            take(cur, 1 + len)?;
            Some(FormVal::Other)
        }
        _ => None,
    }
}

fn read_array<'a>(cur: &mut &'a [u8], len: usize, depth: u8) -> Option<FormVal<'a>> {
    if len > 4096 {
        return None;
    }
    let mut items = Vec::with_capacity(len.min(64));
    for _ in 0..len {
        items.push(read_mp(cur, depth)?);
    }
    Some(FormVal::Array(items))
}

fn read_map<'a>(cur: &mut &'a [u8], len: usize, depth: u8) -> Option<FormVal<'a>> {
    if len > 4096 {
        return None;
    }
    let mut map = BTreeMap::new();
    for _ in 0..len {
        let k = read_mp(cur, depth)?;
        let v = read_mp(cur, depth)?;
        if let FormVal::Str(ks) = k {
            map.insert(ks, v);
        }
    }
    Some(FormVal::Map(map))
}
