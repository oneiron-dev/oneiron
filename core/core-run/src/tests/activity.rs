//! Record the same keys before and after a real Run batch, including the Store's stamps.

use super::*;
use crate::activity::{Activity, Life, Observation, Span, Transition, fold, transition};
use core_rows::form::{decode, encode};
use core_rows::time::{Measured, NotMeasured};

fn stamped<T: Serialize + serde::de::DeserializeOwned>(
    view: &Snapshot,
    key: RowKey,
) -> Option<(T, Moment)> {
    let row = view.get(&key)?;
    Some((row.read_in_form().unwrap(), row.stamp.when))
}

struct Image {
    row: TryRow,
    at: Moment,
    wait: Option<(WaitRow, Moment)>,
    journal: Option<(JournalEntry, Moment)>,
}

impl Image {
    fn read(view: &Snapshot, t: TryId, entry: u32) -> Option<Self> {
        let (row, at) = stamped(view, try_key(t))?;
        Some(Self {
            row,
            at,
            wait: stamped(view, wait::wait_key(t)),
            journal: stamped(view, rows::journal_key(t, entry)),
        })
    }

    fn observation(&self) -> Observation<'_> {
        Observation {
            row: &self.row,
            at: Some(self.at),
            wait: self.wait.as_ref().map(|(w, at)| (w, Some(*at))),
            journal: self.journal.as_ref().map(|(j, at)| (j, Some(*at))),
        }
    }
}

struct History {
    at: TryRef,
    previous: Snapshot,
    receipts: Vec<Transition>,
}

impl History {
    fn new(a: &mut Bench, kind: WorkKind) -> Self {
        let previous = a.view();
        let t = a.enqueue(new_work("observed", kind), 1);
        let mut history = Self {
            at: a.tr(t).reference(),
            previous,
            receipts: vec![],
        };
        history.record(a);
        history
    }

    fn record(&mut self, a: &Bench) {
        let t = self.at.try_id;
        let key = read_try(&self.previous, t).map_or(0, |row| row.journal_entries);
        let old = Image::read(&self.previous, t, key);
        let view = a.view();
        let new = Image::read(&view, t, key).unwrap();
        let fence = a.work(new.row.work()).executor().unwrap().fence;
        self.receipts.push(transition(
            old.as_ref().map(Image::observation),
            new.observation(),
            fence,
        ));
        self.previous = view;
    }

    fn started(a: &mut Bench, kind: WorkKind, holder: Holder) -> Self {
        let mut history = Self::new(a, kind);
        let t = history.at.try_id;
        a.claim(t, holder, 2);
        history.record(a);
        a.start(t, holder, 3);
        history.record(a);
        history
    }

    fn review(&self, now: u64) -> Activity {
        fold(self.at, Some(Moment(now)), &self.receipts)
    }
}

fn span(life: Life, from: u64, until: Option<u64>) -> Span {
    Span {
        life,
        from: Moment(from),
        until: until.map(Moment),
    }
}

#[test]
fn a_single_commit_start_needs_its_own_journal_stamp_and_governing_fence() {
    let mut a = Bench::a();
    let new = new_work("one-commit", effect());
    let holder = worker(ma(), "boot");
    let (t, batch) =
        enqueue_and_start(&a.view(), &a.here(1), new, holder, LEASE, true, None).unwrap();
    a.apply(Ok(batch), 2);
    let first = Image::read(&a.view(), t, 0).unwrap();
    let at = first.row.reference();
    let start = first.observation();
    let review = |image, fence| fold(at, Some(Moment(3)), &[transition(None, image, fence)]);
    let current = review(start, at.fence);
    assert!(current.complete);
    assert_eq!(current.spans, [span(Life::Running, 2, None)]);
    assert_eq!(current.lease_end, Some(Moment(1 + LEASE)));
    assert_eq!(review(start, at.fence + 1).lease_end, None);
    let journal = start.journal.map(|(entry, _)| (entry, None));
    let unstamped = review(Observation { journal, ..start }, at.fence);
    assert!(!unstamped.complete);
    assert_eq!(unstamped.last_signal, None);
}

