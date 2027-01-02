//! A copy that is behind (step 3, 1.13, "one machine's copy of a part of the vault"), and what a
//! peer may be sent: decided by the machine that sends, from the peer's Grant and residence level
//! (RP-6). A machine behind an erase is given a fresh state of the part, in which nothing that was
//! erased can be, and is never sent what was erased (RP-4).

use crate::bytes::{BytesHere, bind};
use crate::copies::copy_state;
use crate::holding::{Carriage, Follows, follows_of, vault_wide};
use crate::life::{BEHIND_LIFE, BehindMove, BehindState};
use crate::merge::{AnyMark, MergeRule, Merged, later, merge_rows, rule_for};
use crate::reach::{
    KeptOut, MarkChain, Removal, delete_mark_here, is_mark_table, kept_out_by, kept_out_here,
};
use crate::receive::{
    Outcome, Taken, holders_as_memory_made, index_marker, is_lineage_of_beside, owes_index,
    rides_beside, rides_beside_mark,
};
use crate::residence::{level_row, residence_level};
use crate::unit::{CarriedRow, CatalogueUnit, MarkUnit, Unit, mark_key_in};
use crate::versions_beside::{
    KeyState, TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, VersionBeside, VersionId, VersionsSeen,
    filter_for_peer, is_versions_beside_table, join_states, parse_version_beside_key, read_beside,
    read_local_state, read_seen, resolve_version_holders, resolve_version_lineage, row_of_seen_key,
    seen_draft, seen_key, version_beside_key, version_beside_row, winner_and_beside,
};
use crate::{
    KIND_CONFLICT, KIND_PEER, PURPOSE_HOLDING_DIGEST, TABLE_CONFLICT, TABLE_DELETE_MARK,
    TABLE_PEER, words,
};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_machine::{MachineId, MachinePart, Residence};
use core_memory::index;
use core_memory::shapes::{TABLE_DOCUMENT, TABLE_EDGE, TABLE_LINEAGE, TABLE_MARK};
use core_memory::{
    Lineage, Mark, WayIn, admit_way_in, entities_of_part, entity_key, holders_key, lineage_key,
    mark_key_of, parts_of, seal_arrival,
};
use core_rows::memory::TABLE_ENTITY;
use core_rows::memory::{TABLE_CLAIM, TABLE_HOLDERS};
use core_rows::scope::{Moment, Place};
use core_rows::store::WholeView;
use core_rows::store::{Batch, BlobHash, Draft, Expected, KindDecl, Op, Row, RowKey, View};
use core_vault::log::{TABLE_ACT, log_place};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// The six levels of the dial, thin to full copy (CROSS-ARCH-0024 `#my-network`, item 02). What
/// each holds, its number and whether it may become the home: [`crate::RESIDENCE_LEVELS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    /// No local vault: it asks a serving machine over the wire.
    Thin,
    /// The default: the vault's structure, and content written since the window's start.
    Shallow,
    /// Every row of the worlds and places it follows.
    FollowWorlds,
    /// Every row written since the window's start.
    RecentMonths,
    /// The structure, and the content the graph walk predicts it will need.
    Predicted,
    /// Everything its Grant admits. Only a full copy can become the home machine.
    FullCopy,
}

impl Level {
    /// The level of Machine's number (1 the least), read from [`crate::RESIDENCE_LEVELS`].
    pub fn of(r: Residence) -> Level {
        residence_level(r).level
    }
    /// Machine's number for the level, read from [`crate::RESIDENCE_LEVELS`].
    pub fn residence(self) -> Residence {
        Residence(level_row(self).number)
    }
}

/// What the sender knows of one peer: its Grant, its level and the window of its level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerWants {
    pub machine: MachineId,
    pub level: Level,
    pub carriage: Carriage,
    /// The worlds it follows (for [`Level::FollowWorlds`]).
    pub follows: BTreeSet<Id>,
    /// Places it follows within worlds (for [`Level::FollowWorlds`]).
    pub places: BTreeSet<Place>,
    /// The start of its window. At [`Level::FollowWorlds`] the window adds entities only
    /// when neither source names places.
    pub since: Option<Moment>,
    /// The rows predicted for it (for [`Level::Predicted`]; [`crate::path::predict`]).
    pub predicted: BTreeSet<RowKey>,
}

/// The notions of the core (ARCHITECTURE.md, the nineteen crates): a table's name starts with its
/// notion's name.
const CORE_NOTIONS: &[&str] = &[
    "fingerprint",
    "register",
    "scope",
    "secret",
    "store",
    "vault",
    "memory",
    "people",
    "setting",
    "grant",
    "machine",
    "project",
    "line",
    "schedule",
    "replica",
    "run",
    "checkin",
    "pack",
    "gate",
];

/// Remembered content: Memory's tables of content and their index entries (a machine makes its
/// own entries for what it is sent, in the arriving commit), and every pack's own table (a row of
/// a pack lives in the windows of its world, as Memory's do). Every other table is the vault's
/// structure, the core's stand-in for the page's "root document".
// TRIAL[replica-6]: what each level holds is read from the pages (third pass: ARCH-0023b `#partial-sync`, `#predicted-residence`, ARCH-0068 `#sync-kinds`; the table in `crate::RESIDENCE_LEVELS`); "the root document" is read as the core notions' tables, and a pack's table as content (the second pass sent it as structure).
pub fn is_content(table: &Name) -> bool {
    core_memory::shapes::is_content_table(table)
        || table.is_under(&Name::new("memory.index"))
        || !CORE_NOTIONS.contains(&table.first_segment())
}

/// What the sender knows of one peer's wishes: the Gate's [`PeerWants`] joined with the peer's own
/// word ([`crate::Follows`], third pass). A value the Gate hands wins over the row; the sets join.
/// Borrows `PeerWants`'s sets and moves the single decoded `Follows` row so neither `opened` nor
/// `predicted` is cloned per key.
struct Wants<'a> {
    peer_follows: &'a BTreeSet<Id>,
    said_worlds: BTreeSet<Id>,
    peer_places: &'a BTreeSet<Place>,
    said_places: BTreeSet<Place>,
    since: Option<Moment>,
    /// What it opened, each entity with its parts.
    opened: BTreeSet<RowKey>,
    predicted: &'a BTreeSet<RowKey>,
}

impl Wants<'_> {
    fn follows_world(&self, world: &Id) -> bool {
        self.peer_follows.contains(world) || self.said_worlds.contains(world)
    }

    fn has_place_filter(&self) -> bool {
        !self.peer_places.is_empty() || !self.said_places.is_empty()
    }

    fn follows_place(&self, place: &Place) -> bool {
        self.peer_places
            .iter()
            .chain(self.said_places.iter())
            .any(|p| place.is_inside(p))
    }
}

fn wants_of<'a>(snapshot: &dyn WholeView, peer: &'a PeerWants) -> Wants<'a> {
    let said = (peer.level != Level::FullCopy)
        .then(|| follows_of(snapshot, peer.machine))
        .flatten();
    wants_as_said(peer, said)
}

fn wants_as_said(peer: &PeerWants, mut said: Option<Follows>) -> Wants<'_> {
    let opened = said
        .as_mut()
        .map(|f| std::mem::take(&mut f.opened))
        .unwrap_or_default();
    wants_with(peer, said, opened)
}

/// [`wants_of`] for the judgement of the ONE row at `key`: `opened` holds `key` when the peer opened
/// that row or a parent entity/conversation it is a part of, and no other row. It reads the peer's own
/// word and the key's bytes and scans no table, however many rows the peer opened. A full copy holds
/// every row whatever it opened ([`level_holds`]): its word of what it opened is not looked at.
fn wants_of_one_row<'a>(snapshot: &dyn WholeView, peer: &'a PeerWants, key: &RowKey) -> Wants<'a> {
    let said = (peer.level != Level::FullCopy)
        .then(|| follows_of(snapshot, peer.machine))
        .flatten();
    let is_opened = said.as_ref().is_some_and(|f| key_is_opened(&f.opened, key));
    wants_with(
        peer,
        said,
        is_opened.then(|| key.clone()).into_iter().collect(),
    )
}

fn wants_with<'a>(
    peer: &'a PeerWants,
    said: Option<crate::Follows>,
    opened: BTreeSet<RowKey>,
) -> Wants<'a> {
    let (said_worlds, said_places, said_since) = said
        .map(|f| (f.worlds, f.places, f.since))
        .unwrap_or_default();
    Wants {
        peer_follows: &peer.follows,
        said_worlds,
        peer_places: &peer.places,
        said_places,
        since: peer.since.or(said_since),
        opened,
        predicted: &peer.predicted,
    }
}

/// The parent entities or conversations the row at `key` is a part of, by its key alone (zero table scans):
/// - `memory.edge`: both endpoint entities;
/// - `memory.document` / `memory.claim`: the subject entity;
/// - `memory.session` / `memory.turn` / `memory.message`: the conversation;
/// - pack tables whose key leads with a 33-byte stored id followed by end, `/`, or another stored id:
///   the entity or conversation with that id (covers `tasks.*`, `notes.*`, `talk.*`, etc.).
fn parents_of_part(key: &RowKey) -> Vec<RowKey> {
    let entity_ids = match &key.table {
        table if *table == TABLE_EDGE => 2,
        table if *table == TABLE_DOCUMENT || *table == TABLE_CLAIM => 1,
        _ => 0,
    };
    if entity_ids > 0 {
        return key
            .key
            .chunks_exact(33)
            .take(entity_ids)
            .filter(|id| Id::from_stored(id).is_some())
            .map(|id| RowKey::new(TABLE_ENTITY, id.to_vec()))
            .collect();
    }
    if core_rows::conversation::KEPT_TABLES.contains(&key.table)
        && key.table != core_rows::conversation::TABLE_CONVERSATION
    {
        return core_rows::conversation::conversation_of(key)
            .into_iter()
            .collect();
    }
    if !CORE_NOTIONS.contains(&key.table.first_segment())
        && let Some(first) = key.key.get(..33)
        && Id::from_stored(first).is_some()
    {
        let rest = &key.key[33..];
        let hangs = rest.is_empty()
            || rest[0] == b'/'
            || rest
                .get(..33)
                .is_some_and(|next| Id::from_stored(next).is_some());
        if hangs {
            return vec![
                RowKey::new(TABLE_ENTITY, first.to_vec()),
                RowKey::new(core_rows::conversation::TABLE_CONVERSATION, first.to_vec()),
            ];
        }
    }
    Vec::new()
}

fn key_is_opened(opened: &BTreeSet<RowKey>, key: &RowKey) -> bool {
    !opened.is_empty()
        && (opened.contains(key) || parents_of_part(key).iter().any(|p| opened.contains(p)))
}

fn is_opened(want: &Wants<'_>, key: &RowKey) -> bool {
    key_is_opened(&want.opened, key)
}

/// What a level holds of one row the peer's Grant admits, by the table [`crate::RESIDENCE_LEVELS`].
/// Every level above thin holds the base: the structure, a thin index of what exists (via
/// `replica.thin_index`), and what it opened ("Every other machine holds the root document, a thin
/// index and what it opened", CROSS-ARCH-0024 `#path-e-residence`); the other levels add to it.
fn level_holds(level: Level, want: &Wants<'_>, key: &RowKey, row: &Row) -> bool {
    if level == Level::Thin {
        return false;
    }
    if level == Level::FullCopy || vault_wide(&row.place) {
        return true;
    }
    if !is_content(&key.table) {
        return true;
    }
    let in_window = want.since.is_some_and(|s| row.stamp.when >= s);
    let extra = match level {
        Level::Thin | Level::FullCopy => unreachable!(),
        Level::Shallow => key.table == TABLE_ENTITY && in_window,
        Level::FollowWorlds => {
            (key.table == TABLE_ENTITY && in_window && !want.has_place_filter())
                || want.follows_world(&row.place.world)
                || want.follows_place(&row.place)
        }
        Level::RecentMonths => in_window,
        Level::Predicted => {
            (key.table == TABLE_ENTITY && in_window) || want.predicted.contains(key)
        }
    };
    extra || is_opened(want, key)
}

/// True when a mark here keeps the row out: the row is in an erase, or deleted. A row written again
/// after a delete mark ordered by stamps is not kept out: it is sent, and its mark beside it.
fn kept_out(snapshot: &dyn WholeView, key: &RowKey, row: &Row) -> bool {
    let memorys = snapshot
        .get(&mark_key_in(TABLE_MARK, key))
        .and_then(|m| AnyMark::read(&m, &TABLE_MARK))
        .is_some_and(|m| m.keeps_out());
    memorys || delete_mark_here(snapshot, key).is_some_and(|m| m.keeps_out(&row.stamp))
}

/// The units a peer may be sent from this machine's store, decided here (RP-6): nothing to a
/// machine that is out or whose Grant admits nothing; the authority log and the catalogue to
/// every other machine above thin; the marks its Grant admits; and the rows its Grant admits and
/// its level holds. A row of a kind that stays on one machine is never sent; a row of a kind this
/// machine does not know is sent untouched. A row in an erase is never sent (RP-4). An eviction
/// writes no mark, so it is never sent as a delete (RP-7). A row's lineage and its holders list
/// ride beside it in its unit and are never sent as units of their own.
///
/// What the peer follows (worlds, places, window, what it opened) is read from its own row
/// ([`crate::Follows`]) and joined with what `peer` hands; the peer's word chooses only inside
/// what its Grant admits (the carriage is checked first) and what its level holds.
///
/// A copy that has not joined sends nothing (RP-12, seam 11: "no send leaves"): its rows came with
/// an image and are bounds and nothing more until it joins (RP-16), and the join's own work needs
/// no send of this path (pairing carries the enrolment).
// OPEN[B2-02]: a row of a kind this machine does not know is sent as if it travels ("replicate by default"); if he rules otherwise, such rows wait for their declaration.
// CHOICE[C61]: the declaration alone (or none, for a kind not yet known) is enough to carry a pack's rows; no body is asked.
// CHOICE[C46]: on a copy that has not joined no send leaves; here, sync's own sends wait too.
// TRIAL[replica-22]: seam 11 names the sends of `call` and the claims of `tick`; sync's own sends are read as sends too, so the join needs none of them (pairing carries the enrolment); if a join needs an exchange, the design must say which units may leave first.
pub fn units_for_peer(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
) -> Vec<Unit> {
    if !sends_to(snapshot, machines, peer) {
        return Vec::new();
    }
    units_for_peer_counted(snapshot, machines, peer, catalogue_table).0
}

/// [`units_for_peer`], the full pass, with the number of rows it passed over (every row of the vault).
pub fn units_for_peer_counted(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
) -> (Vec<Unit>, usize) {
    if !sends_to(snapshot, machines, peer) {
        return (Vec::new(), 0);
    }
    let want = wants_of(snapshot, peer);
    let mut looked = 0;
    let units = snapshot
        .rows_kept()
        .filter_map(|(key, row)| {
            looked += 1;
            unit_for_peer(snapshot, peer, &want, catalogue_table, &key, &row)
        })
        .collect();
    (units, looked)
}

/// What [`units_for_peer`] gives `peer` of the rows at `changed` (the keys the Store's feed names since the commit the
/// peer applied) and of the rows whose units carry one of them beside them: a row whose lineage or holders list
/// changed, the parts of an entity whose list changed and, when the row a list is about is not sent to this peer
/// itself, every row written from it (its list rides in their units). The same judgement as the full pass, row by
/// row ([`wants_of_one_row`]); a key with no row now (a delete, an eviction) gives nothing, as the full pass does.
/// The caller sends this only while the peer's wants are the same as when it applied ([`wants_mark`]). Gives the
/// units and the number of rows passed over.
pub fn units_for_rows(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
    changed: &BTreeSet<RowKey>,
) -> (Vec<Unit>, usize) {
    if !sends_to(snapshot, machines, peer) {
        return (Vec::new(), 0);
    }
    let mut want = None;
    let (keys, looked) = keys_for_rows_with(snapshot, peer, &mut want, catalogue_table, changed);
    if keys.is_empty() {
        return (Vec::new(), looked);
    }
    let want = want.unwrap_or_else(|| wants_of(snapshot, peer));
    let units = units_at_keys_with(snapshot, peer, &want, catalogue_table, &keys);
    (units, looked)
}

