use host_node::door::ws_client::batch::{
    COLD_ROOM_OPEN_CALL_COUNT, COLD_ROOM_OPEN_TOTAL_OPS, ColdRoomOpenBuilder, RpcBatchResponse,
    SubBatchSnapshot,
};
use serde_json::{Value, json};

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
