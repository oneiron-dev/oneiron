//! A hand-over can span many turns. Fix its keys and their order at one commit;
//! judge and encode only the next slice. Never continue an obsolete admission.

use super::{
    Pass, changes_after, filtered_counted, in_sending_order, mark_with_kinds, peer_wants,
    unit_is_owed,
};
use crate::Gate;
use crate::kinds::model_numbers;
use crate::types::Times;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_machine::MachineId;
use core_pack::TABLE_CATALOGUE;
use core_replica::Unit;
use core_replica::behind::{self, PeerWants, RowJudge, StoredBehind};
use core_rows::store::{Row, RowKey, View};
use core_store::Snapshot;
use core_vault::log::TABLE_ACT;
use std::vec::IntoIter;

/// A single cut of `Gate::units_owed`. Rows written later belong to the next pass.
pub struct Outgoing {
    snapshot: Snapshot,
    source: MachineId,
    peer: PeerWants,
    mark: Id,
    pass: Pass,
    acts: IntoIter<Unit>,
    keys: IntoIter<RowKey>,
    left_out: usize,
    checked: u64,
    rooted: bool,
    admitted: bool,
    abandoned: bool,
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

    /// Like `outgoing`, notifying the caller of a nonempty cut before a full
    /// pass collects keys, and before either kind of pass sorts or encodes.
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
        let plan_after = changes_after(self, &snapshot, machine, mark, base, owes);
        if let Some(refusal) = snapshot.fault() {
            return Err(refusal);
        }
        let start = start.filter(|_| admitted);
        let mut judge: Option<RowJudge<'_>> = None;
        let (keys, pass) = match plan_after {
            Ok(after) => {
                let unread = self.store.unread_so_far();
                let changed = self
                    .store
                    .feed_since(after)
                    .into_iter()
                    .map(|entry| entry.key)
                    .collect();
                if let Some(refusal) = self.store.unread_since(unread) {
                    return Err(refusal);
                }
                let (mut keys, looked) = behind::keys_for_rows(
                    &snapshot,
                    &self.folded.machine,
                    &peer,
                    Some(&TABLE_CATALOGUE),
                    &changed,
                );
                let unread_owes = self.store.unread_so_far();
                let owes_any = if start.is_some() {
                    let judge = judge.get_or_insert_with(|| {
                        RowJudge::new(
                            &snapshot,
                            &self.folded.machine,
                            &peer,
                            Some(const { &TABLE_CATALOGUE }),
                        )
                    });
                    self.probe_keys(&snapshot, judge, &mut keys)
                } else {
                    false
                };
                if let Some(refusal) = snapshot
                    .fault()
                    .or_else(|| self.store.unread_since(unread_owes))
                {
                    return Err(refusal);
                }
                if owes_any && let Some(start) = start {
                    start(snapshot.seq());
                }
                (keys, Pass::Changes { after, looked })
            }
            Err(why) => {
                let unread_owes = self.store.unread_so_far();
                let owes_any = if start.is_some() {
                    let judge = judge.get_or_insert_with(|| {
                        RowJudge::new(
                            &snapshot,
                            &self.folded.machine,
                            &peer,
                            Some(const { &TABLE_CATALOGUE }),
                        )
                    });
                    self.owes_full_pass(&snapshot, judge)
                } else {
                    false
                };
                if let Some(refusal) = snapshot
                    .fault()
                    .or_else(|| self.store.unread_since(unread_owes))
                {
                    return Err(refusal);
                }
                if owes_any && let Some(start) = start {
                    start(snapshot.seq());
                }
                let keys: Vec<_> = if admitted {
                    snapshot.rows_kept().map(|(key, _)| key.clone()).collect()
                } else {
                    Vec::new()
                };
                if let Some(refusal) = snapshot.fault() {
                    return Err(refusal);
                }
                let looked = keys.len();
                (keys, Pass::Full { why, looked })
            }
        };
        // Only acts need a global sort. Catalogue and ordinary keys are already
        // ordered within their groups, including carriers added by a feed pass.
        // The short numbers follow the receipts that prove them, which may be in
        // an earlier slice.
        let numbered = model_numbers::tables();
        let mut acts = Vec::new();
        let mut catalogue = Vec::new();
        let mut rest = Vec::new();
        let mut numbers = Vec::new();
        for key in keys {
            if key.table == TABLE_ACT {
                acts.push(key);
            } else if key.table == TABLE_CATALOGUE {
                catalogue.push(key);
            } else if numbered.contains(&key.table) {
                numbers.push(key);
            } else {
                rest.push(key);
            }
        }
        let acts = if acts.is_empty() {
            Vec::new()
        } else {
            let judge = judge.get_or_insert_with(|| {
                RowJudge::new(
                    &snapshot,
                    &self.folded.machine,
                    &peer,
                    Some(const { &TABLE_CATALOGUE }),
                )
            });
            acts.iter()
                .filter_map(|key| judge.unit_at_key(&snapshot, key))
                .collect()
        };
        if let Some(refusal) = snapshot.fault() {
            return Err(refusal);
        }
        catalogue.extend(rest);
        catalogue.extend(numbers);
        Ok(Outgoing {
            checked: snapshot.seq(),
            snapshot,
            source: MachineId(self.machine),
            peer,
            mark,
            pass,
            acts: in_sending_order(acts).into_iter(),
            keys: catalogue.into_iter(),
            left_out: 0,
            rooted: self.folded.rooted,
            admitted,
            abandoned: false,
        })
    }
}

