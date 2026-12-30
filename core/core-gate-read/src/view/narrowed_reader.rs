//! Grant-level sub-place read narrowing (`TRIAL[gate-g3-11]`): represents read Grants that hold
//! over a reach (`Reach::Vault` or `Reach::At(parent)`) EXCEPT one or more narrowed sub-places
//! (`excluded`), evaluated per Grant so a narrowing on Grant A never leaks through Grant A and
//! never suppresses an independent unnarrowed Grant or room/thread/project sight.

use super::{Reader, add_source_worlds, run_sight};
use core_base::fingerprint::Id;
use core_decls::grant::Reach;
use core_memory::SourceMark;
use core_memory::index::IndexedRow;
use core_project::ProjectId;
use core_rows::memory::EntityId;
use core_rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{ReaderRule, Row, RowKey, View};
use core_scope::ScopeValueRules;
use core_scope::reader::{Proved, reader_scope};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

fn default_window() -> Window {
    Window::ALWAYS
}

fn default_exclude_project_descendants() -> bool {
    true
}

/// A positive reach with local sub-place exceptions (a narrowed Grant or an enclosing room
/// shielded by narrower child rooms/private threads). Vault-wide removals are already rejected
/// by Grant at the reach and cannot be stored here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NarrowedGrantSight {
    reach: Reach,
    excluded: Vec<Place>,
    #[serde(default = "default_window")]
    window: Window,
    #[serde(default = "default_exclude_project_descendants")]
    exclude_project_descendants: bool,
}

impl NarrowedGrantSight {
    pub(crate) fn new(reach: Reach, mut excluded: Vec<Place>) -> Option<Self> {
        if excluded.is_empty()
            || matches!(reach, Reach::At(place) if place.is_inside_one_of(&excluded))
        {
            return None;
        }
        excluded.sort_unstable();
        excluded.dedup();
        Some(Self {
            reach,
            excluded,
            window: Window::ALWAYS,
            exclude_project_descendants: true,
        })
    }

    pub(crate) fn new_room_sight(
        place: Place,
        window: Window,
        mut excluded: Vec<Place>,
    ) -> Option<Self> {
        if excluded.is_empty() || place.is_inside_one_of(&excluded) {
            return None;
        }
        excluded.sort_unstable();
        excluded.dedup();
        Some(Self {
            reach: Reach::At(place),
            excluded,
            window,
            exclude_project_descendants: false,
        })
    }

    fn covers_place(&self, place: &Place) -> bool {
        match self.reach {
            Reach::Vault => true,
            Reach::At(outer) => place.is_inside(&outer),
        }
    }

    fn covers_place_at(&self, place: &Place, written: Moment) -> bool {
        self.window.contains(written) && self.covers_place(place)
    }

    fn excludes_place_in(&self, view: Option<&dyn View>, place: &Place) -> bool {
        if place.is_inside_one_of(&self.excluded) {
            return true;
        }
        if !self.exclude_project_descendants {
            return false;
        }
        // Descendants were frozen with this sight. Also walk only this project's
        // live parent links so a newly reparented child still fails closed without
        // scanning every project in the vault.
        if let (Some(view), Axis::One(id)) = (view, place.project) {
            let start = ProjectId(id);
            if let Some(first) = core_project::read_in_force(view, start) {
                if first.place.is_inside_one_of(&self.excluded) {
                    return true;
                }
                if first.seats.parents.is_empty() {
                    return false;
                }
                let mut seen = BTreeSet::from([start]);
                let mut stack = first.seats.parents;
                while let Some(parent) = stack.pop() {
                    if parent == start {
                        return true;
                    }
                    if !seen.insert(parent) {
                        continue;
                    }
                    let Some(in_force) = core_project::read_in_force(view, parent) else {
                        return true;
                    };
                    if in_force.place.is_inside_one_of(&self.excluded) {
                        return true;
                    }
                    stack.extend(in_force.seats.parents);
                }
            }
        }
        false
    }

    fn admits_place_in(&self, view: Option<&dyn View>, place: &Place) -> bool {
        self.covers_place(place) && !self.excludes_place_in(view, place)
    }

    fn admits_place_at_in(&self, view: Option<&dyn View>, place: &Place, written: Moment) -> bool {
        self.window.contains(written) && self.admits_place_in(view, place)
    }

    /// A standalone sight can only express an entire subtree, not a point.
    fn admits_subtree(&self, view: Option<&dyn View>, place: &Place) -> bool {
        self.admits_place_in(view, place)
            && !self.excluded.iter().any(|p| p.stricter(place).is_some())
    }

    /// Widest place inside `self.reach ∩ place` when that overlap is not excluded by `self`.
    pub(crate) fn overlap_with_place(
        &self,
        view: Option<&dyn View>,
        place: &Place,
    ) -> Option<Place> {
        let overlap = match self.reach {
            Reach::Vault => *place,
            Reach::At(outer) => outer.stricter(place)?,
        };
        (!self.excludes_place_in(view, &overlap)).then_some(overlap)
    }
}

/// Non-Owner read scope carrying at least one narrowed read Grant alongside its unnarrowed base
/// `ScopeValue` (from unnarrowed Grants, rooms, private threads, and project seats).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NarrowedReader {
    pub(crate) base: ScopeValue,
    grants: Vec<NarrowedGrantSight>,
}

impl NarrowedReader {
    /// Builds [`Reader::Narrowed`] when `grants` is non-empty, or [`Reader::Value`] otherwise so
    /// an empty-grants [`Reader::Narrowed`] is impossible to construct.
    pub(crate) fn into_reader(base: ScopeValue, grants: Vec<NarrowedGrantSight>) -> Reader {
        if grants.is_empty() {
            Reader::Value(base)
        } else {
            Reader::Narrowed(Box::new(Self { base, grants }))
        }
    }

