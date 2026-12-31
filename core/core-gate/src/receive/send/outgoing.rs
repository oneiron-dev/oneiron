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
use core_replica::versions_beside::{VersionBeside, VersionId, version_beside_key};
use core_replica::{CarriedUse, Unit};
use core_rows::store::{Row, RowKey, View, WholeView};
use core_store::{Snapshot, Store};
use core_vault::log::TABLE_ACT;
use serde::{Deserialize, Serialize};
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

/// A single cut of `Gate::units_owed`. Rows written later belong to the next pass.
pub struct Outgoing {
    snapshot: Snapshot,
    source: MachineId,
    peer: PeerWants,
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

    /// Like `outgoing`, notifying the caller of a nonempty cut before sorting or encoding.
    pub fn outgoing_with_start(
        &self,
        machine: MachineId,
        times: Times,
        base: Option<(u64, Id)>,
        owes: Option<&'static str>,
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
        Ok(Outgoing {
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

impl OutgoingView {
    // The single-unit counterpart of send::filtered_counted. No Gate, write handle or
    // signing key crosses the worker boundary. Keep the original key when a thin index or
    // a version beside was projected in place of the stored row.
    fn prepare(&self, snapshot: &Snapshot, unit: Unit, missed: &mut usize) -> Option<Unit> {
        if super::carries_a_roster_row(&unit)
            || (self.folded.rooted && super::is_view_of_the_fold(&unit))
        {
            return None;
        }
        match unit {
            Unit::Catalogue(c) if self.folded.rooted => {
                if let Some(pack) = core_pack::read_body(&c.row.body)
                    && let Some(pins) = self.folded.pins.get(pack.name())
                    && !core_pack::proved_by_installs(&c.key, &c.row, pins)
                {
                    let kept = crate::open::read_proved_catalogue(snapshot, pack.name())?;
                    return core_pack::is_non_widening_over_proved(&c.key, &c.row, &kept, pins)
                        .then(|| Unit::Catalogue(core_replica::CatalogueUnit::new(c.key, kept)));
                }
                Some(Unit::Catalogue(c))
            }
            Unit::Row(_) | Unit::DeleteMark(_) => {
                let named = self.name_uses(snapshot, unit);
                *missed += usize::from(named.is_none());
                named
            }
            _ => Some(unit),
        }
    }

    fn name_uses(&self, snapshot: &Snapshot, unit: Unit) -> Option<Unit> {
        let read = |key: &RowKey| -> Option<Vec<CarriedUse>> {
            snapshot
                .blobs_of_row(key)
                .into_iter()
                .map(|hash| {
                    let len = self.store.blob_len(&hash).ok()??;
                    Some(CarriedUse { hash, len })
                })
                .collect()
        };
        let with = match &unit {
            Unit::Row(c) => &c.with,
            Unit::DeleteMark(m) => &m.with,
            _ => return Some(unit),
        };
        let mut beside = Vec::new();
        for (key, _) in with {
            if key.table == core_replica::TABLE_VERSION_BESIDE {
                let uses = read(key)?;
                if !uses.is_empty() {
                    beside.push((key.clone(), uses));
                }
            }
        }
        Some(match unit {
            Unit::Row(mut c) => {
                let uses = if snapshot.get(&c.key).as_ref() == Some(&c.row) {
                    read(&c.key)?
                } else {
                    let key = version_beside_key(&c.key, VersionId::of_row(&c.row));
                    if snapshot
                        .get(&key)
                        .and_then(|r| r.read_in_form::<VersionBeside>().ok())
                        .is_some_and(|v| v.key == c.key && v.row == c.row)
                    {
                        read(&key)?
                    } else {
                        Vec::new()
                    }
                };
                if !uses.is_empty() {
                    c = c.using(uses);
                }
                if !beside.is_empty() {
                    c = c.using_beside(beside);
                }
                Unit::Row(c)
            }
            Unit::DeleteMark(m) if !beside.is_empty() => Unit::DeleteMark(m.using_beside(beside)),
            _ => unit,
        })
    }
}

struct Lot<'a> {
    snapshot: &'a Snapshot,
    view: &'a OutgoingView,
    judge: RowJudge<'a>,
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

    fn row(&mut self, key: &RowKey, row: &Row) -> bool {
        if !self.in_cut(key) {
            return true;
        }
        let Some(unit) = self.judge.unit_for_row(self.snapshot, key, row) else {
            return true;
        };
        // Recheck the source key, not a projected key. This also covers a thin index,
        // delete-mark companions and a row purged or redacted since the pinned snapshot.
        if self.view.now.seq() != self.snapshot.seq()
            && self.judge.unit_at_key(&self.view.now, key).as_ref() != Some(&unit)
        {
            return true;
        }
        self.view
            .prepare(self.snapshot, unit, &mut self.missed)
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
                self.judge.unit_for_row(self.snapshot, &key, &row)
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
    pub fn left_out(&self) -> usize {
        self.left_out
    }
    pub fn finished(&self) -> bool {
        self.phase == Phase::Done && self.acts.len() == 0 && self.changes.len() == 0
    }

    pub fn cursor(&self) -> Option<OutgoingCursor> {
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
mod tests {
    use crate::Gate;
    use crate::receive::tests::{
        fixture, id, me, pair_on_disk, pair_on_disk_with_keys, put_memo, put_note, t, world, write,
    };
    use core_base::register::Name;
    use core_grant::Reach;
    use core_rows::scope::Moment;
    use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
    use std::collections::BTreeSet;
    use std::path::Path;

    fn page_files(dir: &Path) -> BTreeSet<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("oneiron.pages."))
            .collect()
    }

    fn compact_new_files(dir: &Path, gate: &mut Gate) -> Vec<String> {
        let before = page_files(dir);
        gate.writer.handle.compact().unwrap();
        let after = page_files(dir);
        let added: Vec<String> = after.difference(&before).cloned().collect();
        assert!(!added.is_empty(), "compaction wrote a new page file");
        added
    }

    /// Corrupts every page payload byte in `path` while leaving front, head and index intact so
    /// the open file stays valid and every page read from it fails with `store.damaged`.
    fn corrupt_all_pages(path: &Path) {
        let mut bytes = std::fs::read(path).unwrap();
        let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
        let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
        let start = 44 + head_len;
        assert!(index_at > start, "page file holds at least one page byte");
        for b in &mut bytes[start..index_at] {
            *b ^= 0x55;
        }
        std::fs::write(path, &bytes).unwrap();
    }

    #[test]
    fn paged_lots_resume_halfway_and_match_the_whole_hand_over() {
        let mut f = fixture(true, Reach::Vault);
        let peer = me(&f.b);
        let table = put_note(&mut f.a, &f.o, "first", "w1", "first", 40).table;
        let mut batch = Batch::new();
        for n in 0..3072u32 {
            let key = RowKey::new(table.clone(), n.to_be_bytes().to_vec());
            batch = batch.put(Draft::of(key, table.clone(), world("w1"), &n));
        }
        write(&mut f.a, &f.o, "notes for paging", batch, 41);
        let at = t(50);
        let all = f.a.units_owed(peer, at, None, None);
        assert!(all.units.len() >= 3072);
        let mut start = None;
        let mut cut =
            f.a.outgoing_with_start(peer, at, None, None, Some(|seq| start = Some(seq)))
                .unwrap();
        assert_eq!(start, Some(cut.commit()));
        assert_eq!(cut.pass().looked(), 0);
        let mut got = cut.next_lot(&f.a, at, 47, 1).unwrap();
        assert_eq!(got.len(), 1);
        let halfway = all.units.len() / 2;
        while got.len() < halfway {
            let limit = 47.min(halfway - got.len());
            let before = cut.pass().looked();
            let lot = cut.next_lot(&f.a, at, limit, 8192).unwrap();
            assert!(lot.len() <= limit);
            assert!(lot.len() <= 1 || lot.iter().map(Vec::len).sum::<usize>() <= 8192);
            assert!(cut.pass().looked() - before <= limit);
            assert!(!cut.finished());
            got.extend(lot);
        }
        let saved = postcard::to_allocvec(&cut.cursor().unwrap()).unwrap();
        let seq = cut.commit();
        drop(cut);
        put_note(&mut f.a, &f.o, "later", "w1", "next pass", 51);
        let at = t(52);
        let mut cut =
            f.a.outgoing_from_cursor(peer, at, postcard::from_bytes(&saved).unwrap())
                .unwrap();
        assert_eq!(cut.commit(), seq);
        let view = f.a.outgoing_view(peer, at).unwrap();
        let got = std::thread::spawn(move || {
            while !cut.finished() {
                let lot = cut.next_lot_on_view(&view, at, 31, 4096).unwrap();
                assert!(lot.len() <= 31);
                assert!(lot.len() <= 1 || lot.iter().map(Vec::len).sum::<usize>() <= 4096);
                got.extend(lot);
            }
            got
        })
        .join()
        .unwrap();
        assert_eq!(got.len(), all.units.len());
        for (index, (paged, whole)) in got.iter().zip(&all.units).enumerate() {
            assert_eq!(paged, whole, "unit {index}");
        }
    }

    #[test]
    fn a_fresh_join_commits_settings_before_gathering_entity_bytes() {
        use crate::receive::tests::{decoded, raw};
        use crate::tables::keys::LARGE_BYTES_ACT_MAX;
        use core_memory::{EntityBody, KIND_CONTACT, contact_id, entity_draft, entity_key};
        use core_replica::Unit;

        let mut f = fixture(true, Reach::Vault);
        let peer = me(&f.b);
        let default = core_setting::accept_default(
            &f.a.store.snapshot(),
            &f.a.tables.keys,
            &LARGE_BYTES_ACT_MAX,
            core_decls::setting::Value::Int(4096),
        )
        .unwrap();
        let entity = contact_id(b"fresh join");
        let key = entity_key(entity);
        let draft = entity_draft(entity, world("w1"), &EntityBody::new(KIND_CONTACT, "new"));
        let hash = crate::commit::stage_blob(&mut f.a, b"larger than one byte").unwrap();
        write(
            &mut f.a,
            &f.o,
            "contact",
            default.put(draft).use_blob(key.clone(), hash),
            40,
        );
        crate::commit::unstage_blob(&mut f.a, &hash);
        let at = t(50);
        let mut cut = f.a.outgoing(peer, at, None, None).unwrap();
        let mut wire = Vec::new();
        while !cut.finished() {
            wire.extend(cut.next_lot(&f.a, at, 11, 8192).unwrap());
        }
        let units = decoded(&wire);
        let setting = core_setting::default_row_key(&LARGE_BYTES_ACT_MAX);
        let limit = units
            .iter()
            .position(|u| matches!(u, Unit::Row(c) if c.key == setting))
            .unwrap();
        let data = units
            .iter()
            .position(|u| matches!(u, Unit::Row(c) if c.key == key && !c.uses.is_empty()))
            .unwrap();
        assert!(limit < data);
        assert!(
            !units[data..]
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if super::SETTING_TABLES.contains(&c.key.table)))
        );
        // Even an out-of-order batch must take the acts and commit the setting rows first.
        let early = wire.remove(data);
        wire.insert(0, early);
        let report =
            f.b.receive_asking(me(&f.a), wire, at, &mut |ask| f.a.piece_for(peer, ask, at));
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert_eq!(report.waiting, 0);
        assert_eq!(
            crate::tick::bound_in_force(&f.b, &LARGE_BYTES_ACT_MAX).unwrap(),
            Some(4096)
        );
        assert_eq!(raw(&f.b, &key), raw(&f.a, &key));
        assert_eq!(f.b.store.snapshot().blobs_of_row(&key), vec![hash]);
    }

    #[test]
    fn marks_skip_live_rows_but_only_a_changed_admission_stops_the_full_pass() {
        use crate::receive::tests::decoded;
        use core_replica::Unit;

        let mut f = fixture(true, Reach::Vault);
        let peer = me(&f.b);
        let erased = put_memo(&mut f.a, &f.o, "old", "erased", Vec::new(), 40);
        let deleted = put_note(&mut f.a, &f.o, "delete", "w1", "deleted", 41);
        let kept = put_note(&mut f.a, &f.o, "keep", "w1", "kept", 42);
        let mut cut = f.a.outgoing(peer, t(50), None, None).unwrap();
        let base = (cut.commit(), cut.wants());
        assert_eq!(cut.next_part(&f.a, t(50), 1).unwrap().len(), 1);
        let (_, batch) =
            core_memory::erase_begin(&f.a.store.snapshot(), &f.o.writes(51), &erased).unwrap();
        write(&mut f.a, &f.o, "erase", batch, 51);
        let batch = core_replica::mark_delete(&f.a.store.snapshot(), &deleted, Moment(52)).unwrap();
        write(&mut f.a, &f.o, "delete", batch, 52);
        let mut tail = Vec::new();
        while !cut.finished() {
            tail.extend(cut.next_part(&f.a, t(53), 13).unwrap());
        }
        let sent = decoded(&tail);
        assert!(
            !sent
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == erased || c.key == deleted))
        );
        assert!(
            sent.iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == kept))
        );
        let mut feed = f.a.outgoing(peer, t(54), Some(base), None).unwrap();
        assert!(feed.cursor().is_none());
        let changes = decoded(&feed.next_lot(&f.a, t(54), usize::MAX, usize::MAX).unwrap());
        assert!(
            changes
                .iter()
                .any(|u| matches!(u, Unit::EraseMark(m) if m.marked().as_ref() == Some(&erased)))
        );
        assert!(
            changes
                .iter()
                .any(|u| matches!(u, Unit::DeleteMark(m) if m.marked().as_ref() == Some(&deleted)))
        );

        let mut cut = f.a.outgoing(peer, t(55), None, None).unwrap();
        cut.next_part(&f.a, t(55), 1).unwrap();
        let cursor = cut.cursor().unwrap();
        let change = core_setting::set(
            &f.a.store.snapshot(),
            &f.a.tables.keys,
            &core_machine::KEY_RESIDENCE,
            core_setting::SettingPlace::Machine(peer.0),
            core_machine::ResidenceLevel::Shallow.value(),
        )
        .unwrap();
        write(&mut f.a, &f.o, "change residence", change, 56);
        assert!(cut.next_lot(&f.a, t(57), 10, 8192).is_none());
        let resumed = f.a.outgoing_from_cursor(peer, t(57), cursor).unwrap();
        assert_ne!(resumed.wants(), base.1);
        assert_eq!(
            resumed.cursor(),
            f.a.outgoing(peer, t(57), None, None).unwrap().cursor()
        );
    }

    #[test]
    fn a_hand_over_with_an_unreadable_mark_page_sends_no_row_past_it() {
        // Case 1: `still_allowed` on the feed branch with an unreadable `PART_FEED` page carrying
        // an erase mark must fail closed, leave `self.checked` unmoved, and send no row past it.
        {
            let dir = tempfile::tempdir().unwrap();
            let (o, mut a, peer) = pair_on_disk(dir.path());
            let _m1 = put_memo(&mut a, &o, "m1", "alpha", Vec::new(), 40);
            let m2 = put_memo(&mut a, &o, "m2", "bravo", Vec::new(), 41);
            let _m3 = put_memo(&mut a, &o, "m3", "charlie", Vec::new(), 42);
            let _ = compact_new_files(dir.path(), &mut a);

            let mut cut = a.outgoing(peer, t(100), None, None).unwrap();
            assert!(cut.next_part(&a, t(100), 1).is_some());
            assert!(!cut.finished());
            let checked_before = cut.checked;

            let (_, batch) =
                core_memory::erase_begin(&a.store.snapshot(), &o.writes(110), &m2).unwrap();
            write(&mut a, &o, "erase m2", batch, 110);
            let mark_files = compact_new_files(dir.path(), &mut a);
            for file in &mark_files {
                corrupt_all_pages(&dir.path().join(file));
            }
            assert!(
                a.store.feed_pruned_through() <= cut.checked,
                "case 1 must exercise the feed branch"
            );

            assert!(
                !cut.still_allowed(&a, t(111)),
                "still_allowed must fail closed when the feed page cannot be read"
            );
            assert_eq!(
                cut.checked, checked_before,
                "self.checked must never move past an unread feed interval"
            );
            assert!(
                cut.next_part(&a, t(111), 64).is_none(),
                "next_part must send no row past an unreadable feed mark page"
            );
        }

        // Case 2: `still_allowed` on the pruned branch (`feed_pruned_through > checked`) with an
        // unreadable `TABLE_MARK` page must fail closed, leave `self.checked` unmoved, and send
        // no row past it.
        {
            let dir = tempfile::tempdir().unwrap();
            let (o, mut a, peer) = pair_on_disk(dir.path());
            let _m1 = put_memo(&mut a, &o, "m1", "alpha", Vec::new(), 40);
            let m2 = put_memo(&mut a, &o, "m2", "bravo", Vec::new(), 41);
            let _m3 = put_memo(&mut a, &o, "m3", "charlie", Vec::new(), 42);
            let _ = compact_new_files(dir.path(), &mut a);

            let mut cut = a.outgoing(peer, t(100), None, None).unwrap();
            assert!(cut.next_part(&a, t(100), 1).is_some());
            assert!(!cut.finished());
            let checked_before = cut.checked;

            let (_, batch) =
                core_memory::erase_begin(&a.store.snapshot(), &o.writes(110), &m2).unwrap();
            write(&mut a, &o, "erase m2 pruned", batch, 110);
            let mark_files = compact_new_files(dir.path(), &mut a);
            a.writer
                .handle
                .prune_feed(Moment(1_000_000), 0)
                .expect("feed prunes past checked");
            assert!(
                a.store.feed_pruned_through() > cut.checked,
                "case 2 must exercise the pruned mark-scan branch"
            );
            for file in &mark_files {
                corrupt_all_pages(&dir.path().join(file));
            }

            assert!(
                !cut.still_allowed(&a, t(111)),
                "still_allowed must fail closed when a mark page in the pruned branch is unread"
            );
            assert_eq!(
                cut.checked, checked_before,
                "self.checked must never move past an unread mark scan"
            );
            assert!(
                cut.next_part(&a, t(111), 64).is_none(),
                "next_part must send no row past an unreadable mark page"
            );
        }

        // Case 3: `next_part` encountering a fault on `self.snapshot` (and `outgoing_with_start`
        // encountering an unreadable page during `Pass::Full` or `Pass::Changes`) must fail closed
        // and never return `Some` / `Ok` with a short pass.
        {
            let dir = tempfile::tempdir().unwrap();
            let (o, mut a, peer) = pair_on_disk(dir.path());
            let before_notes = a.outgoing(peer, t(35), None, None).unwrap();
            let base = Some((before_notes.commit(), before_notes.wants()));

            for i in 0..4u64 {
                put_note(
                    &mut a,
                    &o,
                    &format!("n{i}"),
                    "w1",
                    &format!("body-{i}"),
                    40 + i,
                );
            }
            let notes_files = compact_new_files(dir.path(), &mut a);

            let mut cut = a.outgoing(peer, t(100), None, None).unwrap();
            while cut.acts.len() > 0 {
                assert!(cut.next_part(&a, t(100), 1).is_some());
            }
            assert!(!cut.finished(), "notes remain to be read from snapshot");

            for file in &notes_files {
                corrupt_all_pages(&dir.path().join(file));
            }

            assert!(
                cut.next_part(&a, t(100), 64).is_none(),
                "next_part must abandon the cut on a snapshot page fault"
            );
            assert!(cut.abandoned);
            assert!(
                cut.next_part(&a, t(100), 64).is_none(),
                "abandoned cut stays abandoned"
            );

            let mut started_full = false;
            let full_err = a
                .outgoing_with_start(peer, t(100), None, None, Some(|_| started_full = true))
                .err()
                .expect("a short Pass::Full with an unreadable page must never be Ok");
            assert_eq!(full_err.word, core_rows::store::words::DAMAGED);
            assert!(!started_full, "start must not fire on a faulted full pass");

            let mut started_changes = false;
            let changes_err = a
                .outgoing_with_start(peer, t(100), base, None, Some(|_| started_changes = true))
                .err()
                .expect("a short Pass::Changes with an unreadable feed page must never be Ok");
            assert_eq!(changes_err.word, core_rows::store::words::DAMAGED);
            assert!(
                !started_changes,
                "start must not fire on a faulted changes pass"
            );
        }
    }

    #[test]
    fn owes_at_most_does_not_answer_from_a_cut_feed() {
        let dir = tempfile::tempdir().unwrap();
        let (o, mut a, peer) = pair_on_disk(dir.path());
        let cut0 = a.outgoing(peer, t(50), None, None).unwrap();
        let base = Some((cut0.commit(), cut0.wants()));

        for i in 0..5u64 {
            put_note(
                &mut a,
                &o,
                &format!("f{i}"),
                "w1",
                &format!("text-{i}"),
                60 + i,
            );
        }
        let feed_files = compact_new_files(dir.path(), &mut a);

        assert!(
            !a.owes_at_most(peer, t(70), base, 2),
            "5 changes exceed limit 2 before corruption"
        );
        assert!(
            a.owes_at_most(peer, t(70), base, 100),
            "5 changes fit within limit 100 before corruption"
        );

        for file in &feed_files {
            corrupt_all_pages(&dir.path().join(file));
        }

        assert!(
            !a.owes_at_most(peer, t(70), base, 2),
            "owes_at_most must never answer true from a cut feed (limit 2)"
        );
        assert!(
            !a.owes_at_most(peer, t(70), base, 100),
            "owes_at_most must never answer true from a cut feed (limit 100)"
        );
    }

    #[test]
    fn outgoing_with_start_probe_matches_full_output_and_skips_unadmitted_changes() {
        let mut f = fixture(true, Reach::Vault);
        let peer = me(&f.b);
        let cut0 = f.a.outgoing(peer, t(40), None, None).unwrap();
        let base = Some((cut0.commit(), cut0.wants()));

        let local_table = crate::kinds::TABLE_RECEIPT_LINE_HERE;
        let local_kind = crate::kinds::KIND_RECEIPT_LINE_HERE;
        let note_table = Name::new("notes.note");
        let who = f.o.first.0;
        let apply_row =
            |gate: &mut Gate, table: Name, kind: Name, key: &str, text: &str, at: u64| {
                let k = RowKey::new(table, key.as_bytes().to_vec());
                let batch = Batch::new().put(Draft::of(k, kind, world("w1"), &text.to_string()));
                let stamp = Stamp {
                    who,
                    when: Moment(at),
                    basis: id("probe"),
                    machine: gate.machine,
                };
                gate.writer
                    .handle
                    .apply(Change::from_batch(batch, &stamp))
                    .expect("apply row");
            };

        // Only local-only changes: start must not fire and probed keys are dropped.
        for i in 0..4u64 {
            apply_row(
                &mut f.a,
                local_table.clone(),
                local_kind.clone(),
                &format!("l{i}"),
                "local",
                50 + i,
            );
        }
        let mut started = false;
        let mut cut =
            f.a.outgoing_with_start(peer, t(60), base, None, Some(|_| started = true))
                .unwrap();
        assert!(!started, "start must not fire when no changed key is owed");
        assert!(
            cut.finished(),
            "leading non-travelling keys are pruned during probe"
        );
        assert_eq!(cut.next_part(&f.a, t(60), 16), Some(Vec::new()));

        // Mixed leading local-only keys + travelling note: start fires and units match outgoing().
        apply_row(
            &mut f.a,
            note_table.clone(),
            note_table,
            "m1",
            "admitted",
            65,
        );
        let mut started_mixed = false;
        let mut with_start =
            f.a.outgoing_with_start(peer, t(70), base, None, Some(|_| started_mixed = true))
                .unwrap();
        assert!(started_mixed, "start must fire when a changed key is owed");
        let mut plain = f.a.outgoing(peer, t(70), base, None).unwrap();
        assert_eq!(with_start.pass(), plain.pass());

        let drain = |c: &mut super::Outgoing| {
            let mut out = Vec::new();
            while !c.finished() {
                out.extend(c.next_part(&f.a, t(70), 2).unwrap());
            }
            out
        };
        let got_start = drain(&mut with_start);
        let got_plain = drain(&mut plain);
        assert!(!got_start.is_empty());
        assert_eq!(
            got_start, got_plain,
            "probed cut emits the exact same units as plain outgoing"
        );

        // Full pass with start fires and matches plain outgoing.
        let mut started_full = false;
        let mut full_start =
            f.a.outgoing_with_start(peer, t(70), None, None, Some(|_| started_full = true))
                .unwrap();
        assert!(started_full, "start must fire on non-empty full pass");
        let mut full_plain = f.a.outgoing(peer, t(70), None, None).unwrap();
        assert_eq!(drain(&mut full_start), drain(&mut full_plain));
    }

    #[test]
    fn p19_crash_recovery_replica_proofs_suite_flip_and_comparison_metrics() {
        use crate::commit::{
            AuthorizedPlaceOpening, BatchPolicyHistory, FlushReason, GroupWriteRequest,
            MixedReceiptVerdict, PendingProofReason, PlaceOpening, ReplicaProofAvailability,
            SlotOutcomeStatus, StoredReceiptProof, SubmitOutcome, TABLE_RECEIPT_PLACE_OPENING,
            WriteClass, commit_at, verify_view_receipt_proof,
        };
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tables::keys;
        use crate::types::{ActHeader, CallId, CommitPlan, Origin, ReceiptEnd, Times};
        use core_base::fingerprint::{Id, Purpose};
        use core_decls::grant::{GrantKind, Holder};
        use core_decls::setting::Value as SettingValue;
        use core_rows::scope::Place;
        use core_rows::store::{Expected, View};
        use core_setting::SettingPlace;

        let p = Purpose::new("test.gate.p19.recovery_replica");
        let at = |ms: u64| Times {
            authority: Moment(ms),
            recording: Moment(ms),
        };
        let make_req = |gate: &Gate,
                        tag: &str,
                        key_bytes: &[u8],
                        body: &[u8],
                        place: Place,
                        under: Vec<Id>,
                        ms: u64|
         -> GroupWriteRequest {
            let row_key = RowKey::new(core_memory::TABLE_ENTITY, key_bytes.to_vec());
            let draft = Draft::new(
                row_key.clone(),
                core_memory::KIND_CONTACT,
                place,
                body.to_vec(),
            );
            let batch = Batch::new().expect(row_key, Expected::Absent).put(draft);
            let actor = Holder::machine(gate.machine);
            let call = CallId::of(&[b"p19-rec-call", tag.as_bytes()]);
            let plan = CommitPlan {
                header: ActHeader {
                    call,
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place,
                    origin: Origin::Host,
                    under,
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch,
                clear: Vec::new(),
                keep_answer: None,
            };
            GroupWriteRequest {
                logical_write_id: Id::of(p, &[b"logical", tag.as_bytes()]),
                request_digest: Id::of(p, &[b"req", tag.as_bytes(), body]),
                plan,
                write_class: WriteClass::PageData,
                enqueued_at: at(ms),
                payload_commitment: None,
            }
        };
        let set_vault_setting = |gate: &mut Gate, key: &Name, val: SettingValue, ms: u64| {
            let batch = core_setting::set(
                &gate.store.snapshot(),
                &gate.tables.keys,
                key,
                SettingPlace::Vault,
                val,
            )
            .expect("setting batch");
            let who = Holder::machine(gate.machine);
            let plan = CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-set", key.as_str().as_bytes(), &ms.to_le_bytes()]),
                    verb: Name::new("setting.set"),
                    actor: who,
                    for_whom: who,
                    place: vault_place(),
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch,
                clear: Vec::new(),
                keep_answer: None,
            };
            commit_at(gate, plan, at(ms)).expect("setting commit lands");
        };

        // =====================================================================
        // Part 1: On-disk crash BEFORE Store & crash AFTER Store BEFORE ACK
        // =====================================================================
        let disk = tempfile::tempdir().unwrap();
        let data_dir = disk.path().join("data");
        let keys_dir = disk.path().join("keys");
        let place = vault_place();

        let open_disk = |ms: u64| -> Gate {
            let ks = core_secret::Keystore::open(&keys_dir).expect("keystore opens");
            let mut g = crate::open::OpenRequest::from(
                OpenArgs::new(StoreAt::Folder(data_dir.clone()), ks, at(ms))
                    .start(Start::OwnersKey)
                    .first_person("owner"),
            )
            .line_raise_allowed(true)
            .open()
            .expect("disk gate opens");
            crate::commit::p19_tests::enroll_machine_pq_pins(&mut g, ms + 1);
            g
        };

        // 1a. Crash BEFORE Store: volatile queued writes are discarded cleanly (ZERO partial roots).
        let volatile_req_a;
        let volatile_req_b;
        let seq_before_volatile;
        {
            let mut gate = open_disk(100);
            seq_before_volatile = gate.store.snapshot().seq();
            volatile_req_a = make_req(&gate, "vol-a", b"vol-key-a", b"body-a", place, vec![], 500);
            volatile_req_b = make_req(&gate, "vol-b", b"vol-key-b", b"body-b", place, vec![], 520);
            assert!(matches!(
                gate.submit_group_write(volatile_req_a.clone()).unwrap(),
                SubmitOutcome::QueuedProvisional {
                    persisted: false,
                    ..
                }
            ));
            assert!(matches!(
                gate.submit_group_write(volatile_req_b.clone()).unwrap(),
                SubmitOutcome::QueuedProvisional {
                    persisted: false,
                    ..
                }
            ));
            assert_eq!(gate.pending_group_writes(), 2);
            // Drop without flushing -> simulates crash BEFORE Store!
        }

        // Reopen after crash before Store: zero partial roots; same-key resubmission commits cleanly.
        let committed_after_store_ids;
        let committed_seq_before_crash;
        let term_before_crash;
        {
            let mut gate = open_disk(800);
            assert_eq!(
                gate.store.snapshot().seq(),
                seq_before_volatile,
                "crash before Store must leave ZERO partial roots"
            );
            assert!(
                gate.store
                    .snapshot()
                    .get(&RowKey::new(
                        core_memory::TABLE_ENTITY,
                        b"vol-key-a".to_vec()
                    ))
                    .is_none()
            );
            assert!(
                gate.lookup_recovered_slot(&volatile_req_a.logical_write_id)
                    .is_none()
            );

            // Same-key resubmission succeeds cleanly.
            assert!(matches!(
                gate.submit_group_write(volatile_req_a.clone()).unwrap(),
                SubmitOutcome::QueuedProvisional {
                    persisted: false,
                    ..
                }
            ));
            assert!(matches!(
                gate.submit_group_write(volatile_req_b.clone()).unwrap(),
                SubmitOutcome::QueuedProvisional {
                    persisted: false,
                    ..
                }
            ));
            let flushed = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(1050))
                .expect("resubmitted batch commits");
            assert_eq!(flushed.outcomes.len(), 2);
            assert_eq!(
                gate.pending_archival_batches(),
                1,
                "FastPq batch awaits archival SLH-DSA"
            );
            committed_seq_before_crash = flushed.committed_seq.expect("committed seq");
            term_before_crash = gate.group_commit_term();
            committed_after_store_ids = vec![
                volatile_req_a.logical_write_id,
                volatile_req_b.logical_write_id,
            ];
            // Do NOT acknowledge slots and drop Gate -> simulates crash AFTER Store BEFORE ACK!
        }

        // 1b. Reopen after crash AFTER Store BEFORE ACK: recovery index restores unacked committed
        //     outcomes AND pending archival batch; replay yields ONE committed result per logical ID.
        {
            let mut gate = open_disk(1200);
            assert!(
                gate.group_commit_term() > term_before_crash,
                "restart must advance writer term/cut"
            );
            assert_eq!(
                gate.unacknowledged_committed_slots().len(),
                2,
                "unacknowledged committed slots recovered by stable request ID"
            );
            assert_eq!(
                gate.pending_archival_batches(),
                1,
                "unsealed FastPq archival batch recovered across restart"
            );
            let seq_before_replay = gate.store.snapshot().seq();
            for req in [&volatile_req_a, &volatile_req_b] {
                match gate
                    .submit_group_write(req.clone())
                    .expect("idempotent replay")
                {
                    SubmitOutcome::AlreadyCommitted(rec) => {
                        assert_eq!(rec.seq, committed_seq_before_crash);
                        assert!(!rec.acknowledged);
                    }
                    other => panic!(
                        "replay after crash-before-ACK must recover committed slot, got {other:?}"
                    ),
                }
            }
            assert_eq!(
                gate.store.snapshot().seq(),
                seq_before_replay,
                "replaying recovered logical IDs must NOT write duplicate commits"
            );
            for req in [&volatile_req_a, &volatile_req_b] {
                assert!(gate.acknowledge_committed_slot(&req.logical_write_id));
            }
            assert!(gate.unacknowledged_committed_slots().is_empty());
            for lid in &committed_after_store_ids {
                assert!(gate.lookup_recovered_slot(lid).is_some());
            }

            // Mandatory CL-4=A barrier seals the recovered FastPq batch with SLH-DSA-SHA2-256s.
            let barrier = gate
                .publish_push_release_barrier(at(1250))
                .expect("CL-4=A barrier seals archival SLH-DSA");
            assert_eq!(barrier.archival_flushed, 1);
            assert_eq!(gate.pending_archival_batches(), 0);
            let archival = gate
                .archival_seal_for_batch(1)
                .expect("archival SLH-DSA signature persisted");
            assert_eq!(archival.head.suite, core_secret::DualSuite::Ed25519SlhDsa);

            // =================================================================
            // Part 2: Stale authority rejection between enqueue and flush
            // =================================================================
            let p2 = core_people::PersonId::of(&[b"delegate-p19"]);
            let give = core_grant::fold::Give {
                holder: Holder::person(p2),
                role: None,
                powers: [core_decls::grant::powers::READ].into(),
                reach: Reach::Vault,
                kind: GrantKind::Delegate {
                    ends: Moment(2_100),
                },
                line_maxima: Default::default(),
                widens: None,
            };
            let key = gate.signing_key.expect("owner key");
            let pubkey = gate.keystore.public(&key).expect("pubkey");
            let vault = gate.folded.vault.vault().expect("rooted");
            let view = gate.store.snapshot();
            let mut sseq = core_vault::log::signer_seq(&view, &pubkey).map_or(0, |s| s.last);
            let mut parents = core_vault::log::heads(&view);
            parents.sort();
            let admit_act = {
                sseq += 1;
                let a = core_people::acts::Admitted {
                    person: p2,
                    kind: core_people::PersonKind::Human,
                    invitation: None,
                    rooting: false,
                    first: false,
                };
                core_vault::SignedAct::sign(
                    core_vault::ActBody {
                        vault: Some(vault),
                        kind: core_people::acts::KIND_PERSON_ADMITTED,
                        payload: postcard::to_allocvec(&a).unwrap(),
                        signer: pubkey,
                        seq: sseq,
                        parents: parents.clone(),
                        at: Moment(1_900),
                        actor: None,
                    },
                    &gate.keystore,
                    &key,
                )
                .unwrap()
            };
            let give_act = {
                sseq += 1;
                core_vault::SignedAct::sign(
                    core_vault::ActBody {
                        vault: Some(vault),
                        kind: core_grant::fold::act_kinds::GIVE,
                        payload: core_grant::fold::payload(&give),
                        signer: pubkey,
                        seq: sseq,
                        parents: vec![admit_act.id()],
                        at: Moment(1_900),
                        actor: None,
                    },
                    &gate.keystore,
                    &key,
                )
                .unwrap()
            };
            let grant_id = core_grant::GrantId::of(&[&give_act.id().0.to_stored()]);
            let owner_holder = Holder::person(gate.folded.people.first_person().unwrap());
            let mut grant_plan = CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-give-delegate"]),
                    verb: Name::new("grant.give"),
                    actor: owner_holder,
                    for_whom: owner_holder,
                    place: core_vault::log::log_place(),
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: vec![admit_act, give_act],
                arrived: Vec::new(),
                batch: Batch::new(),
                clear: Vec::new(),
                keep_answer: None,
            };
            grant_plan.header.actor = owner_holder;
            commit_at(&mut gate, grant_plan, at(1_900)).expect("delegate grant lands");

            // Enqueue under delegate grant BEFORE expiry (t=2000 < 2100), flush AFTER expiry (t=2250 >= 2100).
            let stale_req = make_req(
                &gate,
                "stale-auth",
                b"stale-auth-key",
                b"should-not-land",
                place,
                vec![grant_id.0],
                2_000,
            );
            assert!(matches!(
                gate.submit_group_write(stale_req).unwrap(),
                SubmitOutcome::QueuedProvisional {
                    persisted: false,
                    ..
                }
            ));
            let stale_flush = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(2_250))
                .expect("flush returns refusal outcome cleanly");
            assert_eq!(stale_flush.outcomes.len(), 1);
            assert!(!stale_flush.outcomes[0].persisted);
            assert!(matches!(
                &stale_flush.outcomes[0].status,
                SlotOutcomeStatus::AuthorityRefused { refusal } if refusal.word == crate::words::POWER_ENDED
            ));
            assert!(
                gate.store
                    .snapshot()
                    .get(&RowKey::new(
                        core_memory::TABLE_ENTITY,
                        b"stale-auth-key".to_vec()
                    ))
                    .is_none(),
                "stale authority write must NEVER land"
            );

            // =================================================================
            // Part 3: Suite flip (FastPq -> DualSlhDsa) advancing policy_revision
            // =================================================================
            assert_eq!(gate.group_commit_policy_revision(), 1);
            set_vault_setting(
                &mut gate,
                &keys::RECEIPT_SUITE,
                SettingValue::Text("dual_slh_dsa".into()),
                2_500,
            );
            assert_eq!(
                gate.group_commit_policy_revision(),
                2,
                "suite flip advances policy_revision cleanly"
            );
            let rev2_req = make_req(
                &gate,
                "rev2-slh",
                b"rev2-key",
                b"slh-dsa-body",
                place,
                vec![],
                2_600,
            );
            assert!(matches!(
                gate.submit_group_write(rev2_req).unwrap(),
                SubmitOutcome::QueuedProvisional {
                    persisted: false,
                    ..
                }
            ));
            let rev2_flush = gate
                .flush_group_commit(FlushReason::WindowElapsed, at(2_850))
                .expect("rev2 SLH-DSA batch commits");
            assert_eq!(
                gate.pending_archival_batches(),
                0,
                "DualSlhDsa seals on hot path"
            );
            let rev2_receipt = match &rev2_flush.outcomes[0].status {
                SlotOutcomeStatus::Committed {
                    receipt,
                    proof_status:
                        crate::commit::ProofStatus::GroupBatchV2DualSlhDsa {
                            policy_revision: 2, ..
                        },
                    ..
                } => receipt.clone(),
                other => panic!("expected GroupBatchV2DualSlhDsa at rev 2, got {other:?}"),
            };

            // Verify BOTH historical rev-1 (FastPq) and rev-2 (DualSlhDsa) receipts cleanly!
            let pins = gate.trusted_pin_directory();
            let view = gate.store.snapshot();
            let vault_id = gate.standing().vault;
            let rev1_receipt = gate
                .lookup_recovered_slot(&volatile_req_a.logical_write_id)
                .unwrap()
                .receipt
                .clone();
            assert_eq!(
                verify_view_receipt_proof(
                    &view,
                    &rev1_receipt,
                    &pins,
                    gate.group_policy_history(),
                    vault_id,
                    false,
                    false,
                    &|_| true,
                    &|_| false,
                ),
                MixedReceiptVerdict::BatchV2Dual {
                    suite: core_secret::DualSuite::Ed25519MlDsa87,
                    policy_revision: 1,
                    all_places_here: true,
                }
            );
            assert_eq!(
                verify_view_receipt_proof(
                    &view,
                    &rev2_receipt,
                    &pins,
                    gate.group_policy_history(),
                    vault_id,
                    false,
                    false,
                    &|_| true,
                    &|_| false,
                ),
                MixedReceiptVerdict::BatchV2Dual {
                    suite: core_secret::DualSuite::Ed25519SlhDsa,
                    policy_revision: 2,
                    all_places_here: true,
                }
            );
            // No silent downgrade: rev 2 history rejects FastPq (Ed25519MlDsa87).
            assert!(
                !gate
                    .group_policy_history()
                    .allows(2, core_secret::DualSuite::Ed25519MlDsa87)
            );
        }

        // =====================================================================
        // Part 4: Replica proofs, mid-delivery crash, compaction retention vs
        //         explicit unavailability, and erasure derivative scrubbing
        // =====================================================================
        let rep_dir = tempfile::tempdir().unwrap();
        let (_owner, mut rep_gate, peer_id) = pair_on_disk(rep_dir.path());
        crate::commit::p19_tests::enroll_machine_pq_pins(&mut rep_gate, 100);
        let rep_place = vault_place();

        let r1 = make_req(
            &rep_gate,
            "rep-1",
            b"rep-k1",
            b"rep-v1",
            rep_place,
            vec![],
            5_000,
        );
        let r2 = make_req(
            &rep_gate,
            "rep-2",
            b"rep-k2",
            b"rep-v2",
            rep_place,
            vec![],
            5_050,
        );
        rep_gate.submit_group_write(r1.clone()).unwrap();
        rep_gate.submit_group_write(r2.clone()).unwrap();
        let rep_flush = rep_gate
            .flush_group_commit(FlushReason::WindowElapsed, at(5_250))
            .expect("replica batch commits");
        let rep_r1 = match &rep_flush.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected committed receipt, got {other:?}"),
        };
        let rep_r2 = match &rep_flush.outcomes[1].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected committed receipt, got {other:?}"),
        };
        assert_eq!(rep_gate.pending_archival_batches(), 1);

        // Enforce CL-4=A barrier before peer delivery (`outgoing_after_barrier`).
        let mut out_interrupted = rep_gate
            .outgoing_after_barrier(peer_id, at(5_300), None, None)
            .expect("CL-4=A barrier seals archival SLH-DSA before peer hand-over");
        assert_eq!(rep_gate.pending_archival_batches(), 0);
        // Simulate crash midway through peer delivery: take 1 slice and drop without acknowledging base.
        let first_slice = out_interrupted
            .next_part(&rep_gate, at(5_300), 1)
            .expect("first slice emits");
        assert!(!first_slice.is_empty());
        drop(out_interrupted);

        // Reopen outgoing from same base after mid-delivery crash: delivers cleanly & idempotently!
        let mut out_resumed = rep_gate
            .outgoing(peer_id, at(5_310), None, None)
            .expect("resumed outgoing opens");
        let mut delivered_units = Vec::new();
        while !out_resumed.finished() {
            delivered_units.extend(out_resumed.next_part(&rep_gate, at(5_310), 4).unwrap());
        }
        assert!(!delivered_units.is_empty());

        // Project & verify ReplicaProofPackage carrying authorized place openings + checkpoint deps + archival seal!
        let pkg = out_resumed
            .replica_proof_package(&rep_gate, &rep_r1.id)
            .expect("replica proof package builds");
        assert!(pkg.checkpoint.archival_sealed);
        assert!(pkg.checkpoint.archival_batch.is_some());
        assert_eq!(pkg.checkpoint.policy_revision, 1);
        let rep_pins = rep_gate.trusted_pin_directory();
        let pkg_verdict = super::Outgoing::verify_replica_proof_package(
            &pkg,
            &rep_pins,
            rep_gate.group_policy_history(),
            &|pl| *pl == rep_place,
        );
        assert_eq!(
            pkg_verdict,
            MixedReceiptVerdict::BatchV2Dual {
                suite: core_secret::DualSuite::Ed25519MlDsa87,
                policy_revision: 1,
                all_places_here: true,
            }
        );

        // Injecting an unauthorized place opening MUST be refused.
        let unauth_place = Place::whole_world(Id::of(p, &[b"unauth-world"]));
        let mut forged_pkg = pkg.clone();
        if let ReplicaProofAvailability::Available {
            stored_proof: StoredReceiptProof::GroupBatchV2(ref mut rec),
            ..
        } = forged_pkg.availability
        {
            rec.proof.authorized_openings.push(AuthorizedPlaceOpening {
                place: unauth_place,
                opening: PlaceOpening {
                    receipt: rep_r1.id,
                    salt: [7u8; 32],
                },
            });
            rec.proof.authorized_openings.sort_by_key(|o| o.place);
        }
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &forged_pkg,
                &rep_pins,
                rep_gate.group_policy_history(),
                &|pl| *pl == rep_place,
            ),
            MixedReceiptVerdict::Refused,
            "unauthorized place opening must be refused"
        );

        // Compaction under default `retain_with_compaction` retains proofs intact!
        rep_gate.writer.handle.compact().unwrap();
        assert_eq!(
            rep_gate
                .compact_group_proofs_under_policy(rep_gate.store.snapshot().seq() + 1, at(5_400))
                .expect("retain_with_compaction retains"),
            0
        );
        let out_after_retain = rep_gate.outgoing(peer_id, at(5_410), None, None).unwrap();
        let retained_pkg = out_after_retain
            .replica_proof_package(&rep_gate, &rep_r1.id)
            .expect("proof retained through compaction");
        assert!(
            super::Outgoing::verify_replica_proof_package(
                &retained_pkg,
                &rep_pins,
                rep_gate.group_policy_history(),
                &|pl| *pl == rep_place,
            )
            .is_dual_verified()
        );

        // Erasure hygiene: scrubbing erased derivatives removes TABLE_RECEIPT_PLACE_OPENING for
        // the erased row's place and omits scrubbed openings from replica projection.
        let erased_key = RowKey::new(core_memory::TABLE_ENTITY, b"rep-k2".to_vec());
        let scrubbed = crate::tick::peer_receipt_lines::scrub_erased_derivatives(
            &mut rep_gate,
            &[erased_key],
            at(5_500),
        )
        .expect("erasure scrubbing succeeds");
        assert!(scrubbed >= 1, "scrubbed erased place opening derivative");
        assert!(rep_gate.is_place_erased_for_receipt(&rep_r2.id, &rep_place));
        assert!(
            rep_gate
                .store
                .snapshot()
                .scan(&TABLE_RECEIPT_PLACE_OPENING, &rep_r2.id.0.to_stored())
                .is_empty(),
            "erased row's place opening deleted from Store"
        );
        let out_after_erase = rep_gate.outgoing(peer_id, at(5_510), None, None).unwrap();
        let scrubbed_pkg = out_after_erase
            .replica_proof_package(&rep_gate, &rep_r2.id)
            .expect("package still projects cleanly");
        if let ReplicaProofAvailability::Available {
            authorized_openings,
            ..
        } = &scrubbed_pkg.availability
        {
            assert!(
                authorized_openings.is_empty(),
                "scrubbed place opening must never leak to replicas"
            );
        } else {
            panic!("expected Available with scrubbed openings");
        }

        // Compaction under `explicit_unavailable` reports explicit unavailability (NEVER fakes verification!).
        set_vault_setting(
            &mut rep_gate,
            &keys::RECEIPT_RETENTION,
            SettingValue::Text("explicit_unavailable".into()),
            5_600,
        );
        let cut_seq = rep_gate.store.snapshot().seq() + 1;
        let pruned = rep_gate
            .compact_group_proofs_under_policy(cut_seq, at(5_610))
            .expect("explicit_unavailable compaction prunes old proofs");
        assert!(pruned >= 1);
        assert_eq!(
            rep_gate.is_proof_explicitly_unavailable(&rep_r1.id),
            Some(cut_seq)
        );
        let out_unavail = rep_gate.outgoing(peer_id, at(5_620), None, None).unwrap();
        let unavail_pkg = out_unavail
            .replica_proof_package(&rep_gate, &rep_r1.id)
            .expect("explicit unavailable package");
        assert!(matches!(
            unavail_pkg.availability,
            ReplicaProofAvailability::ExplicitlyUnavailable {
                compacted_before_seq,
                ..
            } if compacted_before_seq == cut_seq
        ));
        let unavail_verdict = super::Outgoing::verify_replica_proof_package(
            &unavail_pkg,
            &rep_pins,
            rep_gate.group_policy_history(),
            &|pl| *pl == rep_place,
        );
        assert_eq!(
            unavail_verdict,
            MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingBatchHead)
        );
        assert!(
            !unavail_verdict.is_dual_verified(),
            "explicitly unavailable proof must NEVER silently fake verification"
        );

        // =====================================================================
        // Part 5: Comparison metrics (p50/p95 queue delay, bytes/write, signer
        //         count) against direct receipts on identical inputs
        // =====================================================================
        let mut group_gate = OpenArgs::new(
            StoreAt::InMemory,
            core_secret::Keystore::in_memory(),
            at(100),
        )
        .start(Start::OwnersKey)
        .first_person("owner")
        .open()
        .unwrap();
        crate::commit::p19_tests::enroll_machine_pq_pins(&mut group_gate, 101);
        let mut direct_gate = OpenArgs::new(
            StoreAt::InMemory,
            core_secret::Keystore::in_memory(),
            at(100),
        )
        .start(Start::OwnersKey)
        .first_person("owner")
        .open()
        .unwrap();
        crate::commit::p19_tests::enroll_machine_pq_pins(&mut direct_gate, 101);
        set_vault_setting(
            &mut direct_gate,
            &keys::DATA_COMMIT_WINDOW_MS,
            SettingValue::Int(0),
            200,
        );

        let workload_n = 12u64;
        for i in 0..workload_n {
            let ms = 10_000 + i * 20; // 12 writes across 220ms -> 1 group window!
            let tag = format!("cmp-{i}");
            let key = format!("cmp-key-{i}");
            let body = format!("cmp-payload-{i:04}");
            let greq = make_req(
                &group_gate,
                &tag,
                key.as_bytes(),
                body.as_bytes(),
                place,
                vec![],
                ms,
            );
            let dreq = make_req(
                &direct_gate,
                &tag,
                key.as_bytes(),
                body.as_bytes(),
                place,
                vec![],
                ms,
            );
            group_gate.submit_group_write(greq).unwrap();
            direct_gate.submit_group_write(dreq).unwrap();
        }
        group_gate
            .flush_group_commit(FlushReason::WindowElapsed, at(10_250))
            .unwrap();

        let g_sum = group_gate.group_commit_telemetry().group_summary();
        let d_sum = direct_gate.group_commit_telemetry().direct_summary();
        assert_eq!(g_sum.write_count, workload_n);
        assert_eq!(d_sum.write_count, workload_n);
        assert_eq!(
            g_sum.signer_count, 1,
            "group commit uses ONE batch root signature"
        );
        assert_eq!(
            d_sum.signer_count, workload_n,
            "direct receipts sign once per write"
        );
        assert!(g_sum.signer_count < d_sum.signer_count);
        assert!(g_sum.p50_queue_delay_ms > 0 && g_sum.p50_queue_delay_ms <= 250);
        assert!(
            g_sum.p95_queue_delay_ms >= g_sum.p50_queue_delay_ms && g_sum.p95_queue_delay_ms <= 250
        );
        assert_eq!(d_sum.p50_queue_delay_ms, 0);
        assert_eq!(d_sum.p95_queue_delay_ms, 0);
        assert!(g_sum.bytes_per_write > 0.0 && d_sum.bytes_per_write > 0.0);
        let _ = BatchPolicyHistory::default();
    }

    #[test]
    fn p19_erasure_scrubs_signature_openings_travelling_lines_and_survives_restart() {
        use crate::commit::{
            GroupWriteRequest, MixedReceiptVerdict, PlaceOpening, ReceiptLine,
            ReplicaProofAvailability, SlotOutcomeStatus, StoredReceiptProof,
            TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE, WriteClass, commit_at,
            decode_stored_receipt_proof, encode_stored_receipt_proof, read_stored_receipt_proof,
        };
        use crate::open::{OpenArgs, StoreAt, vault_place};
        use crate::types::{ActHeader, CallId, CommitPlan, Origin, ReceiptEnd, Times};
        use core_base::fingerprint::{Id, Purpose};
        use core_decls::grant::Holder;
        use core_rows::scope::Place;
        use core_rows::store::{Expected, Row, View};

        let p = Purpose::new("test.gate.p19.erasure_scrub");
        let at = |ms: u64| Times {
            authority: Moment(ms),
            recording: Moment(ms),
        };
        let disk = tempfile::tempdir().unwrap();
        let data_dir = disk.path().join("data");
        let keys_dir = disk.path().join("keys");

        let (_owner, mut gate, peer_id) =
            pair_on_disk_with_keys(&data_dir, &keys_dir, Reach::Vault);
        crate::commit::p19_tests::enroll_machine_pq_pins(&mut gate, 100);

        let place_keep = vault_place();
        let place_erase = Place::whole_world(Id::of(p, &[b"world-erase"]));
        let key_keep = RowKey::new(core_memory::TABLE_ENTITY, b"erasure-keep-row".to_vec());
        let key_erase = RowKey::new(core_memory::TABLE_ENTITY, b"erasure-drop-row".to_vec());

        // Write ONE group-commit slot touching BOTH `place_keep` and `place_erase`.
        let actor = Holder::machine(gate.machine);
        let multi_batch = Batch::new()
            .expect(key_keep.clone(), Expected::Absent)
            .put(Draft::new(
                key_keep.clone(),
                core_memory::KIND_CONTACT,
                place_keep,
                b"keep-body".to_vec(),
            ))
            .expect(key_erase.clone(), Expected::Absent)
            .put(Draft::new(
                key_erase.clone(),
                core_memory::KIND_CONTACT,
                place_erase,
                b"erase-body".to_vec(),
            ));
        let multi_req = GroupWriteRequest {
            logical_write_id: Id::of(p, &[b"multi-place-logical"]),
            request_digest: Id::of(p, &[b"multi-place-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-erase-multi"]),
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place: place_keep,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: multi_batch,
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(1000),
            payload_commitment: None,
        };

        // Also include a second slot to test legacy embedded-opening scrubbing on TABLE_RECEIPT_SIGNATURE.
        let key_legacy_erase =
            RowKey::new(core_memory::TABLE_ENTITY, b"legacy-sig-erase-row".to_vec());
        let legacy_req = GroupWriteRequest {
            logical_write_id: Id::of(p, &[b"legacy-logical"]),
            request_digest: Id::of(p, &[b"legacy-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-erase-legacy"]),
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place: place_erase,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: Batch::new()
                    .expect(key_legacy_erase.clone(), Expected::Absent)
                    .put(Draft::new(
                        key_legacy_erase.clone(),
                        core_memory::KIND_CONTACT,
                        place_erase,
                        b"legacy-erase-body".to_vec(),
                    )),
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(1020),
            payload_commitment: None,
        };

        gate.submit_group_write(multi_req).unwrap();
        gate.submit_group_write(legacy_req).unwrap();
        let flush = gate
            .publish_push_release_barrier(at(1250))
            .expect("multi-place batch flushes with archival seal");
        let receipt = match &flush.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected Committed slot 0, got {other:?}"),
        };
        let legacy_receipt = match &flush.outcomes[1].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected Committed slot 1, got {other:?}"),
        };

        // 1. TABLE_RECEIPT_SIGNATURE carries ZERO embedded place openings or 32-byte salts.
        {
            let view = gate.store.snapshot();
            let sig_row = view
                .get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0))
                .expect("signature row present");
            let raw_proof = decode_stored_receipt_proof(&sig_row.body).expect("decodes");
            match raw_proof {
                StoredReceiptProof::GroupBatchV2(record) => {
                    assert!(
                        record.proof.authorized_openings.is_empty(),
                        "TABLE_RECEIPT_SIGNATURE must carry ZERO embedded authorized_openings"
                    );
                }
                other => panic!("expected GroupBatchV2, got {other:?}"),
            }
            let openings: Vec<(Place, PlaceOpening)> = view
                .scan(&TABLE_RECEIPT_PLACE_OPENING, &receipt.id.0.to_stored())
                .into_iter()
                .map(|(_, r)| (r.place, r.read_in_form::<PlaceOpening>().unwrap()))
                .collect();
            assert_eq!(openings.len(), 2, "two per-place opening rows exist");
            for (_, op) in &openings {
                assert!(
                    !sig_row.body.windows(32).any(|w| w == op.salt),
                    "TABLE_RECEIPT_SIGNATURE body must NEVER contain any 32-byte opening salt"
                );
            }
            // Hydrated proof has both openings prior to erasure.
            let hydrated = read_stored_receipt_proof(&view, &receipt.id).unwrap();
            if let StoredReceiptProof::GroupBatchV2(rec) = hydrated {
                assert_eq!(rec.proof.authorized_openings.len(), 2);
            } else {
                panic!("expected GroupBatchV2");
            }

            // Simulate a legacy TABLE_RECEIPT_SIGNATURE row on `legacy_receipt` that still had
            // an embedded AuthorizedPlaceOpening for `place_erase` inside its body.
            let legacy_sig_key = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, legacy_receipt.id.0);
            let legacy_sig_row = view.get(&legacy_sig_key).unwrap();
            let legacy_hydrated = read_stored_receipt_proof(&view, &legacy_receipt.id).unwrap();
            let legacy_embedded_bytes = encode_stored_receipt_proof(&legacy_hydrated).unwrap();
            drop(view);
            let committed = gate
                .writer
                .handle
                .apply(Change {
                    expects: Vec::new(),
                    ops: vec![core_rows::store::Op::Put {
                        key: legacy_sig_key,
                        row: Row::new(
                            legacy_sig_row.kind,
                            legacy_sig_row.place,
                            legacy_sig_row.stamp,
                            legacy_embedded_bytes,
                        ),
                    }],
                })
                .unwrap();
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        }

        // 2. Erase `key_erase` via a real Mark::Erased commit (exercises scrub_erased_receipt_openings)
        //    and scrub `key_legacy_erase` via `scrub_erased_derivatives`.
        let erase_mark = core_memory::Mark::Erased {
            at: Moment(2000),
            case: key_erase.clone(),
            stage: core_memory::PresenceState::ErasedCompleteOnMachine,
            detail: None,
            kind: Some(core_memory::KIND_CONTACT),
        };
        let erase_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-erase-key-erase"]),
                verb: Name::new("memory.erase"),
                actor,
                for_whom: actor,
                place: place_erase,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch: Batch::new()
                .put(Draft::of(
                    core_memory::mark_key_of(&key_erase),
                    core_memory::shapes::KIND_ERASE_MARK,
                    place_erase,
                    &erase_mark,
                ))
                .delete(key_erase.clone()),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(&mut gate, erase_plan, at(2000)).expect("erase commit lands");

        let legacy_scrubbed = gate
            .scrub_erased_receipt_derivatives(&[key_legacy_erase.clone()], at(2050))
            .expect("legacy scrub succeeds");
        assert!(
            legacy_scrubbed >= 3,
            "deleted opening, travelling line, and re-encoded legacy sig"
        );

        // Verify legacy TABLE_RECEIPT_SIGNATURE was scrubbed of its embedded erased opening.
        {
            let view = gate.store.snapshot();
            let lsig = view
                .get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, legacy_receipt.id.0))
                .expect("legacy sig row still present");
            if let StoredReceiptProof::GroupBatchV2(rec) =
                decode_stored_receipt_proof(&lsig.body).unwrap()
            {
                assert!(
                    rec.proof.authorized_openings.is_empty(),
                    "legacy embedded erased opening must be scrubbed from TABLE_RECEIPT_SIGNATURE"
                );
            } else {
                panic!("expected GroupBatchV2");
            }
            assert!(
                view.scan(
                    &crate::kinds::TABLE_RECEIPT_LINE,
                    &legacy_receipt.id.0.to_stored()
                )
                .is_empty(),
                "travelling TABLE_RECEIPT_LINE for legacy erased row deleted"
            );
        }

        // Helper verifying all post-erasure invariants BOTH before and after restart.
        let verify_erased_state = |g: &Gate, label: &str| {
            let view = g.store.snapshot();
            assert!(
                g.is_place_erased_for_receipt(&receipt.id, &place_erase),
                "{label}: erased place must be recorded"
            );
            assert!(
                !g.is_place_erased_for_receipt(&receipt.id, &place_keep),
                "{label}: non-erased place must stay intact"
            );
            let opening_places: Vec<Place> = view
                .scan(&TABLE_RECEIPT_PLACE_OPENING, &receipt.id.0.to_stored())
                .into_iter()
                .map(|(_, r)| r.place)
                .collect();
            assert_eq!(
                opening_places,
                vec![place_keep],
                "{label}: only non-erased place opening remains"
            );
            let travelling_keys: Vec<RowKey> = view
                .scan(&crate::kinds::TABLE_RECEIPT_LINE, &receipt.id.0.to_stored())
                .into_iter()
                .filter_map(|(_, r)| r.read::<ReceiptLine>().map(|l| l.key))
                .collect();
            assert_eq!(
                travelling_keys,
                vec![key_keep.clone()],
                "{label}: travelling TABLE_RECEIPT_LINE must delete erased key and retain kept key"
            );
            let hydrated =
                read_stored_receipt_proof(&view, &receipt.id).expect("stored proof still readable");
            if let StoredReceiptProof::GroupBatchV2(rec) = hydrated {
                assert_eq!(rec.proof.authorized_openings.len(), 1);
                assert_eq!(rec.proof.authorized_openings[0].place, place_keep);
            } else {
                panic!("{label}: expected GroupBatchV2");
            }
            let out = g.outgoing(peer_id, at(2200), None, None).unwrap();
            let pkg = out
                .replica_proof_package(g, &receipt.id)
                .expect("replica proof package projects");
            assert_eq!(
                pkg.receipt.changed,
                vec![key_keep.clone()],
                "{label}: replica package receipt.changed must omit erased key"
            );
            match &pkg.availability {
                ReplicaProofAvailability::Available {
                    authorized_openings,
                    travelling_lines,
                    ..
                } => {
                    assert_eq!(authorized_openings.len(), 1);
                    assert_eq!(authorized_openings[0].place, place_keep);
                    assert_eq!(travelling_lines.len(), 1);
                    assert_eq!(travelling_lines[0].1.key, key_keep);
                }
                other => panic!("{label}: expected Available, got {other:?}"),
            }
            let pins = g.trusted_pin_directory();
            let verdict = super::Outgoing::verify_replica_proof_package(
                &pkg,
                &pins,
                g.group_policy_history(),
                &|_| true,
            );
            assert_eq!(
                verdict,
                MixedReceiptVerdict::BatchV2Dual {
                    suite: core_secret::DualSuite::Ed25519MlDsa87,
                    policy_revision: 1,
                    all_places_here: false,
                },
                "{label}: verify_replica_proof_package must remain valid for remaining non-erased place"
            );
        };

        // 3. Verify BEFORE restart.
        verify_erased_state(&gate, "before-restart");
        drop(gate);

        // 4. Reopen from disk and verify AFTER restart.
        let ks_reopened = core_secret::Keystore::open(&keys_dir).expect("reopen keystore");
        let reopened = crate::open::OpenRequest::from(OpenArgs::new(
            StoreAt::Folder(data_dir),
            ks_reopened,
            at(3000),
        ))
        .line_raise_allowed(true)
        .open()
        .expect("gate reopens cleanly");
        verify_erased_state(&reopened, "after-restart");
    }

    #[test]
    fn p19_replica_proof_package_enforces_peer_admission_narrows_changed_and_verifies_archival_slh_dsa()
     {
        use crate::commit::{
            FlushReason, GroupWriteRequest, MixedReceiptVerdict, PendingProofReason,
            ReplicaProofAvailability, SlotOutcomeStatus, StoredReceiptProof,
            TABLE_RECEIPT_SIGNATURE, UnreceiptedReason, WriteClass, commit_at,
        };
        use crate::open::vault_place;
        use crate::tables::keys;
        use crate::types::{ActHeader, CallId, CommitPlan, Origin, ReceiptEnd, Times};
        use core_base::fingerprint::{Id, Purpose};
        use core_decls::grant::Holder;
        use core_decls::setting::Value as SettingValue;
        use core_rows::scope::{Axis, Place};
        use core_rows::store::{Expected, Op, Row, View};
        use core_setting::SettingPlace;

        let p = Purpose::new("test.gate.p19.replica_admission_archival");
        let at = |ms: u64| Times {
            authority: Moment(ms),
            recording: Moment(ms),
        };

        // Peer B is paired ONLY for world("w1"); world("w2") is UNAUTHORIZED for peer B!
        let mut f = fixture(true, Reach::At(world("w1")));
        crate::commit::p19_tests::enroll_machine_pq_pins(&mut f.a, 100);
        let peer_b = me(&f.b);
        let place_w1 = world("w1");
        let place_w2 = world("w2");
        let place_keep = Place {
            world: place_w1.world,
            facet: Axis::One(id("facet-keep")),
            relationship: Axis::Whole,
            project: Axis::Whole,
        };
        let place_erase = Place {
            world: place_w1.world,
            facet: Axis::One(id("facet-erase")),
            relationship: Axis::Whole,
            project: Axis::Whole,
        };
        let actor = Holder::machine(f.a.machine);

        // (a1) Unauthorized receipt.place (`place_w2`): unauthorized peer MUST receive None!
        let unauth_only_key = RowKey::new(core_memory::TABLE_ENTITY, b"unauth-only-k".to_vec());
        let unauth_req = GroupWriteRequest {
            logical_write_id: Id::of(p, &[b"unauth-logical"]),
            request_digest: Id::of(p, &[b"unauth-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-unauth-place-call"]),
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place: place_w2,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: Batch::new()
                    .expect(unauth_only_key.clone(), Expected::Absent)
                    .put(Draft::new(
                        unauth_only_key,
                        core_memory::KIND_CONTACT,
                        place_w2,
                        b"secret-w2".to_vec(),
                    )),
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(500),
            payload_commitment: None,
        };
        f.a.submit_group_write(unauth_req).unwrap();
        let unauth_flush = f.a.publish_push_release_barrier(at(600)).unwrap();
        let unauth_receipt = match &unauth_flush.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected Committed, got {other:?}"),
        };
        let out_check = f.a.outgoing(peer_b, at(610), None, None).unwrap();
        assert!(
            out_check
                .replica_proof_package(&f.a, &unauth_receipt.id)
                .is_none(),
            "unauthorized peer MUST get None for receipt at unauthorized place"
        );

        // (a2) Admitted receipt.place (`place_w1`) writing across:
        //      - `key_keep` at `place_keep` (authorized, non-erased)
        //      - `key_erase` at `place_erase` (authorized, later erased)
        //      - `key_unauth` at `place_w2` (UNAUTHORIZED for peer B)
        //      - plus local `TABLE_CALL` row whose line sits in `TABLE_RECEIPT_LINE_HERE`!
        let key_keep = RowKey::new(core_memory::TABLE_ENTITY, b"mixed-keep-k".to_vec());
        let key_erase = RowKey::new(core_memory::TABLE_ENTITY, b"mixed-erase-k".to_vec());
        let key_unauth = RowKey::new(core_memory::TABLE_ENTITY, b"mixed-unauth-k".to_vec());
        let mixed_req = GroupWriteRequest {
            logical_write_id: Id::of(p, &[b"mixed-logical"]),
            request_digest: Id::of(p, &[b"mixed-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-mixed-narrow-call"]),
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place: place_w1,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: Batch::new()
                    .expect(key_keep.clone(), Expected::Absent)
                    .put(Draft::new(
                        key_keep.clone(),
                        core_memory::KIND_CONTACT,
                        place_keep,
                        b"keep".to_vec(),
                    ))
                    .expect(key_erase.clone(), Expected::Absent)
                    .put(Draft::new(
                        key_erase.clone(),
                        core_memory::KIND_CONTACT,
                        place_erase,
                        b"erase".to_vec(),
                    ))
                    .expect(key_unauth.clone(), Expected::Absent)
                    .put(Draft::new(
                        key_unauth.clone(),
                        core_memory::KIND_CONTACT,
                        place_w2,
                        b"unauth".to_vec(),
                    )),
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(1000),
            payload_commitment: None,
        };
        f.a.submit_group_write(mixed_req).unwrap();
        let mixed_flush = f.a.publish_push_release_barrier(at(1100)).unwrap();
        let mixed_receipt = match &mixed_flush.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected Committed, got {other:?}"),
        };
        // Confirm TABLE_RECEIPT_LINE_HERE actually holds at least one local line (e.g. gate.call).
        assert!(
            !f.a.store
                .snapshot()
                .scan(
                    &crate::kinds::TABLE_RECEIPT_LINE_HERE,
                    &mixed_receipt.id.0.to_stored()
                )
                .is_empty(),
            "receipt has local TABLE_RECEIPT_LINE_HERE entries that must NEVER leak into pkg.receipt.changed"
        );
        // Scrub `key_erase`.
        f.a.scrub_erased_receipt_derivatives(&[key_erase.clone()], at(1150))
            .expect("erasure scrub succeeds");

        let out = f.a.outgoing(peer_b, at(1200), None, None).unwrap();
        let pkg = out
            .replica_proof_package(&f.a, &mixed_receipt.id)
            .expect("peer B admitted to place_w1");
        assert_eq!(
            pkg.receipt.changed,
            vec![key_keep.clone()],
            "pkg.receipt.changed must include ONLY authorized non-erased travelling lines (excluding unauth place, TABLE_RECEIPT_LINE_HERE, and erased rows)"
        );
        assert!(!pkg.receipt.changed.contains(&key_unauth));
        assert!(!pkg.receipt.changed.contains(&key_erase));

        let pins = f.a.trusted_pin_directory();
        let admit_w1 = |pl: &Place| pl.is_inside(&place_w1);
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &pkg,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::BatchV2Dual {
                suite: core_secret::DualSuite::Ed25519MlDsa87,
                policy_revision: 1,
                all_places_here: false,
            }
        );

        // (b) Strict archival SLH-DSA & checkpoint verification in verify_replica_proof_package.
        let hot_batch = match &pkg.availability {
            ReplicaProofAvailability::Available {
                stored_proof: StoredReceiptProof::GroupBatchV2(rec),
                ..
            } => rec.batch.clone(),
            other => panic!("expected GroupBatchV2 Available, got {other:?}"),
        };
        assert_eq!(hot_batch.head.suite, core_secret::DualSuite::Ed25519MlDsa87);

        // b1. Stuffing a hot Ed25519MlDsa87 batch into checkpoint.archival_batch MUST be Refused!
        let mut stuffed_hot = pkg.clone();
        stuffed_hot.checkpoint.archival_sealed = true;
        stuffed_hot.checkpoint.archival_batch = Some(hot_batch);
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &stuffed_hot,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::Refused,
            "hot Ed25519MlDsa87 batch stuffed into archival_batch MUST be refused"
        );

        // b2. archival_sealed: true with archival_batch: None MUST be Refused!
        let mut missing_archival = pkg.clone();
        missing_archival.checkpoint.archival_sealed = true;
        missing_archival.checkpoint.archival_batch = None;
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &missing_archival,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::Refused,
            "archival_sealed: true with archival_batch: None MUST be refused"
        );

        // b3. Mismatched checkpoint.batch_seq MUST be Refused!
        let mut bad_bseq = pkg.clone();
        bad_bseq.checkpoint.batch_seq = Some(999);
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &bad_bseq,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::Refused
        );

        // b4. Mismatched checkpoint.policy_revision MUST be Refused!
        let mut bad_rev = pkg.clone();
        bad_rev.checkpoint.policy_revision += 1;
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &bad_rev,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::Refused
        );

        // b5. Mismatched checkpoint.required_suite MUST be Refused!
        let mut bad_suite = pkg.clone();
        bad_suite.checkpoint.required_suite = Some(core_secret::DualSuite::Ed25519SlhDsa);
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &bad_suite,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::Refused
        );

        // b6. Valid archival SLH-DSA batch from a DIFFERENT batch (batch_seq/merkle_root mismatch) MUST be Refused!
        let other_archival =
            f.a.archival_seal_for_batch(1)
                .cloned()
                .expect("batch 1 archival seal");
        assert_ne!(
            other_archival.head.batch_seq,
            pkg.checkpoint.batch_seq.unwrap()
        );
        let mut wrong_archival = pkg.clone();
        wrong_archival.checkpoint.archival_batch = Some(other_archival);
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &wrong_archival,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::Refused,
            "archival SLH-DSA batch from a different batch MUST be refused"
        );

        // (a3) TABLE_RECEIPT_SIGNATURE sitting at an unauthorized place returns None.
        let sig_key = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, mixed_receipt.id.0);
        let sig_row = f.a.store.snapshot().get(&sig_key).unwrap();
        let moved_sig = Row::new(sig_row.kind, place_w2, sig_row.stamp, sig_row.body);
        let committed =
            f.a.writer
                .handle
                .apply(Change {
                    expects: Vec::new(),
                    ops: vec![Op::Put {
                        key: sig_key.clone(),
                        row: moved_sig,
                    }],
                })
                .unwrap();
        std::sync::Arc::make_mut(&mut f.a.folded).store_seq = committed.seq;
        let out_moved_sig = f.a.outgoing(peer_b, at(1300), None, None).unwrap();
        assert!(
            out_moved_sig
                .replica_proof_package(&f.a, &mixed_receipt.id)
                .is_none(),
            "unauthorized TABLE_RECEIPT_SIGNATURE row MUST return None"
        );

        // (c1) Missing TABLE_RECEIPT_SIGNATURE while opt_out == false MUST report PendingUnproved(AwaitingBatchSeal),
        //      NEVER IntentionallyOptedOut / ExplicitPolicySkip!
        let committed =
            f.a.writer
                .handle
                .apply(Change {
                    expects: Vec::new(),
                    ops: vec![Op::Delete { key: sig_key }],
                })
                .unwrap();
        std::sync::Arc::make_mut(&mut f.a.folded).store_seq = committed.seq;
        let out_missing_sig = f.a.outgoing(peer_b, at(1400), None, None).unwrap();
        let pending_pkg = out_missing_sig
            .replica_proof_package(&f.a, &mixed_receipt.id)
            .expect("missing non-opt-out signature projects as pending");
        assert_eq!(
            pending_pkg.availability,
            ReplicaProofAvailability::PendingAwaitingSeal,
            "missing signature while opt_out == false must NOT be misclassified as IntentionallyOptedOut"
        );
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &pending_pkg,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::PendingUnproved(PendingProofReason::AwaitingBatchSeal)
        );

        // (c2) ReceiptEnd::Received arrival receipt MUST report ArrivalStaysLocal, NEVER ExplicitPolicySkip!
        let arrival_done = commit_at(
            &mut f.a,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-arrival-receipt"]),
                    verb: Name::new("receive.apply"),
                    actor,
                    for_whom: actor,
                    place: place_w1,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Received,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: Batch::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            at(1500),
        )
        .expect("arrival commit lands");
        let out_arrival = f.a.outgoing(peer_b, at(1510), None, None).unwrap();
        let arrival_pkg = out_arrival
            .replica_proof_package(&f.a, &arrival_done.receipt.id)
            .expect("arrival package projects honestly");
        assert_eq!(
            arrival_pkg.availability,
            ReplicaProofAvailability::ArrivalStaysLocal
        );
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &arrival_pkg,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ArrivalStaysLocal)
        );

        // (c3) Only a genuinely opted-out receipt (`opt_out == true`) reports IntentionallyOptedOut / ExplicitPolicySkip.
        let opt_batch = core_setting::set(
            &f.a.store.snapshot(),
            &f.a.tables.keys,
            &keys::RECEIPT_OPT_OUT,
            SettingPlace::Vault,
            SettingValue::Bool(true),
        )
        .unwrap();
        commit_at(
            &mut f.a,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-enable-opt-out"]),
                    verb: Name::new("setting.set"),
                    actor,
                    for_whom: actor,
                    place: vault_place(),
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: opt_batch,
                clear: Vec::new(),
                keep_answer: None,
            },
            at(1600),
        )
        .unwrap();
        let opt_key = RowKey::new(core_memory::TABLE_ENTITY, b"opted-out-k".to_vec());
        let opt_req = GroupWriteRequest {
            logical_write_id: Id::of(p, &[b"opt-out-logical"]),
            request_digest: Id::of(p, &[b"opt-out-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-opt-out-call"]),
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place: place_w1,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: Batch::new()
                    .expect(opt_key.clone(), Expected::Absent)
                    .put(Draft::new(
                        opt_key,
                        core_memory::KIND_CONTACT,
                        place_w1,
                        b"opt-body".to_vec(),
                    )),
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(1700),
            payload_commitment: None,
        };
        f.a.submit_group_write(opt_req).unwrap();
        let opt_flush =
            f.a.flush_group_commit(FlushReason::WindowElapsed, at(1950))
                .unwrap();
        let opt_receipt = match &opt_flush.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected Committed, got {other:?}"),
        };
        let out_opt = f.a.outgoing(peer_b, at(1960), None, None).unwrap();
        let opt_pkg = out_opt
            .replica_proof_package(&f.a, &opt_receipt.id)
            .expect("opted-out package projects");
        assert_eq!(
            opt_pkg.availability,
            ReplicaProofAvailability::IntentionallyOptedOut
        );
        assert_eq!(
            super::Outgoing::verify_replica_proof_package(
                &opt_pkg,
                &pins,
                f.a.group_policy_history(),
                &admit_w1,
            ),
            MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ExplicitPolicySkip)
        );
    }

    #[test]
    fn p19_erasure_scrubs_travelling_line_and_openings_while_preserving_ga26_local_audit_line() {
        use crate::commit::{
            GroupWriteRequest, MixedReceiptVerdict, ReceiptLine, ReplicaProofAvailability,
            SlotOutcomeStatus, StoredReceiptProof, TABLE_RECEIPT_PLACE_OPENING,
            TABLE_RECEIPT_SIGNATURE, WriteClass, commit_at, decode_stored_receipt_proof,
            encode_stored_receipt_proof, read_receipt, read_stored_receipt_proof, receipt_as_seen,
            scrub_erased_receipt_openings,
        };
        use crate::kinds::{
            TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL,
        };
        use crate::open::{OpenArgs, StoreAt, vault_place};
        use crate::types::{ActHeader, CallId, CommitPlan, Origin, ReceiptEnd, Times};
        use crate::view::Reader;
        use core_base::fingerprint::{Id, Purpose};
        use core_decls::grant::Holder;
        use core_rows::scope::{Place, ScopeValue, Sight, Window};
        use core_rows::store::{Expected, Row, View};

        let p = Purpose::new("test.gate.p19.ga26_erasure_local_audit");
        let at = |ms: u64| Times {
            authority: Moment(ms),
            recording: Moment(ms),
        };
        let secret_words = "the heron nests by the marsh";
        let holds_words = |bytes: &[u8]| {
            bytes
                .windows(secret_words.len())
                .any(|w| w == secret_words.as_bytes())
        };
        let disk = tempfile::tempdir().unwrap();
        let data_dir = disk.path().join("data");
        let keys_dir = disk.path().join("keys");

        let (_owner, mut gate, peer_id) =
            pair_on_disk_with_keys(&data_dir, &keys_dir, Reach::Vault);
        crate::commit::p19_tests::enroll_machine_pq_pins(&mut gate, 100);

        let place_keep = vault_place();
        let place_erase = Place::whole_world(Id::of(p, &[b"ga26-world-erase"]));
        let key_keep = RowKey::new(core_memory::TABLE_ENTITY, b"ga26-keep-row".to_vec());
        let key_erase = RowKey::new(core_memory::TABLE_ENTITY, b"ga26-erase-row".to_vec());
        let key_legacy_erase =
            RowKey::new(core_memory::TABLE_ENTITY, b"ga26-legacy-erase-row".to_vec());

        let actor = Holder::machine(gate.machine);
        let multi_batch = Batch::new()
            .expect(key_keep.clone(), Expected::Absent)
            .put(Draft::new(
                key_keep.clone(),
                core_memory::KIND_CONTACT,
                place_keep,
                b"keep-body".to_vec(),
            ))
            .expect(key_erase.clone(), Expected::Absent)
            .put(Draft::new(
                key_erase.clone(),
                core_memory::KIND_CONTACT,
                place_erase,
                secret_words.as_bytes().to_vec(),
            ));
        let multi_req = GroupWriteRequest {
            logical_write_id: Id::of(p, &[b"ga26-multi-logical"]),
            request_digest: Id::of(p, &[b"ga26-multi-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-ga26-multi"]),
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place: place_keep,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: multi_batch,
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(1000),
            payload_commitment: None,
        };

        let legacy_req = GroupWriteRequest {
            logical_write_id: Id::of(p, &[b"ga26-legacy-logical"]),
            request_digest: Id::of(p, &[b"ga26-legacy-req"]),
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"p19-ga26-legacy"]),
                    verb: Name::new("gate.page_data.put"),
                    actor,
                    for_whom: actor,
                    place: place_erase,
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                acts: Vec::new(),
                arrived: Vec::new(),
                batch: Batch::new()
                    .expect(key_legacy_erase.clone(), Expected::Absent)
                    .put(Draft::new(
                        key_legacy_erase.clone(),
                        core_memory::KIND_CONTACT,
                        place_erase,
                        secret_words.as_bytes().to_vec(),
                    )),
                clear: Vec::new(),
                keep_answer: None,
            },
            write_class: WriteClass::PageData,
            enqueued_at: at(1020),
            payload_commitment: None,
        };

        gate.submit_group_write(multi_req).unwrap();
        gate.submit_group_write(legacy_req).unwrap();
        let flush = gate
            .publish_push_release_barrier(at(1250))
            .expect("multi-place batch flushes with archival seal");
        let receipt = match &flush.outcomes[0].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected Committed slot 0, got {other:?}"),
        };
        let legacy_receipt = match &flush.outcomes[1].status {
            SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
            other => panic!("expected Committed slot 1, got {other:?}"),
        };
        let write_when = receipt.at;
        let legacy_write_when = legacy_receipt.at;
        assert!(write_when < Moment(2000), "original write precedes erase");
        assert!(
            legacy_write_when < Moment(2000),
            "legacy write precedes erase"
        );

        // Positive controls + inject a legacy embedded opening on `legacy_receipt`.
        {
            let view = gate.store.snapshot();
            assert!(
                holds_words(&view.get(&key_erase).unwrap().body),
                "control: erased row holds secret words prior to erase"
            );
            assert!(
                view.scan(&TABLE_RECEIPT_LINE_HERE, &receipt.id.0.to_stored())
                    .into_iter()
                    .filter_map(|(_, r)| r.read::<ReceiptLine>())
                    .all(|l| l.key != key_keep && l.key != key_erase),
                "control: travelling lines start outside TABLE_RECEIPT_LINE_HERE"
            );
            let legacy_sig_key = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, legacy_receipt.id.0);
            let legacy_sig_row = view.get(&legacy_sig_key).unwrap();
            let legacy_hydrated = read_stored_receipt_proof(&view, &legacy_receipt.id).unwrap();
            let legacy_embedded_bytes = encode_stored_receipt_proof(&legacy_hydrated).unwrap();
            drop(view);
            let committed = gate
                .writer
                .handle
                .apply(Change {
                    expects: Vec::new(),
                    ops: vec![core_rows::store::Op::Put {
                        key: legacy_sig_key,
                        row: Row::new(
                            legacy_sig_row.kind,
                            legacy_sig_row.place,
                            legacy_sig_row.stamp,
                            legacy_embedded_bytes,
                        ),
                    }],
                })
                .unwrap();
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        }

        // 1. Erase `key_erase` via a real Mark::Erased commit at Moment(2000).
        let erase_mark = core_memory::Mark::Erased {
            at: Moment(2000),
            case: key_erase.clone(),
            stage: core_memory::PresenceState::ErasedCompleteOnMachine,
            detail: None,
            kind: Some(core_memory::KIND_CONTACT),
        };
        let erase_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p19-ga26-erase-commit"]),
                verb: Name::new("memory.erase"),
                actor,
                for_whom: actor,
                place: place_erase,
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            acts: Vec::new(),
            arrived: Vec::new(),
            batch: Batch::new()
                .put(Draft::of(
                    core_memory::mark_key_of(&key_erase),
                    core_memory::shapes::KIND_ERASE_MARK,
                    place_erase,
                    &erase_mark,
                ))
                .delete(key_erase.clone()),
            clear: Vec::new(),
            keep_answer: None,
        };
        let erase_done = commit_at(&mut gate, erase_plan, at(2000)).expect("erase commit lands");
        assert!(
            erase_done
                .receipt
                .changed
                .iter()
                .all(|k| k.table != TABLE_RECEIPT_LINE_HERE && k.table != TABLE_RECEIPT_LINE),
            "demoted TABLE_RECEIPT_LINE_HERE rows must not enter the erase commit's receipt.changed"
        );

        // Immediately after Mark::Erased (before any scrub_erased_receipt_derivatives call):
        // travelling line & opening for `receipt` are scrubbed while local audit line is demoted
        // with its original write stamp intact.
        {
            let view = gate.store.snapshot();
            let travelling: Vec<RowKey> = view
                .scan(&TABLE_RECEIPT_LINE, &receipt.id.0.to_stored())
                .into_iter()
                .filter_map(|(_, r)| r.read::<ReceiptLine>().map(|l| l.key))
                .collect();
            assert_eq!(travelling, vec![key_keep.clone()]);
            let local_audit: Vec<(Row, ReceiptLine)> = view
                .scan(&TABLE_RECEIPT_LINE_HERE, &receipt.id.0.to_stored())
                .into_iter()
                .filter_map(|(_, r)| r.read::<ReceiptLine>().map(|l| (r, l)))
                .filter(|(_, l)| l.key == key_erase)
                .collect();
            assert_eq!(local_audit.len(), 1);
            assert_eq!(local_audit[0].0.stamp.when, write_when);
            assert_eq!(local_audit[0].0.place, place_erase);
            let local_read = read_receipt(&view, &receipt.id).expect("receipt readable");
            assert!(local_read.changed.contains(&key_keep));
            assert!(local_read.changed.contains(&key_erase));
        }

        // 2. Scrub `key_legacy_erase` via `scrub_erased_receipt_derivatives` at Moment(2050),
        //    and also scrub any derivative lines from the erase commit itself for `key_erase`.
        let legacy_scrubbed = gate
            .scrub_erased_receipt_derivatives(&[key_legacy_erase.clone()], at(2050))
            .expect("legacy derivative scrub succeeds");
        assert!(
            legacy_scrubbed >= 3,
            "deleted travelling line, opening, and re-encoded legacy sig"
        );
        let _ = gate
            .scrub_erased_receipt_derivatives(&[key_erase.clone()], at(2055))
            .expect("derivative scrub for erased key succeeds");

        // Idempotency before restart: re-running returns Ok(0) and produces empty batch/preserved
        // while still reporting the affected (ReceiptId, Place) pairs.
        assert_eq!(
            gate.scrub_erased_receipt_derivatives(&[key_erase.clone()], at(2060))
                .unwrap(),
            0,
            "repeat scrub_erased_receipt_derivatives for key_erase must be idempotent"
        );
        assert_eq!(
            gate.scrub_erased_receipt_derivatives(&[key_legacy_erase.clone()], at(2061))
                .unwrap(),
            0,
            "repeat scrub_erased_receipt_derivatives for key_legacy_erase must be idempotent"
        );
        {
            let view = gate.store.snapshot();
            let (batch, preserved, affected) = scrub_erased_receipt_openings(
                &view,
                &[key_erase.clone(), key_legacy_erase.clone()],
            );
            assert!(batch.wants.is_empty(), "idempotent scrub batch is empty");
            assert!(
                preserved.is_empty(),
                "idempotent scrub preserved_local_lines is empty"
            );
            assert!(affected.contains(&(receipt.id, place_erase)));
            assert!(affected.contains(&(legacy_receipt.id, place_erase)));
        }

        let receipt_tables = [
            TABLE_RECEIPT,
            TABLE_RECEIPT_OF_ARRIVAL,
            TABLE_RECEIPT_LINE,
            TABLE_RECEIPT_LINE_HERE,
            TABLE_RECEIPT_SIGNATURE,
            TABLE_RECEIPT_PLACE_OPENING,
        ];

        let verify_state = |g: &Gate, label: &str| {
            let view = g.store.snapshot();
            assert!(
                g.is_place_erased_for_receipt(&receipt.id, &place_erase),
                "{label}: erased place recorded for multi receipt"
            );
            assert!(
                !g.is_place_erased_for_receipt(&receipt.id, &place_keep),
                "{label}: kept place not marked erased"
            );
            assert!(
                g.is_place_erased_for_receipt(&legacy_receipt.id, &place_erase),
                "{label}: erased place recorded for legacy receipt"
            );

            // Travelling TABLE_RECEIPT_LINE omits both erased keys everywhere.
            let multi_travelling: Vec<RowKey> = view
                .scan(&TABLE_RECEIPT_LINE, &receipt.id.0.to_stored())
                .into_iter()
                .filter_map(|(_, r)| r.read::<ReceiptLine>().map(|l| l.key))
                .collect();
            assert_eq!(
                multi_travelling,
                vec![key_keep.clone()],
                "{label}: travelling TABLE_RECEIPT_LINE keeps only non-erased key"
            );
            assert!(
                view.scan(&TABLE_RECEIPT_LINE, &legacy_receipt.id.0.to_stored())
                    .is_empty(),
                "{label}: travelling TABLE_RECEIPT_LINE for legacy erased row deleted"
            );
            for (_, r) in view.scan(&TABLE_RECEIPT_LINE, b"") {
                if let Some(line) = r.read::<ReceiptLine>() {
                    assert_ne!(
                        line.key, key_erase,
                        "{label}: key_erase must never remain in travelling TABLE_RECEIPT_LINE"
                    );
                    assert_ne!(
                        line.key, key_legacy_erase,
                        "{label}: key_legacy_erase must never remain in travelling TABLE_RECEIPT_LINE"
                    );
                }
            }

            // Openings deleted and legacy embedded TABLE_RECEIPT_SIGNATURE opening scrubbed.
            let opening_places: Vec<Place> = view
                .scan(&TABLE_RECEIPT_PLACE_OPENING, &receipt.id.0.to_stored())
                .into_iter()
                .map(|(_, r)| r.place)
                .collect();
            assert_eq!(
                opening_places,
                vec![place_keep],
                "{label}: erased place opening deleted"
            );
            assert!(
                view.scan(
                    &TABLE_RECEIPT_PLACE_OPENING,
                    &legacy_receipt.id.0.to_stored()
                )
                .is_empty(),
                "{label}: legacy erased place opening deleted"
            );
            let lsig = view
                .get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, legacy_receipt.id.0))
                .expect("legacy sig row still present");
            if let StoredReceiptProof::GroupBatchV2(rec) =
                decode_stored_receipt_proof(&lsig.body).unwrap()
            {
                assert!(
                    rec.proof.authorized_openings.is_empty(),
                    "{label}: legacy embedded opening scrubbed from TABLE_RECEIPT_SIGNATURE"
                );
            } else {
                panic!("{label}: expected GroupBatchV2");
            }

            // Demoted local-only TABLE_RECEIPT_LINE_HERE retains original write stamps.
            let multi_local: Vec<(Row, ReceiptLine)> = view
                .scan(&TABLE_RECEIPT_LINE_HERE, &receipt.id.0.to_stored())
                .into_iter()
                .filter_map(|(_, r)| r.read::<ReceiptLine>().map(|l| (r, l)))
                .collect();
            assert!(
                multi_local
                    .iter()
                    .any(|(r, l)| l.key == key_erase && r.stamp.when == write_when),
                "{label}: TABLE_RECEIPT_LINE_HERE preserves key_erase with original write stamp"
            );
            let legacy_local: Vec<(Row, ReceiptLine)> = view
                .scan(&TABLE_RECEIPT_LINE_HERE, &legacy_receipt.id.0.to_stored())
                .into_iter()
                .filter_map(|(_, r)| r.read::<ReceiptLine>().map(|l| (r, l)))
                .collect();
            assert!(
                legacy_local
                    .iter()
                    .any(|(r, l)| l.key == key_legacy_erase && r.stamp.when == legacy_write_when),
                "{label}: TABLE_RECEIPT_LINE_HERE preserves key_legacy_erase with original write stamp"
            );

            // Outgoing::replica_proof_package omits erased key/opening and still verifies kept place.
            let out = g.outgoing(peer_id, at(2200), None, None).unwrap();
            let pkg = out
                .replica_proof_package(g, &receipt.id)
                .expect("replica proof package projects");
            assert_eq!(
                pkg.receipt.changed,
                vec![key_keep.clone()],
                "{label}: replica package receipt.changed omits erased key"
            );
            match &pkg.availability {
                ReplicaProofAvailability::Available {
                    authorized_openings,
                    travelling_lines,
                    ..
                } => {
                    assert_eq!(authorized_openings.len(), 1);
                    assert_eq!(authorized_openings[0].place, place_keep);
                    assert_eq!(travelling_lines.len(), 1);
                    assert_eq!(travelling_lines[0].1.key, key_keep);
                }
                other => panic!("{label}: expected Available, got {other:?}"),
            }
            let pins = g.trusted_pin_directory();
            let verdict = super::Outgoing::verify_replica_proof_package(
                &pkg,
                &pins,
                g.group_policy_history(),
                &|_| true,
            );
            assert_eq!(
                verdict,
                MixedReceiptVerdict::BatchV2Dual {
                    suite: core_secret::DualSuite::Ed25519MlDsa87,
                    policy_revision: 1,
                    all_places_here: false,
                },
                "{label}: verify_replica_proof_package stays valid for remaining non-erased place"
            );

            // GA26 local audit: read_receipt still names erased row keys.
            let local_multi = read_receipt(&view, &receipt.id).expect("multi receipt readable");
            assert!(
                local_multi.changed.contains(&key_keep) && local_multi.changed.contains(&key_erase),
                "{label}: read_receipt still names both kept and erased row keys"
            );
            let local_legacy =
                read_receipt(&view, &legacy_receipt.id).expect("legacy receipt readable");
            assert!(
                local_legacy.changed.contains(&key_legacy_erase),
                "{label}: read_receipt still names legacy erased row key"
            );

            // GA26 time-windowed receipt_as_seen: reader window covers ONLY the original write
            // moment (NOT the later erase/scrub moments) and STILL sees the erased keys.
            let write_only_window = Window {
                from: Some(write_when),
                until: Some(Moment(write_when.0 + 1)),
            };
            assert!(write_only_window.contains(write_when));
            assert!(!write_only_window.contains(Moment(2000)));
            assert!(!write_only_window.contains(Moment(2050)));
            let write_window_reader = Reader::Value(ScopeValue {
                reader: Id::of(p, &[b"ga26-write-window-reader"]),
                at: write_when,
                sights: vec![
                    Sight {
                        place: place_keep,
                        window: write_only_window,
                        floor: 0,
                    },
                    Sight {
                        place: place_erase,
                        window: write_only_window,
                        floor: 0,
                    },
                ],
            });
            let seen_multi = receipt_as_seen(&view, &receipt.id, &write_window_reader)
                .expect("multi receipt visible");
            assert!(
                seen_multi.changed.contains(&key_keep) && seen_multi.changed.contains(&key_erase),
                "{label}: write-window receipt_as_seen still names key_erase"
            );
            let legacy_only_window = Window {
                from: Some(legacy_write_when),
                until: Some(Moment(legacy_write_when.0 + 1)),
            };
            assert!(legacy_only_window.contains(legacy_write_when));
            assert!(!legacy_only_window.contains(Moment(2050)));
            let legacy_window_reader = Reader::Value(ScopeValue {
                reader: Id::of(p, &[b"ga26-legacy-window-reader"]),
                at: legacy_write_when,
                sights: vec![Sight {
                    place: place_erase,
                    window: legacy_only_window,
                    floor: 0,
                }],
            });
            let seen_legacy = receipt_as_seen(&view, &legacy_receipt.id, &legacy_window_reader)
                .expect("legacy receipt visible");
            assert!(
                seen_legacy.changed.contains(&key_legacy_erase),
                "{label}: write-window receipt_as_seen still names key_legacy_erase"
            );

            // Control: a reader whose window covers only the later erase/scrub moments sees neither
            // line, proving visibility is judged on the preserved original write stamp.
            let erase_only_window = Window {
                from: Some(Moment(2000)),
                until: Some(Moment(2100)),
            };
            let erase_window_reader = Reader::Value(ScopeValue {
                reader: Id::of(p, &[b"ga26-erase-window-reader"]),
                at: Moment(2050),
                sights: vec![
                    Sight {
                        place: place_keep,
                        window: erase_only_window,
                        floor: 0,
                    },
                    Sight {
                        place: place_erase,
                        window: erase_only_window,
                        floor: 0,
                    },
                ],
            });
            assert!(
                receipt_as_seen(&view, &receipt.id, &erase_window_reader)
                    .unwrap()
                    .changed
                    .is_empty(),
                "{label}: erase-only window must not see original write-stamped lines"
            );
            assert!(
                receipt_as_seen(&view, &legacy_receipt.id, &erase_window_reader)
                    .unwrap()
                    .changed
                    .is_empty(),
                "{label}: erase-only window must not see legacy write-stamped line"
            );

            // Zero erased words in ANY gate receipt table.
            for table in &receipt_tables {
                for (_, row) in view.scan(table, b"") {
                    assert!(
                        !holds_words(&row.body),
                        "{label}: no row in {table} may hold erased record words"
                    );
                }
            }
        };

        // 3. Verify BEFORE restart.
        verify_state(&gate, "before-restart");
        drop(gate);

        // 4. Reopen from disk and verify AFTER restart + post-restart idempotency.
        let ks_reopened = core_secret::Keystore::open(&keys_dir).expect("reopen keystore");
        let mut reopened = crate::open::OpenRequest::from(OpenArgs::new(
            StoreAt::Folder(data_dir),
            ks_reopened,
            at(3000),
        ))
        .line_raise_allowed(true)
        .open()
        .expect("gate reopens cleanly");
        verify_state(&reopened, "after-restart");
        assert_eq!(
            reopened
                .scrub_erased_receipt_derivatives(
                    &[key_erase.clone(), key_legacy_erase.clone()],
                    at(3100),
                )
                .unwrap(),
            0,
            "post-restart repeat scrub_erased_receipt_derivatives must be idempotent"
        );
        verify_state(&reopened, "after-restart-rescrub");
    }
}