#[test]
fn renewal_is_a_signal_even_with_the_same_deadline_but_provenance_is_not() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot");
    let mut h = History::started(&mut a, effect(), holder);
    let at = h.at;
    a.apply(renew(&a.view(), &a.here(4), at, &holder, 1), 5);
    h.record(&a);
    let model = "private-model";
    let made = Some((model.to_owned(), None));
    a.apply(keep_made_with(&a.view(), &a.here(6), at, made, None), 6);
    h.record(&a);
    let activity = h.review(7);
    assert!(activity.complete);
    assert_eq!(activity.last_signal, Some(Moment(5)));
    assert_eq!(activity.lease_end, Some(Moment(2 + LEASE)));
    assert_eq!(
        activity.spans,
        [
            span(Life::Ready, 1, Some(2)),
            span(Life::Claimed, 2, Some(3)),
            span(Life::Running, 3, None),
        ]
    );
    assert_eq!(h.review(2 + LEASE).lease_end, None);
    assert_eq!(fold(at, None, &h.receipts).lease_end, None);
    let other = TryRef {
        fence: at.fence + 1,
        ..at
    };
    assert_eq!(fold(other, Some(Moment(7)), &h.receipts).lease_end, None);
    let stored = encode(&h.receipts).unwrap();
    assert!(!stored.windows(model.len()).any(|w| w == model.as_bytes()));
}

#[test]
fn each_wait_ends_once_on_wake_or_close_and_replays_without_the_target() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot");
    let mut h = History::started(&mut a, effect(), holder);
    let at = h.at;
    let person = WaitFor::Person(id("reviewer"));
    a.apply(park(&a.view(), &a.here(4), at, person.clone()), 4);
    h.record(&a);
    let parked = h.review(6);
    assert_eq!(parked.life, Life::PersonWait);
    assert_eq!(parked.lease_end, None);
    assert_eq!(parked.spans.last(), Some(&span(Life::PersonWait, 4, None)));
    let wake = wake_held_by(&a.view(), &a.here(7), at.try_id, &person, LEASE, holder);
    a.apply(wake, 7);
    h.record(&a);
    h.receipts.push(h.receipts.last().unwrap().clone());
    assert_eq!(h.review(8).lease_end, Some(Moment(7 + LEASE)));
    let key = b"private-wait-key";
    let row = WaitFor::Row(RowKey::new(Name::new("test.signal"), key.to_vec()));
    a.apply(park(&a.view(), &a.here(9), at, row), 9);
    h.record(&a);
    assert_eq!(h.review(10).life, Life::OtherWait);
    a.apply(cancel(&a.view(), &a.here(11), a.tr(at.try_id).work()), 11);
    h.record(&a);
    let stored = encode(h.receipts.as_slice()).unwrap();
    assert!(!stored.windows(key.len()).any(|w| w == key));
    let replay: Vec<Transition> = decode(&stored).unwrap();
    let result = fold(at, Some(Moment(50)), &replay);
    assert_eq!(result, h.review(12));
    assert!(result.complete);
    assert_eq!(result.life, Life::Cancelled);
    assert_eq!(result.ended_at, Some(Moment(11)));
    assert_eq!(
        result.spans[2..],
        [
            span(Life::Running, 3, Some(4)),
            span(Life::PersonWait, 4, Some(7)),
            span(Life::Running, 7, Some(9)),
            span(Life::OtherWait, 9, Some(11)),
        ]
    );
}

#[test]
fn a_person_claim_is_not_a_person_wait_and_a_restart_is_not_a_wake() {
    for reason in [
        WaitFor::Kind(Name::new("test.change")),
        WaitFor::DueTime(Moment(6)),
    ] {
        let mut a = Bench::a();
        let holder = Holder::person(ma(), id("operator"), id("boot"));
        let mut h = History::started(&mut a, effect(), holder);
        assert_eq!(h.review(3).life, Life::Running);
        assert_eq!(h.review(3).lease_end, None);
        a.apply(park(&a.view(), &a.here(4), h.at, reason), 4);
        h.record(&a);
        assert!(after_restart(&a.view(), &a.here(8), id("new")).is_empty());
        assert_eq!(h.review(8).life, Life::OtherWait);
        assert_eq!(h.review(8).spans.last().unwrap().until, None);
    }
}

#[test]
fn restart_records_a_lapse_or_an_unconfirmed_try_never_the_replacements_lease() {
    for kind in [effect(), retaken()] {
        let mut a = Bench::a();
        let mut h = History::started(&mut a, kind, worker(ma(), "old"));
        let mut recovery = after_restart(&a.view(), &a.here(4), id("new"));
        let (next, batch) = recovery.pop().unwrap().1.unwrap();
        a.apply(Ok(batch), 5);
        h.record(&a);
        if let Some(next) = next {
            a.claim(next, worker(ma(), "new"), 6);
            assert_eq!(h.review(7).life, Life::Lapsed);
            assert_eq!(h.review(7).ended_at, Some(Moment(5)));
            let other = a.tr(next).reference();
            assert_eq!(
                fold(other, Some(Moment(7)), &h.receipts).life,
                Life::Unknown
            );
        } else {
            assert_eq!(h.review(5).life, Life::Unconfirmed);
            assert_eq!(h.review(5).ended_at, None);
            a.apply(
                write_off(&a.view(), &a.here(6), h.at.try_id, id("owner")),
                6,
            );
            h.record(&a);
            assert_eq!(h.review(7).life, Life::WrittenOff);
            assert_eq!(h.review(7).ended_at, Some(Moment(6)));
        }
        assert!(h.review(7).complete);
        assert_eq!(h.review(7).lease_end, None);
    }
}

