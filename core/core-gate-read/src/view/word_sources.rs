//! Revision-exact source-group proof for [`NarrowedView::word_sources`].
//!
//! Resolves one served `(key, version)` from every exact snapshot where that revision was served
//! together with the live view snapshot (never approximating an older served revision by a newer
//! one and never treating an unreadable lineage as ground truth). Combines stored source marks,
//! kept floors, live source states, source seals, document owner/edit relations, and verified Gate
//! word bands, failing closed (`None`) whenever proof is absent or broken rather than approximating
//! unproved sources as a proved `SEALED` band.

use super::{NarrowedView, shown_id};
use core_base::fingerprint::Id;
use core_memory::index::INDEX_PREFIX;
use core_memory::keys::{entity_of_document_key, row_of_side_key};
use core_memory::shapes::{
    TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE, TABLE_RECORD, entity_key, is_content_table,
};
use core_memory::word_band::{
    MarkState, PlainBand, checked_document_entity, decode_kept_level, is_valid_band, mark_state,
    plain_band_of, strict_content_level,
};
use core_memory::{Held, SealCause, SourceMark, lineage_held};
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Row, RowKey, View};
use core_scope::audience::Shown;
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Proved source group for one served row at one exact revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordSources {
    pub key: RowKey,
    pub version: Id,
    pub shown: Vec<Shown>,
    pub max: u8,
}

#[derive(Clone, Copy)]
struct SnapCtx<'a> {
    at: &'a Snapshot,
    at_idx: usize,
    live: &'a Snapshot,
    live_idx: usize,
    root_key: &'a RowKey,
    root_replaced_in_live: bool,
}

impl<'a> SnapCtx<'a> {
    fn has_separate_live(self) -> bool {
        self.at_idx != self.live_idx
    }

    fn skip_live_for(self, key: &RowKey) -> bool {
        self.root_replaced_in_live && key == self.root_key
    }

    fn snap(self, is_live: bool) -> (&'a Snapshot, usize) {
        if is_live {
            (self.live, self.live_idx)
        } else {
            (self.at, self.at_idx)
        }
    }
}

#[derive(Default)]
struct Group {
    entries: BTreeMap<(RowKey, Place), (Moment, u8)>,
    sealed_by_redaction: bool,
    expanded: BTreeSet<(usize, RowKey)>,
}

impl Group {
    fn record(&mut self, key: &RowKey, place: Place, written: Moment, band: u8) {
        self.entries
            .entry((key.clone(), place))
            .and_modify(|(prev_written, prev_band)| {
                if band > *prev_band {
                    *prev_band = band;
                }
                if written < *prev_written {
                    *prev_written = written;
                }
            })
            .or_insert((written, band));
    }

    fn raise_key_floor(&mut self, key: &RowKey, floor: u8) {
        for ((entry_key, _), (_, band)) in &mut self.entries {
            if entry_key == key && floor > *band {
                *band = floor;
            }
        }
    }

    fn mark_expanded(&mut self, snap_idx: usize, key: &RowKey) -> bool {
        self.expanded.insert((snap_idx, key.clone()))
    }
}

fn snapshot_by_index<'a>(base: &'a Snapshot, earlier: &'a [Snapshot], idx: usize) -> &'a Snapshot {
    if idx < earlier.len() {
        &earlier[idx]
    } else {
        base
    }
}

fn served_snapshots<'a>(
    base: &'a Snapshot,
    earlier: &'a [Snapshot],
    served_at: &BTreeMap<(RowKey, Id), Vec<usize>>,
    key: &RowKey,
    version: Id,
) -> Vec<(usize, &'a Snapshot, Row)> {
    let mut found = Vec::new();
    if !earlier.is_empty()
        && let Some(indices) = served_at.get(&(key.clone(), version))
    {
        for &idx in indices {
            let snap = snapshot_by_index(base, earlier, idx);
            if let Some(row) = snap.get(key).filter(|r| r.version() == version) {
                found.push((idx, snap, row));
            }
        }
    }
    if !found.is_empty() {
        return found;
    }
    let live_idx = earlier.len();
    if let Some(row) = base.get(key).filter(|r| r.version() == version) {
        found.push((live_idx, base, row));
        return found;
    }
    for (idx, snap) in earlier.iter().enumerate().rev() {
        if let Some(row) = snap.get(key).filter(|r| r.version() == version) {
            found.push((idx, snap, row));
            return found;
        }
    }
    found
}