    pub(crate) fn has_vault_grant(&self) -> bool {
        self.grants.iter().any(|g| matches!(g.reach, Reach::Vault))
    }

    /// Fail-closed projection into a standalone [`ScopeValue`] over `worlds`: keeps every
    /// unnarrowed base sight and adds a Grant sight ONLY for worlds/places that have ZERO
    /// overlapping exclusions.
    pub(crate) fn value_over(&self, worlds: &BTreeSet<Id>) -> ScopeValue {
        let mut sights = self.base.sights.clone();
        for g in &self.grants {
            match g.reach {
                Reach::Vault => {
                    for &w in worlds {
                        let whole = Place::whole_world(w);
                        if g.admits_subtree(None, &whole) {
                            sights.push(Sight {
                                place: whole,
                                window: g.window,
                                floor: level::RESTRICTED,
                            });
                        }
                    }
                }
                Reach::At(place) => {
                    if g.admits_subtree(None, &place) {
                        sights.push(Sight {
                            place,
                            window: g.window,
                            floor: level::RESTRICTED,
                        });
                    }
                }
            }
        }
        reader_scope(self.base.reader, self.base.at, Proved::Sights(&sights))
    }

    /// Fail-closed projection for one specific `place`: includes [`Self::value_over`] over
    /// `place.world`, plus `place` itself if some narrowed Grant admits ALL of `place` with no
    /// overlapping sub-place exclusion.
    pub(crate) fn value_for_place_fail_closed(
        &self,
        view: Option<&dyn View>,
        place: &Place,
    ) -> ScopeValue {
        let mut sights = self.value_over(&BTreeSet::from([place.world])).sights;
        for g in &self.grants {
            if g.admits_subtree(view, place) {
                sights.push(Sight {
                    place: *place,
                    window: g.window,
                    floor: level::RESTRICTED,
                });
            }
        }
        reader_scope(self.base.reader, self.base.at, Proved::Sights(&sights))
    }

    /// Context scope value for core verbs (`BodyOf::Core`) that execute paired with a
    /// [`super::NarrowedView`] enforcing per-Grant exclusions on every read: emits the unnarrowed
    /// reach of each narrowed Grant so core Memory reads at parent/sibling places remain readable
    /// even when invoked at a sub-place admitted by another Grant, while [`super::NarrowedView`]
    /// strictly enforces every Grant's exclusions per row.
    pub(crate) fn value_for_core_context(&self, act_place: &Place) -> ScopeValue {
        let mut sights = self.base.sights.clone();
        for g in &self.grants {
            match g.reach {
                Reach::Vault => sights.push(Sight {
                    place: Place::whole_world(act_place.world),
                    window: g.window,
                    floor: level::RESTRICTED,
                }),
                Reach::At(reach_place) => sights.push(Sight {
                    place: reach_place,
                    window: g.window,
                    floor: level::RESTRICTED,
                }),
            }
        }
        reader_scope(self.base.reader, self.base.at, Proved::Sights(&sights))
    }

    pub(crate) fn admits_place_at_in(
        &self,
        view: Option<&dyn View>,
        place: &Place,
        written: Moment,
        level: u8,
    ) -> bool {
        ScopeValueRules::admits(&self.base, place, written, level)
            || (level <= level::RESTRICTED
                && self
                    .grants
                    .iter()
                    .any(|g| g.admits_place_at_in(view, place, written)))
    }

    fn admits_place_unexcluded_at(&self, place: &Place, written: Moment, level: u8) -> bool {
        ScopeValueRules::admits(&self.base, place, written, level)
            || (level <= level::RESTRICTED
                && self
                    .grants
                    .iter()
                    .any(|g| g.covers_place_at(place, written)))
    }

