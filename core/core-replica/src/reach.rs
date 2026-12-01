//! What a mark that comes in does on THIS machine, what keeps a row out by every way in, and the
//! removal of rows from this machine's live vault in one batch. Both halves use it: an arriving
//! unit (`receive`), a replacement (`behind`), an eviction, a delete outside Memory's tables, a
//! restore over a live vault and an approval of retained rows (`copies`).
//!
//! The sender of an erase names the rows ITS erase reached. A row derived on this machine from
//! the erased row, and not yet sent, is in no unit; nor is a part of the row written here. What an
//! erase reaches follows lineage and parts, which is Memory's (step 2, 3.8: "What must go follows
//! lineage: Memory"). Since Memory's third pass the arriving erase and delete are Memory's own
//! moves (`erase_arrived`, `delete_arrived`): Replica lands the mark row itself, with the sender's
//! stamp and its merge rule (`MarkLanding::ByCaller`), and judges around the move what only it and
//! the Gate know (a hold, a protected row). The second pass's copy of Memory's rule (the reach and
//! Memory's mark drafts written by Replica, replica-18) is gone. Replica keeps: the removal of its
//! own rows ([`Removal`]), the chain of many marks in one batch ([`MarkChain`]), and the seal of
//! what a redaction that arrives reaches here (Memory gives no move for it).

use crate::TABLE_DELETE_MARK;
use crate::copies::pending::Pending;
use crate::unit::mark_key_in;
use core_base::fingerprint::{Id, Purpose};
use core_memory::index::Upkeep;
use core_rows::memory::KIND_LINEAGE;
use core_memory::shapes::TABLE_MARK;
use core_memory::{
    Arrived, Lineage, Mark, MarkLanding, PresenceState, SealCause, WayIn, admit_way_in, archive_key_of, delete_arrived, delete_arrived_with,
    derived_from, erase_arrived, erase_arrived_with, lineage_key, mark_key_of, mark_of, presence,
};
use core_base::register::{Refusal, Register};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, KindDecl, Op, Row, RowKey, Stamp, View, Want};
use std::collections::BTreeSet;

// ---------------------------------------------------------------------------------------------
// What keeps a row out, by every way in
// ---------------------------------------------------------------------------------------------

/// What a restore over a live vault does with a row this vault deleted after the copy was taken.
/// The two invariants divide on exactly this case (NOTES.md, "Third pass", item 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeletedSinceTheCopy {
    /// RP-3: "A hard delete outranks any later change that arrives, and its mark is kept for
    /// good." The row stays out; its delete mark stays.
    StaysDeleted,
    /// ME-9: "a deleted row can come back from a backup while the backup is kept." The row comes
    /// back, and this machine's delete mark of it is lifted in the same batch, so that it reads
    /// and is sent again.
    ComesBack,
}

/// The reading in force. Every restore over a live vault reads it here, and nowhere else.
// TRIAL[replica-19]: RP-3 and ME-9 contradict for a restore over a live vault (a row deleted after the backup was taken); RP-3 is built, and the owner's ruling is this one line.
pub const DELETED_SINCE_THE_COPY: DeletedSinceTheCopy = DeletedSinceTheCopy::StaysDeleted;

/// True when a delete mark of this machine, Memory's or Replica's, stands for `key`.
fn deleted_here(view: &dyn View, key: &RowKey) -> bool {
    matches!(mark_of(view, key), Some(Mark::Deleted { .. })) || view.get(&mark_key_in(TABLE_DELETE_MARK, key)).is_some()
}

fn row_deleted() -> Refusal {
    Refusal::new(core_memory::words::ROW_DELETED, "the row was deleted; it is not made again by a later arrival")
}

/// A mark of this machine, Memory's or Replica's, keeps the row out: a delete or an erase, by ANY
/// way in but a restore over a live vault, which reads [`DELETED_SINCE_THE_COPY`] (RP-3, ME-4).
/// Memory's `admit_way_in` is asked first (it also judges a vector entry by the row it was made
/// from, and a part by its entities); then Memory's delete mark and Replica's own.
pub(crate) fn kept_out_here(view: &dyn View, key: &RowKey, way: WayIn) -> Result<(), Refusal> {
    admit_way_in(view, key, way)?;
    if deleted_here(view, key) {
        return Err(row_deleted());
    }
    Ok(())
}

