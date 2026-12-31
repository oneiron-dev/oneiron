//! Gate-local receipt-bound measurements and keyed point indexes (`row gate-bind-call-measures-to-tries`).
//!
//! Stamped atomically inside `commit::land_with_outcomes` after `receipt::changed`, `receipt::rows`,
//! and `receipt::signature_rows` so measurement adds no world-visible receipt line, never turns a
//! read into `Did::Act`, keeps receipt signatures unchanged, preserves plain-read batching
//! (`commit::read_wait`), and never vetoes or alters an actor's outcome.
//!
//! A measure is of a stored receipt: a plain read that leaves none (row
//! `plain-reads-leave-no-signed-receipt`) is not measured.
//!
//! Only typed facts, exact producer/holder/version and permission witnesses, internal source
//! dependencies, and keyed joins are kept — never raw text, notes, claims, arguments, or payloads.

mod joins;
mod sources;
#[cfg(test)]
pub(crate) mod tests;

pub use sources::{DepRole, SourceWitness};
pub(crate) use sources::{
    has_dependent_measures, is_transient_lifecycle_table, sweep_erased_or_redacted,
};

use crate::Gate;
use crate::kinds::{KIND_RUN_MEASURE, TABLE_RUN_MEASURE};
use crate::types::{ActHeader, CallId, HeldId, Origin, Receipt, ReceiptEnd, ReceiptId};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::AskId;
use core_decls::grant::Holder;
use core_line::{HeldFor, HoldId, LineId, UnitClass};
use core_pack_api::run_evidence::{AttemptRef, ProducerFact};
use core_pack_api::{ContentHash, Version};
use core_people::PersonId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Op, Row, RowKey, Stamp, View};
use core_run::activity::{Life, Transition};
use core_run::{TryId, TryRef, WorkId};
use serde::{Deserialize, Serialize};

pub(crate) const PURPOSE_REQUEST_FALLBACK: Purpose = Purpose::new("gate.run_measure.request");
pub(crate) const PURPOSE_RESULT_DIGEST: Purpose = Purpose::new("gate.run_measure.result");
pub(crate) const PURPOSE_FAILURE_DIGEST: Purpose = Purpose::new("gate.run_measure.failure");
pub(crate) const PURPOSE_OVERFLOW_SOURCES: Purpose =
    Purpose::new("gate.run_measure.overflow_sources");

pub const MAX_EXPLICIT_SERVED_WITNESSES: usize = 64;
const V2_ENVELOPE_MAGIC: &[u8; 4] = b"\xffRM2";

pub(crate) fn purposes() -> Vec<Purpose> {
    vec![
        PURPOSE_REQUEST_FALLBACK,
        PURPOSE_RESULT_DIGEST,
        PURPOSE_FAILURE_DIGEST,
        PURPOSE_OVERFLOW_SOURCES,
        sources::PURPOSE_DEP_KEY,
        sources::PURPOSE_INDEX_KEY,
        joins::PURPOSE_TASK_KEY,
        joins::PURPOSE_START_KEY,
        joins::PURPOSE_PLAN_KEY,
    ]
}

/// Closed typed proof strength matching `core_people::HowProved` (no free text).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProvedHow {
    OwnKey,
    Kit,
    MachineWord,
}

impl From<core_people::HowProved> for ProvedHow {
    fn from(how: core_people::HowProved) -> Self {
        match how {
            core_people::HowProved::OwnKey => Self::OwnKey,
            core_people::HowProved::Kit => Self::Kit,
            core_people::HowProved::MachineWord => Self::MachineWord,
        }
    }
}

/// Exact compiled producer identity and version witness (never set by a body).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProducerWitness {
    pub pack: Name,
    pub version: Version,
    pub pin_hash: ContentHash,
    pub verb: Name,
}

/// Receipt -> proof & permission witness binding for V.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofBinding {
    pub actor: Holder,
    pub for_whom: Holder,
    /// Proved agent id (from active narrowed run cut / carry session when present, else `actor.id`).
    pub agent: Id,
    pub machine: Id,
    pub proved: Option<ProvedHow>,
    /// Exact Grant / permission witnesses in force at commit (`Receipt.under`).
    pub under: Vec<Id>,
    pub producer: Option<ProducerWitness>,
    pub outer: Option<CallId>,
    pub signed: bool,
}

/// Closed team redundancy classification (never `Alone` for lack of a team row).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TeamRedundancy {
    #[default]
    Unknown,
    Alone,
    Planned,
    Exclusive,
}

