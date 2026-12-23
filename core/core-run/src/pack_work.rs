//! Work of a pack's own (need G4; DESIGN.md 3.15 Run, direction D4; choice C75: "a pack declares 'may be taken
//! again' on a kind of work").
//!
//! A piece of work a pack's body enqueued is work in Run like the core's own: a work's row with one executor,
//! tries behind the fence, each with its end. Beside it one row in the index of queued pack work says what the
//! entry is handed (the work's key and bytes, what the try before left) and the moment before which no next try
//! is made. The row travels with the work's row, so the machine that takes the work over finds it. It leaves the
//! index in the commit that ends the work: done, given up, cancelled, or refused in a way the core does not try
//! again (audit M33). Work that failed so is asked again by a body that enqueues its kind and key again, on the
//! executor's machine. Work that is not safe to repeat keeps its row and is never asked again. Where failed work
//! is not asked again the enqueue makes nothing and refuses nothing ([`pack_work_not_asked_again`] says why).
//!
//! Every move here is values in and a batch part out; the Gate judges who may enqueue, calls the entry and
//! writes each receipt. Run's own rules decide the next try ([`crate::next_try`]): never while a try is
//! unconfirmed, by the core only for a kind that may be taken again and a cause it declared.

use crate::executor::{fence_check, own_executor};
use crate::rows::{NewWork, StartedUnder, TryRef, WorkKind, WorkRow, in_form, read_try, read_work};
use crate::tries::{Asker, Closing, cancel, deleted_if_here, end, ended, enqueue, next_try_as};
use crate::{EndHow, Here, Holder, WorkId, WorkOutcome, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_rows::form;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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
    /// The number of the try an ask again queued this row for; `None`: the work's first. A copy of the work's row
    /// that knows fewer tries is older than the ask, and its failure does not take this row away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asked_for_try: Option<u32>,
    /// The proved actor of the act that enqueued the work (need CRIT-RUN-ACTOR): the run's tries tell their bodies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<core_decls::grant::Holder>,
    /// The rows the work is about, as the enqueue named them (need MQ-N2): the erase of any of them ends open work
    /// and takes the key, bytes and left-over of ended work ([`pack_work_erased`]). Empty: about no row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    about: Vec<RowKey>,
    /// A row it was about was erased while the work was open, on a machine that could not end it (need MQ-N2): the
    /// row holds nothing of its input, and its next try ends it before the entry runs ([`PackWorkRow::erased`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    erased: bool,
    /// Gate-only reference binding this queued work to its immutable run-cut record; omitted when
    /// absent so plain queued work keeps its exact sparse form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_cut: Option<Id>,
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
    /// True for work an erase of a row it was about marked ([`pack_work_erased`]): no next try is made, the work
    /// is ended ([`pack_work_ended`]) before its entry runs.
    pub fn erased(&self) -> bool {
        self.erased
    }
    /// The bare fact that the work ran: no key, no bytes, nothing a try left, no row named, no mark.
    fn stripped(self) -> PackWorkRow {
        PackWorkRow {
            key: Bytes(Vec::new()),
            bytes: Bytes(Vec::new()),
            left: None,
            about: Vec::new(),
            erased: false,
            ..self
        }
    }
}

/// The queued row of one piece of a pack's work, while it is queued (need CRIT-RUN-ACTOR: a try reads who started it).
pub fn read_pack_work(view: &dyn View, work: WorkId) -> Option<PackWorkRow> {
    view.get(&queued_key(work))?.read_in_form().ok()
}

/// The work of the kind `kind` of `pack` under `key`: one kind and key, one piece of work.
pub fn pack_work_id(pack: &Name, kind: &Name, key: &[u8]) -> WorkId {
    WorkId::of(&[
        b"run.pack_work",
        pack.as_str().as_bytes(),
        b"\0",
        kind.as_str().as_bytes(),
        b"\0",
        key,
    ])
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
    /// Who asks, when work of this kind and key stands failed: the actor of the act whose body answered with this
    /// enqueue (an act of a person, or of the pack's own job). `None` for a hook's enqueued call: it asks nothing
    /// again, so it enqueues nothing while the key's work stands failed.
    pub asker: Option<Asker>,
    /// The proved actor of the act that enqueues, kept on the queued row ([`PackWorkRow::started_by`]).
    pub started_by: Option<core_decls::grant::Holder>,
}

