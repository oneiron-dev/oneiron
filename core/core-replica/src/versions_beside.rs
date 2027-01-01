//! Concurrent versions of a row whose kind declares `WrittenApart::BothStand`.
//!
//! Each key has a causal state `(versions, deletes, seen)`:
//! - `versions`: standing live versions, each uniquely named by `(stamp.machine, stamp.when)`
//!   (exact because [`crate::merge::stamp_from`] prevents a machine from writing or deleting one
//!   key twice at the same moment).
//! - `deletes`: standing observed-remove delete tombstones (for `BothStand` kinds, a delete on A
//!   against an unseen edit on B keeps the row deleted while keeping B's edit in
//!   [`TABLE_VERSION_BESIDE`] until settled).
//! - `seen`: per-machine latest moment of writes/deletes to this key absorbed by this copy.
//!
//! Storage layout:
//! - [`TABLE_VERSIONS_SEEN`] (`replica.versions_seen`): one row per key, omitted whenever only
//!   one machine has ever written the live row and no version beside or delete stands (zero extra
//!   bytes for single-machine rows).
//! - [`TABLE_VERSION_BESIDE`] (`replica.version_beside`): one row per standing version beside
//!   (either beside a winning live version or beside a delete), storing the whole row at its own
//!   place, with its own readers and its own stamp. Each version beside keeps its own lineage
//!   (`memory.lineage`), holders list (`memory.holders`), and large-byte uses keyed by its own
//!   `version_beside` key.

use crate::merge::{AnyMark, MergeRule, later, rule_for};
use crate::unit::{mark_key_in, marked_by};
use crate::{TABLE_DELETE_MARK, draft_in_form};
use core_base::fingerprint::Id;
use core_base::register::{Name, Register};
use core_memory::shapes::TABLE_MARK;
use core_memory::{
    Body, Lineage, Mark, entities_of_part, entity_key, holders_key, lineage_key,
    lineage_of, mark_key_of, seal_arrival,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, Op, Row, RowKey, Stamp, View, Want};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Per key, the version vector of writes/deletes absorbed for a `BothStand` row.
pub const TABLE_VERSIONS_SEEN: Name = Name::new("replica.versions_seen");
pub const KIND_VERSIONS_SEEN: Name = Name::new("replica.versions_seen");

/// One row per standing version beside (either beside a live row or beside a delete mark).
pub const TABLE_VERSION_BESIDE: Name = Name::new("replica.version_beside");
pub const KIND_VERSION_BESIDE: Name = Name::new("replica.version_beside");

/// The identity of one version (or observed-remove delete) of a `BothStand` row:
/// `(stamp.machine, stamp.when)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VersionId {
    pub machine: Id,
    pub moment: Moment,
}

impl VersionId {
    pub fn of_stamp(stamp: &Stamp) -> VersionId {
        VersionId {
            machine: stamp.machine,
            moment: stamp.when,
        }
    }

    pub fn of_row(row: &Row) -> VersionId {
        VersionId::of_stamp(&row.stamp)
    }
}

/// Stored body of a [`TABLE_VERSIONS_SEEN`] row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionsSeen {
    /// For each machine that wrote or deleted this key, the latest moment seen here.
    pub seen: BTreeMap<Id, Moment>,
    /// Active observed-remove delete tombstones. Empty when the row is not deleted; omitted from
    /// stored bytes when empty.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub deletes: BTreeSet<VersionId>,
}

fn record_latest(seen: &mut BTreeMap<Id, Moment>, machine: Id, moment: Moment) {
    seen.entry(machine)
        .and_modify(|latest| *latest = (*latest).max(moment))
        .or_insert(moment);
}

impl VersionsSeen {
    pub fn covers(&self, id: VersionId) -> bool {
        self.seen.get(&id.machine).is_some_and(|m| *m >= id.moment)
    }

    pub fn record(&mut self, machine: Id, moment: Moment) {
        record_latest(&mut self.seen, machine, moment);
    }

    pub fn join_seen(&mut self, other: &BTreeMap<Id, Moment>) {
        for (machine, moment) in other {
            self.record(*machine, *moment);
        }
    }

    /// True when this vector equals the implicit single-machine vector of the live row alone:
    /// no deletes, no versions beside, one machine matching `live.stamp`.
    pub fn is_implicit_for(&self, live: Option<&Row>, has_beside: bool) -> bool {
        !has_beside
            && self.deletes.is_empty()
            && live.is_some_and(|r| {
                self.seen.len() == 1 && self.seen.get(&r.stamp.machine) == Some(&r.stamp.when)
            })
    }
}

/// Stored body of a [`TABLE_VERSION_BESIDE`] row: the target row's key and the version row whole.
/// The outer stored row sits at `row.place` with `row.readers` and `row.stamp`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionBeside {
    pub key: RowKey,
    pub row: Row,
}

/// Arguments of `replica.settle_versions`. Lives here so both `core-gate-read` (for power
/// judgement) and `core-gate-bodies` / `core-gate` share one exact wire shape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleVersionsArgs {
    pub row: RowKey,
    /// The version to write anew at `row` (keeping its first writer in `stamp.who`), or `None`
    /// when letting unseen edits beside a delete go while keeping the row deleted.
    pub keep: Option<VersionId>,
    /// Version ids to drop; any version not named in `keep` or `let_go` stays beside.
    #[serde(default)]
    pub let_go: Vec<VersionId>,
}

/// Full causal state of one `BothStand` key on one replica.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyState {
    pub versions: BTreeMap<VersionId, Row>,
    pub deletes: BTreeSet<VersionId>,
    pub seen: BTreeMap<Id, Moment>,
}

impl KeyState {
    pub fn covers(&self, id: VersionId) -> bool {
        self.seen.get(&id.machine).is_some_and(|m| *m >= id.moment)
    }

