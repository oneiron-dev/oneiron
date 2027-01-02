//! A hand-over can span many turns. Pin one snapshot, not a list of every key in it.
//! Only the authority log needs a global sort. Never continue an obsolete admission.

use super::super::SETTING_TABLES;
use super::{Pass, changes_after, in_sending_order, mark_with_kinds, peer_wants, unit_is_owed};
use crate::Gate;
use crate::folded::Folded;
use crate::kinds::model_numbers;
use crate::types::Times;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_pack::TABLE_CATALOGUE;
use core_replica::behind::{self, PeerWants, RowJudge, StoredBehind};
use core_replica::{Follows, Unit, follows_of};
use core_rows::store::{Row, RowKey, View, WholeView};
use core_store::{Snapshot, Store};
use core_vault::log::TABLE_ACT;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::vec::IntoIter;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Phase {
    Acts(usize),     // offset in ancestry order, not key order
    Settings(usize), // catalogue first, then SETTING_TABLES
    Ordinary,
    Numbers(usize),
    Done,
}

/// A local checkpoint. Persist only after the peer has accepted the entire lot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingCursor {
    phase: Phase,
    after: Option<RowKey>,
    cut_seq: u64,
    mark: Id,
    source: MachineId,
    rooted: bool,
    admitted: bool,
    left_out: usize,
}

/// The immutable inputs a worker needs for a lot. Created only after the Gate's hand-over
/// barrier; renew it when the store publishes a new snapshot or authority time changes.
pub struct OutgoingView {
    store: Store,
    now: Snapshot,
    epoch: u64,
    folded: Arc<Folded>,
    source: MachineId,
    authority: core_rows::scope::Moment,
    admission: (Id, bool),
}

/// Receiver-side state token proving no local RP-7 eviction or Gate reopen/wipe occurred since the
/// peer acknowledged `base`. A `Beyond` pass is valid ONLY while the receiver still reports this exact mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetentionMark {
    /// Per-open random `Gate::boot` id (changes on every restart / reopen / wipe).
    pub boot: Id,
    /// Persistent local RP-7 eviction counter (`core_replica::local_eviction_epoch`).
    pub evictions: u64,
}

/// What the units of one hand-over were judged by: the peer's wants then, and its own word of what it follows. The
/// sender keeps it beside the commit the peer applied, in memory only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JudgedBy {
    peer: PeerWants,
    said: Option<Follows>,
}

/// Sender's knowledge of a previously acknowledged handover AND the receiver's [`RetentionMark`]
/// reported when it applied that handover. Both are required before `outgoing_beyond` skips held rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldByPeer {
    pub judged_by: Arc<JudgedBy>,
    pub retained: RetentionMark,
}

/// A pass over the whole vault for a peer whose wants alone moved since the hand-over it applied. The peer holds what
/// the judgement of then gives it ONLY while its [`RetentionMark`] still equals `required`, so of a row nothing
/// touched since (and carrying no blob bindings), only a unit that differs from that is owed.
struct Beyond {
    held: Arc<JudgedBy>,
    required: RetentionMark,
    /// The keys a pass over the changes alone would look at: rows that changed since, and the rows that carry them.
    /// Each is judged as in any other pass.
    changed: BTreeSet<RowKey>,
}

/// A single cut of `Gate::units_owed`. Rows written later belong to the next pass.
pub struct Outgoing {
    snapshot: Snapshot,
    source: MachineId,
    peer: PeerWants,
    judged_by: Arc<JudgedBy>,
    beyond: Option<Beyond>,
    mark: Id,
    pass: Pass,
    acts: IntoIter<Unit>,
    // Only a feed pass has a list of keys. Full passes seek directly to their next row.
    changes: IntoIter<RowKey>,
    phase: Phase,
    after: Option<RowKey>,
    cut_seq: u64,
    left_out: usize,
    checked: u64,
    rooted: bool,
    admitted: bool,
    abandoned: bool,
}

fn special_table(table: &Name) -> bool {
    *table == TABLE_ACT
        || *table == TABLE_CATALOGUE
        || SETTING_TABLES.contains(table)
        || model_numbers::tables().contains(table)
}

fn admission(gate: &Gate, snapshot: &Snapshot, peer: &PeerWants) -> (Id, bool) {
    let machines = &gate.folded.machine;
    let mark = mark_with_kinds(snapshot, core_replica::wants_mark(snapshot, machines, peer));
    let fresh = behind::peer_copy(snapshot, peer.machine).state == StoredBehind::BehindErase;
    let allowed = gate.copy.joined
        && behind::sends_to(snapshot, machines, peer)
        && (!fresh || behind::may_send_fresh(snapshot, MachineId(gate.machine), machines).is_ok());
    (mark, allowed)
}

enum KeyProbe {
    Owed,
    NotOwedKeep,
    NotSent,
}

impl Gate {
    // Only the first admitted unit is needed as evidence. Use the ordinary
    // per-key judgement, including the Gate's final filters, without encoding.
    fn owes_key(&self, snapshot: &Snapshot, judge: &RowJudge<'_>, key: &RowKey) -> KeyProbe {
        match judge.unit_at_key(snapshot, key) {
            None => KeyProbe::NotSent,
            Some(unit) => {
                if unit_is_owed(self, snapshot, unit) {
                    KeyProbe::Owed
                } else {
                    KeyProbe::NotOwedKeep
                }
            }
        }
    }

    fn owes_row(&self, snapshot: &Snapshot, judge: &RowJudge<'_>, key: &RowKey, row: &Row) -> bool {
        judge
            .unit_for_row(snapshot, key, row)
            .is_some_and(|u| unit_is_owed(self, snapshot, u))
    }

