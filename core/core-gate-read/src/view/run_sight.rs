//! Restrictive negative sight filter carried into [`super::NarrowedView`] for acts executing
//! under an active [`core_pack_api::carry::RunCut`].
//!
//! This filter ONLY narrows: a row, source, document, index entry, word facet, reading, or
//! `callers_value` is admitted only when BOTH the ordinary live view rules AND every layer of this
//! [`RunSight`] admit it. Plain runs without a cut attach no `RunSight` and keep the old path
//! unchanged.

use super::case_sources::{CaseSourcesFilter, EffectiveCaseExclusion};
use super::{BodyOf, MEMORY, Reader, add_source_worlds, erase_word_seen};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::SourceMark;
use core_memory::index::{INDEX_PREFIX, INDEX_TABLES, IndexedRow, TABLE_ORDER, TABLE_ORDER_ROW};
use core_pack::Tables;
use core_rows::memory::{EntityId, TABLE_ENTITY};
use core_rows::scope::{Moment, Place, ScopeValue, Sight};
use core_rows::store::{Row, RowKey, View};
use core_scope::ScopeValueRules;
use core_store::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Launch-time frozen reader capabilities for one holder (starter or agent) in one launch layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenReader {
    pub kind: FrozenReaderKind,
    /// Room and private-thread rosters where this holder held membership at launch:
    /// `(roster_row_id, roster_place, sights_of_holder_at_launch)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roster_sights: Vec<(Id, Place, Vec<Sight>)>,
}

/// Serializable counterpart of [`Reader`], frozen at launch time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrozenReaderKind {
    Everything { reader: Id, at: Moment },
    EveryWorld { reader: Id, at: Moment },
    Value(ScopeValue),
}

impl FrozenReader {
    /// Converts a live [`Reader`] (computed at launch) and its launch-time room/thread roster
    /// sights into a serializable [`FrozenReader`].
    pub fn from_reader(reader: &Reader, roster_sights: Vec<(Id, Place, Vec<Sight>)>) -> Self {
        let kind = match reader {
            Reader::Everything { reader, at } => FrozenReaderKind::Everything {
                reader: *reader,
                at: *at,
            },
            Reader::EveryWorld { reader, at } => FrozenReaderKind::EveryWorld {
                reader: *reader,
                at: *at,
            },
            Reader::Value(v) => FrozenReaderKind::Value(v.clone()),
        };
        FrozenReader {
            kind,
            roster_sights,
        }
    }

    /// Reconstructs the [`Reader`] for scope evaluation.
    pub fn as_reader(&self) -> Reader {
        match &self.kind {
            FrozenReaderKind::Everything { reader, at } => Reader::Everything {
                reader: *reader,
                at: *at,
            },
            FrozenReaderKind::EveryWorld { reader, at } => Reader::EveryWorld {
                reader: *reader,
                at: *at,
            },
            FrozenReaderKind::Value(v) => Reader::Value(v.clone()),
        }
    }

    pub fn is_owner(&self) -> bool {
        matches!(self.kind, FrozenReaderKind::Everything { .. })
    }

    pub fn over_every_world(&self) -> bool {
        matches!(
            self.kind,
            FrozenReaderKind::Everything { .. } | FrozenReaderKind::EveryWorld { .. }
        )
    }

    pub fn value_over(&self, worlds: &BTreeSet<Id>) -> ScopeValue {
        self.as_reader().value_over(worlds)
    }

    /// Checks whether a row's `readers` roster terms and kept-table rosters were ALREADY satisfied
    /// at launch (preventing post-launch room/thread additions from opening hidden rows).
    pub(crate) fn admits_rosters(&self, base: &Snapshot, key: &RowKey, row: &Row) -> bool {
        if self.is_owner() {
            return true;
        }
        if let Some(readers) = &row.readers {
            for roster_id in readers.rosters() {
                if !self.roster_id_admits(roster_id, &row.place, row.stamp.when) {
                    return false;
                }
            }
        }
        if core_rows::conversation::KEPT_TABLES.contains(&key.table)
            && !self.kept_place_admits(base, &row.place, row.stamp.when)
        {
            return false;
        }
        true
    }

