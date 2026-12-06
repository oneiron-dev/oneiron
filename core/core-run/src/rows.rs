//! The rows of the Run, their keys, and the helpers that read and draft them.
//!
//! Keys. Every table but the journal, the wait index and the two per-try lists is keyed by the
//! stored id (33 bytes) of its work, try or agent. `run.journal`: the try's stored id, then the
//! entry's number as 4 bytes big-endian, so a try's journal is one prefix in order.
//!
//! Every row of the Run is written in the stored form (`core_rows::form`: one version byte, then
//! the fields by name), by [`in_form`], and read back by the seam's `Row::read_in_form`: a field added later leaves
//! the older bytes readable.

use crate::signed::SignedEnd;
use crate::unknown::AfterUnknown;
use crate::wait::WaitFor;
use crate::{
    KIND_DONE_WITH_A_HOLD, TABLE_DONE_WITH_A_HOLD,
    ExecutorState, KIND_OPEN_TRY, KIND_READY, KIND_TRY, KIND_WORK, SpawnParent, TABLE_JOURNAL, TABLE_OPEN_TRY, TABLE_READY,
    TABLE_TRY, TABLE_WORK, TryId, TryState, WorkId, words,
};
use core_base::fingerprint::Id;
use core_line::HoldId;
use core_machine::MachineId;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_rows::time::Measured;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A kind of work, as its declaration says (step 3 1.14, "May be taken again": declared by a pack
/// on a kind of work, held in the catalogue). The work's row keeps a copy, so that every machine
/// judges a take-over from the row alone, a machine without the pack's body too.
// CHOICE[C75]: a pack declares on a kind of work whether it may be taken again; here the declaration is copied into the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkKind {
    pub name: Name,
    /// "May be taken again": a next try needs no person (RN-5).
    pub may_be_taken_again: bool,
    pub tried_again: TriedAgain,
}

/// Which failures of a kind that may be taken again are tried again without a person, and by whom.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriedAgain {
    /// The causes the core tries again by itself ("that list is part of what the kind declares",
    /// the row "next try").
    On(BTreeSet<Name>),
    /// The work of one occurrence of a due row: every failure and every lapse is tried again by
    /// the Schedule's back-off, never by the Run at once (schedule-10, `due.rs`).
    // TRIAL[run-7]: a job's declaration has no list of causes; its back-off is its declared retry, so any failure of a job that may be taken again is retried by the Schedule.
    ByTheSchedule,
}

impl WorkKind {
    /// A kind that is never taken again without a person: the page's default, "Effect-tasks keep
    /// manual takeover" (ARCH-0068 `#rc2-lease-lifecycle`).
    pub fn new(name: Name) -> WorkKind {
        WorkKind { name, may_be_taken_again: false, tried_again: TriedAgain::On(BTreeSet::new()) }
    }
    pub fn may_be_taken_again(mut self) -> WorkKind {
        self.may_be_taken_again = true;
        self
    }
    pub fn tried_again_on(mut self, cause: Name) -> WorkKind {
        if let TriedAgain::On(causes) = &mut self.tried_again {
            causes.insert(cause);
        }
        self
    }
    /// True when a failure with `cause` leaves the work open for a next try without a person.
    pub fn tries_again(&self, cause: &Name) -> bool {
        self.may_be_taken_again
            && match &self.tried_again {
                TriedAgain::On(causes) => causes.contains(cause),
                TriedAgain::ByTheSchedule => true,
            }
    }
    pub(crate) fn by_the_schedule(&self) -> bool {
        self.tried_again == TriedAgain::ByTheSchedule
    }
}

/// The act and the Grant a piece of work started under (seam 6, #10429). Plain ids: the Grant is
/// judged at the Gate. Every try of the work uses them again and never swaps them (RN-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartedUnder {
    pub act: Id,
    pub grant: Option<Id>,
}

/// What `enqueue` is handed for a piece of work that is new.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWork {
    pub work: WorkId,
    pub kind: WorkKind,
    /// The place the Store keeps the work's rows at. Where a firing is judged is the due row's
    /// location, which the Gate reads; Run judges nothing by this place.
    pub place: Place,
    /// Money may leave for it: every claim and start needs a hold that is held (step 2, seam 1).
    pub paid: bool,
    /// The machines named for it (DESIGN.md part 5: "an agent acts on a machine only when that
    /// machine is named for it"). The machine that makes the first try is one of them.
    pub named: BTreeSet<MachineId>,
    /// For a child that a try started: its root. A child has no executor of its own.
    pub root: Option<WorkId>,
    pub started_under: StartedUnder,
    pub parent: Option<SpawnParent>,
}