/// The keys of an incremental pass, including the rows carrying changed lists and
/// lineage. Expand once, before taking slices: two feed keys can name the same row.
pub fn keys_for_rows(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
    changed: &BTreeSet<RowKey>,
) -> (Vec<RowKey>, usize) {
    if !sends_to(snapshot, machines, peer) {
        return (Vec::new(), 0);
    }
    let mut want = None;
    keys_for_rows_with(snapshot, peer, &mut want, catalogue_table, changed)
}

/// [`keys_for_rows`] by the wants `peer` and `said` of an earlier hand-over, whatever the peer says now.
pub fn keys_for_rows_as(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    said: Option<&Follows>,
    catalogue_table: Option<&Name>,
    changed: &BTreeSet<RowKey>,
) -> (Vec<RowKey>, usize) {
    if !sends_to(snapshot, machines, peer) {
        return (Vec::new(), 0);
    }
    let said = said.filter(|_| peer.level != Level::FullCopy).cloned();
    let mut want = Some(wants_as_said(peer, said));
    keys_for_rows_with(snapshot, peer, &mut want, catalogue_table, changed)
}

fn keys_for_rows_with<'a>(
    snapshot: &dyn WholeView,
    peer: &'a PeerWants,
    want: &mut Option<Wants<'a>>,
    catalogue_table: Option<&Name>,
    changed: &BTreeSet<RowKey>,
) -> (Vec<RowKey>, usize) {
    let mut looked = 0;
    let mut keys: BTreeSet<RowKey> = BTreeSet::new();
    let mut lists_of_unsent: BTreeSet<RowKey> = BTreeSet::new();
    let shallow_thin = peer.level != Level::FullCopy && peer.level != Level::Thin;
    let insert_with_marks = |keys: &mut BTreeSet<RowKey>, about: RowKey| {
        keys.insert(mark_key_in(TABLE_DELETE_MARK, &about));
        keys.insert(core_memory::mark_key_of(&about));
        keys.insert(about);
    };
    for key in changed {
        if key.table == TABLE_VERSIONS_SEEN {
            if let Some(about) = row_of_seen_key(key) {
                insert_with_marks(&mut keys, about);
            }
        } else if key.table == TABLE_VERSION_BESIDE {
            if let Some((about, _)) = parse_version_beside_key(key) {
                insert_with_marks(&mut keys, about);
            }
        } else if key.table == TABLE_LINEAGE {
            if let Some(about) = core_memory::row_of_lineage_key(key) {
                if let Some((parent, _)) = parse_version_beside_key(&about) {
                    insert_with_marks(&mut keys, parent);
                } else {
                    if shallow_thin {
                        lists_of_unsent.insert(about.clone());
                    }
                    keys.insert(about);
                }
            }
        } else if key.table == TABLE_HOLDERS {
            if let Some(about) = core_memory::row_of_holders_key(key) {
                if let Some((parent, _)) = parse_version_beside_key(&about) {
                    insert_with_marks(&mut keys, parent);
                } else {
                    keys.extend(parts_of(snapshot, &about));
                    looked += 1;
                    let w = want.get_or_insert_with(|| wants_of(snapshot, peer));
                    let sent = snapshot.get(&about).and_then(|row| {
                        unit_for_peer(snapshot, peer, w, catalogue_table, &about, &row)
                    });
                    if !matches!(sent, Some(Unit::Row(ref c)) if c.key == about) {
                        lists_of_unsent.insert(about.clone());
                    }
                    keys.insert(about);
                }
            }
        } else {
            if shallow_thin
                && key.table != crate::TABLE_THIN_INDEX
                && !key.table.is_under(&Name::new("memory.index"))
                && core_rows::store::core_only_table(&key.table).is_none()
            {
                lists_of_unsent.insert(key.clone());
            }
            keys.insert(key.clone());
        }
    }
    if !lists_of_unsent.is_empty() {
        // A list of a row this peer is not sent rides only in the units of the rows written from it.
        for (bytes, row) in snapshot.scan(&TABLE_LINEAGE, &[]) {
            looked += 1;
            let from = row
                .read::<core_memory::lineage::Lineage>()
                .is_some_and(|l| l.sources.keys().any(|s| lists_of_unsent.contains(s)));
            if from
                && let Some(about) =
                    core_memory::row_of_lineage_key(&RowKey::new(TABLE_LINEAGE, bytes))
            {
                if let Some((parent, _)) = parse_version_beside_key(&about) {
                    insert_with_marks(&mut keys, parent);
                } else {
                    keys.insert(about);
                }
            }
        }
    }
    looked += keys.len();
    (keys.into_iter().collect(), looked)
}

/// Precomputed per-peer judgement state for a snapshot: checks `sends_to` and decodes `Follows`
/// at most once, then borrows `opened`/`predicted` across every row judged against it.
pub struct RowJudge<'a> {
    peer: &'a PeerWants,
    want: Wants<'a>,
    catalogue_table: Option<&'a Name>,
    sends: bool,
}

impl<'a> RowJudge<'a> {
    pub fn new(
        snapshot: &dyn WholeView,
        machines: &MachinePart,
        peer: &'a PeerWants,
        catalogue_table: Option<&'a Name>,
    ) -> Self {
        let sends = sends_to(snapshot, machines, peer);
        let want = if sends {
            wants_of(snapshot, peer)
        } else {
            wants_with(peer, None, BTreeSet::new())
        };
        Self {
            peer,
            want,
            catalogue_table,
            sends,
        }
    }

    /// The judgement of an earlier hand-over: by the wants `peer` and `said` of then, whatever the peer says now.
    pub fn as_it_was(
        snapshot: &dyn WholeView,
        machines: &MachinePart,
        peer: &'a PeerWants,
        said: Option<&Follows>,
        catalogue_table: Option<&'a Name>,
    ) -> Self {
        let said = said.filter(|_| peer.level != Level::FullCopy).cloned();
        Self {
            peer,
            want: wants_as_said(peer, said),
            catalogue_table,
            sends: sends_to(snapshot, machines, peer),
        }
    }

    /// Judges one already-fetched `(key, row)` pair on `snapshot`.
    pub fn unit_for_row(&self, snapshot: &dyn WholeView, key: &RowKey, row: &Row) -> Option<Unit> {
        if !self.sends {
            return None;
        }
        unit_for_peer(
            snapshot,
            self.peer,
            &self.want,
            self.catalogue_table,
            key,
            row,
        )
    }

    /// Judges the row at `key` on `snapshot`.
    pub fn unit_at_key(&self, snapshot: &dyn WholeView, key: &RowKey) -> Option<Unit> {
        if !self.sends {
            return None;
        }
        let row = snapshot.get(key)?;
        unit_for_peer(
            snapshot,
            self.peer,
            &self.want,
            self.catalogue_table,
            key,
            &row,
        )
    }
}

/// One slice in the caller's order. The keys are candidates only: use the same
/// admission and row judgement as the full pass, on its original snapshot.
pub fn units_at_keys(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
    keys: &[RowKey],
) -> Vec<Unit> {
    if !sends_to(snapshot, machines, peer) || keys.is_empty() {
        return Vec::new();
    }
    let want = wants_of(snapshot, peer);
    units_at_keys_with(snapshot, peer, &want, catalogue_table, keys)
}

fn units_at_keys_with(
    snapshot: &dyn WholeView,
    peer: &PeerWants,
    want: &Wants<'_>,
    catalogue_table: Option<&Name>,
    keys: &[RowKey],
) -> Vec<Unit> {
    keys.iter()
        .filter_map(|key| {
            let row = snapshot.get(key)?;
            unit_for_peer(snapshot, peer, want, catalogue_table, key, &row)
        })
        .collect()
}

/// The mark of everything the sender judges `peer` by beside each row: the Gate's [`PeerWants`] (its Grant, level,
/// worlds, places, window, predictions), the peer's own word of what it follows, whether it is sent anything at all, and
/// this copy's state against it. A hand-over of [`units_for_rows`] since a commit is what the full pass would add
/// only while this mark is the one of that commit; when it moved, the sender passes over the whole vault again.
pub fn wants_mark(snapshot: &dyn WholeView, machines: &MachinePart, peer: &PeerWants) -> Id {
    wants_mark_as(
        snapshot,
        machines,
        peer,
        follows_of(snapshot, peer.machine).as_ref(),
    )
}

/// [`wants_mark`] of a peer that wants `peer` and said it follows `said`, on `snapshot`. When it is still the mark of
/// an earlier hand-over with the wants of then, nothing but the wants moved since.
pub fn wants_mark_as(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    said: Option<&Follows>,
) -> Id {
    let state = peer_copy(snapshot, peer.machine).state;
    let text = format!(
        "{peer:?}|{said:?}|{}|{state:?}",
        sends_to(snapshot, machines, peer)
    );
    Id::of(crate::PURPOSE_WANTS_MARK, &[text.as_bytes()])
}

/// False for a peer that is sent nothing at all: this copy has not joined, the machine is out, its
/// Grant admits nothing, or it is thin.
pub fn sends_to(snapshot: &dyn WholeView, machines: &MachinePart, peer: &PeerWants) -> bool {
    copy_state(snapshot).joined
        && machines.is_in(&peer.machine)
        && !peer.carriage.is_nothing()
        && peer.level != Level::Thin
}

/// The unit [`units_for_peer`] holds for the one row at `key`, when it gives this peer that row as
/// a row unit NOW: the same judgement on the same values (this copy joined, the machine in, its
/// Grant, its level, what a mark keeps out), at the cost of that row and the peer's own word of
/// what it follows: no pass over the vault and no scan of a table, however many rows the peer
/// opened ([`wants_of_one_row`]). None for a row this peer is not sent, and for an act and a catalogue row. The server of
/// an ask for large bytes judges the ask on it (`crate::bytes::piece_to_serve`), after the filters
/// of its own sender. It reads the snapshot handed in and nothing else: no Store's bytes, no row
/// outside what `units_for_peer` would give this peer.
pub fn row_unit_for_peer(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
    key: &RowKey,
) -> Option<Unit> {
    if !sends_to(snapshot, machines, peer) {
        return None;
    }
    if let Some(row) = snapshot.get(key) {
        let matched = unit_for_peer(
            snapshot,
            peer,
            &wants_of_one_row(snapshot, peer, key),
            catalogue_table,
            key,
            &row,
        )
        .filter(|u| {
            matches!(u, Unit::Row(c) if c.key == *key)
                || matches!(u, Unit::DeleteMark(m) if m.key == *key && !m.with.is_empty())
        });
        if matched.is_some() || key.table != crate::TABLE_THIN_INDEX {
            return matched;
        }
    }
    // Thin index rows are synthesized from unopened entities on a full copy (zero table scans).
    if key.table == crate::TABLE_THIN_INDEX
        && let Some(target) = crate::thin_index::target_of_thin_index_key(key)
        && let Some(row) = snapshot.get(&target)
    {
        return unit_for_peer(
            snapshot,
            peer,
            &wants_of_one_row(snapshot, peer, &target),
            catalogue_table,
            &target,
            &row,
        )
        .filter(|u| matches!(u, Unit::Row(c) if c.key == *key));
    }
    None
}

/// Packages ONE row at `key` as a travelling `Unit::Row` for `peer` when `peer` is in the vault,
/// its `Carriage` admits the row's place, the row travels and is not kept out by any delete/erase
/// mark — bypassing only `level_holds` for an on-demand fetch whose caller authorization was already
/// proved by the Gate's `NarrowedView`.
pub fn row_unit_if_admitted(
    snapshot: &dyn WholeView,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
    key: &RowKey,
) -> Option<Unit> {
    if !sends_to(snapshot, machines, peer) {
        return None;
    }
    let row = snapshot.get(key)?;
    let full = PeerWants {
        level: Level::FullCopy,
        ..peer.clone()
    };
    let want = wants_with(&full, None, BTreeSet::new());
    unit_for_peer(snapshot, &full, &want, catalogue_table, key, &row)
        .filter(|u| matches!(u, Unit::Row(_)))
}

/// Builds the `with` companions for a `BothStand` row or delete mark, filtered for `peer.carriage`.
fn both_stand_with(
    snapshot: &dyn WholeView,
    peer: &PeerWants,
    target: &RowKey,
    main_row: Option<&Row>,
    seen_fallback_place: core_rows::scope::Place,
    seen_fallback_stamp: core_rows::store::Stamp,
    raw_state: &KeyState,
) -> Vec<(RowKey, Row)> {
    let filtered = filter_for_peer(raw_state, |p| peer.carriage.carries(p, false));
    let main_id = main_row.map(VersionId::of_row);
    let mut out: Vec<(RowKey, Row)> = Vec::new();
    let mut beside_keys: Vec<RowKey> = Vec::new();
    let mut extra_holders: BTreeSet<RowKey> = BTreeSet::new();

    for (vid, vrow) in &filtered.versions {
        if Some(*vid) == main_id {
            continue;
        }
        let (vb_key, vb_outer) = version_beside_row(target, vrow);
        beside_keys.push(vb_key.clone());
        out.push((vb_key.clone(), vb_outer));
        // Carry this version beside's own lineage and holders list (plus sources' holders lists).
        let lk = lineage_key(&vb_key);
        if let Some(lrow) = snapshot.get(&lk) {
            if let Some(lin) = lrow.read::<core_memory::lineage::Lineage>() {
                for src in lin.sources.keys() {
                    extra_holders.insert(holders_key(src));
                }
            }
            out.push((lk, lrow));
        }
        let hk = holders_key(&vb_key);
        if let Some(hrow) = snapshot.get(&hk) {
            out.push((hk, hrow));
        }
    }
    for hk in extra_holders {
        if !out.iter().any(|(k, _)| *k == hk)
            && let Some(hrow) = snapshot.get(&hk)
        {
            out.push((hk, hrow));
        }
    }

    let vs = filtered.to_versions_seen();
    let has_beside = !beside_keys.is_empty();
    if !(main_row.is_some() && vs.is_implicit_for(main_row, has_beside)) {
        let sk = seen_key(target);
        let (seen_place, seen_stamp) = snapshot
            .get(&sk)
            .filter(|r| peer.carriage.carries(&r.place, false))
            .map(|r| (r.place, r.stamp))
            .unwrap_or((seen_fallback_place, seen_fallback_stamp));
        let d = seen_draft(target, seen_place, &vs);
        out.push((d.key, Row::new(d.kind, d.place, seen_stamp, d.body)));
    }
    out
}

/// Collects the ordinary lineage and holders list companions of a row stored at `storage_key`,
/// remapping its own lineage/holders keys to `target` when `storage_key != target` (used when an
/// unadmitted live version is skipped and an admitted version beside stands in as the unit's row).
fn row_companions(
    snapshot: &dyn WholeView,
    target: &RowKey,
    storage_key: &RowKey,
) -> Vec<(RowKey, Row)> {
    let mut out = Vec::new();
    let lkey = lineage_key(storage_key);
    let lineage = snapshot.get(&lkey).and_then(|row| {
        let parsed = row.read::<core_memory::lineage::Lineage>();
        out.push((lineage_key(target), row));
        parsed
    });
    let hkey = holders_key(storage_key);
    if let Some(hrow) = snapshot.get(&hkey) {
        out.push((holders_key(target), hrow));
    }
    let subject =
        core_rows::memory::claim_of_key(target).map(|(entity, _)| core_memory::entity_key(entity));
    let on_the_way = subject
        .into_iter()
        .chain(lineage.into_iter().flat_map(|l| l.sources.into_keys()));
    for src in on_the_way {
        let hk = holders_key(&src);
        if !out.iter().any(|(k, _)| *k == hk)
            && let Some(hrow) = snapshot.get(&hk)
        {
            out.push((hk, hrow));
        }
    }
    out
}