/// What keeps a row of a copy out of a restore over a live vault, under `reading`: an erase
/// always (ME-9's second half, which both readings keep); a delete of this vault only under RP-3.
pub(crate) fn kept_out_of_restore(view: &dyn View, key: &RowKey, reading: DeletedSinceTheCopy) -> Result<(), Refusal> {
    match reading {
        DeletedSinceTheCopy::StaysDeleted => kept_out_here(view, key, WayIn::RestoreFromBackup),
        DeletedSinceTheCopy::ComesBack => admit_way_in(view, key, WayIn::RestoreFromBackup),
    }
}

/// The batch that lifts this machine's delete marks of a row a restore brings back, under
/// `reading`: nothing under RP-3 (the row did not come back).
pub(crate) fn lift_delete_marks(view: &dyn View, key: &RowKey, reading: DeletedSinceTheCopy) -> Batch {
    let mut b = Batch::new();
    if reading == DeletedSinceTheCopy::StaysDeleted {
        return b;
    }
    let memory_mark = mark_key_of(key);
    if let Some(r) = view.get(&memory_mark).filter(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. }))) {
        b = b.expect(memory_mark.clone(), Expected::Version(r.version())).delete(memory_mark);
    }
    let replica_mark = mark_key_in(TABLE_DELETE_MARK, key);
    if let Some(r) = view.get(&replica_mark) {
        b = b.expect(replica_mark.clone(), Expected::Version(r.version())).delete(replica_mark);
    }
    b
}

// ---------------------------------------------------------------------------------------------
// A mark that comes in: Memory's move
// ---------------------------------------------------------------------------------------------

/// What a mark of Memory's that came in does here, by Memory's own move; the caller lands the
/// mark row itself. `None` for a mark that keeps nothing out (a redaction travels as a row). With
/// the kinds in force, the move also takes the rows written HERE of the kinds the marked row's kind
/// declares as erased with it (need G85); a way in whose caller hands no register takes none of them.
pub(crate) fn memory_mark_arrived(view: &dyn View, kinds: Option<&Register<KindDecl>>, mark_key: &RowKey, mark_row: &Row) -> Result<Option<Arrived>, Refusal> {
    let landing = MarkLanding::ByCaller;
    match (mark_row.read::<Mark>(), kinds) {
        (Some(Mark::Erased { .. }), Some(kinds)) => erase_arrived_with(view, kinds, mark_key, mark_row, landing).map(Some),
        (Some(Mark::Erased { .. }), None) => erase_arrived(view, mark_key, mark_row, landing).map(Some),
        (Some(Mark::Deleted { .. }), Some(kinds)) => delete_arrived_with(view, kinds, mark_key, mark_row, landing).map(Some),
        (Some(Mark::Deleted { .. }), None) => delete_arrived(view, mark_key, mark_row, landing).map(Some),
        _ => Ok(None),
    }
}

/// True when Memory's batch owes the sweep of this machine's old carriers: bytes of the erase
/// were held here, so this machine confirms only after that sweep (memory-20).
pub(crate) fn owes_sweep_here(batch: &Batch) -> bool {
    batch.wants.iter().any(|w| matches!(w, Want::Owe { work, .. } if *work == core_memory::words::WORK_ERASE_SWEEP_ARRIVED))
}

/// The stand-in stamp of a view laid over the store inside one batch: never stored (the Gate
/// stamps the commit), it only orders what the chain reads.
const PURPOSE_CHAIN_STAMP: Purpose = Purpose::new("replica.mark_chain");

fn chain_stamp() -> Stamp {
    let none = Id::of(PURPOSE_CHAIN_STAMP, &[]);
    Stamp { who: none, when: Moment(0), basis: none, machine: none }
}

