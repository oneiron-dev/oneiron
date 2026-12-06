//! Card T12's property of the outcome owed to a pack: one outcome, one delivery, across restarts
//! and changes of executor, in any order of the moves two machines can make.
//!
//! The model: two machines with one clock that every move advances. A machine that takes the work
//! over judges on the current row of the work (it is carried to it first) and waits `WAIT` after
//! the lease end, as the take-over's Setting asks. A delivery lands within less than `WAIT` of the
//! moment it was judged, and anything may land between the two on the same Store; a process that
//! stops loses the batch it had built. That margin is what makes one executor of two machines that
//! have not met: a delivery judged under a live lease has landed before another machine may take
//! the work. One machine is the home in force (cards T13 and T26); a take-over is the hand-over's
//! last step, so it moves the home first. A machine may take its own work again on its own stale
//! row at any moment: only the home's taking is allowed. Not in the model: a delivery that lands
//! later than `WAIT` after its judgement on a Store that has not met the next home (the notes,
//! "What two Stores that have not met still allow").

use super::*;
use core_rows::store::Expected;
use proptest::prelude::*;

const KEY: &[u8] = b"act 1, request 0";
/// The wait before a take-over, and the longest a judged delivery takes to land.
const WAIT: u64 = 20;

#[derive(Clone, Copy, Debug)]
enum Step {
    Take(usize),
    Build(usize),
    Land(usize),
    Restart(usize),
    Renew(usize),
    TakeOver(usize),
    TakeAgain(usize),
    Carry,
    Wait(u64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0usize..2).prop_map(Step::Take),
        (0usize..2).prop_map(Step::Build),
        (0usize..2).prop_map(Step::Land),
        (0usize..2).prop_map(Step::Restart),
        (0usize..2).prop_map(Step::Renew),
        (0usize..2).prop_map(Step::TakeOver),
        (0usize..2).prop_map(Step::TakeAgain),
        Just(Step::Carry),
        (1u64..2 * LEASE).prop_map(Step::Wait),
    ]
}

fn told_key() -> RowKey {
    RowKey::new(Name::new("test.told"), b"told".to_vec())
}

struct World {
    machines: [Bench; 2],
    boots: [u32; 2],
    built: [Option<(u64, Batch)>; 2],
    /// The machine that is the home in force.
    home: usize,
    now: u64,
}

