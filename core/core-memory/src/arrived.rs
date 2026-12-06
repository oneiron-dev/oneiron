//! What an erase mark or a delete mark that arrives from another machine does on THIS machine
//! (third pass; replica-18, gate-g7r-14). Replica held this rule until now and wrote Memory's
//! marks itself, because Memory had no move for it.
//!
//! The sender's marks name the rows ITS erase reached. A row derived here from the erased row and
//! not yet sent, a claim about an erased entity written here, an edit of its document made here:
//! none is in any unit. What an erase must reach follows lineage and parts, and that is Memory's
//! (step 2, 3.8: "What must go follows lineage: Memory"), so the reach is worked out again over
//! this machine's view, and every row of it leaves in the commit that takes the mark in, under
//! ONE index upkeep. The mark of every row taken out stays, so nothing that arrives later, by any
//! way in, brings it back (`crate::admit_way_in`, ME-4, RP-3).
//!
//! Fourth pass: the same mark taken in twice changes nothing (RP-2); two erases whose reaches
//! overlap end in the same rows in either order, each asked row keeping its own case
//! (`crate::case_kept`); and a redaction that arrives seals what was derived here
//! ([`redaction_arrived`]; R5, ME-13).

use crate::index::Upkeep;
use crate::stored::Body;
use crate::keys::{erase_marker_key, row_of_mark_key};
use crate::lineage::{DERIVED_ON_ERASE, Reached, SealCause, Walk, erase_statement_met, erase_statement_said};
use crate::marks::{Mark, by_key_draft, erase_marks_by_key_once, mark_batch, mark_draft, mark_of, world_of};
use crate::moves::{seal_derived_keys, take_out};
use crate::shapes::is_taken_by_key;
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Refusal, Register};
use core_rows::store::{Batch, KindDecl, Row, RowKey, View, Want};
use std::collections::BTreeSet;

/// Who lands the arriving mark row of the marked row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkLanding {
    /// The caller lands the arriving mark row itself, in the same commit: Replica does, to keep
    /// the sender's stamp (a batch cannot carry one, replica-1) and to join two marks of one row
    /// by its merge rule. Memory's batch then writes no mark for the marked row.
    ByCaller,
    /// Memory's batch writes the mark for the marked row, unless a mark at least as strong stands
    /// here; two erase marks of one case are not joined here (that is Replica's merge rule): the
    /// one that stands is kept. Of two erase marks of different cases the row keeps
    /// [`crate::case_kept`]'s (fourth pass: its own erase's case over one that only reached it).
    InBatch,
}

/// What an arriving mark does on this machine, as values the Gate puts together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrived {
    /// The marked row and every row of this machine's reach taken out (bytes, lineage, archive
    /// mark, every index entry, under one upkeep), each reached row's mark, the marked row's
    /// mark under [`MarkLanding::InBatch`], the seals of a drop by retention, and for an erase
    /// that took bytes out here the sweep owed here (`memory.erase.sweep_arrived`).
    pub batch: Batch,
    /// The rows the mark reaches here, the marked row first: by parts and, for an erase, by
    /// lineage at any depth (under `DERIVED_ON_ERASE`). The caller refuses the whole arrival when
    /// one of them must wait (a hold of the engine's own) or must stay (a row the engine
    /// protects): the batch is all or nothing.
    pub reach: Vec<Reached>,
    /// Rows derived here that are sealed (a drop by retention): they stay, read by no one.
    pub sealed: Vec<RowKey>,
    /// The rows whose keys must be retired once the commit lands (an erase: every row of
    /// `reach`; a delete: none). Secret's work, the Gate's to hand on.
    pub retire: Vec<RowKey>,
}

fn not_a_mark() -> Refusal {
    Refusal::new(words::NOT_A_MARK, "the row is not a mark of Memory's of the kind this move takes in")
}

/// The row an arriving mark stands for. A mark for one of Memory's own side rows (a lineage row, a mark, an archive
/// mark, an index entry) is refused: no move of Memory's writes one (`crate::moves`, the key a delete or an erase is
/// asked for), and taking it in would take the side row from under its row: a derived row's sources, an erased
/// row's mark. A mark for a row of another notion of the core is refused the same: no move of Memory's writes one,
/// and that notion's own moves take its rows out.
fn marked_row(mark_key: &RowKey) -> Result<RowKey, Refusal> {
    row_of_mark_key(mark_key).filter(|marked| is_taken_by_key(&marked.table)).ok_or_else(not_a_mark)
}

