//! Owner presence may widen a viewer read only if every source, edit and
//! index target is proved below Restricted on the original snapshot.

use super::{
    MEMORY, NarrowedView, ViewerDisclosure, add_source_worlds, content, side_table,
    viewer_row_level,
};
use core_base::fingerprint::Id;
use core_memory::index::{self, INDEX_PREFIX, INDEX_TABLES};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::word_band::{self, MarkState, PlainBand};
use core_memory::{Held, SourceMark, lineage_held};
use core_pack::Tables;
use core_rows::memory::{EntityId, TABLE_ENTITY};
use core_rows::scope::level;
use core_rows::store::{ReaderRule, Row, RowKey, View};
use core_scope::disclosure::{DisclosureProfile, DisclosureSurface, Tier};
use core_store::Snapshot;
use std::collections::BTreeSet;

impl NarrowedView {
    pub(super) fn viewer_tier_b_disclosure_in(
        &self,
        snap: &Snapshot,
        key: &RowKey,
        row: &Row,
    ) -> Option<&ViewerDisclosure> {
        let disclosure = self.viewer_disclosure.as_deref()?;
        if disclosure.profile != DisclosureProfile::OwnerPresentTierB
            || !disclosure.has_proved_owner()
            || !self.proved_tier_b(snap, key, row)
        {
            return None;
        }

        // A posting or a side row can be stored somewhere other than its target.
        let target = if side_table(&key.table) {
            core_memory::keys::row_of_side_key(key)
        } else if key.table.is_under(&INDEX_PREFIX) && INDEX_TABLES.contains(&key.table) {
            index::entry_of(key, row).map(|of| of.row)
        } else {
            None
        };
        let about = target.and_then(|key| snap.get(&key).map(|row| (key, row)));
        let mut worlds = BTreeSet::from([row.place.world]);
        add_source_worlds(snap, key, &mut worlds);
        let (key, row) = if let Some((key, row)) = &about {
            worlds.insert(row.place.world);
            add_source_worlds(snap, key, &mut worlds);
            (key, row)
        } else {
            (key, row)
        };
        let band = viewer_row_level(snap, key, row);
        let check = (row.place, row.stamp.when, band);
        let verdict = disclosure
            .clamp_for_target(Some(snap), &worlds, &[check])
            .admits_row(
                DisclosureSurface::ViewerRead,
                Tier::B,
                &row.place,
                row.stamp.when,
                band,
            );
        (verdict.admitted && verdict.presence_notice).then_some(disclosure)
    }

    fn proved_tier_b(&self, snap: &Snapshot, key: &RowKey, row: &Row) -> bool {
        Proof {
            snap,
            tables: &self.tables,
            active: BTreeSet::new(),
            proved: BTreeSet::new(),
        }
        .row(key, row, 0)
    }

    #[cfg(test)]
    pub(super) fn row_is_proved_tier_b(&self, key: &RowKey, row: &Row) -> bool {
        self.proved_tier_b(&self.base.borrow(), key, row)
    }
}

const MAX_DEPTH: u8 = 16;

struct Proof<'a> {
    snap: &'a Snapshot,
    tables: &'a Tables,
    active: BTreeSet<RowKey>,
    proved: BTreeSet<RowKey>,
}

fn tier_b(band: u8) -> bool {
    word_band::is_valid_band(band) && band < level::RESTRICTED
}

fn below_restricted(mark: &SourceMark) -> bool {
    matches!(mark, SourceMark::Seen { level, .. } if tier_b(*level))
}