impl World {
    fn new() -> World {
        let mut w = World { machines: [Bench::a(), Bench::b()], boots: [1, 1], built: [None, None], home: 0, now: 0 };
        let owed = OwedOutcome {
            request_key: KEY,
            place: place(),
            named: BTreeSet::from([ma(), mb()]),
            started_under: StartedUnder { act: id("act"), grant: Some(id("the pack's grant")) },
        };
        let (_, batch) = owe_outcome(&w.machines[0].view(), &w.machines[0].here(0), owed, LEASE).expect("the outcome is owed");
        w.machines[0].apply(Ok(batch), 0);
        w.carry(0, 1);
        w.now = 1;
        w
    }
    fn home(&self, m: usize) -> Home {
        if m == self.home { Home::ThisMachine } else { Home::NotThisMachine }
    }
    fn holder(&self, m: usize) -> Holder {
        worker(self.machines[m].machine, &format!("boot {}", self.boots[m]))
    }
    /// The open try of the owed work that this machine made, as its own Store holds it.
    fn open_try(&self, m: usize) -> Option<TryRow> {
        let view = self.machines[m].view();
        let open = read_work(&view, owed_work(KEY))?.open_try()?;
        read_try(&view, open).filter(|tr| tr.machine() == self.machines[m].machine)
    }
    /// The work's row and the index entry travel from one machine to the other.
    fn carry(&mut self, from: usize, to: usize) {
        let (now, entry) = (self.now, RowKey::new(TABLE_OUTCOME_OWED, KEY.to_vec()));
        let (a, b) = self.machines.split_at_mut(1);
        let (from, to) = if (from, to) == (0, 1) { (&a[0], &mut b[0]) } else { (&b[0], &mut a[0]) };
        carry(from, to, owed_work(KEY), now);
        match (from.view().get(&entry), to.view().get(&entry)) {
            (Some(row), None) if read_work(&to.view(), owed_work(KEY)).is_some_and(|w| w.outcome().is_none()) => {
                to.apply(Ok(Batch::new().put(Draft { key: entry, kind: row.kind.clone(), place: row.place, body: row.body.clone(), readers: None })), now)
            }
            (None, Some(_)) => to.apply(Ok(Batch::new().delete(entry)), now),
            _ => {}
        }
    }
    fn land(&mut self, m: usize, batch: Result<Batch, Refusal>) -> bool {
        let now = self.now;
        batch.is_ok_and(|batch| self.machines[m].try_apply(batch, now).is_ok())
    }
    fn make(&mut self, step: Step) {
        let now = self.now;
        match step {
            Step::Take(m) => {
                let Some(tr) = self.open_try(m).filter(|tr| tr.state() == TryState::Ready) else { return };
                let holder = self.holder(m);
                let claimed = claim(&self.machines[m].view(), &self.machines[m].here(now), tr.id(), holder, LEASE, None);
                if self.land(m, claimed)
                    && let Ok(Started::Running(batch)) = start(&self.machines[m].view(), &self.machines[m].here(now), tr.reference(), &holder, true, None)
                {
                    self.land(m, Ok(batch));
                }
            }
            Step::Build(m) => {
                let Some(tr) = self.open_try(m) else { return };
                let delivery = deliver_outcome(&self.machines[m].view(), &self.machines[m].here(now), self.home(m), KEY, tr.reference(), &self.holder(m));
                if let Ok(batch) = delivery {
                    // The entry's own batch: the pack's row, which no delivery has written here yet.
                    let entry = Draft::in_form(told_key(), Name::new("test.told"), place(), &1u8).expect("a number has a form");
                    self.built[m] = Some((now, batch.expect(told_key(), Expected::Absent).put(entry)));
                }
            }
            Step::Land(m) => {
                if let Some((at, batch)) = self.built[m].take()
                    && now - at < WAIT
                {
                    self.land(m, Ok(batch));
                }
            }
            Step::Restart(m) => {
                self.boots[m] += 1;
                self.built[m] = None;
                let boot = id(&format!("boot {}", self.boots[m]));
                for (_, answer) in after_restart(&self.machines[m].view(), &self.machines[m].here(now), boot) {
                    self.land(m, answer.map(|(_, batch)| batch));
                }
            }
            Step::Renew(m) => {
                let Some(tr) = self.open_try(m) else { return };
                let renewed = renew(&self.machines[m].view(), &self.machines[m].here(now), tr.reference(), &self.holder(m), LEASE);
                self.land(m, renewed);
            }
            Step::TakeOver(m) => {
                self.home = m;
                self.carry(1 - m, m);
                let taken = take_over_as(&self.machines[m].view(), &self.machines[m].here(now), self.home(m), owed_work(KEY), &MachinePart::default(), WAIT, LEASE);
                self.land(m, taken.map(|(_, batch)| batch));
            }
            Step::TakeAgain(m) => {
                let again = take_again_as(&self.machines[m].view(), &self.machines[m].here(now), self.home(m), owed_work(KEY), LEASE);
                self.land(m, again.map(|(_, batch)| batch));
            }
            Step::Carry => {
                self.carry(0, 1);
                self.carry(1, 0);
            }
            Step::Wait(ms) => self.now += ms,
        }
        self.now += 1;
    }
    fn told(&self) -> usize {
        self.machines.iter().filter(|m| m.view().get(&told_key()).is_some()).count()
    }
}

proptest! {
    #[test]
    fn one_outcome_is_delivered_at_most_once_whatever_the_order_of_restarts_take_overs_and_deliveries(
        steps in proptest::collection::vec(step(), 0..40),
    ) {
        let mut w = World::new();
        for step in steps {
            w.make(step);
            prop_assert!(w.told() <= 1, "two deliveries after {step:?}");
        }
        // Where it was delivered, the mark has ended there: the work is done and the outcome is not owed.
        for m in &w.machines {
            if m.view().get(&told_key()).is_some() {
                prop_assert_eq!(m.work(owed_work(KEY)).outcome().cloned(), Some(WorkOutcome::Done));
                prop_assert!(outcomes_owed(&m.view()).is_empty());
            }
        }
        // Still owed: the machines meet, every lease runs out, and the home delivers once.
        w.make(Step::Carry);
        if w.told() == 0 {
            w.make(Step::Wait(2 * LEASE + WAIT));
            let m = w.home;
            for step in [Step::Restart(m), Step::TakeAgain(m), Step::TakeOver(m), Step::Take(m), Step::Build(m), Step::Land(m), Step::Carry] {
                w.make(step);
            }
            prop_assert_eq!(w.told(), 1, "an outcome that stayed owed is delivered in the end");
        }
    }
}
