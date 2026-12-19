//! Contract tests for the typed run-evidence boundary (`crate::run_evidence` and the three
//! `CoreCalls` methods `note_run_fact`, `run_evidence`, `bind_run_source`): closed defaults,
//! recording stand-in as data, `postcard` canonical round-trip, and strict non-human-readable
//! serde typing (only core `Id`, `Moment`, `Place`, `Name`, `u64`, and closed enums).

use super::{NoMemory, id, n, world};
use crate::decls::grant::powers;
use crate::run_evidence::{
    AttemptRef, CallFact, EvidenceRef, FinishFact, PlanFact, ProducerFact, RunFact, RunItem,
    RunPage, RunTransitionFact, RunWindow, StartFact, TaskFact, TaskStartFact, WideningDeniedFact,
};
use crate::{
    BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall, READ_MODELS_OF_ACTS, words,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, BlobHash, ByteRange, RowKey, View};
use serde::de::{
    self, Deserialize, DeserializeSeed, EnumAccess, SeqAccess, VariantAccess, Visitor,
};
use std::cell::{Cell, RefCell};
use std::fmt;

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

/// Recording stand-in for testing the typed run-evidence contract as data through `&dyn CoreCalls`.
struct RecordingCore {
    noted: RefCell<Vec<ProducerFact>>,
    asked: RefCell<Vec<RunWindow>>,
    bound: RefCell<Vec<(RowKey, Vec<EvidenceRef>)>>,
    page: RunPage,
    bind_batch: Batch,
}

impl RecordingCore {
    fn new(page: RunPage, bind_batch: Batch) -> Self {
        Self {
            noted: RefCell::new(Vec::new()),
            asked: RefCell::new(Vec::new()),
            bound: RefCell::new(Vec::new()),
            page,
            bind_batch,
        }
    }
}