    /// Probes `keys` for the first owed unit while dropping leading keys already proved to emit
    /// no unit, so later slices do not re-fetch and re-judge them.
    fn probe_keys(
        &self,
        snapshot: &Snapshot,
        judge: &RowJudge<'_>,
        keys: &mut Vec<RowKey>,
    ) -> bool {
        let mut write = 0;
        for read in 0..keys.len() {
            match self.owes_key(snapshot, judge, &keys[read]) {
                KeyProbe::Owed => {
                    if write != read {
                        keys.swap(write, read);
                    }
                    write += 1;
                    let tail_start = read + 1;
                    if write < tail_start {
                        keys.drain(write..tail_start);
                    }
                    return true;
                }
                KeyProbe::NotOwedKeep => {
                    if write != read {
                        keys.swap(write, read);
                    }
                    write += 1;
                }
                KeyProbe::NotSent => {}
            }
            if snapshot.fault().is_some() {
                return false;
            }
        }
        keys.truncate(write);
        false
    }

    fn owes_full_pass(&self, snapshot: &Snapshot, judge: &RowJudge<'_>) -> bool {
        // A rooted vault has a travelling act. Seek just one even if most
        // rows before the log are local. Otherwise stop at the first unit.
        let first = snapshot.scan_range(&TABLE_ACT, &[], None, 1);
        if first.iter().any(|(key, row)| {
            self.owes_row(snapshot, judge, &RowKey::new(TABLE_ACT, key.clone()), row)
        }) {
            return true;
        }
        let checked_act = first.first().map(|(key, _)| key.as_slice());
        snapshot.rows_kept().any(|(key, row)| {
            (key.table != TABLE_ACT || Some(key.key.as_slice()) != checked_act)
                && self.owes_row(snapshot, judge, &key, &row)
        })
    }

    /// True when the next pass for `machine` is over the changes since `base` alone and the
    /// feed names at most `most` of them. It reads none of them, so a host may ask at each
    /// turn whether a pass is short enough to make before a line at its door.
    pub fn owes_at_most(
        &self,
        machine: MachineId,
        times: Times,
        base: Option<(u64, Id)>,
        most: usize,
    ) -> bool {
        let snapshot = self.store.snapshot();
        let peer = peer_wants(self, &snapshot, machine, times);
        let (mark, _) = admission(self, &snapshot, &peer);
        let Ok(after) = changes_after(self, &snapshot, machine, mark, base, None) else {
            return false;
        };
        if snapshot.fault().is_some() {
            return false;
        }
        let unread = self.store.unread_so_far();
        let more = self.store.feed_names_more(after, most);
        !more && self.store.unread_since(unread).is_none()
    }

    /// Plan the same pass as `units_owed`, without making all its units at once.
    pub fn outgoing(
        &self,
        machine: MachineId,
        times: Times,
        base: Option<(u64, Id)>,
        owes: Option<&'static str>,
    ) -> Result<Outgoing, Refusal> {
        self.outgoing_with_start(machine, times, base, owes, None::<fn(u64)>)
    }

    /// What `machine` was handed beyond doubt when it applied `base` by the wants `held`, though its wants moved since:
    /// `None` unless they are all that moved. The mark of a hand-over is made again on this snapshot with the wants of
    /// then: when it is the mark of `base`, a pass over the changes alone would be right for a peer that still had those
    /// wants ([`changes_after`] says so on the same terms as ever). A Grant that carries otherwise, or a lower level, is
    /// judged afresh.
    /// Current receiver retention state (`boot` id + RP-7 local eviction epoch). A `Beyond` handover
    /// skipped rows under the assumption that the receiver still reports the exact [`RetentionMark`]
    /// it acknowledged at `base`.
    /// Current receiver retention state (`boot` id + RP-7/replacement local eviction epoch).
    /// Returns `None` if reading the epoch faulted or the stored value is undecodable (R2-03).
    pub fn retention_mark(&self) -> Option<RetentionMark> {
        let evictions = core_replica::local_eviction_epoch(&self.store.snapshot())?;
        Some(RetentionMark {
            boot: self.boot,
            evictions,
        })
    }

    /// True when this Gate cleanly reads its retention state and has neither restarted, locally
    /// evicted any row under RP-7, nor dropped rows via replacement since reporting `expected`.
    pub fn retains(&self, expected: RetentionMark) -> bool {
        self.retention_mark() == Some(expected)
    }

    fn beyond(
        &self,
        snapshot: &Snapshot,
        peer: &PeerWants,
        base: Option<(u64, Id)>,
        owes: Option<&'static str>,
        held: Option<&HeldByPeer>,
    ) -> Option<Beyond> {
        let held_peer = held?;
        let held = &held_peer.judged_by;
        if held.peer.machine != peer.machine || held.peer.carriage != peer.carriage {
            return None;
        }
        // A machine told to keep less may let go of what it holds: it is owed the whole vault, as ever.
        if peer.level < held.peer.level {
            return None;
        }
        let (was, said) = (&held.peer, held.said.as_ref());
        let machines = &self.folded.machine;
        let mark = mark_with_kinds(
            snapshot,
            behind::wants_mark_as(snapshot, machines, was, said),
        );
        let after = changes_after(self, snapshot, peer.machine, mark, base, owes).ok()?;
        let changed = self.store.feed_since(after).into_iter().map(|e| e.key);
        let (keys, _) = behind::keys_for_rows_as(
            snapshot,
            machines,
            was,
            said,
            Some(&TABLE_CATALOGUE),
            &changed.collect(),
        );
        Some(Beyond {
            held: held.clone(),
            required: held_peer.retained,
            changed: keys.into_iter().collect(),
        })
    }

    /// Like `outgoing`, notifying the caller of a nonempty cut before sorting or encoding.
    pub fn outgoing_with_start(
        &self,
        machine: MachineId,
        times: Times,
        base: Option<(u64, Id)>,
        owes: Option<&'static str>,
        start: Option<impl FnOnce(u64)>,
    ) -> Result<Outgoing, Refusal> {
        self.outgoing_beyond(machine, times, base, owes, None, start)
    }

