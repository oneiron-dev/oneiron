//! A hand-over can span many turns. Fix its keys and their order at one commit;
//! judge and encode only the next slice. Never continue an obsolete admission.

use super::{Pass, changes_after, filtered_counted, in_sending_order, mark_with_kinds, peer_wants};
use crate::Gate;
use crate::types::Times;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_machine::MachineId;
use core_pack::TABLE_CATALOGUE;
use core_replica::Unit;
use core_replica::behind::{self, PeerWants, StoredBehind};
use core_rows::store::{RowKey, View};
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

impl Gate {
    /// Plan the same pass as `units_owed`, without making all its units at once.
    pub fn outgoing(
        &self,
        machine: MachineId,
        times: Times,
        base: Option<(u64, Id)>,
        owes: Option<&'static str>,
    ) -> Result<Outgoing, Refusal> {
        self.hands_out()?;
        let snapshot = self.store.snapshot();
        let peer = peer_wants(self, &snapshot, machine, times);
        let (mark, admitted) = admission(self, &snapshot, &peer);
        let (keys, pass) = match changes_after(self, &snapshot, machine, mark, base, owes) {
            Ok(after) => {
                let changed = self
                    .store
                    .feed_since(after)
                    .into_iter()
                    .map(|entry| entry.key)
                    .collect();
                let (keys, looked) = behind::keys_for_rows(
                    &snapshot,
                    &self.folded.machine,
                    &peer,
                    Some(&TABLE_CATALOGUE),
                    &changed,
                );
                (keys, Pass::Changes { after, looked })
            }
            Err(why) => {
                let keys: Vec<_> = if admitted {
                    snapshot.raw_rows().map(|(key, _)| key.clone()).collect()
                } else {
                    Vec::new()
                };
                let looked = keys.len();
                (keys, Pass::Full { why, looked })
            }
        };
        // Only acts need a global sort. Catalogue and ordinary keys are already
        // ordered within their groups, including carriers added by a feed pass.
        let mut acts = Vec::new();
        let mut catalogue = Vec::new();
        let mut rest = Vec::new();
        for key in keys {
            if key.table == TABLE_ACT {
                acts.push(key);
            } else if key.table == TABLE_CATALOGUE {
                catalogue.push(key);
            } else {
                rest.push(key);
            }
        }
        let acts = behind::units_at_keys(
            &snapshot,
            &self.folded.machine,
            &peer,
            Some(&TABLE_CATALOGUE),
            &acts,
        );
        catalogue.extend(rest);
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
        {
            return false;
        }
        let now = gate.store.snapshot();
        let peer = peer_wants(gate, &now, self.peer.machine, times);
        if admission(gate, &now, &peer) != (self.mark, self.admitted) || now.seq() < self.checked {
            return false;
        }
        if now.seq() == self.checked {
            return true;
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
            gate.store
                .feed_since(self.checked)
                .iter()
                .any(|entry| tables.contains(&entry.key.table))
        };
        self.checked = now.seq();
        !marked
    }

    /// Judge at most `limit` entries. A filtered slice may be empty before
    /// `finished`. `None` abandons this cut: do not close or acknowledge it.
    pub fn next_part(&mut self, gate: &Gate, times: Times, limit: usize) -> Option<Vec<Vec<u8>>> {
        if self.abandoned || !self.still_allowed(gate, times) {
            self.abandoned = true;
            return None;
        }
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
        self.left_out += missed;
        Some(units.iter().map(core_replica::encode).collect())
    }
}
