use super::{id, n, world};
use crate::decls::grant::powers;
use crate::run_evidence::{
    AttemptRef, EvidenceRef, FinishFact, PlanFact, ProducerFact, RunWindow, StartFact, TaskFact,
};
use crate::{BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall, READ_MODELS_OF_ACTS, words};
use core_base::register::{Name, Refusal};
use core_rows::memory::MemoryCalls;
use core_rows::scope::Moment;
use core_rows::store::{BlobHash, ByteRange, RowKey, View};

// A pack using only the required methods gets no implicit authority.
struct Closed;

impl CoreCalls for Closed {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!()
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
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
}

#[test]
fn closed_default_refuses_reads_and_binds_and_ignores_producer_facts() {
    let core: &dyn CoreCalls = &Closed;
    let task = id("task");
    let attempt = AttemptRef { attempt: id("try"), work: Some(id("work")), generation: 3 };
    let ask = RunWindow { from: Moment(0), to: Moment(200), after: None };
    let anchor = RowKey::by_id(n("health.card"), id("card"));
    let refs = [EvidenceRef::new(id("source"))];
    let check_closed = || {
        assert_eq!(core.owners().unwrap_err().word, words::OWNERS_NOT_TOLD);
        assert_eq!(core.signature_stands(&[1; 32], b"words", &[2; 64]), None);
        assert!(!core.called_by_a_body());
        assert!(!core.readers_cover_place(&world()));
        assert_eq!(core.named_outcome(), None);
        assert_eq!(core.duplex_outcome(), None);
        assert_eq!(core.run_evidence(&ask).unwrap_err().word, words::NO_RECEIPT_READ);
        assert_eq!(core.bind_run_source(&anchor, &refs).unwrap_err().word, words::NO_RECEIPT_READ);
        assert_eq!(core.run_of_act(), None);
        let err = core.models_of_persons_acts(id("person"), None).unwrap_err();
        assert_eq!(err.word, words::NO_RECEIPT_READ);
    };
    check_closed();
    for result in [None, Some(id("result"))] {
        let task_try = AttemptRef { attempt: id("attempt"), work: None, generation: 2 };
        core.note_run_fact(ProducerFact::Task(TaskFact { task, attempt: Some(task_try), result }));
        core.note_run_fact(ProducerFact::Start(StartFact { attempt, task: Some(task), plan: Some(id("plan")) }));
        core.note_run_fact(ProducerFact::Finish(FinishFact { attempt, task: Some(task), result, spent: Some(420) }));
        core.note_run_fact(ProducerFact::Plan(PlanFact {
            plan: id("plan"), task: Some(task), team: Some(id("team")), expected_spend: Some(500),
        }));
        check_closed();
    }
    assert_ne!(powers::READ_RUN_EVIDENCE, READ_MODELS_OF_ACTS);
}
