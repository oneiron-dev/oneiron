//! Client-side WebSocket subscriptions (`sub.open`, `sub.data`, `sub.close`) and holder-configured
//! path silence detection (`Beat`).
//!
//! Subscription IDs live in their own [`Inbox`], completely separate from [`super::rpc::Inbox`],
//! so an active subscription and an in-flight RPC call may share the same numeric `id` without
//! colliding.

use super::{Frame, invalid};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::time::Duration;

/// Reassembly bound independent of one answer's decoded limit. Also accepts batches from
/// older hosts that combined more than the current 1 MiB outbound budget.
const MAX_SUB_BATCH_BYTES: usize = 4 << 20;

/// Leave space for the MessagePack envelope of an unchunked batch.
pub(super) const MAX_SUB_BATCH_FRAME: usize = MAX_SUB_BATCH_BYTES + 128;

/// Holder-configured silence detection parameters for a WebSocket [`super::Wire`].
///
/// The silence threshold is always supplied by the holder at opening (never hardcoded). While
/// waiting on the wire, the client sends application `ping` envelopes every [`Beat::every`] and
/// notifies its holder with [`Event::Silent`] if no frame arrives for [`Beat::silent_after`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beat {
    pub silent_after: Duration,
    pub every: Duration,
}

impl Beat {
    /// Creates a `Beat` config with the holder's `silent_after` threshold and a proportional probe
    /// interval (`silent_after / 3`, at least 1 ms and strictly less than `silent_after` when
    /// possible).
    pub fn new(silent_after: Duration) -> io::Result<Self> {
        if silent_after.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "silence threshold must be non-zero",
            ));
        }
        let every = (silent_after / 3)
            .max(Duration::from_millis(1))
            .min(silent_after / 2)
            .max(Duration::from_nanos(1));
        Ok(Self {
            silent_after,
            every,
        })
    }

    /// Creates a `Beat` config with explicit `silent_after` threshold and `every` probe interval.
    pub fn with_interval(silent_after: Duration, every: Duration) -> io::Result<Self> {
        if silent_after.is_zero() || every.is_zero() || every >= silent_after {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "beat interval must be non-zero and strictly less than silence threshold",
            ));
        }
        Ok(Self {
            silent_after,
            every,
        })
    }
}

/// One complete `sub.data` answer delivered on a subscription.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub id: u64,
    pub commit: u64,
    pub line: Vec<u8>,
}

impl Update {
    /// Validates and constructs an `Update` from a complete reassembled `sub.data` payload.
    pub fn parse(id: u64, line: Vec<u8>) -> io::Result<Self> {
        let reply = parse_sub_reply(&line)?;
        Ok(Self {
            id,
            commit: reply.commit,
            line,
        })
    }

    /// Parses the raw JSON-RPC reply payload (including top-level `"commit"`).
    pub fn json(&self) -> io::Result<Value> {
        serde_json::from_slice(&self.line).map_err(|_| invalid("invalid subscription reply JSON"))
    }
}

/// One event yielded by [`super::Wire::next`] / [`super::Wire::next_timeout`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// One complete `rpc.response` payload for an in-flight RPC call.
    Rpc { id: u64, line: Vec<u8> },
    /// One complete `sub.data` answer for an active subscription.
    Sub(Update),
    /// The path answered no `ping` or other frame for the holder's configured `silent_after`.
    Silent,
}

#[derive(Default)]
struct PendingSub {
    next: u64,
    bytes: Vec<u8>,
}

struct PendingBatch {
    id: u64,
    next: u64,
    bytes: Vec<u8>,
}

/// Demultiplexer and chunk reassembler for `sub.data` and coalesced `sub.batch` frames, kept
/// strictly separate from [`super::rpc::Inbox`].
#[derive(Default)]
pub struct Inbox {
    active: BTreeMap<u64, PendingSub>,
    /// Subscription IDs closed by the client whose in-flight `sub.data` chunks from before the
    /// server processed `sub.close` may still arrive and must be ignored without closing the wire.
    draining: BTreeSet<u64>,
    pending_batch: Option<PendingBatch>,
    limit: Option<usize>,
}

