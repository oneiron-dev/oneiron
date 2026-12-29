//! Bulk Door RPC batching & single-roundtrip cold-room-open helpers for `oneiron` (`host-home`).
//!
//! Collapses:
//! - Companion bootstrap status queries onto the Unix door JSON-RPC 2.0 batch lane
//!   (`host_node::door::ask_batch`), and
//! - Cold room open (6 initial room reads + 9 live room subscriptions with initial snapshots = 15
//!   operations) from 15 sequential roundtrips into **1 single roundtrip** over either the
//!   WebSocket door (`rpc.batch` -> `rpc.batch.response`) or the Unix door (`[{...}, ...]`).

use core_pack_api::decls::people::PersonId;
use host_node::door::ws_client::Wire;
use host_node::door::ws_client::batch::{
    COLD_ROOM_OPEN_CALL_COUNT, COLD_ROOM_OPEN_TOTAL_OPS, ColdRoomOpenBuilder, RpcBatchResponse,
    SubBatchSnapshot,
};
use host_node::door::{self, OwnKey};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::path::Path;

/// Reads the vault's `first_person` via a Unix door JSON-RPC 2.0 batch line (`status`).
pub(crate) fn read_first_person_batch(door_path: &Path) -> Result<PersonId, String> {
    let batch = [json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "status",
        "params": {},
    })];
    let replies =
        door::ask_batch(door_path, &batch).map_err(|e| format!("{}: {e}", door_path.display()))?;
    let status = replies
        .first()
        .ok_or_else(|| format!("{}: empty status batch reply", door_path.display()))?;
    let first = status["result"]["first_person"].clone();
    serde_json::from_value(first)
        .map_err(|_| format!("{}: the vault names no first person", door_path.display()))
}

/// Fetches `status` and a batch of call challenges in ONE single Unix door JSON-RPC 2.0 batch
/// roundtrip (2 roundtrips -> 1).
#[allow(dead_code)]
pub(crate) fn status_and_challenges(
    door_path: &Path,
    call_names: &[&str],
) -> io::Result<(Value, Vec<Value>)> {
    let batch = [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "status",
            "params": {},
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "challenge",
            "params": {"calls": call_names},
        }),
    ];
    let mut replies = door::ask_batch(door_path, &batch)?;
    if replies.len() != 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected two replies from status+challenge batch",
        ));
    }
    let challenges_reply = replies.pop().expect("challenge reply");
    let status_reply = replies.pop().expect("status reply");
    let challenges = challenges_reply["result"]["challenges"]
        .as_array()
        .cloned()
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "challenge batch reply missing challenges array",
            )
        })?;
    Ok((status_reply["result"].clone(), challenges))
}

/// Structured result of a single-roundtrip cold room open (15 operations -> 1 roundtrip).
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct ColdRoomOpenResult {
    /// Vault commit observed when the batch completed.
    pub(crate) commit: u64,
    /// Number of network/IPC roundtrips performed (always 1).
    pub(crate) roundtrips: usize,
    /// True if the server aborted mid-batch (e.g. bound key revoked).
    pub(crate) aborted: bool,
    /// Initial query replies (6): rooms, own identity, people directory, grants, standing/settings,
    /// and open asks.
    pub(crate) initial_results: Vec<Value>,
    /// Live subscription snapshots (9): turns page, threads, who, room pins, tasks, artifacts,
    /// last activity, place asks, and timers.
    pub(crate) live_subscriptions: Vec<SubBatchSnapshot>,
}

#[allow(dead_code)]
impl ColdRoomOpenResult {
    /// Subscription IDs that stayed open on the WebSocket door after the single-roundtrip open.
    pub(crate) fn open_sub_ids(&self) -> Vec<u64> {
        self.live_subscriptions
            .iter()
            .filter(|s| s.open)
            .map(|s| s.id)
            .collect()
    }

    pub(crate) fn from_ws_response(resp: RpcBatchResponse) -> Self {
        Self {
            commit: resp.commit,
            roundtrips: 1,
            aborted: resp.aborted,
            initial_results: resp.results,
            live_subscriptions: resp.subscriptions,
        }
    }
}

