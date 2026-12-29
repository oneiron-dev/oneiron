//! Pending calls belong to this connection. Only a whole answer leaves the inbox.

use super::{Frame, invalid};
use crate::answers::RawAnswer;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::collections::BTreeMap;
use std::io;

#[derive(Default)]
struct Pending {
    next: u64,
    bytes: Vec<u8>,
    batch: bool,
}

#[derive(Default)]
pub struct Inbox {
    pending: BTreeMap<u64, Pending>,
    limit: Option<usize>,
    unmarked_is_final: bool,
}

impl Inbox {
    pub(super) fn with_limit(limit: Option<usize>) -> Self {
        Self {
            limit,
            // Only the blocking Wire accepts a whole, unmarked reply at sequence zero.
            unmarked_is_final: true,
            ..Self::default()
        }
    }

    pub fn begin(&mut self, id: u64) -> io::Result<()> {
        self.begin_kind(id, false)
    }

    pub fn begin_batch(&mut self, id: u64) -> io::Result<()> {
        self.begin_kind(id, true)
    }

    fn begin_kind(&mut self, id: u64, batch: bool) -> io::Result<()> {
        if self.pending.contains_key(&id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "RPC already pending",
            ));
        }
        self.pending.insert(
            id,
            Pending {
                next: 0,
                bytes: Vec::new(),
                batch,
            },
        );
        Ok(())
    }

    pub(crate) fn cancel(&mut self, id: u64) {
        self.pending.remove(&id);
    }

    pub fn accept(&mut self, frame: Frame) -> io::Result<Option<(u64, Vec<u8>)>> {
        self.accept_kind(frame, "rpc.response", false)
    }

    pub fn accept_batch(&mut self, frame: Frame) -> io::Result<Option<(u64, Vec<u8>)>> {
        self.accept_kind(frame, "rpc.batch.response", true)
    }

    fn accept_kind(
        &mut self,
        frame: Frame,
        expected_kind: &str,
        expect_batch: bool,
    ) -> io::Result<Option<(u64, Vec<u8>)>> {
        if frame.kind != expected_kind {
            return Ok(None);
        }
        let id = frame.id;
        let pending = self
            .pending
            .get_mut(&id)
            .ok_or_else(|| invalid("unexpected RPC answer"))?;
        if pending.batch != expect_batch {
            return Err(invalid("mismatched RPC answer kind"));
        }
        // Only the first part of an answer may leave `last` out.
        if frame.seq != pending.next || (frame.last.is_none() && frame.seq != 0) {
            return Err(invalid("out of sequence RPC answer"));
        }
        // A succession of short parts must not bypass the connection's decoded limit.
        if self
            .limit
            .is_some_and(|limit| frame.payload.len() > limit - pending.bytes.len())
        {
            return Err(invalid("answer exceeds the decoded limit"));
        }
        if frame.seq == 0 {
            pending.bytes = frame.payload;
        } else {
            pending.bytes.extend(frame.payload);
        }
        if !frame.last.unwrap_or(self.unmarked_is_final) {
            pending.next += 1;
            return Ok(None);
        }
        Ok(self.pending.remove(&id).map(|answer| (id, answer.bytes)))
    }

    /// Cancel every unfinished call. Return only their ids, never any prefix of an answer.
    pub fn closed(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.pending).into_keys().collect()
    }
}

// The envelope id routes the answer. Its payload is the Unix door's single-call
// JSON-RPC reply; keep the original bytes (including receipts and refusal data).
#[derive(Deserialize)]
struct Reply {
    jsonrpc: String,
    id: u64,
    #[serde(default, deserialize_with = "body")]
    result: Option<CallResult>,
    #[serde(default, deserialize_with = "body")]
    error: Option<Refused>,
}

#[derive(Deserialize)]
struct CallResult {
    answer: String,
    receipt: Value,
    held: Option<Value>,
    output_raw: Option<String>,
}

#[derive(Deserialize)]
struct Refused {
    #[serde(rename = "code")]
    _code: i64,
    message: String,
}

// Neither explicit null nor a positional array is a reply object.
fn body<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<Option<T>, D::Error> {
    let raw = <&RawValue>::deserialize(d)?;
    if !raw.get().starts_with('{') {
        return Err(serde::de::Error::custom("expected a reply object"));
    }
    serde_json::from_str(raw.get())
        .map(Some)
        .map_err(serde::de::Error::custom)
}

fn reply(line: &[u8]) -> io::Result<Reply> {
    if !line.trim_ascii_start().starts_with(b"{") {
        return Err(invalid("expected a call reply object"));
    }
    let reply: Reply = serde_json::from_slice(line).map_err(|_| invalid("invalid call reply"))?;
    if reply.jsonrpc != "2.0" || reply.id != 1 {
        return Err(invalid("invalid call reply"));
    }
    Ok(reply)
}

// Only a door refusal is special to call. Other payloads need not be JSON at all.
pub(super) fn answer(bytes: Vec<u8>) -> io::Result<Vec<u8>> {
    if let Ok(Reply {
        result: None,
        error: Some(error),
        ..
    }) = reply(&bytes)
    {
        return Err(io::Error::other(error.message));
    }
    Ok(bytes)
}

pub(super) fn reached(line: Vec<u8>) -> io::Result<RawAnswer> {
    let reply = reply(&line)?;
    let output = match (reply.result, reply.error) {
        (None, Some(_)) => None,
        (Some(result), None) if !result.receipt.is_null() => result.output()?,
        _ => return Err(invalid("expected a result or refusal")),
    };
    Ok(RawAnswer::Reached { line, output })
}

impl CallResult {
    fn output(self) -> io::Result<Option<Vec<u8>>> {
        match self.answer.as_str() {
            "done" => self
                .output_raw
                .as_deref()
                .and_then(core_base::hex::decode_vec_any_case)
                .map(Some)
                .ok_or_else(|| invalid("missing or invalid output_raw")),
            "held" if self.held.is_some() => Ok(None),
            _ => Err(invalid("invalid call result")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A held call must carry the door's held payload, or it is no held call.
    #[test]
    fn a_held_answer_with_no_held_payload_is_invalid() {
        let bare = br#"{"jsonrpc":"2.0","id":1,"result":{"answer":"held","receipt":{}}}"#.to_vec();
        assert!(reached(bare).is_err(), "a bare held answer is invalid");
        let null_held =
            br#"{"jsonrpc":"2.0","id":1,"result":{"answer":"held","receipt":{},"held":null}}"#
                .to_vec();
        assert!(
            reached(null_held).is_err(),
            "a held answer with a null held payload is invalid"
        );
        let held =
            br#"{"jsonrpc":"2.0","id":1,"result":{"answer":"held","receipt":{},"held":"later"}}"#
                .to_vec();
        assert!(
            matches!(reached(held), Ok(RawAnswer::Reached { output: None, .. })),
            "a held answer carrying its held payload is reached"
        );
    }
}
