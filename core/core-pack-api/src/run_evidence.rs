//! Typed run-evidence boundary for pack bodies (`CoreCalls::note_run_fact`,
//! `CoreCalls::run_evidence`, and `CoreCalls::bind_run_source`).
//!
//! Every value type here is built solely from core `Id`, `Moment`, `Place`, validated `Name`,
//! `u64`, and closed enums. No free text, arbitrary byte payload, source table key, raw argument,
//! note, claim, result text, actor-supplied identity, authority list, or diagnostic body can be
//! represented across this boundary.
//!
//! All types use positional, non-self-describing `serde` derives so `postcard` encoding and
//! decoding round-trip deterministically to the same bytes.

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

/// Opaque handle to one backing source of run evidence, minted by the core and handed back
/// to [`crate::CoreCalls::bind_run_source`] so derived rows erase with their source.
/// Carries only a core [`Id`]: never a table name, raw key, or payload bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EvidenceRef {
    id: Id,
}

impl EvidenceRef {
    /// Wraps a core-minted opaque handle id.
    pub const fn new(id: Id) -> Self {
        Self { id }
    }

    /// Returns the opaque handle id.
    pub const fn id(self) -> Id {
        self.id
    }
}

/// Bounded recording-clock window and pagination cursor for [`crate::CoreCalls::run_evidence`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RunWindow {
    /// Start moment of the requested window.
    pub from: Moment,
    /// End moment of the requested window.
    pub to: Moment,
    /// Exclusive cursor `(at, receipt)` from a previous page, or `None` from the start.
    pub after: Option<(Moment, Id)>,
}

/// One page of eligible receipt-grouped run evidence and the cursor for the next page, if any.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RunPage {
    /// Eligible receipt groups in `(at, receipt)` order.
    pub items: Vec<RunItem>,
    /// Cursor `(at, receipt)` to pass as [`RunWindow::after`] for the next page, or `None`.
    pub next: Option<(Moment, Id)>,
}

/// Typed identity of an attempt associated with a receipt or producer observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AttemptRef {
    /// Unique id of the run try or task attempt.
    pub attempt: Id,
    /// Optional core Run work id when this attempt belongs to a Run work item.
    pub work: Option<Id>,
    /// Monotonic lease generation/fence (Run try) or attempt ordinal (task attempt).
    pub generation: u64,
}

/// Payload for [`ProducerFact::Task`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TaskFact {
    pub task: Id,
    pub attempt: Option<AttemptRef>,
    pub result: Option<Id>,
}

/// Payload for [`ProducerFact::Start`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StartFact {
    pub attempt: AttemptRef,
    pub task: Option<Id>,
    pub plan: Option<Id>,
}

/// Payload for [`ProducerFact::Finish`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FinishFact {
    pub attempt: AttemptRef,
    pub task: Option<Id>,
    pub result: Option<Id>,
    pub spent: Option<u64>,
}

/// Payload for [`ProducerFact::Plan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PlanFact {
    pub plan: Id,
    pub task: Option<Id>,
    pub team: Option<Id>,
    pub expected_spend: Option<u64>,
}

/// Write-side observation handed to [`crate::CoreCalls::note_run_fact`].
///
/// The core binds each observation to the current act's proved receipt, actor, place, and moment:
/// a producer never supplies an act id or actor identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ProducerFact {
    /// Task-level observation emitted by a task producer.
    Task(TaskFact),
    /// Start of a run or task attempt.
    Start(StartFact),
    /// Completion of a run or task attempt.
    Finish(FinishFact),
    /// Plan and team structure observation (expected spend and team grouping).
    Plan(PlanFact),
}

/// Verb call recorded on a receipt, represented only by declared names, digests, and counts.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CallFact {
    pub verb: Name,
    pub request_digest: Id,
    pub input_digest: Option<Id>,
    pub result_digest: Id,
    pub outcome: Name,
    pub word: Option<Name>,
    pub failure_digest: Option<Id>,
    pub call_kind: Name,
    pub spent: Option<u64>,
}

/// Lifecycle transition of a run or try.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RunTransitionFact {
    pub work_kind: Option<Name>,
    pub kind: Name,
    pub plan: Option<Id>,
    pub team: Option<Id>,
    pub redundancy: Name,
    pub spend: Option<u64>,
}

/// Denied attempt to widen authority or exercise an unheld power (no authority list or body).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WideningDeniedFact {
    pub power: Name,
    pub word: Name,
}

/// Task start paired with the as-of standing Done `(task, result)` or `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TaskStartFact {
    pub task: Id,
    pub standing_done: Option<(Id, Id)>,
}

/// One plain typed fact inside a receipt-grouped [`RunItem`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RunFact {
    /// Verb call recorded on the receipt.
    Call(CallFact),
    /// Lifecycle transition of a run or try.
    RunTransition(RunTransitionFact),
    /// Denied attempt to widen authority or exercise an unheld power.
    WideningDenied(WideningDeniedFact),
    /// Task start paired with the as-of standing Done `(task, result)` or `None`.
    TaskStart(TaskStartFact),
}

/// One group per eligible receipt returned by [`crate::CoreCalls::run_evidence`], holding ordered
/// plain typed facts, opaque [`EvidenceRef`] handles, and supporting receipt ids.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RunItem {
    /// Eligible receipt id (pairs with `at` for `(Moment, Id)` pagination).
    pub receipt: Id,
    /// Recording moment of the eligible receipt.
    pub at: Moment,
    /// Core-proved agent id for this receipt group.
    pub agent: Id,
    /// Core-proved place of the eligible receipt.
    pub place: Place,
    /// Optional task id associated with this receipt group.
    pub task: Option<Id>,
    /// Optional typed attempt associated with this receipt group.
    pub attempt: Option<AttemptRef>,
    /// Ordered plain typed facts for this receipt.
    pub facts: Vec<RunFact>,
    /// Opaque handles to backing sources for [`crate::CoreCalls::bind_run_source`].
    pub evidence_refs: Vec<EvidenceRef>,
    /// Supporting receipt ids backing this group.
    pub supporting_receipts: Vec<Id>,
}