    pub fn record(&mut self, machine: Id, moment: Moment) {
        record_latest(&mut self.seen, machine, moment);
    }

    pub(crate) fn add_version(&mut self, row: Row) {
        let id = VersionId::of_row(&row);
        self.record(id.machine, id.moment);
        self.versions.insert(id, row);
    }

    pub(crate) fn add_delete(&mut self, id: VersionId) {
        self.record(id.machine, id.moment);
        self.deletes.insert(id);
    }

    pub(crate) fn observe(&mut self, vector: VersionsSeen) {
        for (machine, at) in vector.seen {
            self.record(machine, at);
        }
        for id in vector.deletes {
            self.add_delete(id);
        }
    }

    pub fn is_deleted(&self) -> bool {
        !self.deletes.is_empty()
    }

    pub fn to_versions_seen(&self) -> VersionsSeen {
        VersionsSeen {
            seen: self.seen.clone(),
            deletes: self.deletes.clone(),
        }
    }
}

pub fn is_versions_beside_table(table: &Name) -> bool {
    *table == TABLE_VERSIONS_SEEN || *table == TABLE_VERSION_BESIDE
}

/// Key of `row`'s [`TABLE_VERSIONS_SEEN`] entry.
pub fn seen_key(row: &RowKey) -> RowKey {
    RowKey::new(
        TABLE_VERSIONS_SEEN,
        postcard::to_allocvec(row).expect("a row key encodes"),
    )
}

/// Inverse of [`seen_key`]; fails closed on non-canonical bytes.
pub fn row_of_seen_key(key: &RowKey) -> Option<RowKey> {
    if key.table != TABLE_VERSIONS_SEEN {
        return None;
    }
    let row: RowKey = postcard::from_bytes(&key.key).ok()?;
    (seen_key(&row) == *key).then_some(row)
}

/// Prefix of every [`TABLE_VERSION_BESIDE`] row belonging to `row`.
/// Self-delimiting because postcard encodes `RowKey` with length-prefixed fields.
pub fn version_beside_prefix(row: &RowKey) -> Vec<u8> {
    postcard::to_allocvec(row).expect("a row key encodes")
}

/// Key of one standing version beside `row`, uniquely addressed by `(row, id)`.
pub fn version_beside_key(row: &RowKey, id: VersionId) -> RowKey {
    let mut k = version_beside_prefix(row);
    k.extend_from_slice(&id.machine.to_stored());
    k.extend_from_slice(&id.moment.0.to_be_bytes());
    RowKey::new(TABLE_VERSION_BESIDE, k)
}

/// Inverse of [`version_beside_key`]; fails closed on non-canonical bytes.
pub fn parse_version_beside_key(key: &RowKey) -> Option<(RowKey, VersionId)> {
    if key.table != TABLE_VERSION_BESIDE {
        return None;
    }
    let (row, rest) = postcard::take_from_bytes::<RowKey>(&key.key).ok()?;
    if rest.len() != 41 {
        return None;
    }
    let machine = Id::from_stored(&rest[..33])?;
    let moment = Moment(u64::from_be_bytes(rest[33..41].try_into().ok()?));
    let id = VersionId { machine, moment };
    (version_beside_key(&row, id) == *key).then_some((row, id))
}

/// Draft of a [`TABLE_VERSIONS_SEEN`] row.
pub fn seen_draft(row: &RowKey, place: Place, vs: &VersionsSeen) -> Draft {
    draft_in_form(seen_key(row), KIND_VERSIONS_SEEN, place, vs)
}

/// Exact stored `(key, Row)` of a [`TABLE_VERSION_BESIDE`] entry, keeping `version.stamp`,
/// `version.place`, and `version.readers` so every machine builds the exact same bytes.
pub fn version_beside_row(target: &RowKey, version: &Row) -> (RowKey, Row) {
    let draft = version_beside_draft(target, version);
    let row =
        Row::new(draft.kind, draft.place, version.stamp, draft.body).with_readers(draft.readers);
    (draft.key, row)
}

/// Draft of a [`TABLE_VERSION_BESIDE`] row (when written in a batch).
pub fn version_beside_draft(target: &RowKey, version: &Row) -> Draft {
    draft_in_form(
        version_beside_key(target, VersionId::of_row(version)),
        KIND_VERSION_BESIDE,
        version.place,
        &VersionBeside {
            key: target.clone(),
            row: version.clone(),
        },
    )
    .with_readers(version.readers.clone())
}

pub fn read_seen(view: &dyn View, row: &RowKey) -> Option<VersionsSeen> {
    view.get(&seen_key(row))?
        .read_in_form::<VersionsSeen>()
        .ok()
}

pub fn read_beside(view: &dyn View, row: &RowKey) -> Vec<(RowKey, VersionId, Row)> {
    let prefix = version_beside_prefix(row);
    view.scan(&TABLE_VERSION_BESIDE, &prefix)
        .into_iter()
        .filter_map(|(bytes, outer)| {
            let vb_key = RowKey::new(TABLE_VERSION_BESIDE, bytes);
            let (target, vid) = parse_version_beside_key(&vb_key)?;
            if target != *row {
                return None;
            }
            let body = outer.read_in_form::<VersionBeside>().ok()?;
            if body.key != *row || VersionId::of_row(&body.row) != vid {
                return None;
            }
            Some((vb_key, vid, body.row))
        })
        .collect()
}

/// True when `view` currently holds a delete mark (Memory's `Mark::Deleted` or Replica's
/// `DeleteMark`) for `key`, returning that mark row.
pub fn delete_mark_row_here(view: &dyn View, key: &RowKey) -> Option<(RowKey, Row)> {
    let mem_key = mark_key_of(key);
    if let Some(row) = view.get(&mem_key)
        && matches!(row.read::<Mark>(), Some(Mark::Deleted { .. }))
    {
        return Some((mem_key, row));
    }
    let rep_key = mark_key_in(TABLE_DELETE_MARK, key);
    if let Some(row) = view.get(&rep_key) {
        return Some((rep_key, row));
    }
    None
}

