//! Typed WebSocket & Unix door batch builders, response decoders, and the single-roundtrip
//! cold-room-open builder (`15 roundtrips -> 1`).
//!
//! Uses only deterministic collections (`Vec` / `BTreeMap` / `BTreeSet` — never `HashMap` or
//! `HashSet` in `Serialize` types).

use super::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;

/// Maximum items (`calls.len() + subscriptions.len()`) accepted in one `rpc.batch` frame.
pub const MAX_WS_BATCH_ITEMS: usize = 64;

/// Maximum payload bytes accepted in one `rpc.batch` or `sub.open_batch` frame (1 MiB).
pub const MAX_WS_BATCH_BYTES: usize = 1 << 20;

/// Default server-side subscription debounce window in milliseconds.
pub const DEFAULT_COALESCE_MS: u64 = 16;

/// Default server-side maximum wait cap in milliseconds before forcing a flush.
pub const DEFAULT_MAX_WAIT_MS: u64 = 50;

/// Number of initial read calls in the canonical cold room open bundle.
pub const COLD_ROOM_OPEN_CALL_COUNT: usize = 6;

/// Number of live subscriptions in the canonical cold room open bundle.
pub const COLD_ROOM_OPEN_SUB_COUNT: usize = 9;

/// Total operations collapsed from 15 sequential roundtrips into 1 single batch roundtrip.
pub const COLD_ROOM_OPEN_TOTAL_OPS: usize = COLD_ROOM_OPEN_CALL_COUNT + COLD_ROOM_OPEN_SUB_COUNT;

/// One typed RPC call inside a WebSocket [`RpcBatchRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcBatchCall {
    pub verb: String,
    #[serde(default)]
    pub args: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acts_raw: Vec<String>,
}

impl RpcBatchCall {
    pub fn new(verb: impl Into<String>, args: Value, place: Option<Value>) -> Self {
        Self {
            verb: verb.into(),
            args,
            place,
            call: None,
            acts_raw: Vec::new(),
        }
    }

    pub fn with_call(mut self, call: impl Into<String>) -> Self {
        self.call = Some(call.into());
        self
    }

    pub fn with_acts_raw(mut self, acts_raw: Vec<String>) -> Self {
        self.acts_raw = acts_raw;
        self
    }
}

/// One live subscription to open inside [`RpcBatchRequest`] or [`SubOpenBatchRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubBatchOpen {
    pub id: u64,
    pub verb: String,
    #[serde(default)]
    pub args: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coalesce_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_wait_ms: Option<u64>,
}

impl SubBatchOpen {
    pub fn new(id: u64, verb: impl Into<String>, args: Value, place: Option<Value>) -> Self {
        Self {
            id,
            verb: verb.into(),
            args,
            place,
            coalesce_ms: None,
            max_wait_ms: None,
        }
    }

    pub fn with_coalesce(mut self, coalesce_ms: u64, max_wait_ms: u64) -> Self {
        self.coalesce_ms = Some(coalesce_ms);
        self.max_wait_ms = Some(max_wait_ms);
        self
    }

    pub fn immediate(mut self) -> Self {
        self.coalesce_ms = Some(0);
        self.max_wait_ms = Some(0);
        self
    }
}

/// Payload of a WebSocket `rpc.batch` frame: ordered typed calls + optional live subscriptions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcBatchRequest {
    #[serde(default)]
    pub calls: Vec<RpcBatchCall>,
    #[serde(default)]
    pub subscriptions: Vec<SubBatchOpen>,
}

impl RpcBatchRequest {
    pub fn total_items(&self) -> usize {
        self.calls.len().saturating_add(self.subscriptions.len())
    }

    pub fn push_call(&mut self, call: RpcBatchCall) -> &mut Self {
        self.calls.push(call);
        self
    }

    pub fn push_sub(&mut self, sub: SubBatchOpen) -> &mut Self {
        self.subscriptions.push(sub);
        self
    }
}

/// Payload of a WebSocket `sub.open_batch` frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubOpenBatchRequest {
    pub subscriptions: Vec<SubBatchOpen>,
}

/// Payload of a WebSocket `sub.close_batch` frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubCloseBatchRequest {
    pub ids: Vec<u64>,
}

/// One initial subscription snapshot returned inside an [`RpcBatchResponse`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubBatchSnapshot {
    pub id: u64,
    pub open: bool,
    pub commit: u64,
    pub data: Value,
}

/// Decoded payload of a WebSocket `rpc.batch.response` frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcBatchResponse {
    pub commit: u64,
    pub results: Vec<Value>,
    pub subscriptions: Vec<SubBatchSnapshot>,
    pub aborted: bool,
}