impl Outgoing {
    pub fn commit(&self) -> u64 {
        self.snapshot.seq()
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
        self.acts.len() == 0 && self.keys.len() == 0
    }

    // A changed mark (or a gap in the feed that could hide one) can put a
    // row off limits even when the peer's grants and residence haven't moved.
    fn still_allowed(&mut self, gate: &Gate, times: Times) -> bool {
        if gate.hands_out().is_err()
            || MachineId(gate.machine) != self.source
            || gate.folded.rooted != self.rooted
            || self.snapshot.fault().is_some()
        {
            return false;
        }
        let now = gate.store.snapshot();
        let peer = peer_wants(gate, &now, self.peer.machine, times);
        if admission(gate, &now, &peer) != (self.mark, self.admitted)
            || now.seq() < self.checked
            || now.fault().is_some()
        {
            return false;
        }
        if now.seq() == self.checked {
            return self.snapshot.fault().is_none();
        }
        let tables = [
            core_memory::shapes::TABLE_MARK,
            core_replica::TABLE_DELETE_MARK,
        ];
        let marked = if gate.store.feed_pruned_through() > self.checked {
            // Before the first applied base exists a tick may prune a concurrent
            // write. Check the two sets of marks themselves across that gap.
            tables
                .iter()
                .any(|table| now.scan(table, &[]) != self.snapshot.scan(table, &[]))
        } else {
            let unread = gate.store.unread_so_far();
            let found = gate
                .store
                .feed_since(self.checked)
                .iter()
                .any(|entry| tables.contains(&entry.key.table));
            if gate.store.unread_since(unread).is_some() {
                return false;
            }
            found
        };
        if marked || now.fault().is_some() || self.snapshot.fault().is_some() {
            return false;
        }
        self.checked = now.seq();
        true
    }

    /// Judge at most `limit` entries. A filtered slice may be empty before
    /// `finished`. `None` abandons this cut: do not close or acknowledge it.
    pub fn next_part(&mut self, gate: &Gate, times: Times, limit: usize) -> Option<Vec<Vec<u8>>> {
        if self.abandoned || !self.still_allowed(gate, times) {
            self.abandoned = true;
            return None;
        }
        let unread = gate.store.unread_so_far();
        let mut units: Vec<_> = self.acts.by_ref().take(limit).collect();
        let count = self.keys.len().min(limit - units.len());
        units.extend(behind::units_at_keys(
            &self.snapshot,
            &gate.folded.machine,
            &self.peer,
            Some(&TABLE_CATALOGUE),
            &self.keys.as_slice()[..count],
        ));
        self.keys.by_ref().take(count).for_each(drop);
        let (units, missed) = filtered_counted(gate, &self.snapshot, units, None);
        if self.snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
            self.abandoned = true;
            return None;
        }
        self.left_out += missed;
        Some(units.iter().map(core_replica::encode).collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::Gate;
    use crate::receive::tests::{
        fixture, id, me, pair_on_disk, put_memo, put_note, t, world, write,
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
}