#[test]
fn a_missing_wait_reason_or_stamp_never_becomes_a_classified_wait() {
    let mut a = Bench::a();
    let mut h = History::started(&mut a, effect(), worker(ma(), "boot"));
    let at = h.at;
    let old = Image::read(&a.view(), at.try_id, 1).unwrap();
    a.apply(
        park(&a.view(), &a.here(4), at, WaitFor::Person(id("reviewer"))),
        4,
    );
    let new = Image::read(&a.view(), at.try_id, 1).unwrap();
    let park = new.observation();
    for wait in [None, park.wait.map(|(wait, _)| (wait, None))] {
        let missing = Observation { wait, ..park };
        h.receipts
            .push(transition(Some(old.observation()), missing, at.fence));
        let result = h.review(6);
        assert!(!result.complete);
        assert_eq!(result.life, Life::Unknown);
        assert!(result.spans.iter().all(|s| s.until.is_some()));
        h.receipts.pop();
    }
    h.record(&a);
    assert!(!fold(at, Some(Moment(6)), &h.receipts[1..]).complete);
}

#[test]
fn a_measured_length_cannot_supply_a_missing_end_stamp() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot");
    let mut h = History::started(&mut a, effect(), holder);
    let at = h.at;
    let old = Image::read(&a.view(), at.try_id, 1).unwrap();
    let closing = end(&a.view(), &a.here(7), at, &holder, EndHow::Done).unwrap();
    let waited = Measured::NotMeasured(NotMeasured::SpannedARestart);
    a.apply(
        close_timed(at.try_id, Measured::Micros(999_999), waited, closing),
        9,
    );
    let new = Image::read(&a.view(), at.try_id, 1).unwrap();
    let missing = Observation {
        at: None,
        ..new.observation()
    };
    h.receipts
        .push(transition(Some(old.observation()), missing, at.fence));
    assert!(!h.review(10).complete);
    assert_eq!(h.review(10).ended_at, None);
    h.receipts.pop();
    h.record(&a);
    assert_eq!(h.review(10).life, Life::Done);
    assert_eq!(h.review(10).ended_at, Some(Moment(9)));
}

#[test]
fn stand_down_ends_the_old_try_under_the_new_fence() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let mut h = History::started(&mut a, retaken(), worker(ma(), "boot"));
    let t = h.at.try_id;
    let work = a.tr(t).work();
    carry(&a, &mut b, work, 4);
    let machines = MachinePart::default();
    let (_, batch) = take_over(&b.view(), &b.here(101), work, &machines, 0, LEASE).unwrap();
    b.apply(Ok(batch), 101);
    carry(&b, &mut a, work, 101);
    let fence = a.work(work).executor().unwrap().fence;
    let current = TryRef { try_id: t, fence };
    assert_ne!(current, h.at);
    assert_eq!(
        fold(current, Some(Moment(101)), &h.receipts).lease_end,
        None
    );
    a.apply(stand_down(&a.view(), &a.here(102), t), 103);
    h.record(&a);
    let result = fold(current, Some(Moment(104)), &h.receipts);
    assert_eq!(result.life, Life::StoodDown);
    assert_eq!(result.ended_at, Some(Moment(103)));
    assert_eq!(result.lease_end, None);
}

proptest::proptest! {
    #[test]
    fn same_stamp_moves_and_renewals_do_not_split_a_run(
        times in proptest::collection::btree_set(4..60u64, 1..8),
    ) {
        let mut a = Bench::a();
        let holder = worker(ma(), "boot");
        let mut h = History::started(&mut a, effect(), holder);
        let at = h.at;
        let reason = WaitFor::Person(id("operator"));
        for &when in &times {
            a.apply(renew(&a.view(), &a.here(when), at, &holder, LEASE), when);
            h.record(&a);
            a.apply(park(&a.view(), &a.here(when), at, reason.clone()), when);
            h.record(&a);
            let wake = wake_held_by(&a.view(), &a.here(when), at.try_id, &reason, LEASE, holder);
            a.apply(wake, when);
            h.record(&a);
        }
        let result = h.review(60);
        assert!(result.complete);
        assert_eq!(result.last_signal, times.last().copied().map(Moment));
        assert_eq!(result.spans[2..], [span(Life::Running, 3, None)]);
    }
}
