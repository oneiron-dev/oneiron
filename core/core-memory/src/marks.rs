//! The marks a row leaves behind, and the presence of a row worked out from them.
//!
//! A mark sits under the key of the row it is about, in [`TABLE_MARK`]. It outlives the row: a
//! delete mark and an erase mark are what a late arrival meets (ME-4; RP-3: "A hard delete outranks
//! any later change that arrives, and its mark is kept for good"). A mark holds the row's key, the
//! moment and the erase's case, and a delete's and an erase's mark the NAME of the row's kind; never
//! the row's content or place.

use crate::stored::Body;
use crate::life::PresenceState;
use crate::lineage::lineage_of;
use crate::shapes::{
    KIND_ARCHIVE_MARK, KIND_DELETE_MARK, KIND_ERASED_BY_KEY, KIND_ERASE_MARK, KIND_ERASE_SWEPT, KIND_REDACTION_MARK, TABLE_ARCHIVED,
    TABLE_ERASED_BY_KEY, TABLE_ERASE_SWEPT, TABLE_MARK, key_bytes, key_from_bytes,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What an erase keeps on the mark of the row it was asked for: what it reaches, and which machines
/// have confirmed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EraseCase {
    /// Every row the erase reaches on this machine, the asked row first (the statement's reach).
    pub reach: Vec<RowKey>,
    /// The machines that confirmed the erase of the bytes they held.
    pub confirmed: BTreeSet<Id>,
    /// Machines that held the bytes, never confirmed, and were removed: the case was closed with them.
    pub never_confirmed: BTreeSet<Id>,
}

/// A mark under a row's key. A stronger mark replaces a weaker one; never the other way
/// (redacted, then deleted, then erased).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    /// Words of the row were taken out (step 2, 3.8, R5).
    Redacted { at: Moment },
    /// The row was removed from the live vault (by a person's ask, or dropped by retention).
    /// `parts` are the rows deleted with it, so that a later erase still reaches their marks.
    /// `kind` is the name of the kind the row had, so that a later erase takes what THAT kind declares as
    /// erased with it, on every machine alike (`crate::erased_with`). `None`: the kind was not kept (a mark
    /// written before the field, or by a machine that did not hold the row).
    Deleted {
        at: Moment,
        by_retention: bool,
        parts: Vec<RowKey>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "kind_if_kept")]
        kind: Option<Name>,
    },
    /// The row's erase has begun or is done. `case` is the row the erase was asked for; only that
    /// row's mark holds the case and the stage that counts. `kind` is kept as a delete's mark keeps it:
    /// the erase is walked again whenever a later form of its mark arrives, and reads the kind here.
    Erased {
        at: Moment,
        case: RowKey,
        stage: PresenceState,
        detail: Option<EraseCase>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "kind_if_kept")]
        kind: Option<Name>,
    },
}

/// The reader of the last field of a delete's and an erase's mark: the kind's name where one was written, else "not kept".
// TRIAL[seam-T16]: a body of Memory is positional, so a mark written before the field ENDS where the field would begin, and the derived reader refuses it; this one reads the end of the bytes (or bytes that are no name) as "not kept". When Memory's bodies are stored forms with names, `default` alone does it and this function goes.
fn kind_if_kept<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Option<Name>, D::Error> {
    Ok(Option::<Name>::deserialize(reader).unwrap_or_default())
}