impl Proof<'_> {
    fn readable(&self, key: &RowKey) -> bool {
        matches!(
            word_band::mark_state(self.snap, key),
            MarkState::None | MarkState::ManualDelete
        )
    }

    fn row(&mut self, key: &RowKey, row: &Row, depth: u8) -> bool {
        if self.proved.contains(key) {
            return true;
        }
        if depth > MAX_DEPTH || !self.active.insert(key.clone()) {
            return false;
        }
        let ok = row.readers.is_none() && self.readable(key) && self.body(key, row, depth + 1);
        self.active.remove(key);
        if ok {
            self.proved.insert(key.clone());
        }
        ok
    }

    fn target(&mut self, key: &RowKey, depth: u8) -> bool {
        self.snap
            .get(key)
            .is_some_and(|row| self.row(key, &row, depth))
    }

    fn body(&mut self, key: &RowKey, row: &Row, next: u8) -> bool {
        let t = &key.table;
        if *t == TABLE_DOCUMENT {
            return false; // Only the document's entity can account for all of its edits.
        }
        if content(t) {
            return !core_memory::is_held(self.snap, key)
                && word_band::strict_content_level(self.snap, key, row).is_some_and(tier_b)
                && (*t != TABLE_ENTITY || self.edits(key, next))
                && self.sources(key, next, lineage_held(self.snap, key));
        }
        if side_table(t) {
            return core_memory::keys::row_of_side_key(key)
                .is_some_and(|target| self.target(&target, next));
        }
        if t.is_under(&INDEX_PREFIX) {
            return INDEX_TABLES.contains(t)
                && index::entry_of(key, row).is_some_and(|of| {
                    (*t == index::TABLE_ORDER
                        || *t == index::TABLE_ORDER_ROW
                        || of.sources.iter().all(below_restricted))
                        && self.target(&of.row, next)
                });
        }
        if t.is_under(&MEMORY) {
            return false;
        }

        let Some(kind) = self.tables.kinds.get(&row.kind) else {
            return false;
        };
        if matches!(
            kind.readers,
            ReaderRule::Holders | ReaderRule::SubjectAndOwner
        ) || core_memory::is_held(self.snap, key)
        {
            return false;
        }
        let band = if *t == core_scope::TABLE_RELEASE {
            row.read::<core_scope::placement::ReleaseRecord>()
                .map(|rec| rec.target_band)
        } else {
            match word_band::plain_band_of(self.snap, key, row) {
                PlainBand::Stamped(b) => Some(b),
                PlainBand::Unstamped => Some(level::UNSTAMPED),
                PlainBand::Unproved => None,
            }
        };
        if !band.is_some_and(tier_b) {
            return false;
        }
        let held = lineage_held(self.snap, key);
        if matches!(kind.readers, ReaderRule::ReadersOfSources)
            && !matches!(&held, Held::Lineage(lin) if !lin.sources.is_empty())
        {
            return false;
        }
        self.sources(key, next, held)
    }

    fn edits(&mut self, key: &RowKey, depth: u8) -> bool {
        let Some(entity) = Id::from_stored(&key.key).map(EntityId) else {
            return false;
        };
        self.snap
            .scan(&TABLE_DOCUMENT, &entity.0.to_stored())
            .into_iter()
            .all(|(k, row)| {
                let key = RowKey::new(TABLE_DOCUMENT, k);
                row.readers.is_none()
                    && word_band::checked_document_entity(&key, &row) == Some(entity)
                    && self.readable(&key)
                    && self.sources(&key, depth, lineage_held(self.snap, &key))
            })
    }

    fn sources(&mut self, key: &RowKey, depth: u8, held: Held) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let lin = match held {
            Held::Ground => return true,
            Held::Unreadable => return false,
            Held::Lineage(lin) => lin,
        };
        lin.sealed.is_none()
            && lin
                .written_from
                .iter()
                .chain(lin.kept_levels.keys())
                .all(|k| lin.sources.contains_key(k))
            && lin.sources.iter().all(|(source, mark)| {
                source != key
                    && below_restricted(mark)
                    && lin.kept_levels.get(source).is_none_or(|&kept| tier_b(kept))
                    && self.readable(source)
                    && self.target(source, depth + 1)
            })
    }
}