/// Resolves the proved source group for `(key, version)` iff `view` served `(key, version)`.
pub(crate) fn resolve(view: &NarrowedView, key: &RowKey, version: Id) -> Option<WordSources> {
    if !was_served(view, key, version) {
        return None;
    }
    if row_of_side_key(key).is_some() || key.table.is_under(&INDEX_PREFIX) {
        return None;
    }
    let base = view.base.borrow();
    let earlier = view.earlier.borrow();
    let served_at = view.served_at.borrow();
    let snaps = served_snapshots(&base, &earlier, &served_at, key, version);
    let root_place = snaps.first()?.2.place;
    let live_idx = earlier.len();
    let mut group = Group::default();
    for (at_idx, at, row) in snaps {
        let root_replaced_in_live = at_idx != live_idx
            && base
                .get(key)
                .is_some_and(|live_row| live_row.version() != row.version());
        let ctx = SnapCtx {
            at,
            at_idx,
            live: &base,
            live_idx,
            root_key: key,
            root_replaced_in_live,
        };
        let root_redacted = check_marks_both(ctx, key, &mut group)?;
        resolve_root(ctx, key, &row, root_redacted, &mut group)?;
    }
    Some(finalize_group(key, root_place, version, group))
}

fn was_served(view: &NarrowedView, key: &RowKey, version: Id) -> bool {
    if view
        .served
        .borrow()
        .get(key)
        .is_some_and(|s| s.version == version)
    {
        return true;
    }
    view.served_again
        .borrow()
        .iter()
        .any(|s| s.key == *key && s.version == version)
}

fn check_marks_both(ctx: SnapCtx<'_>, key: &RowKey, group: &mut Group) -> Option<bool> {
    let mut redacted = check_mark_one(ctx.at, key, group)?;
    if ctx.has_separate_live() {
        redacted |= check_mark_one(ctx.live, key, group)?;
    }
    Some(redacted)
}

fn check_mark_one(snap: &Snapshot, key: &RowKey, group: &mut Group) -> Option<bool> {
    match mark_state(snap, key) {
        MarkState::Unproved => None,
        MarkState::Redacted => {
            group.sealed_by_redaction = true;
            Some(true)
        }
        MarkState::None | MarkState::ManualDelete => Some(false),
    }
}

fn plain_band_strict(snap: &Snapshot, key: &RowKey, row: &Row) -> Option<u8> {
    match plain_band_of(snap, key, row) {
        PlainBand::Unproved => None,
        PlainBand::Stamped(b) => Some(b),
        PlainBand::Unstamped => Some(level::UNSTAMPED),
    }
}

fn expand_root_lineage(
    ctx: SnapCtx<'_>,
    root_key: &RowKey,
    same_or_absent_in_live: bool,
    group: &mut Group,
) -> Option<()> {
    if group.mark_expanded(ctx.at_idx, root_key) {
        expand_lineage(ctx, false, root_key, group)?;
    }
    if ctx.has_separate_live()
        && same_or_absent_in_live
        && group.mark_expanded(ctx.live_idx, root_key)
    {
        expand_lineage(ctx, true, root_key, group)?;
    }
    Some(())
}