impl Mark {
    fn rank(&self) -> u8 {
        match self {
            Mark::Redacted { .. } => 1,
            Mark::Deleted { .. } => 2,
            Mark::Erased { .. } => 3,
        }
    }
    fn kind(&self) -> Name {
        match self {
            Mark::Redacted { .. } => KIND_REDACTION_MARK,
            Mark::Deleted { .. } => KIND_DELETE_MARK,
            Mark::Erased { .. } => KIND_ERASE_MARK,
        }
    }
    /// The name of the row's kind this mark keeps, where one was kept.
    pub fn kept_kind(&self) -> Option<&Name> {
        match self {
            Mark::Deleted { kind, .. } | Mark::Erased { kind, .. } => kind.as_ref(),
            Mark::Redacted { .. } => None,
        }
    }
    /// This mark with `kept` as its kind, where it keeps none of its own.
    fn keeping(mut self, kept: Option<Name>) -> Mark {
        if let Mark::Deleted { kind, .. } | Mark::Erased { kind, .. } = &mut self {
            *kind = kind.take().or(kept);
        }
        self
    }
    /// True when this mark keeps the row from coming back.
    pub fn keeps_out(&self) -> bool {
        self.rank() >= 2
    }
    /// True when this mark keeps out a row at `row` written at `written` (`None`: a row put from now on, by a move
    /// made here). A delete's mark, and the erase's mark of the row that was ITSELF erased (its `case`), close the
    /// key for good. The erase's mark of a row that only WENT WITH another row's erase (a summary, a link, an index
    /// row) keeps out what was written at or before that erase's moment (`at`, the same on every machine), and not
    /// a row made again after it, once the erase is past its first stage (the lead's ruling of 2 Dec 2026, need
    /// SUM-ERASED-KEY). Nothing of the erased row comes back by it: a source that does not stand is named by no put.
    pub fn keeps_out_at(&self, row: &RowKey, written: Option<Moment>) -> bool {
        match self {
            Mark::Erased { at, case, stage, .. } if case != row && *stage != PresenceState::EraseBegun => written.is_some_and(|written| written <= *at),
            other => other.keeps_out(),
        }
    }
    /// How strong the mark is: a redaction 1, a delete 2, an erase 3. A stronger mark replaces a
    /// weaker one, never the other way (third pass: Replica's merge copied this order).
    pub fn strength(&self) -> u8 {
        self.rank()
    }
}

/// True when a row stands at `row` that was MADE AGAIN after the erase it only went with: the mark there would keep
/// a row out, and does not keep out this one as it was written ([`Mark::keeps_out_at`]). Such a row is read, walked
/// by a later erase or delete, and marked again, as any row that stands.
pub(crate) fn made_again(view: &dyn View, row: &RowKey) -> bool {
    mark_of(view, row).is_some_and(|mark| mark.keeps_out() && view.get(row).is_some_and(|written| !mark.keeps_out_at(row, Some(written.stamp.when))))
}

/// The key of the mark of a row.
pub(crate) fn mark_key(row: &RowKey) -> RowKey {
    RowKey::new(TABLE_MARK, key_bytes(row))
}

/// The key under which the redaction, delete or erase mark of `row` stands, for Replica to find
/// and send marks without knowing their layout (replica-4).
pub fn mark_key_of(row: &RowKey) -> RowKey {
    mark_key(row)
}

/// The key of the archive mark of a row.
pub(crate) fn archive_key(row: &RowKey) -> RowKey {
    RowKey::new(TABLE_ARCHIVED, key_bytes(row))
}

/// The key of the archive mark of `row` (local to one machine), for the same reason as
/// [`mark_key_of`].
pub fn archive_key_of(row: &RowKey) -> RowKey {
    archive_key(row)
}

/// The mark of a row, if one stands.
pub fn mark_of(view: &dyn View, row: &RowKey) -> Option<Mark> {
    view.get(&mark_key(row))?.body::<Mark>()
}

pub(crate) fn mark_row(view: &dyn View, row: &RowKey) -> Option<Row> {
    view.get(&mark_key(row))
}

/// True when the row carries an archive mark on this machine.
pub fn is_archived(view: &dyn View, row: &RowKey) -> bool {
    view.get(&archive_key(row)).is_some()
}