    fn roster_id_admits(&self, roster_id: Id, place: &Place, when: Moment) -> bool {
        self.roster_sights.iter().any(|(id, _, sights)| {
            *id == roster_id
                && sights
                    .iter()
                    .any(|s| place.is_inside(&s.place) && s.window.contains(when))
        })
    }

    /// Every live room or thread roster currently holding `place` must also have admitted this
    /// holder at launch (if a roster existed or was joined after launch, fail closed).
    fn kept_place_admits(&self, base: &Snapshot, place: &Place, when: Moment) -> bool {
        let mut held_by_any = false;
        for (k, r) in base
            .scan(&core_scope::TABLE_ROOM, b"")
            .into_iter()
            .chain(base.scan(&core_scope::TABLE_THREAD, b""))
        {
            if !place.is_inside(&r.place) {
                continue;
            }
            held_by_any = true;
            let Some(roster_id) = Id::from_stored(&k) else {
                return false;
            };
            if !self.roster_id_admits(roster_id, place, when) {
                return false;
            }
        }
        let _ = held_by_any;
        true
    }
}

/// Negative sight filter attached to a [`super::NarrowedView`] under an active run cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSight {
    /// Explicit place union from the effective run cut (`None` = no place cut, `Some(empty)` = none).
    pub places: Option<BTreeSet<Place>>,
    /// Frozen launch-time readers across all launch layers (starter & agent per layer).
    pub frozen_readers: Vec<FrozenReader>,
    /// Incarnation id for cache partitioning / isolation.
    pub incarnation: Id,
    /// Optional writer-run sealed-source negative filter evaluated against every snapshot.
    pub case_sources: Option<CaseSourcesFilter>,
}

impl RunSight {
    /// True when `place` sits inside the explicit place union (using `Place::is_inside` on all axes).
    pub fn admits_place(&self, place: &Place) -> bool {
        self.places
            .as_ref()
            .is_none_or(|allowed| allowed.iter().any(|outer| place.is_inside(outer)))
    }

    /// Top-level gate called from [`super::NarrowedView::gives`] BEFORE any row is served
    /// (covering core, own plain kinds, heard plain kinds, memory, side rows, documents, indexes,
    /// and transitive originals of derived content).
    pub(crate) fn admits_row(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        if excl.is_some_and(|e| e.blocks_row(body, key, Some(row))) {
            return false;
        }
        if key.table == core_memory::shapes::TABLE_DOCUMENT {
            return self.admits_place(&row.place)
                && core_memory::keys::entity_of_document_key(key)
                    .is_some_and(|entity| self.admits_document(base, tables, body, entity, excl));
        }
        if is_side_table(&key.table) {
            return self.admits_side_row(base, tables, body, key, row, excl);
        }
        if key.table.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(&key.table) {
            return self.admits_index_row(base, tables, body, key, row, excl);
        }
        if !self.admits_place(&row.place) {
            return false;
        }
        if !self.admits_lineage(base, tables, key, excl) {
            return false;
        }
        if key.table == TABLE_ENTITY
            && excl.is_some_and(EffectiveCaseExclusion::has_any_exclusion)
            && let Some(entity_id) = Id::from_stored(&key.key).map(EntityId)
            && !self.admits_document_edits(base, tables, body, entity_id, excl)
        {
            return false;
        }
        self.admits_row_for_frozen_readers(base, tables, body, key, row)
    }

    /// Negative filter for archived rows read through `memory_door::ActMemory::archived_of_own_kind`.
    pub(crate) fn admits_archived(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        if excl.is_some_and(|e| e.blocks_row(body, key, Some(row))) {
            return false;
        }
        if !self.admits_place(&row.place) || !self.admits_lineage(base, tables, key, excl) {
            return false;
        }
        self.frozen_readers.iter().all(|fr| {
            let scope = fr.value_over(&worlds_of_row(base, fr.over_every_world(), key, row));
            core_memory::read::read_row_ignoring_archive(base, &scope, key).is_some()
                && fr.admits_rosters(base, key, row)
        })
    }