impl TeamRedundancy {
    #[allow(dead_code)]
    pub const fn as_name(self) -> Name {
        match self {
            Self::Unknown => Name::new("plan.unknown"),
            Self::Alone => Name::new("plan.alone"),
            Self::Planned => Name::new("plan.planned"),
            Self::Exclusive => Name::new("plan.exclusive"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TeamBinding {
    pub team: Option<Id>,
    pub redundancy: TeamRedundancy,
    pub members: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedSpend {
    pub plan: Id,
    pub amount: u64,
    pub unit: Option<Name>,
}

/// Receipt -> Run try binding for V. Same work key, different try -> different `try_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryBinding {
    pub try_id: TryId,
    pub work: WorkId,
    pub fence: u64,
    pub number: u32,
    pub work_kind: Option<Name>,
    pub governing_fence: u64,
    pub task: Option<Id>,
    pub plan: Option<Id>,
    pub team: TeamBinding,
    pub expected_spend: Option<ExpectedSpend>,
}

impl TryBinding {
    #[allow(dead_code)]
    pub fn attempt_ref(&self) -> AttemptRef {
        AttemptRef {
            attempt: self.try_id.0,
            work: Some(self.work.0),
            generation: self.fence,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettlementStage {
    Held,
    Spent,
    GivenBack,
    WrittenOff,
}

/// Receipt -> settlement binding for V, derived exclusively from a real `core_line::HoldRow`
/// matched by exact `(hold, take)` (and verified against `Meter::closed` when metered).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementBinding {
    pub hold: HoldId,
    pub take: u32,
    pub line: LineId,
    pub generation: u64,
    pub unit_class: UnitClass,
    pub unit: Name,
    pub payer: Id,
    pub held_for: HeldFor,
    pub stage: SettlementStage,
    pub amount: u64,
    /// Own settled spend (`Some(charged)` ONLY when `stage == Spent`; distinguishes `Some(0)` from `None`).
    pub settled_spend: Option<u64>,
    pub reported: Option<u64>,
    pub hold_receipt: Option<ReceiptId>,
    pub meter_effect: Option<Id>,
    pub try_id: Option<TryId>,
    pub hold_row_version: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallOutcome {
    Applied,
    Refused,
    Held,
    Dropped,
    IntentWritten,
    OutcomeRecorded,
}

impl CallOutcome {
    pub const fn as_name(self) -> Name {
        match self {
            Self::Applied => Name::new("call.applied"),
            Self::Refused => Name::new("call.refused"),
            Self::Held => Name::new("call.held"),
            Self::Dropped => Name::new("call.dropped"),
            Self::IntentWritten => Name::new("call.intent_written"),
            Self::OutcomeRecorded => Name::new("call.outcome_recorded"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallKind {
    Work,
    Read,
    Wait,
    Outcome,
    System,
}

impl CallKind {
    #[allow(dead_code)]
    pub const fn as_name(self) -> Name {
        match self {
            Self::Work => Name::new("call.work"),
            Self::Read => Name::new("call.read"),
            Self::Wait => Name::new("call.wait"),
            Self::Outcome => Name::new("call.outcome"),
            Self::System => Name::new("call.system"),
        }
    }
}

/// Typed call observation stamped on a receipt (digests and closed enums only; no raw text/payload).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallMeasure {
    pub verb: Name,
    pub request_digest: Id,
    pub input_digest: Option<Id>,
    pub result_digest: Id,
    pub outcome: CallOutcome,
    pub word: Option<Name>,
    pub failure_digest: Option<Id>,
    pub call_kind: CallKind,
    pub is_read: bool,
    pub waits: bool,
    /// Settled spend from verified `SettlementBinding` only; never from a body's note.
    pub spent: Option<u64>,
    pub held_id: Option<HeldId>,
    pub ask_id: Option<AskId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitClass {
    Queue,
    Person,
    Other,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitTransition {
    Opened(WaitClass),
    Closed(WaitClass),
    Switched {
        closed: WaitClass,
        opened: WaitClass,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivitySpan {
    pub life: Life,
    pub wait_class: Option<WaitClass>,
    pub from: Moment,
    pub until: Option<Moment>,
}

/// Folded Run try transition delta stamped inside the commit touching `run.try`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryTransitionMeasure {
    pub try_ref: TryRef,
    pub work: WorkId,
    pub number: u32,
    pub work_kind: Option<Name>,
    pub governing_fence: u64,
    pub transition: Transition,
    pub life: Life,
    pub previous_life: Option<Life>,
    pub wait_class: Option<WaitClass>,
    pub wait_event: Option<WaitTransition>,
    pub started: bool,
    pub activity_signal: bool,
    pub last_signal: Option<Moment>,
    pub lease_end: Option<Moment>,
    pub blocked: bool,
    pub ended_at: Option<Moment>,
    pub complete: bool,
    pub spans: Vec<ActivitySpan>,
    pub plan: Option<Id>,
    pub team: TeamBinding,
    pub expected_spend: Option<ExpectedSpend>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequiredSupport {
    Missing,
    Present,
    Unknown,
    NotRequired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckOutcome {
    Passed,
    Failed,
    Ordinary,
    Cut,
    NotStarted,
    Unknown,
}

/// Verified write-side producer observation consumed from `CoreCalls::note_run_fact`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProducerMeasure {
    Task {
        producer: ProducerWitness,
        task: Id,
        attempt: Option<AttemptRef>,
        closing_result: Option<Id>,
        required_support: RequiredSupport,
        sources: Vec<SourceWitness>,
    },
    Start {
        producer: ProducerWitness,
        locator: Id,
        attempt: AttemptRef,
        task: Option<Id>,
        plan: Option<Id>,
        request_digest: Option<Id>,
        requirement_digests: Vec<Id>,
        standing_done: Option<(Id, Id)>,
        standing_done_receipt: Option<ReceiptId>,
        sources: Vec<SourceWitness>,
    },
    Finish {
        producer: ProducerWitness,
        locator: Id,
        attempt: AttemptRef,
        task: Option<Id>,
        start_receipt: Option<ReceiptId>,
        request_digest: Option<Id>,
        action_digest: Option<Id>,
        result_digest: Option<Id>,
        failure_digest: Option<Id>,
        check_outcome: CheckOutcome,
        sources: Vec<SourceWitness>,
    },
    Plan {
        producer: ProducerWitness,
        plan: Id,
        task: Option<Id>,
        team: TeamBinding,
        expected_spend: Option<ExpectedSpend>,
        launched_works: Vec<WorkId>,
        sources: Vec<SourceWitness>,
    },
}

impl ProducerMeasure {
    pub(super) fn sources(&self) -> &[SourceWitness] {
        match self {
            Self::Task { sources, .. }
            | Self::Start { sources, .. }
            | Self::Finish { sources, .. }
            | Self::Plan { sources, .. } => sources,
        }
    }
}

/// Opening widening denial bound exclusively at `kinds::opening::deny` (`Waiting -> Denied`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningDenialMeasure {
    pub ask: AskId,
    pub held: HeldId,
    pub requester: PersonId,
    pub key: Name,
    pub reach: core_grant::Reach,
    pub word: Name,
    pub request_receipt: Option<ReceiptId>,
    pub requester_try: Option<TryBinding>,
    pub slot_id: Id,
}

/// Complete Gate-local typed measurement bound to one exact receipt id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMeasure {
    pub receipt: ReceiptId,
    pub at: Moment,
    pub call: CallId,
    pub verb: Name,
    pub place: Place,
    pub end: ReceiptEnd,
    pub word: Option<Name>,
    pub proof: ProofBinding,
    pub try_binding: Option<TryBinding>,
    pub settlement: Option<SettlementBinding>,
    pub call_measure: Option<CallMeasure>,
    pub transitions: Vec<TryTransitionMeasure>,
    pub producer_facts: Vec<ProducerMeasure>,
    pub opening_denial: Option<OpeningDenialMeasure>,
    pub supporting_receipts: Vec<ReceiptId>,
    pub dependencies: Vec<SourceWitness>,
}

/// Bulk reads have no individually bindable keys. Erasure uses the place set, and
/// disclosure requires proof for the whole span at every place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverflowSources {
    pub count: u32,
    pub digest: Id,
    pub places: Vec<Place>,
    pub min_when: Moment,
    pub max_when: Moment,
    pub has_restricted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredRunMeasure {
    pub measure: RunMeasure,
    pub overflow: Option<OverflowSources>,
}

pub(crate) fn encode_stored_measure(stored: &StoredRunMeasure) -> Option<Vec<u8>> {
    if stored.overflow.is_none() {
        return postcard::to_allocvec(&stored.measure).ok();
    }
    postcard::to_extend(stored, V2_ENVELOPE_MAGIC.to_vec()).ok()
}

pub(crate) fn decode_stored_measure(row: &Row) -> Option<StoredRunMeasure> {
    // A legacy body starts with the receipt id's rule tag, never 0xff.
    if let Some(body) = row.body.strip_prefix(V2_ENVELOPE_MAGIC) {
        return postcard::from_bytes::<StoredRunMeasure>(body).ok();
    }
    Some(StoredRunMeasure {
        measure: row.read::<RunMeasure>()?,
        overflow: None,
    })
}

/// Call-side context passed into `commit::land_with_outcomes` for an act commit.
#[derive(Clone, Debug)]
pub(crate) struct CallContext {
    pub request_digest: Id,
    pub output_digest: Option<Id>,
    pub is_read: bool,
    pub is_plain_read: bool,
    pub is_money_hold: bool,
    pub is_wait_call: bool,
    pub has_prior_stage: bool,
    pub producer: Option<ProducerWitness>,
    pub agent_id: Option<Id>,
    pub work_of_try: Option<WorkId>,
    pub served: Vec<(RowKey, Id, Place)>,
    pub inner_read: Vec<(RowKey, Id, Place)>,
    pub outer_read: Vec<(RowKey, Id, Place)>,
    pub run_facts: Vec<ProducerFact>,
    pub held_id: Option<HeldId>,
    pub ask_id: Option<AskId>,
    pub outcome_of_call: Option<CallId>,
}

impl CallContext {
    pub(crate) fn for_request(request_digest: Id) -> Self {
        Self {
            request_digest,
            output_digest: None,
            is_read: false,
            is_plain_read: false,
            is_money_hold: false,
            is_wait_call: false,
            has_prior_stage: true,
            producer: None,
            agent_id: None,
            work_of_try: None,
            served: Vec::new(),
            inner_read: Vec::new(),
            outer_read: Vec::new(),
            run_facts: Vec::new(),
            held_id: None,
            ask_id: None,
            outcome_of_call: None,
        }
    }
}

pub(crate) fn measure_key(receipt: &ReceiptId) -> RowKey {
    RowKey::by_id(TABLE_RUN_MEASURE, receipt.0)
}

/// True when `key` is a receipt-exclusive run-measurement op allowed inside a plain-read batched
/// commit (`commit::read_wait::only_its_receipt`).
pub(crate) fn is_plain_read_measure_key(key: &RowKey, receipt: &ReceiptId) -> bool {
    *key == measure_key(receipt) || sources::is_measure_dep_key_for_receipt(key, receipt)
}

/// Digests an act's output bytes without retaining raw output content.
pub(crate) fn output_digest(bytes: &[u8]) -> Id {
    Id::of(PURPOSE_RESULT_DIGEST, &[b"output", bytes])
}

/// Resolves the exact active compiled pack witness for `pack` and `verb`, if any.
pub(crate) fn compiled_producer_witness(
    gate: &Gate,
    pack: &Name,
    verb: &Name,
) -> Option<ProducerWitness> {
    if *pack == core_pack::CORE {
        return None;
    }
    let pin = gate
        .tables
        .pins
        .iter()
        .find(|p| p.name == *pack)
        .cloned()
        .or_else(|| {
            gate.compiled
                .iter()
                .find(|d| d.name == *pack)
                .map(core_pack_api::Declaration::pin)
        })?;
    Some(ProducerWitness {
        pack: pack.clone(),
        version: pin.version,
        pin_hash: pin.hash,
        verb: verb.clone(),
    })
}

pub(super) fn fallback_request_digest(receipt: &Receipt) -> Id {
    let actor = postcard::to_allocvec(&receipt.actor).unwrap_or_default();
    let place = postcard::to_allocvec(&receipt.place).unwrap_or_default();
    Id::of(
        PURPOSE_REQUEST_FALLBACK,
        &[
            receipt.verb.as_str().as_bytes(),
            &receipt.call.0.to_stored(),
            &actor,
            &place,
        ],
    )
}

fn outcome_of(end: ReceiptEnd) -> Option<CallOutcome> {
    match end {
        ReceiptEnd::Applied => Some(CallOutcome::Applied),
        ReceiptEnd::Refused => Some(CallOutcome::Refused),
        ReceiptEnd::Held => Some(CallOutcome::Held),
        ReceiptEnd::Dropped => Some(CallOutcome::Dropped),
        ReceiptEnd::IntentWritten => Some(CallOutcome::IntentWritten),
        ReceiptEnd::OutcomeRecorded => Some(CallOutcome::OutcomeRecorded),
        ReceiptEnd::FirstCommit | ReceiptEnd::Received | ReceiptEnd::ReadLeft => None,
    }
}

fn call_kind_of(
    header: &ActHeader,
    has_ctx: bool,
    is_read: bool,
    is_wait_call: bool,
    outcome: CallOutcome,
) -> CallKind {
    if outcome == CallOutcome::Held || is_wait_call {
        return CallKind::Wait;
    }
    if is_read {
        return CallKind::Read;
    }
    match &header.origin {
        Origin::Outcome { .. } => CallKind::Outcome,
        Origin::Work { .. }
        | Origin::Job { .. }
        | Origin::Asked { .. }
        | Origin::Host
        | Origin::Nested { .. }
        | Origin::HeldResume(_) => {
            if header.verb.is_under(&Name::new("gate")) && !has_ctx {
                CallKind::System
            } else {
                CallKind::Work
            }
        }
        Origin::FirstCommit | Origin::Rooting => CallKind::System,
    }
}

fn compute_result_digest(
    receipt: &Receipt,
    outcome: CallOutcome,
    output_digest: Option<Id>,
    override_digest: Option<Id>,
) -> Id {
    if let Some(d) = override_digest {
        return d;
    }
    if matches!(outcome, CallOutcome::Applied | CallOutcome::OutcomeRecorded)
        && let Some(d) = output_digest
    {
        return d;
    }
    let tag = outcome.as_name();
    let word = receipt
        .word
        .as_ref()
        .map_or(&[][..], |w| w.as_str().as_bytes());
    Id::of(PURPOSE_RESULT_DIGEST, &[tag.as_str().as_bytes(), word])
}

fn compute_failure_digest(
    receipt: &Receipt,
    outcome: CallOutcome,
    override_digest: Option<Id>,
) -> Option<Id> {
    if let Some(d) = override_digest {
        return Some(d);
    }
    if matches!(outcome, CallOutcome::Refused | CallOutcome::Dropped) {
        let word = receipt
            .word
            .as_ref()
            .map_or(&[][..], |w| w.as_str().as_bytes());
        return Some(Id::of(
            PURPOSE_FAILURE_DIGEST,
            &[outcome.as_name().as_str().as_bytes(), word],
        ));
    }
    None
}

opened! {
/// Gate's private exact-id lookup for a receipt's local measurement (`opened!` for `core-gate-tests`).
///
/// Fails closed (returns `None`) for:
/// - unverified arrived receipts (`TABLE_RECEIPT_OF_ARRIVAL` or peer heads lacking a local measure),
/// - old heads written without a measurement row,
/// - any measure whose stored head no longer matches,
/// - any measure whose source dependency was erased, redacted past its version, or lost while required.
#[allow(dead_code)]
pub fn measure_for_receipt(view: &dyn View, receipt: &ReceiptId) -> Option<RunMeasure> {
    let row = view.get(&measure_key(receipt))?;
    if row.kind != KIND_RUN_MEASURE {
        return None;
    }
    let measure = decode_stored_measure(&row)?.measure;
    if measure.receipt != *receipt {
        return None;
    }
    // Verify against the actual travelling receipt head (never an arrival head).
    let head_row = view.get(&super::receipt_key(receipt))?;
    let head: Receipt = head_row.read_in_form().ok()?;
    if head.id != measure.receipt
        || head.at != measure.at
        || head.call != measure.call
        || head.verb != measure.verb
        || head.place != measure.place
        || head.end != measure.end
        || head.actor != measure.proof.actor
        || head.machine != measure.proof.machine
    {
        return None;
    }
    if !sources::all_witnesses_stand(view, &measure.dependencies) {
        return None;
    }
    Some(measure)
}
}

fn bound_served_witnesses(
    mut dependencies: Vec<SourceWitness>,
    before: &dyn View,
    after: Option<&sources::CommitView<'_>>,
    at: Moment,
) -> (Vec<SourceWitness>, Option<OverflowSources>) {
    let served = |d: &SourceWitness| d.role == DepRole::Served && !d.required_live;
    if dependencies.len() <= MAX_EXPLICIT_SERVED_WITNESSES
        || dependencies
            .iter()
            .filter(|d| served(d))
            .nth(MAX_EXPLICIT_SERVED_WITNESSES)
            .is_none()
    {
        return (dependencies, None);
    }

    // Normalization and the plain-read map already give key order. Keep that order
    // for both the restricted slots and the digest, even for an unsorted caller.
    dependencies.sort_unstable();
    let mut explicit = Vec::new();
    let mut restricted_slots = MAX_EXPLICIT_SERVED_WITNESSES;
    let mut count = 0u32;
    let mut bytes = Vec::new();
    let mut places = std::collections::BTreeSet::new();
    let mut min_when = Moment(u64::MAX);
    let mut max_when = Moment(0);
    let mut has_restricted = false;
    for dep in dependencies {
        if !served(&dep) {
            explicit.push(dep);
            continue;
        }
        let (plain, when) = sources::served_source(before, after, &dep).unwrap_or((false, at));
        if !plain && restricted_slots > 0 {
            restricted_slots -= 1;
            explicit.push(dep);
            continue;
        }
        has_restricted |= !plain;
        count = count.saturating_add(1);
        places.insert(dep.place);
        min_when = min_when.min(when);
        max_when = max_when.max(when);
        bytes = postcard::to_extend(&(&dep.key, dep.version, dep.place, dep.role), bytes)
            .expect("a witness is a row key, ids and closed enums");
    }
    let overflow = OverflowSources {
        count,
        digest: Id::of(PURPOSE_OVERFLOW_SOURCES, &[&bytes]),
        places: places.into_iter().collect(),
        min_when,
        max_when,
        has_restricted,
    };
    (explicit, Some(overflow))
}

/// Infallible measurement hook called inside `commit::land_with_outcomes` right after receipt and
/// signature rows are built. Never returns an error and never appends expectations, so measurement
/// can never veto or alter an actor's outcome.
#[allow(clippy::too_many_arguments)]
pub(crate) fn commit_ops(
    gate: &Gate,
    before: &dyn View,
    header: &ActHeader,
    end: ReceiptEnd,
    acts: &[core_vault::SignedAct],
    clear: &[core_rows::store::Marker],
    ops: &[Op],
    stamped_start: usize,
    receipt: &Receipt,
    with_receipt: bool,
    signed: bool,
    stamp: &Stamp,
    ctx: Option<CallContext>,
) -> Vec<Op> {
    let mask = sources::OpsMask::scan(ops, stamped_start, acts);
    let mut after_opt: Option<sources::CommitView<'_>> = None;

    // 1. Always collect and sweep erased/redacted/lost required sources (including on `Received`!).
    let (lost, mut out_ops, swept_indexes) = if mask.has_lost_candidate {
        let after = after_opt.get_or_insert_with(|| sources::CommitView::new(before, ops));
        let lost = sources::collect_lost_sources(before, after, ops, acts);
        if lost.is_empty() {
            (lost, Vec::new(), std::collections::BTreeSet::new())
        } else {
            let (inv_ops, swept) = sources::invalidation_ops(before, after, &lost);
            (lost, inv_ops, swept)
        }
    } else {
        (
            sources::LostSources::default(),
            Vec::new(),
            std::collections::BTreeSet::new(),
        )
    };

    // 2. Do not stamp local evidence on joining first commit, vault bootstrap, unverified arrival,
    // pre-send `ReadLeft` audit markers, or pure storage-upkeep ticks.
    if !with_receipt {
        return out_ops;
    }
    let Some(outcome) = outcome_of(end) else {
        return out_ops;
    };
    if ctx.is_none()
        && (receipt.verb == crate::kinds::WORK_STANDING_ACCESS
            || receipt.verb == crate::kinds::WORK_PEER_RECEIPT_LINES
            || receipt.verb == crate::kinds::WORK_MODEL_IDS)
    {
        return out_ops;
    }

    let local_ops = ops.get(stamped_start..).unwrap_or(&[]);
    let is_plain_read = ctx.as_ref().is_some_and(|c| c.is_plain_read);
    let may_have_call_entry = !is_plain_read
        && (ctx
            .as_ref()
            .is_none_or(|c| c.has_prior_stage || c.is_money_hold || c.outcome_of_call.is_some())
            || end != ReceiptEnd::Applied
            || matches!(
                header.origin,
                Origin::HeldResume(_) | Origin::Outcome { .. }
            ));
    let needs_joins = if is_plain_read {
        ctx.as_ref().is_some_and(|c| c.work_of_try.is_some())
            || joins::work_from_origin(&header.origin).is_some()
    } else {
        mask.has_any_join_op()
            || may_have_call_entry
            || ctx
                .as_ref()
                .is_some_and(|c| !c.run_facts.is_empty() || c.work_of_try.is_some())
            || joins::work_from_origin(&header.origin).is_some()
    };

    // 3. Run keyed joins only when this commit participates in a try, lifecycle, settlement,
    // opening, or producer observation. Fast-path reads and ordinary writes skip `CommitView` and
    // `IndexBook` entirely.
    let (join_out, book_ops) = if needs_joins {
        let after = after_opt.get_or_insert_with(|| sources::CommitView::new(before, ops));
        let mut book = joins::IndexBook::new(before, after, &swept_indexes, receipt.place, *stamp);
        let out = if is_plain_read {
            joins::run_plain_read_joins(before, after, header, ctx.as_ref(), &mut book)
        } else {
            joins::run_joins(
                gate,
                before,
                after,
                header,
                end,
                clear,
                local_ops,
                mask,
                may_have_call_entry,
                receipt,
                stamp,
                ctx.as_ref(),
                &mut book,
            )
        };
        let b_ops = if is_plain_read {
            Vec::new()
        } else {
            book.into_ops()
        };
        (out, b_ops)
    } else {
        (joins::JoinOutcome::new(), Vec::new())
    };

    // Do not stamp a run measurement on pure internal feed-cursor housekeeping commits
    // (`gate.tick`, `gate.hear`) that carry no call context and no run evidence.
    if ctx.is_none()
        && matches!(receipt.verb.as_str(), "gate.tick" | "gate.hear")
        && join_out.transitions.is_empty()
        && join_out.try_binding.is_none()
        && join_out.settlement.is_none()
        && join_out.opening_denial.is_none()
        && join_out.producer_facts.is_empty()
        && join_out.inherited_call.is_none()
        && join_out.supporting_receipts.is_empty()
    {
        out_ops.extend(book_ops);
        return out_ops;
    }

    let has_ctx = ctx.is_some();
    let (
        ctx_served,
        ctx_inner,
        ctx_outer,
        ctx_producer,
        ctx_request,
        ctx_output,
        ctx_is_read,
        ctx_is_wait,
        ctx_agent,
        ctx_held,
        ctx_ask,
    ) = match ctx {
        Some(c) => (
            c.served,
            c.inner_read,
            c.outer_read,
            c.producer,
            Some(c.request_digest),
            c.output_digest,
            c.is_read,
            c.is_wait_call,
            c.agent_id,
            c.held_id,
            c.ask_id,
        ),
        None => (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            false,
            false,
            None,
            None,
            None,
        ),
    };

    // 4. Assemble internal source dependencies (served, inner, outer, changed, joined/producer).
    let dependencies: Vec<SourceWitness> = if is_plain_read
        && join_out.dependencies.is_empty()
        && ctx_inner.is_empty()
        && ctx_outer.is_empty()
        && !mask.has_local_non_transient_put
        && lost.is_empty()
    {
        // Plain-read fast path: `ctx_served` comes from `NarrowedView`'s sorted BTreeMap already
        // filtered of transient tables, and `lost` is empty.
        ctx_served
            .into_iter()
            .filter(|(k, _, _)| !sources::is_transient_lifecycle_table(&k.table))
            .map(|(key, version, place)| SourceWitness {
                key,
                version,
                place,
                role: DepRole::Served,
                required_live: false,
            })
            .collect()
    } else {
        let mut raw_deps = join_out.dependencies;
        raw_deps.reserve(ctx_served.len() + ctx_inner.len() + ctx_outer.len());
        for (key, version, place) in ctx_served {
            raw_deps.push(SourceWitness {
                key,
                version,
                place,
                role: DepRole::Served,
                required_live: false,
            });
        }
        for (key, version, place) in ctx_inner {
            raw_deps.push(SourceWitness {
                key,
                version,
                place,
                role: DepRole::InnerRead,
                required_live: false,
            });
        }
        for (key, version, place) in ctx_outer {
            raw_deps.push(SourceWitness {
                key,
                version,
                place,
                role: DepRole::OuterRead,
                required_live: false,
            });
        }
        if mask.has_local_non_transient_put {
            for op in local_ops {
                if let Op::Put { key, row } = op
                    && !sources::is_transient_lifecycle_table(&key.table)
                    && !lost.affects(key)
                {
                    raw_deps.push(SourceWitness {
                        key: key.clone(),
                        version: row.version(),
                        place: row.place,
                        role: DepRole::Changed,
                        required_live: false,
                    });
                }
            }
        }
        if raw_deps.is_empty() {
            Vec::new()
        } else {
            let normalized = sources::normalize_witnesses(raw_deps);
            let needs_check = !lost.is_empty()
                || normalized.iter().any(|dep| {
                    dep.required_live || !matches!(dep.role, DepRole::Served | DepRole::Changed)
                });
            if needs_check {
                let after = after_opt.get_or_insert_with(|| sources::CommitView::new(before, ops));
                normalized
                    .into_iter()
                    .filter(|dep| {
                        if lost.affects(&dep.key) {
                            return false;
                        }
                        if lost.is_empty()
                            && !dep.required_live
                            && matches!(dep.role, DepRole::Served | DepRole::Changed)
                        {
                            return true;
                        }
                        sources::witness_stands(after, dep)
                    })
                    .collect()
            } else {
                normalized
            }
        }
    };

    let request_digest = ctx_request
        .or_else(|| join_out.inherited_call.as_ref().map(|c| c.request_digest))
        .unwrap_or_else(|| fallback_request_digest(receipt));

    let call_kind = call_kind_of(header, has_ctx, ctx_is_read, ctx_is_wait, outcome);
    let waits = outcome == CallOutcome::Held || call_kind == CallKind::Wait;
    let result_digest = compute_result_digest(
        receipt,
        outcome,
        ctx_output,
        join_out.result_digest_override,
    );
    let failure_digest = compute_failure_digest(receipt, outcome, join_out.failure_digest_override);
    let spent = join_out.settlement.as_ref().and_then(|s| s.settled_spend);

    let call_measure = CallMeasure {
        verb: receipt.verb.clone(),
        request_digest,
        input_digest: join_out.action_digest_override,
        result_digest,
        outcome,
        word: receipt.word.clone(),
        failure_digest,
        call_kind,
        is_read: ctx_is_read,
        waits,
        spent,
        held_id: ctx_held.or_else(|| join_out.inherited_call.as_ref().and_then(|c| c.held_id)),
        ask_id: ctx_ask.or_else(|| join_out.inherited_call.as_ref().and_then(|c| c.ask_id)),
    };

    let agent = join_out
        .resolved_agent
        .or(ctx_agent)
        .unwrap_or(receipt.actor.id);

    let proof = ProofBinding {
        actor: receipt.actor,
        for_whom: receipt.for_whom,
        agent,
        machine: receipt.machine,
        proved: header.proved.map(ProvedHow::from),
        under: receipt.under.clone(),
        producer: ctx_producer,
        outer: receipt.outer,
        signed,
    };

    let (dependencies, overflow) =
        bound_served_witnesses(dependencies, before, after_opt.as_ref(), receipt.at);
    let measure = RunMeasure {
        receipt: receipt.id,
        at: receipt.at,
        call: receipt.call,
        verb: receipt.verb.clone(),
        place: receipt.place,
        end: receipt.end,
        word: receipt.word.clone(),
        proof,
        try_binding: join_out.try_binding,
        settlement: join_out.settlement,
        call_measure: Some(call_measure),
        transitions: join_out.transitions,
        producer_facts: join_out.producer_facts,
        opening_denial: join_out.opening_denial,
        supporting_receipts: join_out.supporting_receipts.into_iter().collect(),
        dependencies,
    };

    let stored = StoredRunMeasure { measure, overflow };
    if let Some(body) = encode_stored_measure(&stored) {
        out_ops.push(Op::Put {
            key: measure_key(&receipt.id),
            row: Row::new(KIND_RUN_MEASURE, receipt.place, *stamp, body),
        });
        if stored.measure.dependencies.iter().any(|d| d.required_live) {
            out_ops.extend(sources::measure_dep_ops(
                sources::DepTarget::Measure(receipt.id),
                &stored.measure.dependencies,
                receipt.place,
                stamp,
            ));
        }
    }

    out_ops.extend(book_ops);
    out_ops
}

// ============================================================================
// N4=B Group Commit Telemetry & Visible Proof Status (P19)
// ============================================================================

/// Why a single-writer group-commit batch flushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlushReason {
    /// Elapsed `gate.data.commit_window_ms` window.
    WindowElapsed,
    /// Writer fence / tenure boundary advanced.
    WriterFence,
    /// Policy Setting (`gate.receipt.*` / `gate.data.commit_window_ms`) or signing key changed.
    PolicyOrKeyChange,
    /// Dependent read barrier required committed visibility.
    ReadBarrier,
    /// Orderly close of the host/gate.
    OrderlyClose,
    /// Mandatory `CL-4=A` flush & archival SLH-DSA barrier before publish, push, or release.
    PublishPushReleaseBarrier,
    /// Configurable resource pressure threshold (entry count or queued byte budget) reached.
    ResourcePressure,
    /// Direct/immediate path (`gate.data.commit_window_ms == 0` or write outside group policy).
    ImmediateDirect,
    /// Explicit operator/caller flush request.
    ExplicitFlush,
}

impl FlushReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WindowElapsed => "window_elapsed",
            Self::WriterFence => "writer_fence",
            Self::PolicyOrKeyChange => "policy_or_key_change",
            Self::ReadBarrier => "read_barrier",
            Self::OrderlyClose => "orderly_close",
            Self::PublishPushReleaseBarrier => "publish_push_release_barrier",
            Self::ResourcePressure => "resource_pressure",
            Self::ImmediateDirect => "immediate_direct",
            Self::ExplicitFlush => "explicit_flush",
        }
    }
}

/// Truthful visible proof status for a committed receipt/slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProofStatus {
    /// Direct v1 receipt signed immediately (Ed25519 + ML-DSA-87).
    DirectV1Signed { suite: core_secret::DualSuite },
    /// Group-commit v2 batch committed under `FastPq` (Ed25519 + ML-DSA-87 hot), awaiting
    /// off-path `SLH-DSA-SHA2-256s` archival signature before publish/push/release.
    GroupBatchV2HotPendingArchival {
        batch_seq: u64,
        leaf_index: u32,
        tree_size: u32,
        suite: core_secret::DualSuite,
        policy_revision: u64,
    },
    /// Group-commit v2 batch sealed on hot path AND off-path archival `SLH-DSA-SHA2-256s`.
    GroupBatchV2ArchivalSealed {
        batch_seq: u64,
        leaf_index: u32,
        tree_size: u32,
        hot_suite: core_secret::DualSuite,
        archival_suite: core_secret::DualSuite,
        policy_revision: u64,
    },
    /// Group-commit v2 batch signed directly under `Ed25519 + SLH-DSA-SHA2-256s`.
    GroupBatchV2DualSlhDsa {
        batch_seq: u64,
        leaf_index: u32,
        tree_size: u32,
        policy_revision: u64,
    },
    /// Explicitly opted out via authorized `gate.receipt.opt_out = true` (never fabricated as verified).
    IntentionallyUnreceiptedOptOut,
    /// Direct commit with no signing key kept on this machine.
    DirectUnsigned,
    /// Proof evidence was compacted away under `explicit_unavailable` retention (never faked).
    ExplicitlyUnavailable { compacted_before_seq: u64 },
}

impl ProofStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DirectV1Signed { .. } => "direct_v1_signed",
            Self::GroupBatchV2HotPendingArchival { .. } => "group_v2_hot_pending_archival",
            Self::GroupBatchV2ArchivalSealed { .. } => "group_v2_archival_sealed",
            Self::GroupBatchV2DualSlhDsa { .. } => "group_v2_dual_slh_dsa",
            Self::IntentionallyUnreceiptedOptOut => "intentionally_unreceipted_opt_out",
            Self::DirectUnsigned => "direct_unsigned",
            Self::ExplicitlyUnavailable { .. } => "explicitly_unavailable",
        }
    }

    pub const fn is_verified_dual(self) -> bool {
        matches!(
            self,
            Self::DirectV1Signed { .. }
                | Self::GroupBatchV2HotPendingArchival { .. }
                | Self::GroupBatchV2ArchivalSealed { .. }
                | Self::GroupBatchV2DualSlhDsa { .. }
        )
    }

    pub const fn is_archival_complete(self) -> bool {
        matches!(
            self,
            Self::GroupBatchV2ArchivalSealed { .. } | Self::GroupBatchV2DualSlhDsa { .. }
        )
    }
}

/// Companion visible status binding attaching group-commit proof state to [`ProofBinding`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofBindingStatus {
    pub binding: ProofBinding,
    pub status: ProofStatus,
    pub flush_reason: Option<FlushReason>,
}

impl ProofBinding {
    /// Attaches truthful visible N4=B proof status and flush reason to this `ProofBinding`.
    pub fn with_proof_status(
        self,
        status: ProofStatus,
        flush_reason: Option<FlushReason>,
    ) -> ProofBindingStatus {
        ProofBindingStatus {
            binding: self,
            status,
            flush_reason,
        }
    }
}

/// Telemetry recorded for a single committed group-commit batch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCommitBatchMetrics {
    pub batch_seq: u64,
    pub flush_reason: FlushReason,
    pub entry_count: u32,
    pub rejected_count: u32,
    pub queue_delays_ms: Vec<u64>,
    pub actual_commit_window_ms: u64,
    pub total_bytes: u64,
    pub proof_bytes: u64,
    pub signature_count: u32,
    pub archival_signature_count: u32,
    pub suite: Option<core_secret::DualSuite>,
    pub policy_revision: u64,
    pub proof_status: ProofStatus,
}

/// Deterministic comparison metrics across writes (for comparing group commit vs direct receipts).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupCommitComparisonSummary {
    pub write_count: u64,
    pub signer_count: u64,
    pub archival_signer_count: u64,
    pub total_bytes: u64,
    pub bytes_per_write: f64,
    pub p50_queue_delay_ms: u64,
    pub p95_queue_delay_ms: u64,
}

/// Nearest-rank deterministic percentile over `samples` (`pct` in `1..=100`).
pub fn percentile_ms(samples: &[u64], pct: usize) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let clamped = pct.clamp(1, 100);
    let rank = (sorted.len() * clamped).div_ceil(100);
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

/// Running N4=B group-commit and ephemeral-presence telemetry held by the single writer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCommitTelemetry {
    pub batches: Vec<GroupCommitBatchMetrics>,
    pub direct_commits: u64,
    pub direct_signatures: u64,
    pub direct_bytes: u64,
    pub direct_queue_delays_ms: Vec<u64>,
    pub group_commits: u64,
    pub group_entries: u64,
    pub group_signatures: u64,
    pub archival_signatures: u64,
    pub group_bytes: u64,
    pub pending_archival_batches: usize,
    pub queued_entries: usize,
    pub queued_bytes: u64,
    pub ephemeral_presence_events: u64,
    pub last_flush_reason: Option<FlushReason>,
    pub last_proof_status: Option<ProofStatus>,
}