impl CoreCalls for RecordingCore {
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
    fn note_run_fact(&self, fact: ProducerFact) {
        self.noted.borrow_mut().push(fact);
    }
    fn run_evidence(&self, ask: &RunWindow) -> Result<RunPage, Refusal> {
        self.asked.borrow_mut().push(*ask);
        Ok(self.page.clone())
    }
    fn bind_run_source(&self, anchor: &RowKey, refs: &[EvidenceRef]) -> Result<Batch, Refusal> {
        self.bound
            .borrow_mut()
            .push((anchor.clone(), refs.to_vec()));
        Ok(self.bind_batch.clone())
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

fn sample_page() -> RunPage {
    let project_place = Place {
        project: Axis::One(id("project.1")),
        ..world()
    };
    let item_one = RunItem {
        receipt: id("receipt.1"),
        at: Moment(100),
        agent: id("agent.1"),
        place: project_place,
        task: Some(id("task.1")),
        attempt: Some(AttemptRef {
            attempt: id("try.1"),
            work: Some(id("work.1")),
            generation: 1,
        }),
        facts: vec![
            RunFact::Call(CallFact {
                verb: n("mail.send"),
                request_digest: id("req.1"),
                input_digest: Some(id("in.1")),
                result_digest: id("res.1"),
                outcome: n("call.applied"),
                word: Some(n("mail.sent")),
                failure_digest: None,
                call_kind: n("call.work"),
                spent: Some(15),
            }),
            RunFact::Call(CallFact {
                verb: n("check.run"),
                request_digest: id("req.2"),
                input_digest: None,
                result_digest: id("res.2"),
                outcome: n("call.refused"),
                word: Some(n("check.failed")),
                failure_digest: Some(id("fail.1")),
                call_kind: n("call.work"),
                spent: None,
            }),
            RunFact::RunTransition(RunTransitionFact {
                work_kind: Some(n("loop.work")),
                kind: n("run.parked_in_queue"),
                plan: Some(id("plan.1")),
                team: Some(id("team.1")),
                redundancy: n("plan.exclusive"),
                spend: Some(100),
            }),
            RunFact::RunTransition(RunTransitionFact {
                work_kind: Some(n("loop.work")),
                kind: n("run.done"),
                plan: None,
                team: None,
                redundancy: n("plan.planned"),
                spend: Some(420),
            }),
            RunFact::WideningDenied(WideningDeniedFact {
                power: powers::READ_RUN_EVIDENCE,
                word: n("grant.missing_power"),
            }),
            RunFact::TaskStart(TaskStartFact {
                task: id("task.1"),
                standing_done: Some((id("task.1"), id("result.1"))),
            }),
        ],
        evidence_refs: vec![
            EvidenceRef::new(id("source.1")),
            EvidenceRef::new(id("source.2")),
        ],
        supporting_receipts: vec![id("receipt.0")],
    };
    let item_two = RunItem {
        receipt: id("receipt.2"),
        at: Moment(110),
        agent: id("agent.1"),
        place: world(),
        task: None,
        attempt: Some(AttemptRef {
            attempt: id("attempt.2"),
            work: None,
            generation: 1,
        }),
        facts: vec![
            RunFact::Call(CallFact {
                verb: n("tasks.wait"),
                request_digest: id("req.3"),
                input_digest: None,
                result_digest: id("res.3"),
                outcome: n("call.held"),
                word: None,
                failure_digest: None,
                call_kind: n("call.wait"),
                spent: None,
            }),
            RunFact::TaskStart(TaskStartFact {
                task: id("task.2"),
                standing_done: None,
            }),
        ],
        evidence_refs: vec![EvidenceRef::new(id("source.3"))],
        supporting_receipts: Vec::new(),
    };
    RunPage {
        items: vec![item_one, item_two],
        next: Some((Moment(110), id("receipt.2"))),
    }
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

#[test]
fn recording_stand_in_carries_typed_contract_as_data() {
    let page = sample_page();
    let expected_batch = Batch::new();
    let stand_in = RecordingCore::new(page.clone(), expected_batch.clone());
    let core: &dyn CoreCalls = &stand_in;

    let facts = sample_producer_facts();
    for fact in &facts {
        core.note_run_fact(*fact);
    }

    let ask = RunWindow {
        from: Moment(50),
        to: Moment(150),
        after: Some((Moment(90), id("receipt.0"))),
    };
    let got_page = core
        .run_evidence(&ask)
        .expect("recording stand-in returns page");
    assert_eq!(got_page, page);
    assert_eq!(got_page.items.len(), 2);
    assert_eq!(got_page.next, Some((Moment(110), id("receipt.2"))));

    let anchor = RowKey::by_id(n("health.card"), id("card.1"));
    let refs = &got_page.items[0].evidence_refs;
    let got_batch = core
        .bind_run_source(&anchor, refs)
        .expect("recording stand-in returns batch");
    assert_eq!(got_batch, expected_batch);

    assert_eq!(*stand_in.noted.borrow(), facts);
    assert_eq!(*stand_in.asked.borrow(), vec![ask]);
    assert_eq!(*stand_in.bound.borrow(), vec![(anchor, refs.clone())]);
}

fn assert_postcard_roundtrip<T>(value: &T)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + fmt::Debug,
{
    let bytes = postcard::to_allocvec(value).expect("postcard encode");
    let decoded: T = postcard::from_bytes(&bytes).expect("postcard decode");
    assert_eq!(&decoded, value);
    let reencoded = postcard::to_allocvec(&decoded).expect("postcard re-encode");
    assert_eq!(bytes, reencoded, "round-trip must produce identical bytes");
}

#[test]
fn all_run_evidence_dtos_round_trip_with_postcard() {
    assert_postcard_roundtrip(&RunWindow {
        from: Moment(10),
        to: Moment(20),
        after: None,
    });
    assert_postcard_roundtrip(&RunWindow {
        from: Moment(10),
        to: Moment(20),
        after: Some((Moment(15), id("receipt.1"))),
    });
    assert_postcard_roundtrip(&EvidenceRef::new(id("source.1")));
    for fact in sample_producer_facts() {
        assert_postcard_roundtrip(&fact);
    }
    let page = sample_page();
    for item in &page.items {
        assert_postcard_roundtrip(item);
    }
    assert_postcard_roundtrip(&page);
}

#[derive(Debug)]
struct ProbeError(String);

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProbeError {}

impl de::Error for ProbeError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

#[derive(Clone, Copy)]
enum VariantSelect<'a> {
    IndexExact(u32),
    IndexMod(usize),
    ByName(&'a str),
}

struct ProbeDeserializer<'a> {
    select: VariantSelect<'a>,
    enum_calls: Cell<usize>,
    last_variants: RefCell<Option<Vec<&'static str>>>,
    str_value: &'a str,
    bytes_value: &'a [u8],
    str_reads: Cell<usize>,
    bytes_reads: Cell<usize>,
    some_options: bool,
    seq_len: usize,
}

impl<'a> ProbeDeserializer<'a> {
    fn new(
        select: VariantSelect<'a>,
        str_value: &'a str,
        bytes_value: &'a [u8],
        some_options: bool,
        seq_len: usize,
    ) -> Self {
        Self {
            select,
            enum_calls: Cell::new(0),
            last_variants: RefCell::new(None),
            str_value,
            bytes_value,
            str_reads: Cell::new(0),
            bytes_reads: Cell::new(0),
            some_options,
            seq_len,
        }
    }
}

struct ProbeSeq<'a, 'b> {
    de: &'b ProbeDeserializer<'a>,
    remaining: usize,
}

impl<'de, 'a, 'b> SeqAccess<'de> for ProbeSeq<'a, 'b> {
    type Error = ProbeError;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: DeserializeSeed<'de>,
    {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        seed.deserialize(self.de).map(Some)
    }
}

enum ProbeVariantTag<'a> {
    Index(u32),
    Name(&'a str),
}

struct ProbeEnum<'a, 'b> {
    de: &'b ProbeDeserializer<'a>,
    tag: ProbeVariantTag<'a>,
}

impl<'de, 'a, 'b> EnumAccess<'de> for ProbeEnum<'a, 'b> {
    type Error = ProbeError;
    type Variant = Self;

    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: DeserializeSeed<'de>,
    {
        let value = match self.tag {
            ProbeVariantTag::Index(idx) => {
                seed.deserialize(de::value::U32Deserializer::new(idx))?
            }
            ProbeVariantTag::Name(name) => {
                seed.deserialize(de::value::StrDeserializer::new(name))?
            }
        };
        Ok((value, self))
    }
}

impl<'de, 'a, 'b> VariantAccess<'de> for ProbeEnum<'a, 'b> {
    type Error = ProbeError;

    fn unit_variant(self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Self::Error>
    where
        T: DeserializeSeed<'de>,
    {
        seed.deserialize(self.de)
    }

    fn tuple_variant<V>(self, _: usize, _: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        Err(ProbeError("unexpected tuple_variant".into()))
    }

    fn struct_variant<V>(self, _: &'static [&'static str], _: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        Err(ProbeError("unexpected struct_variant".into()))
    }
}

impl<'de, 'a, 'b> de::Deserializer<'de> for &'b ProbeDeserializer<'a> {
    type Error = ProbeError;

    fn is_human_readable(&self) -> bool {
        false
    }

    fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError(
            "self-describing deserialize_any is forbidden".into(),
        ))
    }

