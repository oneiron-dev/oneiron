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
//! own rows ([`Removal`]) and the chain of many marks in one batch ([`MarkChain`]). A redaction
//! that arrives is Memory's own move too (`redaction_arrived`, called by `receive`; replica-23 gone).

use crate::TABLE_DELETE_MARK;
use crate::merge::DeleteMark;
use crate::copies::pending::Pending;
use crate::unit::mark_key_in;
use core_base::fingerprint::{Id, Purpose};
use core_memory::index::Upkeep;
use core_memory::shapes::TABLE_MARK;
use core_memory::{
    Arrived, Mark, MarkLanding, WayIn, admit_way_in, archive_key_of, delete_arrived, delete_arrived_with, erase_arrived, erase_arrived_with,
    lineage_key, mark_key_of, mark_of,
};
use core_base::register::{Refusal, Register};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Expected, KindDecl, Op, Row, RowKey, Stamp, View, Want};
use std::collections::{BTreeMap, BTreeSet};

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

/// A mark of Replica's table that does not read keeps its key out for good, as its presence always did.
const FOR_GOOD: DeleteMark = DeleteMark { at: Moment(0), by_stamp: false };

/// Replica's delete mark `row`, read ([`FOR_GOOD`] where it does not read).
pub(crate) fn delete_mark_of(row: &Row) -> DeleteMark {
    row.read_in_form::<DeleteMark>().unwrap_or(FOR_GOOD)
}

/// Replica's delete mark that stands on this machine for `key`, if one does.
pub(crate) fn delete_mark_here(view: &dyn View, key: &RowKey) -> Option<DeleteMark> {
    view.get(&mark_key_in(TABLE_DELETE_MARK, key)).map(|row| delete_mark_of(&row))
}

/// True when a delete mark of this machine keeps a row stamped `stamp` out of `key`: Memory's delete
/// mark, for good; Replica's by its own order ([`DeleteMark::keeps_out`]: for good, or by stamps).
fn deleted_here(view: &dyn View, key: &RowKey, stamp: &Stamp) -> bool {
    matches!(mark_of(view, key), Some(Mark::Deleted { .. })) || delete_mark_here(view, key).is_some_and(|m| m.keeps_out(stamp))
}

fn row_deleted() -> Refusal {
    Refusal::new(core_memory::words::ROW_DELETED, "the row was deleted; it is not made again by a later arrival")
}

/// A mark of this machine, Memory's or Replica's, keeps the row out: a delete or an erase, by ANY
/// way in but a restore over a live vault, which reads [`DELETED_SINCE_THE_COPY`] (RP-3, ME-4).
/// Memory's `admit_way_in` is asked first, for any stamp (it also judges a vector entry by the row it
/// was made from, and a part by its entities): an erase is never undone by a later write. Then
/// Memory's delete mark and Replica's own, the one that is ordered by stamps against `stamp`, the
/// stamp of the row that would land.
pub(crate) fn kept_out_here(view: &dyn View, key: &RowKey, stamp: &Stamp, way: WayIn) -> Result<(), Refusal> {
    admit_way_in(view, key, way)?;
    if deleted_here(view, key, stamp) {
        return Err(row_deleted());
    }
    Ok(())
}