impl GroupCommitTelemetry {
    pub fn record_group_batch(&mut self, metrics: GroupCommitBatchMetrics) {
        self.group_commits += 1;
        self.group_entries += u64::from(metrics.entry_count);
        self.group_signatures += u64::from(metrics.signature_count);
        self.archival_signatures += u64::from(metrics.archival_signature_count);
        self.group_bytes += metrics.total_bytes;
        self.last_flush_reason = Some(metrics.flush_reason);
        self.last_proof_status = Some(metrics.proof_status);
        self.batches.push(metrics);
    }

    pub fn record_archival_sealed(&mut self, batch_seq: u64, archival_bytes: u64) {
        self.archival_signatures += 1;
        self.group_bytes += archival_bytes;
        if let Some(batch) = self.batches.iter_mut().find(|b| b.batch_seq == batch_seq) {
            batch.archival_signature_count += 1;
            batch.proof_bytes += archival_bytes;
            batch.total_bytes += archival_bytes;
            if let ProofStatus::GroupBatchV2HotPendingArchival {
                batch_seq,
                leaf_index,
                tree_size,
                suite,
                policy_revision,
            } = batch.proof_status
            {
                let sealed = ProofStatus::GroupBatchV2ArchivalSealed {
                    batch_seq,
                    leaf_index,
                    tree_size,
                    hot_suite: suite,
                    archival_suite: core_secret::DualSuite::Ed25519SlhDsa,
                    policy_revision,
                };
                batch.proof_status = sealed;
                self.last_proof_status = Some(sealed);
            }
        }
    }