/// The executor named on a work's row: one machine, its lease end, the fence number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Executor {
    pub machine: MachineId,
    /// Goes up by one each time the executor changes (step 3, "fence number").
    pub fence: u64,
    /// A moment on the recording clock of the machine that wrote it.
    pub lease_end: Moment,
}

impl Executor {
    /// True while the lease end is ahead of `now`, a moment on the clock of the machine asking.
    pub fn lease_live(&self, now: Moment) -> bool {
        self.lease_end > now
    }
}

/// How a piece of work stands once nothing more is tried by itself. Ordered so that a merge of
/// two copies keeps the stronger one: a result that landed stays; a cancel outranks a write-off
/// and a failure, so that no try follows it on any copy (RN-14).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WorkOutcome {
    /// A failure the core does not try again: a person asks again.
    Failed { cause: Name },
    WrittenOff,
    Cancelled,
    Done,
}

/// How a try ended by itself, as its receipt says (RN-6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndHow {
    Done,
    /// Failed, with the cause as a declared word of the kind.
    Failed { cause: Name },
}

/// How a closed try was closed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClosedAs {
    GivenBack,
    /// It ended by itself, or a late receipt or a check said how it ended.
    Ended(EndHow),
    /// Its lease ran out; it may write nothing more (CHOICE C51).
    Lapsed,
    /// The Grant it started under was taken back; its result does not land.
    Revoked,
    Cancelled,
    /// The executor of its work changed; it lost to a higher fence number (RN-12).
    StoodDown,
}

/// The status of the latest try, as the work's row carries it to every machine (RN-11: "sync
/// the status, stamp who's-doing-what on everything").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryStatus {
    pub id: TryId,
    pub number: u32,
    pub fence: u64,
    pub machine: MachineId,
    pub state: TryState,
    pub closed_as: Option<ClosedAs>,
}

/// The row of one piece of work. It travels (RN-11).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkRow {
    pub(crate) work: WorkId,
    pub(crate) kind: WorkKind,
    pub(crate) paid: bool,
    pub(crate) named: BTreeSet<MachineId>,
    pub(crate) root: Option<WorkId>,
    pub(crate) started_under: StartedUnder,
    pub(crate) parent: Option<SpawnParent>,
    /// `None` for a child: it runs under its root's.
    pub(crate) executor: Option<Executor>,
    /// How many tries were made, by any machine, as this copy knows.
    pub(crate) tries: u32,
    /// The try that is not closed, if any (RN-2). An unconfirmed try is open (RN-4).
    pub(crate) open_try: Option<TryId>,
    pub(crate) latest: Option<TryStatus>,
    pub(crate) outcome: Option<WorkOutcome>,
    /// What a next executor needs: the wait the try that gave the work up was parked on.
    pub(crate) handed_on: Option<WaitFor>,
    /// The signed end of the latest try, so that another machine's Gate finds the act that
    /// carries it (RN-6; second pass, `signed.rs`).
    pub(crate) signed_end: Option<SignedEnd>,
}

