//! Tests of the Run, named after the invariants of step 3 1.14 they show on one Store (and, for
//! RN-7, RN-12 and RN-13, on two Stores whose work rows are carried by hand as Replica would).

use super::*;
use core_base::fingerprint::Purpose;
use core_base::register::{Refusal, Register, RegisterBuilder};
use core_decls::schedule::{JobDecl, When};
use core_line::{HoldId, HoldState, HoldSummary, LineId};
use core_machine::MachinePart;
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, Change, Committed, Draft, FeedEntry, Row, RowKey, Stamp, View, Want,
};
use core_schedule::Arming;
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

const P: Purpose = Purpose::new("test.run");
const LEASE: u64 = 100;

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn ma() -> MachineId {
    MachineId::of(&[b"machine a"])
}
fn mb() -> MachineId {
    MachineId::of(&[b"machine b"])
}
fn place() -> Place {
    Place::whole_world(id("world"))
}
fn worker(machine: MachineId, boot: &str) -> Holder {
    Holder::worker(machine, id("worker"), id(boot))
}
fn retaken() -> WorkKind {
    WorkKind::new(Name::new("test.sweep"))
        .may_be_taken_again()
        .tried_again_on(Name::new("test.flaky"))
}
fn effect() -> WorkKind {
    WorkKind::new(Name::new("test.send"))
}
fn new_work(name: &str, kind: WorkKind) -> NewWork {
    NewWork {
        work: WorkId::of(&[name.as_bytes()]),
        kind,
        place: place(),
        paid: false,
        named: BTreeSet::from([ma(), mb()]),
        root: None,
        started_under: StartedUnder {
            act: id("act"),
            grant: Some(id("grant")),
        },
        parent: None,
    }
}
fn word<T: Debug>(r: Result<T, Refusal>) -> Name {
    r.expect_err("the move is refused").word
}

/// One machine's store, and the Gate's part of applying batches, as a test needs it.
struct Bench {
    store: Store,
    write: WriteHandle,
    machine: MachineId,
    copy: CopyState,
}

impl Bench {
    fn new(machine: MachineId, copy: &str) -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench {
            store,
            write,
            machine,
            copy: CopyState {
                storage: id(copy),
                joined: true,
            },
        }
    }
    fn a() -> Bench {
        Bench::new(ma(), "copy a")
    }
    fn b() -> Bench {
        Bench::new(mb(), "copy b")
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn here(&self, now: u64) -> Here {
        Here {
            machine: self.machine,
            copy: self.copy,
            now: Moment(now),
        }
    }
    fn try_apply(&mut self, batch: Batch, now: u64) -> Result<Committed, Refusal> {
        let stamp = Stamp {
            who: id("gate"),
            when: Moment(now),
            basis: id("act"),
            machine: self.machine.0,
        };
        self.write.apply(Change::from_batch(batch, &stamp))
    }
    fn apply(&mut self, batch: Result<Batch, Refusal>, now: u64) {
        self.try_apply(batch.expect("the move is allowed"), now)
            .expect("the batch lands");
    }
    fn work(&self, work: WorkId) -> WorkRow {
        read_work(&self.view(), work).expect("the work row is here")
    }
    fn tr(&self, try_id: TryId) -> TryRow {
        read_try(&self.view(), try_id).expect("the try is here")
    }
    fn enqueue(&mut self, new: NewWork, now: u64) -> TryId {
        let (try_id, batch) =
            enqueue(&self.view(), &self.here(now), new, LEASE).expect("enqueue is allowed");
        self.apply(Ok(batch), now);
        try_id
    }
    fn claim(&mut self, try_id: TryId, holder: Holder, now: u64) {
        self.apply(
            claim(&self.view(), &self.here(now), try_id, holder, LEASE, None),
            now,
        );
    }
    fn start(&mut self, try_id: TryId, holder: Holder, now: u64) {
        let at = self.tr(try_id).reference();
        match start(&self.view(), &self.here(now), at, &holder, true, None)
            .expect("the start is allowed")
        {
            Started::Running(batch) => self.apply(Ok(batch), now),
            Started::Revoked(_) => panic!("the Grant is live in this test"),
        }
    }
    /// Enqueue, claim and start: a running try held by a worker of boot 1.
    fn running(&mut self, new: NewWork, now: u64) -> TryId {
        let try_id = self.enqueue(new, now);
        let holder = worker(self.machine, "boot 1");
        self.claim(try_id, holder, now);
        self.start(try_id, holder, now);
        try_id
    }
}

/// Carries a work's row from one machine to another, as Replica's `receive` would: settled with
/// the copy that is there (RN-12).
fn carry(from: &Bench, to: &mut Bench, work: WorkId, now: u64) {
    let arriving = from
        .view()
        .get(&work_key(work))
        .expect("the sender holds the row");
    let row: WorkRow = match to.view().get(&work_key(work)) {
        Some(local) => {
            settle(&local, &arriving, Moment(now)).expect("two copies of one work settle")
        }
        None => arriving.read_in_form().expect("the row reads"),
    };
    let batch =
        Batch::new().put(Draft::in_form(work_key(work), KIND_WORK, arriving.place, &row).unwrap());
    to.try_apply(batch, now).expect("the carried row lands");
}

/// A change of a row in a commit later than any these tests make before it: a wait wakes only on
/// a change after its park.
fn feed(key: RowKey, kind: Name) -> FeedEntry {
    FeedEntry {
        seq: 1_000_000,
        key,
        kind,
        deleted: false,
    }
}

fn hold(state: HoldState, held_for: Id) -> HoldSummary {
    HoldSummary {
        hold: HoldId::of(&[b"hold"]),
        line: LineId::of(&[b"line"]),
        amount: 5,
        state,
        held_for,
        payer: id("payer"),
    }
}

// ---------------------------------------------------------------------------------------------
// The tables
// ---------------------------------------------------------------------------------------------

#[test]
fn the_two_tables_have_no_faults_and_every_invariant_has_one_id() {
    assert!(
        EXECUTOR_LIFE.faults(INVARIANTS).is_empty(),
        "{:?}",
        EXECUTOR_LIFE.faults(INVARIANTS)
    );
    assert!(
        TRY_LIFE.faults(INVARIANTS).is_empty(),
        "{:?}",
        TRY_LIFE.faults(INVARIANTS)
    );
    let ids: BTreeSet<&str> = INVARIANTS.iter().map(|i| i.id).collect();
    assert_eq!(ids.len(), 17);
    let names: BTreeSet<Name> = words().into_iter().collect();
    assert_eq!(names.len(), words().len(), "a word is declared twice");
    assert!(words().iter().all(|w| w.is_under(&NOTION)));
}