/// Reads the full causal state of `key` from `view`.
pub fn read_local_state(view: &dyn View, key: &RowKey) -> KeyState {
    let beside = read_beside(view, key).into_iter().map(|(_, _, row)| row);
    state_from_rows(view, key, view.get(key), beside)
}

/// Reuse the snapshot of the versions whose companion rows may have to move at receive.
pub(crate) fn state_from_rows(
    view: &dyn View,
    key: &RowKey,
    live: Option<Row>,
    beside: impl IntoIterator<Item = Row>,
) -> KeyState {
    let mut state = KeyState::default();
    let absent = live.is_none();
    for row in live.into_iter().chain(beside) {
        state.add_version(row);
    }
    if let Some(vector) = read_seen(view, key) {
        state.observe(vector);
    } else if absent && let Some((_, mark)) = delete_mark_row_here(view, key) {
        state.add_delete(VersionId::of_row(&mark));
    }
    state
}

/// Content equality for deduplicating two standing versions of a `BothStand` row:
/// kind, place, readers, and body (never the stamp).
pub fn same_version_content(a: &Row, b: &Row) -> bool {
    a.kind == b.kind && a.place == b.place && a.readers == b.readers && a.body == b.body
}

/// Pure observed-remove join of `local` and `arriving`.
///
/// `sender_admits` checks whether the sending peer's carriage admits a local version's place:
/// a peer that does not carry a place can never drop a local standing version at that place.
pub fn join_states(
    local: &KeyState,
    arriving: &KeyState,
    sender_admits: impl Fn(&Place) -> bool,
) -> KeyState {
    let mut versions: BTreeMap<VersionId, Row> = BTreeMap::new();
    for (id, row) in &local.versions {
        if arriving.versions.contains_key(id) || !arriving.covers(*id) || !sender_admits(&row.place)
        {
            versions.insert(*id, row.clone());
        }
    }
    for (id, row) in &arriving.versions {
        if local.versions.contains_key(id) || !local.covers(*id) {
            versions
                .entry(*id)
                .and_modify(|existing| {
                    if later(existing, row) == Ordering::Less {
                        *existing = row.clone();
                    }
                })
                .or_insert_with(|| row.clone());
        }
    }

    let mut deletes: BTreeSet<VersionId> = BTreeSet::new();
    for d in &local.deletes {
        if arriving.deletes.contains(d) || !arriving.covers(*d) {
            deletes.insert(*d);
        }
    }
    for d in &arriving.deletes {
        if local.deletes.contains(d) || !local.covers(*d) {
            deletes.insert(*d);
        }
    }

    let mut seen = local.seen.clone();
    for (machine, moment) in &arriving.seen {
        record_latest(&mut seen, *machine, *moment);
    }
    for id in versions.keys().chain(&deletes) {
        record_latest(&mut seen, id.machine, id.moment);
    }

    // Two standing versions with the same kind, place, readers and body are one: the later.
    let mut deduped: Vec<(VersionId, Row)> = Vec::with_capacity(versions.len());
    for (id, row) in versions {
        if let Some(pos) = deduped
            .iter()
            .position(|(_, kept)| same_version_content(kept, &row))
        {
            if later(&deduped[pos].1, &row) == Ordering::Less {
                deduped[pos] = (id, row);
            }
        } else {
            deduped.push((id, row));
        }
    }
    let versions = deduped.into_iter().collect();

    KeyState {
        versions,
        deletes,
        seen,
    }
}

/// Projects `state` into `(standing_at_key, versions_beside)` ordered latest-first by [`later`].
/// When `state.deletes` is non-empty, hard delete outranks: nothing stands at the key and every
/// surviving unseen version stands beside the delete.
pub fn winner_and_beside(state: &KeyState) -> (Option<(VersionId, &Row)>, Vec<(VersionId, &Row)>) {
    let mut ordered: Vec<(VersionId, &Row)> =
        state.versions.iter().map(|(id, r)| (*id, r)).collect();
    ordered.sort_by(|(_, a), (_, b)| later(b, a));
    let winner = (!state.is_deleted() && !ordered.is_empty()).then(|| ordered.remove(0));
    (winner, ordered)
}

/// Filters `state` for a peer whose carriage satisfies `peer_admits`: every version at an
/// unadmitted place is left out AND removed/clamped out of `seen`, so the peer's next answer
/// cannot drop that version here.
pub fn filter_for_peer(state: &KeyState, peer_admits: impl Fn(&Place) -> bool) -> KeyState {
    let mut admitted: BTreeMap<VersionId, Row> = BTreeMap::new();
    let mut min_excluded: BTreeMap<Id, Moment> = BTreeMap::new();
    for (id, row) in &state.versions {
        if peer_admits(&row.place) {
            admitted.insert(*id, row.clone());
        } else {
            min_excluded
                .entry(id.machine)
                .and_modify(|m| *m = (*m).min(id.moment))
                .or_insert(id.moment);
        }
    }
    // Rebuild each excluded machine's clock only from admitted writes and deletes strictly
    // before its first excluded write. Retaining its old clock could let the peer delete that write.
    let mut seen = state.seen.clone();
    seen.retain(|machine, _| !min_excluded.contains_key(machine));
    for id in admitted.keys().chain(&state.deletes) {
        if min_excluded.get(&id.machine).is_none_or(|cut| id.moment < *cut) {
            record_latest(&mut seen, id.machine, id.moment);
        }
    }
    KeyState {
        versions: admitted,
        deletes: state.deletes.clone(),
        seen,
    }
}

fn past(m: Moment) -> Moment {
    Moment(m.0.saturating_add(1))
}