    /// True when `entity`, any edit/operation of its document, or any lineage source of them is
    /// excluded by Grant sub-place exclusions or cannot be verified (missing entity/level,
    /// unreadable/sealed/unknown lineage). Used by `BodyOf::Core` so a narrowing-excluded edit
    /// withholds the document whole instead of disappearing from `TABLE_DOCUMENT` scans and
    /// reading back as empty text, while non-narrowing checks (such as a sealed edit at an
    /// unexcluded place) remain for `core_memory` to refuse.
    pub(crate) fn narrowing_blocks_document_in(&self, base: &dyn View, entity: EntityId) -> bool {
        let ekey = RowKey::by_id(core_rows::memory::TABLE_ENTITY, entity.0);
        let Some(erow) = base.get(&ekey) else {
            return true;
        };
        let Some(elevel) = core_memory::shapes::level_of(base, &ekey, &erow) else {
            return true;
        };
        let effective = |r: &Row| {
            if elevel == level::SEALED && r.stamp.who == self.base.reader {
                level::PUBLIC
            } else {
                elevel
            }
        };
        let mut checks = vec![(erow.place, erow.stamp.when, effective(&erow))];
        let mut complete = Self::collect_lineage_checks(base, &ekey, &mut checks);
        for (k, edit) in base.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored()) {
            let edit_key = RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k);
            checks.push((edit.place, edit.stamp.when, effective(&edit)));
            complete &= Self::collect_lineage_checks(base, &edit_key, &mut checks);
        }
        !complete || self.narrowing_blocks_checks_in(base, &checks)
    }

    pub(crate) fn admits_place_any_time_in(&self, view: Option<&dyn View>, place: &Place) -> bool {
        self.base.sights.iter().any(|s| place.is_inside(&s.place))
            || self.grants.iter().any(|g| g.admits_place_in(view, place))
    }

    pub(crate) fn admits_whole_place_in(
        &self,
        view: Option<&dyn View>,
        place: &Place,
        level: u8,
    ) -> bool {
        self.base
            .sights
            .iter()
            .any(|s| s.window == Window::ALWAYS && level <= s.floor && place.is_inside(&s.place))
            || (level <= level::RESTRICTED
                && self
                    .grants
                    .iter()
                    .any(|g| g.window == Window::ALWAYS && g.admits_place_in(view, place)))
    }

    pub(crate) fn admits_whole_facet_in(
        &self,
        view: Option<&dyn View>,
        facet: &core_rows::words::Facet,
    ) -> bool {
        self.admits_whole_place_in(view, &facet.ground.1, facet.ground.2)
            && facet
                .sources
                .iter()
                .all(|(p, b)| self.admits_whole_place_in(view, p, *b))
    }

    pub(crate) fn admits_checks(
        &self,
        view: Option<&dyn View>,
        checks: &[(Place, Moment, u8)],
    ) -> bool {
        checks
            .iter()
            .all(|&(p, w, l)| self.admits_place_at_in(view, &p, w, l))
    }

    /// True when Grant sub-place exclusions reject ANY check in `checks`, regardless of whether
    /// another check fails for a non-narrowing reason (such as another world or `level::SEALED`).
    pub(crate) fn narrowing_blocks_checks_in(
        &self,
        base: &dyn View,
        checks: &[(Place, Moment, u8)],
    ) -> bool {
        checks
            .iter()
            .any(|&(p, w, l)| self.narrowing_blocks_place_at_in(base, &p, w, l))
    }

    /// True when Grant sub-place exclusions reject `(place, written, level)`. Capping `level` at
    /// `level::RESTRICTED` ensures a `level::SEALED` row or target entity sitting inside an
    /// excluded sub-place is still blocked by narrowing, while a `level::SEALED` row at an
    /// unexcluded sibling place remains unblocked here so `core_memory` handles its band check.
    pub(crate) fn narrowing_blocks_place_at_in(
        &self,
        base: &dyn View,
        place: &Place,
        written: Moment,
        level: u8,
    ) -> bool {
        let check_level = level.min(level::RESTRICTED);
        self.admits_place_unexcluded_at(place, written, check_level)
            && !self.admits_place_at_in(Some(base), place, written, check_level)
    }

    /// Resolves `self` into a [`ScopeValue`] for an exact conjunction of `(place, written, level)`
    /// checks (e.g., a row plus all its lineage sources, or an entity plus all its document edits
    /// and their sources). If ANY check fails under both `self.base` and every narrowed Grant,
    /// returns [`ScopeValue::nothing`] so an admitted parent place in the same call can never
    /// accidentally admit an excluded child place inside `core_memory`.
    pub(crate) fn scope_for_checks(
        &self,
        view: Option<&dyn View>,
        checks: &[(Place, Moment, u8)],
    ) -> ScopeValue {
        let mut extra_sights: Vec<(Place, Window)> = Vec::new();
        for &(place, written, level) in checks {
            if ScopeValueRules::admits(&self.base, &place, written, level) {
                continue;
            }
            if level <= level::RESTRICTED {
                let mut matched = false;
                for g in &self.grants {
                    if g.admits_place_at_in(view, &place, written) {
                        matched = true;
                        let entry = (place, g.window);
                        if !extra_sights.contains(&entry) {
                            extra_sights.push(entry);
                        }
                    }
                }
                if !matched {
                    return ScopeValue::nothing(self.base.reader, self.base.at);
                }
            } else {
                return ScopeValue::nothing(self.base.reader, self.base.at);
            }
        }
        if extra_sights.is_empty() {
            return self.base.clone();
        }
        let mut sights = self.base.sights.clone();
        for (place, window) in extra_sights {
            sights.push(Sight {
                place,
                window,
                floor: level::RESTRICTED,
            });
        }
        reader_scope(self.base.reader, self.base.at, Proved::Sights(&sights))
    }

    pub(crate) fn scope_for_place_any_time(
        &self,
        view: Option<&dyn View>,
        place: &Place,
    ) -> ScopeValue {
        let matching_windows: Vec<Window> = self
            .grants
            .iter()
            .filter(|g| g.admits_place_in(view, place))
            .map(|g| g.window)
            .collect();
        if matching_windows.is_empty() {
            if self.base.sights.iter().any(|s| place.is_inside(&s.place)) {
                return self.base.clone();
            }
            return ScopeValue::nothing(self.base.reader, self.base.at);
        }
        let mut sights = self.base.sights.clone();
        for window in matching_windows {
            sights.push(Sight {
                place: *place,
                window,
                floor: level::RESTRICTED,
            });
        }
        reader_scope(self.base.reader, self.base.at, Proved::Sights(&sights))
    }

    pub(crate) fn scope_for_overlap_candidates(&self, place: &Place) -> ScopeValue {
        let mut sights = self.base.sights.clone();
        for g in &self.grants {
            if let Some(overlap) = g.overlap_with_place(None, place) {
                sights.push(Sight {
                    place: overlap,
                    window: g.window,
                    floor: level::RESTRICTED,
                });
            }
        }
        reader_scope(self.base.reader, self.base.at, Proved::Sights(&sights))
    }

    fn collect_lineage_checks(
        base: &dyn View,
        key: &RowKey,
        checks: &mut Vec<(Place, Moment, u8)>,
    ) -> bool {
        match core_memory::lineage_held(base, key) {
            core_memory::Held::Ground => true,
            core_memory::Held::Unreadable => false,
            core_memory::Held::Lineage(lin) => {
                let mut complete = lin.sealed.is_none();
                for mark in lin.sources.values() {
                    match mark {
                        SourceMark::Seen {
                            place,
                            written,
                            level,
                        } => checks.push((*place, *written, *level)),
                        SourceMark::Unknown => complete = false,
                    }
                }
                complete
            }
        }
    }

    fn append_claim_target_checks(
        &self,
        base: &dyn View,
        key: &RowKey,
        checks: &mut Vec<(Place, Moment, u8)>,
    ) -> bool {
        let Some((entity, _)) = core_rows::memory::claim_of_key(key) else {
            return true;
        };
        let ekey = core_memory::entity_key(entity);
        let Some(erow) = base.get(&ekey) else {
            return true;
        };
        let Some(elevel) = core_memory::shapes::level_of(base, &ekey, &erow) else {
            return false;
        };
        let effective_elevel = if elevel == level::SEALED && erow.stamp.who == self.base.reader {
            level::PUBLIC
        } else {
            elevel
        };
        checks.push((erow.place, erow.stamp.when, effective_elevel));
        Self::collect_lineage_checks(base, &ekey, checks)
    }

    fn content_row_checks(
        &self,
        base: &dyn View,
        key: &RowKey,
        row: &Row,
    ) -> Option<Vec<(Place, Moment, u8)>> {
        let row_level = core_memory::shapes::level_of(base, key, row)?;
        let effective_level = if row_level == level::SEALED && row.stamp.who == self.base.reader {
            level::PUBLIC
        } else {
            row_level
        };
        let mut checks = vec![(row.place, row.stamp.when, effective_level)];
        if !Self::collect_lineage_checks(base, key, &mut checks) {
            return None;
        }
        if !self.append_claim_target_checks(base, key, &mut checks) {
            return None;
        }
        Some(checks)
    }

    pub(crate) fn value_for_content_row_in(
        &self,
        base: &dyn View,
        key: &RowKey,
        row: &Row,
    ) -> ScopeValue {
        match self.content_row_checks(base, key, row) {
            Some(checks) => self.scope_for_checks(Some(base), &checks),
            None => ScopeValue::nothing(self.base.reader, self.base.at),
        }
    }

    pub(crate) fn admits_content_row_in(&self, base: &dyn View, key: &RowKey, row: &Row) -> bool {
        self.content_row_checks(base, key, row)
            .is_some_and(|checks| self.admits_checks(Some(base), &checks))
    }

    pub(crate) fn narrowing_blocks_content_row_in(
        &self,
        base: &dyn View,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let Some(row_level) = core_memory::shapes::level_of(base, key, row) else {
            return true;
        };
        let effective_level = if row_level == level::SEALED && row.stamp.who == self.base.reader {
            level::PUBLIC
        } else {
            row_level
        };
        let mut checks = vec![(row.place, row.stamp.when, effective_level)];
        let own_complete = Self::collect_lineage_checks(base, key, &mut checks);
        let target_complete = self.append_claim_target_checks(base, key, &mut checks);
        !own_complete || !target_complete || self.narrowing_blocks_checks_in(base, &checks)
    }

    fn document_checks(
        &self,
        base: &dyn View,
        entity: EntityId,
    ) -> Option<Vec<(Place, Moment, u8)>> {
        let ekey = RowKey::by_id(core_rows::memory::TABLE_ENTITY, entity.0);
        let erow = base.get(&ekey)?;
        let elevel = core_memory::shapes::level_of(base, &ekey, &erow)?;
        let effective = |r: &Row| {
            if elevel == level::SEALED && r.stamp.who == self.base.reader {
                level::PUBLIC
            } else {
                elevel
            }
        };
        let mut checks = vec![(erow.place, erow.stamp.when, effective(&erow))];
        if !Self::collect_lineage_checks(base, &ekey, &mut checks) {
            return None;
        }
        for (k, edit) in base.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored()) {
            let edit_key = RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k);
            checks.push((edit.place, edit.stamp.when, effective(&edit)));
            if !Self::collect_lineage_checks(base, &edit_key, &mut checks) {
                return None;
            }
        }
        Some(checks)
    }

    pub(crate) fn value_for_document_in(&self, base: &dyn View, entity: EntityId) -> ScopeValue {
        match self.document_checks(base, entity) {
            Some(checks) => self.scope_for_checks(Some(base), &checks),
            None => ScopeValue::nothing(self.base.reader, self.base.at),
        }
    }

    fn index_entry_checks(
        &self,
        base: &dyn View,
        of: &IndexedRow,
    ) -> Option<Vec<(Place, Moment, u8)>> {
        let mut checks = Vec::with_capacity(1 + of.sources.len());
        checks.push((of.place, of.written, of.level));
        for s in &of.sources {
            match s {
                SourceMark::Seen {
                    place,
                    written,
                    level,
                } => checks.push((*place, *written, *level)),
                SourceMark::Unknown => return None,
            }
        }
        if !self.append_claim_target_checks(base, &of.row, &mut checks) {
            return None;
        }
        Some(checks)
    }

    pub(crate) fn value_for_index_entry_in(&self, base: &dyn View, of: &IndexedRow) -> ScopeValue {
        match self.index_entry_checks(base, of) {
            Some(checks) => self.scope_for_checks(Some(base), &checks),
            None => ScopeValue::nothing(self.base.reader, self.base.at),
        }
    }

    pub(crate) fn admits_index_entry_in(&self, base: &dyn View, of: &IndexedRow) -> bool {
        self.index_entry_checks(base, of)
            .is_some_and(|checks| self.admits_checks(Some(base), &checks))
    }

    pub(crate) fn narrowing_blocks_index_entry_in(&self, base: &dyn View, of: &IndexedRow) -> bool {
        let mut checks = Vec::with_capacity(1 + of.sources.len());
        checks.push((of.place, of.written, of.level));
        let mut complete = true;
        for s in &of.sources {
            match s {
                SourceMark::Seen {
                    place,
                    written,
                    level,
                } => checks.push((*place, *written, *level)),
                SourceMark::Unknown => complete = false,
            }
        }
        let target_complete = self.append_claim_target_checks(base, &of.row, &mut checks);
        !complete || !target_complete || self.narrowing_blocks_checks_in(base, &checks)
    }

    fn plain_row_band(base: &dyn View, rule: ReaderRule, key: &RowKey, row: &Row) -> Option<u8> {
        if key.table == core_scope::TABLE_RELEASE {
            match row.read::<core_scope::placement::ReleaseRecord>() {
                Some(rec) if core_memory::word_band::is_valid_band(rec.target_band) => {
                    Some(rec.target_band)
                }
                _ => None,
            }
        } else {
            match core_memory::word_band::plain_band_of(base, key, row) {
                core_memory::word_band::PlainBand::Stamped(band)
                    if core_memory::word_band::is_valid_band(band) =>
                {
                    if rule.is_undeclared() {
                        Some(band)
                    } else {
                        Some(level::UNSTAMPED.max(band))
                    }
                }
                core_memory::word_band::PlainBand::Unstamped => Some(level::UNSTAMPED),
                _ => None,
            }
        }
    }

    fn plain_row_checks(
        &self,
        base: &dyn View,
        rule: ReaderRule,
        key: &RowKey,
        row: &Row,
    ) -> Option<Vec<(Place, Moment, u8)>> {
        let own_band = Self::plain_row_band(base, rule, key, row)?;
        if own_band == level::SEALED {
            return None;
        }
        let mut checks = vec![(row.place, row.stamp.when, own_band)];
        if matches!(rule, ReaderRule::ReadersOfSources | ReaderRule::Holders)
            && !Self::collect_lineage_checks(base, key, &mut checks)
        {
            return None;
        }
        Some(checks)
    }

    pub(crate) fn value_for_plain_row_in(
        &self,
        base: &dyn View,
        rule: ReaderRule,
        key: &RowKey,
        row: &Row,
    ) -> ScopeValue {
        match self.plain_row_checks(base, rule, key, row) {
            Some(checks) => self.scope_for_checks(Some(base), &checks),
            None => ScopeValue::nothing(self.base.reader, self.base.at),
        }
    }

    pub(crate) fn admits_plain_row_in(
        &self,
        base: &dyn View,
        rule: ReaderRule,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        self.plain_row_checks(base, rule, key, row)
            .is_some_and(|checks| self.admits_checks(Some(base), &checks))
    }

    pub(crate) fn narrowing_blocks_plain_row_in(
        &self,
        base: &dyn View,
        rule: ReaderRule,
        key: &RowKey,
        row: &Row,
    ) -> bool {
        let Some(own_band) = Self::plain_row_band(base, rule, key, row) else {
            return true;
        };
        let mut checks = vec![(row.place, row.stamp.when, own_band)];
        let lineage_complete = !matches!(rule, ReaderRule::ReadersOfSources | ReaderRule::Holders)
            || Self::collect_lineage_checks(base, key, &mut checks);
        !lineage_complete || self.narrowing_blocks_checks_in(base, &checks)
    }

    /// Scope value for checking only a row's own `(place, written, band)` (without requiring its
    /// lineage sources to be admitted), used by `MemoryCalls::sources_seen`.
    pub(crate) fn value_for_own_row_in(
        &self,
        base: &dyn View,
        key: &RowKey,
        row: &Row,
    ) -> ScopeValue {
        let Some(band) = core_memory::shapes::level_of(base, key, row).or_else(|| {
            match core_memory::word_band::plain_band_of(base, key, row) {
                core_memory::word_band::PlainBand::Stamped(b)
                    if core_memory::word_band::is_valid_band(b) =>
                {
                    Some(level::UNSTAMPED.max(b))
                }
                core_memory::word_band::PlainBand::Unstamped => Some(level::UNSTAMPED),
                _ => None,
            }
        }) else {
            return ScopeValue::nothing(self.base.reader, self.base.at);
        };
        let effective_band = if band == level::SEALED && row.stamp.who == self.base.reader {
            level::PUBLIC
        } else {
            band
        };
        let mut checks = vec![(row.place, row.stamp.when, effective_band)];
        if let Some((entity, _)) = core_rows::memory::claim_of_key(key) {
            let ekey = core_memory::entity_key(entity);
            if let Some(erow) = base.get(&ekey) {
                let Some(elevel) = core_memory::shapes::level_of(base, &ekey, &erow) else {
                    return ScopeValue::nothing(self.base.reader, self.base.at);
                };
                let effective_elevel =
                    if elevel == level::SEALED && erow.stamp.who == self.base.reader {
                        level::PUBLIC
                    } else {
                        elevel
                    };
                checks.push((erow.place, erow.stamp.when, effective_elevel));
            }
        }
        self.scope_for_checks(Some(base), &checks)
    }

    pub(crate) fn value_for_row_in(&self, base: &dyn View, key: &RowKey, row: &Row) -> ScopeValue {
        if key.table == core_memory::shapes::TABLE_DOCUMENT {
            return core_memory::keys::entity_of_document_row(key, row)
                .or_else(|| core_memory::keys::entity_of_document_key(key))
                .map_or_else(
                    || ScopeValue::nothing(self.base.reader, self.base.at),
                    |entity| self.value_for_document_in(base, entity),
                );
        }
        if core_memory::shapes::is_content_table(&key.table) {
            return self.value_for_content_row_in(base, key, row);
        }
        if !key.table.is_under(&core_rows::memory::MEMORY) {
            let mut rule = base.kind_of(&row.kind).unwrap_or(ReaderRule::Undeclared);
            if rule.is_undeclared() && core_memory::holders_of(base, key).is_some() {
                rule = ReaderRule::Holders;
            }
            return self.value_for_plain_row_in(base, rule, key, row);
        }
        self.scope_for_checks(Some(base), &[(row.place, row.stamp.when, level::PUBLIC)])
    }
}

