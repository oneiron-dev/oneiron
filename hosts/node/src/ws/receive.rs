//! MessagePack to envelopes: one flat map, each field once, nothing before, after or beside it.

use super::{Frame, Wire, invalid};
use rmpv::ValueRef;
use std::io;

/// The envelope's fields, in the order of the slots `unpack` fills.
const FIELDS: [&str; 5] = ["type", "id", "seq", "last", "payload"];

/// The payload codecs this end reads: none, plain envelopes only.
pub(super) fn decoders() -> &'static [&'static str] {
    &[]
}

impl<S> Wire<S> {
    /// Reads one envelope of at most the connection's decoded limit. `InvalidData`: anything but
    /// one map of the envelope's fields, a field twice or of another type, bytes after the map.
    pub(super) fn decode(&self, bytes: &[u8]) -> io::Result<Frame> {
        if bytes.len() > self.limits.decoded {
            return Err(invalid("app envelope over the decoded limit"));
        }
        let mut rest = bytes;
        // A flat map: rmpv counts the map, its entries and the steps down to a string's bytes.
        let value = rmpv::decode::read_value_ref_with_max_depth(&mut rest, 5)
            .map_err(|_| invalid("invalid MessagePack app envelope"))?;
        match value {
            ValueRef::Map(entries) if rest.is_empty() => unpack(entries),
            ValueRef::Map(_) => Err(invalid("bytes after the app envelope")),
            _ => Err(invalid("an app envelope is a map")),
        }
    }
}

fn unpack(entries: Vec<(ValueRef<'_>, ValueRef<'_>)>) -> io::Result<Frame> {
    let mut slots: [Option<ValueRef<'_>>; 5] = Default::default();
    for (name, value) in entries {
        if slots[slot(&name)?].replace(value).is_some() {
            return Err(invalid("app envelope field given twice"));
        }
    }
    let [kind, id, seq, last, payload] = slots;
    Ok(Frame {
        kind: text(kind)?,
        id: number(id)?,
        seq: number(seq)?,
        last: flag(last)?,
        payload: binary(payload)?,
    })
}

fn slot(name: &ValueRef<'_>) -> io::Result<usize> {
    let ValueRef::String(name) = name else {
        return Err(invalid("app envelope field name not text"));
    };
    let known = FIELDS.iter().position(|field| name.as_str() == Some(field));
    known.ok_or_else(|| invalid("unknown app envelope field"))
}

fn text(value: Option<ValueRef<'_>>) -> io::Result<String> {
    match value {
        Some(ValueRef::String(text)) => text
            .into_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid("app envelope type not UTF-8")),
        _ => Err(invalid("app envelope type missing or not text")),
    }
}

fn number(value: Option<ValueRef<'_>>) -> io::Result<u64> {
    let number = value.as_ref().and_then(ValueRef::as_u64);
    number.ok_or_else(|| invalid("app envelope id or seq missing or not an unsigned integer"))
}

fn flag(value: Option<ValueRef<'_>>) -> io::Result<Option<bool>> {
    match value {
        None => Ok(None),
        Some(ValueRef::Boolean(last)) => Ok(Some(last)),
        Some(_) => Err(invalid("app envelope last not a boolean")),
    }
}

fn binary(value: Option<ValueRef<'_>>) -> io::Result<Vec<u8>> {
    match value {
        Some(ValueRef::Binary(bytes)) => Ok(bytes.to_vec()),
        _ => Err(invalid("app envelope payload missing or not binary")),
    }
}
