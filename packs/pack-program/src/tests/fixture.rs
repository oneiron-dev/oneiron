//! In-memory host for receipt and landing sequences. The real Program body builds
//! every batch. A conflicting expectation makes a simulated commit fail.

use crate::forms::ProcessRequest;
use crate::{PORT, PORT_LAND, PORT_RUN, ProgramBody, tasks};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Expected, Row, RowKey, Stamp, View, Want};
use core_pack_api::run_evidence::ProducerFact;
use core_pack_api::{
    ActContext, BoundEnvelope, CompiledBody, CoreCalls, FarAnswer, InnerCall, OutcomeTold, OutsideOutcome,
    PortAnswer, PortCall, RequestFrame, RequestKey,
};
use proofs_host::frame;
use proofs_host::models::{Rows, encode, id};
use std::cell::{Cell, RefCell};

pub(crate) fn sent(answer: impl serde::Serialize) -> OutsideOutcome {
    let body = serde_json::to_vec(&answer).unwrap();
    let far = FarAnswer { status: 200, body, ..Default::default() };
    OutsideOutcome::Sent { answer: far.encode() }
}

pub(crate) fn completed(act: Id, lines: &[&str], fields: serde_json::Value) -> OutcomeTold {
    let base = serde_json::json!({ "exit": 0, "millis": 1, "out": lines, "err": [] });
    let outcome = sent(proofs_host::program::with(&base, fields));
    OutcomeTold { act, request: 0, port: PORT, outcome }
}

#[derive(Default)]
pub(crate) struct Host {
    pub rows: Rows,
    pub facts: RefCell<Vec<ProducerFact>>,
    pub request: RefCell<Option<ProcessRequest>>,
    pub owners: Cell<u32>,
    pub refuse: bool,
    pub task: Option<Vec<u8>>,
}

impl Host {
    pub fn invoke(
        &mut self, verb: &Name, actor: Holder, act: Id, at: Moment, args: &impl serde::Serialize,
    ) -> Result<(Vec<u8>, usize), Refusal> {
        let cx = ActContext {
            actor, for_whom: actor, at, act, place: Place::whole_world(id("world")),
            scope: ScopeValue::nothing(actor.id, at), settings: Default::default(),
        };
        let input = frame(encode(args));
        self.request.take();
        let answer = ProgramBody.call(verb, &cx, &self.rows, &input, self)?;
        let stamp = Stamp { who: actor.id, when: at, basis: act, machine: id("machine") };
        let count = answer.batch.wants.len();
        for expected in answer.batch.expects {
            let now = self.rows.0.get(&expected.key).map(Row::version);
            let holds = match expected.is {
                Expected::Absent => now.is_none(),
                Expected::Present => now.is_some(),
                Expected::Version(v) => now == Some(v),
            };
            assert!(holds, "stale write at {:?}", expected.key);
        }
        for want in answer.batch.wants {
            match want {
                Want::Put(draft) => {
                    let (key, row) = draft.stamped(&stamp);
                    self.rows.0.insert(key, row);
                }
                Want::Delete(key) if self.task.is_some() => { self.rows.0.remove(&key); }
                Want::Owe { .. } if self.task.is_some() => {}
                _ => panic!("only puts on runs"),
            }
        }
        Ok((answer.output, count))
    }
}

impl CoreCalls for Host {
    fn note_run_fact(&self, fact: ProducerFact) {
        assert!(!encode(&fact).windows(7).any(|w| w == b"private"));
        self.facts.borrow_mut().push(fact);
    }

    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        self.owners.set(self.owners.get() + 1);
        Ok(vec![])
    }

    fn call_port(&self, call: &PortCall, bytes: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        if call != &PortCall::new(PORT, PORT_RUN) {
            assert!(self.task.is_some());
            assert_eq!(call, &PortCall::new(PORT, PORT_LAND));
        }
        assert!(bound.is_none());
        let request = serde_json::from_slice(&RequestFrame::read(bytes).unwrap().body).unwrap();
        assert!(self.request.replace(Some(request)).is_none());
        if self.refuse {
            return PortAnswer::Refused(Refusal::new(Name::new("test.refused"), "private reason"));
        }
        PortAnswer::Journalled(RequestKey { act: id("send"), number: 0 })
    }

    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        assert_eq!(verb, &tasks::GET);
        InnerCall::Done(self.task.clone().expect("no task loaded"))
    }

    fn call_as_caller(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }

    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        assert!(self.task.is_some());
        None
    }

    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }

    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }

    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!()
    }
}