/// Enqueue: the work's row, its first try (ready on this machine, its executor at fence 1) and its row in the
/// index. The same kind and key enqueued again gives an empty batch while the work is queued and once it is done,
/// given up or cancelled: one piece of work. Enqueued again after a failure the core does not try again, it is
/// the ask for the work's next try ([`asked_again`]), handed the bytes of this enqueue; where that work is not
/// asked again here ([`pack_work_not_asked_again`]) the batch is empty too, and the act that enqueues goes on.
pub fn enqueue_pack_work(
    view: &dyn View,
    here: &Here,
    new: NewPackWork<'_>,
    lease_ms: u64,
) -> Result<Batch, Refusal> {
    enqueue_pack_work_about(view, here, new, &[], lease_ms)
}

/// [`enqueue_pack_work`] of work about the rows `about` (need MQ-N2): the queued row keeps their keys, and once the
/// work has ended the erase of any of them takes the work's input ([`pack_work_erased`]). It can NOT make the work
/// read those rows, nor narrow or widen who may enqueue it.
pub fn enqueue_pack_work_about(
    view: &dyn View,
    here: &Here,
    new: NewPackWork<'_>,
    about: &[RowKey],
    lease_ms: u64,
) -> Result<Batch, Refusal> {
    new.enqueue_about_with_cut(view, here, about, None, lease_ms)
}

impl NewPackWork<'_> {
    /// Enqueues pack work about `about`, optionally carrying a Gate-only `run_cut` reference on
    /// the queued row (`None` leaves the field omitted in the stored form).
    pub fn enqueue_about_with_cut(
        self,
        view: &dyn View,
        here: &Here,
        about: &[RowKey],
        run_cut: Option<Id>,
        lease_ms: u64,
    ) -> Result<Batch, Refusal> {
        self.enqueue_about_with_cut_for(
            view,
            here,
            about,
            run_cut,
            [here.machine].into_iter().collect(),
            lease_ms,
        )
    }

    /// [`Self::enqueue_about_with_cut`] naming `named` machines as eligible executors (always
    /// including `here.machine`) so another named machine such as the home machine may take over
    /// after a lease expires.
    pub fn enqueue_about_with_cut_for(
        self,
        view: &dyn View,
        here: &Here,
        about: &[RowKey],
        run_cut: Option<Id>,
        mut named: BTreeSet<MachineId>,
        lease_ms: u64,
    ) -> Result<Batch, Refusal> {
        named.insert(here.machine);
        let work = pack_work_id(self.pack, self.kind, self.key);
        let key = queued_key(work);
        let queued = |batch: Batch,
                      expected: Expected,
                      not_before: Option<Moment>,
                      asked_for_try: Option<u32>| {
            let row = PackWorkRow {
                pack: self.pack.clone(),
                kind: self.kind.clone(),
                key: Bytes(self.key.to_vec()),
                bytes: Bytes(self.bytes.to_vec()),
                left: None,
                not_before,
                asked_for_try,
                started_by: self.started_by,
                about: about.to_vec(),
                erased: false,
                run_cut,
            };
            Ok(batch.expect(key.clone(), expected).put(in_form(
                key.clone(),
                KIND_PACK_WORK,
                self.place,
                &row,
            )?))
        };
        if let Some((again, not_before, number)) = asked_again(view, here, work, &self, lease_ms)? {
            // A queued row of the failed work that this machine still holds is written over.
            return queued(
                again,
                view.get(&key)
                    .map_or(Expected::Absent, |old| Expected::Version(old.version())),
                not_before,
                Some(number),
            );
        }
        let mut kind = WorkKind::new(self.kind.clone());
        if self.may_be_taken_again {
            kind = self.tried_again_on.iter().fold(
                kind.may_be_taken_again().tried_again_on(CAUSE_TRY_AGAIN),
                |kind, cause| kind.tried_again_on(cause.clone()),
            );
        }
        let run = NewWork {
            work,
            kind,
            place: self.place,
            paid: false,
            named,
            root: None,
            started_under: self.started_under,
            parent: None,
        };
        let (_, batch) = enqueue(view, here, run, lease_ms)?;
        if batch.is_empty() {
            Ok(batch)
        } else {
            queued(batch, Expected::Absent, None, None)
        }
    }
}