    fn deserialize_bool<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected bool".into()))
    }

    fn deserialize_i8<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected i8".into()))
    }
    fn deserialize_i16<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected i16".into()))
    }
    fn deserialize_i32<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected i32".into()))
    }
    fn deserialize_i64<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected i64".into()))
    }

    fn deserialize_u8<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError(
            "byte list / u8 is forbidden in run evidence DTOs".into(),
        ))
    }
    fn deserialize_u16<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected u16".into()))
    }
    fn deserialize_u32<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected u32".into()))
    }
    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u64(42)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected f32".into()))
    }
    fn deserialize_f64<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected f64".into()))
    }
    fn deserialize_char<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected char".into()))
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.str_reads.set(self.str_reads.get() + 1);
        visitor.visit_str(self.str_value)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.str_reads.set(self.str_reads.get() + 1);
        visitor.visit_string(self.str_value.to_string())
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bytes_reads.set(self.bytes_reads.get() + 1);
        visitor.visit_bytes(self.bytes_value)
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bytes_reads.set(self.bytes_reads.get() + 1);
        visitor.visit_byte_buf(self.bytes_value.to_vec())
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.some_options {
            visitor.visit_some(self)
        } else {
            visitor.visit_none()
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(ProbeSeq {
            de: self,
            remaining: self.seq_len,
        })
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(ProbeSeq {
            de: self,
            remaining: len,
        })
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(ProbeSeq {
            de: self,
            remaining: len,
        })
    }

    fn deserialize_map<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected map in run evidence DTO".into()))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(ProbeSeq {
            de: self,
            remaining: fields.len(),
        })
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.enum_calls.set(self.enum_calls.get() + 1);
        *self.last_variants.borrow_mut() = Some(variants.to_vec());
        let tag = match self.select {
            VariantSelect::IndexExact(idx) => ProbeVariantTag::Index(idx),
            VariantSelect::IndexMod(idx) => ProbeVariantTag::Index((idx % variants.len()) as u32),
            VariantSelect::ByName(name) => ProbeVariantTag::Name(name),
        };
        visitor.visit_enum(ProbeEnum { de: self, tag })
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected identifier".into()))
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(ProbeError("unexpected ignored_any".into()))
    }
}

