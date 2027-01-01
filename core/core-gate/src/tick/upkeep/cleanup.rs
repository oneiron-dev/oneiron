//! Older vaults and imported archives can contain obsolete access records and receipt lines.
//! The scan restarts on open. A durable marker spans the first deletion through compaction,
//! so a crash after the last deletion cannot strand old data in the log.

use super::super::waits::{FEED_PAGE, FEED_READER};
use super::super::{CoreCommit, Pass, land, peer_receipt_lines, standing_access};
use crate::Gate;
use crate::kinds::{WORK_PEER_RECEIPT_LINES, WORK_STANDING_ACCESS};
use crate::tables::ReceiptRetentionPolicy;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::store::Op;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

// Leave room in the feed page for the deletion commit's own receipt.
pub(in crate::tick) const PAGE: usize = FEED_PAGE - FEED_PAGE / 16;

#[derive(Default)]
pub(crate) struct Progress {
    phase: Phase,
    looked: BTreeMap<Vec<u8>, u64>,
}

pub(in crate::tick) enum Phase {
    Lines(Vec<u8>),
    Records,
    Compact(u64),
    // A lagging peer kept deleted rows' names in the image. Compact again once it catches up.
    FeedHeld(u64),
    Done,
}

impl Default for Phase {
    fn default() -> Self {
        Self::Lines(Vec::new())
    }
}

#[derive(Clone, Copy)]
pub(in crate::tick) enum Cleanup {
    OwnerAccess,
    PeerLines,
}

const SWEEPS: [Cleanup; 2] = [Cleanup::OwnerAccess, Cleanup::PeerLines];

// Readers that saw only the Gate's own changes advance in the next deletion commit.
// An acknowledgment per reader per page would itself leave permanent signed receipts.
pub(in crate::tick) fn looked_through(gate: &mut Gate, reader: &[u8], through: u64) {
    for progress in [&mut gate.standing_access, &mut gate.peer_receipt_lines] {
        if !matches!(progress.phase, Phase::Done) {
            progress.looked.insert(reader.to_vec(), through);
        }
    }
}

impl Cleanup {
    fn work(self) -> Name {
        match self {
            Self::OwnerAccess => WORK_STANDING_ACCESS,
            Self::PeerLines => WORK_PEER_RECEIPT_LINES,
        }
    }

    fn progress(self, gate: &Gate) -> &Progress {
        match self {
            Self::OwnerAccess => &gate.standing_access,
            Self::PeerLines => &gate.peer_receipt_lines,
        }
    }

    fn progress_mut(self, gate: &mut Gate) -> &mut Progress {
        match self {
            Self::OwnerAccess => &mut gate.standing_access,
            Self::PeerLines => &mut gate.peer_receipt_lines,
        }
    }

    fn acknowledgments(self, gate: &mut Gate, at: Moment) -> Vec<Op> {
        let looked = std::mem::take(&mut self.progress_mut(gate).looked);
        looked
            .into_iter()
            .filter(|(reader, through)| {
                gate.store
                    .cursor(reader)
                    .is_some_and(|c| c.through < *through)
            })
            .map(|(reader, through)| Op::Acknowledge {
                reader,
                through,
                at,
            })
            .collect()
    }

    pub(in crate::tick) fn take_page(self, gate: &mut Gate, pass: &mut Pass<'_>) {
        let phase = &self.progress(gate).phase;
        if !matches!(phase, Phase::Lines(_) | Phase::Records) {
            return;
        }
        // Only one page may land per tick. Otherwise a reader would need a separate commit
        // to pass the first page, and the feed could still hold it at compaction.
        let busy = gate
            .door_waiting
            .as_ref()
            .is_some_and(|w| w.load(Ordering::SeqCst));
        if busy
            || matches!(self, Self::PeerLines)
                && pass
                    .report
                    .receipts
                    .iter()
                    .any(|r| r.verb == WORK_STANDING_ACCESS)
        {
            pass.report.more = true;
            return;
        }
        if gate
            .store
            .read_feed(FEED_READER, FEED_PAGE)
            .is_ok_and(|page| page.through < gate.seq())
        {
            return;
        }

        let view = gate.store.snapshot();
        let (mut batch, next) = match (self, phase) {
            (Self::OwnerAccess, Phase::Lines(key)) => standing_access::page(&view, Some(key)),
            (Self::OwnerAccess, Phase::Records) => standing_access::page(&view, None),
            (Self::PeerLines, Phase::Lines(key)) => peer_receipt_lines::page(&view, key),
            _ => return,
        };
        let owed = !view.markers(&self.work()).is_empty();
        drop(view);
        let count = batch.wants.len();
        if count != 0 {
            if !pass.take() {
                return;
            }
            if !owed {
                batch = batch.owe(self.work(), Vec::new());
            }
            let mut commit = CoreCommit::new(gate, self.work(), b"page").batch(batch);
            commit.arrived = self.acknowledgments(gate, pass.times.recording);
            match land(gate, commit, pass.times) {
                Ok(done) => {
                    pass.landed(done);
                    pass.drained(count);
                }
                Err(r) => return pass.refuse(r),
            }
        }
        // Advance only once the page has landed, or the scan found nothing to delete.
        pass.report.more |= next.is_some();
        self.progress_mut(gate).phase = match next {
            Some(phase) => phase,
            None if count != 0 || owed => Phase::Compact(gate.seq()),
            None => Phase::Done,
        };
    }

    fn compact(self, gate: &mut Gate, pass: &mut Pass<'_>) {
        let pruned = gate.store.feed_pruned_through();
        let through = match self.progress(gate).phase {
            Phase::Compact(through) => through,
            Phase::FeedHeld(through) if pruned >= through => through,
            _ => return,
        };
        // A removed v2 proof must have an explicit unavailability tombstone before pruning.
        if matches!(self, Self::PeerLines)
            && gate.group_commit_policy().retention == ReceiptRetentionPolicy::ExplicitUnavailable
            && through > 0
            && let Err(r) = gate.compact_group_proofs_under_policy(through, pass.times)
        {
            return pass.refuse(r);
        }
        if let Err(r) = crate::commit::compact_leaving_no_older(gate) {
            return pass.refuse(r);
        }
        if pruned < through {
            self.progress_mut(gate).phase = Phase::FeedHeld(through);
            return;
        }
        // Retry a failed clear on the next open, not by compacting on every tick.
        self.progress_mut(gate).phase = Phase::Done;
        let mut commit = CoreCommit::new(gate, self.work(), b"compacted");
        for marker in gate.store.markers(&self.work()) {
            commit = commit.clear(marker);
        }
        match land(gate, commit, pass.times) {
            Ok(done) => {
                pass.landed(done);
                pass.drained(1);
            }
            Err(r) => pass.refuse(r),
        }
    }
}

pub(super) fn pass_last_pages(gate: &mut Gate, pass: &mut Pass<'_>) {
    for sweep in SWEEPS {
        let state = sweep.progress(gate);
        let (Phase::Compact(through) | Phase::FeedHeld(through)) = state.phase else {
            continue;
        };
        if !state.looked.keys().any(|reader| {
            gate.store
                .cursor(reader)
                .is_some_and(|c| c.through < through)
        }) {
            continue;
        }
        let mut passed = CoreCommit::new(gate, sweep.work(), b"passed");
        passed.arrived = sweep.acknowledgments(gate, pass.times.recording);
        match land(gate, passed, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
}

pub(super) fn compact_after_prune(gate: &mut Gate, pass: &mut Pass<'_>) {
    for sweep in SWEEPS {
        sweep.compact(gate, pass);
    }
}