#[test]
fn rn_11_the_work_row_travels_and_everything_of_a_try_stays() {
    let kinds = kinds();
    let travels = |name: &Name| {
        kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("declared")
            .travels()
    };
    assert!(travels(&KIND_WORK), "who the executor is travels (RN-11)");
    for local in [
        KIND_TRY,
        KIND_JOURNAL,
        KIND_READY,
        KIND_WAIT,
        KIND_WAIT_INDEX,
        KIND_SERVED,
        KIND_OWNED,
    ] {
        assert!(!travels(&local), "{local} stays on one machine");
    }
    let mut a = Bench::a();
    let try_id = a.enqueue(new_work("w", retaken()), 0);
    let row = a.work(WorkId::of(&[b"w"]));
    let executor = row.executor().expect("named at the first try");
    assert_eq!(
        (executor.machine, executor.fence, executor.lease_end),
        (ma(), 1, Moment(LEASE))
    );
    assert_eq!(
        row.latest().map(|s| (s.id, s.state)),
        Some((try_id, TryState::Ready))
    );
}

// ---------------------------------------------------------------------------------------------
// One Store
// ---------------------------------------------------------------------------------------------

/// Old-fix property RN6: a Run journals each start before acting and never starts a try again when recovery finds that start already recorded.
#[test]
fn rn_1_a_try_starts_at_most_once_and_a_closed_try_stays_closed() {
    let mut a = Bench::a();
    let try_id = a.enqueue(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    a.claim(try_id, holder, 0);
    // Two starts built from one view: the journal's "started" must be absent, so one lands.
    let at = a.tr(try_id).reference();
    let view = a.view();
    let first = start(&view, &a.here(1), at, &holder, true, None).unwrap();
    let second = start(&view, &a.here(1), at, &holder, true, None).unwrap();
    let (Started::Running(first), Started::Running(second)) = (first, second) else {
        panic!("both start")
    };
    a.try_apply(first, 1).unwrap();
    assert_eq!(
        a.try_apply(second, 1).unwrap_err().word,
        core_rows::store::words::STALE
    );
    assert_eq!(
        word(start(&a.view(), &a.here(2), at, &holder, true, None)),
        core_base::register::WORD_NO_SUCH_MOVE
    );
    a.apply(end(&a.view(), &a.here(3), at, &holder, EndHow::Done), 3);
    for refused in [
        renew(&a.view(), &a.here(4), at, &holder, LEASE),
        end(&a.view(), &a.here(4), at, &holder, EndHow::Done),
        park(&a.view(), &a.here(4), at, WaitFor::Kind(Name::new("x"))),
    ] {
        assert_eq!(word(refused), words::TRY_CLOSED);
    }
    assert_eq!(
        a.tr(try_id).closed_as(),
        Some(&ClosedAs::Ended(EndHow::Done))
    );
}

/// Old-fix property RN1: the Run claims the selected eligible try by id and allows at most one live try per work item and one holder per try locally.
#[test]
fn rn_2_of_two_claims_built_from_one_view_exactly_one_lands() {
    let mut a = Bench::a();
    let try_id = a.enqueue(new_work("w", effect()), 0);
    let view = a.view();
    let one = claim(
        &view,
        &a.here(1),
        try_id,
        Holder::worker(ma(), id("worker 1"), id("boot")),
        LEASE,
        None,
    )
    .unwrap();
    let two = claim(
        &view,
        &a.here(1),
        try_id,
        Holder::worker(ma(), id("worker 2"), id("boot")),
        LEASE,
        None,
    )
    .unwrap();
    a.try_apply(one, 1).unwrap();
    assert_eq!(
        a.try_apply(two, 1).unwrap_err().word,
        core_rows::store::words::STALE
    );
    assert_eq!(
        a.tr(try_id).holder().map(|h| h.worker),
        Some(id("worker 1"))
    );
    assert!(
        ready(&a.view()).is_empty(),
        "the ready entry left with the claim"
    );
}

/// Old-fix property RN20: a Run admits a successor once per trigger, requires a closed predecessor for retries, and commits the new try, predecessor link, and binding changes together.
#[test]
fn rn_2_try_n_plus_1_is_made_only_after_try_n_is_closed() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"w"]);
    // The same work enqueued twice returns the run that exists; two first enqueues from one view: one lands.
    let view = a.view();
    let (t1, b1) = enqueue(&view, &a.here(0), new_work("w", retaken()), LEASE).unwrap();
    let (t1_again, b2) = enqueue(&view, &a.here(0), new_work("w", retaken()), LEASE).unwrap();
    assert_eq!(t1, t1_again);
    a.try_apply(b1, 0).unwrap();
    assert_eq!(
        a.try_apply(b2, 0).unwrap_err().word,
        core_rows::store::words::STALE
    );
    let (again, empty) = enqueue(&a.view(), &a.here(1), new_work("w", retaken()), LEASE).unwrap();
    assert_eq!((again, empty.is_empty()), (t1, true));
    assert_eq!(
        word(next_try(
            &a.view(),
            &a.here(1),
            work,
            Asker::Person(id("starter"))
        )),
        words::OPEN_TRY
    );
    let holder = worker(ma(), "boot 1");
    a.claim(t1, holder, 1);
    a.start(t1, holder, 1);
    let at = a.tr(t1).reference();
    a.apply(
        end(
            &a.view(),
            &a.here(2),
            at,
            &holder,
            EndHow::Failed {
                cause: Name::new("test.flaky"),
            },
        ),
        2,
    );
    let (t2, batch) = next_try(&a.view(), &a.here(3), work, Asker::Core).unwrap();
    a.apply(Ok(batch), 3);
    assert_eq!((a.tr(t2).number(), a.tr(t2).goes_on_from()), (2, Some(t1)));
    assert_eq!(a.work(work).open_try(), Some(t2));
}