    /// Negative filter for archived documents read through `memory_door::ActMemory::read_archived_document`.
    pub(crate) fn admits_archived_document(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        entity: EntityId,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        let ekey = core_memory::entity_key(entity);
        let Some(erow) = base.get(&ekey) else {
            return false;
        };
        if !self.admits_archived(base, tables, body, &ekey, &erow, excl) {
            return false;
        }
        if !self.admits_document_edits(base, tables, body, entity, excl) {
            return false;
        }
        self.frozen_readers.iter().all(|fr| {
            let scope = fr.value_over(&worlds_of_document(base, fr.over_every_world(), entity));
            core_memory::read::read_document_ignoring_archive(base, &scope, entity).is_some()
        })
    }

    /// Negative filter for documents (entity + every edit/text-op row + all sources + frozen readers).
    pub(crate) fn admits_document(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        entity: EntityId,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        let ekey = RowKey::by_id(TABLE_ENTITY, entity.0);
        let Some(erow) = base.get(&ekey) else {
            return false;
        };
        if excl.is_some_and(|e| e.blocks_row(body, &ekey, Some(&erow))) {
            return false;
        }
        if !self.admits_place(&erow.place) || !self.admits_lineage(base, tables, &ekey, excl) {
            return false;
        }
        if !self.admits_document_edits(base, tables, body, entity, excl) {
            return false;
        }
        self.frozen_readers.iter().all(|fr| {
            let scope = fr.value_over(&worlds_of_document(base, fr.over_every_world(), entity));
            core_memory::read_document_by_one_reader(base, &scope, entity).is_some()
                && fr.admits_rosters(base, &ekey, &erow)
        })
    }

    /// Negative filter for word-index facets (`NarrowedView::whole_word_facet`).
    pub(crate) fn admits_word_facet(
        &self,
        facet: &core_rows::words::Facet,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        if excl.is_some_and(EffectiveCaseExclusion::has_any_exclusion) {
            return false;
        }
        let (_, place, _) = &facet.ground;
        if !self.admits_place(place) || !facet.sources.iter().all(|(p, _)| self.admits_place(p)) {
            return false;
        }
        let mut worlds = BTreeSet::from([place.world]);
        worlds.extend(facet.sources.iter().map(|(p, _)| p.world));
        self.frozen_readers
            .iter()
            .all(|fr| core_memory::index::whole_sight(&fr.value_over(&worlds), facet))
    }

    /// Negative filter for `NarrowedView::sees_reading`.
    pub(crate) fn admits_reading(&self, place: &Place, at: Moment, band: u8) -> bool {
        if !self.admits_place(&place) {
            return false;
        }
        let worlds = BTreeSet::from([place.world]);
        self.frozen_readers
            .iter()
            .all(|fr| ScopeValueRules::admits(&fr.value_over(&worlds), place, at, band))
    }

    /// Negative filter for `NarrowedView::erase_word_seen`.
    pub(crate) fn admits_erase_word(
        &self,
        pack: &Name,
        kind: Option<&Name>,
        place: &Place,
    ) -> bool {
        if !self.admits_place(&place) {
            return false;
        }
        let readers: Vec<Reader> = self
            .frozen_readers
            .iter()
            .map(FrozenReader::as_reader)
            .collect();
        readers.is_empty() || erase_word_seen(&readers, pack, kind, place)
    }

    /// Intersects a `ScopeValue` (for `View::callers_value`) with the frozen readers and the
    /// explicit place union so no core write or check can exceed the cut.
    pub(crate) fn narrow_scope(&self, scope: ScopeValue, worlds: &BTreeSet<Id>) -> ScopeValue {
        let frozen: Vec<ScopeValue> = self
            .frozen_readers
            .iter()
            .map(|fr| fr.value_over(worlds))
            .collect();
        let met = if frozen.is_empty() {
            scope
        } else {
            core_scope::reader::met_into_one(&scope, &frozen)
        };
        let Some(allowed) = &self.places else {
            return met;
        };
        let mut narrowed_sights = Vec::new();
        for sight in met.sights {
            for place in allowed {
                if let Some(inter) = sight.place.stricter(place) {
                    narrowed_sights.push(Sight {
                        place: inter,
                        window: sight.window,
                        floor: sight.floor,
                    });
                }
            }
        }
        ScopeValue {
            sights: narrowed_sights,
            ..met
        }
    }