/// True for work that failed in a way the core does not try again and that is safe to enqueue anew: its last try
/// was refused, so nothing of it landed. Not for work whose try LANDED and asked for a next one that its kind (not
/// taken again) does not allow: [`CAUSE_TRY_AGAIN`] as the outcome. That work is not safe to repeat: it keeps its
/// queued row with what the try left, and stands until its pack is removed or the pack's Grant is taken back.
fn failed_and_free(outcome: Option<&WorkOutcome>) -> bool {
    matches!(outcome, Some(WorkOutcome::Failed { cause }) if *cause != CAUSE_TRY_AGAIN)
}

/// Audit M33: the same kind and key enqueued again by a body's own answer, after its work failed in a way the
/// core does not try again, is the "somebody asks again" of RN-5: [`next_try`](crate::next_try) for that asker,
/// with its checks, recorded under the act of this enqueue; an executor's lease that ran out is taken again first.
/// Given with it: the moment the refused try named, before which the asked-for try is not run either, and that
/// try's number.
/// `None`, and the enqueue is what it was: no such work, a try of it is open, it is not failed (done, given up and
/// cancelled work is over for good, RN-14), a hook enqueued (no asker), or the failed work is not asked again here
/// ([`not_asked_again`]): then the enqueue makes nothing, and the act that carries it is not refused.
fn asked_again(
    view: &dyn View,
    here: &Here,
    work: WorkId,
    new: &NewPackWork<'_>,
    lease_ms: u64,
) -> Result<Option<(Batch, Option<Moment>, u32)>, Refusal> {
    let Some(row) = read_work(view, work) else {
        return Ok(None);
    };
    let (Some(WorkOutcome::Failed { .. }), None, Some(asker)) =
        (row.outcome(), row.open_try(), new.asker)
    else {
        return Ok(None);
    };
    if not_asked_again(&row, here).is_some() {
        return Ok(None);
    }
    let not_before = row
        .latest()
        .and_then(|latest| read_try(view, latest.id))
        .and_then(|tr| tr.next_not_before);
    // The executor's lease covers the wait the ask keeps: the asked-for try is the one that runs when the wait is
    // over, not closed unstarted under a lease that ran out meanwhile.
    let lease_ms =
        lease_ms.saturating_add(not_before.map_or(0, |at| at.0.saturating_sub(here.now.0)));
    let (_, batch) = next_try_as(view, here, work, asker, Some((new.started_under, lease_ms)))?;
    Ok(Some((batch, not_before, row.tries() + 1)))
}

/// Why failed work is not asked again by an enqueue here: `run.not_safe_to_repeat` on every machine for work
/// whose try landed and asked for a next one its kind does not allow ([`failed_and_free`]); `run.not_the_executor`
/// on a machine that did not run it, for work refused for good (RN-13: only the executor's machine makes tries).
fn not_asked_again(row: &WorkRow, here: &Here) -> Option<Name> {
    if !failed_and_free(row.outcome()) {
        return Some(words::NOT_SAFE_TO_REPEAT);
    }
    own_executor(row, here.machine)
        .err()
        .map(|refusal| refusal.word)
}

/// The word that says why a body's enqueue of this work's kind and key makes NOTHING here, where the work stands
/// failed and is not asked again ([`not_asked_again`]); `None` where no such work stands in the way: there is no
/// such work, a try of it is open, it is not failed, or this machine may ask again. A value, never a refusal: the
/// act that enqueues is not refused for it. For the Gate's note on that act, and for what a body is told. It reads
/// the work's row alone, and gives nothing of the work's key, bytes or tries.
pub fn pack_work_not_asked_again(view: &dyn View, here: &Here, work: WorkId) -> Option<Name> {
    let row = read_work(view, work)?;
    let failed_and_closed =
        matches!(row.outcome(), Some(WorkOutcome::Failed { .. })) && row.open_try().is_none();
    failed_and_closed
        .then(|| not_asked_again(&row, here))
        .flatten()
}