impl WorkRow {
    pub fn work(&self) -> WorkId {
        self.work
    }
    pub fn kind(&self) -> &WorkKind {
        &self.kind
    }
    pub fn paid(&self) -> bool {
        self.paid
    }
    pub fn named(&self) -> &BTreeSet<MachineId> {
        &self.named
    }
    pub fn root(&self) -> Option<WorkId> {
        self.root
    }
    pub fn started_under(&self) -> StartedUnder {
        self.started_under
    }
    pub fn parent(&self) -> Option<SpawnParent> {
        self.parent
    }
    pub fn executor(&self) -> Option<Executor> {
        self.executor
    }
    pub fn tries(&self) -> u32 {
        self.tries
    }
    pub fn open_try(&self) -> Option<TryId> {
        self.open_try
    }
    pub fn latest(&self) -> Option<&TryStatus> {
        self.latest.as_ref()
    }
    pub fn outcome(&self) -> Option<&WorkOutcome> {
        self.outcome.as_ref()
    }
    pub fn handed_on(&self) -> Option<&WaitFor> {
        self.handed_on.as_ref()
    }
    pub fn signed_end(&self) -> Option<SignedEnd> {
        self.signed_end
    }
    pub(crate) fn is_cancelled(&self) -> bool {
        self.outcome == Some(WorkOutcome::Cancelled)
    }
    /// The outcome after a try ended `how`: none while the core may still try again by itself.
    pub(crate) fn outcome_after(&self, how: &EndHow) -> Option<WorkOutcome> {
        let new = match how {
            EndHow::Done => Some(WorkOutcome::Done),
            EndHow::Failed { cause } if self.kind.tries_again(cause) => None,
            EndHow::Failed { cause } => Some(WorkOutcome::Failed { cause: cause.clone() }),
        };
        // A cancel that came first stays (RN-14); a stronger outcome is never weakened.
        match (&self.outcome, new) {
            (Some(old), Some(new)) => Some(old.clone().max(new)),
            (old, new) => new.or_else(|| old.clone()),
        }
    }
}

/// Who holds a try: a worker of the executor's machine and the boot of its process, or a person
/// (a claim with no lease, step 3 1.14).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    pub machine: MachineId,
    /// The worker, or the person who does the work.
    pub worker: Id,
    /// The process that holds it: a try held by an earlier boot is found after a restart (RN-9).
    // TRIAL[run-10]: RN-9's "the same boot" needs a boot id the design does not name; the Gate hands one in at `open`.
    pub boot: Id,
    pub person: bool,
}

impl Holder {
    pub fn worker(machine: MachineId, worker: Id, boot: Id) -> Holder {
        Holder { machine, worker, boot, person: false }
    }
    pub fn person(machine: MachineId, person: Id, boot: Id) -> Holder {
        Holder { machine, worker: person, boot, person: true }
    }
}

/// The run's record (step 2, seam 6; the pack contract's R7): the act and the Grant it started
/// under, its proved parent, the hold it carries on a line. The renewals of its claim are its
/// journal ([`renewals`](crate::renewals)); what its view served is a list of its own
/// ([`served`](crate::served)), so that neither is written again at every move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    pub act: Id,
    pub grant: Option<Id>,
    pub parent: Option<SpawnParent>,
    pub hold: Option<HoldId>,
}

/// One try, on the executor's machine. It never travels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryRow {
    pub(crate) id: TryId,
    pub(crate) work: WorkId,
    pub(crate) number: u32,
    pub(crate) fence: u64,
    pub(crate) machine: MachineId,
    /// The storage id of the copy that made it: a try made on another copy came with an image (RP-12).
    pub(crate) made_on: Id,
    pub(crate) state: TryState,
    pub(crate) holder: Option<Holder>,
    /// The claim's lease end, on this machine's clock. `None` for a person's claim and while parked.
    pub(crate) lease_end: Option<Moment>,
    /// Entries of its journal: "started" is entry 0, renewals follow.
    pub(crate) journal_entries: u32,
    pub(crate) started: bool,
    pub(crate) closed_as: Option<ClosedAs>,
    /// A cancel reached it while it was unconfirmed: no try follows it (RN-14).
    pub(crate) cancelled: bool,
    pub(crate) written_off_by: Option<Id>,
    /// The try it goes on from (RN-7; "try n+1, which names the receipt it goes on from").
    pub(crate) goes_on_from: Option<TryId>,
    pub(crate) record: RunRecord,
    /// What a try made after an unknown outcome rests on (second pass, `unknown.rs`).
    pub(crate) again: Option<AfterUnknown>,
    /// The id of the signed act or receipt that carries its end (RN-6).
    pub(crate) end_act: Option<Id>,
    /// How long the try took and how long it waited for its start, as the Gate measured them and
    /// handed them in at the close ([`close_timed`](crate::close_timed)). `None`: nothing was
    /// handed in. Never worked out from two moments of this row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) took: Option<Measured>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) waited: Option<Measured>,
    /// The moment before which no next try is made, as the Gate named it when this try of a pack's work ended
    /// refused for good: an ask again of the work keeps it ([`enqueue_pack_work`](crate::enqueue_pack_work)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) next_not_before: Option<Moment>,
    /// What made the words of this try's acts so far (need N4), as the Gate handed it in with the step that named
    /// it ([`keep_made_with`](crate::keep_made_with)): the model that last answered a step, the model that answer
    /// itself named when it was another one, and the kit last handed on. Each is `None` until a step names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) answered_by_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) model_the_answer_named: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) handed_kit: Option<Id>,
}