/// The unit one row is sent as, or none when this peer is not sent it.
fn unit_for_peer(
    snapshot: &dyn WholeView,
    peer: &PeerWants,
    want: &Wants<'_>,
    catalogue_table: Option<&Name>,
    key: &RowKey,
    row: &Row,
) -> Option<Unit> {
    let kind = snapshot.kind(&row.kind);
    if kind.is_some_and(|k| !k.travels())
        || key.table == TABLE_LINEAGE
        || key.table == TABLE_HOLDERS
        || is_versions_beside_table(&key.table)
    {
        return None;
    }
    if key.table == TABLE_ACT {
        return core_vault::log::read_act(row).map(Unit::Act);
    }
    if catalogue_table == Some(&key.table) {
        return Some(Unit::Catalogue(CatalogueUnit::new(
            key.clone(),
            row.clone(),
        )));
    }
    if key.table == TABLE_MARK || key.table == TABLE_DELETE_MARK {
        if !peer.carriage.carries(&row.place, true) {
            return None;
        }
        return Some(match AnyMark::read(row, &key.table) {
            Some(m) if m.is_erase() => Unit::EraseMark(MarkUnit::new(key.clone(), row.clone())),
            Some(m) if m.keeps_out() => {
                if let Some(marked) = crate::unit::marked_by(key)
                    && (snapshot.get(&seen_key(&marked)).is_some()
                        || !read_beside(snapshot, &marked).is_empty())
                {
                    let raw_state = read_local_state(snapshot, &marked);
                    let with = both_stand_with(
                        snapshot, peer, &marked, None, row.place, row.stamp, &raw_state,
                    );
                    Unit::DeleteMark(MarkUnit::with_beside(key.clone(), row.clone(), with))
                } else {
                    Unit::DeleteMark(MarkUnit::new(key.clone(), row.clone()))
                }
            }
            _ => Unit::Row(CarriedRow::new(
                key.clone(),
                row.clone(),
                MergeRule::StrongerMark,
                Vec::new(),
            )),
        });
    }
    let has_versions_meta =
        || snapshot.get(&seen_key(key)).is_some() || !read_beside(snapshot, key).is_empty();
    let rule = match rule_for(kind, &key.table, MergeRule::LaterStamp) {
        MergeRule::BothStand => MergeRule::BothStand,
        _ if kind.is_none() && has_versions_meta() => MergeRule::BothStand,
        other => other,
    };
    // No version is ever kept beside a row without what was seen of that row: where this is not here, the row stands
    // alone, and one look-up has said so. Judging one row scans no table.
    let one_of_many = || rule == MergeRule::BothStand && snapshot.get(&seen_key(key)).is_some();
    if kept_out(snapshot, key, row) {
        return None;
    }
    if !peer.carriage.carries(&row.place, false) {
        // For a BothStand row whose winning version sits in an unadmitted place, still send any
        // admitted versions beside (with unadmitted versions stripped from both unit and seen).
        if one_of_many() {
            let raw_state = read_local_state(snapshot, key);
            let filtered = filter_for_peer(&raw_state, |p| peer.carriage.carries(p, false));
            if let (Some((win_id, win_row)), _) = winner_and_beside(&filtered)
                && level_holds(peer.level, want, key, win_row)
            {
                let storage = version_beside_key(key, win_id);
                let mut with = row_companions(snapshot, key, &storage);
                with.extend(both_stand_with(
                    snapshot,
                    peer,
                    key,
                    Some(win_row),
                    win_row.place,
                    win_row.stamp,
                    &raw_state,
                ));
                return Some(Unit::Row(CarriedRow::new(
                    key.clone(),
                    win_row.clone(),
                    MergeRule::BothStand,
                    with,
                )));
            }
        }
        return None;
    }
    if key.table == crate::TABLE_THIN_INDEX {
        if peer.level == Level::Thin || peer.level == Level::FullCopy {
            return None;
        }
        // If this machine also holds the full target row, visiting the target emits the authoritative unit.
        if let Some(target) = crate::thin_index::target_of_thin_index_key(key)
            && snapshot.get(&target).is_some()
        {
            return None;
        }
        return Some(Unit::Row(CarriedRow::new(
            key.clone(),
            row.clone(),
            MergeRule::LaterStamp,
            Vec::new(),
        )));
    }
    if !level_holds(peer.level, want, key, row) {
        if peer.level != Level::Thin && key.table == TABLE_ENTITY {
            return crate::thin_index::unit_for_entity(snapshot, key, row);
        }
        return None;
    }
    let mut with = row_companions(snapshot, key, key);
    if one_of_many() {
        let raw_state = read_local_state(snapshot, key);
        with.extend(both_stand_with(
            snapshot,
            peer,
            key,
            Some(row),
            row.place,
            row.stamp,
            &raw_state,
        ));
    }
    Some(Unit::Row(CarriedRow::new(
        key.clone(),
        row.clone(),
        rule,
        with,
    )))
}

/// The digest of what a peer should hold of this machine's store: compared on both sides before
/// either says "caught up" (RP-11). It covers each unit's key and content, not the stamps of acts
/// (Vault stamps an act on each machine) and not lineage (sealed may differ by machine, ME-7). Of a
/// row's holders list it covers the body (who reads the row), not the stamp: each machine writes the
/// same list under its own stamp when a person's erase arrives. A list that names readers adds them (one that names
/// none is hashed as before).
fn versions_digest_extra(with: &[(RowKey, Row)], main_row: Option<&Row>) -> Option<Vec<u8>> {
    let mut beside: Vec<(
        &RowKey,
        &Row,
        Option<(&[u8], Option<&core_rows::readers::Readers>)>,
    )> = with
        .iter()
        .filter(|(k, _)| k.table == TABLE_VERSION_BESIDE)
        .map(|(k, r)| {
            let hk = holders_key(k);
            let list = with
                .iter()
                .find(|(lk, _)| *lk == hk)
                .map(|(_, lr)| (lr.body.as_slice(), lr.readers.as_ref()));
            (k, r, list)
        })
        .collect();
    beside.sort_by(|(a, _, _), (b, _, _)| a.cmp(b));

    let seen_body = with
        .iter()
        .find(|(k, _)| k.table == TABLE_VERSIONS_SEEN)
        .and_then(|(_, r)| {
            let vs = r.read_in_form::<VersionsSeen>().ok()?;
            if vs.is_implicit_for(main_row, !beside.is_empty()) {
                None
            } else {
                Some(r.body.as_slice())
            }
        });

    if seen_body.is_none() && beside.is_empty() {
        return None;
    }
    Some(postcard::to_allocvec(&(seen_body, beside)).expect("versions digest part encodes"))
}

pub fn holding_digest(units: &[Unit]) -> Id {
    let mut items: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
    for u in units {
        let (k, v) = match u {
            Unit::Row(c) => {
                let own_hkey = holders_key(&c.key);
                let base = match c.with.iter().find(|(k, _)| {
                    *k == own_hkey
                        || (k.table == TABLE_HOLDERS
                            && parse_version_beside_key(
                                &core_memory::row_of_holders_key(k)
                                    .unwrap_or_else(|| c.key.clone()),
                            )
                            .is_none())
                }) {
                    Some((_, list)) => match &list.readers {
                        None => postcard::to_allocvec(&(&c.row, &list.body)),
                        Some(readers) => postcard::to_allocvec(&(&c.row, &list.body, readers)),
                    },
                    None => postcard::to_allocvec(&c.row),
                };
                let val = match versions_digest_extra(&c.with, Some(&c.row)) {
                    Some(extra) => postcard::to_allocvec(&(base.expect("a row encodes"), extra)),
                    None => base,
                };
                (postcard::to_allocvec(&c.key), val)
            }
            Unit::Act(a) => (postcard::to_allocvec(&a.id()), Ok(Vec::new())),
            Unit::DeleteMark(m) => {
                let base = postcard::to_allocvec(&m.mark);
                let val = match versions_digest_extra(&m.with, None) {
                    Some(extra) => postcard::to_allocvec(&(base.expect("a mark encodes"), extra)),
                    None => base,
                };
                (postcard::to_allocvec(&m.key), val)
            }
            Unit::EraseMark(m) => (
                postcard::to_allocvec(&m.key),
                postcard::to_allocvec(&m.mark),
            ),
            Unit::Catalogue(c) => (postcard::to_allocvec(&c.key), postcard::to_allocvec(&c.row)),
        };
        items.insert(k.expect("a key encodes"), v.expect("a row encodes"));
    }
    let flat: Vec<&[u8]> = items
        .iter()
        .flat_map(|(k, v)| [k.as_slice(), v.as_slice()])
        .collect();
    Id::of(PURPOSE_HOLDING_DIGEST, &flat)
}

// ---------------------------------------------------------------------------------------------
// This machine's copy against one peer
// ---------------------------------------------------------------------------------------------

/// The stored state of this machine's copy against one peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerCopy {
    pub peer: MachineId,
    pub state: StoredBehind,
    /// When both sides last found the same digest.
    pub compared_at: Option<Moment>,
}

/// [`BehindState`] as stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoredBehind {
    NotFilled,
    Behind,
    CaughtUp,
    BehindErase,
}

impl From<StoredBehind> for BehindState {
    fn from(s: StoredBehind) -> BehindState {
        match s {
            StoredBehind::NotFilled => BehindState::NotFilled,
            StoredBehind::Behind => BehindState::Behind,
            StoredBehind::CaughtUp => BehindState::CaughtUp,
            StoredBehind::BehindErase => BehindState::BehindErase,
        }
    }
}
impl From<BehindState> for StoredBehind {
    fn from(s: BehindState) -> StoredBehind {
        match s {
            BehindState::NotFilled => StoredBehind::NotFilled,
            BehindState::Behind => StoredBehind::Behind,
            BehindState::CaughtUp => StoredBehind::CaughtUp,
            BehindState::BehindErase => StoredBehind::BehindErase,
        }
    }
}

fn peer_key(peer: MachineId) -> RowKey {
    RowKey::by_id(TABLE_PEER, peer.0)
}

/// This machine's copy against `peer`: "not yet filled" until a first fill.
pub fn peer_copy(view: &dyn View, peer: MachineId) -> PeerCopy {
    view.get(&peer_key(peer))
        .and_then(|r| r.read_in_form().ok())
        .unwrap_or(PeerCopy {
            peer,
            state: StoredBehind::NotFilled,
            compared_at: None,
        })
}

/// Moves this machine's copy against `peer` by one row of the table.
pub fn move_copy(
    view: &dyn View,
    peer: MachineId,
    by: BehindMove,
    to: BehindState,
    at: Option<Moment>,
) -> Result<Batch, Refusal> {
    let now = peer_copy(view, peer);
    BEHIND_LIFE.go(now.state.into(), by, to)?;
    let next = PeerCopy {
        peer,
        state: to.into(),
        compared_at: at.or(now.compared_at),
    };
    let key = peer_key(peer);
    let is = view
        .get(&key)
        .map(|r| Expected::Version(r.version()))
        .unwrap_or(Expected::Absent);
    Ok(Batch::new()
        .expect(key.clone(), is)
        .put(crate::draft_in_form(key, KIND_PEER, log_place(), &next)))
}

/// After an exchange: caught up only when both sides found the same digest (RP-11).
pub fn exchanged(
    view: &dyn View,
    peer: MachineId,
    mine: Id,
    theirs: Id,
    at: Moment,
) -> Result<Batch, Refusal> {
    if mine == theirs {
        move_copy(
            view,
            peer,
            BehindMove::Exchange,
            BehindState::CaughtUp,
            Some(at),
        )
    } else {
        move_copy(view, peer, BehindMove::Exchange, BehindState::Behind, None)
    }
}

