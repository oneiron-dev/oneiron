//! Restore and approval both join a copy's concurrent versions before ordinary rows land.
//! The restore policy and the retained-row approval still choose their own targets and stamps.

use crate::TABLE_DELETE_MARK;
use crate::reach::KeptOut;
use crate::unit::mark_key_in;
use crate::versions_beside::{
    KeyState, VersionBeside, VersionId, VersionsSeen, join_states, parse_version_beside_key,
    read_beside, resolve_version_holders, resolve_version_lineage, row_of_seen_key, seen_draft,
    seen_key, state_from_rows, version_beside_row, winner_and_beside,
};
use core_base::{fingerprint::Id, register::Name};
use core_memory::{Mark, holders_key, lineage_key, mark_key_of};
use core_rows::store::{Row, RowKey, View};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn mark_handled(handled: &mut BTreeSet<RowKey>, key: &RowKey) {
    handled.extend([key.clone(), lineage_key(key), holders_key(key)]);
}

pub(super) fn handle_group(
    handled_rows: &mut BTreeSet<RowKey>,
    target: &RowKey,
    beside: &BTreeSet<RowKey>,
) {
    handled_rows.insert(seen_key(target));
    mark_handled(handled_rows, target);
    for key in beside {
        mark_handled(handled_rows, key);
    }
}

pub(super) fn delete_in<'a>(rows: &'a BTreeMap<RowKey, Row>, target: &RowKey) -> Option<&'a Row> {
    rows.get(&mark_key_of(target))
        .filter(|row| matches!(row.read::<Mark>(), Some(Mark::Deleted { .. })))
        .or_else(|| rows.get(&mark_key_in(TABLE_DELETE_MARK, target)))
}

struct Locations<'a> {
    target: &'a RowKey,
    main: Option<VersionId>,
    beside: BTreeMap<VersionId, RowKey>,
}

impl Locations<'_> {
    fn source(&self, id: VersionId) -> Option<&RowKey> {
        if self.main == Some(id) {
            Some(self.target)
        } else {
            self.beside.get(&id)
        }
    }
}

struct Copied<'a> {
    state: KeyState,
    main: Option<VersionId>,
    beside: Vec<(VersionId, &'a RowKey)>,
    dropped: Vec<Name>,
}

impl<'a> Copied<'a> {
    fn read(
        target: &RowKey,
        rows: &BTreeMap<RowKey, Row>,
        kept: &KeptOut,
        beside: &'a BTreeSet<RowKey>,
    ) -> Self {
        let mut copy = KeyState::default();
        let mut incoming = Vec::with_capacity(beside.len());
        let mut dropped = Vec::new();
        let main = match rows.get(target) {
            Some(row) if kept.keeps_out(target, &row.stamp) => {
                dropped.push(row.kind.clone());
                None
            }
            row => row,
        };
        if let Some(row) = main {
            copy.add_version(row.clone());
        }
        for key in beside {
            if let Some(row) = rows.get(key)
                && let Ok(version) = row.read_in_form::<VersionBeside>()
                && version.key == *target
            {
                if kept.keeps_out(target, &version.row.stamp) {
                    dropped.push(row.kind.clone());
                } else {
                    incoming.push((VersionId::of_row(&version.row), key));
                    copy.add_version(version.row);
                }
            }
        }
        if let Some(mut vector) = rows
            .get(&seen_key(target))
            .and_then(|r| r.read_in_form::<VersionsSeen>().ok())
        {
            // A suppressed write cannot advance the receiver's clock. Active deletes still count.
            if !dropped.is_empty() {
                vector.seen.clear();
            }
            copy.observe(vector);
        }
        if main.is_none()
            && !copy.is_deleted()
            && let Some(mark) = delete_in(rows, target)
        {
            copy.add_delete(VersionId::of_row(mark));
        }
        Self {
            state: copy,
            main: main.map(VersionId::of_row),
            beside: incoming,
            dropped,
        }
    }
}

/// An image uses all raw rows, including unknown kinds. Approval compares the rows visible
/// through its View, which can be narrower than a whole snapshot.
pub(super) enum Live<'a> {
    Image(&'a BTreeMap<RowKey, Row>),
    Approval(&'a dyn View),
}

impl Live<'_> {
    fn get(&self, key: &RowKey) -> Option<Cow<'_, Row>> {
        match self {
            Self::Image(rows) => rows.get(key).map(Cow::Borrowed),
            Self::Approval(view) => view.get(key).map(Cow::Owned),
        }
    }
}

pub(super) struct CopyJoin<'a> {
    live: Live<'a>,
    pub(super) state: KeyState,
    rows: &'a BTreeMap<RowKey, Row>,
    local: Locations<'a>,
    incoming: Locations<'a>,
}

impl<'a> CopyJoin<'a> {
    pub(super) fn read(
        view: &dyn View,
        target: &'a RowKey,
        live: Live<'a>,
        rows: &'a BTreeMap<RowKey, Row>,
        kept: &KeptOut,
        beside: &BTreeSet<RowKey>,
    ) -> Option<Self> {
        let copy = Copied::read(target, rows, kept, beside);
        if copy.state.seen.is_empty() {
            return None;
        }

        let (local, others): (BTreeMap<_, _>, Vec<_>) = read_beside(view, target)
            .into_iter()
            .map(|(key, id, row)| ((id, key), row))
            .unzip();
        let local = Locations {
            target,
            main: live.get(target).as_deref().map(VersionId::of_row),
            beside: local,
        };
        let state = state_from_rows(view, target, view.get(target), others);
        Some(Self {
            state: join_states(&state, &copy.state, |_| true),
            live,
            rows,
            local,
            incoming: Locations {
                target,
                main: copy.main,
                beside: copy
                    .beside
                    .into_iter()
                    .map(|(id, key)| (id, key.clone()))
                    .collect(),
            },
        })
    }