/// Opens a room cold over an admitted WebSocket [`Wire`] in **1 single roundtrip** (`rpc.batch`
/// -> `rpc.batch.response`), collapsing 6 initial room reads + 9 live room subscriptions (15 ops)
/// into one wire exchange.
#[allow(dead_code)]
pub(crate) fn open_room_cold_ws<S: Read + Write>(
    wire: &mut Wire<S>,
    key: &OwnKey,
    rpc_id: u64,
    room_hex: &str,
    place: Value,
    person_hex: Option<&str>,
) -> io::Result<ColdRoomOpenResult> {
    let mut plan = ColdRoomOpenBuilder::new(room_hex, place);
    if let Some(person) = person_hex {
        plan = plan.with_person(person);
    }
    let resp = wire.open_room_cold(key, rpc_id, &plan)?;
    Ok(ColdRoomOpenResult::from_ws_response(resp))
}

/// Opens a room cold over the Owner's Unix door in **1 single roundtrip** using a JSON-RPC 2.0
/// batch array (`[{...}, ...]`) carrying all 15 room read operations.
#[allow(dead_code)]
pub(crate) fn open_room_cold_unix(
    door_path: &Path,
    room_hex: &str,
    place: Value,
    person_hex: Option<&str>,
) -> io::Result<ColdRoomOpenResult> {
    let mut plan = ColdRoomOpenBuilder::new(room_hex, place);
    if let Some(person) = person_hex {
        plan = plan.with_person(person);
    }
    let batch = plan.build_unix_batch();
    let replies = door::ask_batch(door_path, &batch)?;
    if replies.len() != COLD_ROOM_OPEN_TOTAL_OPS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "expected {COLD_ROOM_OPEN_TOTAL_OPS} replies from cold room open batch, got {}",
                replies.len()
            ),
        ));
    }
    let mut iter = replies.into_iter();
    let initial_results: Vec<Value> = iter.by_ref().take(COLD_ROOM_OPEN_CALL_COUNT).collect();
    let live_subscriptions: Vec<SubBatchSnapshot> = iter
        .enumerate()
        .map(|(idx, data)| SubBatchSnapshot {
            id: (idx as u64) + 1,
            open: false,
            commit: 0,
            data,
        })
        .collect();
    Ok(ColdRoomOpenResult {
        commit: 0,
        roundtrips: 1,
        aborted: false,
        initial_results,
        live_subscriptions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use host_node::door::ws_client::batch::COLD_ROOM_OPEN_SUB_COUNT;

    #[test]
    fn cold_room_open_plan_maps_all_15_slots_in_one_roundtrip() {
        let room = "aa".repeat(32);
        let person = "bb".repeat(32);
        let place = json!({"World": "cc".repeat(32)});
        let plan = ColdRoomOpenBuilder::new(&room, place).with_person(&person);
        let ws = plan.build_ws();
        assert_eq!(ws.calls.len(), COLD_ROOM_OPEN_CALL_COUNT);
        assert_eq!(ws.subscriptions.len(), COLD_ROOM_OPEN_SUB_COUNT);
        assert_eq!(ws.total_items(), COLD_ROOM_OPEN_TOTAL_OPS);

        let fake_resp = RpcBatchResponse {
            commit: 99,
            results: (0..COLD_ROOM_OPEN_CALL_COUNT)
                .map(|i| json!({"jsonrpc": "2.0", "id": 1, "result": {"slot": i}}))
                .collect(),
            subscriptions: (0..COLD_ROOM_OPEN_SUB_COUNT)
                .map(|i| SubBatchSnapshot {
                    id: (i as u64) + 1,
                    open: true,
                    commit: 99,
                    data: json!({"jsonrpc": "2.0", "id": 1, "result": {"sub": i}, "commit": 99}),
                })
                .collect(),
            aborted: false,
        };
        let opened = ColdRoomOpenResult::from_ws_response(fake_resp);
        assert_eq!(opened.roundtrips, 1);
        assert_eq!(opened.commit, 99);
        assert!(!opened.aborted);
        assert_eq!(opened.initial_results.len(), COLD_ROOM_OPEN_CALL_COUNT);
        assert_eq!(opened.open_sub_ids(), vec![1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }
}
