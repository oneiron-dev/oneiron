//! Tests of the Run, named after the invariants of step 3 1.14 they show on one Store (and, for
//! RN-7, RN-12 and RN-13, on two Stores whose work rows are carried by hand as Replica would).

use super::*;
use core_base::register::Refusal;
use core_decls::schedule::{JobDecl, When};
use core_line::{HoldId, HoldState, HoldSummary, LineId};
use core_machine::MachinePart;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, FeedEntry, RowKey, View, Want};
use core_schedule::Arming;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use crate as run;
mod fixture;
use fixture::*;

fn word<T: Debug>(r: Result<T, Refusal>) -> Name {
    r.expect_err("the move is refused").word
}

impl Bench {
    fn b() -> Self {
        Self::new(mb(), "copy b")
    }

    fn running(&mut self, new: NewWork, now: u64) -> TryId {
        let try_id = self.enqueue(new, now);
        let holder = worker(self.machine, "boot 1");
        self.claim(try_id, holder, now);
        self.start(try_id, holder, now);
        try_id
    }

    fn root_and_child(&mut self) -> (WorkId, TryId) {
        let root = new_work("root", retaken());
        let mut child = new_work("child", retaken());
        let work = root.work;
        child.root = Some(work);
        self.running(root, 0);
        (work, self.running(child, 1))
    }

    fn unconfirmed(&mut self, name: &str, kind: WorkKind) -> (WorkId, TryId) {
        let new = new_work(name, kind);
        let work = new.work;
        let first = self.running(new, 0);
        let next = self.land(lease_over(&self.view(), &self.here(LEASE), first), LEASE);
        assert_eq!(next, None);
        assert_eq!(self.tr(first).state(), TryState::Unconfirmed);
        (work, first)
    }

    fn take_over(&self, work: WorkId, now: u64) -> Result<(TryId, Batch), Refusal> {
        take_over(&self.view(), &self.here(now), work, &MachinePart::default(), 0, LEASE)
    }
}

fn running_effect() -> (Bench, TryRef, Holder) {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let row = a.tr(t);
    let holder = worker(ma(), "boot 1");
    assert_eq!(row.holder(), Some(holder));
    (a, row.reference(), holder)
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

#[test]
fn of_two_claims_from_one_view_exactly_one_lands() {
    let mut a = Bench::a();
    let t1 = a.enqueue(new_work("w", effect()), 0);
    let view = a.view();
    let [one, two] = ["worker 1", "worker 2"].map(|name| {
        let holder = Holder::worker(ma(), id(name), id("boot"));
        claim(&view, &a.here(1), t1, holder, LEASE, None).unwrap()
    });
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
    let (work, t1) = a.unconfirmed("w", effect());
    let here = a.here(LEASE);
    let starter = Asker::Person(id("starter"));
    assert_eq!(word(next_try(&a.view(), &here, work, starter)), words::UNCONFIRMED);
    assert_eq!(word(stand_down(&a.view(), &here, t1)), words::UNCONFIRMED);
    carry(&a, &mut b, work, LEASE);
    assert_eq!(word(b.take_over(work, 500)), words::NEEDS_A_PERSON);
    a.apply(write_off(&a.view(), &a.here(200), t1, id("owner")), 200);
    assert_eq!(a.tr(t1).state(), TryState::WrittenOff);
    // A write-off is followed only by a person's ask, and the executor takes the work again first.
    a.land(take_again(&a.view(), &a.here(201), work, LEASE), 201);
    let view = a.view();
    let retry = |who| next_try(&view, &a.here(202), work, who);
    assert_eq!(word(retry(Asker::Core)), words::NEEDS_A_PERSON);
    let t2 = a.land(retry(starter), 202);
    assert_eq!((a.tr(t2).goes_on_from(), a.tr(t2).fence()), (Some(t1), 2));
}

/// Old-fix property RN3: a Run with an unconfirmed try keeps its outcome unknown and starts no successor until a receipt or an Owner's write-off.
#[test]
fn rn_4_a_late_receipt_closes_an_unconfirmed_try() {
    let mut a = Bench::a();
    let (work, t1) = a.unconfirmed("w", effect());
    a.apply(confirm(&a.view(), &a.here(150), t1, EndHow::Done), 150);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Ended(EndHow::Done)));
    assert_eq!(a.work(work).outcome(), Some(&WorkOutcome::Done));
}

#[test]
fn an_unconfirmed_try_is_answered_wait_by_the_schedule() {
    let mut a = Bench::a();
    let (work, _) = a.unconfirmed("w", effect());
    assert_eq!(answer_for_schedule(&a.view(), work).unwrap(), ScheduleAnswer::Wait);
}