impl TryRow {
    pub fn id(&self) -> TryId {
        self.id
    }
    pub fn work(&self) -> WorkId {
        self.work
    }
    pub fn number(&self) -> u32 {
        self.number
    }
    pub fn fence(&self) -> u64 {
        self.fence
    }
    pub fn machine(&self) -> MachineId {
        self.machine
    }
    pub fn state(&self) -> TryState {
        self.state
    }
    pub fn holder(&self) -> Option<Holder> {
        self.holder
    }
    pub fn lease_end(&self) -> Option<Moment> {
        self.lease_end
    }
    pub fn started(&self) -> bool {
        self.started
    }
    pub fn closed_as(&self) -> Option<&ClosedAs> {
        self.closed_as.as_ref()
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled
    }
    pub fn goes_on_from(&self) -> Option<TryId> {
        self.goes_on_from
    }
    pub fn record(&self) -> RunRecord {
        self.record
    }
    pub fn again(&self) -> Option<AfterUnknown> {
        self.again
    }
    pub fn end_act(&self) -> Option<Id> {
        self.end_act
    }
    pub fn took(&self) -> Option<Measured> {
        self.took
    }
    pub fn waited(&self) -> Option<Measured> {
        self.waited
    }
    /// What made the words of this try's acts so far (need N4): the model that last answered a step, with the kit
    /// last handed on. `None` until a model answered: a kit alone made no words.
    pub fn made_with(&self) -> Option<core_rows::act::MadeWith> {
        Some(core_rows::act::MadeWith { model: self.answered_by_model.clone()?, answered: self.model_the_answer_named.clone(), kit: self.handed_kit })
    }
    /// The kit last handed on to a step of this try (need N4), also before any model answered.
    pub fn handed_kit(&self) -> Option<Id> {
        self.handed_kit
    }
    /// The try whose row says what made the words of this try's acts so far (need N4): this one once a step of it
    /// named a model or a kit; until then the try of the same work it goes on from, and so on back. A next try runs
    /// its acts again, and an act that landed in an earlier try gives its kept answer and names nothing anew
    /// (GA-3): the words are still those of the model the earlier try named.
    pub(crate) fn named_so_far(&self, view: &dyn View) -> TryRow {
        let mut at = self.clone();
        while at.answered_by_model.is_none() && at.handed_kit.is_none() {
            match at.goes_on_from.and_then(|earlier| read_try(view, earlier)).filter(|earlier| earlier.work == at.work && earlier.number < at.number) {
                Some(earlier) => at = earlier,
                None => break,
            }
        }
        at
    }
    /// The fields a holder's move names (RN-3).
    pub fn reference(&self) -> TryRef {
        TryRef { try_id: self.id, fence: self.fence }
    }
    pub(crate) fn status(&self) -> TryStatus {
        TryStatus {
            id: self.id,
            number: self.number,
            fence: self.fence,
            machine: self.machine,
            state: self.state,
            closed_as: self.closed_as.clone(),
        }
    }
}

/// What a holder's move names: its try and the fence number it was made under (RN-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryRef {
    pub try_id: TryId,
    pub fence: u64,
}

/// One entry of a try's journal. It stays on the machine that runs the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JournalEntry {
    /// Written before the work exists, in a commit of its own (RN-1, RN-9).
    Started { at: Moment, machine: MachineId, boot: Id },
    /// A renewal, judged at the moment it is journalled (#10501).
    Renewed { at: Moment, lease_end: Moment },
}

// ---------------------------------------------------------------------------------------------
// Keys
// ---------------------------------------------------------------------------------------------

/// The name of a try: its work, the fence number it was made under with its machine, and its
/// own number (step 3 1.14, "One try").
pub fn try_id_of(work: WorkId, fence: u64, machine: MachineId, number: u32) -> TryId {
    TryId::of(&[&work.0.to_stored(), &fence.to_be_bytes(), &machine.0.to_stored(), &number.to_be_bytes()])
}