fn resolve_root(
    ctx: SnapCtx<'_>,
    root_key: &RowKey,
    root_row: &Row,
    root_redacted: bool,
    group: &mut Group,
) -> Option<()> {
    let live_row = ctx
        .has_separate_live()
        .then(|| ctx.live.get(root_key))
        .flatten();
    let same_in_live = live_row
        .as_ref()
        .is_some_and(|r| r.version() == root_row.version());
    let absent_in_live = ctx.has_separate_live() && live_row.is_none();
    let check_live_lineage = same_in_live || absent_in_live;

    let t = &root_key.table;
    if *t == TABLE_ENTITY {
        let raw_level = root_row.read::<EntityBody>()?.level;
        if !is_valid_band(raw_level) {
            return None;
        }
        let level = if root_redacted {
            level::SEALED
        } else {
            raw_level
        };
        let entity_id = EntityId(Id::from_stored(&root_key.key)?);
        group.record(root_key, root_row.place, root_row.stamp.when, level);
        expand_root_lineage(ctx, root_key, check_live_lineage, group)?;
        expand_entity_documents(ctx, false, entity_id, level, group)?;
        if same_in_live {
            expand_entity_documents(ctx, true, entity_id, level, group)?;
        }
        return Some(());
    }
    if *t == TABLE_DOCUMENT {
        return resolve_document_root(
            ctx,
            root_key,
            root_row,
            same_in_live,
            check_live_lineage,
            group,
        );
    }
    if is_content_table(t) {
        let level = strict_content_level(ctx.at, root_key, root_row)?;
        group.record(root_key, root_row.place, root_row.stamp.when, level);
        return expand_root_lineage(ctx, root_key, check_live_lineage, group);
    }
    if let Some(band) = decode_kept_level(t, &root_row.body) {
        group.record(root_key, root_row.place, root_row.stamp.when, band);
        return expand_root_lineage(ctx, root_key, check_live_lineage, group);
    }
    let mut level = plain_band_strict(ctx.at, root_key, root_row)?;
    if same_in_live {
        if let Some(ref live_r) = live_row {
            level = level.max(plain_band_strict(ctx.live, root_key, live_r)?);
        }
    }
    group.record(root_key, root_row.place, root_row.stamp.when, level);
    expand_root_lineage(ctx, root_key, check_live_lineage, group)
}

fn resolve_document_root(
    ctx: SnapCtx<'_>,
    doc_key: &RowKey,
    doc_row: &Row,
    same_in_live: bool,
    check_live_lineage: bool,
    group: &mut Group,
) -> Option<()> {
    let entity_id = checked_document_entity(doc_key, doc_row)?;
    let owner_key = entity_key(entity_id);
    let owner_row = ctx.at.get(&owner_key)?;
    let mut owner_level = owner_row.read::<EntityBody>()?.level;
    if !is_valid_band(owner_level) {
        return None;
    }
    let owner_redacted = check_marks_both(ctx, &owner_key, group)?;
    if owner_redacted {
        owner_level = level::SEALED;
    }
    if ctx.has_separate_live() {
        if let Some(live_owner) = ctx.live.get(&owner_key) {
            let live_level = live_owner.read::<EntityBody>()?.level;
            if !is_valid_band(live_level) {
                return None;
            }
            owner_level = owner_level.max(live_level);
            if live_owner.place != owner_row.place {
                group.record(
                    &owner_key,
                    live_owner.place,
                    live_owner.stamp.when,
                    owner_level,
                );
            }
        }
    }
    group.record(doc_key, doc_row.place, doc_row.stamp.when, owner_level);
    group.record(
        &owner_key,
        owner_row.place,
        owner_row.stamp.when,
        owner_level,
    );
    expand_root_lineage(ctx, doc_key, check_live_lineage, group)?;
    if group.mark_expanded(ctx.at_idx, &owner_key) {
        expand_lineage(ctx, false, &owner_key, group)?;
    }
    if ctx.has_separate_live() && group.mark_expanded(ctx.live_idx, &owner_key) {
        expand_lineage(ctx, true, &owner_key, group)?;
    }
    expand_entity_documents(ctx, false, entity_id, owner_level, group)?;
    if same_in_live {
        expand_entity_documents(ctx, true, entity_id, owner_level, group)?;
    }
    Some(())
}