/// Many marks taken in in ONE batch (a replacement, an image over a live vault, retained rows
/// approved). Each of Memory's moves keeps its own index upkeep, so each is worked out over the
/// view as the marks before it left it (a pending view): the counts the indexes share chain
/// through the one commit, as the same marks taken one commit at a time would leave them. Then the
/// plain removals of the way in, over the same view, under one more upkeep. Mark rows the caller
/// lands itself are never written by Memory's batches.
pub(crate) struct MarkChain<'v> {
    pending: Pending<'v>,
    /// The kinds in force, where the way in was handed them ([`memory_mark_arrived`]).
    kinds: Option<&'v Register<KindDecl>>,
    batch: Batch,
    given: BTreeSet<RowKey>,
    /// Every row the marks reached here (taken out or sealed), the marked rows included.
    pub(crate) reached: BTreeSet<RowKey>,
    /// The rows an erase reached here: their bytes must never be kept, not even as a conflict.
    pub(crate) erased: BTreeSet<RowKey>,
    /// The rows whose keys are retired once the commit lands (an erase's reach).
    pub(crate) retire: Vec<RowKey>,
}

impl<'v> MarkChain<'v> {
    pub(crate) fn new(view: &'v dyn View) -> MarkChain<'v> {
        MarkChain::with_kinds(view, None)
    }

    /// [`MarkChain::new`], with the kinds in force where the caller of the way in handed them.
    pub(crate) fn with_kinds(view: &'v dyn View, kinds: Option<&'v Register<KindDecl>>) -> MarkChain<'v> {
        MarkChain {
            kinds,
            pending: Pending::new(view, chain_stamp()),
            batch: Batch::new(),
            given: BTreeSet::new(),
            reached: BTreeSet::new(),
            erased: BTreeSet::new(),
            retire: Vec::new(),
        }
    }

    /// The mark row at `mark_key` is landed by the caller (it came with the copy): no batch of the
    /// chain writes over it.
    pub(crate) fn given(&mut self, mark_key: &RowKey) {
        self.given.insert(mark_key.clone());
    }

    /// Takes in one mark that keeps its row out: Memory's move for a mark of Memory's table, the
    /// plain removal of its row for Replica's delete mark. `row` is the mark as it stands after the
    /// join here (the caller's).
    pub(crate) fn take(&mut self, mark_key: &RowKey, row: &Row) -> Result<(), Refusal> {
        let Some(marked) = crate::unit::marked_by(mark_key) else { return Ok(()) };
        let batch = if mark_key.table == TABLE_MARK {
            let Some(a) = memory_mark_arrived(&self.pending, self.kinds, mark_key, row)? else { return Ok(()) };
            let erase = matches!(row.read::<Mark>(), Some(Mark::Erased { .. }));
            for r in &a.reach {
                self.reached.insert(r.key.clone());
                if erase {
                    self.erased.insert(r.key.clone());
                }
            }
            self.reached.extend(a.sealed.iter().cloned());
            self.retire.extend(a.retire);
            a.batch
        } else {
            self.reached.insert(marked.clone());
            let mut removal = Removal::new(&self.pending);
            removal.remove(&marked);
            removal.finish()
        };
        let batch = self.pending.take(batch);
        self.batch = std::mem::take(&mut self.batch).and(batch);
        self.pending.take_ops(&[Op::Put { key: mark_key.clone(), row: row.clone() }]);
        Ok(())
    }