#[test]
fn the_core_makes_no_next_try_after_a_lapse_of_a_kind_that_may_not_be_taken_again() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"send"]);
    let t1 = a.enqueue(new_work("send", effect()), 0);
    a.claim(t1, worker(ma(), "boot 1"), 0);
    a.apply(renew_executor(&a.view(), &a.here(50), work, LEASE), 50);
    let next = a.land(lease_over(&a.view(), &a.here(LEASE), t1), LEASE);
    assert_eq!(next, None);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Lapsed));
    assert_eq!(
        word(next_try(&a.view(), &a.here(101), work, Asker::Core)),
        words::NEEDS_A_PERSON
    );
}

#[test]
fn a_holder_move_that_names_another_fence_changes_nothing() {
    let (a, at, holder) = running_effect();
    let wrong = TryRef { fence: 7, ..at };
    let attempt = renew(&a.view(), &a.here(1), wrong, &holder, LEASE);
    assert_eq!(word(attempt), words::FENCE_STOOD_DOWN);
}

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
    let (a, at, local) = running_effect();
    let here = a.here(1);
    let away = Here { machine: mb(), ..here };
    let other = worker(mb(), "boot 1");
    for (place, by) in [(away, other), (here, other), (away, local)] {
        let refused = end(&a.view(), &place, at, &by, EndHow::Done);
        assert_eq!(word(refused), words::NOT_THE_RUNNING_MACHINE);
    }
}

/// Old-fix property RN6: a Run journals each start before acting and never starts a try again when recovery finds that start already recorded.
#[test]
fn rn_9_a_try_found_started_after_a_restart_is_not_started_again() {
    let mut a = Bench::a();
    let sweep = a.running(new_work("sweep", retaken()), 0);
    let send = a.running(new_work("send", effect()), 0);
    let restart = |boot| after_restart(&a.view(), &a.here(10), id(boot));
    assert!(restart("boot 1").is_empty(), "the same boot goes on");
    let answers = restart("boot 2");
    assert_eq!(answers.len(), 2);
    for (try_id, answer) in answers {
        a.land(answer, 10);
        let holder = worker(ma(), "boot 1");
        let at = a.tr(try_id).reference();
        let refused = start(&a.view(), &a.here(11), at, &holder, true, None);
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
    let at = a.tr(t1).reference();
    a.apply(park(&a.view(), &a.here(1), at, awaited.clone()), 1);
    let later = a.here(10_000);
    assert_eq!(word(lease_over(&a.view(), &later, t1)), words::LEASE_LIVE);
    assert!(after_restart(&a.view(), &later, id("boot 2")).is_empty());
    let old = a.work(work).executor().unwrap();
    assert_eq!(word(renew_executor(&a.view(), &b.here(50), work, LEASE)), words::NOT_THE_EXECUTOR);
    assert_eq!(word(renew_executor(&a.view(), &a.here(LEASE), work, LEASE)), words::LEASE_OVER);
    for (at, duration, until) in [(40, 1, LEASE), (50, LEASE, 50 + LEASE), (59, u64::MAX, u64::MAX)] {
        a.apply(renew_executor(&a.view(), &a.here(at), work, duration), at);
        assert_eq!(a.work(work).executor(), Some(Executor { lease_end: Moment(until), ..old }));
    }
    a.apply(give_up(&a.view(), &a.here(60), work), 60);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::GivenBack));
    carry(&a, &mut b, work, 60);
    let t2 = b.land(b.take_over(work, 61), 61);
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
    let (mut a, at, holder) = running_effect();
    let pad = RowKey::new(Name::new("agents.pad"), b"pad 1".to_vec());
    a.apply(own_row(&a.view(), &a.here(1), at, pad.clone()), 1);
    assert_eq!(owned_rows(&a.view(), at.try_id), vec![pad]);
    a.apply(end(&a.view(), &a.here(2), at, &holder, EndHow::Done), 2);
    assert!(owned_rows(&a.view(), at.try_id).is_empty());
}

#[test]
fn fence_check_refuses_a_try_whose_fence_no_longer_stands() {
    let mut a = Bench::a();
    let (root, c1) = a.root_and_child();
    let at = a.tr(c1).reference();
    let holder = worker(ma(), "boot 1");
    a.apply(renew(&a.view(), &a.here(50), at, &holder, LEASE), 50);
    a.land(take_again(&a.view(), &a.here(101), root, LEASE), 101);
    assert_eq!(
        word(fence_check(&a.view(), &a.here(110), a.tr(c1).reference())),
        words::FENCE_STOOD_DOWN
    );
}