fn expand_lineage(
    ctx: SnapCtx<'_>,
    is_live: bool,
    owner_key: &RowKey,
    group: &mut Group,
) -> Option<()> {
    let (snap, _) = ctx.snap(is_live);
    match lineage_held(snap, owner_key) {
        Held::Unreadable => None,
        Held::Ground => Some(()),
        Held::Lineage(lin) => {
            match lin.sealed {
                Some(SealCause::SourceErased | SealCause::SourceDropped) => return None,
                Some(SealCause::SourceRedacted) => {
                    group.sealed_by_redaction = true;
                    group.raise_key_floor(owner_key, level::SEALED);
                }
                None => {}
            }
            if !lin.written_from.iter().all(|k| lin.sources.contains_key(k)) {
                return None;
            }
            if !lin.kept_levels.keys().all(|k| lin.sources.contains_key(k)) {
                return None;
            }
            for (src_key, mark) in &lin.sources {
                if src_key == owner_key {
                    return None;
                }
                let SourceMark::Seen {
                    place,
                    written,
                    level: stored,
                } = mark
                else {
                    return None;
                };
                if !is_valid_band(*stored) {
                    return None;
                }
                let kept = match lin.kept_levels.get(src_key).copied() {
                    Some(k) if is_valid_band(k) => k,
                    Some(_) => return None,
                    None => 0,
                };
                let floor = (*stored).max(kept);
                add_source_member(ctx, src_key, *place, *written, floor, group)?;
            }
            Some(())
        }
    }
}

fn add_source_member(
    ctx: SnapCtx<'_>,
    src_key: &RowKey,
    stored_place: Place,
    stored_written: Moment,
    stored_level: u8,
    group: &mut Group,
) -> Option<()> {
    let redacted = check_marks_both(ctx, src_key, group)?;
    let mut effective = if redacted {
        level::SEALED
    } else {
        stored_level
    };
    group.record(src_key, stored_place, stored_written, effective);

    effective = inspect_source(ctx, false, src_key, stored_place, effective, group)?;
    if ctx.has_separate_live() {
        effective = inspect_source(ctx, true, src_key, stored_place, effective, group)?;
    }
    group.raise_key_floor(src_key, effective);
    Some(())
}

fn inspect_source(
    ctx: SnapCtx<'_>,
    is_live: bool,
    src_key: &RowKey,
    stored_place: Place,
    mut effective: u8,
    group: &mut Group,
) -> Option<u8> {
    if is_live && ctx.skip_live_for(src_key) {
        return Some(effective);
    }
    let (snap, snap_idx) = ctx.snap(is_live);
    let Some(src_row) = snap.get(src_key) else {
        if group.mark_expanded(snap_idx, src_key) {
            expand_lineage(ctx, is_live, src_key, group)?;
            if src_key.table == TABLE_DOCUMENT {
                if let Some(entity_id) = entity_of_document_key(src_key) {
                    let owner_key = entity_key(entity_id);
                    let owner_redacted = check_marks_both(ctx, &owner_key, group)?;
                    if owner_redacted {
                        effective = level::SEALED;
                    }
                    if let Some(owner_row) = snap.get(&owner_key) {
                        let owner_level = owner_row.read::<EntityBody>()?.level;
                        if !is_valid_band(owner_level) {
                            return None;
                        }
                        effective = effective.max(owner_level);
                        add_source_member(
                            ctx,
                            &owner_key,
                            owner_row.place,
                            owner_row.stamp.when,
                            owner_level,
                            group,
                        )?;
                    } else if group.mark_expanded(snap_idx, &owner_key) {
                        expand_lineage(ctx, is_live, &owner_key, group)?;
                    }
                }
            }
        }
        return Some(effective);
    };
    let live_level = strict_row_level(snap, src_key, &src_row)?;
    effective = effective.max(live_level);
    group.raise_key_floor(src_key, effective);
    if src_row.place != stored_place {
        group.record(src_key, src_row.place, src_row.stamp.when, effective);
    }
    if !group.mark_expanded(snap_idx, src_key) {
        return Some(effective);
    }
    expand_lineage(ctx, is_live, src_key, group)?;
    if src_key.table == TABLE_ENTITY {
        let entity_id = EntityId(Id::from_stored(&src_key.key)?);
        expand_entity_documents(ctx, is_live, entity_id, effective, group)?;
    } else if src_key.table == TABLE_DOCUMENT {
        let entity_id = checked_document_entity(src_key, &src_row)?;
        let owner_key = entity_key(entity_id);
        let owner_redacted = check_marks_both(ctx, &owner_key, group)?;
        if owner_redacted {
            effective = level::SEALED;
        }
        let owner_row = snap.get(&owner_key)?;
        let owner_level = owner_row.read::<EntityBody>()?.level;
        if !is_valid_band(owner_level) {
            return None;
        }
        effective = effective.max(owner_level);
        add_source_member(
            ctx,
            &owner_key,
            owner_row.place,
            owner_row.stamp.when,
            owner_level,
            group,
        )?;
    }
    Some(effective)
}