/// "Caught up" is said only from the stored state, never assumed.
pub fn caught_up(view: &dyn View, peer: MachineId) -> Result<(), Refusal> {
    match peer_copy(view, peer).state {
        StoredBehind::CaughtUp => Ok(()),
        _ => Err(Refusal::new(
            words::NOT_COMPARED,
            "the two sides have not both found the same holding",
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// A machine behind an erase: a fresh state of the part
// ---------------------------------------------------------------------------------------------

/// The fresh state of a part for a machine behind an erase, or behind the oldest history kept:
/// only the home machine sends one ("Replacements go from home to device only", ARCH-0023b). It
/// is what the peer may be sent now: the rows as they stand, the marks, no history. What was
/// erased is not among the rows, so it is never sent (RP-4).
pub fn fresh_state_for(
    snapshot: &dyn WholeView,
    this: MachineId,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
) -> Result<Vec<Unit>, Refusal> {
    fresh_state_for_counted(snapshot, this, machines, peer, catalogue_table).map(|(units, _)| units)
}

/// [`fresh_state_for`], with the number of rows it passed over.
pub fn fresh_state_for_counted(
    snapshot: &dyn WholeView,
    this: MachineId,
    machines: &MachinePart,
    peer: &PeerWants,
    catalogue_table: Option<&Name>,
) -> Result<(Vec<Unit>, usize), Refusal> {
    may_send_fresh(snapshot, this, machines)?;
    Ok(units_for_peer_counted(
        snapshot,
        machines,
        peer,
        catalogue_table,
    ))
}

/// Admission for a fresh state, also checked between slices of a hand-over.
pub fn may_send_fresh(
    snapshot: &dyn WholeView,
    this: MachineId,
    machines: &MachinePart,
) -> Result<(), Refusal> {
    if machines.home() != Some(this) {
        return Err(Refusal::new(
            words::NOT_HOME,
            "only the home machine sends a fresh state of a part",
        ));
    }
    if !copy_state(snapshot).joined {
        return Err(Refusal::new(
            crate::copies::words::WAITS_FOR_JOIN,
            "this copy has not joined: no fresh state leaves it",
        ));
    }
    Ok(())
}

/// A write of this machine that gave way when a part was replaced, kept for its writer (RP-14).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub key: RowKey,
    pub row: Row,
}

pub(crate) fn conflict_draft(key: &RowKey, row: &Row) -> Draft {
    let mut k = postcard::to_allocvec(key).expect("a row key encodes");
    k.extend_from_slice(&row.version().to_stored());
    // The copy holds the row's words: it carries the row's readers unchanged.
    crate::draft_in_form(
        RowKey::new(TABLE_CONFLICT, k),
        KIND_CONFLICT,
        row.place,
        &Conflict {
            key: key.clone(),
            row: row.clone(),
        },
    )
    .with_readers(row.readers.clone())
}

/// The conflict copy of a write that gave way, kept for its writer (RP-14). The copy of a row of a held kind takes
/// the row's holders list beside it (a list of nobody where none stands here), so the one judge of a read holds the
/// copy as it held the row: its words reach no reader the row's list did not name.
pub(crate) fn keep_conflict(
    batch: Batch,
    snapshot: &dyn WholeView,
    key: &RowKey,
    row: &Row,
) -> Batch {
    let copy = conflict_draft(key, row);
    let held = snapshot
        .kind(&row.kind)
        .is_some_and(|k| k.readers == core_rows::store::ReaderRule::Holders)
        || snapshot.get(&holders_key(key)).is_some();
    if !held {
        return batch.put(copy);
    }
    let standing = snapshot.get(&holders_key(key));
    let list = standing
        .as_ref()
        .and_then(|r| core_memory::Body::body::<core_rows::memory::Holders>(r))
        .unwrap_or(core_rows::memory::Holders { named: Vec::new() });
    // The list beside the copy is a new draft: it keeps the meet of the standing list's readers and the row's.
    let readers = core_rows::readers::Readers::meet_fields(
        standing.as_ref().and_then(|r| r.readers.as_ref()),
        row.readers.as_ref(),
    );
    let at = holders_key(&copy.key);
    batch
        .put(
            core_memory::stored::draft(at, core_rows::memory::KIND_HOLDERS, row.place, &list)
                .with_readers(readers),
        )
        .put(copy)
}

/// The rows a replacement brings, by key, with the marks among them.
fn replacement_holders_ok(
    with: &[(RowKey, Row)],
    main: Option<&CarriedRow>,
    target: &RowKey,
    k: &RowKey,
    r: &Row,
) -> bool {
    let Some(about) = core_memory::row_of_holders_key(k) else {
        return false;
    };
    if let Some((t, _)) = parse_version_beside_key(&about)
        && t == *target
    {
        let Some((_, vb_outer)) = with.iter().find(|(vk, _)| *vk == about) else {
            return false;
        };
        let Ok(vb) = vb_outer.read_in_form::<VersionBeside>() else {
            return false;
        };
        let synth = CarriedRow::new(about, vb.row, MergeRule::BothStand, Vec::new());
        return holders_as_memory_made(None, &synth, None, k, r).is_ok();
    }
    if let Some(c) = main
        && holders_as_memory_made(None, c, None, k, r).is_ok()
    {
        return true;
    }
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
        return false;
    };
    let synth = CarriedRow::new(vb_key, vb_row, MergeRule::BothStand, vec![(lk, lr)]);
    holders_as_memory_made(None, &synth, None, k, r).is_ok()
}

fn replacement_rows(units: &[Unit]) -> (BTreeMap<RowKey, Row>, KeptOut) {
    let mut rows = BTreeMap::new();
    for u in units {
        match u {
            // A lineage and a holders list come beside their row, never as a unit's own row or a catalogue unit's, as
            // in `receive`.
            Unit::Row(CarriedRow { key, .. }) | Unit::Catalogue(CatalogueUnit { key, .. })
                if key.table == TABLE_LINEAGE
                    || key.table == TABLE_HOLDERS
                    || is_versions_beside_table(&key.table) => {}
            Unit::Row(c) => {
                rows.insert(c.key.clone(), c.row.clone());
                for (k, r) in c.with.iter().filter(|(k, r)| {
                    rides_beside(c, k, r)
                        && (k.table != TABLE_HOLDERS
                            || replacement_holders_ok(&c.with, Some(c), &c.key, k, r))
                }) {
                    rows.insert(k.clone(), r.clone());
                }
            }
            Unit::DeleteMark(m) => {
                rows.insert(m.key.clone(), m.mark.clone());
                if let Some(marked) = m.marked() {
                    for (k, r) in m.with.iter().filter(|(k, r)| {
                        rides_beside_mark(m, &marked, k, r)
                            && (k.table != TABLE_HOLDERS
                                || replacement_holders_ok(&m.with, None, &marked, k, r))
                    }) {
                        rows.insert(k.clone(), r.clone());
                    }
                }
            }
            Unit::EraseMark(m) => {
                rows.insert(m.key.clone(), m.mark.clone());
            }
            Unit::Catalogue(c) => {
                rows.insert(c.key.clone(), c.row.clone());
            }
            // The authority log is not replaced: its acts come in through `receive`.
            Unit::Act(_) => {}
        }
    }
    let marked = kept_out_by(rows.iter());
    (rows, marked)
}

/// A machine behind an erase takes a fresh state of the part it holds (`carriage`): it never merges
/// its old copy. Its own writes it had not yet sent (`unsent`) are applied again on top: one that
/// provably wins (a later stamp, and no mark keeps it out) is carried over; one that loses, or
/// cannot be ordered, gives way and is kept for its writer (RP-14). Every mark held here stays,
/// joined with the fresh state's by strength (a mark never weakens), and a row a mark keeps out is
/// never put back (RP-3, RP-4). What the fresh state's marks reach on THIS machine (rows derived
/// here from an erased row, parts written here) goes with them, each with its mark; a row an
/// erase reaches is never kept as a conflict, since that would keep its bytes. Every removal and
/// every replaced row's index entries go under ONE index upkeep; the rows that land owe their
/// index entries by marker (`replica.index_arrival`), since one commit lands many rows.
// CHOICE[C57]: writes displaced by a replacement are kept and shown to their writers.
pub fn take_replacement(
    snapshot: &dyn WholeView,
    peer: MachineId,
    carriage: &Carriage,
    units: &[Unit],
    unsent: &BTreeSet<RowKey>,
) -> Result<Taken, Refusal> {
    replacement_taken(snapshot, peer, carriage, units, unsent, None, None)
}

/// [`take_replacement`], with the kinds in force and this machine's large bytes. An erase or a
/// delete of the fresh state also takes the rows written HERE of the kinds the marked row's kind
/// declares as erased with it (need G85). A fresh row that names large bytes (need G3) lands only
/// where the row at its key uses them here already (`used`: the Store's list for each key of `units`, as values), and ends the uses
/// it does not name; any other is left out of the replacement, the old row at its key goes, and the
/// exchange that follows lands it with its bytes ([`crate::receive_with_bytes`]). The form without
/// these two lands every row with no use bound, as before uses were named; that exchange binds them.
pub fn take_replacement_with(
    snapshot: &dyn WholeView,
    kinds: &Register<KindDecl>,
    used: &BTreeMap<RowKey, Vec<BlobHash>>,
    peer: MachineId,
    carriage: &Carriage,
    units: &[Unit],
    unsent: &BTreeSet<RowKey>,
) -> Result<Taken, Refusal> {
    replacement_taken(
        snapshot,
        peer,
        carriage,
        units,
        unsent,
        Some(kinds),
        Some(used),
    )
}

/// Dry-run `MarkChain` over every surviving `fresh` `Mark::Deleted` mark (excluding stale marks
/// directly lifted by their own unsent `BothStand` target) to find every child/part/`erased_with`
/// key on `snapshot` that Phase 2's `chain.take` will transitively delete, mapped to the
/// triggering parent delete mark row, alongside the probed `MarkChain` whose pending view holds
/// every surviving erase and retention-delete mark (including cascaded parts) for lineage sealing.
fn probe_mem_deletes<'v>(
    snapshot: &'v dyn WholeView,
    kinds: Option<&'v Register<KindDecl>>,
    fresh: &BTreeMap<RowKey, Row>,
    directly_lifted: &BTreeSet<RowKey>,
    has_erased: bool,
) -> Result<(BTreeMap<RowKey, Row>, Option<MarkChain<'v>>), Refusal> {
    let surviving_mem_deletes: Vec<(&RowKey, &Row)> = fresh
        .iter()
        .filter(|(k, r)| {
            k.table == TABLE_MARK
                && matches!(r.read::<Mark>(), Some(Mark::Deleted { .. }))
                && !directly_lifted.contains(*k)
        })
        .collect();
    let mut cascaded_deletes: BTreeMap<RowKey, Row> = BTreeMap::new();
    if surviving_mem_deletes.is_empty() {
        return Ok((cascaded_deletes, None));
    }
    let mut probe = MarkChain::with_kinds(snapshot, kinds);
    if has_erased {
        for (mk, mrow) in fresh.iter().filter(|(k, _)| k.table == TABLE_MARK) {
            if matches!(mrow.read::<Mark>(), Some(Mark::Erased { .. })) {
                probe.take(mk, mrow)?;
            }
        }
    }
    let mut prev_deleted: BTreeSet<RowKey> = BTreeSet::new();
    for (mk, mrow) in surviving_mem_deletes {
        let marked_key = crate::unit::marked_by(mk);
        probe.take(mk, mrow)?;
        for reached_key in probe.deleted.difference(&prev_deleted) {
            if marked_key.as_ref() != Some(reached_key) {
                cascaded_deletes
                    .entry(reached_key.clone())
                    .or_insert_with(|| mrow.clone());
            }
        }
        prev_deleted.clone_from(&probe.deleted);
    }
    Ok((cascaded_deletes, Some(probe)))
}

/// Applies `seal_arrival` against `seal_view` (which layers surviving `fresh` erase and retention
/// delete marks over `snapshot`) to a local `TABLE_LINEAGE` row while preserving its stamp and
/// readers floor.
fn seal_local_lineage_row(seal_view: &dyn View, orig: &Row) -> Row {
    if let Some(lin) = orig.read::<Lineage>() {
        let sealed = seal_arrival(seal_view, &lin);
        if sealed != lin {
            return Row::new(
                orig.kind.clone(),
                orig.place,
                orig.stamp,
                core_memory::stored::bytes(&sealed),
            )
            .with_readers(orig.readers.clone());
        }
    }
    orig.clone()
}

fn record_min_excluded(min_excluded: &mut BTreeMap<Id, Moment>, vid: VersionId) {
    min_excluded
        .entry(vid.machine)
        .and_modify(|m| {
            if vid.moment < *m {
                *m = vid.moment;
            }
        })
        .or_insert(vid.moment);
}

fn clamp_seen(
    mut seen: BTreeMap<Id, Moment>,
    min_excluded: &BTreeMap<Id, Moment>,
    kept: &KeyState,
) -> BTreeMap<Id, Moment> {
    for (machine, min_ex) in min_excluded {
        let below = kept
            .versions
            .keys()
            .chain(kept.deletes.iter())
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
    seen
}

fn local_state_without_erased_beside(
    snapshot: &dyn WholeView,
    key: &RowKey,
    row: &Row,
    local_live_id: VersionId,
    local_beside: &[(RowKey, VersionId, Row)],
    erased_local_beside: &[(RowKey, VersionId)],
) -> KeyState {
    if erased_local_beside.is_empty() {
        return read_local_state(snapshot, key);
    }
    let mut state = KeyState::default();
    state.record(local_live_id.machine, local_live_id.moment);
    state.versions.insert(local_live_id, row.clone());
    for (_, vid, inner) in local_beside {
        state.record(vid.machine, vid.moment);
        state.versions.insert(*vid, inner.clone());
    }
    let mut min_excluded: BTreeMap<Id, Moment> = BTreeMap::new();
    for (_, vid) in erased_local_beside {
        record_min_excluded(&mut min_excluded, *vid);
    }
    if let Some(vs) = read_seen(snapshot, key) {
        for d in vs.deletes {
            state.record(d.machine, d.moment);
            state.deletes.insert(d);
        }
        for (m, t) in clamp_seen(vs.seen, &min_excluded, &state) {
            state.record(m, t);
        }
    }
    state
}

#[allow(clippy::too_many_arguments)]
fn sanitize_sealed_seen_without_erased(
    target: &RowKey,
    sk: RowKey,
    old_sk: &Row,
    old_target: Option<&Row>,
    local_beside: &[(RowKey, VersionId, Row)],
    erased_here: impl Fn(&RowKey) -> bool,
    batch: &mut Batch,
    carried: &mut Vec<Op>,
    removed: &mut Vec<RowKey>,
) {
    let mut kept = KeyState::default();
    if let Some(old) = old_target {
        let vid = VersionId::of_row(old);
        kept.record(vid.machine, vid.moment);
        kept.versions.insert(vid, old.clone());
    }
    let mut min_excluded: BTreeMap<Id, Moment> = BTreeMap::new();
    let mut has_kept_beside = false;
    for (vb_key, vid, inner) in local_beside {
        if erased_here(vb_key) {
            record_min_excluded(&mut min_excluded, *vid);
        } else {
            has_kept_beside = true;
            kept.record(vid.machine, vid.moment);
            kept.versions.insert(*vid, inner.clone());
        }
    }
    if let Ok(vs) = old_sk.read_in_form::<VersionsSeen>() {
        for d in vs.deletes {
            kept.record(d.machine, d.moment);
            kept.deletes.insert(d);
        }
        for (m, t) in clamp_seen(vs.seen, &min_excluded, &kept) {
            kept.record(m, t);
        }
    }
    let vs = kept.to_versions_seen();
    if (vs.seen.is_empty() && vs.deletes.is_empty())
        || vs.is_implicit_for(old_target, has_kept_beside)
    {
        removed.push(sk);
    } else if old_sk.read_in_form::<VersionsSeen>().ok().as_ref() != Some(&vs) {
        let d = seen_draft(target, old_sk.place, &vs);
        let updated_sk = Row::new(d.kind, d.place, old_sk.stamp, d.body);
        *batch = std::mem::take(batch).expect(sk.clone(), Expected::Version(old_sk.version()));
        carried.push(Op::Put {
            key: sk,
            row: updated_sk,
        });
    }
}

/// Places the resolved lineage and holders companions for `dest_key` into `batch`/`carried`,
/// sealing against `seal_view` and comparing expectations against `snapshot`. Returns `true` if
/// `lineage_key(dest_key)` was written or deleted.
#[allow(clippy::too_many_arguments)]
fn place_both_stand_companions(
    snapshot: &dyn WholeView,
    seal_view: &dyn View,
    local_lin: Option<&Row>,
    fresh_lin: Option<&Row>,
    local_h: Option<&Row>,
    fresh_h: Option<&Row>,
    dest_key: &RowKey,
    batch: &mut Batch,
    carried: &mut Vec<Op>,
) -> bool {
    let mut wrote_lineage = false;
    let dest_lk = lineage_key(dest_key);
    match resolve_version_lineage(seal_view, local_lin, fresh_lin) {
        Some(resolved) => match snapshot.get(&dest_lk) {
            Some(ref old) if old == &resolved => {}
            Some(old) => {
                *batch =
                    std::mem::take(batch).expect(dest_lk.clone(), Expected::Version(old.version()));
                carried.push(Op::Put {
                    key: dest_lk,
                    row: resolved,
                });
                wrote_lineage = true;
            }
            None => {
                *batch = std::mem::take(batch).expect(dest_lk.clone(), Expected::Absent);
                carried.push(Op::Put {
                    key: dest_lk,
                    row: resolved,
                });
                wrote_lineage = true;
            }
        },
        None => {
            if let Some(old) = snapshot.get(&dest_lk) {
                *batch = std::mem::take(batch)
                    .expect(dest_lk.clone(), Expected::Version(old.version()))
                    .delete(dest_lk);
                wrote_lineage = true;
            }
        }
    }
    let dest_hk = holders_key(dest_key);
    match resolve_version_holders(seal_view, local_h, fresh_h) {
        Some(resolved) => match snapshot.get(&dest_hk) {
            Some(ref old) if old == &resolved => {}
            Some(old) => {
                *batch =
                    std::mem::take(batch).expect(dest_hk.clone(), Expected::Version(old.version()));
                carried.push(Op::Put {
                    key: dest_hk,
                    row: resolved,
                });
            }
            None => {
                *batch = std::mem::take(batch).expect(dest_hk.clone(), Expected::Absent);
                carried.push(Op::Put {
                    key: dest_hk,
                    row: resolved,
                });
            }
        },
        None => {
            if let Some(old) = snapshot.get(&dest_hk) {
                *batch = std::mem::take(batch)
                    .expect(dest_hk.clone(), Expected::Version(old.version()))
                    .delete(dest_hk);
            }
        }
    }
    wrote_lineage
}

/// Builds the local `BothStand` state outside `in_part` (unadmitted places or non-travelling
/// kinds), preserving their non-erased versions, non-superseded `old_sk` history, and any outside
/// delete mark while clamping excluded `in_part` or erased versions and deletes out of `seen`.
fn local_outside_both_stand_state(
    old_target: Option<&Row>,
    local_beside: &[(RowKey, VersionId, Row)],
    old_sk: Option<&Row>,
    snapshot_delete_mark: Option<&Row>,
    in_part: impl Fn(&Row) -> bool,
    erased_here: impl Fn(&RowKey) -> bool,
) -> (KeyState, bool) {
    let mut local_outside = KeyState::default();
    let mut min_excluded: BTreeMap<Id, Moment> = BTreeMap::new();
    if let Some(old) = old_target {
        let vid = VersionId::of_row(old);
        if in_part(old) {
            record_min_excluded(&mut min_excluded, vid);
        } else {
            local_outside.record(vid.machine, vid.moment);
            local_outside.versions.insert(vid, old.clone());
        }
    }
    for (vb_key, vid, inner) in local_beside {
        if erased_here(vb_key) || in_part(inner) {
            record_min_excluded(&mut min_excluded, *vid);
        } else {
            local_outside.record(vid.machine, vid.moment);
            local_outside.versions.insert(*vid, inner.clone());
        }
    }
    let outside_delete_mark = snapshot_delete_mark.is_some_and(|dm| !in_part(dm));
    let has_local_outside = !local_outside.versions.is_empty()
        || old_sk.is_some_and(|r| !in_part(r))
        || (old_target.is_none() && outside_delete_mark);
    if !has_local_outside {
        return (local_outside, false);
    }
    if let Some(srow) = old_sk
        && let Ok(vs) = srow.read_in_form::<VersionsSeen>()
    {
        for d in vs.deletes {
            if outside_delete_mark {
                local_outside.record(d.machine, d.moment);
                local_outside.deletes.insert(d);
            } else {
                record_min_excluded(&mut min_excluded, d);
            }
        }
        for (m, t) in clamp_seen(vs.seen, &min_excluded, &local_outside) {
            local_outside.record(m, t);
        }
        if old_target.is_none()
            && outside_delete_mark
            && local_outside.deletes.is_empty()
            && let Some(dm) = snapshot_delete_mark
        {
            let did = VersionId::of_stamp(&dm.stamp);
            local_outside.record(did.machine, did.moment);
            local_outside.deletes.insert(did);
        }
    } else if old_target.is_none()
        && outside_delete_mark
        && let Some(dm) = snapshot_delete_mark
    {
        let did = VersionId::of_stamp(&dm.stamp);
        local_outside.record(did.machine, did.moment);
        local_outside.deletes.insert(did);
    }
    (local_outside, true)
}

#[allow(clippy::too_many_arguments)]
fn collect_other_both_stand_targets(
    snapshot: &dyn WholeView,
    kinds: Option<&Register<KindDecl>>,
    fresh: &BTreeMap<RowKey, Row>,
    handled_both_stand: &BTreeSet<RowKey>,
    fresh_erased: &BTreeSet<RowKey>,
    chain_deleted: &BTreeSet<RowKey>,
    reached: &BTreeSet<RowKey>,
    in_part: impl Fn(&Row) -> bool,
    erased_here: impl Fn(&RowKey) -> bool,
    marked_here: impl Fn(&RowKey, &Row) -> bool,
) -> BTreeSet<RowKey> {
    let is_both_stand_target = |target: &RowKey, hint_row: Option<&Row>| {
        hint_row
            .and_then(|r| {
                snapshot
                    .kind(&r.kind)
                    .or_else(|| kinds.and_then(|ks| ks.get(&r.kind)))
            })
            .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
            || snapshot
                .get(target)
                .and_then(|old| {
                    snapshot
                        .kind(&old.kind)
                        .or_else(|| kinds.and_then(|ks| ks.get(&old.kind)))
                })
                .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
            || snapshot.get(&seen_key(target)).is_some()
            || read_beside(snapshot, target)
                .iter()
                .any(|(vk, _, _)| !erased_here(vk))
    };
    let has_local_outside_for_target = |target: &RowKey| {
        snapshot.get(target).is_some_and(|old| !in_part(&old))
            || snapshot.get(&seen_key(target)).is_some()
            || read_beside(snapshot, target)
                .iter()
                .any(|(vk, _, _)| !erased_here(vk))
            || snapshot.get(&mark_key_of(target)).is_some_and(|r| {
                matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })) && !in_part(&r)
            })
            || snapshot
                .get(&mark_key_in(TABLE_DELETE_MARK, target))
                .is_some_and(|r| !in_part(&r))
    };

    let mut targets: BTreeSet<RowKey> = BTreeSet::new();
    for (fk, fr) in fresh {
        if let Some(target) = row_of_seen_key(fk) {
            if !handled_both_stand.contains(&target) {
                targets.insert(target);
            }
        } else if let Some((target, _)) = parse_version_beside_key(fk) {
            if !handled_both_stand.contains(&target) {
                targets.insert(target);
            }
        } else if fk.table == TABLE_DELETE_MARK
            || (fk.table == TABLE_MARK && matches!(fr.read::<Mark>(), Some(Mark::Deleted { .. })))
        {
            if let Some(target) = crate::unit::marked_by(fk)
                && !handled_both_stand.contains(&target)
                && !erased_here(&target)
                && has_local_outside_for_target(&target)
                && is_both_stand_target(&target, None)
            {
                targets.insert(target);
            }
        } else if !handled_both_stand.contains(fk)
            && !is_mark_table(fk)
            && fk.table != TABLE_ACT
            && !index::INDEX_TABLES.contains(&fk.table)
            && !is_versions_beside_table(&fk.table)
        {
            let has_local_outside_hint = has_local_outside_for_target(fk);
            let has_snapshot_rep_mk = snapshot.get(&mark_key_in(TABLE_DELETE_MARK, fk)).is_some();
            let has_snapshot_mem_mk = snapshot
                .get(&mark_key_of(fk))
                .is_some_and(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })));
            if (erased_here(fk)
                || marked_here(fk, fr)
                || has_local_outside_hint
                || has_snapshot_rep_mk
                || has_snapshot_mem_mk)
                && is_both_stand_target(fk, Some(fr))
            {
                targets.insert(fk.clone());
            }
        }
    }
    for target in fresh_erased {
        if !handled_both_stand.contains(target)
            && (snapshot.get(&seen_key(target)).is_some()
                || !read_beside(snapshot, target).is_empty())
        {
            targets.insert(target.clone());
        }
    }
    for target in chain_deleted {
        if !handled_both_stand.contains(target)
            && !erased_here(target)
            && has_local_outside_for_target(target)
            && is_both_stand_target(target, None)
        {
            targets.insert(target.clone());
        }
    }
    for reached_key in reached {
        if let Some((target, _)) = parse_version_beside_key(reached_key) {
            if !handled_both_stand.contains(&target)
                && !chain_deleted.contains(reached_key)
                && !erased_here(&target)
                && (!erased_here(reached_key)
                    || snapshot
                        .get(&seen_key(&target))
                        .is_some_and(|r| !in_part(&r)))
            {
                targets.insert(target);
            }
        } else if !handled_both_stand.contains(reached_key)
            && !chain_deleted.contains(reached_key)
            && !erased_here(reached_key)
            && is_both_stand_target(reached_key, None)
        {
            targets.insert(reached_key.clone());
        }
    }
    for (key, row) in snapshot.rows_kept() {
        let (key, row) = (&key, &row);
        if key.table == TABLE_VERSIONS_SEEN
            && in_part(row)
            && !fresh.contains_key(key)
            && let Some(target) = row_of_seen_key(key)
            && !handled_both_stand.contains(&target)
            && !erased_here(&target)
            && (snapshot.get(&target).is_some_and(|old| !in_part(&old))
                || read_beside(snapshot, &target)
                    .iter()
                    .any(|(vk, _, inner)| !erased_here(vk) && !in_part(inner))
                || crate::versions_beside::delete_mark_row_here(snapshot, &target)
                    .is_some_and(|(_, dm)| !in_part(&dm)))
        {
            targets.insert(target);
        }
    }
    targets
}