/// The queued work of packs' own kinds, as this machine's Store holds it, in key order, each with the place its
/// entry runs at. One scan of the index; work that ended is not in it.
pub fn pack_work_queued(view: &dyn View) -> Vec<(WorkId, Place, PackWorkRow)> {
    let read = |(key, row): (Vec<u8>, core_rows::store::Row)| {
        Some((
            WorkId(Id::from_stored(&key)?),
            row.place,
            row.read_in_form().ok()?,
        ))
    };
    view.scan(&TABLE_PACK_WORK, &[])
        .into_iter()
        .filter_map(read)
        .collect()
}

/// Need MQ-N2, an erase leaves nothing of the row: the queued rows of ENDED work (an outcome: no try of the core's
/// follows) about any row in `reached` (the keys the erase's statement reaches), written again as a bare fact that
/// the work ran: no key, no bytes, nothing a try left, no row named. OPEN work about such a row is not tried
/// again: the erase ends it as a give-up does ([`pack_work_ended`]: over, its queued row deleted in this batch);
/// where this machine holds no row of the work to end, its queued row is written again as the bare fact with a
/// mark, and its next try ends it before the entry runs ([`PackWorkRow::erased`]). One scan of the index; for the
/// commit of the erase. It can NOT reach a row of any other table, nor work about a row the erase did not reach.
pub fn pack_work_erased(
    view: &dyn View,
    here: &Here,
    reached: &[RowKey],
) -> Result<Batch, Refusal> {
    let mut batch = Batch::new();
    for (work, place, row) in pack_work_queued(view) {
        if !row.about.iter().any(|about| reached.contains(about)) {
            continue;
        }
        let ended = read_work(view, work).map(|w| w.outcome().is_some());
        if ended == Some(false) {
            batch = batch.and(pack_work_ended(view, here, work)?);
            continue;
        }
        let row = PackWorkRow {
            erased: ended.is_none(),
            ..row.stripped()
        };
        let key = queued_key(work);
        let version = view
            .get(&key)
            .map_or(Expected::Absent, |old| Expected::Version(old.version()));
        batch = batch
            .expect(key.clone(), version)
            .put(in_form(key, KIND_PACK_WORK, place, &row)?);
    }
    Ok(batch)
}

/// How a try of a pack's work ended, as the Gate hands it in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackTryEnd {
    /// The entry answered "done": the work is done and leaves the index.
    Done,
    /// The entry answered "try again after": the try ends failed with [`CAUSE_TRY_AGAIN`], and the index keeps
    /// what it left and the moment before which no next try is made. Of a kind that is not taken again the core
    /// makes no next try and nobody asks one: the work stands with its row, not safe to repeat.
    TryAgain { not_before: Moment, left: Vec<u8> },
    /// The entry answered "give up": the try ends failed with the word, the work is over as a cancelled one is (no
    /// try follows on any machine), and it leaves the index.
    GaveUp { word: Name },
    /// The entry refused, and nothing of its act landed: the try ends failed with the refusal's word. A word the
    /// kind is tried again on: the index keeps the work, with nothing left for the next try. Any other word: the
    /// core makes no next try, so the work leaves the index (audit M33); its kind and key enqueued again ask again.
    Refused { word: Name, not_before: Moment },
}

