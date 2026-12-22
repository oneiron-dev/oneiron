//! The place_bound input at the door and at the Gate. A Redemption starts with
//! a length-prefixed Engine Id, never with the four literal bytes `wake`.
use crate::forms::{self, JobTicket, Redemption};
use core_pack_api::FormWalker;
use core_pack_api::base::{fingerprint::Id, hex, register::Name};
use serde::de::{self, DeserializeOwned, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

pub(crate) const INTAKE: Name = Name::new("gpu.wake_intake");
pub const RESIDENT: Name = Name::new("gpu.resident");
const TAG: [u8; 4] = *b"wake";

/// Comparisons only. In particular, no part of a launch spec comes from here.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wake {
    #[serde(deserialize_with = "engine_id")]
    pub room: Id,
    #[serde(deserialize_with = "engine_id")]
    pub lead: Id,
    #[serde(deserialize_with = "engine_id")]
    pub revision: Id,
    pub control: String,
    pub prior: u64,
    pub token: String,
    pub entry: String,
    #[serde(deserialize_with = "engine_id")]
    pub workload: Id,
}

fn engine_id<'de, D: Deserializer<'de>>(d: D) -> Result<Id, D::Error> {
    if !d.is_human_readable() {
        return Id::deserialize(d);
    }
    let text = String::deserialize(d)?;
    hex::decode::<33>(&text)
        .and_then(|raw| Id::from_stored(&raw))
        .filter(|id| id.to_hex() == text)
        .ok_or_else(|| de::Error::custom("expected Engine hex"))
}

pub(crate) enum BoundInput {
    Ticket(Box<Redemption>),
    Wake(Wake),
}

impl BoundInput {
    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        if let Some(rest) = bytes.strip_prefix(&TAG) {
            return exact(rest).map(Self::Wake);
        }
        exact(bytes).map(Self::Ticket)
    }
}

fn exact<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (value, []) = postcard::take_from_bytes(bytes).ok()? else {
        return None;
    };
    Some(value)
}

impl Serialize for BoundInput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Ticket(ticket) => ticket.serialize(s),
            Self::Wake(wake) if s.is_human_readable() => {
                #[derive(Serialize)]
                struct Wrapped<'a> {
                    wake: &'a Wake,
                }
                Wrapped { wake }.serialize(s)
            }
            Self::Wake(wake) => (TAG, wake).serialize(s),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum JsonInput {
    Wake {
        wake: Wake,
    },
    Ticket {
        ticket: Id,
        request: Id,
        expected: Option<Box<JobTicket>>,
    },
}

// This is a whole inner frame, not a field of another postcard object. Read
// octets (no length prefix) to EOF, then use the same exact decoder as Gate.
struct Frame;
impl<'de> Visitor<'de> for Frame {
    type Value = BoundInput;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a redemption or a tagged wake")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
        let mut bytes = Vec::new();
        while let Ok(Some(byte)) = input.next_element::<u8>() {
            bytes.push(byte);
        }
        BoundInput::decode(&bytes).ok_or_else(|| de::Error::custom("invalid place_bound frame"))
    }
}

impl<'de> Deserialize<'de> for BoundInput {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if !d.is_human_readable() {
            return d.deserialize_tuple(usize::MAX, Frame);
        }
        match JsonInput::deserialize(d)? {
            JsonInput::Wake { wake } => Ok(Self::Wake(wake)),
            JsonInput::Ticket {
                ticket,
                request,
                expected,
            } => Ok(Self::Ticket(Box::new(Redemption {
                ticket,
                request,
                expected: expected.map(|value| *value),
            }))),
        }
    }
}

/// Replace just the input codecs. The public Redemption and JobTicket types and the form names stay put.
pub(super) fn walk(w: &mut impl FormWalker) {
    struct Bound<'a, W>(&'a mut W);
    impl<W: FormWalker> FormWalker for Bound<'_, W> {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            if name == forms::names::REDEMPTION {
                self.0.form::<BoundInput>(name);
            } else if name == forms::names::JOB_TICKET {
                self.0.form::<super::window::Authorisation>(name);
            } else {
                self.0.form::<T>(name);
            }
        }
        fn bytes(&mut self, name: Name) {
            self.0.bytes(name);
        }
    }
    forms::walk(&mut Bound(w));
}