    /// Like `outgoing_with_start`. `held` pairs what the units of the hand-over at `base` were judged
    /// by ([`Outgoing::judged_by`]) with the receiver's [`RetentionMark`] at `base`: when only the
    /// peer's wants moved since, the pass over the whole vault leaves out non-blob units the peer
    /// holds from then, conditioned on [`Outgoing::beyond_requires`] still matching the receiver.
    pub fn outgoing_beyond(
        &self,
        machine: MachineId,
        times: Times,
        base: Option<(u64, Id)>,
        owes: Option<&'static str>,
        held: Option<&HeldByPeer>,
        start: Option<impl FnOnce(u64)>,
    ) -> Result<Outgoing, Refusal> {
        self.hands_out()?;
        let snapshot = self.store.snapshot();
        let peer = peer_wants(self, &snapshot, machine, times);
        let (mark, admitted) = admission(self, &snapshot, &peer);
        let plan = changes_after(self, &snapshot, machine, mark, base, owes);
        if let Some(refusal) = snapshot.fault() {
            return Err(refusal);
        }
        let unread = self.store.unread_so_far();
        let mut changes = Vec::new();
        let mut phase = Phase::Done;
        let mut beyond = None;
        let pass = match plan {
            Ok(after) => {
                let changed = self
                    .store
                    .feed_since(after)
                    .into_iter()
                    .map(|e| e.key)
                    .collect();
                let (keys, looked) = behind::keys_for_rows(
                    &snapshot,
                    &self.folded.machine,
                    &peer,
                    Some(&TABLE_CATALOGUE),
                    &changed,
                );
                changes = keys;
                Pass::Changes { after, looked }
            }
            Err(why) => {
                if admitted {
                    phase = Phase::Acts(0);
                    beyond = self.beyond(&snapshot, &peer, base, owes, held);
                }
                Pass::Full { why, looked: 0 }
            }
        };
        let judge = RowJudge::new(
            &snapshot,
            &self.folded.machine,
            &peer,
            Some(const { &TABLE_CATALOGUE }),
        );
        let owes_any = admitted
            && start.is_some()
            && match pass {
                Pass::Full { .. } => self.owes_full_pass(&snapshot, &judge),
                Pass::Changes { .. } => self.probe_keys(&snapshot, &judge, &mut changes),
            };
        if let Some(r) = snapshot.fault().or_else(|| self.store.unread_since(unread)) {
            return Err(r);
        }
        if owes_any && let Some(start) = start {
            start(snapshot.seq());
        }

        // Feed keys already include the carriers of changed rows. Preserve key order within
        // each group and sort just the affected acts by ancestry.
        let mut acts = Vec::new();
        changes.retain(|key| {
            if key.table != TABLE_ACT {
                return true;
            }
            acts.extend(judge.unit_at_key(&snapshot, key));
            false
        });
        changes.sort_by_key(|k| {
            if k.table == TABLE_CATALOGUE {
                0
            } else if SETTING_TABLES.contains(&k.table) {
                1
            } else if model_numbers::tables().contains(&k.table) {
                3
            } else {
                2
            }
        });
        if let Some(r) = snapshot.fault() {
            return Err(r);
        }
        let said = follows_of(&snapshot, machine);
        if let Some(r) = snapshot.fault() {
            return Err(r);
        }
        Ok(Outgoing {
            judged_by: Arc::new(JudgedBy {
                peer: peer.clone(),
                said,
            }),
            beyond,
            checked: snapshot.seq(),
            cut_seq: snapshot.seq(),
            snapshot,
            source: MachineId(self.machine),
            peer,
            mark,
            pass,
            acts: in_sending_order(acts).into_iter(),
            changes: changes.into_iter(),
            phase,
            after: None,
            left_out: 0,
            rooted: self.folded.rooted,
            admitted,
            abandoned: false,
        })
    }

    /// Resume an accepted prefix only for the same source and admission. A newer snapshot
    /// cannot recreate overwritten rows; those writes belong to the feed after `cut_seq`.
    pub fn outgoing_from_cursor(
        &self,
        machine: MachineId,
        times: Times,
        cursor: OutgoingCursor,
    ) -> Result<Outgoing, Refusal> {
        let mut cut = self.outgoing(machine, times, None, None)?;
        if cut.source == cursor.source
            && cut.rooted == cursor.rooted
            && (cut.mark, cut.admitted) == (cursor.mark, cursor.admitted)
            && cut.admitted
            && cut.cut_seq >= cursor.cut_seq
            && !matches!(cursor.phase, Phase::Settings(i) if i > SETTING_TABLES.len())
            && !matches!(cursor.phase, Phase::Numbers(i) if i >= model_numbers::tables().len())
        {
            cut.phase = cursor.phase;
            cut.after = cursor.after;
            cut.cut_seq = cursor.cut_seq;
            cut.left_out = cursor.left_out;
        }
        Ok(cut)
    }

    /// Capture the current authority and read side for an off-loop hand-over to `machine`.
    pub fn outgoing_view(&self, machine: MachineId, times: Times) -> Result<OutgoingView, Refusal> {
        self.hands_out()?;
        let (epoch, now) = self.store.snapshot_with_epoch();
        let peer = peer_wants(self, &now, machine, times);
        let admission = admission(self, &now, &peer);
        if let Some(r) = now.fault() {
            return Err(r);
        }
        Ok(OutgoingView {
            store: self.store.clone(),
            now,
            epoch,
            folded: self.folded.clone(),
            source: MachineId(self.machine),
            authority: times.authority,
            admission,
        })
    }

