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
    Body, Lineage, Mark, SourceMark, entities_of_part, entity_key, holders_key, lineage_key,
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

impl VersionsSeen {
    pub fn covers(&self, id: VersionId) -> bool {
        self.seen.get(&id.machine).is_some_and(|m| *m >= id.moment)
    }

    pub fn record(&mut self, machine: Id, moment: Moment) {
        let entry = self.seen.entry(machine).or_insert(moment);
        if *entry < moment {
            *entry = moment;
        }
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
        let entry = self.seen.entry(machine).or_insert(moment);
        if *entry < moment {
            *entry = moment;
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

// ---------------------------------------------------------------------------------------------
// Keys and drafts
// ---------------------------------------------------------------------------------------------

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
    let key = version_beside_key(target, VersionId::of_row(version));
    let draft = draft_in_form(
        key.clone(),
        KIND_VERSION_BESIDE,
        version.place,
        &VersionBeside {
            key: target.clone(),
            row: version.clone(),
        },
    )
    .with_readers(version.readers.clone());
    let row =
        Row::new(draft.kind, draft.place, version.stamp, draft.body).with_readers(draft.readers);
    (key, row)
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

// ---------------------------------------------------------------------------------------------
// Reading local state and pure CRDT join
// ---------------------------------------------------------------------------------------------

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
    let mut state = KeyState::default();
    let live = view.get(key);
    if let Some(ref row) = live {
        let vid = VersionId::of_row(row);
        state.record(vid.machine, vid.moment);
        state.versions.insert(vid, row.clone());
    }
    for (_, vid, inner) in read_beside(view, key) {
        state.record(vid.machine, vid.moment);
        state.versions.insert(vid, inner);
    }
    if let Some(vs) = read_seen(view, key) {
        for (m, t) in vs.seen {
            state.record(m, t);
        }
        for d in vs.deletes {
            state.record(d.machine, d.moment);
            state.deletes.insert(d);
        }
    } else if live.is_none()
        && let Some((_, mark_row)) = delete_mark_row_here(view, key)
    {
        let did = VersionId::of_stamp(&mark_row.stamp);
        state.record(did.machine, did.moment);
        state.deletes.insert(did);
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
    for (m, t) in &arriving.seen {
        let entry = seen.entry(*m).or_insert(*t);
        if *entry < *t {
            *entry = *t;
        }
    }
    for id in versions.keys().chain(deletes.iter()) {
        let entry = seen.entry(id.machine).or_insert(id.moment);
        if *entry < id.moment {
            *entry = id.moment;
        }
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
    if !state.deletes.is_empty() {
        return (None, ordered);
    }
    if ordered.is_empty() {
        (None, Vec::new())
    } else {
        let winner = ordered.remove(0);
        (Some(winner), ordered)
    }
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
    let mut seen = state.seen.clone();
    for (machine, min_ex) in &min_excluded {
        let below = admitted
            .keys()
            .chain(state.deletes.iter())
            .filter(|id| id.machine == *machine && id.moment < *min_ex)
            .map(|id| id.moment)
            .max();
        match below {
            Some(m) => {
                seen.insert(*machine, m);
            }
            None => {
                seen.remove(machine);
            }
        }
    }
    // Ensure `seen` still covers every admitted version and active delete without raising
    // `seen[machine]` to or past `min_excluded[machine]`.
    for id in admitted.keys().chain(state.deletes.iter()).filter(|id| {
        min_excluded
            .get(&id.machine)
            .is_none_or(|min_ex| id.moment < *min_ex)
    }) {
        seen.entry(id.machine)
            .and_modify(|m| *m = (*m).max(id.moment))
            .or_insert(id.moment);
    }
    KeyState {
        versions: admitted,
        deletes: state.deletes.clone(),
        seen,
    }
}

// ---------------------------------------------------------------------------------------------
// Moment monotonicity and local commit / erase upkeep
// ---------------------------------------------------------------------------------------------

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

/// True when `kind` is declared in `kinds` for `table` with `WrittenApart::BothStand` and
/// `Shape != Shape::Record` (i.e. a valid travelling Table, Entity, or Claim `BothStand` kind).
pub fn settle_kind_allowed(kinds: &Register<KindDecl>, table: &Name, kind: &Name) -> bool {
    kinds.get(kind).is_some_and(|decl| {
        decl.table == *table
            && decl.written_apart == core_rows::store::WrittenApart::BothStand
            && decl.shape != core_rows::store::Shape::Record
            && decl.written_apart_fits()
    })
}

/// True when at least one declared kind in `kinds` for `table` satisfies [`settle_kind_allowed`].
pub fn table_has_settleable_kind(kinds: &Register<KindDecl>, table: &Name) -> bool {
    kinds.iter().any(|d| {
        d.what.table == *table
            && d.what.written_apart == core_rows::store::WrittenApart::BothStand
            && d.what.shape != core_rows::store::Shape::Record
            && d.what.written_apart_fits()
    })
}

fn grow_lineage(mut held: Lineage, arriving: Lineage) -> Lineage {
    held.written_from.extend(arriving.written_from);
    for (key, read) in arriving.sources {
        let arr_kept = arriving.kept_levels.get(&key).copied();
        let now = held.sources.entry(key.clone()).or_insert(read);
        *now = match (*now, read) {
            (
                SourceMark::Seen {
                    place,
                    written,
                    level,
                },
                SourceMark::Seen {
                    place: there,
                    level: other,
                    ..
                },
            ) if place == there => SourceMark::Seen {
                place,
                written,
                level: level.max(other),
            },
            _ => SourceMark::Unknown,
        };
        if let Some(level) = arr_kept {
            held.kept_levels
                .entry(key)
                .and_modify(|cur| *cur = (*cur).max(level))
                .or_insert(level);
        }
    }
    held.sealed = held.sealed.max(arriving.sealed);
    held
}

/// Resolves the isolated `memory.lineage` companion row for ONE surviving `BothStand` version
/// from that version's own local and remote lineage rows (never another version's).
/// Applies `seal_arrival` against `view`, monotonically preserves seals and sources, and takes
/// the meet of `readers` floors when both sides carry lineage for the same version.
pub(crate) fn resolve_version_lineage(
    view: &dyn View,
    local_lin: Option<&Row>,
    remote_lin: Option<&Row>,
) -> Option<Row> {
    match (local_lin, remote_lin) {
        (None, None) => None,
        (Some(local), None) => Some(local.clone()),
        (None, Some(remote)) => {
            if let Some(carried) = remote.read::<Lineage>() {
                let sealed = seal_arrival(view, &carried);
                if sealed == carried {
                    Some(remote.clone())
                } else {
                    Some(
                        Row::new(
                            remote.kind.clone(),
                            remote.place,
                            remote.stamp,
                            core_memory::stored::bytes(&sealed),
                        )
                        .with_readers(remote.readers.clone()),
                    )
                }
            } else {
                Some(remote.clone())
            }
        }
        (Some(local), Some(remote)) => {
            if let (Some(own_held), Some(carried)) =
                (local.read::<Lineage>(), remote.read::<Lineage>())
            {
                let arr_sealed = seal_arrival(view, &carried);
                let merged = grow_lineage(own_held.clone(), arr_sealed);
                let readers = core_rows::readers::Readers::meet_fields(
                    local.readers.as_ref(),
                    remote.readers.as_ref(),
                );
                if merged == own_held && readers == local.readers {
                    Some(local.clone())
                } else if merged == carried && readers == remote.readers {
                    Some(remote.clone())
                } else {
                    let stamp = if later(local, remote) == Ordering::Less {
                        remote.stamp
                    } else {
                        local.stamp
                    };
                    Some(
                        Row::new(
                            local.kind.clone(),
                            local.place,
                            stamp,
                            core_memory::stored::bytes(&merged),
                        )
                        .with_readers(readers),
                    )
                }
            } else {
                Some(local.clone())
            }
        }
    }
}

/// Resolves the isolated `memory.holders` companion row for ONE surviving `BothStand` version
/// from that version's own local and remote holders rows (never another version's), stripping
/// any person whose erase stands in `view`.
pub(crate) fn resolve_version_holders(
    view: &dyn View,
    local_holders: Option<&Row>,
    remote_holders: Option<&Row>,
) -> Option<Row> {
    match (local_holders, remote_holders) {
        (None, None) => None,
        (Some(local), None) => Some(local.clone()),
        (None, Some(remote)) => {
            if let Some(arrived) = remote.body::<core_rows::memory::Holders>() {
                let filtered = crate::receive::without_the_erased(view, &arrived);
                if filtered == arrived {
                    Some(remote.clone())
                } else {
                    Some(
                        Row::new(
                            remote.kind.clone(),
                            remote.place,
                            remote.stamp,
                            core_memory::stored::bytes(&filtered),
                        )
                        .with_readers(remote.readers.clone()),
                    )
                }
            } else {
                Some(remote.clone())
            }
        }
        (Some(local), Some(remote)) => {
            if later(local, remote) != Ordering::Less {
                Some(local.clone())
            } else if let Some(arrived) = remote.body::<core_rows::memory::Holders>() {
                let filtered = crate::receive::without_the_erased(view, &arrived);
                if local.body::<core_rows::memory::Holders>().as_ref() == Some(&filtered) {
                    Some(local.clone())
                } else if filtered == arrived {
                    Some(remote.clone())
                } else {
                    let readers = core_rows::readers::Readers::meet_fields(
                        local.readers.as_ref(),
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
            } else {
                Some(local.clone())
            }
        }
    }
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

    fn arb_state(distinct_bodies: bool) -> impl Strategy<Value = KeyState> {
        // Generate small causal states over 3 machines, moments 1..=6.
        let versions = prop::collection::vec((0u8..3, 1u64..=6, 0u8..4), 0..=4);
        let deletes = prop::collection::vec((0u8..3, 1u64..=6), 0..=2);
        let extra_seen = prop::collection::vec((0u8..3, 1u64..=8), 0..=3);
        (versions, deletes, extra_seen).prop_map(move |(vs, ds, ss)| {
            let mut state = KeyState::default();
            for (m, t, b) in vs {
                let body = if distinct_bodies {
                    format!("m{m}-t{t}-b{b}").into_bytes()
                } else {
                    format!("b{b}").into_bytes()
                };
                let row = make_row(m, t, world(1), &body);
                let vid = VersionId::of_row(&row);
                state.record(vid.machine, vid.moment);
                state.versions.insert(vid, row);
            }
            for (m, t) in ds {
                let did = VersionId {
                    machine: machine(m),
                    moment: Moment(t),
                };
                state.record(did.machine, did.moment);
                state.deletes.insert(did);
            }
            for (m, t) in ss {
                state.record(machine(m), Moment(t));
            }
            // Normalize via self-join so content dedup invariant holds on generated states.
            join_states(&state, &state, |_| true)
        })
    }

    proptest! {
        #[test]
        fn join_is_commutative_and_idempotent(a in arb_state(false), b in arb_state(false)) {
            let ab = join_states(&a, &b, |_| true);
            let ba = join_states(&b, &a, |_| true);
            prop_assert_eq!(&ab, &ba, "commutativity");
            let aa = join_states(&a, &a, |_| true);
            prop_assert_eq!(&aa, &a, "idempotence");
            let ab_ab = join_states(&ab, &ab, |_| true);
            prop_assert_eq!(&ab_ab, &ab, "idempotence after join");
        }

        #[test]
        fn join_is_associative_on_distinct_writes(
            a in arb_state(true),
            b in arb_state(true),
            c in arb_state(true),
        ) {
            let ab_c = join_states(&join_states(&a, &b, |_| true), &c, |_| true);
            let a_bc = join_states(&a, &join_states(&b, &c, |_| true), |_| true);
            prop_assert_eq!(ab_c, a_bc, "associativity");
        }

        #[test]
        fn peer_carriage_filter_never_drops_unadmitted_local_version(
            p1_m in 0u8..3,
            p1_t in 1u64..=10,
            p2_m in 0u8..3,
            p2_t in 1u64..=10,
        ) {
            prop_assume!(p1_m != p2_m || p1_t != p2_t);
            let p1 = project_place(1, 1);
            let p2 = project_place(1, 2);
            let r1 = make_row(p1_m, p1_t, p1, b"admitted");
            let r2 = make_row(p2_m, p2_t, p2, b"hidden");
            let mut full = KeyState::default();
            for r in [&r1, &r2] {
                let id = VersionId::of_row(r);
                full.record(id.machine, id.moment);
                full.versions.insert(id, r.clone());
            }
            let sent_to_peer = filter_for_peer(&full, |place| *place == p1);
            prop_assert!(sent_to_peer.versions.values().all(|r| r.place == p1));
            prop_assert!(!sent_to_peer.versions.contains_key(&VersionId::of_row(&r2)));
            // Peer replies with what it holds; joining back on sender MUST keep r2!
            let after_reply = join_states(&full, &sent_to_peer, |place| *place == p1);
            prop_assert_eq!(after_reply.versions.get(&VersionId::of_row(&r2)), Some(&r2));
            prop_assert_eq!(after_reply.versions.get(&VersionId::of_row(&r1)), Some(&r1));
        }

        #[test]
        fn filter_for_peer_seen_clamp_law(
            versions in prop::collection::vec((0u8..3, 0u64..=8, any::<bool>(), 0u8..4), 0..=8),
            deletes in prop::collection::vec((0u8..3, 0u64..=8), 0..=4),
            extra_seen in prop::collection::vec((0u8..3, 0u64..=10), 0..=4),
        ) {
            let p_admitted = project_place(1, 1);
            let p_excluded = project_place(1, 2);
            let mut raw = KeyState::default();
            for (m, t, admitted, b) in versions {
                let place = if admitted { p_admitted } else { p_excluded };
                let body = format!("m{m}-t{t}-b{b}").into_bytes();
                let row = make_row(m, t, place, &body);
                let vid = VersionId::of_row(&row);
                raw.record(vid.machine, vid.moment);
                raw.versions.insert(vid, row);
            }
            for (m, t) in deletes {
                let did = VersionId {
                    machine: machine(m),
                    moment: Moment(t),
                };
                raw.record(did.machine, did.moment);
                raw.deletes.insert(did);
            }
            for (m, t) in extra_seen {
                raw.record(machine(m), Moment(t));
            }
            let state = join_states(&raw, &raw, |_| true);
            let filtered = filter_for_peer(&state, |place| *place == p_admitted);

            prop_assert_eq!(&filtered.deletes, &state.deletes);
            for (id, row) in &state.versions {
                if row.place == p_admitted {
                    prop_assert_eq!(filtered.versions.get(id), Some(row));
                } else {
                    prop_assert!(!filtered.versions.contains_key(id));
                    prop_assert!(!filtered.covers(*id));
                }
            }
            for m_idx in 0u8..3 {
                let m = machine(m_idx);
                let min_ex = state
                    .versions
                    .iter()
                    .filter(|(id, row)| id.machine == m && row.place != p_admitted)
                    .map(|(id, _)| id.moment)
                    .min();
                match min_ex {
                    Some(ex) => {
                        let expected = filtered
                            .versions
                            .keys()
                            .chain(filtered.deletes.iter())
                            .filter(|id| id.machine == m && id.moment < ex)
                            .map(|id| id.moment)
                            .max();
                        prop_assert_eq!(filtered.seen.get(&m).copied(), expected);
                    }
                    None => {
                        prop_assert_eq!(filtered.seen.get(&m), state.seen.get(&m));
                        for id in filtered
                            .versions
                            .keys()
                            .chain(filtered.deletes.iter())
                            .filter(|id| id.machine == m)
                        {
                            prop_assert!(filtered.covers(*id));
                        }
                    }
                }
            }
            prop_assert_eq!(
                &join_states(&state, &filtered, |place| *place == p_admitted),
                &state
            );
            prop_assert_eq!(&join_states(&state, &filtered, |_| true), &state);
        }
    }

    #[test]
    fn filter_for_peer_seen_never_covers_excluded_version_when_same_machine_has_later_admitted_or_delete()
     {
        let p_admitted = project_place(1, 1);
        let p_excluded = project_place(1, 2);

        // (a) Machine M has an earlier excluded version at t1 and a later admitted version at t2 > t1;
        // machines N and P have no excluded versions (with admitted versions and delete tombstones).
        let m_ex_row = make_row(1, 10, p_excluded, b"m-excluded-t1");
        let m_ex_id = VersionId::of_row(&m_ex_row);
        let m_later_row = make_row(1, 20, p_admitted, b"m-admitted-t2");
        let m_later_id = VersionId::of_row(&m_later_row);
        let n_ad_row = make_row(2, 12, p_admitted, b"n-admitted");
        let n_ad_id = VersionId::of_row(&n_ad_row);
        let n_del_id = VersionId {
            machine: machine(2),
            moment: Moment(18),
        };
        let p_del_id = VersionId {
            machine: machine(3),
            moment: Moment(7),
        };
        let p_ad_row = make_row(3, 15, p_admitted, b"p-admitted");
        let p_ad_id = VersionId::of_row(&p_ad_row);

        let mut state_a = KeyState::default();
        for r in [&m_ex_row, &m_later_row, &n_ad_row, &p_ad_row] {
            let id = VersionId::of_row(r);
            state_a.record(id.machine, id.moment);
            state_a.versions.insert(id, r.clone());
        }
        for d in [n_del_id, p_del_id] {
            state_a.record(d.machine, d.moment);
            state_a.deletes.insert(d);
        }

        let filtered_a = filter_for_peer(&state_a, |place| *place == p_admitted);
        assert!(!filtered_a.versions.contains_key(&m_ex_id));
        assert_eq!(filtered_a.versions.get(&m_later_id), Some(&m_later_row));
        assert!(!filtered_a.covers(m_ex_id));
        assert_eq!(filtered_a.seen.get(&machine(1)), None);
        assert!(filtered_a.covers(n_ad_id));
        assert!(filtered_a.covers(n_del_id));
        assert_eq!(filtered_a.seen.get(&machine(2)), Some(&Moment(18)));
        assert!(filtered_a.covers(p_del_id));
        assert!(filtered_a.covers(p_ad_id));
        assert_eq!(filtered_a.seen.get(&machine(3)), Some(&Moment(15)));

        let after_reply_a = join_states(&state_a, &filtered_a, |place| *place == p_admitted);
        assert_eq!(after_reply_a.versions.get(&m_ex_id), Some(&m_ex_row));
        assert_eq!(after_reply_a.versions.get(&m_later_id), Some(&m_later_row));
        let after_unscoped_a = join_states(&state_a, &filtered_a, |_| true);
        assert_eq!(after_unscoped_a, state_a);

        // (b) Machine M has an earlier excluded version at t1 and a later delete tombstone at t3 > t1.
        let m_del_id = VersionId {
            machine: machine(1),
            moment: Moment(30),
        };
        let mut state_b = KeyState::default();
        for r in [&m_ex_row, &n_ad_row] {
            let id = VersionId::of_row(r);
            state_b.record(id.machine, id.moment);
            state_b.versions.insert(id, r.clone());
        }
        for d in [m_del_id, n_del_id] {
            state_b.record(d.machine, d.moment);
            state_b.deletes.insert(d);
        }

        let filtered_b = filter_for_peer(&state_b, |place| *place == p_admitted);
        assert!(!filtered_b.versions.contains_key(&m_ex_id));
        assert!(!filtered_b.covers(m_ex_id));
        assert_eq!(filtered_b.seen.get(&machine(1)), None);
        assert!(filtered_b.deletes.contains(&m_del_id));
        assert!(filtered_b.covers(n_ad_id));
        assert!(filtered_b.covers(n_del_id));
        assert_eq!(filtered_b.seen.get(&machine(2)), Some(&Moment(18)));

        let after_reply_b = join_states(&state_b, &filtered_b, |place| *place == p_admitted);
        assert_eq!(after_reply_b.versions.get(&m_ex_id), Some(&m_ex_row));
        assert!(after_reply_b.deletes.contains(&m_del_id));
        let after_unscoped_b = join_states(&state_b, &filtered_b, |_| true);
        assert_eq!(after_unscoped_b, state_b);

        // (c) Machine M has an earlier admitted version at t0 < t1, an excluded version at t1,
        // and a later admitted version at t2 > t1 (plus checking with a later delete at t3 > t2).
        let m_early_row = make_row(1, 5, p_admitted, b"m-admitted-t0");
        let m_early_id = VersionId::of_row(&m_early_row);
        let mut state_c = KeyState::default();
        for r in [&m_early_row, &m_ex_row, &m_later_row] {
            let id = VersionId::of_row(r);
            state_c.record(id.machine, id.moment);
            state_c.versions.insert(id, r.clone());
        }

        let filtered_c = filter_for_peer(&state_c, |place| *place == p_admitted);
        assert!(!filtered_c.versions.contains_key(&m_ex_id));
        assert_eq!(filtered_c.versions.get(&m_early_id), Some(&m_early_row));
        assert_eq!(filtered_c.versions.get(&m_later_id), Some(&m_later_row));
        assert!(!filtered_c.covers(m_ex_id));
        assert!(filtered_c.covers(m_early_id));
        assert_eq!(filtered_c.seen.get(&machine(1)), Some(&Moment(5)));

        let after_reply_c = join_states(&state_c, &filtered_c, |place| *place == p_admitted);
        assert_eq!(after_reply_c.versions.get(&m_early_id), Some(&m_early_row));
        assert_eq!(after_reply_c.versions.get(&m_ex_id), Some(&m_ex_row));
        assert_eq!(after_reply_c.versions.get(&m_later_id), Some(&m_later_row));

        let mut state_c_del = state_c.clone();
        state_c_del.record(m_del_id.machine, m_del_id.moment);
        state_c_del.deletes.insert(m_del_id);
        let filtered_c_del = filter_for_peer(&state_c_del, |place| *place == p_admitted);
        assert!(!filtered_c_del.versions.contains_key(&m_ex_id));
        assert!(!filtered_c_del.covers(m_ex_id));
        assert!(filtered_c_del.covers(m_early_id));
        assert_eq!(filtered_c_del.seen.get(&machine(1)), Some(&Moment(5)));
        assert!(filtered_c_del.deletes.contains(&m_del_id));

        // (d) Existing `join_states` local-entry protection remains intact even if an arriving state
        // claims `seen[M] >= t1` for a place the sender does not admit.
        let mut arriving_with_high_seen = KeyState::default();
        arriving_with_high_seen.record(m_later_id.machine, m_later_id.moment);
        arriving_with_high_seen
            .versions
            .insert(m_later_id, m_later_row.clone());
        let protected = join_states(&state_a, &arriving_with_high_seen, |place| {
            *place == p_admitted
        });
        assert_eq!(protected.versions.get(&m_ex_id), Some(&m_ex_row));
        assert_eq!(protected.versions.get(&m_later_id), Some(&m_later_row));
    }

    #[test]
    fn observed_remove_delete_vs_edit_and_settle_bring_back() {
        let mut a = KeyState::default();
        let v0 = make_row(1, 10, world(1), b"v0");
        a.versions.insert(VersionId::of_row(&v0), v0.clone());
        a.record(machine(1), Moment(10));
        let mut b = a.clone();

        // A deletes at t=20; B edits apart at t=15.
        a.versions.clear();
        a.deletes.insert(VersionId {
            machine: machine(1),
            moment: Moment(20),
        });
        a.record(machine(1), Moment(20));

        let v1 = make_row(2, 15, world(1), b"edit-from-b");
        b.versions.clear();
        b.versions.insert(VersionId::of_row(&v1), v1.clone());
        b.record(machine(2), Moment(15));

        // Both orders of exchange give the exact same state: deleted, with v1 beside!
        let a_after = join_states(&a, &b, |_| true);
        let b_after = join_states(&b, &a, |_| true);
        assert_eq!(a_after, b_after);
        assert!(a_after.is_deleted());
        let (live, beside) = winner_and_beside(&a_after);
        assert!(live.is_none(), "hard delete outranks");
        assert_eq!(beside.len(), 1);
        assert_eq!(beside[0].1.body, b"edit-from-b");

        // Settle on B keeping v1 writes v2 at t=30 and clears deletes.
        let mut b_settled = b_after.clone();
        b_settled.versions.clear();
        b_settled.deletes.clear();
        let v2 = make_row(2, 30, world(1), b"edit-from-b");
        b_settled
            .versions
            .insert(VersionId::of_row(&v2), v2.clone());
        b_settled.record(machine(2), Moment(30));

        // Exchange either way restores the row on both machines; old delete mark does not re-delete it.
        let a_final = join_states(&a_after, &b_settled, |_| true);
        let b_final = join_states(&b_settled, &a_after, |_| true);
        assert_eq!(a_final, b_final);
        assert!(!a_final.is_deleted());
        let (live, beside) = winner_and_beside(&a_final);
        assert_eq!(live.unwrap().1.body, b"edit-from-b");
        assert!(beside.is_empty());
    }

    #[test]
    fn key_encodings_are_canonical_and_prefix_free() {
        let k1 = RowKey::new(Name::new("notes.item"), b"a".to_vec());
        let k2 = RowKey::new(Name::new("notes.item"), b"ab".to_vec());
        let vid = VersionId {
            machine: machine(1),
            moment: Moment(42),
        };
        assert_eq!(row_of_seen_key(&seen_key(&k1)), Some(k1.clone()));
        assert_eq!(
            parse_version_beside_key(&version_beside_key(&k1, vid)),
            Some((k1.clone(), vid))
        );
        assert!(
            !version_beside_key(&k2, vid)
                .key
                .starts_with(&version_beside_prefix(&k1)),
            "one row key's prefix must never match another row key"
        );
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
        let row2 = Row::new(
            draft2.kind.clone(),
            draft2.place,
            live1.stamp,
            draft2.body.clone(),
        );
        let body_bytes = draft2.body.len();
        let key_bytes = draft2.key.key.len();
        let full_row_encoded = core_rows::form::encode(&(&draft2.key, &row2))
            .unwrap()
            .len();
        println!(
            "MEASURED_BYTE_COST_1M=0 MEASURED_BYTE_COST_2M_BODY={body_bytes} KEY={key_bytes} FULL_STORED_ROW={full_row_encoded} PER_MACHINE_BODY={:.1}",
            body_bytes as f64 / 2.0
        );
        // Body for 2 machines should be right around ~90-100 bytes (~45-50 bytes/machine).
        assert!(
            body_bytes < 130,
            "unexpectedly large VersionsSeen body: {body_bytes}"
        );
    }

    #[test]
    fn unit_format_v5_roundtrips_and_rejects_trailing_bytes() {
        use crate::unit::{
            CarriedRow, CarriedUse, MarkUnit, UNIT_FORMAT_VERSIONS_BESIDE, Unit, decode, encode,
            mark_key_in,
        };
        use core_rows::store::BlobHash;

        let key = RowKey::new(Name::new("test.item"), b"k1".to_vec());
        let v1 = make_row(1, 10, world(1), b"v1");
        let v2 = make_row(2, 20, world(1), b"v2");
        let (vb_key, vb_row) = version_beside_row(&key, &v1);
        let mut vs = VersionsSeen::default();
        vs.record(machine(1), Moment(10));
        vs.record(machine(2), Moment(20));
        let sd = seen_draft(&key, world(1), &vs);
        let seen_row = Row::new(sd.kind, sd.place, v2.stamp, sd.body);
        let blob_use = CarriedUse {
            hash: BlobHash::of(b"payload"),
            len: 7,
        };

        let row_unit = Unit::Row(
            CarriedRow::new(
                key.clone(),
                v2.clone(),
                MergeRule::BothStand,
                vec![
                    (vb_key.clone(), vb_row.clone()),
                    (sd.key.clone(), seen_row.clone()),
                ],
            )
            .using_beside(vec![(vb_key.clone(), vec![blob_use])]),
        );
        let bytes = encode(&row_unit);
        assert_eq!(bytes[0], UNIT_FORMAT_VERSIONS_BESIDE);
        assert_eq!(decode(&bytes).unwrap(), row_unit);
        let mut with_tail = bytes.clone();
        with_tail.push(0);
        assert!(
            decode(&with_tail).is_err(),
            "trailing bytes must be rejected"
        );

        let del_key = mark_key_in(TABLE_DELETE_MARK, &key);
        let del_mark = Row::new(
            crate::KIND_DELETE_MARK,
            world(1),
            Stamp {
                who: tid("deleter"),
                when: Moment(30),
                basis: tid("basis-del"),
                machine: machine(1),
            },
            postcard::to_allocvec(&crate::DeleteMark {
                at: Moment(30),
                by_stamp: true,
            })
            .unwrap(),
        );
        let del_unit = Unit::DeleteMark(
            MarkUnit::with_beside(
                del_key,
                del_mark,
                vec![(vb_key.clone(), vb_row), (sd.key, seen_row)],
            )
            .using_beside(vec![(vb_key, vec![blob_use])]),
        );
        let dbytes = encode(&del_unit);
        assert_eq!(dbytes[0], UNIT_FORMAT_VERSIONS_BESIDE);
        assert_eq!(decode(&dbytes).unwrap(), del_unit);
        let mut dtail = dbytes.clone();
        dtail.push(1);
        assert!(
            decode(&dtail).is_err(),
            "trailing bytes on delete mark must be rejected"
        );
    }
}