fn replacement_taken(
    snapshot: &dyn WholeView,
    peer: MachineId,
    carriage: &Carriage,
    units: &[Unit],
    unsent: &BTreeSet<RowKey>,
    kinds: Option<&Register<KindDecl>>,
    used: Option<&BTreeMap<RowKey, Vec<BlobHash>>>,
) -> Result<Taken, Refusal> {
    let mut batch = move_copy(
        snapshot,
        peer,
        BehindMove::TakeReplacement,
        BehindState::Behind,
        None,
    )?;
    let (mut fresh, marked) = replacement_rows(units);
    // A row lands only with the large bytes it names, as in `receive`: one whose bytes are not bound
    // to the row at its key here is left to the exchange that follows. The very row held stays as it
    // stands, with its lineage and its archive mark, and that exchange binds what it lacks.
    let mut ends: BTreeMap<RowKey, Vec<Op>> = BTreeMap::new();
    for c in units
        .iter()
        .filter_map(|u| if let Unit::Row(c) = u { Some(c) } else { None })
    {
        let held = snapshot.get(&c.key);
        let here = used.map(|used| BytesHere {
            used: used.get(&c.key).map_or(&[], Vec::as_slice),
            gathered: &[],
        });
        match bind(c, held.as_ref(), true, here.as_ref()) {
            Ok(steps) => drop(ends.insert(c.key.clone(), steps)),
            Err(_) if held.as_ref() == Some(&c.row) => {}
            Err(_) => std::iter::once(&c.key)
                .chain(c.with.iter().map(|(k, _)| k))
                .for_each(|k| drop(fresh.remove(k))),
        }
    }
    // Phase 1 of the mark chain: run every erase mark of the fresh state FIRST so `erased`
    // captures every row an erase reaches before the BothStand pre-pass. `Mark::Deleted` marks
    // run in Phase 2 after the BothStand pre-pass so unsent BothStand rows are migrated cleanly
    // to `version_beside` (or stay alive if already settled over a stale delete) rather than
    // falling through to unsealed `keep_conflict`.
    let mut chain = MarkChain::with_kinds(snapshot, kinds);
    let mut fresh_erased: BTreeSet<RowKey> = BTreeSet::new();
    for (key, row) in fresh.iter().filter(|(k, _)| k.table == TABLE_MARK) {
        if matches!(row.read::<Mark>(), Some(Mark::Erased { .. })) {
            if let Some(marked) = crate::unit::marked_by(key) {
                fresh_erased.insert(marked);
            }
            chain.take(key, row)?;
        }
    }
    let erased = chain.erased.clone();
    let erased_here = |k: &RowKey| {
        erased.contains(k)
            || fresh_erased.contains(k)
            || admit_way_in(snapshot, k, WayIn::RestoreFromBackup).is_err()
    };
    // Replica's delete mark of a row an erase reaches orders nothing: the erase takes the one held here with it
    // (`MarkChain::take`), and the fresh state's does not land.
    let taken: BTreeSet<RowKey> = fresh
        .iter()
        .filter_map(|(k, r)| crate::reach::delete_mark_an_erase_takes(k, &r.body))
        .collect();
    let taken_by_an_erase = |k: &RowKey| {
        taken.contains(k)
            || (k.table == TABLE_DELETE_MARK
                && crate::unit::marked_by(k).is_some_and(|m| erased_here(&m)))
    };
    let owes = |row: &Row, key: &RowKey| owes_index(snapshot.kind(&row.kind), &key.table);
    let in_part = |r: &Row| {
        snapshot
            .kind(&r.kind)
            .or_else(|| kinds.and_then(|ks| ks.get(&r.kind)))
            .is_none_or(|k| k.travels())
            && carriage.carries(&r.place, false)
    };
    let (mut unindexed, mut removed) = (Vec::new(), Vec::new());
    let mut removed_with_holders = Vec::new();
    let mut carried = Vec::new();
    let mut handled_both_stand: BTreeSet<RowKey> = BTreeSet::new();
    let mut both_stand_wrote_lineage: BTreeSet<RowKey> = BTreeSet::new();

    // Pre-pass: merge every BothStand target with an unsent local write atomically with its
    // `replica.versions_seen`, `replica.version_beside`, and delete-mark entries BEFORE visiting
    // remaining rows, so table sort order (e.g. `tasks.*` / `work.*` sorting after
    // `replica.versions_seen`), stale `old_sk` stamps, `Mark::Deleted` / `TABLE_DELETE_MARK` in
    // `fresh`, and superseded `fresh` `version_beside` keys never corrupt the join or route an
    // unsent BothStand write into unsealed `keep_conflict`.
    let both_stand_unsent: Vec<(RowKey, Row)> = snapshot
        .rows_kept()
        .filter_map(|(key, row)| {
            let (key, row) = (&key, &row);
            if !in_part(row)
                || is_mark_table(key)
                || key.table == TABLE_ACT
                || index::INDEX_TABLES.contains(&key.table)
                || is_versions_beside_table(&key.table)
            {
                return None;
            }
            if !unsent.contains(key) || erased_here(key) {
                return None;
            }
            let is_both_stand = snapshot
                .kind(&row.kind)
                .or_else(|| kinds.and_then(|ks| ks.get(&row.kind)))
                .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
                || fresh.contains_key(&seen_key(key))
                || snapshot.get(&seen_key(key)).is_some()
                || read_beside(snapshot, key)
                    .iter()
                    .any(|(vk, _, _)| !erased_here(vk));
            is_both_stand.then(|| (key.clone(), row.clone()))
        })
        .collect();

    struct PreparedBothStand {
        key: RowKey,
        row: Row,
        sk: RowKey,
        mem_mk: RowKey,
        rep_mk: RowKey,
        fresh_live: Option<Row>,
        fresh_live_id: Option<VersionId>,
        fresh_delete_mark: Option<Row>,
        fresh_sk: Option<Row>,
        fresh_beside_keys: Vec<RowKey>,
        fresh_target_lin: Option<Row>,
        fresh_target_holders: Option<Row>,
        fresh_beside_lin: BTreeMap<VersionId, Row>,
        fresh_beside_holders: BTreeMap<VersionId, Row>,
        local_state: KeyState,
        local_live_id: VersionId,
        local_beside: Vec<(RowKey, VersionId, Row)>,
        erased_local_beside: Vec<RowKey>,
        fresh_state: KeyState,
        direct_joined: KeyState,
    }

    let mut prepared_both_stand: Vec<PreparedBothStand> =
        Vec::with_capacity(both_stand_unsent.len());
    let mut directly_lifted_mem_marks: BTreeSet<RowKey> = BTreeSet::new();
    for (key, row) in both_stand_unsent {
        let sk = seen_key(&key);
        let mem_mk = mark_key_of(&key);
        let rep_mk = mark_key_in(TABLE_DELETE_MARK, &key);
        let prefix = crate::versions_beside::version_beside_prefix(&key);
        let fresh_target_kept_out = fresh
            .get(&key)
            .is_some_and(|new| marked.keeps_out(&key, &new.stamp) || erased_here(&key));
        let fresh_live = fresh.get(&key).filter(|_| !fresh_target_kept_out).cloned();
        let fresh_delete_mark = fresh
            .get(&mem_mk)
            .filter(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })))
            .or_else(|| fresh.get(&rep_mk))
            .cloned();
        let fresh_sk = fresh.get(&sk).cloned();
        let fresh_beside_keys: Vec<RowKey> = fresh
            .keys()
            .filter(|fk| {
                fk.table == TABLE_VERSION_BESIDE
                    && fk.key.starts_with(&prefix)
                    && parse_version_beside_key(fk).is_some_and(|(t, _)| t == key)
            })
            .cloned()
            .collect();

        let all_local_beside = read_beside(snapshot, &key);
        let mut local_beside: Vec<(RowKey, VersionId, Row)> =
            Vec::with_capacity(all_local_beside.len());
        let mut erased_local_beside: Vec<(RowKey, VersionId)> = Vec::new();
        for (vb_key, vid, inner) in all_local_beside {
            if erased_here(&vb_key) {
                erased_local_beside.push((vb_key, vid));
            } else {
                local_beside.push((vb_key, vid, inner));
            }
        }
        let local_live_id = VersionId::of_row(&row);
        let local_state = local_state_without_erased_beside(
            snapshot,
            &key,
            &row,
            local_live_id,
            &local_beside,
            &erased_local_beside,
        );
        let erased_local_beside: Vec<RowKey> =
            erased_local_beside.into_iter().map(|(vk, _)| vk).collect();

        let mut fresh_state = KeyState::default();
        let fresh_live_id = fresh_live.as_ref().map(VersionId::of_row);
        let mut any_kept_out = fresh_target_kept_out;
        if let Some(ref new) = fresh_live {
            let nid = VersionId::of_row(new);
            fresh_state.record(nid.machine, nid.moment);
            fresh_state.versions.insert(nid, new.clone());
        }
        let fresh_target_lin = fresh.get(&lineage_key(&key)).cloned();
        let fresh_target_holders = fresh.get(&holders_key(&key)).cloned();
        let mut fresh_beside_lin: BTreeMap<VersionId, Row> = BTreeMap::new();
        let mut fresh_beside_holders: BTreeMap<VersionId, Row> = BTreeMap::new();
        for fk in &fresh_beside_keys {
            if let Some(fr) = fresh.get(fk)
                && let Ok(vb) = fr.read_in_form::<VersionBeside>()
                && vb.key == key
            {
                let fresh_vb_derived_from_erased = fresh
                    .get(&lineage_key(fk))
                    .and_then(|r| r.read::<Lineage>())
                    .is_some_and(|lin| lin.sources.keys().any(&erased_here));
                if marked.keeps_out(&key, &vb.row.stamp)
                    || erased_here(&key)
                    || erased_here(fk)
                    || fresh_vb_derived_from_erased
                {
                    any_kept_out = true;
                } else {
                    let vid = VersionId::of_row(&vb.row);
                    fresh_state.record(vid.machine, vid.moment);
                    fresh_state.versions.insert(vid, vb.row);
                    if let Some(lin) = fresh.get(&lineage_key(fk)) {
                        fresh_beside_lin.insert(vid, lin.clone());
                    }
                    if let Some(h) = fresh.get(&holders_key(fk)) {
                        fresh_beside_holders.insert(vid, h.clone());
                    }
                }
            }
        }
        if let Some(ref srow) = fresh_sk
            && let Ok(vs) = srow.read_in_form::<VersionsSeen>()
        {
            if !any_kept_out {
                for (m, t) in vs.seen {
                    fresh_state.record(m, t);
                }
            }
            for d in vs.deletes {
                fresh_state.record(d.machine, d.moment);
                fresh_state.deletes.insert(d);
            }
        }
        if fresh_live.is_none()
            && fresh_state.deletes.is_empty()
            && let Some(ref mrow) = fresh_delete_mark
        {
            let did = VersionId::of_stamp(&mrow.stamp);
            fresh_state.record(did.machine, did.moment);
            fresh_state.deletes.insert(did);
        }

        let direct_joined = join_states(&local_state, &fresh_state, |p| carriage.carries(p, false));
        if direct_joined.deletes.is_empty()
            && fresh
                .get(&mem_mk)
                .is_some_and(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })))
        {
            directly_lifted_mem_marks.insert(mem_mk.clone());
        }

        prepared_both_stand.push(PreparedBothStand {
            key,
            row,
            sk,
            mem_mk,
            rep_mk,
            fresh_live,
            fresh_live_id,
            fresh_delete_mark,
            fresh_sk,
            fresh_beside_keys,
            fresh_target_lin,
            fresh_target_holders,
            fresh_beside_lin,
            fresh_beside_holders,
            local_state,
            local_live_id,
            local_beside,
            erased_local_beside,
            fresh_state,
            direct_joined,
        });
    }

    let (cascaded_deletes, probed_chain) = if prepared_both_stand.is_empty() {
        (BTreeMap::new(), None)
    } else {
        probe_mem_deletes(
            snapshot,
            kinds,
            &fresh,
            &directly_lifted_mem_marks,
            !erased.is_empty() || !fresh_erased.is_empty(),
        )?
    };
    let unsent_seal_view: &dyn View = probed_chain
        .as_ref()
        .map_or_else(|| chain.pending_view(), |p| p.pending_view());

    for PreparedBothStand {
        key,
        row,
        sk,
        mem_mk,
        rep_mk,
        fresh_live,
        fresh_live_id,
        fresh_delete_mark,
        fresh_sk,
        fresh_beside_keys,
        fresh_target_lin,
        fresh_target_holders,
        fresh_beside_lin,
        fresh_beside_holders,
        local_state,
        local_live_id,
        local_beside,
        erased_local_beside,
        mut fresh_state,
        direct_joined,
    } in prepared_both_stand
    {
        let local_beside_map: BTreeMap<VersionId, RowKey> = local_beside
            .iter()
            .map(|(vk, vid, _)| (*vid, vk.clone()))
            .collect();
        let direct_deletes_empty = direct_joined.deletes.is_empty();
        let cascaded_delete_mark = cascaded_deletes.get(&key).cloned();
        let joined = if let Some(ref mrow) = cascaded_delete_mark {
            let did = VersionId::of_stamp(&mrow.stamp);
            fresh_state.record(did.machine, did.moment);
            fresh_state.deletes.insert(did);
            let mut joined =
                join_states(&local_state, &fresh_state, |p| carriage.carries(p, false));
            // Phase 2's `chain.take` will unconditionally delete `key` and write `Mark::Deleted`
            // at `mark_key_of(&key)`, so `joined.deletes` must stay non-empty even if `local_state`
            // already observed `(did.machine, did.moment)` on `key`.
            if joined.deletes.is_empty() {
                joined.record(did.machine, did.moment);
                joined.deletes.insert(did);
            }
            joined
        } else {
            direct_joined
        };
        let (winner, beside) = winner_and_beside(&joined);

        let target_lk = lineage_key(&key);
        let target_hk = holders_key(&key);
        handled_both_stand.insert(key.clone());
        handled_both_stand.insert(target_lk.clone());
        handled_both_stand.insert(target_hk.clone());
        handled_both_stand.insert(sk.clone());
        fresh.remove(&key);
        fresh.remove(&target_lk);
        fresh.remove(&target_hk);
        fresh.remove(&sk);
        let fresh_non_deleted_mark = fresh
            .get(&mem_mk)
            .is_some_and(|r| !matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })));
        // Remove stale directly-lifted marks from `fresh` unconditionally whenever
        // `direct_joined.deletes.is_empty()`, even if a surviving parent delete later cascaded to
        // `key`, so Phase 2 executes the exact same surviving `Mark::Deleted` set that
        // `probe_cascaded_deletes` probed and lets the parent delete write `mark_key_of(&key)`.
        if direct_deletes_empty {
            handled_both_stand.insert(rep_mk.clone());
            fresh.remove(&rep_mk);
            if directly_lifted_mem_marks.contains(&mem_mk) {
                handled_both_stand.insert(mem_mk.clone());
                fresh.remove(&mem_mk);
            }
        }
        if joined.deletes.is_empty() && winner.is_some() {
            if !fresh_non_deleted_mark
                && let Some(mrow) = snapshot
                    .get(&mem_mk)
                    .filter(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })))
            {
                batch = batch
                    .expect(mem_mk.clone(), Expected::Version(mrow.version()))
                    .delete(mem_mk.clone());
            }
            if let Some(mrow) = snapshot.get(&rep_mk) {
                batch = batch
                    .expect(rep_mk.clone(), Expected::Version(mrow.version()))
                    .delete(rep_mk.clone());
            }
        }

        let mut place_companions =
            |vid: VersionId, dest_key: &RowKey, batch: &mut Batch, carried: &mut Vec<Op>| {
                let local_src: Option<&RowKey> = if local_live_id == vid {
                    Some(&key)
                } else {
                    local_beside_map.get(&vid)
                };
                let local_lin = local_src
                    .and_then(|src| snapshot.get(&lineage_key(src)))
                    .map(|orig| seal_local_lineage_row(unsent_seal_view, &orig));
                let fresh_lin = if fresh_live_id == Some(vid) {
                    fresh_target_lin.as_ref()
                } else {
                    fresh_beside_lin.get(&vid)
                };
                let local_h = local_src.and_then(|src| snapshot.get(&holders_key(src)));
                let fresh_h = if fresh_live_id == Some(vid) {
                    fresh_target_holders.as_ref()
                } else {
                    fresh_beside_holders.get(&vid)
                };
                if place_both_stand_companions(
                    snapshot,
                    unsent_seal_view,
                    local_lin.as_ref(),
                    fresh_lin,
                    local_h.as_ref(),
                    fresh_h,
                    dest_key,
                    batch,
                    carried,
                ) {
                    both_stand_wrote_lineage.insert(dest_key.clone());
                }
            };

        if let Some((win_id, win_row)) = winner {
            if win_row != &row {
                batch = batch.expect(key.clone(), Expected::Version(row.version()));
                carried.push(Op::Put {
                    key: key.clone(),
                    row: win_row.clone(),
                });
                if fresh_live.as_ref() == Some(win_row) {
                    carried.extend(ends.remove(&key).unwrap_or_default());
                }
                unindexed.push(key.clone());
                if owes(win_row, &key) {
                    batch = index_marker(batch, &key);
                }
            }
            place_companions(win_id, &key, &mut batch, &mut carried);
        } else if cascaded_delete_mark.is_none() {
            // When `cascaded_delete_mark` is `Some`, Phase 2's `chain.take` removes `key` along
            // with its lineage, holders, archive mark, and index entries directly.
            removed_with_holders.push(key.clone());
        }

        let mut kept_beside_keys: BTreeSet<RowKey> = BTreeSet::new();
        for (vid, brow) in &beside {
            let (vb_key, vb_outer) = version_beside_row(&key, brow);
            kept_beside_keys.insert(vb_key.clone());
            handled_both_stand.insert(vb_key.clone());
            handled_both_stand.insert(lineage_key(&vb_key));
            handled_both_stand.insert(holders_key(&vb_key));
            match snapshot.get(&vb_key) {
                Some(ref old_vb) if old_vb == &vb_outer => {}
                Some(old_vb) => {
                    batch = batch.expect(vb_key.clone(), Expected::Version(old_vb.version()));
                    carried.push(Op::Put {
                        key: vb_key.clone(),
                        row: vb_outer,
                    });
                }
                None => {
                    batch = batch.expect(vb_key.clone(), Expected::Absent);
                    carried.push(Op::Put {
                        key: vb_key.clone(),
                        row: vb_outer,
                    });
                }
            }
            place_companions(*vid, &vb_key, &mut batch, &mut carried);
        }
        // Remove all fresh version_beside keys (and their companions) for `key` so the generic
        // loops never overwrite or restore them unisolated.
        for fk in &fresh_beside_keys {
            let lk = lineage_key(fk);
            let hk = holders_key(fk);
            handled_both_stand.insert(fk.clone());
            handled_both_stand.insert(lk.clone());
            handled_both_stand.insert(hk.clone());
            fresh.remove(fk);
            fresh.remove(&lk);
            fresh.remove(&hk);
        }
        // Remove superseded local version_beside keys (with their lineage and holders).
        for (old_vb_key, _, _) in &local_beside {
            handled_both_stand.insert(old_vb_key.clone());
            handled_both_stand.insert(lineage_key(old_vb_key));
            handled_both_stand.insert(holders_key(old_vb_key));
            if !kept_beside_keys.contains(old_vb_key) {
                removed_with_holders.push(old_vb_key.clone());
            }
        }
        // Mark Phase 1-erased local version_beside keys as handled without double-deleting them.
        for erased_vb_key in &erased_local_beside {
            let lk = lineage_key(erased_vb_key);
            let hk = holders_key(erased_vb_key);
            handled_both_stand.insert(erased_vb_key.clone());
            handled_both_stand.insert(lk.clone());
            handled_both_stand.insert(hk.clone());
            fresh.remove(erased_vb_key);
            fresh.remove(&lk);
            fresh.remove(&hk);
        }

        let vs = joined.to_versions_seen();
        let old_sk = snapshot.get(&sk);
        if vs.is_implicit_for(winner.map(|(_, r)| r), !beside.is_empty()) {
            if old_sk.is_some() {
                removed.push(sk);
            }
        } else if old_sk
            .as_ref()
            .and_then(|r| r.read_in_form::<VersionsSeen>().ok())
            .as_ref()
            != Some(&vs)
        {
            let seen_place = winner
                .map(|(_, r)| r.place)
                .or_else(|| beside.first().map(|(_, r)| r.place))
                .unwrap_or(row.place);
            let seen_stamp = [
                old_sk.as_ref(),
                fresh_sk.as_ref(),
                winner.map(|(_, r)| r),
                fresh_live.as_ref(),
                fresh_delete_mark.as_ref(),
                cascaded_delete_mark.as_ref(),
                Some(&row),
            ]
            .into_iter()
            .flatten()
            .max_by(|a, b| later(a, b))
            .map(|r| r.stamp)
            .unwrap_or(row.stamp);
            let d = seen_draft(&key, seen_place, &vs);
            let merged_sk = Row::new(d.kind, d.place, seen_stamp, d.body);
            match old_sk {
                Some(old) => {
                    batch = batch.expect(sk.clone(), Expected::Version(old.version()));
                    carried.push(Op::Put {
                        key: sk,
                        row: merged_sk,
                    });
                }
                None => {
                    batch = batch.expect(sk.clone(), Expected::Absent);
                    carried.push(Op::Put {
                        key: sk,
                        row: merged_sk,
                    });
                }
            }
        }
    }

    // The fresh state's remaining marks land as they came (below); Memory's moves for them write
    // marks only for the rows of this machine's own reach that the fresh state does not mark.
    for key in fresh.keys().filter(|k| is_mark_table(k)) {
        chain.given(key);
    }
    // Phase 2 of the mark chain: run remaining non-erase marks that keep a row out (`Mark::Deleted`
    // marks not lifted as stale by the BothStand pre-pass).
    for (key, row) in fresh.iter().filter(|(k, _)| k.table == TABLE_MARK) {
        if row
            .read::<Mark>()
            .is_some_and(|m| m.keeps_out() && !matches!(m, Mark::Erased { .. }))
        {
            chain.take(key, row)?;
        }
    }
    let reached = chain.reached.clone();
    let chain_deleted = chain.deleted.clone();
    let marked_here = |k: &RowKey, row: &Row| {
        marked.keeps_out(k, &row.stamp)
            || chain_deleted.contains(k)
            || erased.contains(k)
            || kept_out_here(snapshot, k, &row.stamp, WayIn::Arrival).is_err()
    };
    let mem_deleted_keeps_out = |k: &RowKey| {
        if snapshot
            .get(&mark_key_of(k))
            .is_some_and(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })) && in_part(&r))
        {
            return true;
        }
        entities_of_part(k)
            .into_iter()
            .map(entity_key)
            .any(|owner| {
                snapshot
                    .get(&mark_key_of(&owner))
                    .is_some_and(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })))
            })
    };
    let both_stand_kept_out = |k: &RowKey, row: &Row| {
        marked.keeps_out(k, &row.stamp)
            || chain_deleted.contains(k)
            || erased_here(k)
            || mem_deleted_keeps_out(k)
            || delete_mark_here(snapshot, k).is_some_and(|m| m.keeps_out(&row.stamp))
    };
    // Symmetric `marked_here` filtering, carriage/travels preservation, and stale-delete cleanup
    // for ALL remaining `BothStand` targets arriving in `fresh` (absent from `snapshot`, already
    // sent, sealed-only, outside `carriage`, or erased).
    let other_both_stand_targets = collect_other_both_stand_targets(
        snapshot,
        kinds,
        &fresh,
        &handled_both_stand,
        &fresh_erased,
        &chain_deleted,
        &reached,
        &in_part,
        &erased_here,
        &marked_here,
    );

    for target in other_both_stand_targets {
        let sk = seen_key(&target);
        let mem_mk = mark_key_of(&target);
        let rep_mk = mark_key_in(TABLE_DELETE_MARK, &target);
        let prefix = crate::versions_beside::version_beside_prefix(&target);
        let fresh_beside_keys: Vec<RowKey> = fresh
            .keys()
            .filter(|fk| {
                fk.table == TABLE_VERSION_BESIDE
                    && fk.key.starts_with(&prefix)
                    && parse_version_beside_key(fk).is_some_and(|(t, _)| t == target)
            })
            .cloned()
            .collect();
        let local_beside = read_beside(snapshot, &target);

        if erased_here(&target) {
            let target_lk = lineage_key(&target);
            let target_hk = holders_key(&target);
            handled_both_stand.insert(target.clone());
            handled_both_stand.insert(target_lk.clone());
            handled_both_stand.insert(target_hk.clone());
            handled_both_stand.insert(sk.clone());
            fresh.remove(&target);
            fresh.remove(&target_lk);
            fresh.remove(&target_hk);
            fresh.remove(&sk);
            for fk in &fresh_beside_keys {
                let lk = lineage_key(fk);
                let hk = holders_key(fk);
                handled_both_stand.insert(fk.clone());
                handled_both_stand.insert(lk.clone());
                handled_both_stand.insert(hk.clone());
                fresh.remove(fk);
                fresh.remove(&lk);
                fresh.remove(&hk);
            }
            for (old_vb_key, _, _) in &local_beside {
                handled_both_stand.insert(old_vb_key.clone());
                handled_both_stand.insert(lineage_key(old_vb_key));
                handled_both_stand.insert(holders_key(old_vb_key));
            }
            if !erased.contains(&target) {
                if snapshot.get(&target).is_some()
                    || snapshot.get(&target_lk).is_some()
                    || snapshot.get(&target_hk).is_some()
                {
                    removed_with_holders.push(target.clone());
                }
                if snapshot.get(&sk).is_some() {
                    removed.push(sk);
                }
                for (old_vb_key, _, _) in &local_beside {
                    if !erased.contains(old_vb_key) {
                        removed_with_holders.push(old_vb_key.clone());
                    }
                }
            }
            continue;
        }

        let old_target = snapshot.get(&target);
        let target_lk = lineage_key(&target);
        let target_hk = holders_key(&target);
        let target_sealed_only = chain.sealed.contains(&target);
        let any_beside_sealed_only = local_beside
            .iter()
            .any(|(vb_key, _, _)| !erased_here(vb_key) && chain.sealed.contains(vb_key));
        let any_beside_erased = local_beside
            .iter()
            .any(|(vb_key, _, _)| erased_here(vb_key));
        let has_sealed_only = target_sealed_only || any_beside_sealed_only;

        let fresh_target = fresh.get(&target).cloned();
        let fresh_sk = fresh.get(&sk).cloned();
        let fresh_delete_mark = fresh
            .get(&mem_mk)
            .filter(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })))
            .or_else(|| fresh.get(&rep_mk))
            .cloned();
        let fresh_mentions_target = fresh_target.is_some()
            || !fresh_beside_keys.is_empty()
            || fresh_sk.is_some()
            || fresh_delete_mark.is_some()
            || chain_deleted.contains(&target);
        if has_sealed_only && !fresh_mentions_target {
            // Sealed-only `BothStand` row (target and/or local_beside) not mentioned in `fresh`:
            // keep `old_target`, non-erased `local_beside` (+ companions), and sanitized `old_sk`
            // intact while preventing `snapshot.rows_kept()` and `fresh` tail loops from touching
            // them or colliding with `chain`'s sealed lineage write.
            handled_both_stand.insert(target.clone());
            handled_both_stand.insert(target_lk.clone());
            handled_both_stand.insert(target_hk.clone());
            handled_both_stand.insert(sk.clone());
            fresh.remove(&target_lk);
            fresh.remove(&target_hk);
            for (old_vb_key, _, _) in &local_beside {
                let lk = lineage_key(old_vb_key);
                let hk = holders_key(old_vb_key);
                handled_both_stand.insert(old_vb_key.clone());
                handled_both_stand.insert(lk.clone());
                handled_both_stand.insert(hk.clone());
                fresh.remove(&lk);
                fresh.remove(&hk);
            }
            if any_beside_erased && let Some(old_sk) = snapshot.get(&sk) {
                sanitize_sealed_seen_without_erased(
                    &target,
                    sk,
                    &old_sk,
                    old_target.as_ref(),
                    &local_beside,
                    &erased_here,
                    &mut batch,
                    &mut carried,
                    &mut removed,
                );
            }
            continue;
        }

        let fresh_target_kept_out = fresh_target
            .as_ref()
            .is_some_and(|r| both_stand_kept_out(&target, r));
        let fresh_live = fresh_target.filter(|_| !fresh_target_kept_out);
        let fresh_live_id = fresh_live.as_ref().map(VersionId::of_row);

        let mut sanitized = KeyState::default();
        let mut any_kept_out = fresh_target_kept_out;
        if let Some(ref new) = fresh_live {
            let nid = VersionId::of_row(new);
            sanitized.record(nid.machine, nid.moment);
            sanitized.versions.insert(nid, new.clone());
        }
        let mut fresh_beside_lin: BTreeMap<VersionId, Row> = BTreeMap::new();
        let mut fresh_beside_holders: BTreeMap<VersionId, Row> = BTreeMap::new();
        for fk in &fresh_beside_keys {
            if let Some(fr) = fresh.get(fk)
                && let Ok(vb) = fr.read_in_form::<VersionBeside>()
                && vb.key == target
            {
                let fresh_vb_derived_from_erased = fresh
                    .get(&lineage_key(fk))
                    .and_then(|r| r.read::<Lineage>())
                    .is_some_and(|lin| lin.sources.keys().any(&erased_here));
                if both_stand_kept_out(&target, &vb.row)
                    || erased_here(fk)
                    || fresh_vb_derived_from_erased
                {
                    any_kept_out = true;
                } else {
                    let vid = VersionId::of_row(&vb.row);
                    sanitized.record(vid.machine, vid.moment);
                    sanitized.versions.insert(vid, vb.row);
                    if let Some(lin) = fresh.get(&lineage_key(fk)) {
                        fresh_beside_lin.insert(vid, lin.clone());
                    }
                    if let Some(h) = fresh.get(&holders_key(fk)) {
                        fresh_beside_holders.insert(vid, h.clone());
                    }
                }
            }
        }

        let old_sk = snapshot.get(&sk);
        let snapshot_mem_mk = snapshot
            .get(&mem_mk)
            .filter(|r| matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })));
        let snapshot_admitted_mem_deleted = snapshot_mem_mk.as_ref().is_some_and(|r| in_part(r));
        let snapshot_rep_mk = snapshot.get(&rep_mk);
        let snapshot_delete_mark = snapshot_mem_mk
            .as_ref()
            .filter(|r| !in_part(r))
            .or_else(|| snapshot_rep_mk.as_ref().filter(|r| !in_part(r)))
            .or(snapshot_mem_mk.as_ref())
            .or(snapshot_rep_mk.as_ref())
            .cloned();

        let (local_outside, has_local_outside) = local_outside_both_stand_state(
            old_target.as_ref(),
            &local_beside,
            old_sk.as_ref(),
            snapshot_delete_mark.as_ref(),
            &in_part,
            &erased_here,
        );

        let has_stale_snapshot_delete = fresh_live.is_some() && snapshot_rep_mk.is_some();
        if !any_kept_out && !has_local_outside && !has_stale_snapshot_delete && !has_sealed_only {
            continue;
        }

        let fresh_target_lin = fresh.get(&target_lk).cloned();
        let fresh_target_holders = fresh.get(&target_hk).cloned();
        let effective_delete_mark = fresh_delete_mark
            .as_ref()
            .or_else(|| chain.deleted_by.get(&target))
            .or(snapshot_delete_mark.as_ref())
            .cloned();

        // Never copy `vs.seen` verbatim when any incoming version was kept out; retain genuine
        // `vs.deletes` and fall back to the active delete mark if no surviving target stands.
        if let Some(ref srow) = fresh_sk
            && let Ok(vs) = srow.read_in_form::<VersionsSeen>()
        {
            if !any_kept_out {
                for (m, t) in vs.seen {
                    sanitized.record(m, t);
                }
            }
            for d in vs.deletes {
                sanitized.record(d.machine, d.moment);
                sanitized.deletes.insert(d);
            }
        }
        if fresh_live.is_none()
            && sanitized.deletes.is_empty()
            && let Some(ref mrow) = effective_delete_mark
        {
            let did = VersionId::of_stamp(&mrow.stamp);
            sanitized.record(did.machine, did.moment);
            sanitized.deletes.insert(did);
        }
        let mut joined = join_states(&local_outside, &sanitized, |_| false);
        if (chain_deleted.contains(&target) || snapshot_admitted_mem_deleted)
            && joined.deletes.is_empty()
        {
            if let Some(mrow) = effective_delete_mark
                .clone()
                .or_else(|| chain.pending_get(&mem_mk))
            {
                let did = VersionId::of_stamp(&mrow.stamp);
                joined.record(did.machine, did.moment);
                joined.deletes.insert(did);
            }
        }
        let (winner, beside) = winner_and_beside(&joined);

        handled_both_stand.insert(target.clone());
        handled_both_stand.insert(target_lk.clone());
        handled_both_stand.insert(target_hk.clone());
        handled_both_stand.insert(sk.clone());
        fresh.remove(&target);
        fresh.remove(&target_lk);
        fresh.remove(&target_hk);
        fresh.remove(&sk);
        for fk in &fresh_beside_keys {
            let lk = lineage_key(fk);
            let hk = holders_key(fk);
            handled_both_stand.insert(fk.clone());
            handled_both_stand.insert(lk.clone());
            handled_both_stand.insert(hk.clone());
            fresh.remove(fk);
            fresh.remove(&lk);
            fresh.remove(&hk);
        }
        let fresh_non_deleted_mark = fresh
            .get(&mem_mk)
            .is_some_and(|r| !matches!(r.read::<Mark>(), Some(Mark::Deleted { .. })));
        if joined.deletes.is_empty() && winner.is_some() {
            handled_both_stand.insert(rep_mk.clone());
            fresh.remove(&rep_mk);
            if !fresh_non_deleted_mark
                && !chain_deleted.contains(&target)
                && !snapshot_admitted_mem_deleted
            {
                handled_both_stand.insert(mem_mk.clone());
                fresh.remove(&mem_mk);
                if let Some(ref mrow) = snapshot_mem_mk {
                    batch = batch
                        .expect(mem_mk.clone(), Expected::Version(mrow.version()))
                        .delete(mem_mk.clone());
                }
            }
            if let Some(ref mrow) = snapshot_rep_mk {
                batch = batch
                    .expect(rep_mk.clone(), Expected::Version(mrow.version()))
                    .delete(rep_mk.clone());
            }
        }

        let chain_seal_view = chain.pending_view();
        let local_live_id = old_target.as_ref().map(VersionId::of_row);
        let local_beside_map: BTreeMap<VersionId, RowKey> = local_beside
            .iter()
            .filter(|(vk, _, _)| !erased_here(vk))
            .map(|(vk, vid, _)| (*vid, vk.clone()))
            .collect();
        let place_companions =
            |vid: VersionId,
             dest_key: &RowKey,
             batch: &mut Batch,
             carried: &mut Vec<Op>,
             wrote_lineage: &mut BTreeSet<RowKey>| {
                let local_src: Option<&RowKey> = if local_live_id == Some(vid) {
                    Some(&target)
                } else {
                    local_beside_map.get(&vid)
                };
                let local_lin = local_src
                    .and_then(|src| snapshot.get(&lineage_key(src)))
                    .map(|orig| seal_local_lineage_row(chain_seal_view, &orig));
                let fresh_lin = if fresh_live_id == Some(vid) {
                    fresh_target_lin.as_ref()
                } else {
                    fresh_beside_lin.get(&vid)
                };
                let local_h = local_src.and_then(|src| snapshot.get(&holders_key(src)));
                let fresh_h = if fresh_live_id == Some(vid) {
                    fresh_target_holders.as_ref()
                } else {
                    fresh_beside_holders.get(&vid)
                };
                if place_both_stand_companions(
                    snapshot,
                    chain_seal_view,
                    local_lin.as_ref(),
                    fresh_lin,
                    local_h.as_ref(),
                    fresh_h,
                    dest_key,
                    batch,
                    carried,
                ) {
                    wrote_lineage.insert(dest_key.clone());
                }
            };

        if let Some((win_id, win_row)) = winner {
            if chain.sealed.contains(&target) && local_live_id != Some(win_id) {
                both_stand_wrote_lineage.insert(target.clone());
            }
            if old_target.as_ref() != Some(win_row) {
                let exp = old_target
                    .as_ref()
                    .map_or(Expected::Absent, |old| Expected::Version(old.version()));
                batch = batch.expect(target.clone(), exp);
                carried.push(Op::Put {
                    key: target.clone(),
                    row: win_row.clone(),
                });
                if fresh_live.as_ref() == Some(win_row) {
                    carried.extend(ends.remove(&target).unwrap_or_default());
                }
                if old_target.is_some() {
                    unindexed.push(target.clone());
                }
                if owes(win_row, &target) {
                    batch = index_marker(batch, &target);
                }
            }
            place_companions(
                win_id,
                &target,
                &mut batch,
                &mut carried,
                &mut both_stand_wrote_lineage,
            );
        } else if !chain_deleted.contains(&target) && !erased.contains(&target) {
            if old_target.is_some()
                || snapshot.get(&target_lk).is_some()
                || snapshot.get(&target_hk).is_some()
            {
                removed_with_holders.push(target.clone());
            } else if chain.sealed.contains(&target) {
                both_stand_wrote_lineage.insert(target.clone());
            }
        }

        let mut kept_beside_keys: BTreeSet<RowKey> = BTreeSet::new();
        for (vid, brow) in &beside {
            let (vb_key, vb_outer) = version_beside_row(&target, brow);
            kept_beside_keys.insert(vb_key.clone());
            handled_both_stand.insert(vb_key.clone());
            handled_both_stand.insert(lineage_key(&vb_key));
            handled_both_stand.insert(holders_key(&vb_key));
            match snapshot.get(&vb_key) {
                Some(ref old_vb) if old_vb == &vb_outer => {}
                Some(old_vb) => {
                    batch = batch.expect(vb_key.clone(), Expected::Version(old_vb.version()));
                    carried.push(Op::Put {
                        key: vb_key.clone(),
                        row: vb_outer,
                    });
                }
                None => {
                    batch = batch.expect(vb_key.clone(), Expected::Absent);
                    carried.push(Op::Put {
                        key: vb_key.clone(),
                        row: vb_outer,
                    });
                }
            }
            place_companions(
                *vid,
                &vb_key,
                &mut batch,
                &mut carried,
                &mut both_stand_wrote_lineage,
            );
        }
        for (old_vb_key, _, _) in &local_beside {
            let lk = lineage_key(old_vb_key);
            let hk = holders_key(old_vb_key);
            handled_both_stand.insert(old_vb_key.clone());
            handled_both_stand.insert(lk.clone());
            handled_both_stand.insert(hk.clone());
            fresh.remove(&lk);
            fresh.remove(&hk);
            if !kept_beside_keys.contains(old_vb_key)
                && !chain_deleted.contains(old_vb_key)
                && !erased.contains(old_vb_key)
            {
                removed_with_holders.push(old_vb_key.clone());
            }
        }

        let vs = joined.to_versions_seen();
        if (vs.seen.is_empty() && vs.deletes.is_empty())
            || vs.is_implicit_for(winner.map(|(_, r)| r), !beside.is_empty())
        {
            if old_sk.is_some() {
                removed.push(sk);
            }
        } else if old_sk
            .as_ref()
            .and_then(|r| r.read_in_form::<VersionsSeen>().ok())
            .as_ref()
            != Some(&vs)
        {
            let seen_place = winner
                .map(|(_, r)| r.place)
                .or_else(|| beside.first().map(|(_, r)| r.place))
                .or_else(|| fresh_sk.as_ref().map(|r| r.place))
                .or_else(|| old_sk.as_ref().map(|r| r.place))
                .or_else(|| old_target.as_ref().map(|r| r.place))
                .or_else(|| effective_delete_mark.as_ref().map(|r| r.place));
            let seen_stamp = [
                old_sk.as_ref(),
                fresh_sk.as_ref(),
                winner.map(|(_, r)| r),
                fresh_live.as_ref(),
                effective_delete_mark.as_ref(),
                old_target.as_ref(),
            ]
            .into_iter()
            .flatten()
            .chain(beside.iter().map(|(_, r)| *r))
            .max_by(|a, b| later(a, b))
            .map(|r| r.stamp);
            if let (Some(place), Some(stamp)) = (seen_place, seen_stamp) {
                let d = seen_draft(&target, place, &vs);
                let merged_sk = Row::new(d.kind, d.place, stamp, d.body);
                match old_sk {
                    Some(old) => {
                        batch = batch.expect(sk.clone(), Expected::Version(old.version()));
                        carried.push(Op::Put {
                            key: sk,
                            row: merged_sk,
                        });
                    }
                    None => {
                        batch = batch.expect(sk.clone(), Expected::Absent);
                        carried.push(Op::Put {
                            key: sk,
                            row: merged_sk,
                        });
                    }
                }
            }
        }
    }

    // The old copy of the part: every row that travels, in the part, that is not a mark.
    for (key, row) in snapshot.rows_kept() {
        let (key, row) = (&key, &row);
        if handled_both_stand.contains(key) {
            continue;
        }
        if !in_part(row)
            || is_mark_table(key)
            || key.table == TABLE_ACT
            || index::INDEX_TABLES.contains(&key.table)
        {
            continue;
        }
        let own_unsent = unsent.contains(key);
        if reached.contains(key) {
            // Taken out above, with its mark; a write of this machine that a delete took out is
            // kept for its writer (RP-14), one an erase took out is not.
            if own_unsent && !erased_here(key) {
                batch = keep_conflict(batch, snapshot, key, row);
            }
            continue;
        }
        // A fresh row that a mark of the fresh state or of this machine keeps out does not replace the
        // row held: the key is treated as one the fresh state lacks.
        match fresh.get(key).filter(|new| !marked_here(key, new)).cloned() {
            Some(ref new) if new == row => {}
            Some(ref new) => {
                if own_unsent && !marked_here(key, row) && later(row, new) == Ordering::Greater {
                    // Provably wins: it stays, and a fresh exchange sends it on.
                    continue;
                }
                if own_unsent && !erased_here(key) {
                    batch = keep_conflict(batch, snapshot, key, row);
                }
                batch = batch.expect(key.clone(), Expected::Version(row.version()));
                carried.push(Op::Put {
                    key: key.clone(),
                    row: new.clone(),
                });
                carried.extend(ends.remove(key).unwrap_or_default());
                unindexed.push(key.clone());
                if owes(new, key) {
                    batch = index_marker(batch, key);
                }
            }
            None => {
                if own_unsent && !marked_here(key, row) {
                    continue;
                }
                if own_unsent && !erased_here(key) {
                    batch = keep_conflict(batch, snapshot, key, row);
                }
                removed.push(key.clone());
            }
        }
    }
    for key in removed_with_holders
        .iter()
        .chain(both_stand_wrote_lineage.iter())
    {
        if chain.sealed.contains(key) {
            chain.cancel_sealed_lineage(key);
        }
    }
    let removals = chain.finish(|r| {
        unindexed.iter().for_each(|k| r.unindex(k));
        removed.iter().for_each(|k| r.remove(k));
        removed_with_holders
            .iter()
            .for_each(|k| r.remove_with_holders(k));
    });
    // The fresh state's marks against the marks held here: the stronger stands (RP-3).
    for (key, new) in fresh.iter().filter(|(k, _)| is_mark_table(k)) {
        if let Some(held) = snapshot.get(key)
            && taken_by_an_erase(key)
        {
            // The fresh state gives this mark itself, so the chain's removal of it is not kept: it goes here.
            batch = batch
                .expect(key.clone(), Expected::Version(held.version()))
                .delete(key.clone());
        } else if let Some(held) = snapshot.get(key)
            && !taken_by_an_erase(key)
            && let Merged::Take(row) = merge_rows(MergeRule::StrongerMark, key, &held, new)?
        {
            batch = batch.expect(key.clone(), Expected::Version(held.version()));
            carried.push(Op::Put {
                key: key.clone(),
                row,
            });
        }
    }
    // What the fresh state has that the old copy lacks; a row a mark here keeps out stays out.
    for (key, row) in &fresh {
        if handled_both_stand.contains(key) {
            continue;
        }
        if snapshot.get(key).is_none()
            && !taken_by_an_erase(key)
            && (is_mark_table(key) || !marked_here(key, row))
        {
            batch = batch.expect(key.clone(), Expected::Absent);
            carried.push(Op::Put {
                key: key.clone(),
                row: row.clone(),
            });
            if owes(row, key) {
                batch = index_marker(batch, key);
            }
        }
    }
    let dropped_any =
        !removed.is_empty() || !removed_with_holders.is_empty() || !unindexed.is_empty();
    let batch = bump_local_eviction_epoch_if(snapshot, dropped_any, batch.and(removals));
    Ok(Taken {
        outcome: Outcome::Applied,
        carried,
        batch,
        then: Vec::new(),
    })
}