/// The marked row's mark, written in the batch under [`MarkLanding::InBatch`] where no mark at
/// least as strong stands, never over an erase mark of the same case (not joined here), and over
/// an erase mark of another case only where [`crate::case_kept`] keeps the arriving case.
fn land_mark(view: &dyn View, marked: &RowKey, world: Id, mark: &Mark, landing: MarkLanding) -> Batch {
    if landing == MarkLanding::ByCaller {
        return Batch::new();
    }
    if let (Some(Mark::Erased { case: held, .. }), Mark::Erased { case, .. }) = (mark_of(view, marked), mark)
        && &held == case
    {
        return Batch::new();
    }
    mark_batch(view, marked, world, mark).unwrap_or_default()
}

/// The rows another erase reached here that this one reaches too (met by the walk, or named in the
/// arriving case's reach), each with the mark of this erase where [`crate::case_kept`] keeps this
/// erase's case: so two erases whose reaches overlap end in the same rows in either order, and
/// neither asked row loses its case (fourth pass, mending Replica's third-pass finding). Their
/// bytes went with the erase that reached them first.
fn overlap_marks(view: &dyn View, mark: &Mark, met: &[RowKey], named: &[RowKey], skip: &BTreeSet<RowKey>) -> Batch {
    let Mark::Erased { case, .. } = mark else { return Batch::new() };
    let mut batch = Batch::new();
    let mut done: BTreeSet<&RowKey> = BTreeSet::new();
    for k in met.iter().chain(named) {
        if skip.contains(k) || !done.insert(k) {
            continue;
        }
        let Some(Mark::Erased { case: held, .. }) = mark_of(view, k) else { continue };
        if &held == case {
            continue;
        }
        if let Some(marks) = world_of(view, k).and_then(|w| mark_batch(view, k, w, mark)) {
            batch = batch.and(marks);
        }
    }
    batch
}

/// An erase mark arrived for the row its key names (`mark_key`, the key Memory's
/// [`crate::mark_key_of`] gives): the row's bytes, its lineage, its archive mark and every index
/// entry go here; so does THIS machine's own reach of it (rows derived here from it, parts written
/// here), each with an erase mark of the same case, under one upkeep; the marks stay for good. The
/// keys to retire are given back as a value. Where bytes were taken out here, the sweep of this
/// machine's old carriers is owed (`memory.erase.sweep_arrived`, drained by `crate::sweep_step`),
/// after which this machine confirms.
///
/// Memory's alone: it needs no fact of Replica's. Who else held the bytes, whether the sender may
/// carry the row, holds and protected rows are judged by the caller before it commits.
// TRIAL[memory-20]: where bytes were taken out, the sweep of THIS machine's carriers is owed under its own marker, which moves no stage of the travelling mark.
pub fn erase_arrived(view: &dyn View, mark_key: &RowKey, mark_row: &Row, landing: MarkLanding) -> Result<Arrived, Refusal> {
    erase_arrived_by(view, None, mark_key, mark_row, landing)
}

/// [`erase_arrived`] with the declared kinds in force: this machine's own reach also holds the
/// rows written HERE of the kinds each reached row's kind declares as erased with it (need G85),
/// so a row of such a kind that the sender never held does not outlive the erase here.
pub fn erase_arrived_with(view: &dyn View, kinds: &Register<KindDecl>, mark_key: &RowKey, mark_row: &Row, landing: MarkLanding) -> Result<Arrived, Refusal> {
    erase_arrived_by(view, Some(kinds), mark_key, mark_row, landing)
}

