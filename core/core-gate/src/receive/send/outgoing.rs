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
                    Some(const { &TABLE_CATALOGUE }),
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
            Some(const { &TABLE_CATALOGUE }),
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
        let receipt = crate::commit::read_receipt(&self.snapshot, receipt_id)?;
        let vault = core_vault::log::identity(&self.snapshot)
            .map(|i| i.vault)
            .unwrap_or(core_vault::VaultId(self.source.0));

        if let Some(compacted_before_seq) = gate.is_proof_explicitly_unavailable(receipt_id) {
            return Some(crate::commit::ReplicaProofPackage {
                receipt,
                availability: crate::commit::ReplicaProofAvailability::ExplicitlyUnavailable {
                    compacted_before_seq,
                    reason: format!(
                        "proof evidence compacted before seq {compacted_before_seq} under explicit_unavailable retention"
                    ),
                },
                checkpoint: crate::commit::ReplicaCheckpointDependency {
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
                },
            });
        }

        let judge = RowJudge::new(
            &self.snapshot,
            &gate.folded.machine,
            &self.peer,
            Some(const { &TABLE_CATALOGUE }),
        );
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

        let Some(sig_row) = self.snapshot.get(&RowKey::by_id(
            crate::commit::TABLE_RECEIPT_SIGNATURE,
            receipt_id.0,
        )) else {
            return Some(crate::commit::ReplicaProofPackage {
                receipt,
                availability: crate::commit::ReplicaProofAvailability::IntentionallyOptedOut,
                checkpoint: crate::commit::ReplicaCheckpointDependency {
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
                },
            });
        };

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
    /// policy epochs, and the receiving peer's admitted places. Never silently fakes verification on
    /// opted-out or explicitly compacted-unavailable packages.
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
        match &pkg.availability {
            ReplicaProofAvailability::ExplicitlyUnavailable { .. } => {
                MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingBatchHead)
            }
            ReplicaProofAvailability::IntentionallyOptedOut => {
                MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ExplicitPolicySkip)
            }
            ReplicaProofAvailability::Available {
                stored_proof,
                authorized_openings,
                travelling_lines,
            } => {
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
                if let (StoredReceiptProof::GroupBatchV2(record), Some(archival_batch)) =
                    (stored_proof, &pkg.checkpoint.archival_batch)
                {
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
                primary
            }
        }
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
            OpenArgs::new(StoreAt::Folder(data_dir.clone()), ks, at(ms))
                .start(Start::OwnersKey)
                .first_person("owner")
                .open()
                .expect("disk gate opens")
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
                assert!(gate.acknowledge_committed_slot(&req.logical_write_id));
            }
            assert_eq!(
                gate.store.snapshot().seq(),
                seq_before_replay,
                "replaying recovered logical IDs must NOT write duplicate commits"
            );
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
        let mut direct_gate = OpenArgs::new(
            StoreAt::InMemory,
            core_secret::Keystore::in_memory(),
            at(100),
        )
        .start(Start::OwnersKey)
        .first_person("owner")
        .open()
        .unwrap();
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
}