const LOCAL_EVICTION_EPOCH_KEY: &[u8] = b"local_eviction_epoch";

fn local_eviction_epoch_key() -> RowKey {
    RowKey::new(
        crate::copies::rows::TABLE_COPY_STATE,
        LOCAL_EVICTION_EPOCH_KEY,
    )
}

/// Monotonic local-only counter incremented atomically by [`eviction`] (RP-7) and
/// [`take_replacement`] whenever this copy drops or replaces previously held local rows without a
/// travelling delete mark. Lives in `TABLE_COPY_STATE` (`stays_on_one_machine`,
/// `OverLive::NotImaged`), so it never replicates or enters holding digests.
///
/// Returns `None` if reading the snapshot faulted (`view.fault().is_some()`) or the stored row is
/// corrupt/undecodable (R2-03), so callers NEVER mistake a read failure for initial epoch `0`.
fn decode_local_eviction_epoch(row: &Row) -> Option<u64> {
    let (epoch, rest) = postcard::take_from_bytes::<u64>(&row.body).ok()?;
    rest.is_empty().then_some(epoch)
}

pub fn local_eviction_epoch(view: &dyn View) -> Option<u64> {
    if view.fault().is_some() {
        return None;
    }
    let row = view.get(&local_eviction_epoch_key());
    if view.fault().is_some() {
        return None;
    }
    match row {
        Some(row) => decode_local_eviction_epoch(&row),
        None => Some(0),
    }
}