/// Strict lower bound for the next write/delete/settle moment on `key`: strictly past every
/// standing version, every entry in `versions_seen`, every version beside, and any delete mark.
pub fn next_moment(view: &dyn View, key: &RowKey, at: Moment) -> Moment {
    let mut from = at;
    if let Some(held) = view.get(key) {
        from = from.max(past(held.stamp.when));
    }
    if let Some(vs) = read_seen(view, key) {
        for m in vs.seen.values() {
            from = from.max(past(*m));
        }
        for d in &vs.deletes {
            from = from.max(past(d.moment));
        }
    }
    for (_, _, v) in read_beside(view, key) {
        from = from.max(past(v.stamp.when));
    }
    if let Some((_, mark_row)) = delete_mark_row_here(view, key) {
        from = from.max(past(mark_row.stamp.when));
        if mark_row.kind == crate::KIND_DELETE_MARK {
            from = from.max(past(crate::reach::delete_mark_of(&mark_row).at));
        }
    }
    from
}

fn is_both_stand_kind(kinds: &Register<KindDecl>, kind: &Name, table: &Name) -> bool {
    let decl = kinds.get(kind);
    decl.is_some_and(|d| d.travels())
        && rule_for(decl, table, MergeRule::LaterStamp) == MergeRule::BothStand
}

fn key_is_both_stand(
    view: &dyn View,
    kinds: &Register<KindDecl>,
    key: &RowKey,
    kind: Option<&Name>,
) -> bool {
    if let Some(k) = kind
        && is_both_stand_kind(kinds, k, &key.table)
    {
        return true;
    }
    if let Some(held) = view.get(key)
        && is_both_stand_kind(kinds, &held.kind, &key.table)
    {
        return true;
    }
    view.get(&seen_key(key)).is_some()
}

/// Joins the local `BothStand` upkeep into a non-arrival commit (called from `core-gate/src/commit.rs`
/// right beside `stamp_from`, so an act and a tick behave identically).
///
/// - Zero store lookups when `batch` touches no `BothStand` row or mark.
/// - A local write replaces the version at the key only; versions beside stay untouched; `seen`
///   absorbs the replaced version and the new write; no `versions_seen` row is written when only
///   one machine ever wrote the row and nothing stands beside.
/// - A local delete records an observed-remove delete tombstone in `versions_seen` (while leaving
///   any already-standing versions beside untouched; an erase takes everything in [`erased_with`]).
pub fn for_local_commit(
    before: &dyn View,
    kinds: &Register<KindDecl>,
    batch: &Batch,
    arrived_ops: &[Op],
    is_arrival: bool,
    stamp: &Stamp,
) -> Batch {
    if is_arrival {
        return Batch::new();
    }
    // Fast path: inspect `batch.wants` (and non-arrival pre-stamped ops like `memory.open_held`)
    // without touching the store unless a BothStand kind or mark appears.
    let mut puts_seen_already: BTreeSet<RowKey> = BTreeSet::new();
    let mut erased_targets: BTreeSet<RowKey> = BTreeSet::new();
    let mut candidate_puts: Vec<(RowKey, Place, Id, Moment)> = Vec::new();
    let mut candidate_deletes: Vec<(RowKey, Place)> = Vec::new();

    for want in &batch.wants {
        if let Want::Put(d) = want {
            if d.key.table == TABLE_VERSIONS_SEEN {
                if let Some(target) = row_of_seen_key(&d.key) {
                    puts_seen_already.insert(target);
                }
            } else if d.key.table == TABLE_MARK {
                if let Some(target) = core_memory::row_of_mark_key(&d.key) {
                    match postcard::from_bytes::<Mark>(&d.body) {
                        Ok(Mark::Erased { .. }) => {
                            erased_targets.insert(target);
                        }
                        Ok(Mark::Deleted { ref kind, .. }) => {
                            if key_is_both_stand(before, kinds, &target, kind.as_ref()) {
                                candidate_deletes.push((target, d.place));
                            }
                        }
                        _ => {}
                    }
                }
            } else if d.key.table == TABLE_DELETE_MARK {
                if let Some(target) = marked_by(&d.key)
                    && key_is_both_stand(before, kinds, &target, None)
                {
                    candidate_deletes.push((target, d.place));
                }
            } else if is_both_stand_kind(kinds, &d.kind, &d.key.table) {
                candidate_puts.push((d.key.clone(), d.place, stamp.machine, stamp.when));
            }
        }
    }
    for op in arrived_ops {
        if let Op::Put { key, row } = op {
            if key.table == TABLE_VERSIONS_SEEN {
                if let Some(target) = row_of_seen_key(key) {
                    puts_seen_already.insert(target);
                }
            } else if is_both_stand_kind(kinds, &row.kind, &key.table) {
                candidate_puts.push((key.clone(), row.place, row.stamp.machine, row.stamp.when));
            }
        }
    }

    if candidate_puts.is_empty() && candidate_deletes.is_empty() {
        return Batch::new();
    }

    // Track last action per key (a delete followed by a put in one batch is a put).
    let mut final_puts: BTreeMap<RowKey, (Place, Id, Moment)> = BTreeMap::new();
    for (k, place, machine, when) in candidate_puts {
        final_puts.insert(k, (place, machine, when));
    }
    let mut final_deletes: BTreeMap<RowKey, Place> = BTreeMap::new();
    for (k, place) in candidate_deletes {
        if !final_puts.contains_key(&k) && !erased_targets.contains(&k) {
            final_deletes.insert(k, place);
        }
    }

    let mut out = Batch::new();

    for (key, (place, put_machine, put_when)) in final_puts {
        if puts_seen_already.contains(&key) || erased_targets.contains(&key) {
            continue;
        }
        // If a prior delete mark stood on this key (plain table rewrite after delete), lift it so
        // the rewritten row stands cleanly and is sent again.
        if let Some((mk, mrow)) = delete_mark_row_here(before, &key)
            && !batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Delete(k) if *k == mk))
        {
            out = out
                .expect(mk.clone(), Expected::Version(mrow.version()))
                .delete(mk);
        }
        let mut vs = read_local_state(before, &key).to_versions_seen();
        vs.record(put_machine, put_when);
        vs.deletes.clear();
        let has_beside = !before
            .scan(&TABLE_VERSION_BESIDE, &version_beside_prefix(&key))
            .is_empty();
        let implicit = !has_beside
            && vs.deletes.is_empty()
            && vs.seen.len() == 1
            && vs.seen.get(&put_machine) == Some(&put_when);
        let sk = seen_key(&key);
        let existing = before.get(&sk);
        if implicit {
            if let Some(old) = existing {
                out = out
                    .expect(sk.clone(), Expected::Version(old.version()))
                    .delete(sk);
            }
        } else {
            let exp = existing.map_or(Expected::Absent, |old| Expected::Version(old.version()));
            out = out.expect(sk, exp).put(seen_draft(&key, place, &vs));
        }
    }

    for (key, place) in final_deletes {
        if puts_seen_already.contains(&key) {
            continue;
        }
        let mut vs = read_local_state(before, &key).to_versions_seen();
        vs.record(stamp.machine, stamp.when);
        vs.deletes.clear();
        vs.deletes.insert(VersionId::of_stamp(stamp));
        let sk = seen_key(&key);
        let exp = before
            .get(&sk)
            .map_or(Expected::Absent, |old| Expected::Version(old.version()));
        out = out.expect(sk, exp).put(seen_draft(&key, place, &vs));
    }

    out
}