impl Inbox {
    pub(super) fn with_limit(limit: Option<usize>) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }

    /// Registers subscription `id` as active. Rejects duplicate open subscription IDs.
    pub fn open(&mut self, id: u64) -> io::Result<()> {
        if self.active.contains_key(&id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "subscription already open",
            ));
        }
        self.draining.remove(&id);
        self.active.insert(id, PendingSub::default());
        Ok(())
    }

    /// Removes a tentatively registered subscription ID when a local batch send fails before
    /// reaching the server (without adding it to `draining`).
    pub(crate) fn rollback_open(&mut self, id: u64) {
        self.active.remove(&id);
    }

    /// Unregisters subscription `id`. Returns true if it was active.
    pub fn close(&mut self, id: u64) -> bool {
        let removed = self.active.remove(&id).is_some();
        if removed {
            self.draining.insert(id);
        }
        removed
    }

    pub fn is_open(&self, id: u64) -> bool {
        self.active.contains_key(&id)
    }

    /// Accepts one decoded envelope. Non-`sub.data` frames return `Ok(None)`. Complete `sub.data`
    /// answers reset `seq` to `0` while keeping the subscription open for subsequent pushes.
    pub fn accept(&mut self, frame: Frame) -> io::Result<Option<Update>> {
        if frame.kind != "sub.data" {
            return Ok(None);
        }
        let id = frame.id;
        let Some(pending) = self.active.get_mut(&id) else {
            if self.draining.contains(&id) {
                return Ok(None);
            }
            return Err(invalid("unexpected subscription data"));
        };
        if frame.seq != pending.next || frame.last.is_none() {
            return Err(invalid("out of sequence subscription data"));
        }
        if self
            .limit
            .is_some_and(|limit| frame.payload.len() > limit - pending.bytes.len())
        {
            return Err(invalid("subscription answer exceeds the decoded limit"));
        }
        if frame.seq == 0 {
            pending.bytes = frame.payload;
        } else {
            pending.bytes.extend(frame.payload);
        }
        if frame.last == Some(false) {
            pending.next += 1;
            return Ok(None);
        }
        let bytes = std::mem::take(&mut pending.bytes);
        pending.next = 0;
        Update::parse(id, bytes).map(Some)
    }

    pub(super) fn expects_updates(&self) -> bool {
        !self.active.is_empty() || !self.draining.is_empty()
    }

    /// Reassemble a bounded `sub.batch` and enforce the holder's decoded limit separately
    /// for each subscription answer, just as for `sub.data`.
    pub fn accept_batch(&mut self, frame: Frame) -> io::Result<Vec<Update>> {
        if frame.kind != "sub.batch" {
            return Ok(Vec::new());
        }
        if frame.last.is_none() {
            return Err(invalid("out of sequence subscription batch"));
        }
        let payload = if frame.seq == 0 {
            if self.pending_batch.is_some() {
                return Err(invalid("overlapping subscription batch"));
            }
            if frame.payload.len() > MAX_SUB_BATCH_BYTES {
                return Err(invalid("subscription batch exceeds maximum byte limit"));
            }
            if frame.last == Some(false) {
                self.pending_batch = Some(PendingBatch {
                    id: frame.id,
                    next: 1,
                    bytes: frame.payload,
                });
                return Ok(Vec::new());
            }
            frame.payload
        } else {
            let pending = self
                .pending_batch
                .as_mut()
                .ok_or_else(|| invalid("out of sequence subscription batch"))?;
            if pending.id != frame.id || pending.next != frame.seq {
                return Err(invalid("out of sequence subscription batch"));
            }
            if frame.payload.len() > MAX_SUB_BATCH_BYTES - pending.bytes.len() {
                return Err(invalid("subscription batch exceeds maximum byte limit"));
            }
            pending.bytes.extend(frame.payload);
            if frame.last == Some(false) {
                pending.next += 1;
                return Ok(Vec::new());
            }
            self.pending_batch
                .take()
                .expect("active pending batch")
                .bytes
        };
        self.parse_batch_updates(&payload)
    }

    fn parse_batch_updates(&self, payload: &[u8]) -> io::Result<Vec<Update>> {
        if !payload.trim_ascii_start().starts_with(b"{") {
            return Err(invalid("expected a subscription batch object"));
        }
        let wire: SubBatchWire<'_> = serde_json::from_slice(payload)
            .map_err(|_| invalid("invalid subscription batch payload"))?;
        if wire.jsonrpc != "2.0" {
            return Err(invalid("invalid subscription batch header"));
        }
        let mut updates = Vec::with_capacity(wire.items.len());
        for item in wire.items {
            if self.active.contains_key(&item.id) {
                let data = item.data.get().as_bytes();
                if self.limit.is_some_and(|limit| data.len() + 1 > limit) {
                    return Err(invalid("subscription answer exceeds the decoded limit"));
                }
                let mut line = Vec::with_capacity(data.len() + 1);
                line.extend_from_slice(data);
                line.push(b'\n');
                updates.push(Update::parse(item.id, line)?);
            } else if !self.draining.contains(&item.id) {
                return Err(invalid("unexpected subscription data"));
            }
        }
        Ok(updates)
    }

    /// Cancels all active subscriptions and returns their IDs.
    pub fn closed(&mut self) -> Vec<u64> {
        self.draining.clear();
        self.pending_batch = None;
        std::mem::take(&mut self.active).into_keys().collect()
    }
}