fn expand_entity_documents(
    ctx: SnapCtx<'_>,
    is_live: bool,
    entity_id: EntityId,
    entity_level: u8,
    group: &mut Group,
) -> Option<()> {
    let (snap, snap_idx) = ctx.snap(is_live);
    for (k, edit_row) in snap.scan(&TABLE_DOCUMENT, &entity_id.0.to_stored()) {
        let edit_key = RowKey::new(TABLE_DOCUMENT, k);
        if checked_document_entity(&edit_key, &edit_row) != Some(entity_id) {
            return None;
        }
        let redacted = check_marks_both(ctx, &edit_key, group)?;
        let level = if redacted {
            level::SEALED
        } else {
            entity_level
        };
        group.record(&edit_key, edit_row.place, edit_row.stamp.when, level);
        if group.mark_expanded(snap_idx, &edit_key) {
            expand_lineage(ctx, is_live, &edit_key, group)?;
        }
        if !is_live
            && ctx.has_separate_live()
            && !ctx.skip_live_for(&edit_key)
            && group.mark_expanded(ctx.live_idx, &edit_key)
        {
            expand_lineage(ctx, true, &edit_key, group)?;
        }
    }
    Some(())
}

fn strict_row_level(snap: &Snapshot, key: &RowKey, row: &Row) -> Option<u8> {
    let t = &key.table;
    if *t == TABLE_ENTITY
        || *t == TABLE_RECORD
        || *t == TABLE_CLAIM
        || *t == TABLE_EDGE
        || *t == TABLE_DOCUMENT
        || is_content_table(t)
    {
        return strict_content_level(snap, key, row);
    }
    if let Some(band) = decode_kept_level(t, &row.body) {
        return Some(band);
    }
    if row_of_side_key(key).is_some() || t.is_under(&INDEX_PREFIX) {
        return None;
    }
    plain_band_strict(snap, key, row)
}

fn finalize_group(
    root_key: &RowKey,
    root_place: Place,
    root_version: Id,
    mut group: Group,
) -> WordSources {
    if group.sealed_by_redaction {
        group.raise_key_floor(root_key, level::SEALED);
    }
    let mut key_max: BTreeMap<RowKey, u8> = BTreeMap::new();
    for ((k, _), &(_, band)) in &group.entries {
        key_max
            .entry(k.clone())
            .and_modify(|m| *m = (*m).max(band))
            .or_insert(band);
    }
    let mut shown = Vec::with_capacity(group.entries.len());
    let root_lookup = (root_key.clone(), root_place);
    if let Some(&(written, band)) = group.entries.get(&root_lookup) {
        let level = band.max(*key_max.get(root_key).unwrap_or(&band));
        shown.push(Shown {
            row: shown_id(root_key),
            place: root_place,
            written,
            level,
        });
    }
    for ((k, place), (written, band)) in group.entries {
        if k == *root_key && place == root_place {
            continue;
        }
        let level = band.max(*key_max.get(&k).unwrap_or(&band));
        shown.push(Shown {
            row: shown_id(&k),
            place,
            written,
            level,
        });
    }
    let max = shown.iter().map(|s| s.level).max().unwrap_or(level::SEALED);
    WordSources {
        key: root_key.clone(),
        version: root_version,
        shown,
        max,
    }
}