/// Old-fix property RN2: a Run accepts holder moves and related evidence only for the exact try and fence, and stale moves cannot change the current try.
#[test]
fn rn_3_a_move_that_names_another_fence_or_a_stood_down_fence_changes_nothing() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    let holder = worker(ma(), "boot 1");
    let wrong = TryRef {
        try_id: t1,
        fence: 7,
    };
    assert_eq!(
        word(renew(&a.view(), &a.here(1), wrong, &holder, LEASE)),
        words::FENCE_STOOD_DOWN
    );
    // B takes the work over after A's lease, and A learns of it.
    carry(&a, &mut b, work, 0);
    let (_, batch) = take_over(
        &b.view(),
        &b.here(150),
        work,
        &MachinePart::default(),
        0,
        LEASE,
    )
    .unwrap();
    b.apply(Ok(batch), 150);
    carry(&b, &mut a, work, 151);
    let at = a.tr(t1).reference();
    assert_eq!(
        word(renew(&a.view(), &a.here(152), at, &holder, LEASE)),
        words::FENCE_STOOD_DOWN
    );
    assert_eq!(
        word(end(&a.view(), &a.here(152), at, &holder, EndHow::Done)),
        words::FENCE_STOOD_DOWN
    );
    assert_eq!(
        word(park(
            &a.view(),
            &a.here(152),
            at,
            WaitFor::Kind(Name::new("x"))
        )),
        words::FENCE_STOOD_DOWN
    );
}

/// RN-3 for a try that may be parked, the door the Gate's tick asks before the body of a waiting
/// job runs again (`latest_try_stands`): the latest try of a work stands while it is open, this
/// machine's and under the fence that stands for its work; it does not on another machine, nor
/// once another machine took the work over.
#[test]
fn rn_3_the_latest_try_of_a_work_stands_while_parked_and_not_once_another_machine_took_the_work() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    assert!(
        latest_try_stands(&a.view(), ma(), WorkId::of(&[b"a work that is not here"])).is_ok(),
        "a work that is not here is not stopped"
    );
    a.apply(
        park(
            &a.view(),
            &a.here(1),
            a.tr(t1).reference(),
            WaitFor::Kind(Name::new("x")),
        ),
        1,
    );
    assert!(
        latest_try_stands(&a.view(), ma(), work).is_ok(),
        "a parked try stands"
    );
    assert_eq!(
        word(latest_try_stands(&a.view(), mb(), work)),
        words::NOT_THE_EXECUTOR,
        "not on another machine"
    );
    carry(&a, &mut b, work, 1);
    let (_, batch) = take_over(
        &b.view(),
        &b.here(150),
        work,
        &MachinePart::default(),
        0,
        LEASE,
    )
    .unwrap();
    b.apply(Ok(batch), 150);
    carry(&b, &mut a, work, 151);
    assert!(
        latest_try_stands(&a.view(), ma(), work).is_err(),
        "taken over by another machine: the waiting body does not run again"
    );
}

/// Old-fix property RN3: a Run with an unconfirmed try keeps its outcome unknown and starts no successor until a receipt or an Owner's write-off.
#[test]
fn rn_4_an_unconfirmed_try_blocks_the_next_try_until_an_owners_write_off() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", effect()), 0);
    let (next, batch) = lease_over(&a.view(), &a.here(LEASE), t1).unwrap();
    assert_eq!(next, None);
    a.apply(Ok(batch), LEASE);
    assert_eq!(a.tr(t1).state(), TryState::Unconfirmed);
    assert_eq!(
        word(next_try(
            &a.view(),
            &a.here(LEASE),
            work,
            Asker::Person(id("starter"))
        )),
        words::UNCONFIRMED
    );
    assert_eq!(
        word(stand_down(&a.view(), &a.here(LEASE), t1)),
        words::UNCONFIRMED
    );
    carry(&a, &mut b, work, LEASE);
    assert_eq!(
        word(take_over(
            &b.view(),
            &b.here(500),
            work,
            &MachinePart::default(),
            0,
            LEASE
        )),
        words::NEEDS_A_PERSON
    );
    a.apply(write_off(&a.view(), &a.here(200), t1, id("owner")), 200);
    assert_eq!(a.tr(t1).state(), TryState::WrittenOff);
    // A write-off is followed only by a person's ask, and the executor takes the work again first.
    let (_, batch) = take_again(&a.view(), &a.here(201), work, LEASE).unwrap();
    a.apply(Ok(batch), 201);
    assert_eq!(
        word(next_try(&a.view(), &a.here(202), work, Asker::Core)),
        words::NEEDS_A_PERSON
    );
    let (t2, batch) =
        next_try(&a.view(), &a.here(202), work, Asker::Person(id("starter"))).unwrap();
    a.apply(Ok(batch), 202);
    assert_eq!((a.tr(t2).goes_on_from(), a.tr(t2).fence()), (Some(t1), 2));
}

/// Old-fix property RN3: a Run with an unconfirmed try keeps its outcome unknown and starts no successor until a receipt or an Owner's write-off.
#[test]
fn rn_4_a_late_receipt_closes_an_unconfirmed_try() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", effect()), 0);
    a.apply(
        lease_over(&a.view(), &a.here(LEASE), t1).map(|(_, b)| b),
        LEASE,
    );
    a.apply(confirm(&a.view(), &a.here(150), t1, EndHow::Done), 150);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Ended(EndHow::Done)));
    assert_eq!(a.work(work).outcome(), Some(&WorkOutcome::Done));
}

/// Old-fix property RN4: a Run retries automatically only when its kind may be taken again and declares the cause retryable, and waits when a person must act.
#[test]
fn rn_5_only_a_kind_declared_may_be_taken_again_gets_a_next_try_without_a_person() {
    let mut a = Bench::a();
    // Declared: a lapse is reclaimed and the next try is ready.
    let t1 = a.running(new_work("sweep", retaken()), 0);
    let (next, batch) = lease_over(&a.view(), &a.here(LEASE), t1).unwrap();
    a.apply(Ok(batch), LEASE);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Lapsed));
    assert_eq!(next.map(|t| a.tr(t).state()), Some(TryState::Ready));
    // Not declared: unconfirmed, nothing follows.
    let t2 = a.running(new_work("send", effect()), 0);
    let (next, batch) = lease_over(&a.view(), &a.here(LEASE), t2).unwrap();
    a.apply(Ok(batch), LEASE);
    assert_eq!((next, a.tr(t2).state()), (None, TryState::Unconfirmed));
    // A failure is tried again by the core only for a cause the kind declared.
    let holder = worker(ma(), "boot 1");
    for (name, cause, core_may) in [
        ("flaky", "test.flaky", true),
        ("broken", "test.broken", false),
    ] {
        let t = a.running(new_work(name, retaken()), 0);
        let at = a.tr(t).reference();
        a.apply(
            end(
                &a.view(),
                &a.here(1),
                at,
                &holder,
                EndHow::Failed {
                    cause: Name::parse(cause).unwrap(),
                },
            ),
            1,
        );
        let asked = next_try(
            &a.view(),
            &a.here(2),
            WorkId::of(&[name.as_bytes()]),
            Asker::Core,
        );
        assert_eq!(asked.is_ok(), core_may, "{name}");
        if !core_may {
            assert_eq!(word(asked), words::NEEDS_A_PERSON);
        }
    }
}

