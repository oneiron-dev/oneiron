//! The commits that wait (row read-receipts-reach-disk-as-one-group). A plain read's commit is checked, applied and
//! published at once, as every commit is, but its record is not appended: it waits here, in commit order, with the
//! one writer. The next record that must be durable takes every waiting commit with it as ONE record
//! ([`Record::Group`]): one frame, one sync. Only the journal waits ([`crate::engine::Engine::groups`]); the engine
//! in memory and LMDB commit every change at once.
//!
//! The waiting commits go to the disk with the next commit that does not wait, in its record (before it is
//! published); as their own record before a table of kinds or a prune is appended, and before a compaction or an
//! image captures the moment; when [`MOST_WAITING`] commits or [`MOST_WAITING_BYTES`] bytes would wait; when the
//! oldest has waited the bound ([`WriteHandle::drain_waiting_if_due`]); when the caller drains them
//! ([`Store::drain_waiting`], [`WriteHandle::drain_waiting`]); and once at the drop of a write handle that still
//! writes. A write of them that fails stops the store, as a failed append does: they stay listed as waiting, so
//! [`Store::durable_seq`] never names them and every later drain is refused.

use super::{
    Inner, Landed, ProofOfCommit, Store, WriteHandle, WritingCall, count_journal, timed_part,
};
use crate::engine::{CommitStep, hold};
use crate::state::{Grouped, Record, State};
use crate::{Committed, words};
use core_base::register::Refusal;
use core_rows::store::Expectation;
use core_rows::time::{Step, StepHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The steps of a commit that waits for the disk: `journal_append` and `journal_sync` begin and end back to back, with
/// nothing done between their marks (no append and no sync of its own: the commit that writes the group shows them),
/// then `publish`. The call's chain stays whole and its steps keep summing to its span.
fn no_disk_of_its_own(steps: Option<&StepHandle>) {
    for step in [Step::JournalAppend, Step::JournalSync, Step::Publish] {
        step.begins(steps);
    }
}

/// The most commits that wait at once: the commit that brings them to this many is written with them.
pub(crate) const MOST_WAITING: usize = 256;
/// The most bytes of encoded commits that wait at once: the commit that brings them to this many is written with them.
pub(crate) const MOST_WAITING_BYTES: usize = 1 << 20;
/// How long the oldest waiting commit may wait, when the opener of the store hands in no other bound
/// ([`WriteHandle::wait_reads_for`]).
pub const DEFAULT_READ_WAIT: Duration = Duration::from_millis(200);

/// The journal's tail as the one writer holds it: the number of the next record, and the commits that wait for it.
pub(super) struct Tail {
    /// The number of the next record of the journal (its piece number when sealed).
    pub(super) next_record: u64,
    waiting: Vec<Grouped>,
    /// The bytes of the waiting commits, each encoded alone.
    bytes: usize,
    /// When the oldest waiting commit was published.
    oldest: Option<Instant>,
    bound: Duration,
}

impl Tail {
    pub(super) fn new(next_record: u64) -> Tail {
        Tail {
            next_record,
            waiting: Vec::new(),
            bytes: 0,
            oldest: None,
            bound: DEFAULT_READ_WAIT,
        }
    }

    /// The last commit on the disk, when `live` is the commit readers see.
    fn durable(&self, live: u64) -> u64 {
        self.waiting.first().map_or(live, |first| first.seq - 1)
    }

    /// True when one more commit of `len` bytes brings the waiting ones to a bound of size.
    fn full_with(&self, len: usize) -> bool {
        self.waiting.len() + 1 >= MOST_WAITING || self.bytes + len >= MOST_WAITING_BYTES
    }

    /// The commits that wait, at the length of their encoding (their memory is of that order).
    pub(super) fn held(&self) -> crate::shared::Held {
        crate::shared::Held { entries: self.waiting.len() as u64, bytes: self.bytes as u64, spare: 0 }
    }

    fn push(&mut self, commit: Grouped, len: usize) {
        self.oldest.get_or_insert_with(Instant::now);
        self.bytes += len;
        self.waiting.push(commit);
    }

    /// The one record of the waiting commits followed by `then`: a lone commit as a plain [`Record::Commit`], two or
    /// more as a [`Record::Group`]. `None` when there is none.
    fn record_with(&self, then: Option<Grouped>) -> Option<Record> {
        let mut commits = self.waiting.clone();
        commits.extend(then);
        if commits.len() > 1 {
            return Some(Record::Group { commits });
        }
        commits.pop().map(|one| Record::Commit {
            seq: one.seq,
            ops: one.ops,
            any_token: one.any_token,
        })
    }

    /// Every waiting commit is on the disk.
    fn written(&mut self) {
        self.waiting.clear();
        self.bytes = 0;
        self.oldest = None;
    }

    fn due_in(&self, now: Instant) -> Option<Duration> {
        self.oldest
            .map(|oldest| (oldest + self.bound).saturating_duration_since(now))
    }
}

/// The journal's tally of a record's commits, each under its own kinds, when the record is appended.
fn count_record(record: &Record) {
    match record {
        Record::Commit { ops, .. } => count_journal(ops),
        Record::Group { commits } => commits.iter().for_each(|commit| count_journal(&commit.ops)),
        Record::Kinds { .. } | Record::Prune { .. } => {}
    }
}

impl Inner {
    /// Appends `record` as the next record of the journal, under the tail held. A record that holds waiting commits
    /// and cannot be encoded stops the store, as a write of them that fails does.
    pub(super) fn append(
        &self,
        tail: &mut Tail,
        record: &Record,
        steps: Option<&StepHandle>,
    ) -> Result<(), Refusal> {
        let plain = core_rows::form::encode(record).map_err(|e| {
            if !tail.waiting.is_empty() {
                self.engine.seam().stop();
            }
            Refusal::new(words::IO, format!("a record could not be encoded: {e}"))
        })?;
        Step::JournalAppend.begins(steps);
        timed_part(1, || {
            self.engine.append_stepped(tail.next_record, &plain, steps)
        })?;
        count_record(record);
        tail.next_record += 1;
        tail.written();
        Ok(())
    }

    /// Writes the waiting commits as their own record, under the tail held; nothing when none waits. Refused, with
    /// nothing written, by a store that writes no more.
    pub(super) fn write_waiting(&self, tail: &mut Tail) -> Result<(), Refusal> {
        let Some(record) = tail.record_with(None) else {
            return Ok(());
        };
        self.engine.seam().alive()?;
        self.append(tail, &record, None)
    }

    /// [`Inner::write_waiting`] as one call of the store's files.
    fn drain(self: &Arc<Inner>) -> Result<(), Refusal> {
        let mut tail = hold(&self.tail);
        if tail.waiting.is_empty() {
            return Ok(());
        }
        let _call = WritingCall(self.clone());
        self.write_waiting(&mut tail)
    }

    /// The bytes a commit waits with; one that cannot be encoded stops the store.
    fn encoded_len(&self, commit: &Grouped) -> Result<usize, Refusal> {
        core_rows::form::encode(commit)
            .map(|plain| plain.len())
            .map_err(|e| {
                self.engine.seam().stop();
                Refusal::new(
                    words::IO,
                    format!("a waiting commit could not be encoded: {e}"),
                )
            })
    }
}

impl Store {
    /// The last commit on the disk: the commit readers see, less the commits that wait ([`Landed::Waiting`]). A mark
    /// kept outside the store that names a commit names this one, or the commit readers see after
    /// [`Store::drain_waiting`].
    pub fn durable_seq(&self) -> u64 {
        let tail = hold(&self.inner.tail);
        tail.durable(hold(&self.inner.state).seq)
    }

    /// Writes the commits that wait as one record, through the store's shared parts: what a reader of the store
    /// calls before anything it read leaves the machine. Nothing to write is no write. Refused with
    /// [`words::STOPPED`] by a store stopped after a write that failed, while any commit waits.
    pub fn drain_waiting(&self) -> Result<(), Refusal> {
        self.inner.drain()
    }

    /// How long until the oldest waiting commit reaches the bound ([`WriteHandle::wait_reads_for`]): zero when it
    /// has, `None` when no commit waits.
    pub fn waiting_due_in(&self) -> Option<Duration> {
        hold(&self.inner.tail).due_in(Instant::now())
    }
}

impl WriteHandle {
    /// Applies a change as [`WriteHandle::apply_proved`] does, except that on the journal, with a bound above zero,
    /// its record may WAIT: the change is checked, applied and published at once, and its record goes to the disk
    /// in one frame with the next record that must be durable. A change that waits gives [`Landed::Waiting`]: no
    /// [`ProofOfCommit`], so nothing that hangs on a proof (a hand-over of custody, the Gate's last proof) moves
    /// with it. A crash may lose it, with the commits that waited after it, never one before. The caller hands in
    /// only a change that may be lost so (a plain read's receipt); the store does not judge that.
    ///
    /// Its step profile reads where the build begins and where the moment is published; the journal's append and
    /// sync are read by the commit that writes it.
    pub fn apply_or_wait(&mut self, change: crate::Change) -> Result<Landed, Refusal> {
        let steps = self.steps.take();
        Step::StoreBuild.begins(steps.as_ref());
        let _call = WritingCall(self.inner.clone());
        let (committed, bodies, waits) = self.apply_change(change, true, steps.as_ref(), true)?;
        Ok(if waits {
            Landed::Waiting(committed)
        } else {
            Landed::Proved(self.proof_of(committed, bodies))
        })
    }

    /// What a change that writes nothing is refused for, as [`WriteHandle::apply`] refuses it: a store that takes no
    /// more writes ([`words::STOPPED`]) and an expectation that does not hold ([`words::STALE`]). Nothing is written,
    /// counted or published: the Gate asks it for a plain read that leaves no row, whose pins are still judged.
    pub fn check_expects(&self, expects: &[Expectation]) -> Result<(), Refusal> {
        self.inner.engine.seam().alive()?;
        hold(&self.inner.state).expects_hold(expects, self.relaxed)
    }

    /// Writes the commits that wait as one record ([`Store::drain_waiting`]).
    pub fn drain_waiting(&mut self) -> Result<(), Refusal> {
        self.inner.drain()
    }

    /// Writes the commits that wait once the oldest has waited the bound ([`WriteHandle::wait_reads_for`]). A host
    /// calls it at each turn of its loop and wakes for it; a store whose owner never calls it keeps no bound of age.
    pub fn drain_waiting_if_due(&mut self) -> Result<(), Refusal> {
        let due = hold(&self.inner.tail)
            .due_in(Instant::now())
            .is_some_and(|left| left.is_zero());
        if due { self.inner.drain() } else { Ok(()) }
    }

    /// How long the oldest waiting commit may wait before [`WriteHandle::drain_waiting_if_due`] writes it ([`DEFAULT_READ_WAIT`]
    /// until this is called); zero: no commit waits from here on. A bound kept by whoever calls that at its turns:
    /// a store driven by commits alone, with no turn, writes its waiting commits only with the next record that
    /// must be durable, at a drain, or at the drop of its write handle.
    pub fn wait_reads_for(&mut self, bound: Duration) {
        hold(&self.inner.tail).bound = bound;
    }

    /// One commit's record, under the tail held: it waits when `may_wait` and the engine and the bound let it (true),
    /// else it is appended with every waiting commit before it as one record (false). Published once, after either.
    pub(super) fn commit_change(
        &mut self,
        commit: Grouped,
        next: State,
        steps: Option<&StepHandle>,
        may_wait: bool,
    ) -> Result<bool, Refusal> {
        let inner = self.inner.clone();
        let mut tail = hold(&inner.tail);
        let waits = may_wait && inner.engine.groups() && !tail.bound.is_zero();
        let len = if waits {
            inner.encoded_len(&commit)?
        } else {
            0
        };
        let waits = waits && !tail.full_with(len);
        if waits {
            no_disk_of_its_own(steps);
            tail.push(commit, len);
        } else if let Some(record) = tail.record_with(Some(commit)) {
            inner.append(&mut tail, &record, steps)?;
        }
        timed_part(2, || *hold(&inner.state) = next);
        drop(tail);
        inner.engine.seam().reached(CommitStep::Published)?;
        Ok(waits)
    }

    /// The proof of a commit on the disk ([`WriteHandle::apply_proved`]).
    pub(super) fn proof_of(
        &self,
        committed: Committed,
        bodies: std::collections::BTreeSet<core_base::fingerprint::Id>,
    ) -> ProofOfCommit {
        let witness = self
            .witness
            .as_ref()
            .map(|k| k.witness(committed.seq, &bodies));
        ProofOfCommit {
            committed,
            bodies,
            witness,
        }
    }
}