impl Reader {
    /// True when this reader carries Grant-level sub-place exclusions.
    pub(crate) fn has_narrowed_grants(&self) -> bool {
        matches!(self, Reader::Narrowed(_))
    }

    /// True when this reader admits `(place, written, level)` using exact per-Grant exclusions.
    pub(crate) fn admits_at_in(
        &self,
        view: Option<&dyn View>,
        place: &Place,
        written: Moment,
        level: u8,
    ) -> bool {
        match self {
            Reader::Everything { .. } => true,
            Reader::EveryWorld { .. } => level <= level::RESTRICTED,
            Reader::Value(v) => ScopeValueRules::admits(v, place, written, level),
            Reader::Narrowed(n) => n.admits_place_at_in(view, place, written, level),
        }
    }

    /// True when this reader has any sight or narrowed Grant admitting `place` (ignoring moment
    /// and band; used for place-cover checks and word-search pre-filtering).
    pub(crate) fn admits_place_any_time_in(&self, view: Option<&dyn View>, place: &Place) -> bool {
        match self {
            Reader::Everything { .. } | Reader::EveryWorld { .. } => true,
            Reader::Value(v) => v.sights.iter().any(|s| place.is_inside(&s.place)),
            Reader::Narrowed(n) => n.admits_place_any_time_in(view, place),
        }
    }