/// The case a row keeps when two erases reach it, whatever order they meet in (fourth pass,
/// mending Replica's third-pass finding): the row's own erase, the one asked for the row itself,
/// over any erase that only reached it, so the asked row's case and its details are never lost;
/// between two erases that only reached it, the one asked for the smaller key, on every machine.
// TRIAL[memory-23]: a row's mark names one case; a row two erases reach keeps its own, else the smaller asked key (Replica's merge keeps only the second half).
pub fn case_kept<'a>(row: &RowKey, a: &'a RowKey, b: &'a RowKey) -> &'a RowKey {
    if a == row || b == row {
        return if b == row { b } else { a };
    }
    if a <= b { a } else { b }
}

/// The draft of a mark, or `None` when it would change nothing or weaken what stands. A mark is
/// never weakened (redacted, then deleted, then erased); the same mark again writes nothing (RP-2:
/// a repeat is taken in once; before the fourth pass it was written again under a new stamp and
/// travelled again). Over an erase mark of the same case an erase mark is written only when its
/// stage is not behind (the stage moves on: the purge, the sweep, a confirmation); over an erase
/// mark of another case, only when [`case_kept`] keeps the new case. The mark sits at the whole of
/// the row's world.
// TRIAL[memory-6]: a mark's place is the whole world of the row, so it reaches every copy of the world and names no facet, relationship or project.
pub(crate) fn mark_draft(view: &dyn View, row: &RowKey, world: Id, mark: &Mark) -> Option<Draft> {
    let old = mark_of(view, row);
    // A delete's and an erase's mark keep the name of the row's kind: as the mark says, else read from the row
    // while it stands, else from the mark this one replaces. So an erase after a delete still knows the kind.
    let kept = || view.get(row).map(|held| held.kind).or_else(|| old.as_ref().and_then(|old| old.kept_kind().cloned()));
    let mark = &mark.clone().keeping(if mark.kept_kind().is_none() { kept() } else { None });
    // Over the mark of a row made again after an erase it only went with, a later erase's mark is written whole:
    // it keeps out every copy written before that later erase.
    if let Some(old) = old.filter(|_| !made_again(view, row)) {
        if &old == mark || old.rank() > mark.rank() {
            return None;
        }
        match (&old, mark) {
            (Mark::Erased { case: held, stage: was, .. }, Mark::Erased { case: new, stage: now, .. }) => {
                let behind = held == new && PresenceState::erase_order(*now) < PresenceState::erase_order(*was);
                if behind || case_kept(row, held, new) != new {
                    return None;
                }
            }
            _ if old.rank() == mark.rank() => return None,
            _ => {}
        }
    }
    Some(crate::stored::draft(mark_key(row), mark.kind(), Place::whole_world(world), mark))
}

/// The mark of a row as a batch: [`mark_draft`]'s draft and, beside a NEW erase mark (none stands at the row in
/// `view`), its row by the bare key ([`erase_marks_at`]), in the one batch, so that no path makes an erase mark
/// without it. `None` where `mark_draft` writes nothing. A mark is kept for good, and so is the row beside it.
pub(crate) fn mark_batch(view: &dyn View, row: &RowKey, world: Id, mark: &Mark) -> Option<Batch> {
    let batch = Batch::new().put(mark_draft(view, row, world, mark)?);
    let new_erase = matches!(mark, Mark::Erased { .. }) && !matches!(mark_of(view, row), Some(Mark::Erased { .. }));
    Some(if new_erase { batch.put(by_key_draft(row, world)) } else { batch })
}

/// The purpose of the digest of an erased row's bare key: the start of the key of the row beside its mark.
pub const PURPOSE_ERASED_KEY: Purpose = Purpose::new("memory.erased_key");

/// The start of the key of every row that stands beside an erase mark of a row whose bare key is `key`: the
/// DIGEST of the key. The name of the row's table follows it, so the erase marks AT one bare key, in whatever
/// table, are one prefix; and the row names nothing of the erased row but its table: the row's key and id stand in
/// its mark alone, as before. (A mark's own key is its row's key in stored form: the table, the length, the key.
/// That order stays, since marks travel and every stored mark is read by it; no prefix of it gives this.)
fn by_key_prefix(key: &[u8]) -> [u8; 33] {
    Id::of(PURPOSE_ERASED_KEY, &[key]).to_stored()
}

