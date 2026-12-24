//! The door's side of a plain read (`call::plain_read` judges it). One that would leave its receipt alone makes no
//! commit at all ([`Writer::apply_nothing`]; row plain-reads-leave-no-signed-receipt). One a hook left a note on has a
//! commit, which waits for the disk (row read-receipts-reach-disk-as-one-group): the door checks it again on its final
//! ops, which may hold only the receipt's own rows, its signature and at most one measurement row of its call, and
//! applies it with [`core_store::WriteHandle::apply_or_wait`]. A commit that waits gives no `ProofOfCommit`, so it does
//! not move [`Writer::last_proof`]. The Gate's calls here write the commits that wait, as a host must before anything
//! leaves the machine, at `stop`, and at the age bound of its loop.
//!
//! The acts of one line of calls wait the same way (row the-calls-of-one-line-reach-the-disk-together): from
//! [`Gate::begin_line`] to [`Gate::end_line`] the commit of an act that writes rows of the vault alone
//! ([`only_rows_of_the_vault`]) waits for the others of its line, and the line's end writes them as one record with one
//! sync, before any of them is answered. Each act is still checked, signed and published in its own commit, so whoever
//! reads the Store while the line runs is handed no receipt without its signature. A crash before the line's end may
//! lose acts of it, whole ones and the last first; none of them was answered.

use super::{TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE, Writer, receipt_key};
use crate::Gate;
use crate::types::{CallId, ReceiptId};
use core_base::register::{Name, Refusal};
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

/// True when every op puts or deletes a row of Memory's or of the Gate's own tables or the nonce of a proved call, or
/// owes work: the only final ops an act of a line of calls waits with. An act that writes any other table (a pack's,
/// Secret's, Run's) or uses large bytes is on the disk before the next call begins, as outside a line.
fn only_rows_of_the_vault(ops: &[Op]) -> bool {
    let of_the_vault = [
        Name::new("memory"),
        Name::new("gate"),
        core_grant::replay::TABLE_NONCE,
    ];
    ops.iter().all(|op| match op {
        Op::Put { key, .. } | Op::Delete { key } => {
            of_the_vault.iter().any(|name| key.table.is_under(name))
        }
        Op::Owe { .. } => true,
        _ => false,
    })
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

    /// True when a line of calls is open and `ops` write rows of the vault alone ([`only_rows_of_the_vault`]).
    fn waits_in_line(&self, ops: &[Op]) -> bool {
        self.line && only_rows_of_the_vault(ops)
    }

    /// Applies the change of one commit. With `read`, the receipt and the call of a plain read `call` judged, it
    /// waits for the disk when its final ops are its receipt's own ([`only_its_receipt`]); with `rows_alone`, an act
    /// that is done and appends no signed act, when it may wait for its line ([`Writer::waits_in_line`]); else it is
    /// applied and proved as every change is. Only a commit on the disk becomes the last proof.
    pub(super) fn apply(
        &mut self,
        change: Change,
        read: Option<(&ReceiptId, &CallId)>,
        rows_alone: bool,
        from_reserve: bool,
    ) -> Result<Committed, Refusal> {
        let is_plain_read =
            read.is_some_and(|(receipt, call)| only_its_receipt(&change.ops, receipt, call));
        let landed = if is_plain_read {
            self.handle.apply_or_wait(change)?
        } else if from_reserve {
            Landed::Proved(self.handle.apply_proved_from_reserve(change)?)
        } else if rows_alone && self.waits_in_line(&change.ops) {
            self.handle.apply_in_line(change)?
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
    /// Begins a line of calls: until [`Gate::end_line`], the commit of an act that writes rows of the vault alone waits
    /// for the disk with the others of the line, however many they are. Where no commit may wait (a bound of zero,
    /// [`Gate::wait_reads_for`]; an engine that does not group) each is on the disk at once, as outside a line.
    pub fn begin_line(&mut self) {
        self.writer.line = self.writer.handle.hold_waiting(true);
    }

    /// Ends the line: the commits that wait are written as one record, and are on the disk when this returns. A host
    /// answers no call of the line before it, and none as done when it is refused.
    pub fn end_line(&mut self) -> Result<(), Refusal> {
        self.writer.line = false;
        self.writer.handle.hold_waiting(false);
        self.drain_waiting()
    }

    /// Writes the commits that wait as one record, through the one write handle: what a host does before anything
    /// leaves the machine, at `stop` and at a close that can say it failed. Nothing waits: no write.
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

    /// The last commit on the disk: [`Gate::seq`] less the commits that wait. A mark kept outside the Store that names
    /// a commit names this one, or the commit after a drain.
    pub fn durable_seq(&self) -> u64 {
        self.store.durable_seq()
    }
}
