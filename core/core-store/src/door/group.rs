//! The commits that wait (row read-receipts-reach-disk-as-one-group). A plain read's commit is checked, applied and
//! published at once, as every commit is, but its record is not appended: it waits here, in commit order, with the
//! one writer. The next record that must be durable takes every waiting commit with it as ONE record
//! ([`Record::Group`]): one frame, one sync. Only the journal waits ([`crate::engine::Engine::groups`]); the engine
//! in memory and LMDB commit every change at once.
//!
//! The waiting commits go to the disk with the next commit that does not wait, in its record (before it is
//! published); as their own record before a table of kinds or a prune is appended, and before a compaction or an
//! image captures the moment; when [`MOST_WAITING`] commits or [`MOST_WAITING_BYTES`] bytes would wait, unless the
//! caller holds them for one group, as the calls of one line are ([`WriteHandle::hold_waiting`]); when the oldest has
//! waited the bound ([`WriteHandle::drain_waiting_if_due`]); when the caller drains them ([`Store::drain_waiting`],
//! [`WriteHandle::drain_waiting`]); and once at the drop of a write handle that still writes. A write of them that
//! fails stops the store, as a failed append does: they stay listed as waiting, so [`Store::durable_seq`] never names
//! them and every later drain is refused.

use super::{
    Inner, Landed, ProofOfCommit, Store, WriteHandle, WritingCall, count_journal, frees_space,
    timed_part,
};
use crate::engine::{CommitStep, Room, hold};
use crate::state::over::BlobRows;
use crate::state::{Grouped, Record, State};
use crate::{Committed, Op, words};
use core_base::register::Refusal;
use core_rows::store::Expectation;
use core_rows::time::{Step, StepHandle};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The steps of a commit that waits for the disk: `journal_append` and `journal_sync` begin and end back to back, with
/// nothing done between their marks (no append and no sync of its own: the commit that writes the group shows them),
/// then `publish`. The call's chain stays whole and its steps keep summing to its span.
fn no_disk_of_its_own(steps: Option<&StepHandle>) {
    for step in [Step::JournalAppend, Step::JournalSync, Step::Publish] {
        step.begins(steps);
    }
}

/// The most commits that wait at once, unless they are held ([`WriteHandle::hold_waiting`]): the commit that brings
/// them to this many is written with them.
pub(crate) const MOST_WAITING: usize = 256;
/// The most bytes of encoded commits that wait at once, unless they are held: the commit that brings them to this many
/// is written with them.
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
    /// True while the waiting commits are held for one group, whatever their size ([`WriteHandle::hold_waiting`]).
    held: bool,
}

impl Tail {
    pub(super) fn new(next_record: u64) -> Tail {
        Tail {
            next_record,
            waiting: Vec::new(),
            bytes: 0,
            oldest: None,
            bound: DEFAULT_READ_WAIT,
            held: false,
        }
    }

    /// The last commit on the disk, when `live` is the commit readers see.
    fn durable(&self, live: u64) -> u64 {
        self.waiting.first().map_or(live, |first| first.seq - 1)
    }