/// The row that stands beside the erase mark of `row`.
pub(crate) fn by_key_draft(row: &RowKey, world: Id) -> Draft {
    let key = [&by_key_prefix(&row.key)[..], row.table.as_str().as_bytes()].concat();
    crate::stored::draft(RowKey::new(TABLE_ERASED_BY_KEY, key), KIND_ERASED_BY_KEY, Place::whole_world(world), &true)
}

/// The key of the ONE row that says: every erase mark this machine holds has its row by the bare key. Shorter than
/// the digest that starts every other key of the table, so no prefix of [`by_key_prefix`] gives it.
fn all_by_key() -> RowKey {
    RowKey::new(TABLE_ERASED_BY_KEY, b"all".to_vec())
}

/// True when this machine has written that its rows by the key are all there. False in a vault of before these
/// rows and in a copy made of the marks alone: [`erase_marks_at`] then answers too little, and its caller scans
/// the marks instead, so no mark is missed.
pub(crate) fn erase_marks_all_by_key(view: &dyn View) -> bool {
    view.get(&all_by_key()).is_some()
}

/// The rows that carry an erase mark and whose BARE key is `key`, in whatever table, read from the rows beside
/// the marks: as many rows read as there are such marks, however many marks the vault keeps. Each answer is proved
/// on the mark itself, and handed back with it. Whole only where [`erase_marks_all_by_key`] holds.
pub(crate) fn erase_marks_at(view: &dyn View, key: &[u8]) -> Vec<(RowKey, Mark)> {
    let table_of = |beside: Vec<u8>| Name::parse(std::str::from_utf8(beside.get(33..)?).ok()?).ok();
    let marked = view.scan(&TABLE_ERASED_BY_KEY, &by_key_prefix(key)).into_iter().filter_map(|(beside, _)| Some(RowKey::new(table_of(beside)?, key.to_vec())));
    marked.filter_map(|marked| match mark_of(view, &marked) {
        Some(mark @ Mark::Erased { .. }) => Some((marked, mark)),
        _ => None,
    }).collect()
}

/// The row beside every erase mark `view` holds, and the row that says they are all there (at `world`, any world
/// of the vault). A row that stands is not written again: over a vault whose rows are whole the batch is empty.
/// For the Gate to commit at `open` (a new vault, a vault of before these rows, a copy made of the marks alone) and
/// after any way in that lands a mark of Memory's without one of Memory's moves: until it is committed
/// [`crate::kept_out_by_a_mark`] scans every mark, and after it reads only the marks at the keys a put hangs on.
/// It reads marks only and writes into this one table of Memory's.
pub fn erase_marks_by_key(view: &dyn View, world: Id) -> Batch {
    let all = crate::stored::draft(all_by_key(), KIND_ERASED_BY_KEY, Place::whole_world(world), &true);
    let erased = view.scan(&TABLE_MARK, b"").into_iter().filter(|(_, mark)| matches!(mark.body::<Mark>(), Some(Mark::Erased { .. })));
    let beside = erased.filter_map(|(key, mark)| key_from_bytes(&key).map(|marked| by_key_draft(&marked, mark.place.world)));
    std::iter::once(all).chain(beside).filter(|draft| view.get(&draft.key).is_none()).fold(Batch::new(), Batch::put)
}

/// [`erase_marks_by_key`] in the batch of a move that makes an erase mark, at the world of that mark: nothing once
/// the row that says "all there" stands. So a vault whose every erase was taken by these moves never scans.
pub(crate) fn erase_marks_by_key_once(view: &dyn View, world: Id) -> Batch {
    if erase_marks_all_by_key(view) { Batch::new() } else { erase_marks_by_key(view, world) }
}

