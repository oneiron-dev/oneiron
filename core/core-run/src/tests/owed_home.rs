//! One Store accepts only one final end, even with two writers and delayed commits.

use super::*;
use proptest::prelude::*;

pub(super) const KEY: &[u8] = b"act 1, request 0";
const HOME: Home = Home::ThisMachine;

pub(super) fn owe(b: &mut Bench, now: u64) -> TryId {
    let owed = OwedOutcome {
        request_key: KEY,
        place: place(),
        named: BTreeSet::from([ma(), mb()]),
        started_under: StartedUnder { act: id("act"), grant: Some(id("the pack's grant")) },
    };
    b.land(owe_outcome(&b.view(), &b.here(now), owed, LEASE), 0)
}

pub(super) fn open_try(b: &Bench, machine: MachineId) -> Option<TryRow> {
    let view = b.view();
    let open = read_work(&view, owed_work(KEY))?.open_try()?;
    read_try(&view, open).filter(|tr| tr.machine() == machine)
}

pub(super) fn take(b: &mut Bench, here: Here, tr: TryRow, holder: Holder) {
    let claim = claim(&b.view(), &here, tr.id(), holder, LEASE, None);
    if claim.is_ok_and(|batch| b.try_apply(batch, here.now.0).is_ok())
        && let Ok(Started::Running(batch)) = start(&b.view(), &here, tr.reference(), &holder, true, None)
    {
        let _ = b.try_apply(batch, here.now.0);
    }
}

pub(super) fn carry_owed(from: &Bench, to: &mut Bench, now: u64) {
    carry(from, to, owed_work(KEY), now);
    let entry = RowKey::new(TABLE_OUTCOME_OWED, KEY.to_vec());
    match (from.view().get(&entry), to.view().get(&entry)) {
        (Some(row), None) if to.work(owed_work(KEY)).outcome().is_none() => {
            let draft = Draft::new(entry, row.kind.clone(), row.place, row.body.clone());
            to.apply(Ok(Batch::new().put(draft)), now);
        }
        (None, Some(_)) => to.apply(Ok(Batch::new().delete(entry)), now),
        _ => {}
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
    let t1 = owe(&mut a, 0);
    let on_a = worker(ma(), "boot 1");
    a.claim(t1, on_a, 1);
    a.start(t1, on_a, 1);
    carry_owed(&a, &mut b, 2);
    let none = MachinePart::default();
    // A caller that hands nothing is not the home.
    assert_eq!(word(b.take_over(work, 500)), words::HOME_MACHINE_ONLY);
    b.land(take_over_as(&b.view(), &b.here(500), HOME, work, &none, 0, LEASE), 500);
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
    fn keep(&mut self, batch: Result<Batch, Refusal>, is_a_final_end: bool) {
        if let Ok(batch) = batch {
            self.built.push((batch, is_a_final_end));
        }
    }
    fn make(&mut self, step: Move) {
        let (view, work, none) = (self.store.view(), owed_work(KEY), MachinePart::default());
        match step {
            Move::Take(m) => {
                let Some(tr) = open_try(&self.store, self.here(m).machine).filter(|tr| tr.state() == TryState::Ready) else { return };
                let here = self.here(m);
                take(&mut self.store, here, tr, worker(here.machine, "boot 1"));
            }
            Move::Deliver(m) => {
                let Some(tr) = open_try(&self.store, self.here(m).machine) else { return };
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
        owe(&mut w.store, 1);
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