/// Old-fix property RN18: only the currently bound Run root settles its associated work, under the recorded authority and only after durably recording its own outcome.
#[test]
fn rn_6_a_try_ends_only_on_the_machine_that_ran_it() {
    let mut a = Bench::a();
    let t1 = a.running(new_work("w", effect()), 0);
    let at = a.tr(t1).reference();
    let elsewhere = Here {
        machine: mb(),
        ..a.here(1)
    };
    let refused = end(
        &a.view(),
        &elsewhere,
        at,
        &worker(mb(), "boot 1"),
        EndHow::Done,
    );
    assert_eq!(word(refused), words::NOT_THE_RUNNING_MACHINE);
}

/// Old-fix property RN5: a parked Run records its exact wait, wakes only once on a verified matching release, and retires only that wait.
#[test]
fn rn_8_a_parked_try_wakes_only_on_its_signal_and_once() {
    let mut a = Bench::a();
    let t1 = a.running(new_work("w", effect()), 0);
    let awaited = RowKey::new(Name::new("checkin.ask"), b"ask 1".to_vec());
    let other = RowKey::new(Name::new("checkin.ask"), b"ask 10".to_vec());
    a.apply(
        park(
            &a.view(),
            &a.here(1),
            a.tr(t1).reference(),
            WaitFor::Row(awaited.clone()),
        ),
        1,
    );
    let kind = Name::new("checkin.ask");
    assert!(
        waking(
            &a.view(),
            &[feed(other.clone(), Name::new("other.kind"))],
            Moment(2)
        )
        .is_empty()
    );
    let woken = waking(&a.view(), &[feed(awaited.clone(), kind.clone())], Moment(2));
    assert_eq!(woken, vec![(t1, WaitFor::Row(awaited.clone()))]);
    assert_eq!(
        word(wake_held_by(
            &a.view(),
            &a.here(2),
            t1,
            &WaitFor::Row(other),
            LEASE,
            worker(ma(), "boot 1")
        )),
        words::NOT_ITS_SIGNAL
    );
    let view = a.view();
    let one = wake_held_by(
        &view,
        &a.here(2),
        t1,
        &woken[0].1,
        LEASE,
        worker(ma(), "boot 1"),
    )
    .unwrap();
    let two = wake_held_by(
        &view,
        &a.here(2),
        t1,
        &woken[0].1,
        LEASE,
        worker(ma(), "boot 1"),
    )
    .unwrap();
    a.try_apply(one, 2).unwrap();
    assert_eq!(
        a.try_apply(two, 2).unwrap_err().word,
        core_rows::store::words::STALE
    );
    assert_eq!(a.tr(t1).state(), TryState::Running);
    assert!(
        waking(&a.view(), &[feed(awaited, kind)], Moment(3)).is_empty(),
        "a wait wakes once"
    );
    // A person's pause: the feed never wakes it; that person does.
    a.apply(
        park(
            &a.view(),
            &a.here(4),
            a.tr(t1).reference(),
            WaitFor::Person(id("owner")),
        ),
        4,
    );
    let anything = feed(
        RowKey::new(Name::new("memory.row"), b"x".to_vec()),
        Name::new("memory.row"),
    );
    assert!(waking(&a.view(), &[anything], Moment(5)).is_empty());
    a.apply(
        wake_held_by(
            &a.view(),
            &a.here(5),
            t1,
            &WaitFor::Person(id("owner")),
            LEASE,
            worker(ma(), "boot 1"),
        ),
        5,
    );
    // A due time wakes at its moment, not before.
    a.apply(
        park(
            &a.view(),
            &a.here(6),
            a.tr(t1).reference(),
            WaitFor::DueTime(Moment(50)),
        ),
        6,
    );
    assert!(waking(&a.view(), &[], Moment(49)).is_empty());
    assert_eq!(
        waking(&a.view(), &[], Moment(50)),
        vec![(t1, WaitFor::DueTime(Moment(50)))]
    );
}

/// Old-fix property RN6: a Run journals each start before acting and never starts a try again when recovery finds that start already recorded.
#[test]
fn rn_9_a_try_found_started_after_a_restart_is_not_started_again() {
    let mut a = Bench::a();
    let sweep = a.running(new_work("sweep", retaken()), 0);
    let send = a.running(new_work("send", effect()), 0);
    assert!(
        after_restart(&a.view(), &a.here(10), id("boot 1")).is_empty(),
        "the same boot goes on"
    );
    let answers = after_restart(&a.view(), &a.here(10), id("boot 2"));
    assert_eq!(answers.len(), 2);
    for (try_id, answer) in answers {
        let (_, batch) = answer.expect("each is handled");
        a.apply(Ok(batch), 10);
        let holder = worker(ma(), "boot 1");
        let refused = start(
            &a.view(),
            &a.here(11),
            a.tr(try_id).reference(),
            &holder,
            true,
            None,
        );
        assert!(refused.is_err(), "never started again");
    }
    assert_eq!(a.tr(sweep).closed_as(), Some(&ClosedAs::Lapsed));
    assert_eq!(a.tr(send).state(), TryState::Unconfirmed);
}

/// Old-fix property RN7: a Run preserves its original requester and Grant through a hold and rechecks the Grant at claim and start.
#[test]
fn rn_10_a_start_whose_grant_is_gone_closes_the_try_and_a_next_try_keeps_the_grant() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"w"]);
    let t1 = a.enqueue(new_work("w", retaken()), 0);
    let holder = worker(ma(), "boot 1");
    a.claim(t1, holder, 0);
    let Started::Revoked(batch) = start(
        &a.view(),
        &a.here(1),
        a.tr(t1).reference(),
        &holder,
        false,
        None,
    )
    .unwrap() else {
        panic!("the Grant is gone");
    };
    a.apply(Ok(batch), 1);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Revoked));
    let (t2, batch) = next_try(&a.view(), &a.here(2), work, Asker::Person(id("starter"))).unwrap();
    a.apply(Ok(batch), 2);
    assert_eq!(
        a.tr(t2).record().grant,
        Some(id("grant")),
        "a run never swaps the Grant it started under"
    );
    // A take-back of a running try: closed as revoked, a stop asked for.
    a.claim(t2, holder, 3);
    a.start(t2, holder, 3);
    a.apply(revoke(&a.view(), &a.here(4), t2), 4);
    assert_eq!(a.tr(t2).closed_as(), Some(&ClosedAs::Revoked));
    assert_eq!(a.store.markers(&WORK_ASK_STOP).len(), 1);
}