    /// The plain removals after the marks, over the view the marks left, and the one batch of the
    /// chain: Memory's writes over a mark row the caller lands are dropped.
    pub(crate) fn finish(mut self, removals: impl FnOnce(&mut Removal<'_>)) -> Batch {
        let mut removal = Removal::new(&self.pending);
        removals(&mut removal);
        let rest = removal.finish();
        let rest = self.pending.take(rest);
        let joined = self.batch.and(rest);
        let given = &self.given;
        Batch {
            expects: joined.expects.into_iter().filter(|e| !given.contains(&e.key)).collect(),
            wants: joined
                .wants
                .into_iter()
                .filter(|w| match w {
                    Want::Put(d) => !given.contains(&d.key),
                    Want::Delete(k) => !given.contains(k),
                    Want::Owe { .. } => true,
                })
                .collect(),
            uses: joined.uses,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The removal of rows in one batch
// ---------------------------------------------------------------------------------------------

/// The removal of rows from this machine's live vault in ONE batch, with ONE index upkeep, so the
/// counts the indexes share are taken back once for all the rows (Memory's second pass: per-row
/// `remove_entries` joined in one batch leaves counts behind). For Replica's own rows, an
/// eviction, and the seals of a redaction; a mark of Memory's that keeps a row out goes through
/// Memory's own move ([`memory_mark_arrived`], [`MarkChain`]).
pub(crate) struct Removal<'v> {
    view: &'v dyn View,
    ix: Upkeep<'v>,
    batch: Batch,
    /// Every key this removal has deleted or rewritten, so that none is written twice.
    touched: BTreeSet<RowKey>,
}

impl<'v> Removal<'v> {
    pub(crate) fn new(view: &'v dyn View) -> Removal<'v> {
        Removal { view, ix: Upkeep::new(view), batch: Batch::new(), touched: BTreeSet::new() }
    }

    fn delete_if_held(&mut self, key: &RowKey) {
        if self.touched.contains(key) {
            return;
        }
        if let Some(row) = self.view.get(key) {
            self.touched.insert(key.clone());
            self.batch = std::mem::take(&mut self.batch).expect(key.clone(), Expected::Version(row.version())).delete(key.clone());
        }
    }

    /// Takes one row out of this machine's live vault: its bytes, its lineage, its archive mark
    /// and every index entry (ME-8). Writes no mark: the caller says whether a mark goes with it.
    pub(crate) fn remove(&mut self, key: &RowKey) {
        let first = !self.touched.contains(key);
        self.delete_if_held(key);
        self.delete_if_held(&lineage_key(key));
        self.delete_if_held(&archive_key_of(key));
        if first {
            self.touched.insert(key.clone());
            self.ix.remove(key);
        }
    }

    /// Takes the index entries of a row out (a row replaced whose new entries are owed by marker).
    pub(crate) fn unindex(&mut self, key: &RowKey) {
        self.ix.remove(key);
    }

    /// Seals a derived row: its lineage is rewritten sealed and its index entries go (ME-7, ME-13).
    // TRIAL[replica-23]: Memory gives no move for a redaction that arrives (its third pass: "nobody asked"), so Replica still seals what was derived here with Memory's public lineage type.
    pub(crate) fn seal(&mut self, key: &RowKey, cause: SealCause) {
        let lk = lineage_key(key);
        if self.touched.contains(&lk) || !matches!(presence(self.view, key), Some(PresenceState::Shown | PresenceState::Archived)) {
            return;
        }
        let Some(row) = self.view.get(&lk) else { return };
        let Some(mut lineage) = row.read::<Lineage>() else { return };
        lineage.sealed = lineage.sealed.max(Some(cause));
        self.touched.insert(lk.clone());
        self.batch = std::mem::take(&mut self.batch).expect(lk.clone(), Expected::Version(row.version())).put(Draft::of(lk, KIND_LINEAGE, row.place, &lineage));
        self.ix.remove(key);
    }

    pub(crate) fn finish(self) -> Batch {
        self.batch.and(self.ix.finish())
    }
}

/// What a redaction that came in for `marked` seals here: every row derived here from it (R5;
/// ME-13). The sender's own seals do not name rows derived on this machine.
pub(crate) fn redaction_reach(view: &dyn View, marked: &RowKey) -> Vec<RowKey> {
    let source = BTreeSet::from([marked.clone()]);
    derived_from(view, &source).into_iter().filter(|d| d != marked).collect()
}

/// True when `key` is a row of a mark's table.
pub(crate) fn is_mark_table(key: &RowKey) -> bool {
    key.table == TABLE_MARK || key.table == TABLE_DELETE_MARK
}

/// The rows that the marks among `rows` keep out (a copy brought back carries its own marks: an
/// image's or an archive's rows never land beside a mark of the same copy that keeps them out).
pub(crate) fn kept_out_by<'a>(rows: impl IntoIterator<Item = (&'a RowKey, &'a core_rows::store::Row)>) -> BTreeSet<RowKey> {
    rows.into_iter()
        .filter(|(k, _)| is_mark_table(k))
        .filter(|(k, r)| crate::merge::AnyMark::read(r, &k.table).is_some_and(|m| m.keeps_out()))
        .filter_map(|(k, _)| crate::unit::marked_by(k))
        .collect()
}