/// Removes every `versions_seen`, `version_beside` (plus each version beside's lineage and holders
/// list) belonging to any key in `erased`, any `version_beside` of a part of an entity in `erased`
/// (a part deleted earlier, an edit of a document say, is no row the erase walks, while a version
/// its delete had not seen stands beside), AND any `version_beside` whose own lineage derives from
/// a key in `erased`.
///
/// Costs nothing when `erased` is empty; when `TABLE_VERSION_BESIDE` is empty, scans zero rows.
pub fn erased_with(
    view: &dyn View,
    erased: &[RowKey],
    already_deleted: &BTreeSet<RowKey>,
) -> Batch {
    if erased.is_empty() {
        return Batch::new();
    }
    let erased_set: BTreeSet<&RowKey> = erased.iter().collect();
    let mut batch = Batch::new();
    let mut done: BTreeSet<RowKey> = already_deleted.clone();

    let delete_one = |batch: &mut Batch, done: &mut BTreeSet<RowKey>, key: &RowKey| {
        if done.contains(key) {
            return;
        }
        if let Some(row) = view.get(key) {
            done.insert(key.clone());
            *batch = std::mem::take(batch)
                .expect(key.clone(), Expected::Version(row.version()))
                .delete(key.clone());
        }
    };

    for target in erased {
        delete_one(&mut batch, &mut done, &seen_key(target));
        for (vb_key, _, _) in read_beside(view, target) {
            delete_one(&mut batch, &mut done, &vb_key);
            delete_one(&mut batch, &mut done, &lineage_key(&vb_key));
            delete_one(&mut batch, &mut done, &holders_key(&vb_key));
        }
    }

    // Any version_beside of a part of an erased entity goes too, and any whose lineage names an
    // erased source (DERIVED_ON_ERASE).
    if !view
        .scan_range(&TABLE_VERSION_BESIDE, &[], None, 1)
        .is_empty()
    {
        for (bytes, _) in view.scan(&TABLE_VERSION_BESIDE, &[]) {
            let vb_key = RowKey::new(TABLE_VERSION_BESIDE, bytes);
            if done.contains(&vb_key) {
                continue;
            }
            let mut part_of = parse_version_beside_key(&vb_key)
                .into_iter()
                .flat_map(|(target, _)| entities_of_part(&target))
                .map(entity_key);
            if part_of.any(|entity| erased_set.contains(&entity))
                || lineage_of(view, &vb_key)
                    .is_some_and(|lin| lin.sources.keys().any(|src| erased_set.contains(src)))
            {
                delete_one(&mut batch, &mut done, &vb_key);
                delete_one(&mut batch, &mut done, &lineage_key(&vb_key));
                delete_one(&mut batch, &mut done, &holders_key(&vb_key));
            }
        }
    }

    batch
}

/// Checks whether a mark row in `TABLE_MARK` or `TABLE_DELETE_MARK` is a delete mark (not erase).
pub fn is_delete_mark_row(key: &RowKey, row: &Row) -> bool {
    matches!(AnyMark::read(row, &key.table), Some(m) if m.keeps_out() && !m.is_erase())
}

/// True when `table` may hold rows settled by `replica.settle_versions`: rejects every core-only
/// table (`gate.*`, `replica.*`, `vault.*`, `grant.*`, etc.) and every Memory side/system/record/
/// edge table (`memory.mark`, `memory.lineage`, `memory.holders`, `memory.index.*`,
/// `memory.record`, etc.), admitting only user pack tables and Memory content tables that can hold
/// `BothStand` kinds (`memory.entity`, `memory.claim`, and `memory.document` for its edits of the
/// old form alone: [`settle_kind_allowed`] refuses its text and layout operations).
pub fn settle_table_allowed(table: &Name) -> bool {
    core_rows::store::core_only_table(table).is_none()
        && (!table.is_under(&core_rows::memory::MEMORY)
            || *table == core_rows::memory::TABLE_ENTITY
            || *table == core_rows::memory::TABLE_CLAIM
            || *table == core_memory::shapes::TABLE_DOCUMENT)
}

fn settleable(decl: &KindDecl, table: &Name) -> bool {
    decl.table == *table
        && decl.written_apart == core_rows::store::WrittenApart::BothStand
        && decl.shape != core_rows::store::Shape::Record
        && decl.written_apart_fits()
}

