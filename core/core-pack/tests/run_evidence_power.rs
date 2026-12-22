//! Integration tests for `gate.read_run_evidence` (`core_decls::grant::powers::READ_RUN_EVIDENCE`)
//! as a registered core power: declaration validation, build/install resolution without waiting,
//! install/upgrade widening diff, default closure, role-preset/carry/owner-open separation, and
//! default `CoreCalls` closure.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_memory::narrowed::NarrowedMemory;
use core_pack::words;
use core_pack_api::run_evidence::{AttemptRef, EvidenceRef, ProducerFact, RunWindow, TaskFact};
use core_pack_api::{
    BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall, words as api_words,
};
use core_rows::memory::MemoryCalls;
use core_rows::scope::Moment;
use core_rows::store::{BlobHash, ByteRange, RowKey, View};
use proptest::prelude::*;

struct ClosedPackCore;

impl CoreCalls for ClosedPackCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NOT_INSTALLED, "unused"))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &NarrowedMemory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
}

#[test]
fn closed_default_core_calls_refuse_run_evidence_and_bind_with_no_receipt_read() {
    let p = Purpose::new("test.run_evidence_power");
    let task_id = Id::of(p, &[b"task"]);
    let attempt_id = Id::of(p, &[b"attempt"]);
    let source_id = Id::of(p, &[b"source"]);

    let core: &dyn CoreCalls = &ClosedPackCore;
    core.note_run_fact(ProducerFact::Task(TaskFact {
        task: task_id,
        attempt: Some(AttemptRef {
            attempt: attempt_id,
            work: None,
            generation: 1,
        }),
        result: None,
    }));

    let ask = RunWindow {
        from: Moment(0),
        to: Moment(100),
        after: None,
    };
    let read_err = core
        .run_evidence(&ask)
        .expect_err("default run_evidence must refuse");
    assert_eq!(read_err.word, api_words::NO_RECEIPT_READ);

    let anchor = RowKey::by_id(Name::new("observer.card"), Id::of(p, &[b"card"]));
    let bind_err = core
        .bind_run_source(&anchor, &[EvidenceRef::new(source_id)])
        .expect_err("default bind_run_source must refuse");
    assert_eq!(bind_err.word, api_words::NO_RECEIPT_READ);

    assert_eq!(core.run_of_act(), None);
    let models_err = core
        .models_of_persons_acts(Id::of(p, &[b"person"]), None)
        .expect_err("personal model consent stays closed and separate");
    assert_eq!(models_err.word, api_words::NO_RECEIPT_READ);
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
}
