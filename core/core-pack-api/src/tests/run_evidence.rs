//! Contract tests for the typed run-evidence boundary (`crate::run_evidence` and the three
//! `CoreCalls` methods `note_run_fact`, `run_evidence`, `bind_run_source`): closed defaults,
//! recording stand-in as data, `postcard` canonical round-trip, and strict non-human-readable
//! serde typing (only core `Id`, `Moment`, `Place`, `Name`, `u64`, and closed enums).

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