    /// Enforces the mandatory `CL-4=A` publish/push/release flush barrier (flushing queued writes
    /// and completing off-path `SLH-DSA-SHA2-256s` archival signing) before opening an [`Outgoing`]
    /// hand-over cut to `machine`.
    pub fn outgoing_after_barrier(
        &mut self,
        machine: MachineId,
        times: Times,
        base: Option<(u64, Id)>,
        owes: Option<&'static str>,
    ) -> Result<Outgoing, Refusal> {
        self.publish_push_release_barrier(times)?;
        self.outgoing(machine, times, base, owes)
    }
}

struct Lot<'a> {
    snapshot: &'a Snapshot,
    view: &'a OutgoingView,
    judge: RowJudge<'a>,
    /// The judgement of what the peer holds, and the keys it does not speak for ([`Beyond`]).
    holds: Option<(RowJudge<'a>, &'a BTreeSet<RowKey>)>,
    cut_seq: u64,
    remaining: usize,
    bytes: usize,
    units: Vec<Vec<u8>>,
    missed: usize,
}

impl Lot<'_> {
    fn full(&self) -> bool {
        self.remaining == 0 || (self.bytes == 0 && !self.units.is_empty())
    }

    // False leaves the candidate at the head of the next lot, including in a checkpoint.
    fn push(&mut self, unit: &Unit) -> bool {
        let bytes = core_replica::encode(unit);
        if bytes.len() > self.bytes && !self.units.is_empty() {
            return false;
        }
        self.bytes = self.bytes.saturating_sub(bytes.len());
        self.units.push(bytes);
        true
    }

    fn in_cut(&self, key: &RowKey) -> bool {
        self.snapshot.seq() == self.cut_seq
            || self
                .snapshot
                .written_at(key)
                .is_none_or(|seq| seq <= self.cut_seq)
    }

    /// True when the peer holds `unit` of an earlier hand-over: nothing it is made of was written since, and the wants
    /// of then gave the peer the same unit. Three things always leave again: what was projected from the row (a thin
    /// index names readers of other rows, which the changes do not lead back to it); a short number, which a peer
    /// passes over without a refusal until it holds what proves it; and a catalogue row, which leaves as the last one
    /// an Owner's act proved until the act for the newer one is here (`send::proved_catalogue_unit`).
    fn is_held(&self, key: &RowKey, row: &Row, unit: &Unit) -> bool {
        self.holds.as_ref().is_some_and(|(judge, changed)| {
            let itself = match unit {
                Unit::Catalogue(_) => false,
                Unit::Row(c) => c.key == *key,
                _ => true,
            };
            itself
                && key.table != core_replica::TABLE_THIN_INDEX
                && !model_numbers::tables().contains(&key.table)
                && !changed.contains(key)
                && !unit_has_blobs(self.snapshot, unit)
                && judge.unit_for_row(self.snapshot, key, row).as_ref() == Some(unit)
        })
    }

    fn row(&mut self, key: &RowKey, row: &Row) -> bool {
        if !self.in_cut(key) {
            return true;
        }
        let Some(unit) = self.judge.unit_for_row(self.snapshot, key, row) else {
            return true;
        };
        if self.is_held(key, row, &unit) {
            return true;
        }
        // Recheck the source key, not a projected key. This also covers a thin index,
        // delete-mark companions and a row purged or redacted since the pinned snapshot.
        if self.view.now.seq() != self.snapshot.seq()
            && self.judge.unit_at_key(&self.view.now, key).as_ref() != Some(&unit)
        {
            return true;
        }
        super::prepare(
            &self.view.store,
            &self.view.folded,
            self.snapshot,
            unit,
            None,
            &mut self.missed,
        )
        .is_none_or(|unit| self.push(&unit))
    }

    fn send_acts(&mut self, acts: &mut IntoIter<Unit>) -> bool {
        while let Some(unit) = acts.as_slice().first() {
            if self.full() || !self.push(unit) {
                return false;
            }
            acts.next();
            self.remaining -= 1;
        }
        true
    }

    fn changes(&mut self, acts: &mut IntoIter<Unit>, changes: &mut IntoIter<RowKey>) {
        if !self.send_acts(acts) {
            return;
        }
        while !self.full()
            && let Some(key) = changes.as_slice().first()
        {
            if let Some(row) = self.snapshot.get(key)
                && !self.row(key, &row)
            {
                break;
            }
            changes.next();
            self.remaining -= 1;
        }
    }

    fn acts(&self, sent: usize) -> IntoIter<Unit> {
        let acts = self
            .snapshot
            .scan(&TABLE_ACT, &[])
            .into_iter()
            .filter_map(|(key, row)| {
                let key = RowKey::new(TABLE_ACT, key);
                if !self.in_cut(&key) {
                    return None;
                }
                self.judge
                    .unit_for_row(self.snapshot, &key, &row)
                    .filter(|unit| !self.is_held(&key, &row, unit))
            })
            .collect();
        let mut ordered = in_sending_order(acts).into_iter();
        ordered.by_ref().take(sent).for_each(drop);
        ordered
    }

    // Walk one named table. The smallest key strictly greater than k is k followed by zero.
    fn table(&mut self, table: &Name, after: &mut Option<RowKey>) -> bool {
        let mut from = after.as_ref().map_or_else(Vec::new, |k| {
            let mut from = k.key.clone();
            from.push(0);
            from
        });
        while !self.full() {
            let Some((key, row)) = self.snapshot.scan_range(table, &from, None, 1).pop() else {
                *after = None;
                return true;
            };
            let key = RowKey::new(table.clone(), key);
            if !self.row(&key, &row) {
                break;
            }
            from.clone_from(&key.key);
            from.push(0);
            *after = Some(key);
            self.remaining -= 1;
        }
        false
    }

    fn ordinary(&mut self, after: &mut Option<RowKey>) -> bool {
        let start = after.clone();
        let snapshot = self.snapshot;
        for (key, row) in snapshot.rows_kept_from(start.as_ref()) {
            if !special_table(&key.table) && !self.row(&key, &row) {
                return false;
            }
            *after = Some(key);
            self.remaining -= 1;
            if self.full() {
                return false;
            }
        }
        *after = None;
        true
    }

    fn full_page(
        &mut self,
        phase: &mut Phase,
        after: &mut Option<RowKey>,
        acts: &mut IntoIter<Unit>,
    ) {
        while !self.full() {
            *phase = match *phase {
                Phase::Acts(sent) => {
                    if acts.len() == 0 {
                        *acts = self.acts(sent);
                    }
                    let before = acts.len();
                    if !self.send_acts(acts) {
                        *phase = Phase::Acts(sent + (before - acts.len()));
                        return;
                    }
                    Phase::Settings(0)
                }
                Phase::Settings(index) => {
                    let table = if index == 0 {
                        &TABLE_CATALOGUE
                    } else {
                        &SETTING_TABLES[index - 1]
                    };
                    if !self.table(table, after) {
                        return;
                    }
                    if index == SETTING_TABLES.len() {
                        Phase::Ordinary
                    } else {
                        Phase::Settings(index + 1)
                    }
                }
                Phase::Ordinary => {
                    if !self.ordinary(after) {
                        return;
                    }
                    Phase::Numbers(0)
                }
                Phase::Numbers(index) => {
                    let mut tables = model_numbers::tables();
                    tables.sort();
                    if !self.table(&tables[index], after) {
                        return;
                    }
                    if index + 1 == tables.len() {
                        Phase::Done
                    } else {
                        Phase::Numbers(index + 1)
                    }
                }
                Phase::Done => break,
            };
        }
    }
}