/// What keeps a row of a copy out of a restore over a live vault, under `reading`: an erase
/// always (ME-9's second half, which both readings keep); a delete of this vault only under RP-3.
pub(crate) fn kept_out_of_restore(view: &dyn View, key: &RowKey, stamp: &Stamp, reading: DeletedSinceTheCopy) -> Result<(), Refusal> {
    match reading {
        DeletedSinceTheCopy::StaysDeleted => kept_out_here(view, key, stamp, WayIn::RestoreFromBackup),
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
    /// The keys the same batch lands a row at ([`MarkChain::lands`]).
    lands: BTreeSet<RowKey>,
    /// Every row the marks reached here (taken out or sealed), the marked rows included.
    pub(crate) reached: BTreeSet<RowKey>,
    /// Every row a `Mark::Deleted` took out here (excluding sealed-only rows).
    pub(crate) deleted: BTreeSet<RowKey>,
    /// Triggering mark row for each key in `deleted` (preserving the sender's stamp).
    pub(crate) deleted_by: BTreeMap<RowKey, Row>,
    /// Every row a `Mark::Deleted { by_retention: true }` sealed without deleting or erasing.
    pub(crate) sealed: BTreeSet<RowKey>,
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
            lands: BTreeSet::new(),
            reached: BTreeSet::new(),
            deleted: BTreeSet::new(),
            deleted_by: BTreeMap::new(),
            sealed: BTreeSet::new(),
            erased: BTreeSet::new(),
            retire: Vec::new(),
        }
    }

    /// The mark row at `mark_key` is landed by the caller (it came with the copy): no batch of the
    /// chain writes over it.
    pub(crate) fn given(&mut self, mark_key: &RowKey) {
        self.given.insert(mark_key.clone());
    }

    /// True when an erase of `row` stands in the chain's view: held here, or taken in by the chain before.
    pub(crate) fn erase_stands(&self, row: &RowKey) -> bool {
        matches!(mark_of(&self.pending, row), Some(Mark::Erased { .. }))
    }

    /// Reads `key` from the chain's pending view (including marks written by earlier `take` calls).
    pub(crate) fn pending_get(&self, key: &RowKey) -> Option<Row> {
        self.pending.get(key)
    }

    /// Exposes the chain's pending view (snapshot layered with all marks taken so far).
    pub(crate) fn pending_view(&self) -> &dyn View {
        &self.pending
    }

    /// Drops any pending sealed-lineage write and expectation for `row` (and forgets its overlay
    /// in `pending`), used when a sealed-only `BothStand` row is superseded or deleted.
    pub(crate) fn cancel_sealed_lineage(&mut self, row: &RowKey) {
        let lk = lineage_key(row);
        self.batch.expects.retain(|e| e.key != lk);
        self.batch.wants.retain(|w| match w {
            Want::Put(d) => d.key != lk,
            Want::Delete(k) => k != &lk,
            Want::Owe { .. } => true,
        });
        self.pending.forget(&lk);
        self.sealed.remove(row);
    }

    /// The same batch lands a row of the copy at `key`: the caller judged it against the copy's marks
    /// and this machine's ([`KeptOut`], [`kept_out_here`]), so no delete mark of Replica's in the chain
    /// takes it out again (the row it lands outlives a mark ordered by stamps).
    pub(crate) fn lands(&mut self, key: &RowKey) {
        self.lands.insert(key.clone());
    }

    /// Takes in one mark that keeps its row out: Memory's move for a mark of Memory's table; for
    /// Replica's delete mark the plain removal of the row held at its key, where the mark keeps that
    /// row out ([`DeleteMark::keeps_out`]). `row` is the mark as it stands after the join here (the
    /// caller's).
    pub(crate) fn take(&mut self, mark_key: &RowKey, row: &Row) -> Result<(), Refusal> {
        let Some(marked) = crate::unit::marked_by(mark_key) else { return Ok(()) };
        let batch = if mark_key.table == TABLE_MARK {
            // A row's erase takes Replica's delete mark of the row with it, as at the door and on an arriving unit.
            let gone = delete_marks_erases_take(&self.pending, [(mark_key, row.body.as_slice())]);
            let Some(a) = memory_mark_arrived(&self.pending, self.kinds, mark_key, row)? else {
                let gone = self.pending.take(gone);
                self.batch = std::mem::take(&mut self.batch).and(gone);
                return Ok(());
            };
            let erase = matches!(row.read::<Mark>(), Some(Mark::Erased { .. }));
            for r in &a.reach {
                self.reached.insert(r.key.clone());
                if self.sealed.remove(&r.key) {
                    let lk = lineage_key(&r.key);
                    self.batch.wants.retain(|w| !matches!(w, Want::Put(d) if d.key == lk));
                }
                if erase {
                    self.erased.insert(r.key.clone());
                    self.deleted.remove(&r.key);
                    self.deleted_by.remove(&r.key);
                } else {
                    self.deleted.insert(r.key.clone());
                    if r.key == marked {
                        self.deleted_by.insert(r.key.clone(), row.clone());
                    } else {
                        self.deleted_by.entry(r.key.clone()).or_insert_with(|| row.clone());
                    }
                }
            }
            for k in &a.sealed {
                self.reached.insert(k.clone());
                if !self.deleted.contains(k) && !self.erased.contains(k) {
                    self.sealed.insert(k.clone());
                }
            }
            self.retire.extend(a.retire);
            // And those of the rows Memory's erase reaches with it here (each gets an erase mark of its own).
            let reached = delete_marks_erases_take(&self.pending, puts_of(&a.batch).filter(|(k, _)| *k != mark_key));
            let versions_gone = if erase {
                let erased_keys: Vec<RowKey> = a.reach.iter().map(|r| r.key.clone()).collect();
                let already: BTreeSet<RowKey> = a.batch.wants.iter().filter_map(|w| match w {
                    Want::Delete(k) => Some(k.clone()),
                    _ => None,
                }).collect();
                let vb_batch = crate::versions_beside::erased_with(
                    &self.pending,
                    &erased_keys,
                    &already,
                );
                for w in &vb_batch.wants {
                    if let Want::Delete(k) = w
                        && k.table == crate::versions_beside::TABLE_VERSION_BESIDE
                    {
                        self.reached.insert(k.clone());
                        if self.sealed.remove(k) {
                            let lk = lineage_key(k);
                            self.batch
                                .wants
                                .retain(|bw| !matches!(bw, Want::Put(d) if d.key == lk));
                        }
                        self.erased.insert(k.clone());
                        self.deleted.remove(k);
                        self.deleted_by.remove(k);
                    }
                }
                vb_batch
            } else {
                Batch::new()
            };
            a.batch.and(gone).and(reached).and(versions_gone)
        } else if self.lands.contains(&marked) || self.pending.get(&marked).is_some_and(|held| !delete_mark_of(row).keeps_out(&held.stamp)) {
            // The row at the key was written again after the mark: the mark lands, the row stands.
            Batch::new()
        } else {
            self.reached.insert(marked.clone());
            if self.sealed.remove(&marked) {
                let lk = lineage_key(&marked);
                self.batch.wants.retain(|w| !matches!(w, Want::Put(d) if d.key == lk));
            }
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
/// `remove_entries` joined in one batch leaves counts behind). For Replica's own rows and an
/// eviction; a mark of Memory's that keeps a row out goes through Memory's own move
/// ([`memory_mark_arrived`], [`MarkChain`]).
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
        self.beside(key, first);
    }

    /// [`Removal::remove`], also deleting any `memory.holders` row keyed by `key`.
    pub(crate) fn remove_with_holders(&mut self, key: &RowKey) {
        self.remove(key);
        self.delete_if_held(&core_memory::holders_key(key));
    }

    /// Deletes a single row key (such as an isolated companion lineage, holders list, or lifted
    /// delete mark) if it is still held.
    pub(crate) fn delete_row(&mut self, key: &RowKey) {
        self.delete_if_held(key);
    }

    /// [`Removal::remove`], also dropping any `replica.versions_seen` and `replica.version_beside`
    /// rows (plus each version beside's lineage and holders list): used by eviction and erase.
    pub(crate) fn remove_including_versions(&mut self, key: &RowKey) {
        self.remove(key);
        self.delete_if_held(&crate::versions_beside::seen_key(key));
        for (vb_key, _, _) in crate::versions_beside::read_beside(self.view, key) {
            self.delete_if_held(&vb_key);
            self.delete_if_held(&lineage_key(&vb_key));
            self.delete_if_held(&core_memory::holders_key(&vb_key));
        }
    }

    /// Takes out what stands BESIDE a row whose own delete the caller's batch holds already (a body's plain
    /// delete, `deletes_that_travel`): its lineage, its archive mark and every index entry, and never a second
    /// delete of the row. So the writer of a delete that travels holds what a peer holds once the mark has
    /// reached it ([`Removal::remove`], the one list of what goes with a row).
    pub(crate) fn remove_beside(&mut self, key: &RowKey) {
        let first = self.touched.insert(key.clone());
        self.beside(key, first);
    }

    fn beside(&mut self, key: &RowKey, first: bool) {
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

    pub(crate) fn finish(self) -> Batch {
        self.batch.and(self.ix.finish())
    }
}

/// The key of Replica's delete mark that goes with an erase: `mark_key` and `body` are a mark of Memory's that reads
/// as the erase of a row, and the answer is the key of Replica's delete mark of that same row. An erase keeps the row's key out for good, so a delete mark beside it orders
/// nothing any more and would only keep the row's key where no erase reaches it. Asked at the commit door
/// (`deletes_that_travel`), where an erase mark arrives (`receive::take_mark`) and by every bulk way in
/// ([`MarkChain::take`]).
pub(crate) fn delete_mark_an_erase_takes(mark_key: &RowKey, body: &[u8]) -> Option<RowKey> {
    let erase = mark_key.table == TABLE_MARK && matches!(postcard::from_bytes::<Mark>(body), Ok(Mark::Erased { .. }));
    erase.then(|| core_memory::row_of_mark_key(mark_key)).flatten().map(|marked| mark_key_in(TABLE_DELETE_MARK, &marked))
}

/// The removal of every delete mark of Replica's held in `view` that the erase marks `puts` takes with them
/// ([`delete_mark_an_erase_takes`]): the erased row's own and those of the rows Memory's erase reaches with it.
pub(crate) fn delete_marks_erases_take<'a>(view: &dyn View, puts: impl IntoIterator<Item = (&'a RowKey, &'a [u8])>) -> Batch {
    let keys: BTreeSet<RowKey> = puts.into_iter().filter_map(|(key, body)| delete_mark_an_erase_takes(key, body)).collect();
    let held = keys.into_iter().filter_map(|key| view.get(&key).map(|row| (key, row)));
    held.fold(Batch::new(), |b, (key, row)| b.expect(key.clone(), Expected::Version(row.version())).delete(key))
}

