//! Work of a pack's own (need G4; DESIGN.md 3.15 Run, direction D4; choice C75: "a pack declares 'may be taken
//! again' on a kind of work").
//!
//! A piece of work a pack's body enqueued is work in Run like the core's own: a work's row with one executor,
//! tries behind the fence, each with its end. Beside it one row in the index of queued pack work says what the
//! entry is handed (the work's key and bytes, what the try before left) and the moment before which no next try
//! is made. The row travels with the work's row, so the machine that takes the work over finds it. It leaves the
//! index in the commit that ends the work: done, given up, or cancelled.
//!
//! Every move here is values in and a batch part out; the Gate judges who may enqueue, calls the entry and
//! writes each receipt. Run's own rules decide the next try ([`crate::next_try`]): never while a try is
//! unconfirmed, by the core only for a kind that may be taken again and a cause it declared.

use crate::executor::fence_check;
use crate::rows::{NewWork, StartedUnder, TryRef, WorkKind, in_form};
use crate::tries::{cancel, deleted_if_here, end, ended, enqueue};
use crate::{EndHow, Here, Holder, WorkId, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::form;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

/// The queued work of packs' own kinds, by the work's id. It travels with the work's row.
pub const TABLE_PACK_WORK: Name = Name::new("run.pack_work");
pub const KIND_PACK_WORK: Name = Name::new("run.pack_work");
/// The cause a try ends failed with when its entry answered "try again after": every kind that may be taken
/// again is tried again on it.
pub const CAUSE_TRY_AGAIN: Name = Name::new("run.try_again_asked");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Bytes(#[serde(with = "form::bytes")] Vec<u8>);

/// One queued piece of work of a pack's own kind, as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackWorkRow {
    pub pack: Name,
    /// The declared kind, which is the name of its entry.
    pub kind: Name,
    key: Bytes,
    bytes: Bytes,
    /// What the try before left for the next one, when its entry answered "try again after".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left: Option<Bytes>,
    /// No next try is made before this moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_before: Option<Moment>,
}

impl PackWorkRow {
    pub fn key(&self) -> &[u8] {
        &self.key.0
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes.0
    }
    pub fn left(&self) -> Option<&[u8]> {
        self.left.as_ref().map(|left| left.0.as_slice())
    }
}

/// The work of the kind `kind` of `pack` under `key`: one kind and key, one piece of work.
pub fn pack_work_id(pack: &Name, kind: &Name, key: &[u8]) -> WorkId {
    WorkId::of(&[b"run.pack_work", pack.as_str().as_bytes(), b"\0", kind.as_str().as_bytes(), b"\0", key])
}

fn queued_key(work: WorkId) -> RowKey {
    RowKey::by_id(TABLE_PACK_WORK, work.0)
}

/// What the commit of the act that enqueues hands in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPackWork<'a> {
    pub pack: &'a Name,
    pub kind: &'a Name,
    /// The kind's own declaration: whether it may be taken again, and after which refusals of its entry.
    pub may_be_taken_again: bool,
    pub tried_again_on: &'a [Name],
    pub key: &'a [u8],
    pub bytes: &'a [u8],
    /// The place of the act that enqueues: the entry runs there.
    pub place: Place,
    pub started_under: StartedUnder,
}

/// Enqueue: the work's row, its first try (ready on this machine, its executor at fence 1) and its row in the
/// index. The same kind and key enqueued again, queued or ended, gives an empty batch: one piece of work.
pub fn enqueue_pack_work(view: &dyn View, here: &Here, new: NewPackWork<'_>, lease_ms: u64) -> Result<Batch, Refusal> {
    let work = pack_work_id(new.pack, new.kind, new.key);
    let mut kind = WorkKind::new(new.kind.clone());
    if new.may_be_taken_again {
        kind = new.tried_again_on.iter().fold(kind.may_be_taken_again().tried_again_on(CAUSE_TRY_AGAIN), |kind, cause| kind.tried_again_on(cause.clone()));
    }
    let run = NewWork { work, kind, place: new.place, paid: false, named: [here.machine].into_iter().collect(), root: None, started_under: new.started_under, parent: None };
    let (_, batch) = enqueue(view, here, run, lease_ms)?;
    if batch.is_empty() {
        return Ok(batch);
    }
    let row = PackWorkRow { pack: new.pack.clone(), kind: new.kind.clone(), key: Bytes(new.key.to_vec()), bytes: Bytes(new.bytes.to_vec()), left: None, not_before: None };
    let key = queued_key(work);
    Ok(batch.expect(key.clone(), Expected::Absent).put(in_form(key, KIND_PACK_WORK, new.place, &row)?))
}