#[derive(Deserialize)]
struct BatchWireEnvelope {
    jsonrpc: String,
    #[serde(default)]
    commit: Option<u64>,
    #[serde(default)]
    result: Option<BatchWireResult>,
    #[serde(default)]
    error: Option<BatchWireError>,
}

#[derive(Deserialize)]
struct BatchWireResult {
    #[serde(default)]
    results: Vec<Value>,
    #[serde(default)]
    subscriptions: Vec<SubBatchSnapshot>,
    #[serde(default)]
    aborted: bool,
}

#[derive(Deserialize)]
struct BatchWireError {
    #[serde(rename = "code")]
    _code: i64,
    message: String,
}

/// Decodes a complete reassembled `rpc.batch.response` payload into [`RpcBatchResponse`].
pub fn parse_batch_response(bytes: &[u8]) -> io::Result<RpcBatchResponse> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(invalid("expected an rpc.batch.response object"));
    }
    let env: BatchWireEnvelope =
        serde_json::from_slice(bytes).map_err(|_| invalid("invalid rpc.batch.response"))?;
    if env.jsonrpc != "2.0" {
        return Err(invalid("invalid rpc.batch.response header"));
    }
    if let Some(err) = env.error {
        return Err(io::Error::other(err.message));
    }
    let Some(res) = env.result else {
        return Err(invalid("rpc.batch.response missing result"));
    };
    Ok(RpcBatchResponse {
        commit: env.commit.unwrap_or(0),
        results: res.results,
        subscriptions: res.subscriptions,
        aborted: res.aborted,
    })
}

/// Builder that collapses the 15-roundtrip cold room open (6 initial room reads + 9 live room
/// subscriptions with initial snapshots) into ONE single WebSocket `rpc.batch` roundtrip or ONE
/// single Unix door JSON-RPC 2.0 batch array roundtrip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColdRoomOpenBuilder {
    room: String,
    place: Value,
    person: Option<String>,
    turns_rows: u32,
    threads_rows: u32,
    tasks_count: u32,
    artifacts_count: u32,
    sub_id_base: u64,
    coalesce_ms: Option<u64>,
    max_wait_ms: Option<u64>,
}

impl ColdRoomOpenBuilder {
    /// Creates a cold-room-open plan targeting `room` (room ID in hex) at `place`.
    pub fn new(room: impl Into<String>, place: Value) -> Self {
        Self {
            room: room.into(),
            place,
            person: None,
            turns_rows: 50,
            threads_rows: 64,
            tasks_count: 50,
            artifacts_count: 50,
            sub_id_base: 1,
            coalesce_ms: Some(DEFAULT_COALESCE_MS),
            max_wait_ms: Some(DEFAULT_MAX_WAIT_MS),
        }
    }

    /// Sets the caller's person ID (hex) so slot 5 queries `talk.room.standing` instead of
    /// `setting.list`.
    pub fn with_person(mut self, person_hex: impl Into<String>) -> Self {
        self.person = Some(person_hex.into());
        self
    }

    pub fn with_turns_rows(mut self, rows: u32) -> Self {
        self.turns_rows = rows;
        self
    }

    pub fn with_threads_rows(mut self, rows: u32) -> Self {
        self.threads_rows = rows;
        self
    }

    pub fn with_tasks_count(mut self, count: u32) -> Self {
        self.tasks_count = count;
        self
    }

    pub fn with_artifacts_count(mut self, count: u32) -> Self {
        self.artifacts_count = count;
        self
    }

    pub fn with_sub_id_base(mut self, base: u64) -> Self {
        self.sub_id_base = base;
        self
    }

    pub fn with_coalesce(mut self, coalesce_ms: u64, max_wait_ms: u64) -> Self {
        self.coalesce_ms = Some(coalesce_ms);
        self.max_wait_ms = Some(max_wait_ms);
        self
    }

    pub fn immediate(mut self) -> Self {
        self.coalesce_ms = Some(0);
        self.max_wait_ms = Some(0);
        self
    }

    fn initial_call_specs(&self) -> Vec<(&'static str, Value)> {
        let fifth = match &self.person {
            Some(person) => (
                "talk.room.standing",
                json!({"room": self.room, "person": person}),
            ),
            None => ("setting.list", Value::Null),
        };
        vec![
            ("scope.read_rooms", Value::Null),
            ("people.read_own", Value::Null),
            ("people.read", Value::Null),
            ("grant.show", Value::Null),
            fifth,
            ("checkin.open_asks", Value::Null),
        ]
    }