impl Outgoing {
    pub fn commit(&self) -> u64 {
        self.cut_seq
    }
    pub fn wants(&self) -> Id {
        self.mark
    }
    pub fn pass(&self) -> &Pass {
        &self.pass
    }
    /// What the units of this cut are judged by.
    pub fn judged_by(&self) -> &Arc<JudgedBy> {
        &self.judged_by
    }
    /// Receiver [`RetentionMark`] required for this cut to be valid when it skipped previously held
    /// rows (`Beyond`). `None` for a full or normal feed pass with no retention precondition.
    pub fn beyond_requires(&self) -> Option<RetentionMark> {
        self.beyond.as_ref().map(|b| b.required)
    }
    /// This cut goes on where `before` stood (`Gate::outgoing_from_cursor`): what the peer holds stays left out.
    pub fn go_on_from(&mut self, before: &mut Outgoing) {
        if self.judged_by == before.judged_by && self.cut_seq == before.cut_seq {
            self.beyond = before.beyond.take();
        }
    }
    pub fn left_out(&self) -> usize {
        self.left_out
    }
    pub fn finished(&self) -> bool {
        self.phase == Phase::Done && self.acts.len() == 0 && self.changes.len() == 0
    }

    /// `None` also for a pass that leaves out what the peer holds: only this process knows what that is.
    pub fn cursor(&self) -> Option<OutgoingCursor> {
        self.place().filter(|_| self.beyond.is_none())
    }

    /// Where this cut stands, for this process alone to go back to: a cut made from it
    /// (`Gate::outgoing_from_cursor`) is told what the peer holds with [`Outgoing::go_on_from`].
    pub fn place(&self) -> Option<OutgoingCursor> {
        if self.abandoned
            || !matches!(self.pass, Pass::Full { .. })
            || self.snapshot.fault().is_some()
        {
            return None;
        }
        Some(OutgoingCursor {
            phase: self.phase,
            after: self.after.clone(),
            cut_seq: self.cut_seq,
            mark: self.mark,
            source: self.source,
            rooted: self.rooted,
            admitted: self.admitted,
            left_out: self.left_out,
        })
    }

    /// Recheck a cut at the Gate before handing work to a worker.
    pub fn still_allowed(&mut self, gate: &Gate, times: Times) -> bool {
        gate.outgoing_view(self.peer.machine, times)
            .is_ok_and(|view| self.allowed_on(&view, times))
    }

    fn allowed_on(&mut self, view: &OutgoingView, times: Times) -> bool {
        let now = &view.now;
        if self.abandoned
            || view.authority != times.authority
            || view.store.snapshot_epoch() != view.epoch
            || view.source != self.source
            || view.folded.rooted != self.rooted
            || view.admission != (self.mark, self.admitted)
            || now.seq() < self.checked
            || self.snapshot.fault().is_some()
            || now.fault().is_some()
        {
            return false;
        }
        if now.seq() == self.checked {
            return true;
        }
        let tables = [
            core_memory::shapes::TABLE_MARK,
            core_replica::TABLE_DELETE_MARK,
        ];
        let unread = view.store.unread_so_far();
        let full = matches!(self.pass, Pass::Full { .. });
        let marked = if view.store.feed_pruned_through() > self.checked {
            // A gap may hide a mark. For a full pass it suffices to detect a nonempty
            // mark table: the precise decision is made per row against `now`.
            tables.iter().any(|table| {
                if full {
                    !now.scan_range(table, &[], None, 1).is_empty()
                } else {
                    now.scan(table, &[]) != self.snapshot.scan(table, &[])
                }
            })
        } else {
            view.store.feed_touches_since(self.checked, &tables)
        };
        if (marked && !full)
            || now.fault().is_some()
            || self.snapshot.fault().is_some()
            || view.store.unread_since(unread).is_some()
        {
            return false;
        }
        self.checked = now.seq();
        true
    }

    /// `None` abandons this cut: do not close or acknowledge it.
    pub fn next_part(&mut self, gate: &Gate, times: Times, limit: usize) -> Option<Vec<Vec<u8>>> {
        self.next_lot(gate, times, limit, usize::MAX)
    }

    /// An oversized first unit travels alone. A filtered page can be empty before `finished`.
    pub fn next_lot(
        &mut self,
        gate: &Gate,
        times: Times,
        max_units: usize,
        max_bytes: usize,
    ) -> Option<Vec<Vec<u8>>> {
        let Ok(view) = gate.outgoing_view(self.peer.machine, times) else {
            self.abandoned = true;
            return None;
        };
        self.next_lot_on_view(&view, times, max_units, max_bytes)
    }

