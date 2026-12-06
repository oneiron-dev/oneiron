//! Card T12, "one executor, behind the fence", across machines and inside one Store.
//!
//! Who may take: the home machine in force and no other (cards T13 and T26), whatever a machine's
//! own copy of the lease says. The landing: a delivery expects the rows its judgement read. A
//! let-go and a delivery compete at those rows; a let-go on a machine that is not the home is a
//! request. Last, a property over every order of the moves on one Store: one final end, never two.

use super::*;
use proptest::prelude::*;

const KEY: &[u8] = b"act 1, request 0";
const HOME: Home = Home::ThisMachine;

fn owed(request_key: &[u8]) -> OwedOutcome<'_> {
    OwedOutcome {
        request_key,
        place: place(),
        named: BTreeSet::from([ma(), mb()]),
        started_under: StartedUnder { act: id("act"), grant: Some(id("the pack's grant")) },
    }
}

/// The entry's own batch: one row of the pack's per delivery, under a key of its own and with no
/// expectation, so that nothing but Run's part of the commit keeps a second delivery out.
fn told(n: u8) -> Batch {
    let key = RowKey::new(Name::new("test.told"), vec![n]);
    Batch::new().put(Draft::in_form(key, Name::new("test.told"), place(), &n).expect("a number has a form"))
}

fn times_told(b: &Bench) -> usize {
    b.view().scan(&Name::new("test.told"), &[]).len()
}

/// The owed work on machine a, its delivery running under a's first fence.
fn delivery_running(a: &mut Bench, key: &[u8]) -> (TryId, Holder) {
    let (t, batch) = owe_outcome(&a.view(), &a.here(0), owed(key), LEASE).expect("the outcome is owed");
    a.apply(Ok(batch), 0);
    let holder = worker(a.machine, "boot 1");
    a.claim(t, holder, 1);
    a.start(t, holder, 1);
    (t, holder)
}

/// The work's row and the index entry travel, as Replica would carry them.
fn carry_owed(from: &Bench, to: &mut Bench, key: &[u8], now: u64) {
    carry(from, to, owed_work(key), now);
    let entry = RowKey::new(TABLE_OUTCOME_OWED, key.to_vec());
    if let (Some(row), None) = (from.view().get(&entry), to.view().get(&entry)) {
        to.apply(Ok(Batch::new().put(Draft { key: entry, kind: row.kind.clone(), place: row.place, body: row.body.clone(), readers: None })), now);
    }
}

fn executor_of(b: &Bench) -> (MachineId, u64) {
    let executor = b.work(owed_work(KEY)).executor().expect("the work names its executor");
    (executor.machine, executor.fence)
}

/// Cards T13 and T26. The stale take that two machines could both make before: the home moved to
/// b and b took the work over; a has not met b, and on its own copy it is the executor whose lease
/// ran out. It is not the home, so it takes nothing and delivers nothing: fence 2 is b's alone.
#[test]
fn owed_work_is_taken_by_the_home_machine_and_by_no_other_whatever_its_copy_of_the_lease_says() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = owed_work(KEY);
    let (t1, on_a) = delivery_running(&mut a, KEY);
    carry_owed(&a, &mut b, KEY, 2);
    let none = MachinePart::default();
    // A caller that hands nothing is not the home.
    assert_eq!(word(take_over(&b.view(), &b.here(500), work, &none, 0, LEASE)), words::HOME_MACHINE_ONLY);
    let (_, batch) = take_over_as(&b.view(), &b.here(500), HOME, work, &none, 0, LEASE).expect("the home takes over");
    b.apply(Ok(batch), 500);
    for home in [Home::NotThisMachine, Home::default()] {
        assert_eq!(word(take_again_as(&a.view(), &a.here(501), home, work, LEASE)), words::HOME_MACHINE_ONLY);
        // Not under a lease that is still live on its own copy either.
        assert_eq!(word(deliver_outcome(&a.view(), &a.here(50), home, KEY, a.tr(t1).reference(), &on_a)), words::HOME_MACHINE_ONLY);
    }
    assert_eq!(word(take_again(&a.view(), &a.here(501), work, LEASE)), words::HOME_MACHINE_ONLY);
    assert_eq!(word(outcome_delivered(&a.view(), &a.here(50), KEY, a.tr(t1).reference(), &on_a)), words::HOME_MACHINE_ONLY);
    assert_eq!((executor_of(&a), executor_of(&b)), ((ma(), 1), (mb(), 2)), "the next fence number was made once");
    // The rule is for work wanted once: other work is taken again as before, by a caller that hands nothing.
    let other = a.running(new_work("sweep", retaken()), 0);
    assert!(take_again(&a.view(), &a.here(501), a.tr(other).work(), LEASE).is_ok());
}