fn erase_arrived_by(view: &dyn View, kinds: Option<&Register<KindDecl>>, mark_key: &RowKey, mark_row: &Row, landing: MarkLanding) -> Result<Arrived, Refusal> {
    let marked = marked_row(mark_key)?;
    let arrived: Mark = mark_row.body().ok_or_else(not_a_mark)?;
    let Mark::Erased { at, case, stage, detail, .. } = &arrived else { return Err(not_a_mark()) };
    let world = mark_row.place.world;
    let (statement, met) = erase_statement_said(view, kinds, &marked, Walk::Erase(DERIVED_ON_ERASE), arrived.kept_kind());
    let mut ix = Upkeep::new(view);
    // The row beside the marked row's erase mark is Memory's to write whoever lands the mark: written here where
    // the caller lands the mark, unless it stands (a repeat writes nothing, RP-2) or is one of the rows of every
    // mark in the view, written in this batch.
    let mut batch = erase_marks_by_key_once(view, world);
    let beside = by_key_draft(&marked, world);
    let written = view.get(&beside.key).is_some() || batch.wants.iter().any(|want| matches!(want, Want::Put(put) if put.key == beside.key));
    if landing == MarkLanding::ByCaller && !written {
        batch = batch.put(beside);
    }
    batch = batch.and(land_mark(view, &marked, world, &arrived, landing));
    let mut held_here = false;
    let reached_mark = Mark::Erased { at: *at, case: case.clone(), stage: *stage, detail: None, kind: None };
    for r in &statement.reach {
        held_here |= view.get(&r.key).is_some();
        if r.key != marked
            && let Some(marks) = mark_batch(view, &r.key, world_of(view, &r.key).unwrap_or(world), &reached_mark)
        {
            batch = batch.and(marks);
        }
        batch = batch.and(take_out(view, &mut ix, &r.key));
    }
    crate::indexing::reindex_entities_losing_edits(view, &mut ix, &statement.keys());
    let mut skip: BTreeSet<RowKey> = statement.keys().into_iter().collect();
    skip.insert(marked.clone());
    let named: &[RowKey] = detail.as_ref().map_or(&[], |d| &d.reach);
    batch = batch.and(overlap_marks(view, &reached_mark, &met, named, &skip)).and(ix.finish());
    if held_here {
        batch = batch.owe(words::WORK_ERASE_SWEEP_ARRIVED, erase_marker_key(case));
    }
    let retire = statement.keys();
    Ok(Arrived { batch, reach: statement.reach, sealed: Vec::new(), retire })
}

/// A delete mark arrived for the row its key names: the row's bytes, its lineage, its archive
/// mark and every index entry go here; so do its parts written here, each with a delete mark; a
/// drop by retention also seals what was derived here from the row and its parts (ME-13), in the
/// same batch under one upkeep. A delete is never an erase (ME-9): no key is retired and no sweep
/// is owed. Where an erase mark already stands for the row, nothing changes (ME-10).
pub fn delete_arrived(view: &dyn View, mark_key: &RowKey, mark_row: &Row, landing: MarkLanding) -> Result<Arrived, Refusal> {
    delete_arrived_by(view, None, mark_key, mark_row, landing)
}

/// [`delete_arrived`] with the declared kinds in force: the rows written HERE of the kinds the
/// row's kind declares as erased with it go with it too (need G85).
pub fn delete_arrived_with(view: &dyn View, kinds: &Register<KindDecl>, mark_key: &RowKey, mark_row: &Row, landing: MarkLanding) -> Result<Arrived, Refusal> {
    delete_arrived_by(view, Some(kinds), mark_key, mark_row, landing)
}