    /// Drive a lot without borrowing the Gate. Never publish work from a stale view.
    pub fn next_lot_on_view(
        &mut self,
        view: &OutgoingView,
        times: Times,
        max_units: usize,
        max_bytes: usize,
    ) -> Option<Vec<Vec<u8>>> {
        if !self.allowed_on(view, times) {
            self.abandoned = true;
            return None;
        }
        let unread = view.store.unread_so_far();
        let mut lot = Lot {
            snapshot: &self.snapshot,
            view,
            judge: RowJudge::new(
                &self.snapshot,
                &view.folded.machine,
                &self.peer,
                Some(const { &TABLE_CATALOGUE }),
            ),
            holds: self.beyond.as_ref().map(|beyond| {
                let (was, said) = (&beyond.held.peer, beyond.held.said.as_ref());
                let machines = &view.folded.machine;
                let judge = RowJudge::as_it_was(
                    &self.snapshot,
                    machines,
                    was,
                    said,
                    Some(const { &TABLE_CATALOGUE }),
                );
                (judge, &beyond.changed)
            }),
            cut_seq: self.cut_seq,
            remaining: max_units,
            bytes: max_bytes,
            units: Vec::new(),
            missed: 0,
        };
        if let Pass::Full { looked, .. } = &mut self.pass {
            let before = lot.remaining;
            lot.full_page(&mut self.phase, &mut self.after, &mut self.acts);
            *looked += before - lot.remaining;
        } else {
            lot.changes(&mut self.acts, &mut self.changes);
        }
        if self.snapshot.fault().is_some()
            || view.now.fault().is_some()
            || view.store.unread_since(unread).is_some()
            || view.store.snapshot_epoch() != view.epoch
        {
            self.abandoned = true;
            return None;
        }
        self.left_out = self.left_out.saturating_add(lot.missed);
        Some(lot.units)
    }