/// The marks a batch puts, as the pairs [`delete_marks_erases_take`] reads.
pub(crate) fn puts_of(batch: &Batch) -> impl Iterator<Item = (&RowKey, &[u8])> {
    batch.wants.iter().filter_map(|w| if let Want::Put(d) = w { Some((&d.key, d.body.as_slice())) } else { None })
}

/// True when `key` is a row of a mark's table.
pub(crate) fn is_mark_table(key: &RowKey) -> bool {
    key.table == TABLE_MARK || key.table == TABLE_DELETE_MARK
}

/// What the marks among the rows of one copy keep out (a copy brought back carries its own marks: an
/// image's, an archive's or a fresh state's row never lands beside a mark of the same copy that keeps
/// it out), by the key of the row each mark names.
pub(crate) struct KeptOut(std::collections::BTreeMap<RowKey, DeleteMark>);

impl KeptOut {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(crate) fn contains(&self, key: &RowKey) -> bool {
        self.0.contains_key(key)
    }
    /// True when a mark of the copy keeps a row stamped `stamp` out of `key`: Memory's delete or
    /// erase mark for good, Replica's by its own order ([`DeleteMark::keeps_out`]).
    pub(crate) fn keeps_out(&self, key: &RowKey, stamp: &Stamp) -> bool {
        self.0.get(key).is_some_and(|m| m.keeps_out(stamp))
    }
}

/// The marks among `rows` that keep a row out ([`KeptOut`]).
pub(crate) fn kept_out_by<'a>(rows: impl IntoIterator<Item = (&'a RowKey, &'a core_rows::store::Row)>) -> KeptOut {
    let mut kept = std::collections::BTreeMap::new();
    for (k, r) in rows.into_iter().filter(|(k, _)| is_mark_table(k)) {
        let Some(mark) = crate::merge::AnyMark::read(r, &k.table).filter(|m| m.keeps_out()) else { continue };
        let Some(marked) = crate::unit::marked_by(k) else { continue };
        let mark = if let crate::merge::AnyMark::Replica(m) = mark { m } else { FOR_GOOD };
        // Memory's mark and Replica's for one key: the one that outranks the other stands for both.
        let now = kept.entry(marked).or_insert(mark);
        if now.rank() < mark.rank() {
            *now = mark;
        }
    }
    KeptOut(kept)
}