    /// True when one more commit of `len` bytes brings the waiting ones to a bound of size; held ones have none.
    fn full_with(&self, len: usize) -> bool {
        !self.held
            && (self.waiting.len() + 1 >= MOST_WAITING || self.bytes + len >= MOST_WAITING_BYTES)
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

    /// Zero-clone view of the waiting commits followed by `then`: a lone commit as a plain
    /// `Commit`, two or more as a `Group`. `None` when there is none.
    fn record_ref_with<'a>(&'a self, then: Option<&'a Grouped>) -> Option<RecordRef<'a>> {
        let total = self.waiting.len() + usize::from(then.is_some());
        if total > 1 {
            return Some(RecordRef::Group {
                commits: GroupSlice(&self.waiting, then),
            });
        }
        let one = self.waiting.first().or(then)?;
        Some(RecordRef::Commit {
            seq: one.seq,
            ops: &one.ops,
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

/// Borrowing serialization mirror of [`Record::Commit`] and [`Record::Group`], emitting
/// bit-for-bit identical canonical bytes without deep-cloning `Tail::waiting`.
#[derive(serde::Serialize)]
enum RecordRef<'a> {
    Commit {
        seq: u64,
        ops: &'a [Op],
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        any_token: bool,
    },
    Group {
        commits: GroupSlice<'a>,
    },
}

struct GroupSlice<'a>(&'a [Grouped], Option<&'a Grouped>);

impl serde::Serialize for GroupSlice<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let len = self.0.len() + usize::from(self.1.is_some());
        let mut seq = serializer.serialize_seq(Some(len))?;
        for commit in self.0 {
            seq.serialize_element(commit)?;
        }
        if let Some(last) = self.1 {
            seq.serialize_element(last)?;
        }
        seq.end()
    }
}

/// The journal's tally of a record's commits, each under its own kinds, when the record is appended.
fn count_record(record: &Record) {
    let counts = match record {
        Record::Commit { ops, .. } => count_journal(ops),
        Record::Group { commits } => count_journal(commits.iter().flat_map(|commit| &commit.ops)),
        Record::Kinds { .. } | Record::Prune { .. } => return,
    };
    hold(&super::JOURNAL_BYTES).merge(counts);
}

fn count_record_ref(record: &RecordRef<'_>) {
    let counts = match record {
        RecordRef::Commit { ops, .. } => count_journal(*ops),
        RecordRef::Group { commits } => count_journal(
            commits
                .0
                .iter()
                .chain(commits.1)
                .flat_map(|commit| &commit.ops),
        ),
    };
    hold(&super::JOURNAL_BYTES).merge(counts);
}

impl Inner {
    /// Appends `record` as the next record of the journal, under the tail held. A record that holds waiting commits
    /// and cannot be encoded stops the store, as a write of them that fails does.
    pub(super) fn append(
        &self,
        tail: &mut Tail,
        record: &Record,
        steps: Option<&StepHandle>,
        room: Room,
    ) -> Result<(), Refusal> {
        let plain = core_rows::form::encode(record).map_err(|e| {
            if !tail.waiting.is_empty() {
                self.engine.seam().stop();
            }
            Refusal::new(words::IO, format!("a record could not be encoded: {e}"))
        })?;
        Step::JournalAppend.begins(steps);
        timed_part(1, || {
            self.engine
                .append_with_room(tail.next_record, &plain, steps, room)
        })?;
        count_record(record);
        tail.next_record += 1;
        tail.written();
        Ok(())
    }

    /// Appends `tail.waiting` followed by `then` as one canonical record without cloning the
    /// waiting commits. On failure, `tail.waiting` remains intact.
    fn append_tail(
        &self,
        tail: &mut Tail,
        then: Option<&Grouped>,
        steps: Option<&StepHandle>,
        room: Room,
    ) -> Result<(), Refusal> {
        let Some(record) = tail.record_ref_with(then) else {
            return Ok(());
        };
        let plain = core_rows::form::encode(&record).map_err(|e| {
            if !tail.waiting.is_empty() {
                self.engine.seam().stop();
            }
            Refusal::new(words::IO, format!("a record could not be encoded: {e}"))
        })?;
        Step::JournalAppend.begins(steps);
        timed_part(1, || {
            self.engine
                .append_with_room(tail.next_record, &plain, steps, room)
        })?;
        count_record_ref(&record);
        tail.next_record += 1;
        // Only a successful append releases the cap, including a drain without a publication.
        if !tail.waiting.is_empty() {
            self.durable_limit.store(u64::MAX, Ordering::Release);
        }
        tail.written();
        Ok(())
    }

    /// Writes the waiting commits as their own record, under the tail held; nothing when none waits. Refused, with
    /// nothing written, by a store that writes no more. Drawn from the room kept back so waiting read receipts
    /// never block an erase's compaction at a full place.
    pub(super) fn write_waiting(&self, tail: &mut Tail) -> Result<(), Refusal> {
        if tail.waiting.is_empty() {
            return Ok(());
        }
        self.engine.seam().alive()?;
        self.append_tail(tail, None, None, Room::Reserve)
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
        // Don't wait behind an append. Pair the cap with a single publication, even if a
        // drain and the start of another group both raced this read.
        loop {
            let (epoch, state) = self.inner.load_state_with_epoch();
            let limit = self.inner.durable_limit.load(Ordering::Acquire);
            if self.snapshot_epoch() == epoch {
                return state.seq.min(limit);
            }
        }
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
    /// only a change that may be lost so (a plain read's receipt; an act of a line of calls, which is answered once
    /// the line is on the disk); the store does not judge that. A change that may free large bytes never waits: their
    /// files go as it is published, and a crash after that must not bring the row back without them.
    ///
    /// Its step profile reads where the build begins and where the moment is published; the journal's append and
    /// sync are read by the commit that writes it.
    pub fn apply_or_wait(&mut self, change: crate::Change) -> Result<Landed, Refusal> {
        let steps = self.steps.take();
        Step::StoreBuild.begins(steps.as_ref());
        let _call = WritingCall(self.inner.clone());
        let may_wait = !self.may_free_bytes(&change.ops);
        let (committed, bodies, waits) =
            self.apply_change(change, true, steps.as_ref(), may_wait, Room::Reserve)?;
        Ok(if waits {
            Landed::Waiting(committed)
        } else {
            Landed::Proved(self.proof_of(committed, bodies))
        })
    }

    /// Like [`WriteHandle::apply_or_wait`], for an ordinary write inside a held line of calls:
    /// checked against ordinary room unless it only frees space.
    pub fn apply_in_line(&mut self, change: crate::Change) -> Result<Landed, Refusal> {
        let steps = self.steps.take();
        Step::StoreBuild.begins(steps.as_ref());
        let _call = WritingCall(self.inner.clone());
        let may_wait = !self.may_free_bytes(&change.ops);
        let room = if frees_space(&change.ops) { Room::Reserve } else { Room::Ordinary };
        let (committed, bodies, waits) =
            self.apply_change(change, true, steps.as_ref(), may_wait, room)?;
        Ok(if waits {
            Landed::Waiting(committed)
        } else {
            Landed::Proved(self.proof_of(committed, bodies))
        })
    }

    /// True when a step of `ops` may take the last use of large bytes: a delete of a row that uses some, or a drop.
    fn may_free_bytes(&self, ops: &[Op]) -> bool {
        let state = self.inner.now();
        ops.iter().any(|op| match op {
            Op::Delete { key } => state
                .lower
                .try_get::<BlobRows>(&state.blob_rows, key)
                .map_or(true, |blobs| blobs.is_some()),
            Op::DropBlob { .. } | Op::DropBlobFor { .. } => true,
            _ => false,
        })
    }

    /// What a change that writes nothing is refused for, as [`WriteHandle::apply`] refuses it: a store that takes no
    /// more writes ([`words::STOPPED`]) and an expectation that does not hold ([`words::STALE`]). Nothing is written,
    /// counted or published: the Gate asks it for a plain read that leaves no row, whose pins are still judged.
    pub fn check_expects(&self, expects: &[Expectation]) -> Result<(), Refusal> {
        self.inner.engine.seam().alive()?;
        let own = self.inner.now_telling();
        let checked = own.expects_hold(expects, self.relaxed);
        match own.lower.fault() {
            Some(unread) => Err(unread.to_a_writer()),
            None => checked,
        }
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

    /// Holds the commits that wait for one group (`on`), or lets go of them. While they are held they reach no bound
    /// of size, so a caller that lets go and drains writes them as ONE record; a record that must be durable takes
    /// them along as ever. The answer says whether they are held: only on an engine that groups, with a bound above
    /// zero ([`WriteHandle::wait_reads_for`]); elsewhere no commit waits. It writes nothing.
    pub fn hold_waiting(&mut self, on: bool) -> bool {
        let mut tail = hold(&self.inner.tail);
        tail.held = on && self.inner.engine.groups() && !tail.bound.is_zero();
        tail.held
    }

    /// Pre-flight room check before writing side effects (such as `ERASE_DEBT`) so `store.no_room`
    /// never persists phantom erase debt.
    pub(super) fn check_room_for(&self, commit: &Grouped, room: Room) -> Result<(), Refusal> {
        if room != Room::Ordinary {
            return Ok(());
        }
        let inner = self.inner.clone();
        let tail = hold(&inner.tail);
        let needed = inner.encoded_len(commit)?;
        inner.engine.check_room((tail.bytes + needed) as u64)
    }

    /// One commit's record, under the tail held: it waits when `may_wait` and the engine and the bound let it (true),
    /// else it is appended with every waiting commit before it as one record (false). Published once, after either.
    pub(super) fn commit_change(
        &mut self,
        commit: Grouped,
        next: State,
        steps: Option<&StepHandle>,
        may_wait: bool,
        room: Room,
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
            if room == Room::Ordinary {
                inner.engine.check_room((tail.bytes + len) as u64)?;
            }
            no_disk_of_its_own(steps);
            tail.push(commit, len);
            // Install the cap before the first waiting commit becomes visible.
            if tail.waiting.len() == 1 {
                inner
                    .durable_limit
                    .store(tail.durable(next.seq), Ordering::Release);
            }
        } else {
            inner.append_tail(&mut tail, Some(&commit), steps, room)?;
        }
        timed_part(2, || inner.publish(next));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::JournalBytes;
    use crate::tests::{JOURNAL, K, T, WORK, commit, key, place, put, stamp};
    use crate::{Batch, BlobHash, Change, Row, RowKey, View};
    use core_rows::readers::Readers;
    use core_rows::scope::{Axis, Moment};
    use core_secret::FileKey;
    use proofs_harness::proptest::{self, prelude::*};

    proptest! {
        #[test]
        fn borrowed_tail_encodes_exactly_like_the_owned_journal_record(
            entries in prop::collection::vec((any::<u64>(), any::<bool>(), any::<Vec<u8>>()), 1..20),
        ) {
            use core_rows::form::encode;
            let commits: Vec<_> = entries.into_iter().map(|(seq, any_token, key)| Grouped {
                seq,
                any_token,
                ops: vec![Op::Owe { work: WORK, key }],
            }).collect();
            let owned = match commits.as_slice() {
                [one] => Record::Commit {
                    seq: one.seq,
                    ops: one.ops.clone(),
                    any_token: one.any_token,
                },
                _ => Record::Group { commits: commits.clone() },
            };
            let expected = encode(&owned).unwrap();
            let mut tail = Tail::new(1);
            tail.waiting = commits;
            // Draining waiting reads and appending a final write must use the same wire form.
            let drained = tail.record_ref_with(None).unwrap();
            prop_assert_eq!(encode(&drained).unwrap(), &expected[..]);
            let last = tail.waiting.pop();
            let appended = tail.record_ref_with(last.as_ref()).unwrap();
            prop_assert_eq!(encode(&appended).unwrap(), expected);
        }

        #[test]
        fn count_journal_matches_canonical_op_encoded_len_for_every_op_variant(
            bytes in prop::collection::vec(any::<u8>(), 0..300),
            body_len in prop::sample::select(vec![0, 255, 256, 65535, 65536]),
            through in any::<u64>(),
            held in any::<bool>(),
        ) {
            let mut place = place();
            let mut stamp = stamp();
            stamp.when = Moment(through);
            place.project = Axis::One(stamp.who);
            let readers = held.then(|| {
                Readers::named([stamp.who])
                    .meet(&Readers::roster(place.world))
                    .meet(&Readers::level(1))
            });
            let row = Row::new(K, place, stamp, vec![0xff; body_len]).with_readers(readers);
            let key = RowKey::new(T, bytes.clone());
            let hash = BlobHash::of(&bytes);
            let at = Moment(body_len as u64);
            let ops = [
                ("test.kind", Op::Put { key: key.clone(), row }),
                ("delete test.thing", Op::Delete { key: key.clone() }),
                ("store.owe", Op::Owe { work: WORK, key: bytes.clone() }),
                ("store.clear", Op::Clear { work: WORK, key: bytes.clone(), token: stamp.who }),
                ("store.cursor", Op::Acknowledge { reader: bytes.clone(), through, at }),
                ("store.cursor", Op::Resync { reader: bytes, through, at }),
                ("store.blob_use", Op::UseBlob { hash }),
                ("store.blob_use", Op::DropBlob { hash }),
                ("store.blob_use", Op::UseBlobFor { key: key.clone(), hash }),
                ("store.blob_use", Op::DropBlobFor { key, hash }),
            ];
            // Use private totals: other tests append the very same kinds concurrently.
            for (kind, op) in &ops {
                let expected = core_rows::form::encode(op).unwrap().len() as u64;
                let mut totals = JournalBytes::new();
                totals.merge(count_journal([op]));
                prop_assert_eq!(totals.by_kind(), [((*kind).to_owned(), 1, expected)]);
            }
        }
    }

    /// Applies one change whose record may wait: true when it does.
    fn waits(w: &mut WriteHandle, batch: Batch) -> bool {
        let landed = w.apply_or_wait(Change::from_batch(batch, &stamp()));
        matches!(landed.unwrap(), Landed::Waiting(_))
    }

    /// Held, one commit past the bound of bytes and more commits than the bound of number wait, and one record takes
    /// them all. An engine that does not group and a bound of zero hold none.
    #[test]
    fn held_commits_wait_past_the_bounds_of_size_and_go_as_one_record() {
        let dir = tempfile::tempdir().unwrap();
        let (store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
        commit(&mut w, put("a", "1"));
        let records = hold(&w.inner.tail).next_record;

        assert!(w.hold_waiting(true));
        let large = "x".repeat(MOST_WAITING_BYTES);
        assert!(waits(&mut w, put("large", &large)));
        for n in 0..MOST_WAITING {
            assert!(waits(&mut w, put(&n.to_string(), "small")), "{n}");
        }
        assert_eq!(store.durable_seq(), 1);
        assert!(!w.hold_waiting(false));
        w.drain_waiting().unwrap();
        assert_eq!(hold(&w.inner.tail).next_record, records + 1);
        assert_eq!(store.durable_seq(), store.snapshot().seq());

        w.wait_reads_for(Duration::ZERO);
        assert!(!w.hold_waiting(true));
        assert!(!waits(&mut w, put("b", "1")));
        assert!(!Store::open_in_memory().1.hold_waiting(true));
    }

    /// The file of a row's large bytes goes as the row's delete is published: by then the delete is on the disk, with
    /// the commits that waited before it, though they are held.
    #[test]
    fn a_delete_of_a_row_with_large_bytes_never_waits() {
        let dir = tempfile::tempdir().unwrap();
        let (store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
        let hash = w.stage_blob(b"large bytes").unwrap();
        commit(&mut w, put("r", "row").use_blob(key("r"), hash));

        assert!(w.hold_waiting(true));
        assert!(waits(&mut w, put("b", "1")));
        assert!(!waits(&mut w, Batch::new().delete(key("r"))));
        assert_eq!(store.durable_seq(), 3);
        assert!(waits(&mut w, Batch::new().delete(key("b"))));
    }
}