    /// True when this reader sees every document of `facet` whole (`Window::ALWAYS` and band).
    pub(crate) fn admits_whole_facet_in(
        &self,
        view: Option<&dyn View>,
        facet: &core_rows::words::Facet,
    ) -> bool {
        match self {
            Reader::Narrowed(n) => n.admits_whole_facet_in(view, facet),
            _ => {
                let (_, place, _) = &facet.ground;
                let mut worlds = BTreeSet::from([place.world]);
                worlds.extend(facet.sources.iter().map(|(p, _)| p.world));
                core_memory::index::whole_sight(&self.value_over(&worlds), facet)
            }
        }
    }

    /// Fail-closed scope value for one target `place` (for `scope_now`, pack `ActContext`, and
    /// effective-access previews).
    pub(crate) fn value_for_place_fail_closed(
        &self,
        view: Option<&dyn View>,
        place: &Place,
    ) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.value_for_place_fail_closed(view, place),
            _ => self.value_over(&BTreeSet::from([place.world])),
        }
    }

    /// Context scope value for core verbs (`BodyOf::Core`) executed alongside a [`super::NarrowedView`].
    pub(crate) fn value_for_core_context(&self, act_place: &Place) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.value_for_core_context(act_place),
            _ => self.value_over(&BTreeSet::from([act_place.world])),
        }
    }

    /// Scope value for an erase-word visibility check at `place`.
    pub(crate) fn scope_for_place_any_time(
        &self,
        view: Option<&dyn View>,
        place: &Place,
    ) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.scope_for_place_any_time(view, place),
            _ => self.value_over(&BTreeSet::from([place.world])),
        }
    }

    /// Scope value for a conjunction of `(place, written, level)` checks (audience/disclosure
    /// evaluation over served `Shown` rows).
    pub(crate) fn scope_for_shown_checks(
        &self,
        view: Option<&dyn View>,
        worlds: &BTreeSet<Id>,
        checks: &[(Place, Moment, u8)],
        meet_all: bool,
    ) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => {
                if checks.is_empty() {
                    n.value_over(worlds)
                } else if meet_all || n.admits_checks(view, checks) {
                    n.scope_for_checks(view, checks)
                } else {
                    n.value_over(worlds)
                }
            }
            _ => self.value_over(worlds),
        }
    }

    /// Exact space-time scope value of this reader restricted to `overlap` (carrying each base
    /// sight's real window and floor, plus Grant sights only where an unexcluded Grant overlaps
    /// `overlap`), for exact multi-reader intersection in `effective_readers_cover_place_under_sight`.
    pub(crate) fn scope_admitting_place_overlap(
        &self,
        view: Option<&dyn View>,
        overlap: &Place,
    ) -> ScopeValue {
        match self {
            Reader::Everything { reader, at } | Reader::EveryWorld { reader, at } => {
                let sights = [Sight {
                    place: *overlap,
                    window: Window::ALWAYS,
                    floor: level::RESTRICTED,
                }];
                reader_scope(*reader, *at, Proved::Sights(&sights))
            }
            Reader::Value(v) => {
                let sights: Vec<Sight> = v
                    .sights
                    .iter()
                    .filter_map(|s| {
                        s.place.stricter(overlap).map(|narrow| Sight {
                            place: narrow,
                            window: s.window,
                            floor: s.floor,
                        })
                    })
                    .collect();
                reader_scope(v.reader, v.at, Proved::Sights(&sights))
            }
            Reader::Narrowed(n) => {
                let mut sights: Vec<Sight> = n
                    .base
                    .sights
                    .iter()
                    .filter_map(|s| {
                        s.place.stricter(overlap).map(|narrow| Sight {
                            place: narrow,
                            window: s.window,
                            floor: s.floor,
                        })
                    })
                    .collect();
                for g in &n.grants {
                    if let Some(sub) = g.overlap_with_place(view, overlap) {
                        sights.push(Sight {
                            place: sub,
                            window: g.window,
                            floor: level::RESTRICTED,
                        });
                    }
                }
                reader_scope(n.base.reader, n.base.at, Proved::Sights(&sights))
            }
        }
    }

    pub(crate) fn scope_for_overlap_candidates(&self, place: &Place) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.scope_for_overlap_candidates(place),
            _ => self.value_over(&BTreeSet::from([place.world])),
        }
    }

    /// Scope value of this reader for checking only `(key, row)`'s own placement and band.
    pub(crate) fn value_for_own_row_in(
        &self,
        base: &dyn View,
        key: &RowKey,
        row: &Row,
    ) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.value_for_own_row_in(base, key, row),
            _ => {
                let mut worlds = BTreeSet::new();
                if self.over_every_world() {
                    worlds.insert(row.place.world);
                }
                self.value_over(&worlds)
            }
        }
    }

    /// Scope value of this reader for one row `(key, row)` in `base`.
    pub(crate) fn value_for_row_in(&self, base: &dyn View, key: &RowKey, row: &Row) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.value_for_row_in(base, key, row),
            _ => {
                let mut worlds = BTreeSet::new();
                if self.over_every_world() {
                    worlds.insert(row.place.world);
                    add_source_worlds(base, key, &mut worlds);
                }
                self.value_over(&worlds)
            }
        }
    }

    /// Scope value of this reader for one plain row `(key, row)` under `rule` in `base`.
    pub(crate) fn value_for_plain_row_in(
        &self,
        base: &dyn View,
        rule: ReaderRule,
        key: &RowKey,
        row: &Row,
    ) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.value_for_plain_row_in(base, rule, key, row),
            _ => {
                let mut worlds = BTreeSet::new();
                if self.over_every_world() {
                    worlds.insert(row.place.world);
                    add_source_worlds(base, key, &mut worlds);
                }
                self.value_over(&worlds)
            }
        }
    }

    /// Scope value of this reader for an entity's document in `base`.
    pub(crate) fn value_for_document_in(&self, base: &dyn View, entity: EntityId) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.value_for_document_in(base, entity),
            _ => {
                let worlds = run_sight::worlds_of_document(base, self.over_every_world(), entity);
                self.value_over(&worlds)
            }
        }
    }

    /// Scope value of this reader for one index entry `of` in `base`.
    pub(crate) fn value_for_index_entry_in(&self, base: &dyn View, of: &IndexedRow) -> ScopeValue {
        match self {
            Reader::Narrowed(n) => n.value_for_index_entry_in(base, of),
            _ => {
                let mut worlds = BTreeSet::new();
                if self.over_every_world() {
                    worlds.insert(of.place.world);
                    worlds.extend(of.sources.iter().filter_map(|source| match source {
                        SourceMark::Seen { place, .. } => Some(place.world),
                        SourceMark::Unknown => None,
                    }));
                }
                self.value_over(&worlds)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_project::{InForce, ProjectState, Seats, Slice};
    use core_rows::store::{Batch, Change, Draft, Stamp};
    use core_store::Store;

    const P: Purpose = Purpose::new("test.gate.narrowed_reader");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    #[test]
    fn narrowed_room_sight_preserves_window_and_ignores_project_dag_exclusions() {
        let w_a = Place::whole_world(id("w-a"));
        let sub_outer = Place {
            facet: Axis::One(id("sub-outer")),
            ..w_a
        };
        let proj_p1 = ProjectId(id("proj-p1"));
        let proj_p2 = ProjectId(id("proj-p2"));
        let p1_place = Place {
            project: Axis::One(proj_p1.0),
            ..w_a
        };
        let p2_place = Place {
            project: Axis::One(proj_p2.0),
            ..w_a
        };

        let bounded = Window {
            from: Some(Moment(20)),
            until: Some(Moment(40)),
        };
        assert!(NarrowedGrantSight::new_room_sight(w_a, bounded, vec![]).is_none());
        assert!(NarrowedGrantSight::new_room_sight(w_a, bounded, vec![w_a]).is_none());

        let room_sight =
            NarrowedGrantSight::new_room_sight(w_a, bounded, vec![p1_place]).expect("room sight");
        let base = ScopeValue::nothing(id("bob"), Moment(100));
        let reader = NarrowedReader::into_reader(base.clone(), vec![room_sight.clone()]);
        let Reader::Narrowed(ref nr) = reader else {
            panic!("expected Reader::Narrowed");
        };

        // Never treated as a Vault Grant.
        assert!(!nr.has_vault_grant());

        // Window bounds enforced on admits_place_at_in, admits_whole_place_in, fail-closed,
        // core context, checks, any-time, and overlap projections.
        assert!(!nr.admits_place_at_in(None, &sub_outer, Moment(19), level::PUBLIC));
        assert!(nr.admits_place_at_in(None, &sub_outer, Moment(20), level::PUBLIC));
        assert!(nr.admits_place_at_in(None, &sub_outer, Moment(39), level::PUBLIC));
        assert!(!nr.admits_place_at_in(None, &sub_outer, Moment(40), level::PUBLIC));
        assert!(!nr.admits_place_at_in(None, &p1_place, Moment(30), level::PUBLIC));

        assert!(!nr.admits_whole_place_in(None, &sub_outer, level::PUBLIC));
        let always_room = NarrowedGrantSight::new_room_sight(w_a, Window::ALWAYS, vec![p1_place])
            .expect("always room sight");
        let Reader::Narrowed(ref nr_always) =
            NarrowedReader::into_reader(base.clone(), vec![always_room])
        else {
            panic!("expected Reader::Narrowed");
        };
        assert!(nr_always.admits_whole_place_in(None, &sub_outer, level::PUBLIC));
        assert!(!nr_always.admits_whole_place_in(None, &p1_place, level::PUBLIC));

        assert!(
            nr.value_for_place_fail_closed(None, &sub_outer)
                .sights
                .is_empty(),
            "sub_outer overlaps excluded p1_place on the project axis so fail-closed must withhold its subtree"
        );
        let fc_p2 = nr.value_for_place_fail_closed(None, &p2_place);
        assert_eq!(fc_p2.sights.len(), 1);
        assert_eq!(fc_p2.sights[0].place, p2_place);
        assert_eq!(fc_p2.sights[0].window, bounded);
        assert!(nr.value_for_place_fail_closed(None, &w_a).sights.is_empty());
        assert!(
            nr.value_for_place_fail_closed(None, &p1_place)
                .sights
                .is_empty()
        );

        let core_ctx = nr.value_for_core_context(&sub_outer);
        assert_eq!(core_ctx.sights.len(), 1);
        assert_eq!(core_ctx.sights[0].window, bounded);

        let ok_checks = nr.scope_for_checks(None, &[(sub_outer, Moment(30), level::PUBLIC)]);
        assert_eq!(ok_checks.sights.len(), 1);
        assert_eq!(ok_checks.sights[0].window, bounded);
        assert!(
            nr.scope_for_checks(None, &[(sub_outer, Moment(19), level::PUBLIC)])
                .sights
                .is_empty()
        );
        assert!(
            nr.scope_for_checks(None, &[(sub_outer, Moment(40), level::PUBLIC)])
                .sights
                .is_empty()
        );
        assert!(
            nr.scope_for_checks(None, &[(p1_place, Moment(30), level::PUBLIC)])
                .sights
                .is_empty()
        );

        let any_time = nr.scope_for_place_any_time(None, &sub_outer);
        assert_eq!(any_time.sights.len(), 1);
        assert_eq!(any_time.sights[0].window, bounded);
        assert!(
            nr.scope_for_place_any_time(None, &p1_place)
                .sights
                .is_empty()
        );

        let cand = nr.scope_for_overlap_candidates(&sub_outer);
        assert_eq!(cand.sights.len(), 1);
        assert_eq!(cand.sights[0].window, bounded);
        let overlap = reader.scope_admitting_place_overlap(None, &sub_outer);
        assert_eq!(overlap.sights.len(), 1);
        assert_eq!(overlap.sights[0].window, bounded);
        assert!(
            reader
                .scope_admitting_place_overlap(None, &p1_place)
                .sights
                .is_empty()
        );

        // Postcard roundtrip preserves both `window` and `exclude_project_descendants`.
        let encoded = postcard::to_allocvec(&room_sight).expect("encode room sight");
        let decoded: NarrowedGrantSight =
            postcard::from_bytes(&encoded).expect("decode room sight");
        assert_eq!(decoded, room_sight);

        // Project DAG inheritance: Grant narrowing excludes DAG child `proj_p2` when parent
        // `proj_p1` is excluded; room sight (`exclude_project_descendants == false`) does not.
        let (store, mut write) = Store::open_in_memory();
        let empty_digest = core_project::revision::folded_digest(&BTreeSet::new());
        let make_in_force = |project: ProjectId, place: Place, parents: Vec<ProjectId>| InForce {
            project,
            state: ProjectState::Started,
            head: None,
            seats: Seats {
                lead: None,
                board: Vec::new(),
                members: Vec::new(),
                parents,
            },
            goal: None,
            home_room: id("room"),
            place,
            slice: Slice::whole(),
            fork: None,
            folded: empty_digest,
            quarantined: Vec::new(),
            held_aside: Vec::new(),
        };
        let stamp = Stamp {
            who: id("ann"),
            when: Moment(10),
            basis: id("dag-setup"),
            machine: id("this machine"),
        };
        write
            .apply(Change::from_batch(
                Batch::new()
                    .put(Draft::of(
                        core_project::read::in_force_key(proj_p1),
                        core_project::KIND_IN_FORCE,
                        p1_place,
                        &make_in_force(proj_p1, p1_place, Vec::new()),
                    ))
                    .put(Draft::of(
                        core_project::read::in_force_key(proj_p2),
                        core_project::KIND_IN_FORCE,
                        p2_place,
                        &make_in_force(proj_p2, p2_place, vec![proj_p1]),
                    )),
                &stamp,
            ))
            .expect("projects land");
        let snap = store.snapshot();

        let grant_sight =
            NarrowedGrantSight::new(Reach::At(w_a), vec![p1_place]).expect("grant sight");
        let Reader::Narrowed(ref nr_grant) = NarrowedReader::into_reader(base, vec![grant_sight])
        else {
            panic!("expected Reader::Narrowed");
        };
        assert!(
            !nr_grant.admits_place_at_in(Some(&snap), &p2_place, Moment(30), level::PUBLIC),
            "Grant narrowing must still exclude project-DAG descendants"
        );
        assert!(
            nr.admits_place_at_in(Some(&snap), &p2_place, Moment(30), level::PUBLIC),
            "room sight must match strictly by Place::is_inside_one_of without project-DAG exclusion"
        );
        assert!(
            !nr.admits_place_at_in(Some(&snap), &p1_place, Moment(30), level::PUBLIC),
            "room sight still excludes p1_place itself"
        );
    }
}