/// When `changed` is true, atomically increments [`local_eviction_epoch`] in `batch`.
/// If the snapshot has already faulted or the existing row is undecodable, leaves the row
/// untouched so `local_eviction_epoch` continues returning `None` rather than resetting to `1`.
fn bump_local_eviction_epoch_if(view: &dyn View, changed: bool, batch: Batch) -> Batch {
    if !changed || view.fault().is_some() {
        return batch;
    }
    let key = local_eviction_epoch_key();
    let row = view.get(&key);
    if view.fault().is_some() {
        return batch;
    }
    let (expected, next) = match row {
        Some(row) => {
            let Some(current) = decode_local_eviction_epoch(&row) else {
                return batch;
            };
            (Expected::Version(row.version()), current.saturating_add(1))
        }
        None => (Expected::Absent, 1),
    };
    batch.expect(key.clone(), expected).put(Draft::of(
        key,
        crate::copies::rows::KIND_COPY_STATE,
        crate::copies::rows::copies_place(),
        &next,
    ))
}

/// Drops a local copy of rows (an eviction, a change of level): the rows, their lineage and their
/// index entries go here, under ONE index upkeep, and no mark is written, so nothing of it travels
/// as a delete (RP-7). When at least one row is removed, bumps [`local_eviction_epoch`] so a peer
/// cannot rely on a pre-eviction `Beyond` handover assumption.
pub fn eviction(view: &dyn View, keys: &[RowKey]) -> Batch {
    let mut removal = Removal::new(view);
    let batch = {
        for key in keys.iter().filter(|k| view.get(k).is_some()) {
            removal.remove_including_versions(key);
        }
        removal.finish()
    };
    bump_local_eviction_epoch_if(view, keys.iter().any(|k| view.get(k).is_some()), batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holding::{Carriage, Follows, say_follows};
    use crate::tests::{Copy, NOTE, PAGE, TAG, Vault, id, mid, note_key, page_kind, world};
    use crate::tests_third_pass::{entity_at, memory_kind, write_as};
    use crate::unit::encode;
    use core_memory::shapes::KIND_EDGE;
    use core_memory::{DocumentChange, NewEdge, edit_document, entity_key, put_edge, put_entity};
    use core_rows::memory::{EntityBody, EntityId, Source};
    use std::cell::Cell;

    struct CountingFollowsReads<'a, V: WholeView> {
        inner: &'a V,
        follows_reads: Cell<usize>,
    }

    impl<V: WholeView> View for CountingFollowsReads<'_, V> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            if key.table == crate::TABLE_FOLLOWS {
                self.follows_reads.set(self.follows_reads.get() + 1);
            }
            self.inner.get(key)
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.inner.scan(table, prefix)
        }

        fn seq(&self) -> u64 {
            self.inner.seq()
        }
    }

    impl<V: WholeView> WholeView for CountingFollowsReads<'_, V> {
        fn raw_rows<'a>(&'a self) -> Box<dyn Iterator<Item = (RowKey, Row)> + 'a> {
            self.inner.raw_rows()
        }

        fn rows_kept<'a>(&'a self) -> Box<dyn Iterator<Item = (RowKey, Row)> + 'a> {
            self.inner.rows_kept()
        }

        fn kind(&self, kind: &Name) -> Option<&KindDecl> {
            self.inner.kind(kind)
        }

        fn written_at(&self, key: &RowKey) -> Option<u64> {
            self.inner.written_at(key)
        }
    }

    #[test]
    fn units_at_keys_decodes_follows_once_and_matches_per_key_wants_output() {
        let mut v = Vault::of(&["a", "b"]);
        v.machines.set_home(mid("a"));
        let mut a = Copy::new("a", true, true);

        let (ann, ann_key) = entity_at(&mut a, 10, "Ann", world("w1"));
        let (fay, fay_key) = entity_at(&mut a, 11, "Fay", world("w1"));
        let (cy, cy_key) = entity_at(&mut a, 12, "Cy", world("w1"));
        let (_dan, dan_key) = entity_at(&mut a, 65, "Dan", world("w1"));

        for (at, from, to) in [(13, ann, fay), (14, cy, ann), (15, fay, cy)] {
            let new = NewEdge {
                from,
                to,
                relation: Name::new("knows"),
                weight: 1.0,
                place: world("w1"),
                level: 0,
                written_from: Vec::new(),
            };
            let batch =
                put_edge(&a.view(), &memory_kind(KIND_EDGE), &a.cx(at), new).expect("the edge");
            a.write(at, batch);
        }

        let page = EntityId::of(&[b"page hoist"]);
        let page_key = entity_key(page);
        let batch = put_entity(
            &a.view(),
            &page_kind(),
            &a.cx(16),
            page,
            world("w1"),
            &EntityBody::new(PAGE, "hoist page"),
            &[],
        )
        .expect("the page");
        a.write(16, batch);
        let change = DocumentChange {
            offset: 0,
            remove: 0,
            insert: "page words".into(),
            source: Source::UserStated,
            written_from: vec![],
        };
        let batch = edit_document(&a.view(), &page_kind(), &a.cx(17), page, change).expect("edit");
        a.write(17, batch);

        let mut keys: Vec<RowKey> =
            vec![ann_key.clone(), fay_key, cy_key, dan_key, page_key.clone()];
        for (k, _) in a.view().rows_kept() {
            if k.table == TABLE_EDGE || k.table == TABLE_DOCUMENT {
                keys.push(k);
            }
        }

        for i in 0..24u64 {
            let k = note_key(&format!("n{i}"));
            let place = if (12..18).contains(&i) {
                world("w2")
            } else {
                world("w1")
            };
            let at = if i >= 18 { 60 + i } else { 20 + i };
            a.write(
                at,
                Batch::new().put(Draft::of(k.clone(), NOTE, place, &format!("note {i}"))),
            );
            keys.push(k);
        }
        for i in 0..2u64 {
            let k = RowKey::new(TAG, format!("t{i}").into_bytes());
            a.write(
                45 + i,
                Batch::new().put(Draft::of(k.clone(), TAG, world("w1"), &format!("tag {i}"))),
            );
            keys.push(k);
        }
        keys.push(note_key("absent-1"));
        keys.push(note_key("absent-2"));
        assert!(keys.len() >= 20, "slice must have at least 20 keys");

        let follows = Follows {
            machine: mid("b"),
            worlds: BTreeSet::from([id("w2")]),
            places: BTreeSet::new(),
            since: Some(Moment(55)),
            opened: BTreeSet::from([
                ann_key.clone(),
                page_key.clone(),
                note_key("n0"),
                note_key("n1"),
                note_key("n2"),
                note_key("n3"),
            ]),
            at: Moment(85),
        };
        let batch =
            say_follows(&a.view(), mid("b"), &Carriage::whole_vault(), &follows).expect("follows");
        write_as(&mut a, mid("b"), 85, batch);

        let predicted: BTreeSet<RowKey> = (4..10).map(|i| note_key(&format!("n{i}"))).collect();
        let snapshot = a.view();
        let spy = CountingFollowsReads {
            inner: &snapshot,
            follows_reads: Cell::new(0),
        };

        for level in [
            Level::Shallow,
            Level::FollowWorlds,
            Level::RecentMonths,
            Level::Predicted,
            Level::FullCopy,
        ] {
            let peer = PeerWants {
                level,
                predicted: predicted.clone(),
                ..v.full(mid("b"))
            };

            spy.follows_reads.set(0);
            let got = units_at_keys(&spy, &v.machines, &peer, None, &keys);
            let reads = spy.follows_reads.get();
            assert!(
                reads <= 1,
                "Follows must be read at most once across {} keys at {:?}, got {reads}",
                keys.len(),
                level
            );

            let expected: Vec<Unit> = keys
                .iter()
                .filter_map(|key| {
                    let row = snapshot.get(key)?;
                    let want = wants_of_one_row(&snapshot, &peer, key);
                    unit_for_peer(&snapshot, &peer, &want, None, key, &row)
                })
                .collect();
            let got_bytes: Vec<Vec<u8>> = got.iter().map(encode).collect();
            let expected_bytes: Vec<Vec<u8>> = expected.iter().map(encode).collect();
            assert_eq!(
                got_bytes, expected_bytes,
                "units_at_keys bytes must match per-key wants_of_one_row at {:?}",
                level
            );

            if level == Level::Predicted {
                let sent_keys: BTreeSet<RowKey> = got
                    .iter()
                    .filter_map(|u| match u {
                        Unit::Row(c) => Some(c.key.clone()),
                        _ => None,
                    })
                    .collect();
                assert!(sent_keys.contains(&ann_key), "opened entity is sent");
                assert!(sent_keys.contains(&note_key("n0")), "opened note is sent");
                assert!(
                    sent_keys.contains(&note_key("n5")),
                    "predicted note is sent"
                );
                assert!(
                    !sent_keys.contains(&note_key("n10")),
                    "unopened unpredicted note is not sent"
                );
            }
        }

        // Empty slice performs zero Follows reads.
        let shallow = PeerWants {
            level: Level::Shallow,
            predicted,
            ..v.full(mid("b"))
        };
        spy.follows_reads.set(0);
        assert!(units_at_keys(&spy, &v.machines, &shallow, None, &[]).is_empty());
        assert_eq!(spy.follows_reads.get(), 0);

        // fresh_state_for_counted matches fresh_state_for and counts rows_kept in one pass.
        let full = v.full(mid("b"));
        let (counted_units, looked) =
            fresh_state_for_counted(&snapshot, mid("a"), &v.machines, &full, None)
                .expect("home sends fresh state");
        let plain_units =
            fresh_state_for(&snapshot, mid("a"), &v.machines, &full, None).expect("fresh state");
        assert_eq!(
            counted_units.iter().map(encode).collect::<Vec<_>>(),
            plain_units.iter().map(encode).collect::<Vec<_>>()
        );
        assert_eq!(looked, snapshot.rows_kept().count());
        assert_eq!(
            fresh_state_for_counted(&snapshot, mid("b"), &v.machines, &full, None)
                .unwrap_err()
                .word,
            words::NOT_HOME
        );
    }
    #[test]
    fn r2_03_local_eviction_epoch_returns_none_on_fault_or_corrupt_row() {
        use core_base::register::Refusal;
        use core_rows::store::{Row, RowKey, View};

        struct FaultingView;
        impl View for FaultingView {
            fn get(&self, _key: &RowKey) -> Option<Row> {
                None
            }
            fn scan(
                &self,
                _table: &core_base::register::Name,
                _prefix: &[u8],
            ) -> Vec<(Vec<u8>, Row)> {
                Vec::new()
            }
            fn seq(&self) -> u64 {
                1
            }
            fn fault(&self) -> Option<Refusal> {
                Some(Refusal::new(
                    core_store::words::DAMAGED,
                    "simulated unreadable page",
                ))
            }
        }
        assert_eq!(local_eviction_epoch(&FaultingView), None);

        // Corrupt/non-u64 payload in local_eviction_epoch must return None (never Some(0)),
        // and bump_local_eviction_epoch_if must NOT overwrite it with 1.
        let mut copy = Copy::new("corrupt", false, false);
        let key = local_eviction_epoch_key();
        let bad = Batch::new().put(Draft::of(
            key.clone(),
            crate::copies::rows::KIND_COPY_STATE,
            crate::copies::rows::copies_place(),
            &"not-a-valid-u64-epoch-payload".to_string(),
        ));
        copy.write(1, bad);
        let snap = copy.view();
        assert_eq!(local_eviction_epoch(&snap), None);
        let noop = bump_local_eviction_epoch_if(&snap, true, Batch::new());
        assert!(
            noop.is_empty(),
            "must not overwrite corrupt epoch row with 1"
        );
    }
}
