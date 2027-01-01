//! Two Stores, one home. Takeovers see the current work and wait WAIT past
//! lease expiry. Deliveries commit within WAIT or are lost on restart. This
//! excludes a delayed commit on an isolated Store after a handover.

use super::owed_home::{KEY, carry_owed, open_try, owe, take};
use super::*;
use core_rows::store::Expected;
use proptest::prelude::*;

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
        owe(&mut w.machines[0], 0);
        w.carry(0);
        w.now = 1;
        w
    }
    fn home(&self, m: usize) -> Home {
        if m == self.home { Home::ThisMachine } else { Home::NotThisMachine }
    }
    fn holder(&self, m: usize) -> Holder {
        worker(self.machines[m].machine, &format!("boot {}", self.boots[m]))
    }
    fn carry(&mut self, from: usize) {
        let [a, b] = &mut self.machines;
        if from == 0 {
            carry_owed(a, b, self.now);
        } else {
            carry_owed(b, a, self.now);
        }
    }
    fn land(&mut self, m: usize, batch: Result<Batch, Refusal>) {
        let now = self.now;
        if let Ok(batch) = batch {
            let _ = self.machines[m].try_apply(batch, now);
        }
    }
    fn make(&mut self, step: Step) {
        let now = self.now;
        match step {
            Step::Take(m) => {
                let Some(tr) = open_try(&self.machines[m], self.machines[m].machine).filter(|tr| tr.state() == TryState::Ready) else { return };
                let holder = self.holder(m);
                let here = self.machines[m].here(now);
                take(&mut self.machines[m], here, tr, holder);
            }
            Step::Build(m) => {
                let Some(tr) = open_try(&self.machines[m], self.machines[m].machine) else { return };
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
                let Some(tr) = open_try(&self.machines[m], self.machines[m].machine) else { return };
                let renewed = renew(&self.machines[m].view(), &self.machines[m].here(now), tr.reference(), &self.holder(m), LEASE);
                self.land(m, renewed);
            }
            Step::TakeOver(m) => {
                self.home = m;
                self.carry(1 - m);
                let taken = take_over_as(&self.machines[m].view(), &self.machines[m].here(now), self.home(m), owed_work(KEY), &MachinePart::default(), WAIT, LEASE);
                self.land(m, taken.map(|(_, batch)| batch));
            }
            Step::TakeAgain(m) => {
                let again = take_again_as(&self.machines[m].view(), &self.machines[m].here(now), self.home(m), owed_work(KEY), LEASE);
                self.land(m, again.map(|(_, batch)| batch));
            }
            Step::Carry => {
                self.carry(0);
                self.carry(1);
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