#[test]
fn rn_14_a_cancel_is_never_followed_by_a_next_try_also_when_the_lease_runs_out() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    a.apply(cancel(&a.view(), &a.here(1), work), 1);
    assert_eq!(a.tr(t1).state(), TryState::Stopping);
    assert_eq!(a.store.markers(&WORK_ASK_STOP).len(), 1);
    let (next, batch) = lease_over(&a.view(), &a.here(LEASE), t1).unwrap();
    a.apply(Ok(batch), LEASE);
    assert_eq!(
        (next, a.tr(t1).closed_as()),
        (None, Some(&ClosedAs::Cancelled))
    );
    assert_eq!(
        word(next_try(
            &a.view(),
            &a.here(LEASE),
            work,
            Asker::Person(id("starter"))
        )),
        words::CANCELLED
    );
    carry(&a, &mut b, work, LEASE);
    assert_eq!(
        word(take_over(
            &b.view(),
            &b.here(500),
            work,
            &MachinePart::default(),
            0,
            LEASE
        )),
        words::CANCELLED
    );
    // A cancel that reaches an unconfirmed try: it stays unconfirmed, marked cancelled; nothing follows a write-off.
    let send = WorkId::of(&[b"send"]);
    let t2 = a.running(new_work("send", effect()), 200);
    a.apply(lease_over(&a.view(), &a.here(300), t2).map(|(_, b)| b), 300);
    a.apply(cancel(&a.view(), &a.here(301), send), 301);
    assert_eq!(
        (a.tr(t2).state(), a.tr(t2).cancelled()),
        (TryState::Unconfirmed, true)
    );
    a.apply(write_off(&a.view(), &a.here(302), t2, id("owner")), 302);
    assert_eq!(a.work(send).outcome(), Some(&WorkOutcome::Cancelled));
}

/// Old-fix property RN9: a parked Run keeps the same try and saved checkpoint, needs no worker, and is not reclaimed locally.
#[test]
fn rn_15_a_parked_try_is_not_reclaimed_on_its_own_machine_and_moves_when_the_lease_runs_out() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    let awaited = WaitFor::Kind(Name::new("checkin.answer"));
    a.apply(
        park(&a.view(), &a.here(1), a.tr(t1).reference(), awaited.clone()),
        1,
    );
    assert_eq!(
        word(lease_over(&a.view(), &a.here(10_000), t1)),
        words::LEASE_LIVE
    );
    assert!(after_restart(&a.view(), &a.here(10_000), id("boot 2")).is_empty());
    // The executor renews its own lease while the try is parked; then gives the work up, handing the wait on.
    a.apply(renew_executor(&a.view(), &a.here(50), work, LEASE), 50);
    a.apply(give_up(&a.view(), &a.here(60), work), 60);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::GivenBack));
    carry(&a, &mut b, work, 60);
    let (t2, batch) = take_over(
        &b.view(),
        &b.here(61),
        work,
        &MachinePart::default(),
        0,
        LEASE,
    )
    .unwrap();
    b.apply(Ok(batch), 61);
    assert_eq!(
        b.work(work).handed_on(),
        Some(&awaited),
        "the next executor's try parks again on the same wait"
    );
    assert_eq!(b.tr(t2).fence(), 2);
}

#[test]
fn rn_16_a_result_lands_under_the_owner_when_the_grant_ran_out_and_not_after_a_take_back() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let ended = a.running(new_work("ended", effect()), 0);
    a.apply(
        end(
            &a.view(),
            &a.here(1),
            a.tr(ended).reference(),
            &holder,
            EndHow::Done,
        ),
        1,
    );
    let ended = a.tr(ended);
    assert_eq!(
        result_lands(&ended, GrantNow::Live).unwrap(),
        Landing::UnderStarter
    );
    assert_eq!(
        result_lands(&ended, GrantNow::RanOutByTime { giver: id("owner") }).unwrap(),
        Landing::UnderOwnerWhoGave(id("owner"))
    );
    let stopped = a.running(new_work("stopped", effect()), 0);
    a.apply(revoke(&a.view(), &a.here(1), stopped), 1);
    assert_eq!(
        result_lands(
            &a.tr(stopped),
            GrantNow::RanOutByTime { giver: id("owner") }
        )
        .unwrap(),
        Landing::Nothing
    );
}

/// Old-fix property RN10: ending a Run closes every declared run-owned row in the same commit, however the try ends.
#[test]
fn rn_17_the_rows_a_run_owns_are_closed_in_the_commit_that_ends_it() {
    let mut a = Bench::a();
    let t1 = a.running(new_work("w", effect()), 0);
    let pad = RowKey::new(Name::new("agents.pad"), b"pad 1".to_vec());
    a.apply(
        own_row(&a.view(), &a.here(1), a.tr(t1).reference(), pad.clone()),
        1,
    );
    assert_eq!(owned_rows(&a.view(), t1), vec![pad]);
    a.apply(
        end(
            &a.view(),
            &a.here(2),
            a.tr(t1).reference(),
            &worker(ma(), "boot 1"),
            EndHow::Done,
        ),
        2,
    );
    assert!(owned_rows(&a.view(), t1).is_empty());
}

// ---------------------------------------------------------------------------------------------
// Two Stores: the executor between machines
// ---------------------------------------------------------------------------------------------

/// Old-fix property RN20: a Run admits a successor once per trigger, requires a closed predecessor for retries, and commits the new try, predecessor link, and binding changes together.
#[test]
fn rn_7_a_take_over_is_a_new_try_under_the_next_fence_that_names_what_it_goes_on_from() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    carry(&a, &mut b, work, 0);
    let none = MachinePart::default();
    assert_eq!(
        word(take_over(
            &b.view(),
            &b.here(LEASE - 1),
            work,
            &none,
            0,
            LEASE
        )),
        words::LEASE_LIVE
    );
    assert_eq!(
        word(take_over(
            &b.view(),
            &b.here(LEASE + 10),
            work,
            &none,
            20,
            LEASE
        )),
        words::LEASE_LIVE
    );
    let (t2, batch) = take_over(&b.view(), &b.here(LEASE + 20), work, &none, 20, LEASE).unwrap();
    b.apply(Ok(batch), LEASE + 20);
    let tr = b.tr(t2);
    assert_eq!(
        (tr.fence(), tr.machine(), tr.number(), tr.goes_on_from()),
        (2, mb(), 2, Some(t1))
    );
    assert_eq!(
        b.work(work).executor().map(|e| (e.machine, e.fence)),
        Some((mb(), 2))
    );
    assert_eq!(
        word(take_over(
            &a.view(),
            &a.here(LEASE + 20),
            work,
            &none,
            0,
            LEASE
        )),
        words::ALREADY_THE_EXECUTOR
    );
}