#[test]
fn non_human_readable_serde_proves_producer_variants_and_rejects_free_text_and_raw_bytes() {
    let valid_id = Id::of(Purpose::new("test.probe"), &[b"probe"]).to_stored();
    let bad_bytes = b"arbitrary raw bytes payload";
    let valid_name = "probe.valid";
    let bad_text = "free text with spaces!";

    // 1. ProducerFact: exact variant names, single deserialize_enum call, zero text reads,
    //    and every variant round-trips via postcard.
    for (variant_idx, variant_name) in ["Task", "Start", "Finish", "Plan"].into_iter().enumerate() {
        for some_options in [false, true] {
            let de_idx = ProbeDeserializer::new(
                VariantSelect::IndexExact(variant_idx as u32),
                bad_text,
                &valid_id,
                some_options,
                1,
            );
            let fact = ProducerFact::deserialize(&de_idx).expect("ProducerFact by exact index");
            assert_eq!(
                de_idx.enum_calls.get(),
                1,
                "ProducerFact has no nested enums"
            );
            assert_eq!(de_idx.str_reads.get(), 0, "ProducerFact reads no free text");
            assert_eq!(
                *de_idx.last_variants.borrow(),
                Some(vec!["Task", "Start", "Finish", "Plan"]),
            );
            assert_postcard_roundtrip(&fact);

            let de_name = ProbeDeserializer::new(
                VariantSelect::ByName(variant_name),
                valid_name,
                &valid_id,
                some_options,
                1,
            );
            let fact_by_name =
                ProducerFact::deserialize(&de_name).expect("ProducerFact by variant name");
            assert_eq!(fact_by_name, fact);

            let bad_bytes_de = ProbeDeserializer::new(
                VariantSelect::IndexExact(variant_idx as u32),
                valid_name,
                bad_bytes,
                some_options,
                1,
            );
            assert!(
                ProducerFact::deserialize(&bad_bytes_de).is_err(),
                "ProducerFact::{variant_name} must reject non-Id bytes",
            );
        }
    }

    // 2. RunFact: single deserialize_enum call, every variant deserializes cleanly, round-trips
    //    via postcard, and rejects arbitrary bytes and free text whenever text is read.
    for variant_idx in 0..4 {
        for some_options in [false, true] {
            let de = ProbeDeserializer::new(
                VariantSelect::IndexExact(variant_idx as u32),
                valid_name,
                &valid_id,
                some_options,
                1,
            );
            let fact = RunFact::deserialize(&de).expect("valid RunFact deserializes");
            assert_eq!(de.enum_calls.get(), 1, "RunFact has no nested enums");
            assert_postcard_roundtrip(&fact);

            let bad_text_de = ProbeDeserializer::new(
                VariantSelect::IndexExact(variant_idx as u32),
                bad_text,
                &valid_id,
                some_options,
                1,
            );
            let res = RunFact::deserialize(&bad_text_de);
            if bad_text_de.str_reads.get() > 0 {
                assert!(
                    res.is_err(),
                    "RunFact variant {variant_idx} must reject free text",
                );
            }

            let bad_bytes_de = ProbeDeserializer::new(
                VariantSelect::IndexExact(variant_idx as u32),
                valid_name,
                bad_bytes,
                some_options,
                1,
            );
            let res = RunFact::deserialize(&bad_bytes_de);
            if bad_bytes_de.bytes_reads.get() > 0 {
                assert!(
                    res.is_err(),
                    "RunFact variant {variant_idx} must reject non-Id bytes",
                );
            }
        }
    }

    // 3. EvidenceRef, RunItem, RunPage: deserialize via non-human-readable deserializer under
    //    both empty and populated collections/options, round-trip with postcard, and reject free
    //    text and raw bytes.
    let ref_de = ProbeDeserializer::new(VariantSelect::IndexMod(0), valid_name, &valid_id, true, 1);
    let ev_ref = EvidenceRef::deserialize(&ref_de).expect("valid EvidenceRef deserializes");
    assert_postcard_roundtrip(&ev_ref);
    assert!(
        EvidenceRef::deserialize(&ProbeDeserializer::new(
            VariantSelect::IndexMod(0),
            valid_name,
            bad_bytes,
            true,
            1,
        ))
        .is_err(),
        "EvidenceRef must reject arbitrary bytes",
    );

    for variant_idx in 0..4 {
        for (some_options, seq_len) in [(false, 0), (false, 1), (true, 1)] {
            let item_de = ProbeDeserializer::new(
                VariantSelect::IndexMod(variant_idx),
                valid_name,
                &valid_id,
                some_options,
                seq_len,
            );
            let item = RunItem::deserialize(&item_de).expect("valid RunItem deserializes");
            assert_postcard_roundtrip(&item);

            let page_de = ProbeDeserializer::new(
                VariantSelect::IndexMod(variant_idx),
                valid_name,
                &valid_id,
                some_options,
                seq_len,
            );
            let page = RunPage::deserialize(&page_de).expect("valid RunPage deserializes");
            assert_postcard_roundtrip(&page);

            let bad_bytes_de = ProbeDeserializer::new(
                VariantSelect::IndexMod(variant_idx),
                valid_name,
                bad_bytes,
                some_options,
                seq_len,
            );
            assert!(
                RunItem::deserialize(&bad_bytes_de).is_err(),
                "RunItem must reject arbitrary bytes",
            );

            let bad_text_de = ProbeDeserializer::new(
                VariantSelect::IndexMod(variant_idx),
                bad_text,
                &valid_id,
                some_options,
                seq_len,
            );
            let res = RunItem::deserialize(&bad_text_de);
            if bad_text_de.str_reads.get() > 0 {
                assert!(res.is_err(), "RunItem must reject free text");
            }
        }
    }
}