/// The queued work of packs' own kinds, as this machine's Store holds it, in key order, each with the place its
/// entry runs at. One scan of the index; work that ended is not in it.
pub fn pack_work_queued(view: &dyn View) -> Vec<(WorkId, Place, PackWorkRow)> {
    let read = |(key, row): (Vec<u8>, core_rows::store::Row)| Some((WorkId(Id::from_stored(&key)?), row.place, row.read_in_form().ok()?));
    view.scan(&TABLE_PACK_WORK, &[]).into_iter().filter_map(read).collect()
}

/// How a try of a pack's work ended, as the Gate hands it in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackTryEnd {
    /// The entry answered "done": the work is done and leaves the index.
    Done,
    /// The entry answered "try again after": the try ends failed with [`CAUSE_TRY_AGAIN`], and the index keeps
    /// what it left and the moment before which no next try is made.
    TryAgain { not_before: Moment, left: Vec<u8> },
    /// The entry answered "give up": the try ends failed with the word, the work is over as a cancelled one is (no
    /// try follows on any machine), and it leaves the index.
    GaveUp { word: Name },
    /// The entry refused, and nothing of its act landed: the try ends failed with the refusal's word; the index
    /// keeps the work, with nothing left for the next try.
    Refused { word: Name, not_before: Moment },
}

/// The end of a running try of a pack's work, with what follows in the index, as ONE batch part: for an entry
/// that answered, it is joined to the commit of the entry's own batch. Refused where the fence check before an
/// effect refuses and wherever [`end`](crate::end) does: then the entry's batch must not land either.
pub fn pack_try_ended(view: &dyn View, here: &Here, work: WorkId, at: TryRef, holder: &Holder, how: PackTryEnd) -> Result<Batch, Refusal> {
    let key = queued_key(work);
    let stored = view.get(&key).ok_or_else(|| Refusal::new(words::NO_SUCH_WORK, "no queued work of a pack's own under this id"))?;
    let mut row: PackWorkRow = stored.read_in_form().map_err(|_| Refusal::new(words::NO_STORED_FORM, "the row of a pack's queued work does not read"))?;
    fence_check(view, here, at)?;
    let keep = |row: &PackWorkRow, batch: Batch| Ok(batch.expect(key.clone(), Expected::Version(stored.version())).put(in_form(key.clone(), KIND_PACK_WORK, stored.place, row)?));
    match how {
        PackTryEnd::Done => Ok(deleted_if_here(view, key, end(view, here, at, holder, EndHow::Done)?)),
        PackTryEnd::GaveUp { word } => {
            // The try's end says the word. The work's row says it is over whatever its kind is tried again on, as
            // a cancel does: the row travels, and every other machine takes its queued row away on it
            // ([`pack_work_left_behind`]); the delete of the queued row here does not travel.
            let mut closing = ended(view, here, at, holder, EndHow::Failed { cause: word })?;
            closing.work.outcome = closing.work.outcome.max(Some(crate::WorkOutcome::Cancelled));
            Ok(deleted_if_here(view, key, closing.batch()?))
        }
        PackTryEnd::TryAgain { not_before, left } => {
            (row.left, row.not_before) = (Some(Bytes(left)), Some(not_before));
            keep(&row, end(view, here, at, holder, EndHow::Failed { cause: CAUSE_TRY_AGAIN })?)
        }
        PackTryEnd::Refused { word, not_before } => {
            (row.left, row.not_before) = (None, Some(not_before));
            keep(&row, end(view, here, at, holder, EndHow::Failed { cause: word })?)
        }
    }
}

/// The queued row of work that is over here, removed: `None` while the work has no row, is not done and not
/// cancelled (a work whose entry gave up is over as a cancelled one), or has no queued row. On the executor the row leaves with the work's end; on another machine the
/// end arrives with the work's row, and this takes the queued row away there.
pub fn pack_work_left_behind(view: &dyn View, work: WorkId) -> Option<Batch> {
    let over = matches!(crate::rows::read_work(view, work)?.outcome(), Some(crate::WorkOutcome::Done | crate::WorkOutcome::Cancelled));
    let batch = deleted_if_here(view, queued_key(work), Batch::new());
    (over && !batch.is_empty()).then_some(batch)
}

/// The work is ended with no further try (its pack was removed, or the pack's Grant no longer gives the entry's
/// power: "a Grant taken back ends reserved and running work"): Run's cancel, which closes a ready try and asks
/// a running one to stop, and the work leaves the index.
pub fn pack_work_ended(view: &dyn View, here: &Here, work: WorkId) -> Result<Batch, Refusal> {
    Ok(deleted_if_here(view, queued_key(work), cancel(view, here, work)?))
}
