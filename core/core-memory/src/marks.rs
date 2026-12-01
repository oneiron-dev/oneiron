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
    KIND_ARCHIVE_MARK, KIND_DELETE_MARK, KIND_ERASE_MARK, KIND_ERASE_SWEPT, KIND_REDACTION_MARK, TABLE_ARCHIVED,
    TABLE_ERASE_SWEPT, TABLE_MARK, key_bytes,
};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Draft, Row, RowKey, View};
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
    /// How strong the mark is: a redaction 1, a delete 2, an erase 3. A stronger mark replaces a
    /// weaker one, never the other way (third pass: Replica's merge copied this order).
    pub fn strength(&self) -> u8 {
        self.rank()
    }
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
    if let Some(old) = old {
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
        Mark::Erased { case, stage, detail: Some(detail), .. } if &case == asked => Some((stage, detail)),
        _ => None,
    }
}

/// Where a row stands in its life (table 1.5), worked out from the row, its marks and its lineage.
/// `None` when this machine has never held the row and holds no mark of it.
pub fn presence(view: &dyn View, row: &RowKey) -> Option<PresenceState> {
    match mark_of(view, row) {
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