    fn admits_document_edits(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        entity: EntityId,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        for (k, edit) in base.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored()) {
            if !self.admits_place(&edit.place) {
                return false;
            }
            let edit_key = RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k);
            if excl.is_some_and(|e| e.blocks_row(body, &edit_key, Some(&edit))) {
                return false;
            }
            if !self.admits_lineage(base, tables, &edit_key, excl) {
                return false;
            }
        }
        true
    }

    fn admits_side_row(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        let Some(about) = core_memory::keys::row_of_side_key(key) else {
            return false;
        };
        if excl.is_some_and(|e| e.blocks_source_key(&about)) {
            return false;
        }
        if let Some(about_row) = base.get(&about) {
            return self.admits_place(&row.place)
                && self.admits_row(base, tables, body, &about, &about_row, excl);
        }
        key.table == core_memory::shapes::TABLE_MARK
            && about.table == core_memory::shapes::TABLE_DOCUMENT
            && self.admits_place(&row.place)
            && core_memory::keys::entity_of_document_key(&about)
                .is_some_and(|entity| self.admits_document(base, tables, body, entity, excl))
    }

    fn admits_index_row(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        let Some(of) = core_memory::index::entry_of(key, row) else {
            return false;
        };
        if key.table == TABLE_ORDER || key.table == TABLE_ORDER_ROW {
            return base.get(&of.row).is_some_and(|about_row| {
                self.admits_row(base, tables, body, &of.row, &about_row, excl)
            });
        }
        self.admits_index_entry(base, tables, body, &of, excl)
    }

    fn admits_index_entry(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        of: &IndexedRow,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        if let Some(e) = excl {
            let about = base.get(&of.row);
            if e.blocks_row(body, &of.row, about.as_ref()) {
                return false;
            }
            if !admits_lineage_exclusions(base, &of.row, e) {
                return false;
            }
            if of.row.table == TABLE_ENTITY
                && let Some(entity_id) = Id::from_stored(&of.row.key).map(EntityId)
                && !self.admits_document_edits(base, tables, body, entity_id, Some(e))
            {
                return false;
            }
        }
        if !self.admits_place(&of.place) {
            return false;
        }
        for source in &of.sources {
            match source {
                SourceMark::Seen { place, .. } => {
                    if !self.admits_place(&place) {
                        return false;
                    }
                }
                SourceMark::Unknown => return false,
            }
        }
        let mut worlds = BTreeSet::from([of.place.world]);
        worlds.extend(of.sources.iter().filter_map(|s| match s {
            SourceMark::Seen { place, .. } => Some(place.world),
            SourceMark::Unknown => None,
        }));
        let lineage = core_memory::lineage_held(base, &of.row);
        let names_kept = core_memory::kept_readers::names_kept(&of.row, &lineage);
        self.frozen_readers.iter().all(|fr| {
            let scope = fr.value_over(&worlds);
            if !of.admitted(&scope) {
                return false;
            }
            if !names_kept {
                return true;
            }
            base.get(&of.row)
                .is_some_and(|about| fr.admits_rosters(base, &of.row, &about))
        })
    }

    fn admits_lineage(
        &self,
        base: &Snapshot,
        tables: &Tables,
        key: &RowKey,
        excl: Option<&EffectiveCaseExclusion>,
    ) -> bool {
        if let Some(e) = excl
            && !admits_lineage_exclusions(base, key, e)
        {
            return false;
        }
        match core_memory::lineage_held(base, key) {
            core_memory::Held::Unreadable => false,
            core_memory::Held::Ground => true,
            core_memory::Held::Lineage(lineage) => lineage.sources.iter().all(|(src, mark)| {
                let SourceMark::Seen {
                    place,
                    written,
                    level,
                } = mark
                else {
                    return false;
                };
                if !self.admits_place(&place) {
                    return false;
                }
                self.admits_source_mark(base, tables, src, place, *written, *level)
            }),
        }
    }

    fn admits_source_mark(
        &self,
        base: &Snapshot,
        tables: &Tables,
        src: &RowKey,
        place: &Place,
        written: Moment,
        level: u8,
    ) -> bool {
        if !source_needs_scope_check(base, tables, src) {
            return true;
        }
        let worlds = BTreeSet::from([place.world]);
        self.frozen_readers.iter().all(|fr| {
            let scope = fr.value_over(&worlds);
            if !ScopeValueRules::admits(&scope, place, written, level) {
                return false;
            }
            if let Some(src_row) = base.get(src) {
                if !fr.admits_rosters(base, src, &src_row) {
                    return false;
                }
            } else if core_rows::conversation::KEPT_TABLES.contains(&src.table)
                && !fr.is_owner()
                && !fr.kept_place_admits(base, place, written)
            {
                return false;
            }
            true
        })
    }

    fn admits_row_for_frozen_readers(
        &self,
        base: &Snapshot,
        tables: &Tables,
        body: &BodyOf,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        if self.frozen_readers.is_empty() {
            return true;
        }
        if key.table.is_under(&MEMORY) {
            return self.frozen_readers.iter().all(|fr| {
                let scope = fr.value_over(&worlds_of_row(base, fr.over_every_world(), key, row));
                core_memory::read_row_by_one_reader(base, &scope, key).is_some()
                    && fr.admits_rosters(base, key, row)
            });
        }
        if row.readers.is_some()
            && !self.frozen_readers.iter().all(|fr| {
                let scope = fr.value_over(&worlds_of_row(base, fr.over_every_world(), key, row));
                core_memory::readers_field_admits(base, &scope, row)
                    && fr.admits_rosters(base, key, row)
            })
        {
            return false;
        }
        let _ = body;
        if let Some(kind) = tables.kinds.get(&row.kind)
            && !kind.readers.is_undeclared()
        {
            let values: Vec<ScopeValue> = self
                .frozen_readers
                .iter()
                .map(|fr| fr.value_over(&worlds_of_row(base, fr.over_every_world(), key, row)))
                .collect();
            return core_memory::plain_row_shown_to(base, kind, key, row, &values)
                && self
                    .frozen_readers
                    .iter()
                    .all(|fr| fr.admits_rosters(base, key, row));
        }
        true
    }
}

