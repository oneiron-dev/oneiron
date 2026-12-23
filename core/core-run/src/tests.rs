//! Tests of the Run, named after the invariants of step 3 1.14 they show on one Store (and, for
//! RN-7, RN-12 and RN-13, on two Stores whose work rows are carried by hand as Replica would).

use super::*;
use core_base::fingerprint::Purpose;
use core_base::register::Refusal;
use core_decls::schedule::{JobDecl, When};
use core_line::{HoldId, HoldState, HoldSummary, LineId};
use core_machine::MachinePart;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Committed, Draft, FeedEntry, RowKey, Stamp, View, Want};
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

// Loss guarded: two claims land and two workers run the same try.
#[test]
fn of_two_claims_from_one_view_exactly_one_lands() {
    let mut a = Bench::a();
    let t1 = a.enqueue(new_work("w", effect()), 0);
    let view = a.view();
    let one = claim(
        &view,
        &a.here(1),
        t1,
        Holder::worker(ma(), id("worker 1"), id("boot")),
        LEASE,
        None,
    )
    .unwrap();
    let two = claim(
        &view,
        &a.here(1),
        t1,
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
    assert_eq!(a.tr(t1).holder().map(|h| h.worker), Some(id("worker 1")));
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

// Loss guarded: the Schedule finishes an unconfirmed occurrence and its effect is lost.
#[test]
fn an_unconfirmed_try_is_answered_wait_by_the_schedule() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", effect()), 0);
    a.apply(
        lease_over(&a.view(), &a.here(LEASE), t1).map(|(_, b)| b),
        LEASE,
    );
    assert_eq!(a.tr(t1).state(), TryState::Unconfirmed);
    assert_eq!(
        answer_for_schedule(&a.view(), work).unwrap(),
        ScheduleAnswer::Wait
    );
}

// Loss guarded: lapsed work that may not be taken again runs again with nobody asking.
#[test]
fn the_core_makes_no_next_try_after_a_lapse_of_a_kind_that_may_not_be_taken_again() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"send"]);
    let t1 = a.enqueue(new_work("send", effect()), 0);
    a.claim(t1, worker(ma(), "boot 1"), 0);
    a.apply(renew_executor(&a.view(), &a.here(50), work, LEASE), 50);
    let (next, batch) = lease_over(&a.view(), &a.here(LEASE), t1).unwrap();
    assert_eq!(next, None);
    a.apply(Ok(batch), LEASE);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Lapsed));
    assert_eq!(
        word(next_try(&a.view(), &a.here(101), work, Asker::Core)),
        words::NEEDS_A_PERSON
    );
}

// Loss guarded: a stale holder's move lands as if made under the standing fence.
#[test]
fn a_holder_move_that_names_another_fence_changes_nothing() {
    let mut a = Bench::a();
    let t1 = a.running(new_work("w", effect()), 0);
    let wrong = TryRef {
        try_id: t1,
        fence: 7,
    };
    assert_eq!(
        word(renew(
            &a.view(),
            &a.here(1),
            wrong,
            &worker(ma(), "boot 1"),
            LEASE
        )),
        words::FENCE_STOOD_DOWN
    );
}

// Loss guarded: a revoked try's result lands as if its Grant still stood.
#[test]
fn a_revoked_try_lands_nothing_when_its_grant_was_taken_back() {
    let mut a = Bench::a();
    let stopped = a.running(new_work("stopped", effect()), 0);
    a.apply(revoke(&a.view(), &a.here(1), stopped), 1);
    assert_eq!(a.tr(stopped).closed_as(), Some(&ClosedAs::Revoked));
    assert_eq!(
        result_lands(&a.tr(stopped), GrantNow::TakenBack).unwrap(),
        Landing::Nothing
    );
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

// ---------------------------------------------------------------------------------------------
// The run's record, a paid try, a child
// ---------------------------------------------------------------------------------------------

// Loss guarded: a stood-down holder sends again under the old fence and the effect goes twice.
#[test]
fn fence_check_refuses_a_try_whose_fence_no_longer_stands() {
    let mut a = Bench::a();
    let root = WorkId::of(&[b"root"]);
    a.running(new_work("root", retaken()), 0);
    let mut child = new_work("child", retaken());
    child.root = Some(root);
    let c1 = a.running(child, 1);
    a.apply(
        renew(
            &a.view(),
            &a.here(50),
            a.tr(c1).reference(),
            &worker(ma(), "boot 1"),
            LEASE,
        ),
        50,
    );
    let (_, batch) = take_again(&a.view(), &a.here(101), root, LEASE).unwrap();
    a.apply(Ok(batch), 101);
    assert_eq!(
        word(fence_check(&a.view(), &a.here(110), a.tr(c1).reference())),
        words::FENCE_STOOD_DOWN
    );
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

// Another machine must not run cancelled work just because the executor lease ran out.
#[test]
fn a_cancelled_work_is_never_taken_over_after_its_lease_runs_out() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    a.apply(cancel(&a.view(), &a.here(1), work), 1);
    let (next, batch) = lease_over(&a.view(), &a.here(LEASE), t1).unwrap();
    a.apply(Ok(batch), LEASE);
    assert_eq!(
        (next, a.tr(t1).closed_as()),
        (None, Some(&ClosedAs::Cancelled))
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
}

// A machine whose executor lease ran out must not send the outside effect.
#[test]
fn no_effect_goes_out_after_the_executor_lease_runs_out() {
    let mut a = Bench::a();
    let t1 = a.enqueue(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    a.claim(t1, holder, 50);
    a.start(t1, holder, 50);
    let at = a.tr(t1).reference();
    assert!(fence_check(&a.view(), &a.here(LEASE - 1), at).is_ok());
    assert_eq!(
        word(fence_check(&a.view(), &a.here(LEASE), at)),
        words::LEASE_OVER
    );
}

// Money must not leave with no hold held behind it.
#[test]
fn a_paid_try_is_claimed_and_started_only_with_a_hold_that_is_held() {
    let mut a = Bench::a();
    let mut paid = new_work("paid", effect());
    paid.paid = true;
    let t1 = a.enqueue(paid, 0);
    let holder = worker(ma(), "boot 1");
    assert_eq!(
        word(claim(
            &a.view(),
            &a.here(1),
            t1,
            holder,
            LEASE,
            Some(&hold(HoldState::Spent, id("act")))
        )),
        words::HOLD_NOT_HELD
    );
    let held = hold(HoldState::Held, id("act"));
    a.apply(
        claim(&a.view(), &a.here(1), t1, holder, LEASE, Some(&held)),
        1,
    );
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