fn work_row_at(row: &WorkRow, executor: Executor, when: u64, machine: MachineId) -> Row {
    let mut row = row.clone();
    row.executor = Some(executor);
    let stamp = Stamp {
        who: id("gate"),
        when: Moment(when),
        basis: id("act"),
        machine: machine.0,
    };
    Row {
        kind: KIND_WORK,
        place: place(),
        stamp,
        body: core_rows::form::encode(&row).unwrap(),
        readers: None,
    }
}

#[test]
fn rn_12_two_executors_settle_to_the_higher_fence_and_only_the_losers_try_stands_down() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    let other = a.running(new_work("other", retaken()), 0);
    carry(&a, &mut b, work, 0);
    let (t2, batch) = take_over(
        &b.view(),
        &b.here(LEASE),
        work,
        &MachinePart::default(),
        0,
        LEASE,
    )
    .unwrap();
    b.apply(Ok(batch), LEASE);
    // Both orders of meeting give the same executor.
    let row_a = a.view().get(&work_key(work)).unwrap();
    let row_b = b.view().get(&work_key(work)).unwrap();
    let one = settle(&row_a, &row_b, Moment(LEASE)).unwrap();
    let two = settle(&row_b, &row_a, Moment(LEASE)).unwrap();
    assert_eq!(one.executor(), two.executor());
    assert_eq!(
        one.executor().map(|e| (e.machine, e.fence)),
        Some((mb(), 2))
    );
    // Of two equal fence numbers, the row's own merge keeps the same one on every machine.
    let base = a.work(work);
    let ea = Executor {
        machine: ma(),
        fence: 3,
        lease_end: Moment(900),
    };
    let eb = Executor {
        machine: mb(),
        fence: 3,
        lease_end: Moment(800),
    };
    let (ra, rb) = (
        work_row_at(&base, ea, 20, ma()),
        work_row_at(&base, eb, 10, mb()),
    );
    assert_eq!(settle(&ra, &rb, Moment(0)).unwrap().executor(), Some(ea));
    assert_eq!(settle(&rb, &ra, Moment(0)).unwrap().executor(), Some(ea));
    // A learns of B: its try of that work stands down, and no other try is closed.
    carry(&b, &mut a, work, LEASE + 1);
    assert_eq!(stood_down(&a.view(), ma()), vec![t1]);
    a.apply(stand_down(&a.view(), &a.here(LEASE + 2), t1), LEASE + 2);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::StoodDown));
    assert_eq!(a.tr(other).state(), TryState::Running);
    assert!(stood_down(&a.view(), ma()).is_empty());
    assert_eq!(a.work(work).open_try(), Some(t2), "A's copy names B's try");
}

/// Old-fix property RN24: Run writes keep their originating try and fence across execution boundaries rather than using the receiving worker's context.
#[test]
fn rn_13_no_effect_outside_without_the_standing_fence_and_a_live_lease() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    let at = a.tr(t1).reference();
    assert!(fence_check(&a.view(), &a.here(LEASE - 1), at).is_ok());
    assert_eq!(
        word(fence_check(&a.view(), &a.here(LEASE), at)),
        words::LEASE_OVER
    );
    a.apply(
        renew(&a.view(), &a.here(50), at, &worker(ma(), "boot 1"), LEASE),
        50,
    );
    assert!(
        fence_check(&a.view(), &a.here(LEASE), at).is_ok(),
        "a renewal moves both leases"
    );
    carry(&a, &mut b, work, 50);
    let (_, batch) = take_over(
        &b.view(),
        &b.here(200),
        work,
        &MachinePart::default(),
        0,
        LEASE,
    )
    .unwrap();
    b.apply(Ok(batch), 200);
    carry(&b, &mut a, work, 120);
    assert_eq!(
        word(fence_check(&a.view(), &a.here(120), at)),
        words::FENCE_STOOD_DOWN
    );
    // A parked try makes no effect.
    let t2 = a.running(new_work("parked", retaken()), 0);
    a.apply(
        park(
            &a.view(),
            &a.here(1),
            a.tr(t2).reference(),
            WaitFor::Kind(Name::new("x")),
        ),
        1,
    );
    assert_eq!(
        word(fence_check(&a.view(), &a.here(2), a.tr(t2).reference())),
        words::NOT_RUNNING
    );
}

// ---------------------------------------------------------------------------------------------
// The run's record, a paid try, a child
// ---------------------------------------------------------------------------------------------

#[test]
fn a_paid_try_is_claimed_and_started_only_with_a_hold_that_is_held() {
    let mut a = Bench::a();
    let mut paid = new_work("paid", effect());
    paid.paid = true;
    let t1 = a.enqueue(paid, 0);
    let holder = worker(ma(), "boot 1");
    let claim_with =
        |a: &Bench, h: Option<&HoldSummary>| claim(&a.view(), &a.here(1), t1, holder, LEASE, h);
    assert_eq!(word(claim_with(&a, None)), words::HOLD_NOT_HELD);
    assert_eq!(
        word(claim_with(&a, Some(&hold(HoldState::Spent, id("act"))))),
        words::HOLD_NOT_HELD
    );
    assert_eq!(
        word(claim_with(
            &a,
            Some(&hold(HoldState::Held, id("another act")))
        )),
        words::HOLD_NOT_HELD
    );
    let held = hold(HoldState::Held, id("act"));
    a.apply(claim_with(&a, Some(&held)), 1);
    assert_eq!(a.tr(t1).record().hold, Some(held.hold));
    let at = a.tr(t1).reference();
    assert_eq!(
        word(start(
            &a.view(),
            &a.here(2),
            at,
            &holder,
            true,
            Some(&hold(HoldState::GivenBack, id("act")))
        )),
        words::HOLD_NOT_HELD
    );
    assert!(matches!(
        start(&a.view(), &a.here(2), at, &holder, true, Some(&held)),
        Ok(Started::Running(_))
    ));
}

