//! Closed defaults for the run-evidence methods of `CoreCalls`.

use super::{NoMemory, id, n};
use crate::decls::grant::powers;
use crate::run_evidence::{
    AttemptRef, EvidenceRef, FinishFact, PlanFact, ProducerFact, RunWindow, StartFact, TaskFact,
};
use crate::{
    BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall, READ_MODELS_OF_ACTS, words,
};
use core_base::register::{Name, Refusal};
use core_rows::memory::MemoryCalls;
use core_rows::scope::Moment;
use core_rows::store::{BlobHash, ByteRange, RowKey, View};

const NOT_USED: Name = Name::new("test.not_used");

/// Minimal `CoreCalls` implementation providing only the six required methods without default
/// bodies, verifying closed defaults on every run-evidence entry.
struct ClosedCore;

impl CoreCalls for ClosedCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(NOT_USED, "unused in test"))
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(NOT_USED, "unused in test"))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(NOT_USED, "unused in test"))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(NOT_USED, "unused in test"))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &NoMemory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
}

fn sample_producer_facts() -> Vec<ProducerFact> {
    let run_try = AttemptRef {
        attempt: id("try.1"),
        work: Some(id("work.1")),
        generation: 3,
    };
    let task_attempt = AttemptRef {
        attempt: id("attempt.2"),
        work: None,
        generation: 2,
    };
    vec![
        ProducerFact::Task(TaskFact {
            task: id("task.1"),
            attempt: Some(task_attempt),
            result: Some(id("result.1")),
        }),
        ProducerFact::Start(StartFact {
            attempt: run_try,
            task: Some(id("task.1")),
            plan: Some(id("plan.1")),
        }),
        ProducerFact::Finish(FinishFact {
            attempt: run_try,
            task: Some(id("task.1")),
            result: Some(id("result.1")),
            spent: Some(420),
        }),
        ProducerFact::Plan(PlanFact {
            plan: id("plan.1"),
            task: Some(id("task.1")),
            team: Some(id("team.1")),
            expected_spend: Some(500),
        }),
    ]
}

#[test]
fn closed_default_refuses_reads_and_binds_and_ignores_producer_facts() {
    let core: &dyn CoreCalls = &ClosedCore;
    for fact in sample_producer_facts() {
        core.note_run_fact(fact);
    }

    let ask = RunWindow {
        from: Moment(0),
        to: Moment(200),
        after: None,
    };
    let read_err = core
        .run_evidence(&ask)
        .expect_err("closed default must refuse run_evidence");
    assert_eq!(read_err.word, words::NO_RECEIPT_READ);

    let anchor = RowKey::by_id(n("health.card"), id("card.1"));
    let refs = [EvidenceRef::new(id("source.1"))];
    let bind_err = core
        .bind_run_source(&anchor, &refs)
        .expect_err("closed default must refuse bind_run_source");
    assert_eq!(bind_err.word, words::NO_RECEIPT_READ);

    assert_eq!(
        core.run_of_act(),
        None,
        "run_of_act stays separate and None by default"
    );
    let models_err = core
        .models_of_persons_acts(id("person.1"), None)
        .expect_err("personal model consent read stays closed");
    assert_eq!(models_err.word, words::NO_RECEIPT_READ);
    assert_ne!(
        powers::READ_RUN_EVIDENCE,
        READ_MODELS_OF_ACTS,
        "gate.read_run_evidence and personal model consent stay distinct powers",
    );
}