/// The landing inside one Store: the lease is judged when the delivery is built, and the batch
/// expects the rows that judgement read. A lease that was renewed, or a take-over that landed,
/// between the judgement and the commit refuses the delivery at the commit.
/// Old-fix property RN24: Run writes keep their originating try and fence across execution boundaries rather than using the receiving worker's context.
#[test]
fn a_delivery_whose_lease_changed_since_its_judgement_does_not_land() {
    let mut a = Bench::a();
    let work = owed_work(KEY);
    let (t, on_a) = delivery_running(&mut a, KEY);
    let judged = deliver_outcome(&a.view(), &a.here(2), HOME, KEY, a.tr(t).reference(), &on_a).expect("the lease is live").and(told(1));
    a.apply(renew_executor(&a.view(), &a.here(3), work, LEASE), 3);
    assert!(a.try_apply(judged.clone(), 4).is_err(), "judged on the lease before the renewal");
    assert_eq!((times_told(&a), outcomes_owed(&a.view()).len()), (0, 1));
    // The home moves and the next home's take-over lands in this Store.
    let b = Here { machine: mb(), copy: a.copy, now: Moment(500) };
    let (_, batch) = take_over_as(&a.view(), &b, HOME, work, &MachinePart::default(), 0, LEASE).expect("the lease is over");
    let rejudged = deliver_outcome(&a.view(), &a.here(5), HOME, KEY, a.tr(t).reference(), &on_a).expect("still the executor here").and(told(2));
    a.apply(Ok(batch), 500);
    assert!(a.try_apply(rejudged, 501).is_err(), "judged before the take-over landed");
    assert!(a.try_apply(judged, 501).is_err());
    assert_eq!((times_told(&a), outcomes_owed(&a.view()).len()), (0, 1), "the outcome is still owed, to the next executor");
}

/// A let-go and a delivery judged on one view: whichever lands first ends the mark, and the Store
/// refuses the other as stale.
#[test]
fn of_a_let_go_and_a_delivery_judged_on_one_view_exactly_one_lands() {
    for delivery_first in [true, false] {
        let mut a = Bench::a();
        let (t, on_a) = delivery_running(&mut a, KEY);
        let delivery = deliver_outcome(&a.view(), &a.here(2), HOME, KEY, a.tr(t).reference(), &on_a).expect("the lease is live").and(told(1));
        let LetGo::Ended(let_go) = let_outcome_go(&a.view(), &a.here(2), HOME, KEY).expect("the home lets go") else {
            panic!("on the home a let-go ends the mark")
        };
        let (first, second) = if delivery_first { (delivery, let_go) } else { (let_go, delivery) };
        a.apply(Ok(first), 3);
        assert!(a.try_apply(second, 4).is_err(), "the second of the two is refused as stale");
        assert!(outcomes_owed(&a.view()).is_empty());
        let (outcome, told) = if delivery_first { (WorkOutcome::Done, 1) } else { (WorkOutcome::Cancelled, 0) };
        assert_eq!((a.work(owed_work(KEY)).outcome(), times_told(&a)), (Some(&outcome), told));
    }
}

