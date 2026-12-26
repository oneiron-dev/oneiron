//! Observe only calls from a seat try. A separate read builds its reference request.

use super::{Loop, answers, bytes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{ActInput, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
use pack_agent_loop::body::window;
use pack_agent_loop::forms::{CallAsked, SeatRun};
use pack_agent_loop::steps::{Half, kept_steps, step_key};
use pack_agent_loop::{outside, verbs};
use proofs_host::decode;
use std::cell::RefCell;
use std::sync::mpsc::channel;

#[derive(Default)]
pub struct Calls {
    pub peeks: usize,
    pub asks: usize,
    pub requests: Vec<Vec<u8>>,
}

struct Spy<'a> {
    core: &'a dyn CoreCalls,
    calls: RefCell<Calls>,
}

impl CoreCalls for Spy<'_> {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let mut calls = self.calls.borrow_mut();
        if *verb == outside::BOARD_FRAME_PEEK {
            calls.peeks += 1;
        } else if *verb == outside::RECALL_ASK {
            calls.asks += 1;
        } else if *verb == outside::MODEL_GENERATE_UNKEPT {
            calls.requests.push(decode::<ActInput>(input).args);
        }
        self.core.call_verb(verb, input)
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self.core.memory()
    }

    fn call_port(&self, call: &PortCall, ask: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        self.core.call_port(call, ask, bound)
    }

    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.core.fill_outcome(call)
    }

    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.core.stage_blob(bytes)
    }

    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.core.read_blob(view, row, hash, range)
    }
}

impl Loop {
    /// Hand the seat one try through the dispatcher, watching its onward calls.
    pub fn watched_try(&mut self, run: &mut SeatRun) -> Calls {
        let (send, receive) = channel();
        self.steps.next(verbs::SEAT_RUN, move |call| {
            let spy = Spy {
                core: call.core,
                calls: RefCell::default(),
            };
            let mut call = call;
            call.core = &spy;
            let answer = call.answer();
            send.send(spy.calls.into_inner()).unwrap();
            answer
        });
        self.try_once(run);
        receive.try_recv().expect("one seat try")
    }

    /// Read the committed opening digest and build the full window with the sending try's
    /// turn time and history, before the model answers and another closed step stands.
    pub fn full_request(&mut self, run: &SeatRun) -> (Id, Id, CallAsked) {
        let (send, receive) = channel();
        let next = run.clone();
        self.steps.next(verbs::WINDOW, move |call| {
            let mut kept = kept_steps(call.view, &next.id);
            let opened = kept.pop().unwrap().opened.unwrap();
            let first = step_key(&next.id, 0, Half::Opened);
            let when = Some(call.view.get(&first).unwrap().stamp.when);
            let full = window::build(call.cx, call.view, call.core, None, &next, &kept, when);
            let full = full.expect("the full window at send");
            let digests = (opened.request.digest, full.made.digest, full.call);
            send.send(digests).unwrap();
            answers(bytes(&full.window))
        });
        self.window(run);
        receive.try_recv().expect("the reference window")
    }
}