    /// Projects a peer-authorized replica proof package for `receipt_id` from this cut's snapshot:
    /// - carries ONLY `AuthorizedPlaceOpening` entries admitted for `self.peer` and NOT erased;
    /// - binds checkpoint dependencies (`vault`, `term_or_cut`, `batch_seq`, `policy_revision`,
    ///   optional off-path `SLH-DSA-SHA2-256s` archival seal, and `wants_mark`);
    /// - truthfully reports `ExplicitlyUnavailable` when proof rows were compacted under
    ///   `explicit_unavailable` retention (never silently faking verification).
    pub fn replica_proof_package(
        &self,
        gate: &Gate,
        receipt_id: &crate::types::ReceiptId,
    ) -> Option<crate::commit::ReplicaProofPackage> {
        if !self.admitted || self.abandoned || self.snapshot.fault().is_some() {
            return None;
        }
        let vault = core_vault::log::identity(&self.snapshot)
            .map(|i| i.vault)
            .unwrap_or(core_vault::VaultId(self.source.0));
        let judge = RowJudge::new(
            &self.snapshot,
            &gate.folded.machine,
            &self.peer,
            Some(const { &TABLE_CATALOGUE }),
        );
        let base_checkpoint = || crate::commit::ReplicaCheckpointDependency {
            vault,
            source_machine: self.source,
            commit_seq: self.snapshot.seq(),
            term_or_cut: gate.group_commit_term(),
            batch_seq: None,
            policy_revision: gate.group_commit_policy_revision(),
            required_suite: None,
            archival_sealed: false,
            archival_batch: None,
            wants_mark: self.mark,
        };

        // Enforce peer admission via RowJudge + unit_is_owed on the receipt head row.
        let receipt_key = crate::commit::receipt_key(receipt_id);
        let mut receipt: crate::types::Receipt = if let Some(receipt_row) =
            self.snapshot.get(&receipt_key)
        {
            let receipt_unit = judge.unit_for_row(&self.snapshot, &receipt_key, &receipt_row)?;
            if !unit_is_owed(gate, &self.snapshot, receipt_unit) {
                return None;
            }
            let mut head: crate::types::Receipt = receipt_row.read_in_form().ok()?;
            head.changed.clear();
            head
        } else {
            let arrival_key = RowKey::by_id(crate::kinds::TABLE_RECEIPT_OF_ARRIVAL, receipt_id.0);
            let arrival_row = self.snapshot.get(&arrival_key)?;
            let probe = Row::new(
                crate::kinds::KIND_RECEIPT,
                arrival_row.place,
                arrival_row.stamp,
                Vec::new(),
            )
            .with_readers(arrival_row.readers.clone());
            let probe_unit = judge.unit_for_row(&self.snapshot, &receipt_key, &probe)?;
            if !unit_is_owed(gate, &self.snapshot, probe_unit) {
                return None;
            }
            let mut head: crate::types::Receipt = arrival_row.read_in_form().ok()?;
            head.changed.clear();
            return Some(crate::commit::ReplicaProofPackage {
                receipt: head,
                availability: crate::commit::ReplicaProofAvailability::ArrivalStaysLocal,
                checkpoint: base_checkpoint(),
            });
        };

        if receipt.end == crate::types::ReceiptEnd::Received {
            return Some(crate::commit::ReplicaProofPackage {
                receipt,
                availability: crate::commit::ReplicaProofAvailability::ArrivalStaysLocal,
                checkpoint: base_checkpoint(),
            });
        }

        // Collect strictly peer-authorized, non-erased travelling lines and narrow
        // `pkg.receipt.changed` from those lines alone (never TABLE_RECEIPT_LINE_HERE,
        // unauthorized places, or erased rows).
        let mut travelling_lines: Vec<(core_rows::scope::Place, crate::commit::ReceiptLine)> =
            Vec::new();
        for (raw_key, line_row) in self
            .snapshot
            .scan(&crate::kinds::TABLE_RECEIPT_LINE, &receipt_id.0.to_stored())
        {
            if gate.is_place_erased_for_receipt(receipt_id, &line_row.place) {
                continue;
            }
            let key = RowKey::new(crate::kinds::TABLE_RECEIPT_LINE, raw_key);
            let Some(unit) = judge.unit_for_row(&self.snapshot, &key, &line_row) else {
                continue;
            };
            if !unit_is_owed(gate, &self.snapshot, unit) {
                continue;
            }
            if let Some(line) = line_row.read::<crate::commit::ReceiptLine>() {
                travelling_lines.push((line_row.place, line));
            }
        }
        receipt.changed = travelling_lines
            .iter()
            .map(|(_, line)| line.key.clone())
            .collect();
        receipt.changed.sort();
        receipt.changed.dedup();

        if let Some(compacted_before_seq) = gate.is_proof_explicitly_unavailable(receipt_id) {
            return Some(crate::commit::ReplicaProofPackage {
                receipt,
                availability: crate::commit::ReplicaProofAvailability::ExplicitlyUnavailable {
                    compacted_before_seq,
                    reason: format!(
                        "proof evidence compacted before seq {compacted_before_seq} under explicit_unavailable retention"
                    ),
                },
                checkpoint: base_checkpoint(),
            });
        }

        let mut admitted_openings: std::collections::BTreeMap<
            core_rows::scope::Place,
            crate::commit::PlaceOpening,
        > = std::collections::BTreeMap::new();
        for (raw_key, opening_row) in self.snapshot.scan(
            &crate::commit::TABLE_RECEIPT_PLACE_OPENING,
            &receipt_id.0.to_stored(),
        ) {
            if gate.is_place_erased_for_receipt(receipt_id, &opening_row.place) {
                continue;
            }
            let key = RowKey::new(crate::commit::TABLE_RECEIPT_PLACE_OPENING, raw_key);
            let Some(unit) = judge.unit_for_row(&self.snapshot, &key, &opening_row) else {
                continue;
            };
            if !unit_is_owed(gate, &self.snapshot, unit) {
                continue;
            }
            if let Ok(opening) = opening_row.read_in_form::<crate::commit::PlaceOpening>()
                && opening.receipt == *receipt_id
            {
                admitted_openings.insert(opening_row.place, opening);
            }
        }
        let authorized_openings: Vec<crate::commit::AuthorizedPlaceOpening> = admitted_openings
            .iter()
            .map(|(place, opening)| crate::commit::AuthorizedPlaceOpening {
                place: *place,
                opening: opening.clone(),
            })
            .collect();

        let sig_key = RowKey::by_id(crate::commit::TABLE_RECEIPT_SIGNATURE, receipt_id.0);
        let Some(sig_row) = self.snapshot.get(&sig_key) else {
            let availability = if gate.is_receipt_opted_out(receipt_id) {
                crate::commit::ReplicaProofAvailability::IntentionallyOptedOut
            } else {
                crate::commit::ReplicaProofAvailability::PendingAwaitingSeal
            };
            return Some(crate::commit::ReplicaProofPackage {
                receipt,
                availability,
                checkpoint: base_checkpoint(),
            });
        };

        // Enforce peer admission on TABLE_RECEIPT_SIGNATURE when present.
        let sig_unit = judge.unit_for_row(&self.snapshot, &sig_key, &sig_row)?;
        if !unit_is_owed(gate, &self.snapshot, sig_unit) {
            return None;
        }

        let mut stored_proof = crate::commit::decode_stored_receipt_proof(&sig_row.body).ok()?;
        let (term_or_cut, batch_seq, policy_revision, required_suite, archival_batch) =
            match &mut stored_proof {
                crate::commit::StoredReceiptProof::GroupBatchV2(record) => {
                    record.proof.authorized_openings = authorized_openings.clone();
                    let bseq = record.batch.head.batch_seq;
                    let archival = gate.archival_seal_for_batch(bseq).cloned();
                    (
                        record.batch.head.term_or_cut,
                        Some(bseq),
                        record.batch.head.policy_revision,
                        Some(record.batch.head.suite),
                        archival,
                    )
                }
                crate::commit::StoredReceiptProof::DirectV1(_) => (
                    gate.group_commit_term(),
                    None,
                    gate.group_commit_policy_revision(),
                    Some(core_secret::DualSuite::Ed25519MlDsa87),
                    None,
                ),
            };
        let archival_sealed = archival_batch.is_some()
            || required_suite == Some(core_secret::DualSuite::Ed25519SlhDsa);

        Some(crate::commit::ReplicaProofPackage {
            receipt,
            availability: crate::commit::ReplicaProofAvailability::Available {
                stored_proof,
                authorized_openings,
                travelling_lines,
            },
            checkpoint: crate::commit::ReplicaCheckpointDependency {
                vault,
                source_machine: self.source,
                commit_seq: self.snapshot.seq(),
                term_or_cut,
                batch_seq,
                policy_revision,
                required_suite,
                archival_sealed,
                archival_batch,
                wants_mark: self.mark,
            },
        })
    }

