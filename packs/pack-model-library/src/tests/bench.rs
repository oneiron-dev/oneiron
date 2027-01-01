use super::*;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey, View, Want};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use proofs_host::models::{encode, stamp};
use proofs_host::{decode, frame};
use serde::{Serialize, de::DeserializeOwned};

// Direct calls allow a controlled clock and two pending batches over the same rows.
pub(super) struct Bench {
    pub cx: ActContext,
    owner: Id,
    rows: Rows,
    library: catalogue::Library,
}

impl Bench {
    pub fn new() -> Self {
        let cx = call_of_a_person(place(), 100 * DAY_MS, Default::default());
        Self {
            owner: cx.actor.id,
            cx,
            rows: Rows::default(),
            library: body(),
        }
    }

    pub fn answer(&self, verb: Name, args: &impl Serialize) -> Result<Answer, Refusal> {
        self.library
            .call(&verb, &self.cx, &self.rows, &frame(encode(args)), self)
    }

    pub fn commit(&mut self, batch: Batch) -> bool {
        for expect in batch.expects {
            let row = self.rows.0.get(&expect.key);
            let matches = match expect.is {
                Expected::Present => row.is_some(),
                Expected::Absent => row.is_none(),
                Expected::Version(id) => row.is_some_and(|r| r.version() == id),
            };
            if !matches {
                return false;
            }
        }
        let mut stamp = stamp("act");
        stamp.when = self.cx.at;
        stamp.who = self.cx.actor.id;
        for want in batch.wants {
            let Want::Put(draft) = want else {
                panic!("unexpected mutation {want:?}")
            };
            let (key, row) = draft.stamped(&stamp);
            self.rows.0.insert(key, row);
        }
        true
    }

    pub fn act<T: DeserializeOwned>(
        &mut self,
        verb: Name,
        args: &impl Serialize,
    ) -> Result<T, Refusal> {
        let answer = self.answer(verb, args)?;
        assert!(self.commit(answer.batch));
        Ok(decode(&answer.output))
    }

    pub fn publish(&mut self, p: &Put) -> PlanRevision {
        self.act::<PutResult>(PUT, p).unwrap();
        self.act::<List>(READ, &Read::default())
            .unwrap()
            .plan
            .unwrap()
    }
}

impl CoreCalls for Bench {
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(vec![self.owner])
    }
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        panic!("unexpected verb {verb}")
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        panic!("unexpected port {}", call.port)
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!()
    }
}