/// Only a valid BothStand declaration for this table can be settled.
pub fn settle_kind_allowed(kinds: &Register<KindDecl>, table: &Name, kind: &Name) -> bool {
    kinds.get(kind).is_some_and(|decl| settleable(decl, table))
}

/// True when at least one declared kind in `kinds` for `table` satisfies [`settle_kind_allowed`].
pub fn table_has_settleable_kind(kinds: &Register<KindDecl>, table: &Name) -> bool {
    kinds.iter().any(|d| settleable(&d.what, table))
}

/// An image or a replacement also carries the levels retained for the sources of this write.
fn grow_lineage(mut held: Lineage, arriving: Lineage) -> Lineage {
    for (key, level) in &arriving.kept_levels {
        if arriving.sources.contains_key(key) {
            held.kept_levels
                .entry(key.clone())
                .and_modify(|cur| *cur = (*cur).max(*level))
                .or_insert(*level);
        }
    }
    crate::receive::grown(held, arriving)
}

/// Resolve the lineage of one surviving write. Moving to the main slot must never inherit
/// another write's seals, sources or readers.
pub(crate) fn resolve_version_lineage(
    view: &dyn View,
    local: Option<&Row>,
    remote: Option<&Row>,
) -> Option<Row> {
    let Some(remote) = remote else {
        return local.cloned();
    };
    let Some(carried) = remote.read::<Lineage>() else {
        return Some(local.unwrap_or(remote).clone());
    };
    let sealed = seal_arrival(view, &carried);
    let readers = core_rows::readers::Readers::meet_fields(
        local.and_then(|row| row.readers.as_ref()),
        remote.readers.as_ref(),
    );
    let merged = match local {
        None => sealed,
        Some(row) => {
            let Some(held) = row.read::<Lineage>() else {
                return Some(row.clone());
            };
            let merged = grow_lineage(held.clone(), sealed);
            if merged == held && readers == row.readers {
                return Some(row.clone());
            }
            merged
        }
    };
    if merged == carried && readers == remote.readers {
        return Some(remote.clone());
    }
    let base = local.unwrap_or(remote);
    let stamp = if later(base, remote) == Ordering::Less {
        remote.stamp
    } else {
        base.stamp
    };
    Some(
        Row::new(
            base.kind.clone(),
            base.place,
            stamp,
            core_memory::stored::bytes(&merged),
        )
        .with_readers(readers),
    )
}