    /// Verifies a received [`crate::commit::ReplicaProofPackage`] against trusted pins, historical
    /// policy epochs, strict checkpoint bindings, off-path `SLH-DSA-SHA2-256s` archival seal, and
    /// the receiving peer's admitted places. Never silently fakes verification on opted-out,
    /// arrival-local, pending, or explicitly compacted-unavailable packages.
    pub fn verify_replica_proof_package(
        pkg: &crate::commit::ReplicaProofPackage,
        pins: &crate::commit::TrustedPinDirectory,
        policy_history: &crate::commit::BatchPolicyHistory,
        peer_admits_place: &dyn Fn(&core_rows::scope::Place) -> bool,
    ) -> crate::commit::MixedReceiptVerdict {
        use crate::commit::{
            BatchVerifyContext, MixedReceiptVerdict, PendingProofReason, ReplicaProofAvailability,
            StoredReceiptProof, UnreceiptedReason, batch_result_to_mixed_verdict,
            encode_stored_receipt_proof, verify_batch_inclusion_with_directory,
            verify_stored_receipt_proof_bytes,
        };
        if pkg.receipt.end == crate::types::ReceiptEnd::Received {
            return MixedReceiptVerdict::IntentionallyUnreceipted(
                UnreceiptedReason::ArrivalStaysLocal,
            );
        }
        match &pkg.availability {
            ReplicaProofAvailability::ExplicitlyUnavailable { .. } => {
                MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingBatchHead)
            }
            ReplicaProofAvailability::IntentionallyOptedOut => {
                MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ExplicitPolicySkip)
            }
            ReplicaProofAvailability::ArrivalStaysLocal => {
                MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ArrivalStaysLocal)
            }
            ReplicaProofAvailability::PendingAwaitingSeal => {
                MixedReceiptVerdict::PendingUnproved(PendingProofReason::AwaitingBatchSeal)
            }
            ReplicaProofAvailability::Available {
                stored_proof,
                authorized_openings,
                travelling_lines,
            } => {
                match stored_proof {
                    StoredReceiptProof::GroupBatchV2(record) => {
                        let head = &record.batch.head;
                        if pkg.checkpoint.batch_seq != Some(head.batch_seq)
                            || pkg.checkpoint.policy_revision != head.policy_revision
                            || pkg.checkpoint.required_suite != Some(head.suite)
                            || pkg.checkpoint.term_or_cut != head.term_or_cut
                        {
                            return MixedReceiptVerdict::Refused;
                        }
                    }
                    StoredReceiptProof::DirectV1(_) => {
                        if pkg.checkpoint.archival_sealed
                            || pkg.checkpoint.archival_batch.is_some()
                            || pkg
                                .checkpoint
                                .required_suite
                                .is_some_and(|s| s != core_secret::DualSuite::Ed25519MlDsa87)
                        {
                            return MixedReceiptVerdict::Refused;
                        }
                    }
                }
                let ctx = BatchVerifyContext {
                    expected_vault: Some(pkg.checkpoint.vault),
                    expected_payload_commitment: None,
                    expected_term_or_cut: Some(pkg.checkpoint.term_or_cut),
                    policy_history,
                    held_travelling_lines: travelling_lines,
                    opening_authorized: peer_admits_place,
                    required_places: &[],
                    v1_place_openings: authorized_openings,
                };
                let Ok(bytes) = encode_stored_receipt_proof(stored_proof) else {
                    return MixedReceiptVerdict::Refused;
                };
                let primary = verify_stored_receipt_proof_bytes(&pkg.receipt, &bytes, pins, &ctx);
                if !primary.is_dual_verified() {
                    return primary;
                }
                if let StoredReceiptProof::GroupBatchV2(record) = stored_proof {
                    let requires_archival_batch = pkg.checkpoint.archival_sealed
                        && pkg.checkpoint.required_suite
                            != Some(core_secret::DualSuite::Ed25519SlhDsa);
                    if requires_archival_batch && pkg.checkpoint.archival_batch.is_none() {
                        return MixedReceiptVerdict::Refused;
                    }
                    if let Some(archival_batch) = &pkg.checkpoint.archival_batch {
                        let hot_head = &record.batch.head;
                        let arch_head = &archival_batch.head;
                        if arch_head.suite != core_secret::DualSuite::Ed25519SlhDsa
                            || arch_head.batch_seq != hot_head.batch_seq
                            || arch_head.merkle_root != hot_head.merkle_root
                            || arch_head.policy_revision != hot_head.policy_revision
                            || arch_head.count != hot_head.count
                            || arch_head.vault != hot_head.vault
                            || arch_head.machine != hot_head.machine
                            || arch_head.term_or_cut != hot_head.term_or_cut
                        {
                            return MixedReceiptVerdict::Refused;
                        }
                        let archival_verdict =
                            batch_result_to_mixed_verdict(&verify_batch_inclusion_with_directory(
                                &pkg.receipt,
                                archival_batch,
                                &record.proof,
                                pins,
                                &ctx,
                            ));
                        if !archival_verdict.is_dual_verified() {
                            return archival_verdict;
                        }
                    }
                }
                primary
            }
        }
    }
}

#[cfg(test)]
mod tests;

/// True when `unit` (or any of its `TABLE_VERSION_BESIDE` companions) carries large-bytes bindings
/// in `snapshot`. Mirrors `send::name_uses` so `Beyond` never skips a row that gained a late
/// `Op::UseBlobFor` binding without an `Op::Put` / feed entry.
fn unit_has_blobs(snapshot: &Snapshot, unit: &Unit) -> bool {
    let with = match unit {
        Unit::Row(c) => &c.with,
        Unit::DeleteMark(m) => &m.with,
        _ => return false,
    };
    for (key, _) in with {
        if key.table == core_replica::TABLE_VERSION_BESIDE && !snapshot.blobs_of_row(key).is_empty()
        {
            return true;
        }
    }
    if let Unit::Row(c) = unit {
        if snapshot.get(&c.key).as_ref() == Some(&c.row) {
            return !snapshot.blobs_of_row(&c.key).is_empty();
        }
        let key = core_replica::versions_beside::version_beside_key(
            &c.key,
            core_replica::versions_beside::VersionId::of_row(&c.row),
        );
        if snapshot
            .get(&key)
            .and_then(|r| {
                r.read_in_form::<core_replica::versions_beside::VersionBeside>()
                    .ok()
            })
            .is_some_and(|v| v.key == c.key && v.row == c.row)
        {
            return !snapshot.blobs_of_row(&key).is_empty();
        }
    }
    false
}