    pub(super) fn local_beside(&self) -> impl Iterator<Item = &RowKey> {
        self.local.beside.values()
    }

    /// A change with no row means the previous occupant's companion must be removed.
    pub(super) fn companions(
        &self,
        view: &dyn View,
        id: VersionId,
        dest: &RowKey,
    ) -> impl Iterator<Item = (RowKey, Option<Id>, Option<Row>)> {
        let local = self.local.source(id);
        let incoming = self.incoming.source(id);
        [lineage_key, holders_key]
            .into_iter()
            .filter_map(move |key_of| {
                let src = local.and_then(|key| self.live.get(&key_of(key)));
                let copied = incoming.and_then(|key| self.rows.get(&key_of(key)));
                let key = key_of(dest);
                let resolved = if key.table == core_memory::shapes::TABLE_LINEAGE {
                    resolve_version_lineage(view, src.as_deref(), copied)
                } else {
                    resolve_version_holders(view, src.as_deref(), copied)
                };
                let before = self.live.get(&key);
                if resolved.as_ref() == before.as_deref() {
                    return None;
                }
                Some((key, before.map(|r| r.version()), resolved))
            })
    }
}

/// A restore into an empty store cannot bring back any version excluded by the copy's own
/// marks. If another version takes the live slot its metadata must move with it.
pub(super) fn sanitize_empty(
    rows: &[(RowKey, Row)],
    kept: &KeptOut,
) -> Option<(Vec<(RowKey, Row)>, Vec<Name>)> {
    if kept.is_empty() {
        return None;
    }
    let mut targets = BTreeMap::<RowKey, BTreeSet<RowKey>>::new();
    for (key, row) in rows {
        if let Some((target, _)) = parse_version_beside_key(key) {
            if kept.contains(&target) {
                targets.entry(target).or_default().insert(key.clone());
            }
        } else if let Some(target) = row_of_seen_key(key).filter(|key| kept.contains(key)) {
            targets.entry(target).or_default();
        } else if key.table == core_memory::shapes::TABLE_MARK
            && matches!(row.read::<Mark>(), Some(Mark::Erased { .. }))
            && let Some(target) = crate::unit::marked_by(key)
        {
            targets.entry(target).or_default();
        }
    }
    if targets.is_empty() {
        return None;
    }
    let mut by_key: BTreeMap<_, _> = rows.iter().cloned().collect();
    let mut dropped = Vec::new();
    let mut changed = false;

    for (target, beside) in targets {
        let sk = seen_key(&target);
        let rep_mark = mark_key_in(TABLE_DELETE_MARK, &target);
        let erase = by_key
            .get(&mark_key_of(&target))
            .is_some_and(|r| matches!(r.read::<Mark>(), Some(Mark::Erased { .. })));
        if erase {
            let before = by_key.len();
            for key in std::iter::once(&target).chain(&beside) {
                if let Some(row) = by_key.remove(key) {
                    dropped.push(row.kind);
                }
                by_key.remove(&lineage_key(key));
                by_key.remove(&holders_key(key));
            }
            by_key.remove(&sk);
            by_key.remove(&rep_mark);
            changed |= by_key.len() != before;
            continue;
        }

        let copy = Copied::read(&target, &by_key, kept, &beside);
        if copy.dropped.is_empty() {
            continue;
        }
        changed = true;
        dropped.extend(copy.dropped);
        let sanitized = join_states(&KeyState::default(), &copy.state, |_| true);
        let (winner, others) = winner_and_beside(&sanitized);
        let vector = sanitized.to_versions_seen();
        let old_vector = by_key.remove(&sk);
        let delete = delete_in(&by_key, &target);
        let live = winner.map(|(_, row)| row);
        if !vector.seen.is_empty() && !vector.is_implicit_for(live, !others.is_empty()) {
            let place = live
                .or_else(|| others.first().map(|(_, row)| *row))
                .or(old_vector.as_ref())
                .or(delete)
                .map(|row| row.place);
            let newest = [old_vector.as_ref(), live, delete]
                .into_iter()
                .flatten()
                .max_by(|a, b| crate::merge::later(a, b));
            if let (Some(place), Some(row)) = (place, newest) {
                let d = seen_draft(&target, place, &vector);
                by_key.insert(sk, Row::new(d.kind, d.place, row.stamp, d.body));
            }
        }

        let mut restored = BTreeMap::new();
        if let Some((id, row)) = winner {
            by_key.remove(&rep_mark);
            restored.insert(id, (target.clone(), row.clone()));
        }
        for (id, row) in others {
            restored.insert(id, version_beside_row(&target, row));
        }

        // A saved copy can name one write under several side keys. Keep the last
        // present lineage and holder list independently, unless the main row owns both.
        let sources = copy
            .beside
            .into_iter()
            .filter(|(id, _)| Some(*id) != copy.main)
            .chain(copy.main.map(|id| (id, &target)));
        let mut companions = Vec::new();
        for (id, src) in sources {
            if let Some((dest, _)) = restored.get(&id) {
                for key_of in [lineage_key, holders_key] {
                    if let Some(row) = by_key.remove(&key_of(src)) {
                        companions.push((key_of(dest), row));
                    }
                }
            }
        }
        for key in std::iter::once(&target).chain(&beside) {
            by_key.remove(key);
            by_key.remove(&lineage_key(key));
            by_key.remove(&holders_key(key));
        }
        by_key.extend(restored.into_values());
        by_key.extend(companions);
    }
    changed.then(|| (by_key.into_iter().collect(), dropped))
}
