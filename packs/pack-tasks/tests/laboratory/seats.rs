//! A real project and a way to replay calls on its stored rows with a blocked seats read.

use super::laboratory::{Tasks, bytes, frame, id, who};
use core_gate::core_body::part_a::project::READ_SEATS;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{
    Answer, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use pack_tasks::forms::{Fact, FactRow};
use pack_tasks::{kinds, purposes};
use proofs_host::LetIn;
use proofs_host::models::{BodyAlone, Rows, call_of_a_person};

pub fn garden() -> (Tasks, Place, LetIn, LetIn, LetIn) {
    let mut t = Tasks::open();
    let place = t.v.start_project("Garden", id("world"));
    let lead = t.v.let_in("Lee", Some(place));
    let mira = t.v.let_in("Mira", Some(place));
    let pip = t.v.let_in_agent("Pip", Some(place));
    t.v.name_agent(pip.person);
    t.v.never_ask_for_reversible_work();
    t.v.set_project_seats(place, &[mira.person, pip.person], Some(lead.person));
    (t, place, lead, mira, pip)
}

struct Seats<'a> {
    answer: PortAnswer,
    memory: &'a dyn MemoryCalls,
}

impl CoreCalls for Seats<'_> {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        assert_eq!(verb, &READ_SEATS);
        match &self.answer {
            PortAnswer::Held(held) => InnerCall::Held(*held),
            PortAnswer::Refused(reason) => InnerCall::Refused(reason.clone()),
            PortAnswer::Answered(rows) => InnerCall::Done(rows.clone()),
            other => panic!("unexpected seats answer: {other:?}"),
        }
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self.memory
    }

    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!()
    }

    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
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
}

pub struct Replay {
    place: Place,
    rows: Rows,
}

impl Replay {
    pub fn new(t: &mut Tasks, place: Place) -> Self {
        let rows = Rows(t.v.rows_and_reopen().into_iter().collect());
        Self { place, rows }
    }

    pub fn call(
        &self,
        actor: LetIn,
        verb: Name,
        args: Vec<u8>,
        answer: PortAnswer,
    ) -> Result<Answer, Refusal> {
        let mut cx = call_of_a_person(self.place, 1, Default::default());
        cx.actor = Holder::person(who(&actor));
        cx.for_whom = cx.actor;
        let body = pack_tasks::body();
        let host = BodyAlone::new(&body, cx, Rows::default(), []);
        let seats = Seats {
            answer,
            memory: &host,
        };
        body.call(&verb, &host.cx, &self.rows, &frame(args).encode(), &seats)
    }

    /// Read the same assignment in the earlier stored form with the same writer stamp.
    pub fn as_legacy(&mut self, task: Id) {
        let (key, mut row, fact) = self
            .rows
            .0
            .iter()
            .find_map(|(key, row)| {
                if row.kind != kinds::FACT {
                    return None;
                }
                let stored: FactRow = row.read_in_form().unwrap();
                let Fact::LeadAssigned {
                    to,
                    by,
                    replaces,
                    sets_aside,
                } = stored.fact
                else {
                    return None;
                };
                let fact = Fact::Assigned {
                    to,
                    by,
                    replaces,
                    sets_aside,
                };
                (stored.task == task).then(|| (key.clone(), row.clone(), fact))
            })
            .expect("a stored lead assignment");
        self.rows.0.remove(&key);
        let part = Id::of(purposes::FACT, &[&task.to_stored(), &bytes(&fact)]);
        let key = [task.to_stored().as_slice(), b"/", &part.to_stored()].concat();
        row.body = core_pack_api::rows::form::encode(&FactRow { task, fact }).unwrap();
        self.rows.0.insert(RowKey::new(kinds::FACT, key), row);
    }
}