fn delete_arrived_by(view: &dyn View, kinds: Option<&Register<KindDecl>>, mark_key: &RowKey, mark_row: &Row, landing: MarkLanding) -> Result<Arrived, Refusal> {
    let marked = marked_row(mark_key)?;
    let arrived: Mark = mark_row.body().ok_or_else(not_a_mark)?;
    let Mark::Deleted { at, by_retention, parts: sent, kind: sent_kind } = &arrived else { return Err(not_a_mark()) };
    let nothing = || Arrived { batch: Batch::new(), reach: Vec::new(), sealed: Vec::new(), retire: Vec::new() };
    if matches!(mark_of(view, &marked), Some(Mark::Erased { .. })) {
        return Ok(nothing());
    }
    let goes_with = erase_statement_met(view, kinds, &marked, Walk::Delete).0.keys();
    let here: Vec<RowKey> = goes_with.into_iter().skip(1).filter(|p| mark_of(view, p).is_none_or(|m| !m.keeps_out())).collect();
    // The parts the sender named are kept on the mark only where this machine relates them to the marked row, or
    // holds a delete mark of their own (F09): never by their table alone.
    let related = crate::lineage::related_reach(view, &marked, None, sent);
    let deleted_here = |part: &RowKey| matches!(mark_of(view, part), Some(Mark::Deleted { .. }));
    let mut parts: BTreeSet<RowKey> = sent.iter().filter(|part| is_taken_by_key(&part.table) && (related.contains(part) || deleted_here(part))).cloned().collect();
    parts.extend(here.iter().cloned());
    // The kind's name as the sender kept it; a mark that kept none takes it from the row where it is held here (`mark_draft`).
    let mark = Mark::Deleted { at: *at, by_retention: *by_retention, parts: parts.into_iter().collect(), kind: sent_kind.clone() };
    let mut ix = Upkeep::new(view);
    let mut batch = land_mark(view, &marked, mark_row.place.world, &mark, landing).and(take_out(view, &mut ix, &marked));
    let reached = |key: &RowKey, why| Reached::of(view, key, why);
    let mut reach = vec![reached(&marked, crate::Reach::Asked)];
    for p in &here {
        let part_mark = Mark::Deleted { at: *at, by_retention: *by_retention, parts: Vec::new(), kind: None };
        if let Some(d) = mark_draft(view, p, world_of(view, p).unwrap_or(mark_row.place.world), &part_mark) {
            batch = batch.put(d);
        }
        batch = batch.and(take_out(view, &mut ix, p));
        reach.push(reached(p, crate::Reach::PartOf(marked.clone())));
    }
    crate::indexing::reindex_entities_losing_edits(view, &mut ix, &reach.iter().map(|reached| reached.key.clone()).collect::<Vec<_>>());
    let mut sealed = Vec::new();
    if *by_retention {
        let gone: BTreeSet<RowKey> = std::iter::once(marked.clone()).chain(here).collect();
        let (seals, keys) = seal_derived_keys(view, &mut ix, &gone, SealCause::SourceDropped)?;
        batch = batch.and(seals);
        sealed = keys;
    }
    Ok(Arrived { batch: batch.and(ix.finish()), reach, sealed, retire: Vec::new() })
}

/// A redaction mark arrived for the row its key names (the redacted row itself arrives as a row,
/// with its words replaced, and is indexed as an arrival): every row derived HERE from it, at any
/// depth, is sealed in the same batch, its index entries out under one upkeep (step 2, 5.2 R5: "the
/// core follows an erase, a redaction and a retention drop through a derived row, in the commit
/// that makes it"; ME-13: "sealed or withdrawn in the commit that redacts or drops, as for an
/// erase"). The sender's seals name only rows derived on the sender. The mark is landed as for
/// [`erase_arrived`]; it never weakens a delete or an erase mark that stands. Nothing is retired
/// and no sweep is owed: a redaction is not an erase. A repeat changes nothing (a sealed row is
/// not sealed again).
// TRIAL[memory-24]: a row derived from the redacted words is sealed, never derived again here: ME-13 names "sealed or withdrawn", and nothing below the Gate can run the deriving pack.
pub fn redaction_arrived(view: &dyn View, mark_key: &RowKey, mark_row: &Row, landing: MarkLanding) -> Result<Arrived, Refusal> {
    let marked = marked_row(mark_key)?;
    let arrived: Mark = mark_row.body().ok_or_else(not_a_mark)?;
    if !matches!(arrived, Mark::Redacted { .. }) {
        return Err(not_a_mark());
    }
    let mut ix = Upkeep::new(view);
    let mut batch = land_mark(view, &marked, mark_row.place.world, &arrived, landing);
    let (seals, sealed) = seal_derived_keys(view, &mut ix, &BTreeSet::from([marked.clone()]), SealCause::SourceRedacted)?;
    batch = batch.and(seals).and(ix.finish());
    let reach = vec![Reached::of(view, &marked, crate::Reach::Asked)];
    Ok(Arrived { batch, reach, sealed, retire: Vec::new() })
}