    pub fn record_direct_commit(
        &mut self,
        bytes: u64,
        signed: bool,
        proof_status: ProofStatus,
        queue_delay_ms: u64,
    ) {
        self.direct_commits += 1;
        if signed {
            self.direct_signatures += 1;
        }
        self.direct_bytes += bytes;
        self.direct_queue_delays_ms.push(queue_delay_ms);
        self.last_flush_reason = Some(FlushReason::ImmediateDirect);
        self.last_proof_status = Some(proof_status);
    }

    pub fn all_group_delays(&self) -> Vec<u64> {
        self.batches
            .iter()
            .flat_map(|b| b.queue_delays_ms.iter().copied())
            .collect()
    }

    /// Deterministic comparison summary for group-committed writes.
    pub fn group_summary(&self) -> GroupCommitComparisonSummary {
        let delays = self.all_group_delays();
        let bytes_per_write = if self.group_entries == 0 {
            0.0
        } else {
            self.group_bytes as f64 / self.group_entries as f64
        };
        GroupCommitComparisonSummary {
            write_count: self.group_entries,
            signer_count: self.group_signatures,
            archival_signer_count: self.archival_signatures,
            total_bytes: self.group_bytes,
            bytes_per_write,
            p50_queue_delay_ms: percentile_ms(&delays, 50),
            p95_queue_delay_ms: percentile_ms(&delays, 95),
        }
    }

    /// Deterministic comparison summary for direct/immediate writes.
    pub fn direct_summary(&self) -> GroupCommitComparisonSummary {
        let bytes_per_write = if self.direct_commits == 0 {
            0.0
        } else {
            self.direct_bytes as f64 / self.direct_commits as f64
        };
        GroupCommitComparisonSummary {
            write_count: self.direct_commits,
            signer_count: self.direct_signatures,
            archival_signer_count: 0,
            total_bytes: self.direct_bytes,
            bytes_per_write,
            p50_queue_delay_ms: percentile_ms(&self.direct_queue_delays_ms, 50),
            p95_queue_delay_ms: percentile_ms(&self.direct_queue_delays_ms, 95),
        }
    }
}
