//! A BothStand row and a delete mark carry the same observed-remove state. Join it once,
//! then move each surviving write with its own lineage, holders and large bytes.

use super::{
    Cuts, Handed, Placement, Stands, Taken, check_same_write_holders, choose_holders,
    choose_lineage, drop_stale_thin_index, expect_as_now, holders_as_memory_made,
    is_lineage_of_beside, land_mark, list_rides_for, misplaced_holders, take_list_on_the_way,
    waits_for_bytes, with_index,
};
use crate::bytes::{BytesHere, bind_key};
use crate::merge::MergeRule;
use crate::reach::Removal;
use crate::unit::{CarriedRow, CarriedUse, MarkUnit};
use crate::versions_beside::{
    KeyState, TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, VersionBeside, VersionId, VersionsSeen,
    delete_mark_row_here, join_states, parse_version_beside_key, read_beside, seen_draft, seen_key,
    state_from_rows, version_beside_key, version_beside_row, winner_and_beside,
};
use core_base::register::{Refusal, Register};
use core_memory::shapes::TABLE_LINEAGE;
use core_memory::{Lineage, holders_key, lineage_key};
use core_rows::memory::TABLE_HOLDERS;
use core_rows::scope::Place;
use core_rows::store::{BlobHash, KindDecl, Op, Row, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

enum Parent<'a> {
    Write(&'a CarriedRow),
    Delete(&'a MarkUnit, Option<core_memory::Arrived>),
}

pub(super) struct Incoming<'a> {
    target: &'a RowKey,
    with: &'a [(RowKey, Row)],
    beside_uses: &'a [(RowKey, Vec<CarriedUse>)],
    parent: Parent<'a>,
}

impl<'a> Incoming<'a> {
    pub(super) fn row(row: &'a CarriedRow) -> Self {
        Self {
            target: &row.key,
            with: &row.with,
            beside_uses: &row.beside_uses,
            parent: Parent::Write(row),
        }
    }

    pub(super) fn delete(
        target: &'a RowKey,
        mark: &'a MarkUnit,
        removal: Option<core_memory::Arrived>,
    ) -> Self {
        Self {
            target,
            with: &mark.with,
            beside_uses: &mark.beside_uses,
            parent: Parent::Delete(mark, removal),
        }
    }

    fn state(&self) -> KeyState {
        let mut state = KeyState::default();
        if let Parent::Write(c) = self.parent {
            state.add_version(c.row.clone());
        }
        let mut explicit = false;
        for (key, row) in self.with {
            if key.table == TABLE_VERSION_BESIDE
                && let Ok(v) = row.read_in_form::<VersionBeside>()
                && v.key == *self.target
            {
                state.add_version(v.row);
            } else if key.table == TABLE_VERSIONS_SEEN
                && let Ok(vector) = row.read_in_form::<VersionsSeen>()
            {
                explicit = true;
                state.observe(vector);
            }
        }
        if !explicit && let Parent::Delete(mark, _) = self.parent {
            state.add_delete(VersionId::of_row(&mark.mark));
        }
        state
    }

    fn survivors<'join>(
        &self,
        arriving: &KeyState,
        live: Option<(VersionId, &'join Row)>,
        others: &[(VersionId, &'join Row)],
        live_id: Option<VersionId>,
        beside: &'join BTreeMap<VersionId, RowKey>,
    ) -> Vec<Version<'join>>
    where
        'a: 'join,
    {
        let key = self.target;
        let main = match self.parent {
            Parent::Write(c) => Some(c),
            Parent::Delete(..) => None,
        };
        live.into_iter()
            .chain(others.iter().copied())
            .map(|(id, row)| {
                let local_key = if Some(id) == live_id {
                    Some(key)
                } else {
                    beside.get(&id)
                };
                let beside_key = version_beside_key(key, id);
                let dest = if live.is_some_and(|(winner, _)| winner == id) {
                    key.clone()
                } else {
                    beside_key.clone()
                };
                let (remote_key, uses) =
                    if let Some(c) = main.filter(|c| VersionId::of_row(&c.row) == id) {
                        (Some(key.clone()), c.uses.as_slice())
                    } else if arriving.versions.contains_key(&id) {
                        let uses = self
                            .beside_uses
                            .iter()
                            .find(|(k, _)| *k == beside_key)
                            .map_or(&[][..], |(_, uses)| uses.as_slice());
                        (Some(beside_key), uses)
                    } else {
                        (None, &[][..])
                    };
                Version {
                    row,
                    dest,
                    local_key,
                    remote_key,
                    uses,
                }
            })
            .collect()
    }

    fn bind_versions(
        &self,
        view: &dyn View,
        versions: &[Version<'_>],
        bytes: Option<&BytesHere<'_>>,
        used_beside: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
    ) -> Result<Vec<Op>, Vec<CarriedUse>> {
        let target = self.target;
        let Some(here) = bytes else {
            return Ok(Vec::new());
        };
        let used = |key: &RowKey| -> &[BlobHash] {
            if key == target {
                here.used
            } else {
                used_beside
                    .and_then(|m| m.get(key))
                    .map_or(&[], Vec::as_slice)
            }
        };
        let mut uses = Vec::new();
        let mut drops = Vec::new();
        let mut missing = Vec::new();
        for v in versions {
            let key = &v.dest;
            if let Some(src) = v.local_key {
                if src != key {
                    uses.extend(used(src).iter().map(|hash| Op::UseBlobFor {
                        key: key.clone(),
                        hash: *hash,
                    }));
                    if key == target {
                        let moved: BTreeSet<_> = used(src).iter().copied().collect();
                        drops.extend(here.used.iter().filter(|h| !moved.contains(*h)).map(
                            |hash| Op::DropBlobFor {
                                key: key.clone(),
                                hash: *hash,
                            },
                        ));
                    }
                    continue;
                }
                // A mark carries concurrent versions, but it never rebinds a local version in place.
                if matches!(self.parent, Parent::Delete(..)) || v.uses.is_empty() {
                    continue;
                }
            }
            if v.remote_key.is_none() {
                continue;
            }
            let held = view.get(key);
            let same_place = held.as_ref().is_none_or(|r| r.place == v.row.place);
            let replacing = held.as_ref().is_some_and(|r| key != target || r != v.row);
            match bind_key(key, v.uses, same_place, used(key), replacing, here.gathered) {
                Ok(ops) => {
                    for op in ops {
                        match op {
                            Op::DropBlobFor { .. } => drops.push(op),
                            other => uses.push(other),
                        }
                    }
                }
                Err(lacks) => missing.extend(lacks),
            }
        }
        if !missing.is_empty() {
            missing.sort();
            missing.dedup();
            return Err(missing);
        }
        // The last old reference to a moved blob cannot disappear before its new reference lands.
        uses.extend(drops);
        Ok(uses)
    }

    pub(super) fn take(
        self,
        view: &dyn View,
        h: &Handed<'_>,
        cuts: Cuts<'_>,
        bytes: Option<&BytesHere<'_>>,
        used_beside: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
        lacking: &mut Vec<CarriedUse>,
    ) -> Result<Taken, Refusal> {
        let key = self.target;
        let held = view.get(key);
        let live_id = held.as_ref().map(VersionId::of_row);
        let (beside, rows): (BTreeMap<_, _>, Vec<_>) = read_beside(view, key)
            .into_iter()
            .map(|(k, id, row)| ((id, k), row))
            .unzip();
        let (main, fallback) = match self.parent {
            Parent::Write(c) => (Some(c), c.row.place),
            Parent::Delete(m, _) => (None, m.mark.place),
        };
        validate_holders(view, key, self.with, main, live_id, &beside, h.kinds)?;
        let local = state_from_rows(view, key, held.clone(), rows);
        let arriving = self.state();
        let joined = join_states(&local, &arriving, |place| {
            h.sender_carries.carries(place, false)
        });
        let (live, others) = winner_and_beside(&joined);
        let live_row = live.map(|(_, row)| row);
        let kind = match main {
            Some(c) => h.kinds.get(&c.row.kind),
            None => live_row.and_then(|r| h.kinds.get(&r.kind)),
        };

        let versions = self.survivors(&arriving, live, &others, live_id, &beside);
        let blobs = match self.bind_versions(view, &versions, bytes, used_beside) {
            Ok(ops) => ops,
            Err(missing) => return waits_for_bytes(missing, lacking),
        };

        let mut taken = Taken::unchanged();
        let mut live_changed = false;
        if joined.is_deleted() {
            if let Parent::Delete(m, _) = self.parent {
                land_mark(view, &mut taken, m)?;
            }
        } else if main.is_some()
            && let Some((mk, old)) = delete_mark_row_here(view, key)
        {
            live_changed = taken.place(&mk, Some(&old), Placement::Exact(None));
        }

        let mut companions_changed = false;
        for version in &versions {
            if version.dest == *key {
                live_changed |=
                    taken.place(key, held.as_ref(), Placement::Exact(Some(version.row)));
            } else {
                let (dest, outer) = version_beside_row(key, version.row);
                taken.place(
                    &dest,
                    view.get(&dest).as_ref(),
                    Placement::Exact(Some(&outer)),
                );
            }
            let changed = version.place_companions(view, &mut taken, self.with, cuts);
            companions_changed |= version.dest == *key && changed;
        }

        // Honor the carried-op order for marks and writes. A delete must bind all moved
        // blobs before the batch removes the live row. A write can also bind bytes for a
        // previously received row, in which case the commit still needs its version check.
        match self.parent {
            Parent::Delete(_, removal) => {
                taken.carried.extend(blobs);
                if joined.is_deleted() {
                    remove_marked(view, &mut taken, key, held.is_some(), removal);
                }
                cleanup(view, &mut taken, key, self.with, beside, &others);
            }
            Parent::Write(_) => {
                cleanup(view, &mut taken, key, self.with, beside, &others);
                if !live_changed
                    && held.is_some()
                    && blobs
                        .iter()
                        .any(|op| matches!(op, Op::UseBlobFor { key: k, .. } if k == key))
                {
                    taken.batch = expect_as_now(taken.batch, view, key);
                }
                taken.carried.extend(blobs);
            }
        }

        write_vector(view, &mut taken, key, &joined, kind, live_row, fallback);
        if main.is_some() && live.is_some() {
            taken = drop_stale_thin_index(view, taken, key);
        }
        taken.finish_arrival()?;
        if main.is_none() && joined.is_deleted() {
            return Ok(taken);
        }
        Ok(with_index(
            view,
            taken,
            kind,
            key,
            live_changed || companions_changed,
            h,
        ))
    }
}

/// A version may move from the live key to a side key or the other way around. Read its
/// companions at each input's location, even if another version used to occupy its destination.
struct Version<'a> {
    row: &'a Row,
    dest: RowKey,
    local_key: Option<&'a RowKey>,
    remote_key: Option<RowKey>,
    uses: &'a [CarriedUse],
}

impl Version<'_> {
    fn place_companions(
        &self,
        view: &dyn View,
        taken: &mut Taken,
        with: &[(RowKey, Row)],
        cuts: Cuts<'_>,
    ) -> bool {
        let standing = match (self.local_key, &self.remote_key) {
            (Some(_), Some(_)) => Stands::Same,
            (Some(_), None) => Stands::Held,
            (None, _) => Stands::Arriving,
        };
        let mut changed = false;
        for key_of in [lineage_key, holders_key] {
            let dest = key_of(&self.dest);
            let local = self.local_key.and_then(|src| view.get(&key_of(src)));
            let arriving = self.remote_key.as_ref().and_then(|src| {
                let key = key_of(src);
                with.iter().find(|(k, _)| *k == key).map(|(_, r)| r)
            });
            let choice = if dest.table == TABLE_LINEAGE {
                choose_lineage(view, &dest, local.as_ref(), arriving, standing, false, cuts)
            } else {
                choose_holders(view, &dest, local.as_ref(), arriving, standing)
            };
            changed |= taken.place(&dest, view.get(&dest).as_ref(), choice);
        }
        changed
    }
}

fn write_vector(
    view: &dyn View,
    taken: &mut Taken,
    key: &RowKey,
    joined: &KeyState,
    kind: Option<&KindDecl>,
    live_row: Option<&Row>,
    fallback: Place,
) {
    let vector = joined.to_versions_seen();
    let sk = seen_key(key);
    let existing = view.get(&sk);
    if kind.is_some() && vector.is_implicit_for(live_row, joined.versions.len() > 1) {
        taken.place(&sk, existing.as_ref(), Placement::Exact(None));
    } else if existing
        .as_ref()
        .and_then(|r| r.read_in_form::<VersionsSeen>().ok())
        .as_ref()
        != Some(&vector)
    {
        let place = live_row.or(existing.as_ref()).map_or(fallback, |r| r.place);
        taken.place(
            &sk,
            existing.as_ref(),
            Placement::Draft(seen_draft(key, place, &vector)),
        );
    }
}

fn remove_marked(
    view: &dyn View,
    taken: &mut Taken,
    key: &RowKey,
    held: bool,
    removal: Option<core_memory::Arrived>,
) {
    let mut targets = vec![key.clone()];
    if let Some(a) = removal {
        targets.extend(a.reach.into_iter().map(|r| r.key));
        taken.batch = std::mem::take(&mut taken.batch).and(a.batch);
    } else if held {
        let mut removal = Removal::new(view);
        removal.remove(key);
        taken.batch = std::mem::take(&mut taken.batch).and(removal.finish());
        taken.remove_if_held(view, &holders_key(key));
    }
    for target in targets {
        taken.remove_if_held(view, &crate::thin_index::thin_index_key(&target));
    }
}

fn cleanup(
    view: &dyn View,
    taken: &mut Taken,
    key: &RowKey,
    with: &[(RowKey, Row)],
    old: BTreeMap<VersionId, RowKey>,
    others: &[(VersionId, &Row)],
) {
    let keep: BTreeSet<_> = others.iter().map(|(id, _)| *id).collect();
    for (id, old_key) in old {
        if !keep.contains(&id) {
            taken.remove_if_held(view, &old_key);
            taken.remove_if_held(view, &lineage_key(&old_key));
            taken.remove_if_held(view, &holders_key(&old_key));
        }
    }
    for (k, row) in with {
        if k.table == TABLE_HOLDERS
            && let Some(about) = core_memory::row_of_holders_key(k)
            && about != *key
            && parse_version_beside_key(&about).is_none()
        {
            take_list_on_the_way(view, taken, k, row);
        }
    }
}

/// Include migrated versions and holders of lineage sources. Check even a losing version.
fn validate_holders(
    view: &dyn View,
    target: &RowKey,
    with: &[(RowKey, Row)],
    main: Option<&CarriedRow>,
    local_live_id: Option<VersionId>,
    local_beside_map: &BTreeMap<VersionId, RowKey>,
    kinds: &Register<KindDecl>,
) -> Result<(), Refusal> {
    for (k, r) in with {
        if k.table != TABLE_HOLDERS {
            continue;
        }
        let about = core_memory::row_of_holders_key(k).ok_or_else(misplaced_holders)?;
        if let Some((t, vid)) = parse_version_beside_key(&about)
            && t == *target
        {
            let vb = with
                .iter()
                .find(|(vk, _)| *vk == about)
                .and_then(|(_, outer)| outer.read_in_form::<VersionBeside>().ok())
                .ok_or_else(misplaced_holders)?;
            let vb_kind = kinds.get(&vb.row.kind);
            let synth = CarriedRow::new(about.clone(), vb.row, MergeRule::BothStand, Vec::new());
            if local_beside_map.contains_key(&vid) {
                holders_as_memory_made(Some((view, Stands::Same)), &synth, vb_kind, k, r)?;
            } else {
                holders_as_memory_made(None, &synth, vb_kind, k, r)?;
                if local_live_id == Some(vid) {
                    check_same_write_holders(view, &holders_key(target), r)?;
                }
            }
        } else if let Some(c) = main
            && list_rides_for(c, k).is_some()
        {
            let kind = kinds.get(&c.row.kind);
            let arr_main_id = VersionId::of_row(&c.row);
            if about == c.key {
                let standing = if local_live_id == Some(arr_main_id) {
                    Stands::Same
                } else {
                    Stands::Arriving
                };
                holders_as_memory_made(Some((view, standing)), c, kind, k, r)?;
                if let Some(local_vb_key) = local_beside_map.get(&arr_main_id) {
                    check_same_write_holders(view, &holders_key(local_vb_key), r)?;
                }
            } else {
                holders_as_memory_made(Some((view, Stands::Arriving)), c, kind, k, r)?;
            }
        } else {
            let found = with.iter().find_map(|(lk, lr)| {
                if !is_lineage_of_beside(with, target, lk, lr) {
                    return None;
                }
                if !lr
                    .read::<Lineage>()
                    .is_some_and(|l| l.sources.contains_key(&about))
                {
                    return None;
                }
                let vb_key = core_memory::row_of_lineage_key(lk)?;
                let (_, vb_outer) = with.iter().find(|(vk, _)| *vk == vb_key)?;
                let vb = vb_outer.read_in_form::<VersionBeside>().ok()?;
                Some((vb_key, vb.row, lk.clone(), lr.clone()))
            });
            let Some((vb_key, vb_row, lk, lr)) = found else {
                return Err(misplaced_holders());
            };
            let synth = CarriedRow::new(vb_key, vb_row, MergeRule::BothStand, vec![(lk, lr)]);
            holders_as_memory_made(None, &synth, None, k, r)?;
        }
    }
    Ok(())
}
