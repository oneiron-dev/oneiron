//! Owned machines: the pack `gpu` itself, with its machines told by the test.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin, PowerRequirement,
    PowerSelect, TestRun, read_input,
};
use pack_compute_scheduler::forms::encode;
use pack_gpu_jobs::fleet::pick::{Candidate, PickAsk, PickSeen};
use pack_gpu_jobs::forms::{OrderOutcome, OrderSeen, OrderState};
use pack_gpu_jobs::verbs;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Fleet {
    /// The machines that would take any work, in the order they are offered.
    pub machines: Vec<Id>,
    /// What is said of every order that stands, in the place of its own state.
    pub state: Option<OrderState>,
    /// That pack answers of every order that it knows none.
    pub hidden: bool,
    /// What was asked: each pick, and the verb of each write.
    pub picks: Vec<PickAsk>,
    pub writes: Vec<Name>,
}

/// The pack's own body; only what its machines say is told by the test.
pub struct Owned {
    real: Box<dyn CompiledBody + Send + Sync>,
    fleet: Arc<Mutex<Fleet>>,
}

impl Owned {
    pub fn of(fleet: &Arc<Mutex<Fleet>>) -> Owned {
        Owned {
            real: Box::new(pack_gpu_jobs::body()),
            fleet: fleet.clone(),
        }
    }
}

impl CompiledBody for Owned {
    fn pin(&self) -> Pin {
        self.real.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &pack_compute_scheduler::gpu::MACHINE_PICK {
            let decl = pack_gpu_jobs::declaration();
            let verb = decl.verbs.iter().find(|verb| verb.name == *name).unwrap();
            let args = read_input(verb, &cx.place, input)?;
            let ask: PickAsk = postcard::from_bytes(&args.args).expect("the pick reads");
            let mut fleet = self.fleet.lock().unwrap();
            let free = fleet.machines.iter().filter(|one| !ask.avoid.contains(one));
            let free: Vec<Candidate> = free
                .map(|machine| Candidate {
                    machine: *machine,
                    blocked: Vec::new(),
                    offered_at: Some(cx.at),
                    sampled_at: None,
                })
                .collect();
            let count = free.len() as u32;
            fleet.picks.push(ask);
            return Ok(Answer {
                output: encode(&PickSeen {
                    default: None,
                    fits: count,
                    count,
                    candidates: free,
                }),
                ..Answer::default()
            });
        }
        let writes = [
            verbs::ORDER_PLACE,
            verbs::ORDER_PLACE_OPEN,
            verbs::ORDER_CANCEL,
        ];
        if writes.contains(name) {
            self.fleet.lock().unwrap().writes.push(name.clone());
        }
        if name == &verbs::ORDER_READ && self.fleet.lock().unwrap().hidden {
            return Err(Refusal::new(
                pack_compute_scheduler::gpu::NO_SUCH_ORDER,
                "not at hand",
            ));
        }
        let mut said = self.real.call(name, cx, view, input, core)?;
        let fleet = self.fleet.lock().unwrap();
        let Some(state) = fleet.state.clone() else {
            return Ok(said);
        };
        if writes.contains(name) {
            let mut one: OrderOutcome = postcard::from_bytes(&said.output).unwrap();
            one.state = state;
            said.output = encode(&one);
        } else if name == &verbs::ORDER_READ {
            let (mut one, _) = postcard::take_from_bytes::<OrderSeen>(&said.output).unwrap();
            one.state.state = state;
            said.output = encode(&one);
        }
        Ok(said)
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        select: &dyn PowerSelect,
    ) -> Result<PowerRequirement, Refusal> {
        self.real.select_power(name, cx, view, input, select)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.real.hook(name, cx, view, point)
    }

    fn test_run(&self) -> TestRun {
        self.real.test_run()
    }
}