pub fn work_key(work: WorkId) -> RowKey {
    RowKey::by_id(TABLE_WORK, work.0)
}
pub fn try_key(try_id: TryId) -> RowKey {
    RowKey::by_id(TABLE_TRY, try_id.0)
}
pub(crate) fn ready_key(try_id: TryId) -> RowKey {
    RowKey::by_id(TABLE_READY, try_id.0)
}
pub(crate) fn open_key(try_id: TryId) -> RowKey {
    RowKey::by_id(TABLE_OPEN_TRY, try_id.0)
}
pub(crate) fn done_with_a_hold_key(try_id: TryId) -> RowKey {
    RowKey::by_id(TABLE_DONE_WITH_A_HOLD, try_id.0)
}
pub(crate) fn journal_key(try_id: TryId, entry: u32) -> RowKey {
    let mut key = try_id.0.to_stored().to_vec();
    key.extend_from_slice(&entry.to_be_bytes());
    RowKey::new(TABLE_JOURNAL, key)
}

// ---------------------------------------------------------------------------------------------
// Reading and drafting
// ---------------------------------------------------------------------------------------------

/// A row of the Run as a draft in the stored form. Run's rows are ids, numbers, names and lists of
/// them, with no map, so each has canonical bytes; a value that has none is refused
/// (`run.no_stored_form`) and its move writes nothing.
// CHOICE[T16]: every row of the Run is one version byte and the fields by name; no row of the Run is positional.
pub(crate) fn in_form<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Result<Draft, Refusal> {
    // The encoder's own text can quote the value; the refusal names the kind of row only.
    Draft::in_form(key, kind.clone(), place, value)
        .map_err(|_| Refusal::new(words::NO_STORED_FORM, format!("a row of the kind {kind} has no stored form")))
}

/// The stored bytes of a work's row, for the Gate's `receive`: it writes the row that
/// [`settle`](crate::settle) gives in the place of Replica's merge, and compares it with the two
/// copies byte for byte. One value has one run of bytes, so equal rows are equal bytes.
pub fn work_body(row: &WorkRow) -> Vec<u8> {
    core_rows::form::encode(row).expect("a row of the Run has canonical bytes")
}

pub fn read_work(view: &dyn View, work: WorkId) -> Option<WorkRow> {
    view.get(&work_key(work))?.read_in_form().ok()
}
pub fn read_try(view: &dyn View, try_id: TryId) -> Option<TryRow> {
    view.get(&try_key(try_id))?.read_in_form().ok()
}
/// The try of `work` that is open on this machine, when the work is here and has one.
pub fn open_try_of(view: &dyn View, work: WorkId) -> Option<TryRow> {
    read_try(view, read_work(view, work)?.open_try()?)
}
/// What made the words of the acts of the try `tr` so far (need N4), and the kit last handed on: what its own steps
/// named, or, while they named nothing, what the try it goes on from kept (a second try after a crash or a failure
/// is given the kept answers of the first and asks no model again). It reads nothing of another work.
pub fn made_with_so_far(view: &dyn View, tr: &TryRow) -> (Option<core_rows::act::MadeWith>, Option<Id>) {
    let named = tr.named_so_far(view);
    (named.made_with(), named.handed_kit)
}

/// A row as read, with the value it holds: its version goes into the batch's expectation.
#[derive(Clone, Debug)]
pub(crate) struct Stored<T> {
    pub key: RowKey,
    pub row: Row,
    pub value: T,
}

impl<T> Stored<T> {
    pub fn place(&self) -> Place {
        self.row.place
    }
    /// The batch expects this row to be exactly as read.
    pub fn expect_unchanged(&self, batch: Batch) -> Batch {
        batch.expect(self.key.clone(), Expected::Version(self.row.version()))
    }
}

/// The refusal for a stored row of the Run that does not read: which kind of row, and which way
/// it did not read. Never the decoder's own text, which can quote what the row holds (a refusal
/// reaches a report, and a report carries no content of a row).
pub(crate) fn unreadable(what: &str, why: &core_rows::form::FormError) -> Refusal {
    use core_rows::form::FormError::*;
    let how = match why {
        Empty => "it holds no bytes",
        OtherVersion(_) => "its form's version is not read by this build",
        Unreadable(_) => "its bytes do not read as this kind of row",
        NotCanonical => "its bytes are not the canonical form",
        NoCanonicalBytes(_) => "its value has no canonical bytes",
    };
    Refusal::new(words::UNREADABLE_ROW, format!("the stored {what} could not be read: {how}"))
}