/// The world a row sits in, read from the row, else from its mark, else from its lineage row.
pub(crate) fn world_of(view: &dyn View, row: &RowKey) -> Option<Id> {
    if let Some(r) = view.get(row) {
        return Some(r.place.world);
    }
    if let Some(m) = mark_row(view, row) {
        return Some(m.place.world);
    }
    view.get(&crate::lineage::lineage_key(row)).map(|r| r.place.world)
}

/// The case of an erase, read from the mark of the row it was asked for.
pub fn erase_case(view: &dyn View, asked: &RowKey) -> Option<(PresenceState, EraseCase)> {
    match mark_of(view, asked)? {
        // The rows a held case names are bytes a sender may have written (Replica lands an arriving mark as sent):
        // each passes the fence of an asked key before a purge, a sweep or a retiring of keys reads the case.
        Mark::Erased { case, stage, detail: Some(mut detail), .. } if &case == asked => {
            detail.reach.retain(|reached| crate::shapes::is_taken_by_key(&reached.table));
            Some((stage, detail))
        }
        _ => None,
    }
}

/// Where a row stands in its life (table 1.5), worked out from the row, its marks and its lineage.
/// `None` when this machine has never held the row and holds no mark of it.
pub fn presence(view: &dyn View, row: &RowKey) -> Option<PresenceState> {
    match mark_of(view, row) {
        _ if made_again(view, row) => {}
        Some(Mark::Erased { case, stage, .. }) => {
            if &case == row {
                return Some(stage);
            }
            // A row reached by another row's erase stands where that erase stands.
            return Some(erase_case(view, &case).map(|(s, _)| s).unwrap_or(stage));
        }
        Some(Mark::Deleted { .. }) => return Some(PresenceState::Deleted),
        Some(Mark::Redacted { .. }) | None => {}
    }
    view.get(row)?;
    if lineage_of(view, row).is_some_and(|l| l.sealed.is_some()) {
        return Some(PresenceState::Sealed);
    }
    if is_archived(view, row) {
        return Some(PresenceState::Archived);
    }
    Some(PresenceState::Shown)
}

/// The body of an archive mark. The kind stays on one machine (step 3, 1.5: "a local mark. It does
/// not travel as a delete").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveMark {
    pub at: Moment,
}

pub(crate) fn archive_draft(row: &RowKey, place: Place, at: Moment) -> Draft {
    crate::stored::draft(archive_key(row), KIND_ARCHIVE_MARK, place, &ArchiveMark { at })
}

/// The body of the record that this machine swept its old carriers for one erase (third pass).
/// The kind stays on one machine: each machine sweeps its own carriers, and the erase's mark,
/// which travels, cannot say per machine whether it was swept there (TRIAL[memory-20]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweptHere {
    pub at: Moment,
    /// What the Store's scrub could not reach on this machine (freed blocks, snapshots of the file
    /// system, the Owner's own backups of the folder), as the Store names them: the erase's report
    /// says it plainly (card T11). Names of carriers, never content.
    pub left: Vec<String>,
}

/// The key of the record of an erase's sweep on this machine, by the row the erase was asked for.
pub(crate) fn swept_key(asked: &RowKey) -> RowKey {
    RowKey::new(TABLE_ERASE_SWEPT, key_bytes(asked))
}

pub(crate) fn swept_draft(asked: &RowKey, world: Id, at: Moment, left: &[String]) -> Draft {
    crate::stored::draft(swept_key(asked), KIND_ERASE_SWEPT, Place::whole_world(world), &SweptHere { at, left: left.to_vec() })
}

/// The record of this machine's sweep for the erase asked of `asked`, when it has swept.
pub fn swept_record(view: &dyn View, asked: &RowKey) -> Option<SweptHere> {
    view.get(&swept_key(asked))?.body::<SweptHere>()
}

/// True when this machine swept its old carriers for the erase asked of `asked`.
pub fn swept_here(view: &dyn View, asked: &RowKey) -> bool {
    view.get(&swept_key(asked)).is_some()
}