/// Effective band for a plain row in `view::level_of` (fails closed to `SEALED` on unproved).
pub(crate) fn plain_row_level(base: &Snapshot, key: &RowKey, row: &Row) -> u8 {
    match plain_band_of(base, key, row) {
        PlainBand::Stamped(band) => band,
        PlainBand::Unstamped => level::UNSTAMPED,
        PlainBand::Unproved => level::SEALED,
    }
}

/// Verified plain bands and live lineages already read during a counted query.
pub(super) type PlainReadings = HashMap<RowKey, (u8, Held)>;

/// One proof pass. All readings share the live mark, but each earlier snapshot
/// can disagree with it (and with other earlier snapshots) for the same source.
pub(super) struct SourceMarks<'a> {
    pub(super) plain: PlainReadings,
    live: &'a Snapshot,
    current: HashMap<RowKey, (Id, MarkState)>,
    earlier: Vec<HashMap<RowKey, MarkState>>,
}

impl<'a> SourceMarks<'a> {
    pub(super) fn new(live: &'a Snapshot, live_idx: usize) -> Self {
        Self {
            live,
            plain: HashMap::new(),
            current: HashMap::new(),
            earlier: vec![HashMap::new(); live_idx],
        }
    }

    fn states(
        &mut self,
        key: &RowKey,
        at: &Snapshot,
        idx: usize,
    ) -> (Id, MarkState, Option<MarkState>) {
        let (id, live) = self.current.get(key).copied().unwrap_or_else(|| {
            let pair = (shown_id(key), mark_state(self.live, key));
            self.current.insert(key.clone(), pair);
            pair
        });
        let earlier = self.earlier.get_mut(idx).map(|marks| {
            marks.get(key).copied().unwrap_or_else(|| {
                let state = mark_state(at, key);
                marks.insert(key.clone(), state);
                state
            })
        });
        (id, live, earlier)
    }
}

/// Collects one served row and its lineage sources into `out` for `NarrowedView::shown_and_proof`.
pub(super) fn collect_served_shown(
    base: &Snapshot,
    earlier: &[Snapshot],
    served_at: &BTreeMap<(RowKey, Id), Vec<usize>>,
    s: &crate::types::ServedRow,
    out: &mut BTreeMap<(Id, Place, Moment), Shown>,
    proved: &mut bool,
    marks: &mut SourceMarks<'_>,
) {
    let snaps = served_snapshots(base, earlier, served_at, &s.key, s.version);
    let id = shown_id(&s.key);
    if snaps.is_empty() {
        *proved = false;
        merge_shown(
            out,
            Shown {
                row: id,
                place: s.place,
                written: s.written,
                level: level::SEALED,
            },
        );
        return;
    }
    let live_idx = earlier.len();
    let mut row_level = 0u8;
    let live = (!earlier.is_empty()).then(|| base.get(&s.key)).flatten();
    for (idx, at, row) in snaps {
        // Reuse only the admission of this exact live revision. Still apply the mark
        // and collect every source with the same proof as an uncached reading.
        let (band, lineage) = match marks.plain.remove(&s.key) {
            Some((mut band, lineage)) => {
                apply_mark_to_served(at, &s.key, &mut band, proved);
                (band, lineage)
            }
            None => (
                collect_row_band(at, &s.key, &row, proved),
                lineage_held(at, &s.key),
            ),
        };
        row_level = row_level.max(band);
        collect_lineage_shown(at, idx, s, lineage, &mut row_level, out, proved, marks);
        if idx != live_idx {
            apply_mark_to_served(base, &s.key, &mut row_level, proved);
            if s.key.table == TABLE_DOCUMENT {
                if let Some(entity) =
                    checked_document_entity(&s.key, &row).or_else(|| entity_of_document_key(&s.key))
                {
                    apply_mark_to_served(base, &entity_key(entity), &mut row_level, proved);
                }
            }
            if let Some(base_row) = &live {
                if base_row.version() != s.version {
                    continue;
                }
                row_level = row_level.max(collect_row_band(base, &s.key, base_row, proved));
            }
            let lineage = lineage_held(base, &s.key);
            collect_lineage_shown(
                base,
                live_idx,
                s,
                lineage,
                &mut row_level,
                out,
                proved,
                marks,
            );
        }
    }
    merge_shown(
        out,
        Shown {
            row: id,
            place: s.place,
            written: s.written,
            level: row_level,
        },
    );
}