/// Only holders of the same write compete by stamp. A newer copy cannot restore an erased person.
pub(crate) fn resolve_version_holders(
    view: &dyn View,
    local: Option<&Row>,
    remote: Option<&Row>,
) -> Option<Row> {
    use core_rows::memory::Holders;
    let Some(remote) = remote else {
        return local.cloned();
    };
    if local.is_some_and(|row| later(row, remote) != Ordering::Less) {
        return local.cloned();
    }
    let Some(arrived) = remote.body::<Holders>() else {
        return Some(local.unwrap_or(remote).clone());
    };
    let filtered = crate::receive::without_the_erased(view, &arrived);
    if local.and_then(|row| row.body::<Holders>()).as_ref() == Some(&filtered) {
        return local.cloned();
    }
    if filtered == arrived {
        return Some(remote.clone());
    }
    let readers = core_rows::readers::Readers::meet_fields(
        local.and_then(|row| row.readers.as_ref()),
        remote.readers.as_ref(),
    );
    Some(
        Row::new(
            remote.kind.clone(),
            remote.place,
            remote.stamp,
            core_memory::stored::bytes(&filtered),
        )
        .with_readers(readers),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Axis;
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("test.versions_beside");

    fn tid(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn machine(n: u8) -> Id {
        Id::of(P, &[b"machine", &[n]])
    }

    fn world(n: u8) -> Place {
        Place::whole_world(Id::of(P, &[b"world", &[n]]))
    }

    fn project_place(w: u8, p: u8) -> Place {
        Place {
            world: Id::of(P, &[b"world", &[w]]),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::One(Id::of(P, &[b"project", &[p]])),
        }
    }

    fn make_row(m: u8, at: u64, place: Place, body: &[u8]) -> Row {
        Row::new(
            Name::new("test.doc"),
            place,
            Stamp {
                who: tid("writer"),
                when: Moment(at),
                basis: tid("basis"),
                machine: machine(m),
            },
            body.to_vec(),
        )
    }

    fn event(machine_index: u8, at: u64) -> VersionId {
        VersionId {
            machine: machine(machine_index),
            moment: Moment(at),
        }
    }

    fn state(
        rows: impl IntoIterator<Item = Row>,
        deletes: &[(u8, u64)],
        extra: &[(u8, u64)],
    ) -> KeyState {
        let versions: BTreeMap<_, _> = rows
            .into_iter()
            .map(|r| (VersionId::of_row(&r), r))
            .collect();
        let deletes: BTreeSet<_> = deletes.iter().map(|&(m, t)| event(m, t)).collect();
        let mut events: Vec<_> = versions.keys().chain(&deletes).copied().collect();
        events.extend(extra.iter().map(|&(m, t)| event(m, t)));
        events.sort_unstable();
        let seen = events
            .into_iter()
            .map(|id| (id.machine, id.moment))
            .collect();
        KeyState {
            versions,
            deletes,
            seen,
        }
    }

    fn arb_state(distinct_bodies: bool) -> impl Strategy<Value = KeyState> {
        let versions = prop::collection::vec((0u8..3, 1u64..=6, 0u8..4), 0..=4);
        let deletes = prop::collection::vec((0u8..3, 1u64..=6), 0..=2);
        let extra = prop::collection::vec((0u8..3, 1u64..=8), 0..=3);
        (versions, deletes, extra).prop_map(move |(versions, deletes, extra)| {
            let rows = versions.into_iter().map(|(m, t, b)| {
                let body = if distinct_bodies {
                    format!("m{m}-t{t}-b{b}")
                } else {
                    format!("b{b}")
                };
                make_row(m, t, world(1), body.as_bytes())
            });
            state(rows, &deletes, &extra)
        })
    }

    proptest! {
        #[test]
        fn join_is_commutative_and_idempotent(a in arb_state(false), b in arb_state(false)) {
            let ab = join_states(&a, &b, |_| true);
            prop_assert_eq!(&ab, &join_states(&b, &a, |_| true));
            // These rows differ only in body and stamp. Keep the newest write of each body.
            let mut canonical = a.clone();
            canonical.versions.retain(|_, row| {
                !a.versions.values().any(|other| {
                    other.body == row.body
                        && (other.stamp.when, other.stamp.machine)
                            > (row.stamp.when, row.stamp.machine)
                })
            });
            prop_assert_eq!(join_states(&a, &a, |_| true), canonical.clone());
            prop_assert_eq!(join_states(&canonical, &canonical, |_| true), canonical);
            prop_assert_eq!(join_states(&ab, &ab, |_| true), ab);
        }

        #[test]
        fn join_is_associative_on_distinct_writes(
            a in arb_state(true), b in arb_state(true), c in arb_state(true),
        ) {
            let left = join_states(&join_states(&a, &b, |_| true), &c, |_| true);
            let right = join_states(&a, &join_states(&b, &c, |_| true), |_| true);
            prop_assert_eq!(left, right);
        }

        #[test]
        fn peer_carriage_filter_never_drops_unadmitted_local_version(
            m in 0u8..3, t in 1u64..=10, n in 0u8..3, u in 1u64..=10,
        ) {
            prop_assume!((m, t) != (n, u));
            let admitted = project_place(1, 1);
            let visible = make_row(m, t, admitted, b"admitted");
            let hidden = make_row(n, u, project_place(1, 2), b"hidden");
            let local = state([visible.clone(), hidden], &[], &[]);
            let mut sent = filter_for_peer(&local, |p| *p == admitted);
            prop_assert_eq!(&sent.versions, &BTreeMap::from([(event(m, t), visible)]));
            prop_assert_eq!(
                join_states(&local, &sent, |p| *p == admitted),
                local.clone()
            );
            // Even a clock beyond the hidden write cannot remove it outside the sender's grant.
            sent.record(machine(n), Moment(u + 1));
            prop_assert_eq!(
                join_states(&local, &sent, |p| *p == admitted).versions,
                local.versions
            );
        }

        #[test]
        fn filter_for_peer_seen_clamp_law(
            versions in prop::collection::vec((0u8..3, 0u64..=8, any::<bool>(), 0u8..4), 0..=8),
            deletes in prop::collection::vec((0u8..3, 0u64..=8), 0..=4),
            extra in prop::collection::vec((0u8..3, 0u64..=10), 0..=4),
        ) {
            let shared = project_place(1, 1);
            let rows = versions.into_iter().map(|(m, t, allowed, b)| {
                let place = if allowed { shared } else { project_place(1, 2) };
                make_row(m, t, place, format!("m{m}-t{t}-b{b}").as_bytes())
            });
            let full = state(rows, &deletes, &extra);
            let sent = filter_for_peer(&full, |p| *p == shared);
            prop_assert_eq!(&sent.deletes, &full.deletes);
            for (id, row) in &full.versions {
                prop_assert_eq!(sent.versions.get(id), (row.place == shared).then_some(row));
                if row.place != shared {
                    prop_assert!(!sent.covers(*id));
                }
            }
            for m in (0..3).map(machine) {
                let first_hidden = full
                    .versions
                    .iter()
                    .find(|(id, r)| id.machine == m && r.place != shared)
                    .map(|(id, _)| id.moment);
                let expected = match first_hidden {
                    None => full.seen.get(&m).copied(),
                    Some(cut) => full
                        .versions
                        .keys()
                        .chain(&full.deletes)
                        .filter(|id| id.machine == m && id.moment < cut)
                        .map(|id| id.moment)
                        .max(),
                };
                prop_assert_eq!(sent.seen.get(&m).copied(), expected);
                if first_hidden.is_none() {
                    for id in sent
                        .versions
                        .keys()
                        .chain(&sent.deletes)
                        .filter(|id| id.machine == m)
                    {
                        prop_assert!(sent.covers(*id));
                    }
                }
            }
            prop_assert_eq!(&join_states(&full, &sent, |p| *p == shared), &full);
            prop_assert_eq!(&join_states(&full, &sent, |_| true), &full);
        }

        #[test]
        fn observed_remove_delete_vs_edit_and_settle_bring_back(
            deleted_at in 11u64..=100, edit_at in 11u64..=100, delay in 1u64..=20
        ) {
            let edit = make_row(2, edit_at, world(1), b"edit");
            let deleted = state([], &[(1, deleted_at)], &[]);
            let edited = state([edit.clone()], &[], &[(1, 10)]);
            let joined = join_states(&deleted, &edited, |_| true);
            prop_assert_eq!(&joined, &join_states(&edited, &deleted, |_| true));
            prop_assert!(joined.is_deleted());
            let (live, beside) = winner_and_beside(&joined);
            prop_assert!(live.is_none());
            prop_assert_eq!(beside, vec![(event(2, edit_at), &edit)]);
            let settled_at = deleted_at.max(edit_at) + delay;
            let kept = make_row(2, settled_at, world(1), b"edit");
            let settled = state([kept.clone()], &[], &[(1, deleted_at)]);
            for result in [
                join_states(&joined, &settled, |_| true),
                join_states(&settled, &joined, |_| true),
            ] {
                prop_assert_eq!(&result, &settled);
                let (live, beside) = winner_and_beside(&result);
                prop_assert_eq!(live, Some((event(2, settled_at), &kept)));
                prop_assert!(beside.is_empty());
            }
        }

        #[test]
        fn key_encodings_are_canonical_and_prefix_free(
            key in prop::collection::vec(any::<u8>(), 0..=256),
            extra in any::<u8>(), moment in any::<u64>(),
        ) {
            let mut longer = key.clone();
            longer.push(extra);
            let first = RowKey::new(Name::new("notes.item"), key);
            let second = RowKey::new(Name::new("notes.item"), longer);
            let id = event(1, moment);
            let mut clock = seen_key(&first);
            let mut sibling = version_beside_key(&first, id);
            prop_assert_eq!(row_of_seen_key(&clock), Some(first.clone()));
            prop_assert_eq!(
                parse_version_beside_key(&sibling),
                Some((first.clone(), id))
            );
            prop_assert!(
                !version_beside_key(&second, id)
                    .key
                    .starts_with(&version_beside_prefix(&first))
            );
            clock.key.push(extra);
            sibling.key.push(extra);
            prop_assert!(row_of_seen_key(&clock).is_none());
            prop_assert!(parse_version_beside_key(&sibling).is_none());
        }
    }

    #[test]
    fn a_hidden_write_limits_only_its_own_machine_even_with_later_writes_and_deletes() {
        let shared = project_place(1, 1);
        let hidden = make_row(1, 10, project_place(1, 2), b"hidden");
        for (early, late, deleted) in [
            (false, true, false),
            (false, false, true),
            (true, true, false),
            (true, true, true),
        ] {
            let mut writes = vec![make_row(2, 12, shared, b"n"), make_row(3, 15, shared, b"p")];
            if early {
                writes.push(make_row(1, 5, shared, b"before"));
            }
            if late {
                writes.push(make_row(1, 20, shared, b"after"));
            }
            let mut deletes = vec![(2, 18), (3, 7)];
            if deleted {
                deletes.push((1, 30));
            }
            let mut expected = state(writes.clone(), &deletes, &[]);
            if early {
                expected.seen.insert(machine(1), Moment(5));
            } else {
                expected.seen.remove(&machine(1));
            }
            writes.push(hidden.clone());
            let full = state(writes, &deletes, &[]);
            let sent = filter_for_peer(&full, |p| *p == shared);
            assert_eq!(sent, expected);
            assert!(!sent.covers(event(1, 10)));
            assert_eq!(join_states(&full, &sent, |p| *p == shared), full);
            assert_eq!(join_states(&full, &sent, |_| true), full);
        }
    }

    #[test]
    fn measure_versions_seen_byte_cost_1_vs_2_machines() {
        let key = RowKey::new(Name::new("test.item"), tid("row-1").to_stored().to_vec());
        let mut vs1 = VersionsSeen::default();
        vs1.record(machine(1), Moment(1_700_000_000_000));
        let live1 = make_row(1, 1_700_000_000_000, world(1), b"hello");
        assert!(
            vs1.is_implicit_for(Some(&live1), false),
            "1 machine costs 0 extra rows"
        );

        let mut vs2 = vs1.clone();
        vs2.record(machine(2), Moment(1_700_000_000_050));
        assert!(!vs2.is_implicit_for(Some(&live1), false));
        let draft2 = seen_draft(&key, world(1), &vs2);
        let (_, row2) = draft2.clone().stamped(&live1.stamp);
        let body_bytes = draft2.body.len();
        let key_bytes = draft2.key.key.len();
        let full_row_encoded = core_rows::form::encode(&(&draft2.key, &row2))
            .unwrap()
            .len();
        println!(
            "MEASURED_BYTE_COST_1M=0 MEASURED_BYTE_COST_2M_BODY={body_bytes} KEY={key_bytes} FULL_STORED_ROW={full_row_encoded} PER_MACHINE_BODY={:.1}",
            body_bytes as f64 / 2.0
        );
        assert!(
            body_bytes < 130,
            "unexpectedly large VersionsSeen body: {body_bytes}"
        );
    }

    #[test]
    fn unit_format_v5_roundtrips_and_rejects_trailing_bytes() {
        use crate::unit::{
            CarriedRow, CarriedUse, MarkUnit, UNIT_FORMAT_VERSIONS_BESIDE, Unit, decode, encode,
        };
        use core_rows::store::BlobHash;
        let key = RowKey::new(Name::new("test.item"), b"k1".to_vec());
        let first = make_row(1, 10, world(1), b"v1");
        let second = make_row(2, 20, world(1), b"v2");
        let (slot, row) = version_beside_row(&key, &first);
        let graph = state([first, second.clone()], &[], &[]);
        let seen = seen_draft(&key, world(1), &graph.to_versions_seen()).stamped(&second.stamp);
        let with = vec![(slot.clone(), row), seen];
        let uses = vec![(
            slot,
            vec![CarriedUse {
                hash: BlobHash::of(b"payload"),
                len: 7,
            }],
        )];
        let write = CarriedRow::new(key.clone(), second, MergeRule::BothStand, with.clone())
            .using_beside(uses.clone());
        let mark = crate::DeleteMark {
            at: Moment(30),
            by_stamp: true,
        };
        let delete = MarkUnit::with_beside(
            mark_key_in(TABLE_DELETE_MARK, &key),
            Row::new(
                crate::KIND_DELETE_MARK,
                world(1),
                Stamp {
                    who: tid("deleter"),
                    when: Moment(30),
                    basis: tid("basis-del"),
                    machine: machine(1),
                },
                postcard::to_allocvec(&mark).unwrap(),
            ),
            with,
        )
        .using_beside(uses);
        for unit in [Unit::Row(write), Unit::DeleteMark(delete)] {
            let bytes = encode(&unit);
            assert_eq!(bytes[0], UNIT_FORMAT_VERSIONS_BESIDE);
            assert_eq!(decode(&bytes).unwrap(), unit);
            for tail in [0, 1] {
                let mut extended = bytes.clone();
                extended.push(tail);
                assert!(decode(&extended).is_err());
            }
        }
    }
}