/// The end of a running try of a pack's work, with what follows in the index, as ONE batch part: for an entry
/// that answered, it is joined to the commit of the entry's own batch. Refused where the fence check before an
/// effect refuses and wherever [`end`](crate::end) does: then the entry's batch must not land either.
pub fn pack_try_ended(
    view: &dyn View,
    here: &Here,
    work: WorkId,
    at: TryRef,
    holder: &Holder,
    how: PackTryEnd,
) -> Result<Batch, Refusal> {
    let key = queued_key(work);
    let stored = view.get(&key).ok_or_else(|| {
        Refusal::new(
            words::NO_SUCH_WORK,
            "no queued work of a pack's own under this id",
        )
    })?;
    let mut row: PackWorkRow = stored.read_in_form().map_err(|_| {
        Refusal::new(
            words::NO_STORED_FORM,
            "the row of a pack's queued work does not read",
        )
    })?;
    fence_check(view, here, at)?;
    // The index keeps work the core tries again by itself, and work that is not safe to repeat. A failure that is
    // over and free ([`failed_and_free`], audit M33) takes the queued row away here, as an end does, and the try
    // keeps the moment an ask again waits for; the work's row travels with that outcome, and every other machine
    // takes its queued row away on it ([`pack_work_left_behind`]).
    let keep = |row: PackWorkRow, mut closing: Closing| {
        if failed_and_free(closing.work.outcome.as_ref()) {
            closing.tr.next_not_before = row.not_before;
            return Ok(deleted_if_here(view, key.clone(), closing.batch()?));
        }
        Ok(closing
            .batch()?
            .expect(key.clone(), Expected::Version(stored.version()))
            .put(in_form(key.clone(), KIND_PACK_WORK, stored.place, &row)?))
    };
    match how {
        PackTryEnd::Done => Ok(deleted_if_here(
            view,
            key,
            end(view, here, at, holder, EndHow::Done)?,
        )),
        PackTryEnd::GaveUp { word } => {
            // The try's end says the word. The work's row says it is over whatever its kind is tried again on, as
            // a cancel does: the row travels, and every other machine takes its queued row away on it
            // ([`pack_work_left_behind`]); the delete of the queued row here does not travel.
            let mut closing = ended(view, here, at, holder, EndHow::Failed { cause: word })?;
            closing.work.outcome = closing.work.outcome.max(Some(WorkOutcome::Cancelled));
            Ok(deleted_if_here(view, key, closing.batch()?))
        }
        PackTryEnd::TryAgain { not_before, left } => {
            (row.left, row.not_before) = (Some(Bytes(left)), Some(not_before));
            keep(
                row,
                ended(
                    view,
                    here,
                    at,
                    holder,
                    EndHow::Failed {
                        cause: CAUSE_TRY_AGAIN,
                    },
                )?,
            )
        }
        PackTryEnd::Refused { word, not_before } => {
            (row.left, row.not_before) = (None, Some(not_before));
            keep(
                row,
                ended(view, here, at, holder, EndHow::Failed { cause: word })?,
            )
        }
    }
}

/// The queued row of work that is over here, removed: `None` while the work has no row, is not done, not
/// cancelled (a work whose entry gave up is over as a cancelled one) and not failed in a way that is over and free
/// ([`failed_and_free`], audit M33), or has no queued row. On the executor the row leaves with the work's end; on
/// another machine the end arrives with the work's row, and this takes the queued row away there. A failure that
/// is older than the ask the queued row was written for (the work's row knows fewer tries) takes nothing away: the
/// queued row of an ask again may arrive before the work's new row.
pub fn pack_work_left_behind(view: &dyn View, work: WorkId) -> Option<Batch> {
    let row = read_work(view, work)?;
    let key = queued_key(work);
    let asked_later = view
        .get(&key)
        .and_then(|queued| queued.read_in_form::<PackWorkRow>().ok())
        .and_then(|queued| queued.asked_for_try)
        .is_some_and(|number| row.tries() < number);
    let over = matches!(
        row.outcome(),
        Some(WorkOutcome::Done | WorkOutcome::Cancelled)
    ) || (failed_and_free(row.outcome()) && !asked_later);
    let batch = deleted_if_here(view, key, Batch::new());
    (over && !batch.is_empty()).then_some(batch)
}

/// The work is ended with no further try (its pack was removed, or the pack's Grant no longer gives the entry's
/// power: "a Grant taken back ends reserved and running work"): Run's cancel, which closes a ready try and asks
/// a running one to stop, and the work leaves the index.
pub fn pack_work_ended(view: &dyn View, here: &Here, work: WorkId) -> Result<Batch, Refusal> {
    Ok(deleted_if_here(
        view,
        queued_key(work),
        cancel(view, here, work)?,
    ))
}