#[test]
fn the_record_keeps_its_parent_its_renewals_and_what_its_view_served() {
    let mut a = Bench::a();
    let mut spawned = new_work("w", effect());
    let parent = SpawnParent {
        agent: id("child agent"),
        parent: id("lead agent"),
        work: spawned.work,
    };
    spawned.parent = Some(parent);
    let t1 = a.running(spawned, 0);
    assert_eq!(
        read_spawn_parent(&a.view(), id("child agent")),
        Some(parent)
    );
    assert_eq!(read_spawn_parent(&a.view(), id("nobody")), None);
    assert_eq!(a.tr(t1).record().parent, Some(parent));
    let holder = worker(ma(), "boot 1");
    a.apply(
        renew(&a.view(), &a.here(10), a.tr(t1).reference(), &holder, LEASE),
        10,
    );
    a.apply(
        renew(&a.view(), &a.here(20), a.tr(t1).reference(), &holder, LEASE),
        20,
    );
    let at = |t| match t {
        JournalEntry::Renewed { at, .. } => at,
        JournalEntry::Started { at, .. } => at,
    };
    assert_eq!(
        renewals(&a.view(), t1)
            .into_iter()
            .map(at)
            .collect::<Vec<_>>(),
        vec![Moment(10), Moment(20)]
    );
    let row = |k: &[u8]| Served {
        key: RowKey::new(Name::new("memory.row"), k.to_vec()),
        version: id("v"),
        place: place(),
        part: None,
    };
    a.apply(
        record_served(
            &a.view(),
            &a.here(21),
            a.tr(t1).reference(),
            &[row(b"a"), row(b"b"), row(b"a")],
        ),
        21,
    );
    assert_eq!(served(&a.view(), t1), vec![row(b"a"), row(b"b")]);
}

/// Old-fix property RN18: only the currently bound Run root settles its associated work, under the recorded authority and only after durably recording its own outcome.
#[test]
fn a_child_runs_under_its_roots_fence_and_stops_when_the_root_moves() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let root = WorkId::of(&[b"root"]);
    a.running(new_work("root", retaken()), 0);
    let mut child = new_work("child", retaken());
    child.root = Some(root);
    let c1 = a.running(child, 1);
    assert_eq!(a.tr(c1).fence(), 1);
    assert_eq!(a.work(WorkId::of(&[b"child"])).executor(), None);
    assert_eq!(
        word(renew_executor(
            &a.view(),
            &a.here(2),
            WorkId::of(&[b"child"]),
            LEASE
        )),
        words::CHILD_HAS_NO_EXECUTOR
    );
    carry(&a, &mut b, root, 2);
    let (_, batch) = take_over(
        &b.view(),
        &b.here(LEASE),
        root,
        &MachinePart::default(),
        0,
        LEASE,
    )
    .unwrap();
    b.apply(Ok(batch), LEASE);
    carry(&b, &mut a, root, LEASE);
    assert!(
        stood_down(&a.view(), ma()).contains(&c1),
        "the child stops when its root's executor changes"
    );
}

// ---------------------------------------------------------------------------------------------
// The join with the Schedule
// ---------------------------------------------------------------------------------------------

fn job(name: &'static str) -> JobDecl {
    JobDecl::new(Name::new(name), When::Every { period_ms: 1_000 })
}

fn arm_job(b: &mut Bench, job: &JobDecl, now: u64) {
    let arming = Arming {
        now: Moment(now),
        place: place(),
        this_copy: b.copy.storage,
        armed_by: None,
    };
    b.apply(
        core_schedule::arm(&b.view(), job, None, None, &BTreeMap::new(), &arming),
        now,
    );
}

fn due_now(b: &Bench, now: u64) -> Vec<core_schedule::DueItem> {
    core_schedule::due(&b.view(), Moment(now), &this_copy(b.copy))
}

fn due_start(machine: MachineId) -> DueStart<'static> {
    DueStart {
        act: id("firing"),
        holder: worker(machine, "boot 1"),
        lease_ms: LEASE,
        hold: None,
        home: Home::ThisMachine,
    }
}

/// The Machine part with two machines in and `home` picked, built through Machine's own door.
fn machines_with_home(home: MachineId) -> MachinePart {
    let mut keystore = core_secret::Keystore::in_memory();
    let mut part = MachinePart::default();
    for m in [ma(), mb()] {
        let handle = keystore.generate();
        let key = keystore.public(&handle).expect("a key just made is kept");
        part.admit(core_machine::MachineRecord {
            id: m,
            key,
            class: core_machine::MachineClass::Yours,
            residence: core_machine::Residence(6),
            standing: core_machine::MachineStanding::In,
        });
    }
    part.set_home(home);
    assert_eq!(part.home(), Some(home));
    part
}

#[test]
fn claim_due_writes_the_schedules_start_first_and_the_claim_with_it() {
    let mut a = Bench::a();
    let job = job("test.upkeep");
    arm_job(&mut a, &job, 0);
    let items = due_now(&a, 1_000);
    assert_eq!(items.len(), 1);
    let claimed = claim_due(
        &a.view(),
        &a.here(1_000),
        &items[0],
        &job,
        &MachinePart::default(),
        due_start(ma()),
    )
    .unwrap();
    let table_of = |w: &Want| match w {
        Want::Put(d) => d.key.table.clone(),
        Want::Delete(k) => k.table.clone(),
        Want::Owe { work, .. } => work.clone(),
    };
    let tables: Vec<Name> = claimed.batch.wants.iter().map(table_of).collect();
    let last_schedule = tables
        .iter()
        .rposition(|t| t.is_under(&core_schedule::NOTION))
        .unwrap();
    let first_run = tables.iter().position(|t| t.is_under(&NOTION)).unwrap();
    assert!(
        last_schedule < first_run,
        "the Schedule's start comes first: {tables:?}"
    );
    a.apply(Ok(claimed.batch), 1_000);
    assert_eq!(core_schedule::started(&a.view()).len(), 1);
    assert_eq!(a.tr(claimed.try_id).state(), TryState::Claimed);
    assert!(ready(&a.view()).is_empty());
    let holder = worker(ma(), "boot 1");
    a.start(claimed.try_id, holder, 1_001);
    assert_eq!(
        answer_for_schedule(&a.view(), claimed.work).unwrap(),
        ScheduleAnswer::Wait
    );
    a.apply(
        end(
            &a.view(),
            &a.here(1_002),
            a.tr(claimed.try_id).reference(),
            &holder,
            EndHow::Done,
        ),
        1_002,
    );
    let answer = answer_for_schedule(&a.view(), claimed.work).unwrap();
    assert_eq!(answer, ScheduleAnswer::Finish);
    let batch = schedule_answer_batch(&a.view(), &items[0].key, Moment(1_002), answer)
        .unwrap()
        .unwrap();
    a.apply(Ok(batch), 1_002);
    assert!(core_schedule::started(&a.view()).is_empty());
}