    fn subscription_specs(&self) -> Vec<(&'static str, Value)> {
        vec![
            (
                "talk.read.room",
                json!({"room": self.room, "after": null, "rows": self.turns_rows}),
            ),
            (
                "room.threads",
                json!({"room": self.room, "after": null, "rows": self.threads_rows}),
            ),
            (
                "room.who",
                json!({"room": self.room, "thread": null, "turns": []}),
            ),
            ("board.room_pin.read", json!({"room": self.room})),
            (
                "tasks.list",
                json!({
                    "asked": null,
                    "origin": null,
                    "role": null,
                    "live_only": false,
                    "count": self.tasks_count,
                }),
            ),
            (
                "artifacts.list",
                json!({"after": null, "count": self.artifacts_count}),
            ),
            ("talk.read.last_activity", json!({"rooms": [self.room]})),
            ("talk.read.place_asks", json!({"room": self.room})),
            ("timers.list", Value::Null),
        ]
    }

    /// Builds ONE WebSocket [`RpcBatchRequest`] carrying all 6 initial room reads AND all 9 live
    /// room subscriptions (15 operations -> 1 single WebSocket roundtrip).
    pub fn build_ws(&self) -> RpcBatchRequest {
        let place = Some(self.place.clone());
        let calls = self
            .initial_call_specs()
            .into_iter()
            .map(|(verb, args)| RpcBatchCall::new(verb, args, place.clone()))
            .collect();
        let subscriptions = self
            .subscription_specs()
            .into_iter()
            .enumerate()
            .map(|(idx, (verb, args))| SubBatchOpen {
                id: self.sub_id_base.saturating_add(idx as u64),
                verb: verb.to_owned(),
                args,
                place: place.clone(),
                coalesce_ms: self.coalesce_ms,
                max_wait_ms: self.max_wait_ms,
            })
            .collect();
        RpcBatchRequest {
            calls,
            subscriptions,
        }
    }

    /// Builds ONE Unix door JSON-RPC 2.0 batch array (`[{...}, ...]`) carrying all 15 cold room
    /// open read calls (15 operations -> 1 single Unix socket roundtrip).
    pub fn build_unix_batch(&self) -> Vec<Value> {
        let all = self
            .initial_call_specs()
            .into_iter()
            .chain(self.subscription_specs());
        all.enumerate()
            .map(|(idx, (verb, args))| {
                json!({
                    "jsonrpc": "2.0",
                    "id": (idx as u64) + 1,
                    "method": "call",
                    "params": {
                        "verb": verb,
                        "args": args,
                        "place": self.place,
                    }
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_room_open_builder_collapses_15_ops_into_one_ws_and_one_unix_batch() {
        let room_hex = "01".repeat(32);
        let person_hex = "02".repeat(32);
        let place = json!({"World": "03".repeat(32)});
        let builder = ColdRoomOpenBuilder::new(&room_hex, place.clone())
            .with_person(&person_hex)
            .with_sub_id_base(100)
            .with_coalesce(16, 50);

        let ws_batch = builder.build_ws();
        assert_eq!(ws_batch.calls.len(), COLD_ROOM_OPEN_CALL_COUNT);
        assert_eq!(ws_batch.subscriptions.len(), COLD_ROOM_OPEN_SUB_COUNT);
        assert_eq!(ws_batch.total_items(), COLD_ROOM_OPEN_TOTAL_OPS);
        assert_eq!(ws_batch.calls[0].verb, "scope.read_rooms");
        assert_eq!(ws_batch.calls[4].verb, "talk.room.standing");
        assert_eq!(ws_batch.subscriptions[0].id, 100);
        assert_eq!(ws_batch.subscriptions[0].verb, "talk.read.room");
        assert_eq!(ws_batch.subscriptions[8].id, 108);
        assert_eq!(ws_batch.subscriptions[8].verb, "timers.list");

        let unix_batch = builder.build_unix_batch();
        assert_eq!(unix_batch.len(), COLD_ROOM_OPEN_TOTAL_OPS);
        assert_eq!(unix_batch[0]["id"], 1);
        assert_eq!(unix_batch[14]["id"], 15);
        assert_eq!(unix_batch[14]["params"]["verb"], "timers.list");

        // Round-trip response decode.
        let wire_resp = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "commit": 77,
            "result": {
                "results": [{"jsonrpc": "2.0", "id": 1, "result": {"answer": "done"}}],
                "subscriptions": [{
                    "id": 100,
                    "open": true,
                    "commit": 77,
                    "data": {"jsonrpc": "2.0", "id": 1, "result": {"answer": "done"}, "commit": 77}
                }],
                "aborted": false
            }
        });
        let decoded = parse_batch_response(wire_resp.to_string().as_bytes()).unwrap();
        assert_eq!(decoded.commit, 77);
        assert_eq!(decoded.results.len(), 1);
        assert_eq!(decoded.subscriptions.len(), 1);
        assert!(decoded.subscriptions[0].open);
        assert!(!decoded.aborted);
    }
}