/// A let-go on a machine that is not the home is a request: it ends nothing there. The home
/// settles it when it arrives; a delivery that landed on the home first stands on every copy.
#[test]
fn a_let_go_on_a_machine_that_is_not_the_home_is_a_request_that_the_home_settles() {
    for home_delivers_first in [true, false] {
        let (mut a, mut b) = (Bench::a(), Bench::b());
        let work = owed_work(KEY);
        let (t, on_a) = delivery_running(&mut a, KEY);
        carry_owed(&a, &mut b, KEY, 2);
        let asked = let_outcome_go(&b.view(), &b.here(3), Home::NotThisMachine, KEY).expect("a request is allowed");
        assert!(matches!(asked, LetGo::Asked(_)));
        b.apply(Ok(asked.batch()), 3);
        assert_eq!(outcomes_owed(&b.view()).len(), 1, "a request ends nothing on the machine that made it");
        let delivery = deliver_outcome(&a.view(), &a.here(4), HOME, KEY, a.tr(t).reference(), &on_a).expect("the request has not arrived").and(told(1));
        if home_delivers_first {
            a.apply(Ok(delivery), 4);
            carry(&b, &mut a, work, 5);
            carry(&a, &mut b, work, 5);
            assert_eq!((a.work(work).outcome(), b.work(work).outcome()), (Some(&WorkOutcome::Done), Some(&WorkOutcome::Done)));
            assert!(let_go_asked(&a.view()).is_empty(), "nothing is left to settle");
            assert!(matches!(let_outcome_go(&b.view(), &b.here(6), Home::NotThisMachine, KEY), Ok(LetGo::NotOwed(_))));
        } else {
            carry(&b, &mut a, work, 4);
            assert!(a.try_apply(delivery, 5).is_err(), "judged before the request arrived");
            assert_eq!(word(deliver_outcome(&a.view(), &a.here(5), HOME, KEY, a.tr(t).reference(), &on_a)), words::CANCELLED);
            assert_eq!(let_go_asked(&a.view()), vec![KEY.to_vec()]);
            let settled = let_outcome_go(&a.view(), &a.here(6), HOME, KEY).expect("the home settles the request");
            assert!(matches!(settled, LetGo::Ended(_)));
            a.apply(Ok(settled.batch()), 6);
            assert!(outcomes_owed(&a.view()).is_empty() && let_go_asked(&a.view()).is_empty());
            assert_eq!(times_told(&a), 0);
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Move {
    Take(usize),
    Deliver(usize),
    LetGo(usize),
    TakeOver(usize),
    TakeAgain(usize),
    Renew(usize),
    Land(usize),
    Wait(u64),
}

fn a_move() -> impl Strategy<Value = Move> {
    prop_oneof![
        (0usize..2).prop_map(Move::Take),
        (0usize..2).prop_map(Move::Deliver),
        (0usize..2).prop_map(Move::LetGo),
        (0usize..2).prop_map(Move::TakeOver),
        (0usize..2).prop_map(Move::TakeAgain),
        (0usize..2).prop_map(Move::Renew),
        (0usize..8).prop_map(Move::Land),
        (1u64..2 * LEASE).prop_map(Move::Wait),
    ]
}

/// One Store that two machines write (the home's, with the other's rows as they arrive). Every
/// judged batch is kept and may land at any later moment, in any order, or never.
struct OneStore {
    store: Bench,
    home: usize,
    built: Vec<(Batch, bool)>,
    final_ends: usize,
    now: u64,
}

impl OneStore {
    fn here(&self, m: usize) -> Here {
        Here { machine: [ma(), mb()][m], copy: self.store.copy, now: Moment(self.now) }
    }
    fn home(&self, m: usize) -> Home {
        if m == self.home { HOME } else { Home::NotThisMachine }
    }
    fn open_try(&self, m: usize) -> Option<TryRow> {
        let view = self.store.view();
        let open = read_work(&view, owed_work(KEY))?.open_try()?;
        read_try(&view, open).filter(|tr| tr.machine() == [ma(), mb()][m])
    }
    fn keep(&mut self, batch: Result<Batch, Refusal>, is_a_final_end: bool) {
        if let Ok(batch) = batch {
            self.built.push((batch, is_a_final_end));
        }
    }
    fn make(&mut self, step: Move) {
        let (view, work, none) = (self.store.view(), owed_work(KEY), MachinePart::default());
        match step {
            Move::Take(m) => {
                let Some(tr) = self.open_try(m).filter(|tr| tr.state() == TryState::Ready) else { return };
                let (here, holder) = (self.here(m), worker([ma(), mb()][m], "boot 1"));
                let claimed = claim(&view, &here, tr.id(), holder, LEASE, None);
                if claimed.is_ok_and(|batch| self.store.try_apply(batch, self.now).is_ok())
                    && let Ok(Started::Running(batch)) = start(&self.store.view(), &here, tr.reference(), &holder, true, None)
                {
                    let _ = self.store.try_apply(batch, self.now);
                }
            }
            Move::Deliver(m) => {
                let Some(tr) = self.open_try(m) else { return };
                let holder = worker([ma(), mb()][m], "boot 1");
                let n = self.built.len() as u8;
                let delivery = deliver_outcome(&view, &self.here(m), self.home(m), KEY, tr.reference(), &holder);
                self.keep(delivery.map(|batch| batch.and(told(n))), true);
            }
            Move::LetGo(m) => match let_outcome_go(&view, &self.here(m), self.home(m), KEY) {
                Ok(LetGo::Ended(batch)) => self.keep(Ok(batch), true),
                Ok(other) => self.keep(Ok(other.batch()), false),
                Err(_) => {}
            },
            Move::TakeOver(m) => {
                // The hand-over's last step: the home moves, then the next home takes the work over.
                self.home = m;
                let taken = take_over_as(&view, &self.here(m), self.home(m), work, &none, 0, LEASE);
                self.keep(taken.map(|(_, batch)| batch), false);
            }
            Move::TakeAgain(m) => {
                let again = take_again_as(&view, &self.here(m), self.home(m), work, LEASE);
                self.keep(again.map(|(_, batch)| batch), false);
            }
            Move::Renew(m) => self.keep(renew_executor(&view, &self.here(m), work, LEASE), false),
            Move::Land(n) => {
                if self.built.is_empty() {
                    return;
                }
                let (batch, is_a_final_end) = self.built.remove(n % self.built.len());
                if !batch.is_empty() && self.store.try_apply(batch, self.now).is_ok() && is_a_final_end {
                    self.final_ends += 1;
                }
            }
            Move::Wait(ms) => self.now += ms,
        }
        self.now += 1;
    }
}

proptest! {
    /// Card T12 on one Store: whatever the order of takes, deliveries, let-gos, take-overs, renewals
    /// and landings, the owed outcome has at most one final end, and once it has one it is owed no more.
    #[test]
    fn on_one_store_an_owed_outcome_has_one_final_end_whatever_the_order_of_the_moves(
        moves in proptest::collection::vec(a_move(), 0..60),
    ) {
        let mut w = OneStore { store: Bench::a(), home: 0, built: Vec::new(), final_ends: 0, now: 1 };
        let (_, batch) = owe_outcome(&w.store.view(), &w.here(0), owed(KEY), LEASE).expect("the outcome is owed");
        w.store.apply(Ok(batch), 0);
        for step in moves {
            w.make(step);
            prop_assert!(w.final_ends <= 1 && times_told(&w.store) <= 1, "a second final end after {step:?}");
            if w.final_ends == 1 {
                prop_assert!(outcomes_owed(&w.store.view()).is_empty(), "ended and still owed after {step:?}");
            }
        }
        // Every batch that was judged and not landed is tried now: none of them is a second end.
        while !w.built.is_empty() {
            w.make(Move::Land(0));
        }
        prop_assert!(w.final_ends <= 1 && times_told(&w.store) <= 1);
    }
}