#[test]
fn schedule_10_a_failed_firing_is_retried_by_the_back_off_as_the_next_try_of_the_same_work() {
    let mut a = Bench::a();
    let job = job("test.upkeep").may_be_taken_again();
    arm_job(&mut a, &job, 0);
    let first = due_now(&a, 1_000).remove(0);
    let claimed = claim_due(
        &a.view(),
        &a.here(1_000),
        &first,
        &job,
        &MachinePart::default(),
        due_start(ma()),
    )
    .unwrap();
    a.apply(Ok(claimed.batch), 1_000);
    let holder = worker(ma(), "boot 1");
    a.start(claimed.try_id, holder, 1_001);
    let failed = EndHow::Failed {
        cause: Name::new("test.timeout"),
    };
    a.apply(
        end(
            &a.view(),
            &a.here(1_002),
            a.tr(claimed.try_id).reference(),
            &holder,
            failed,
        ),
        1_002,
    );
    assert_eq!(
        word(next_try(
            &a.view(),
            &a.here(1_002),
            claimed.work,
            Asker::Core
        )),
        words::RETRIED_BY_THE_SCHEDULE
    );
    let answer = answer_for_schedule(&a.view(), claimed.work).unwrap();
    assert_eq!(answer, ScheduleAnswer::Fail);
    a.apply(
        schedule_answer_batch(&a.view(), &first.key, Moment(1_002), answer).map(|b| b.unwrap()),
        1_002,
    );
    // The back-off fires the same occurrence again: the same work, its next try.
    let again = (1_003..1_000_000)
        .step_by(500)
        .find_map(|t| due_now(&a, t).pop().map(|i| (t, i)))
        .unwrap();
    assert_eq!(work_of_due(&again.1), claimed.work);
    let second = claim_due(
        &a.view(),
        &a.here(again.0),
        &again.1,
        &job,
        &MachinePart::default(),
        due_start(ma()),
    )
    .unwrap();
    a.apply(Ok(second.batch), again.0);
    let tr = a.tr(second.try_id);
    assert_eq!(
        (second.work, tr.number(), tr.goes_on_from()),
        (claimed.work, 2, Some(claimed.try_id))
    );
    // A job that may not be taken again: a failure ends the occurrence; a person asks again.
    let mut b = Bench::b();
    let once = self::job("test.once");
    arm_job(&mut b, &once, 0);
    let item = due_now(&b, 1_000).remove(0);
    let claimed = claim_due(
        &b.view(),
        &b.here(1_000),
        &item,
        &once,
        &MachinePart::default(),
        due_start(mb()),
    )
    .unwrap();
    b.apply(Ok(claimed.batch), 1_000);
    let holder = worker(mb(), "boot 1");
    b.start(claimed.try_id, holder, 1_001);
    b.apply(
        end(
            &b.view(),
            &b.here(1_002),
            b.tr(claimed.try_id).reference(),
            &holder,
            EndHow::Failed {
                cause: Name::new("x"),
            },
        ),
        1_002,
    );
    assert_eq!(
        answer_for_schedule(&b.view(), claimed.work).unwrap(),
        ScheduleAnswer::Finish
    );
}

#[test]
fn rp_12_on_a_copy_that_has_not_joined_no_work_that_came_with_the_image_is_claimed() {
    let mut a = Bench::a();
    let t1 = a.enqueue(new_work("w", effect()), 0);
    let job = job("test.upkeep");
    arm_job(&mut a, &job, 0);
    let item = due_now(&a, 1_000).remove(0);
    // The same store, seen as a restored copy under a new storage id that has not joined.
    a.copy = CopyState {
        storage: id("restored copy"),
        joined: false,
    };
    assert_eq!(
        word(claim(
            &a.view(),
            &a.here(1),
            t1,
            worker(ma(), "boot 1"),
            LEASE,
            None
        )),
        words::WAITS_FOR_JOIN
    );
    assert_eq!(
        word(may_claim_here(
            &a.view(),
            &item,
            &job,
            ma(),
            a.copy,
            &MachinePart::default(),
            Home::ThisMachine
        )),
        words::WAITS_FOR_JOIN
    );
    a.copy.joined = true;
    assert!(
        may_claim_here(
            &a.view(),
            &item,
            &job,
            ma(),
            a.copy,
            &MachinePart::default(),
            Home::ThisMachine
        )
        .is_ok()
    );
}

#[test]
fn a_job_wanted_once_in_the_vault_is_claimed_only_on_the_home_machine() {
    let mut a = Bench::a();
    let job = job("test.dreamer_round")
        .on_the_home_machine()
        .may_be_taken_again();
    arm_job(&mut a, &job, 0);
    let items = due_now(&a, 1_000);
    // Card T13: Run reads no home of its own. The Gate hands in its one answer; "not this machine"
    // is another machine's home, a home frozen by a hand-over, and no home in force at all.
    let machines = machines_with_home(mb());
    assert!(
        may_claim_here(
            &a.view(),
            &items[0],
            &job,
            ma(),
            a.copy,
            &machines,
            Home::ThisMachine
        )
        .is_ok()
    );
    assert_eq!(
        word(may_claim_here(
            &a.view(),
            &items[0],
            &job,
            ma(),
            a.copy,
            &machines,
            Home::NotThisMachine
        )),
        words::HOME_MACHINE_ONLY
    );
    let nobody = DueStart {
        home: Home::NotThisMachine,
        ..due_start(ma())
    };
    assert_eq!(
        word(claim_due(
            &a.view(),
            &a.here(1_000),
            &items[0],
            &job,
            &machines,
            nobody
        )),
        words::HOME_MACHINE_ONLY
    );
    let jobs: Register<JobDecl> = {
        let mut builder = RegisterBuilder::new("job");
        builder
            .declare(&Name::new("test"), job.name.clone(), job.clone())
            .unwrap();
        builder.close()
    };
    assert_eq!(
        claimable_here(
            &a.view(),
            &items,
            &jobs,
            ma(),
            a.copy,
            &machines,
            Home::ThisMachine
        )
        .len(),
        1
    );
    assert!(
        claimable_here(
            &a.view(),
            &items,
            &jobs,
            ma(),
            a.copy,
            &machines,
            Home::NotThisMachine
        )
        .is_empty()
    );
}

// The second pass: its moves, tested on the same bench.
mod activity;
mod armed_again_under_a_marker;
mod erased_about;
mod fourth_run;
mod made_with;
mod old_fixes;
mod outcome_and_a_later_try;
mod owed_home;
mod owed_property;
mod paid_job;
mod read_coverage;
mod refused_pack_work;
mod reopen;
mod root_settles;
mod second_pass;
mod second_run;
mod third_run;