#[derive(Deserialize)]
struct SubBatchWire<'a> {
    jsonrpc: String,
    #[serde(borrow)]
    items: Vec<SubBatchItemWire<'a>>,
}

#[derive(Deserialize)]
struct SubBatchItemWire<'a> {
    id: u64,
    #[serde(borrow)]
    data: &'a RawValue,
}

#[derive(Deserialize)]
struct SubReply<'a> {
    jsonrpc: String,
    id: u64,
    commit: u64,
    #[serde(borrow, default, deserialize_with = "reply_object")]
    result: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "reply_object")]
    error: Option<&'a RawValue>,
}

fn reply_object<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<&'de RawValue>, D::Error> {
    let raw = <&'de RawValue>::deserialize(d)?;
    if !raw.get().trim_start().starts_with('{') {
        return Err(serde::de::Error::custom("expected a reply object"));
    }
    Ok(Some(raw))
}

fn parse_sub_reply(line: &[u8]) -> io::Result<SubReply<'_>> {
    if !line.trim_ascii_start().starts_with(b"{") {
        return Err(invalid("expected a subscription reply object"));
    }
    let reply: SubReply<'_> =
        serde_json::from_slice(line).map_err(|_| invalid("invalid subscription reply"))?;
    if reply.jsonrpc != "2.0" || reply.id != 1 {
        return Err(invalid("invalid subscription reply header"));
    }
    match (reply.result, reply.error) {
        (Some(_), None) | (None, Some(_)) => Ok(reply),
        _ => Err(invalid("expected exactly one of result or error")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ws::rpc::Inbox as RpcInbox;

    #[test]
    fn sub_inbox_reassembles_multiple_chunked_answers_and_separates_id_space_from_rpc() {
        let mut rpc = RpcInbox::with_limit(Some(4096));
        let mut subs = Inbox::with_limit(Some(4096));

        // Same numeric id=5 in BOTH namespaces without colliding.
        rpc.begin(5).unwrap();
        subs.open(5).unwrap();

        let answer_1 = concat!(
            r#"{"jsonrpc":"2.0","id":1,"result":{"answer":"done","output":1,"#,
            r#""output_raw":"01","receipt":null},"commit":10}"#,
        )
        .as_bytes()
        .to_vec();
        let split = answer_1.len() / 2;
        assert_eq!(
            subs.accept(Frame {
                kind: "sub.data".into(),
                id: 5,
                seq: 0,
                last: Some(false),
                payload: answer_1[..split].to_vec(),
            })
            .unwrap(),
            None
        );
        // Interleaved rpc.response on the same id=5 does not touch sub.data.
        assert_eq!(
            subs.accept(Frame {
                kind: "rpc.response".into(),
                id: 5,
                seq: 0,
                last: Some(true),
                payload: b"rpc".to_vec(),
            })
            .unwrap(),
            None
        );
        let u1 = subs
            .accept(Frame {
                kind: "sub.data".into(),
                id: 5,
                seq: 1,
                last: Some(true),
                payload: answer_1[split..].to_vec(),
            })
            .unwrap()
            .expect("first sub.data completes");
        assert_eq!(u1.id, 5);
        assert_eq!(u1.commit, 10);
        assert_eq!(u1.line, answer_1);

        // Second answer on id=5 restarts at seq=0 and carries an error reply (refusal as answer).
        let answer_2 = concat!(
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"denied","#,
            r#""data":{"word":"grant.missing_power","receipt":null}},"commit":11}"#,
        )
        .as_bytes()
        .to_vec();
        let u2 = subs
            .accept(Frame {
                kind: "sub.data".into(),
                id: 5,
                seq: 0,
                last: Some(true),
                payload: answer_2.clone(),
            })
            .unwrap()
            .expect("second sub.data completes");
        assert_eq!(u2.id, 5);
        assert_eq!(u2.commit, 11);
        assert!(subs.is_open(5));

        // Closing id=5 ignores in-flight draining frames while rejecting never-opened ids.
        assert!(subs.close(5));
        assert_eq!(
            subs.accept(Frame {
                kind: "sub.data".into(),
                id: 5,
                seq: 0,
                last: Some(true),
                payload: answer_2,
            })
            .unwrap(),
            None
        );
        assert!(
            subs.accept(Frame {
                kind: "sub.data".into(),
                id: 99,
                seq: 0,
                last: Some(true),
                payload: answer_1,
            })
            .is_err()
        );
    }

    #[test]
    fn beat_config_validates_holder_thresholds() {
        assert!(Beat::new(Duration::ZERO).is_err());
        assert!(
            Beat::with_interval(Duration::from_millis(100), Duration::from_millis(100)).is_err()
        );
        assert!(Beat::with_interval(Duration::from_millis(100), Duration::ZERO).is_err());
        let b = Beat::new(Duration::from_millis(300)).unwrap();
        assert_eq!(b.silent_after, Duration::from_millis(300));
        assert!(b.every > Duration::ZERO && b.every < b.silent_after);
    }

    #[test]
    fn a_batched_answer_has_the_same_decoded_bound_as_sub_data() {
        let data = serde_json::json!({"jsonrpc":"2.0", "id":1, "commit":1, "result":{}});
        let line = format!("{data}\n");
        let batch = serde_json::json!({"jsonrpc":"2.0", "items":[{"id":1, "data":data}]});
        for limit in [line.len() - 1, line.len()] {
            let mut subs = Inbox::with_limit(Some(limit));
            subs.open(1).unwrap();
            let answer = subs.accept_batch(Frame {
                kind: "sub.batch".into(),
                id: 1,
                seq: 0,
                last: Some(true),
                payload: serde_json::to_vec(&batch).unwrap(),
            });
            assert_eq!(answer.is_ok(), line.len() <= limit);
        }
    }

    #[test]
    fn sub_inbox_reassembles_chunked_sub_batch_and_skips_draining_ids() {
        let mut subs = Inbox::with_limit(Some(4096));
        subs.open(1).unwrap();
        subs.open(2).unwrap();
        subs.open(3).unwrap();
        assert!(subs.close(2));

        let payload = concat!(
            r#"{"jsonrpc":"2.0","items":["#,
            r#"{"id":1,"data":{"jsonrpc":"2.0","id":1,"result":{"answer":"done","output":1,"output_raw":"01","receipt":null},"commit":20}},"#,
            r#"{"id":2,"data":{"jsonrpc":"2.0","id":1,"result":{"answer":"done","output":2,"output_raw":"02","receipt":null},"commit":20}},"#,
            r#"{"id":3,"data":{"jsonrpc":"2.0","id":1,"result":{"answer":"done","output":3,"output_raw":"03","receipt":null},"commit":20}}"#,
            r#"]}"#,
        )
        .as_bytes()
        .to_vec();
        let split = payload.len() / 2;
        assert!(
            subs.accept_batch(Frame {
                kind: "sub.batch".into(),
                id: 1,
                seq: 0,
                last: Some(false),
                payload: payload[..split].to_vec(),
            })
            .unwrap()
            .is_empty()
        );
        let updates = subs
            .accept_batch(Frame {
                kind: "sub.batch".into(),
                id: 1,
                seq: 1,
                last: Some(true),
                payload: payload[split..].to_vec(),
            })
            .unwrap();
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0].id, 1);
        assert_eq!(updates[0].commit, 20);
        assert_eq!(updates[1].id, 3);
        assert_eq!(updates[1].commit, 20);
    }
}