fn admits_lineage_exclusions(
    base: &Snapshot,
    root: &RowKey,
    excl: &EffectiveCaseExclusion,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut stack = vec![root.clone()];
    while let Some(key) = stack.pop() {
        if !visited.insert(key.clone()) {
            continue;
        }
        match core_memory::lineage_held(base, &key) {
            core_memory::Held::Unreadable => return false,
            core_memory::Held::Ground => {}
            core_memory::Held::Lineage(lineage) => {
                for src in lineage.sources.keys() {
                    if excl.blocks_source_row(base, src) {
                        return false;
                    }
                    if !visited.contains(src) {
                        stack.push(src.clone());
                    }
                }
            }
        }
    }
    true
}

fn is_side_table(table: &Name) -> bool {
    *table == core_memory::shapes::TABLE_LINEAGE
        || *table == core_memory::shapes::TABLE_MARK
        || *table == core_memory::shapes::TABLE_ARCHIVED
}

fn source_needs_scope_check(base: &Snapshot, tables: &Tables, src: &RowKey) -> bool {
    if src.table.is_under(&MEMORY) {
        return true;
    }
    let Some(row) = base.get(src) else {
        return true;
    };
    if row.readers.is_some() {
        return true;
    }
    tables
        .kinds
        .get(&row.kind)
        .is_some_and(|kind| !kind.readers.is_undeclared())
}

fn worlds_of_row(base: &Snapshot, every_world: bool, key: &RowKey, row: &Row) -> BTreeSet<Id> {
    let mut worlds = BTreeSet::new();
    if every_world {
        worlds.insert(row.place.world);
        add_source_worlds(base, key, &mut worlds);
    }
    worlds
}

/// The worlds the document of `entity` speaks of: the entity's, each of its rows', and those of all their sources.
pub(super) fn worlds_of_document(
    base: &dyn View,
    every_world: bool,
    entity: EntityId,
) -> BTreeSet<Id> {
    let mut worlds = BTreeSet::new();
    if every_world {
        let ekey = RowKey::by_id(TABLE_ENTITY, entity.0);
        if let Some(row) = base.get(&ekey) {
            worlds.insert(row.place.world);
            add_source_worlds(base, &ekey, &mut worlds);
        }
        for (k, edit) in base.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored()) {
            worlds.insert(edit.place.world);
            add_source_worlds(
                base,
                &RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k),
                &mut worlds,
            );
        }
    }
    worlds
}
