//! The hello advertises decoders, not permission to use a codec in either direction.
//! For now the only wire representation is the bare MessagePack envelope.

use super::{Frame, invalid};
use rmpv::ValueRef;
use std::collections::BTreeMap;
use std::io;

pub fn decoders() -> Vec<String> {
    Vec::new()
}

pub fn decode(bytes: &[u8], _negotiated: &[String], limit: usize) -> io::Result<Frame> {
    if bytes.len() > limit {
        return Err(invalid("frame exceeds the decoded limit"));
    }
    // No wrapper can be agreed yet, even if our peer advertises a decoder.
    Frame::decode(bytes)
}

fn pack(value: ValueRef<'_>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    rmpv::encode::write_value_ref(&mut bytes, &value).map_err(io::Error::other)?;
    Ok(bytes)
}

fn unpack(mut bytes: &[u8]) -> io::Result<ValueRef<'_>> {
    // Both a frame and the decoder list are flat. rmpv counts the container,
    // its contents and the steps down to the bytes of a string.
    let value = rmpv::decode::read_value_ref_with_max_depth(&mut bytes, 5)
        .map_err(|_| invalid("invalid MessagePack"))?;
    if !bytes.is_empty() {
        return Err(invalid("trailing MessagePack data"));
    }
    Ok(value)
}

fn text(value: ValueRef<'_>) -> io::Result<&str> {
    if let ValueRef::String(s) = value {
        return s.into_str().ok_or_else(|| invalid("invalid UTF-8"));
    }
    Err(invalid("expected a string"))
}

impl Frame {
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut fields = vec![
            ("type".into(), self.kind.as_str().into()),
            ("id".into(), self.id.into()),
            ("seq".into(), self.seq.into()),
            ("payload".into(), ValueRef::Binary(&self.payload)),
        ];
        if let Some(last) = self.last {
            fields.push(("last".into(), ValueRef::Boolean(last)));
        }
        pack(ValueRef::Map(fields))
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let ValueRef::Map(entries) = unpack(bytes)? else {
            return Err(invalid("expected a frame map"));
        };
        if !matches!(entries.len(), 4 | 5) {
            return Err(invalid("wrong number of frame fields"));
        }
        let mut fields = BTreeMap::new();
        for (key, value) in entries {
            if fields.insert(text(key)?, value).is_some() {
                return Err(invalid("duplicate frame field"));
            }
        }
        let mut take = |name: &str| {
            fields
                .remove(name)
                .ok_or_else(|| invalid("missing frame field"))
        };
        let kind = text(take("type")?)?.to_owned();
        let id = take("id")?.as_u64().ok_or_else(|| invalid("invalid id"))?;
        let seq = take("seq")?
            .as_u64()
            .ok_or_else(|| invalid("invalid seq"))?;
        let ValueRef::Binary(payload) = take("payload")? else {
            return Err(invalid("expected binary payload"));
        };
        let last = fields
            .remove("last")
            .map(bool::try_from)
            .transpose()
            .map_err(|_| invalid("invalid last"))?;
        if !fields.is_empty() {
            return Err(invalid("unknown frame field"));
        }
        Ok(Self {
            kind,
            id,
            seq,
            last,
            payload: payload.to_vec(),
        })
    }
}

pub(super) fn hello() -> io::Result<Frame> {
    let names = decoders();
    let list = names.iter().map(|s| s.as_str().into()).collect();
    Ok(Frame::whole("hello", 0, pack(ValueRef::Array(list))?))
}

pub(super) fn peer_hello(frame: Frame) -> io::Result<Vec<String>> {
    if frame.kind != "hello" || frame.id != 0 || frame.seq != 0 || frame.last.is_some() {
        return Err(invalid("expected a peer hello"));
    }
    let ValueRef::Array(list) = unpack(&frame.payload)? else {
        return Err(invalid("expected a decoder list"));
    };
    list.into_iter()
        .map(|name| text(name).map(str::to_owned))
        .collect()
}