fn collect_row_band(snap: &Snapshot, key: &RowKey, row: &Row, proved: &mut bool) -> u8 {
    let mut row_level = if is_content_table(&key.table) {
        match strict_content_level(snap, key, row) {
            Some(band)
                if key.table == TABLE_CLAIM
                    || key.table == TABLE_RECORD
                    || key.table == TABLE_ENTITY
                    || key.table == TABLE_EDGE =>
            {
                band
            }
            band => {
                if band.is_none() {
                    *proved = false;
                }
                super::level_of(snap, key, row)
            }
        }
    } else if row_of_side_key(key).is_some() || key.table.is_under(&INDEX_PREFIX) {
        super::level_of(snap, key, row)
    } else {
        // Check the live source floor once for both the level and its proof.
        plain_band_strict(snap, key, row).unwrap_or_else(|| {
            *proved = false;
            level::SEALED
        })
    };
    apply_mark_to_served(snap, key, &mut row_level, proved);
    if key.table == TABLE_DOCUMENT {
        if let Some(entity) = checked_document_entity(key, row) {
            apply_mark_to_served(snap, &entity_key(entity), &mut row_level, proved);
        }
    }
    row_level
}

fn apply_mark_to_served(snap: &Snapshot, key: &RowKey, row_level: &mut u8, proved: &mut bool) {
    match mark_state(snap, key) {
        MarkState::Unproved => {
            *proved = false;
            *row_level = level::SEALED;
        }
        MarkState::Redacted => *row_level = level::SEALED,
        MarkState::None | MarkState::ManualDelete => {}
    }
}

fn collect_lineage_shown(
    at: &Snapshot,
    idx: usize,
    s: &crate::types::ServedRow,
    lineage: Held,
    row_level: &mut u8,
    out: &mut BTreeMap<(Id, Place, Moment), Shown>,
    proved: &mut bool,
    marks: &mut SourceMarks<'_>,
) {
    match lineage {
        Held::Ground => {}
        Held::Unreadable => {
            *proved = false;
            *row_level = level::SEALED;
        }
        Held::Lineage(lineage) => {
            match lineage.sealed {
                Some(SealCause::SourceErased | SealCause::SourceDropped) => {
                    *proved = false;
                    *row_level = level::SEALED;
                }
                Some(SealCause::SourceRedacted) => *row_level = level::SEALED,
                None => {}
            }
            for (source, mark) in &lineage.sources {
                let (sid, live, earlier) = marks.states(source, at, idx);
                let mut src_redacted = false;
                for state in std::iter::once(live).chain(earlier) {
                    match state {
                        MarkState::Unproved => {
                            *proved = false;
                            *row_level = level::SEALED;
                            src_redacted = true;
                        }
                        MarkState::Redacted => {
                            *row_level = level::SEALED;
                            src_redacted = true;
                        }
                        MarkState::None | MarkState::ManualDelete => {}
                    }
                }
                let shown = match mark {
                    SourceMark::Seen {
                        place,
                        written,
                        level,
                    } => {
                        let kept = lineage.kept_levels.get(source).copied().unwrap_or(0);
                        let eff = if src_redacted {
                            level::SEALED
                        } else {
                            (*level).max(kept)
                        };
                        Shown {
                            row: sid,
                            place: *place,
                            written: *written,
                            level: eff,
                        }
                    }
                    SourceMark::Unknown => {
                        *proved = false;
                        Shown {
                            row: sid,
                            place: s.place,
                            written: s.written,
                            level: level::SEALED,
                        }
                    }
                };
                merge_shown(out, shown);
            }
        }
    }
}

fn merge_shown(out: &mut BTreeMap<(Id, Place, Moment), Shown>, shown: Shown) {
    out.entry((shown.row, shown.place, shown.written))
        .and_modify(|was| {
            if shown.level > was.level {
                *was = shown;
            }
        })
        .or_insert(shown);
}
