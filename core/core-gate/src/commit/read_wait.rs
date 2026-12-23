//! The door's side of a plain read (`call::plain_read` judges it). One that would leave its receipt alone makes no
//! commit at all ([`Writer::apply_nothing`]; row plain-reads-leave-no-signed-receipt). One a hook left a note on has a
//! commit, which waits for the disk (row read-receipts-reach-disk-as-one-group): the door checks it again on its final
//! ops, which may hold only the receipt's own rows, its signature and at most one measurement row of its call, and
//! applies it with [`core_store::WriteHandle::apply_or_wait`]. A commit that waits gives no `ProofOfCommit`, so it does
//! not move [`Writer::last_proof`]. The Gate's calls here write the commits that wait, as a host must before anything
//! leaves the machine, at `stop`, and at the age bound of its loop.

use super::{TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE, Writer, receipt_key};
use crate::Gate;
use crate::types::{CallId, ReceiptId};
use core_base::register::Refusal;
use core_rows::store::{Change, Committed, Expectation, Op, RowKey};
use core_rows::time::{Step, StepHandle};
use core_store::Landed;
use std::time::Duration;

/// True when every op puts a row of the receipt `receipt` ([`is_its_row`]), and at most one puts the measurement
/// row of `call`: the only final ops a plain read's commit waits with.
fn only_its_receipt(ops: &[Op], receipt: &ReceiptId, call: &CallId) -> bool {
    let measurement = crate::call::measurement::measurement_key(call);
    let mut measured = false;
    ops.iter().all(|op| match op {
        Op::Put { key, .. } if *key == measurement => !std::mem::replace(&mut measured, true),
        Op::Put { key, .. } => {
            is_its_row(key, receipt)
                || crate::commit::run_measure::is_plain_read_measure_key(key, receipt)
        }
        _ => false,
    })
}

/// A row of the receipt `receipt`: its head, its signature, one of its lines or of its places' openings.
fn is_its_row(key: &RowKey, receipt: &ReceiptId) -> bool {
    let its = [
        crate::kinds::TABLE_RECEIPT_LINE,
        crate::kinds::TABLE_RECEIPT_LINE_HERE,
        TABLE_RECEIPT_PLACE_OPENING,
    ];
    let of_it = its.contains(&key.table) && key.key.starts_with(&receipt.0.to_stored());
    of_it
        || *key == receipt_key(receipt)
        || *key == RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.0)
}

impl Writer {
    /// In place of the commit of a plain read that leaves nothing: what the Store would refuse that commit for is
    /// asked (a pin that no longer holds, a store that takes no more writes), and the answer is `at`, the commit the
    /// read was judged on. Nothing is written, signed or published, and the last proof stays. The commit's steps in
    /// the profile begin and end back to back, so the call's chain stays whole.
    pub(super) fn apply_nothing(
        &self,
        expects: &[Expectation],
        at: u64,
        steps: Option<&StepHandle>,
    ) -> Result<Committed, Refusal> {
        Step::StoreBuild.begins(steps);
        self.handle.check_expects(expects)?;
        for step in [Step::JournalAppend, Step::JournalSync, Step::Publish] {
            step.begins(steps);
        }
        Ok(Committed { seq: at })
    }

    /// Applies the change of one commit. With `read`, the receipt and the call of a plain read `call` judged, it
    /// waits for the disk when its final ops are its receipt's own ([`only_its_receipt`]); else it is applied and
    /// proved as every change is. Only a commit on the disk becomes the last proof.
    pub(super) fn apply(
        &mut self,
        change: Change,
        read: Option<(&ReceiptId, &CallId)>,
    ) -> Result<Committed, Refusal> {
        let waits =
            read.is_some_and(|(receipt, call)| only_its_receipt(&change.ops, receipt, call));
        let landed = if waits {
            self.handle.apply_or_wait(change)?
        } else {
            Landed::Proved(self.handle.apply_proved(change)?)
        };
        let committed = landed.committed();
        if let Landed::Proved(proof) = landed {
            self.last = Some(proof);
        }
        Ok(committed)
    }
}

impl Gate {
    /// Writes the commits of the plain reads that wait as one record, through the one write handle: what a host does
    /// before anything leaves the machine, at `stop` and at a close that can say it failed. Nothing waits: no write.
    /// A write that fails stops the Store, as a failed commit does.
    pub fn drain_waiting(&mut self) -> Result<(), Refusal> {
        self.writer.handle.drain_waiting()
    }

    /// [`Gate::drain_waiting`] once the oldest commit that waits has waited the bound ([`Gate::wait_reads_for`]):
    /// a host calls it at each turn of its loop.
    pub fn drain_waiting_if_due(&mut self) -> Result<(), Refusal> {
        self.writer.handle.drain_waiting_if_due()
    }

    /// How long the commit of a plain read may wait for the disk, kept by the host that turns its loop
    /// ([`Gate::drain_waiting_if_due`]); zero: no commit waits. 200 ms ([`core_store::DEFAULT_READ_WAIT`]) until set.
    pub fn wait_reads_for(&mut self, bound: Duration) {
        self.writer.handle.wait_reads_for(bound);
    }

    /// How long until the oldest commit that waits reaches the bound: zero when it has, `None` when none waits. A
    /// host's loop wakes for it.
    pub fn reads_due_in(&self) -> Option<Duration> {
        self.store.waiting_due_in()
    }

    /// The last commit on the disk: [`Gate::seq`] less the commits of plain reads that wait. A mark kept outside the
    /// Store that names a commit names this one, or the commit after a drain.
    pub fn durable_seq(&self) -> u64 {
        self.store.durable_seq()
    }
}