pub(crate) fn load_work(view: &dyn View, work: WorkId) -> Result<Stored<WorkRow>, Refusal> {
    let key = work_key(work);
    let row = view.get(&key).ok_or_else(|| Refusal::new(words::NO_SUCH_WORK, format!("no work {work}")))?;
    let value = row.read_in_form().map_err(|e| unreadable("work row", &e))?;
    Ok(Stored { key, row, value })
}

pub(crate) fn load_try(view: &dyn View, try_id: TryId) -> Result<Stored<TryRow>, Refusal> {
    let key = try_key(try_id);
    let row = view.get(&key).ok_or_else(|| Refusal::new(words::NO_SUCH_TRY, format!("no try {try_id} on this machine")))?;
    let value = row.read_in_form().map_err(|e| unreadable("try", &e))?;
    Ok(Stored { key, row, value })
}

pub(crate) fn work_draft(place: Place, row: &WorkRow) -> Result<Draft, Refusal> {
    in_form(work_key(row.work), KIND_WORK, place, row)
}
pub(crate) fn try_draft(place: Place, row: &TryRow) -> Result<Draft, Refusal> {
    in_form(try_key(row.id), KIND_TRY, place, row)
}
pub(crate) fn ready_draft(place: Place, try_id: TryId) -> Result<Draft, Refusal> {
    in_form(ready_key(try_id), KIND_READY, place, &try_id)
}
/// The entry of a try in the index of the tries that are not closed: written with the try, removed
/// in the commit that closes it.
pub(crate) fn open_draft(place: Place, try_id: TryId) -> Result<Draft, Refusal> {
    in_form(open_key(try_id), KIND_OPEN_TRY, place, &try_id)
}
/// The entry of a try in the index of the tries that ended done and carry a hold: written in the
/// commit of that end, removed by [`hold_settled`](crate::hold_settled).
pub(crate) fn done_with_a_hold_draft(place: Place, try_id: TryId) -> Result<Draft, Refusal> {
    in_form(done_with_a_hold_key(try_id), KIND_DONE_WITH_A_HOLD, place, &try_id)
}

/// A try, its work, and the root whose executor it runs under when it is a child: everything a
/// try's move judges, read from one view.
#[derive(Clone, Debug)]
pub(crate) struct Loaded {
    pub work: Stored<WorkRow>,
    pub root: Option<Stored<WorkRow>>,
    pub tr: Stored<TryRow>,
}

impl Loaded {
    pub fn read(view: &dyn View, try_id: TryId) -> Result<Loaded, Refusal> {
        let tr = load_try(view, try_id)?;
        let work = load_work(view, tr.value.work)?;
        let root = load_root(view, &work.value)?;
        Ok(Loaded { work, root, tr })
    }

    /// The batch expects the try, its work and its root exactly as read, so that a fence that
    /// stood when the move was judged still stands when its batch lands (RN-3).
    // TRIAL[run-8]: an Expectation is a whole row's version, so any change of the work row (a renewal, a cancel that arrived) also refuses a move built before it.
    pub fn expect_unchanged(&self, batch: Batch) -> Batch {
        let batch = self.tr.expect_unchanged(self.work.expect_unchanged(batch));
        match &self.root {
            Some(root) => root.expect_unchanged(batch),
            None => batch,
        }
    }
}

pub(crate) fn load_root(view: &dyn View, work: &WorkRow) -> Result<Option<Stored<WorkRow>>, Refusal> {
    work.root.map(|root| load_work(view, root)).transpose()
}

/// The executor a work's tries run under: a root's own; a child's root's.
pub(crate) fn governing(work: &WorkRow, root: Option<&WorkRow>) -> Option<Executor> {
    match (work.root, root) {
        (Some(_), Some(root)) => root.executor,
        (Some(_), None) => None,
        (None, _) => work.executor,
    }
}

/// The state of the first table, read from the row and the moment handed in.
pub(crate) fn state_of(executor: Option<Executor>, now: Moment) -> ExecutorState {
    match executor {
        None => ExecutorState::NoExecutor,
        Some(e) if e.lease_live(now) => ExecutorState::Held,
        Some(_) => ExecutorState::Free,
    }
}