/// Old-fix property RN18: only the currently bound Run root settles its associated work, under the recorded authority and only after durably recording its own outcome.
#[test]
fn a_child_runs_under_its_roots_fence_and_stops_when_the_root_moves() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let (root, c1) = a.root_and_child();
    assert_eq!(a.tr(c1).fence(), 1);
    let child = WorkId::of(&[b"child"]);
    assert_eq!(a.work(child).executor(), None);
    let request = renew_executor(&a.view(), &a.here(2), child, LEASE);
    assert_eq!(word(request), words::CHILD_HAS_NO_EXECUTOR);
    carry(&a, &mut b, root, 2);
    b.land(b.take_over(root, LEASE), LEASE);
    carry(&b, &mut a, root, LEASE);
    assert!(
        stood_down(&a.view(), ma()).contains(&c1),
        "the child stops when its root's executor changes"
    );
}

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
    let view = a.view();
    let here = |joined| CopyState { storage: id("restored copy"), joined };
    a.copy = here(false);
    let direct = claim(&view, &a.here(1), t1, worker(ma(), "boot 1"), LEASE, None);
    assert_eq!(word(direct), words::WAITS_FOR_JOIN);
    let scheduled = |copy| {
        may_claim_here(&view, &item, &job, ma(), copy, &MachinePart::default(), Home::ThisMachine)
    };
    assert_eq!(word(scheduled(a.copy)), words::WAITS_FOR_JOIN);
    scheduled(here(true)).unwrap();
}

#[test]
fn a_cancelled_work_is_never_taken_over_after_its_lease_runs_out() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", retaken()), 0);
    a.apply(cancel(&a.view(), &a.here(1), work), 1);
    let next = a.land(lease_over(&a.view(), &a.here(LEASE), t1), LEASE);
    assert_eq!((next, a.tr(t1).closed_as()), (None, Some(&ClosedAs::Cancelled)));
    carry(&a, &mut b, work, LEASE);
    assert_eq!(word(b.take_over(work, 500)), words::CANCELLED);
}

#[test]
fn no_effect_goes_out_after_the_executor_lease_runs_out() {
    for lag in [1, LEASE / 2, LEASE - 1] {
        let mut a = Bench::a();
        let t = a.enqueue(new_work("w", effect()), 0);
        let holder = worker(ma(), "boot 1");
        a.claim(t, holder, lag);
        a.start(t, holder, lag);
        let at = a.tr(t).reference();
        fence_check(&a.view(), &a.here(LEASE - 1), at).unwrap();
        assert_eq!(word(fence_check(&a.view(), &a.here(LEASE), at)), words::LEASE_OVER);
    }
}

#[test]
fn a_paid_try_is_claimed_and_started_only_with_a_hold_that_is_held() {
    let mut a = Bench::a();
    let mut paid = new_work("paid", effect());
    paid.paid = true;
    let t1 = a.enqueue(paid, 0);
    let holder = worker(ma(), "boot 1");
    let view = a.view();
    let acquire = |state| claim(&view, &a.here(1), t1, holder, LEASE, Some(&hold(state, id("act"))));
    assert_eq!(word(acquire(HoldState::Spent)), words::HOLD_NOT_HELD);
    let held = acquire(HoldState::Held);
    a.apply(held, 1);
    let view = a.view();
    let at = a.tr(t1).reference();
    let begin = |state| start(&view, &a.here(2), at, &holder, true, Some(&hold(state, id("act"))));
    assert_eq!(word(begin(HoldState::GivenBack)), words::HOLD_NOT_HELD);
    let Started::Running(batch) = begin(HoldState::Held).unwrap() else { panic!("grant is live") };
    a.apply(Ok(batch), 2);
    assert_eq!(a.tr(t1).state(), TryState::Running);
}

fn pack_step<'a>(pack: &'a Name, kind: &'a Name, key: &'a [u8], bytes: &'a [u8]) -> NewPackWork<'a> {
    NewPackWork {
        pack,
        kind,
        key,
        bytes,
        may_be_taken_again: false,
        tried_again_on: &[],
        place: place(),
        started_under: StartedUnder { act: id("write"), grant: None },
        asker: Some(Asker::Person(id("a person"))),
        started_by: None,
    }
}

fn carry_queued(from: &Bench, to: &mut Bench, work: WorkId, now: u64) {
    let key = RowKey::by_id(TABLE_PACK_WORK, work.0);
    let queued = from.view().get(&key).unwrap();
    let draft = Draft::in_form(key, KIND_PACK_WORK, queued.place, &queued.read_in_form::<PackWorkRow>().unwrap()).unwrap();
    to.apply(Ok(Batch::new().put(draft)), now);
}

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
mod second_pass;
mod second_run;
