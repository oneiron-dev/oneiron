//! Unix door JSON-RPC 2.0 batch arrays (`[{...}, {...}]`) on a single line.

use super::{
    AnswerMeta, CallTrace, DOOR_ROWS_READ, DoorAnswer, Params, Request, Side, Stop, bad_params,
    error, log_name, not_the_owners_side, refused, rpc_answer, unquoted_text,
};
use crate::Host;
use core_rows::time::StepHandle;
use host_door_client::connection::{DOOR_BATCH_LIMIT, MAX_DOOR_BATCH_BYTES, MAX_DOOR_BATCH_ITEMS};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

impl AnswerMeta {
    // JSON-RPC requires an error with id null for an invalid request that omits its id.
    fn invalid_item(&mut self, id: Option<Value>, why: &str) -> String {
        self.verbs.push("-".into());
        self.receipts.push(None);
        error(id.unwrap_or(Value::Null), -32600, why, None)
    }

    fn batch_reply(
        &mut self,
        method: &str,
        id: Option<Value>,
        answer: DoorAnswer,
    ) -> Option<String> {
        self.record_answer(method == "calls", &answer);
        id.map(|id| rpc_answer(id, answer).to_string())
    }
}

fn batch_limit_error(message: &str, data: Value) -> (String, Option<Stop>) {
    (error(Value::Null, -32600, message, Some(data)), None)
}

impl Host {
    pub(super) fn answer_batch_line(
        &mut self,
        line: &str,
        side: Side,
        meta: &mut AnswerMeta,
        _steps: Option<&StepHandle>,
    ) -> (String, Option<Stop>) {
        meta.method = "batch".into();
        if line.len() > MAX_DOOR_BATCH_BYTES {
            meta.verbs.push("-".into());
            return batch_limit_error(
                "door batch exceeds maximum byte limit",
                json!({
                    "word": DOOR_BATCH_LIMIT,
                    "max_bytes": MAX_DOOR_BATCH_BYTES,
                }),
            );
        }
        let raw_items: Vec<&RawValue> = match serde_json::from_str(line) {
            Ok(items) => items,
            Err(e) => {
                meta.verbs.push("-".into());
                let why = format!(
                    "the batch line is no JSON array: {}",
                    unquoted_text(&e, line)
                );
                return (error(Value::Null, -32700, &why, None), None);
            }
        };
        if raw_items.is_empty() {
            meta.verbs.push("-".into());
            return (
                error(Value::Null, -32600, "empty JSON-RPC batch", None),
                None,
            );
        }
        if raw_items.len() > MAX_DOOR_BATCH_ITEMS {
            meta.verbs.push("-".into());
            return batch_limit_error(
                "door batch exceeds maximum item count",
                json!({
                    "word": DOOR_BATCH_LIMIT,
                    "max_items": MAX_DOOR_BATCH_ITEMS,
                }),
            );
        }

        let profile = self.steps_at(side).filter(|steps| steps.is_on());
        let mut responses = Vec::with_capacity(raw_items.len());
        self.gate.begin_line();
        let mut rest = raw_items.as_slice();
        while let Some((raw, tail)) = rest.split_first() {
            if let Some(next) = self.answer_read_prefix(
                rest,
                side,
                profile.as_deref(),
                &CallTrace::start(),
                |raw| {
                    let text = raw.get();
                    if !text.trim_start().starts_with('{') {
                        return None;
                    }
                    serde_json::from_str::<Request>(text).ok()?.into_call()
                },
                |id, verb, answer| {
                    meta.verbs.push(verb);
                    responses.extend(meta.batch_reply("call", id, answer));
                },
            ) {
                rest = next;
                continue;
            }
            rest = tail;
            let text = raw.get();
            if !text.trim_start().starts_with('{') {
                responses.push(meta.invalid_item(None, "batch item is no JSON object"));
                continue;
            }
            let req: Request = match serde_json::from_str(text) {
                Ok(req) => req,
                Err(e) => {
                    let why = format!("batch item is no request: {}", unquoted_text(&e, text));
                    responses.push(meta.invalid_item(None, &why));
                    continue;
                }
            };
            let item_id = req.id;
            let Some(method) = req.method else {
                responses.push(meta.invalid_item(item_id, "the request names no method"));
                continue;
            };
            let params = match Params::read(req.params) {
                Ok(params) => params,
                Err((text, e)) => {
                    let (raw, why) = bad_params(&e, text);
                    meta.verbs.push(log_name(raw["verb"].as_str()));
                    responses.extend(meta.batch_reply(&method, item_id, Err((-32602, why, None))));
                    continue;
                }
            };

            meta.record_params(Some(&method), &params);
            let answer =
                self.dispatch_batch_method(&method, req.params, params, side, &mut meta.verbs);
            responses.extend(meta.batch_reply(&method, item_id, answer));
        }

        if let Err(refusal) = self.gate.end_line() {
            let (code, message, data) = refused(refusal);
            return (error(Value::Null, code, &message, data), None);
        }

        if responses.is_empty() {
            // JSON-RPC 2.0 section 6: a batch containing only notifications yields no response.
            return (String::new(), None);
        }
        let mut out =
            String::with_capacity(2 + responses.iter().map(|r| r.len() + 1).sum::<usize>());
        out.push('[');
        for (i, item) in responses.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(item);
        }
        out.push(']');
        (out, None)
    }

    fn dispatch_batch_method(
        &mut self,
        method: &str,
        raw_params: Option<&RawValue>,
        params: Params,
        side: Side,
        verbs: &mut Vec<String>,
    ) -> DoorAnswer {
        match method {
            "beat" => Ok(json!({"beat": true})),
            "status" => Ok(self.door_status()),
            "started_as" if side == Side::Owners => Ok(json!(self.started_as)),
            "started_as" => Err(not_the_owners_side(
                "only a caller on the Owner's side of the door (its socket) asks how the program started",
            )),
            "memory_by_part" if side == Side::Owners => Ok(self.say_memory()),
            "memory_by_part" => Err(not_the_owners_side(
                "memory_by_part is taken on the Owner's side of the door alone",
            )),
            "rows_read" => Ok(json!({"rows_read": DOOR_ROWS_READ.load(Ordering::Relaxed)})),
            "presence" => self.door_presence(&params),
            "group_commit_status" => Ok(self.door_group_commit_status()),
            "group_commit_flush" if side == Side::Owners => self.door_group_commit_flush(&params),
            "group_commit_flush" => Err(not_the_owners_side(
                "group_commit_flush is taken on the Owner's side of the door alone",
            )),
            "challenge" => self.door_challenge(&params),
            "arrived" => self.door_arrived(&params, side),
            "detached_facts" => self.door_detached_facts(&params, side),
            "report_intake_for" => self.door_report_intake_for(&params, side),
            "linked" => Ok(self.door_linked()),
            "form_schema" => self.door_form_schema(&params),
            "call" => self.door_item(params, side, false),
            "calls" => self.calls_of_line(&params, side, verbs),
            "acts_to_sign" => self.door_acts_to_sign(&params),
            "hand_signed_acts" => self.door_hand_signed_acts(params),
            "answer_pairing" if side == Side::Owners => self.door_answer_pairing(&params),
            "waiting_pairings" if side == Side::Owners => Ok(self.door_waiting_pairings()),
            "waiting_pairings" => Err(not_the_owners_side(
                "waiting_pairings is taken on the Owner's side of the door alone",
            )),
            "seal_row" if side == Side::Owners => self.door_seal_row(&params),
            "open_sealed_row" if side == Side::Owners => self.door_open_sealed_row(&params),
            "seal_row" | "open_sealed_row" => Err(not_the_owners_side(
                "seal_row and open_sealed_row are taken on the Owner's side of the door alone",
            )),
            "project_frame" if side == Side::Owners => self.door_project_frame(raw_params),
            "project_frame" => Err(not_the_owners_side(
                "project_frame is taken on the Owner's side of the door alone",
            )),
            "give" if side == Side::Owners => Err((
                -32001,
                "this host hears no other machine at its door: it was opened with no path door to door"
                    .into(),
                None,
            )),
            "prove" if side == Side::Owners => Err((
                -32001,
                "this host hears no other machine at its door: it proves no machine to one".into(),
                None,
            )),
            "fetch_challenge" | "peer_read" if side == Side::Owners => Err((
                -32001,
                "this host hears no other machine at its door: it was opened with no path door to door"
                    .into(),
                None,
            )),
            "answer_pairing" | "give" | "prove" | "fetch_challenge" | "peer_read" => {
                Err(not_the_owners_side(
                    "answer_pairing, give, prove, fetch_challenge and peer_read are taken on the Owner's side of the door alone",
                ))
            }
            "stop" | "stop_if_idle" if side == Side::Owners => Err((
                -32600,
                "stop and stop_if_idle must be sent as standalone requests".into(),
                None,
            )),
            "stop" => Err(not_the_owners_side(
                "stop is taken on the Owner's side of the door alone",
            )),
            "stop_if_idle" => Err(not_the_owners_side(
                "stop_if_idle is taken on the Owner's side of the door alone",
            )),
            other => Err((-32601, format!("no method {other} at the door"), None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::NOT_THE_OWNERS_SIDE;
    use crate::door::ws_rpc::tests::Bench;
    use core_gate::core_body::part_b::people::READ_OWN;

    #[test]
    fn mixed_batch_answers_in_order_and_skips_notifications() {
        let mut bench = Bench::open();
        let host = &mut bench.host;
        let batch = json!([
            {"jsonrpc": "2.0", "id": 10, "method": "status", "params": {}},
            {"jsonrpc": "2.0", "method": "beat", "params": {}},
            {"jsonrpc": "2.0", "id": 11, "method": "challenge", "params": {"calls": ["c1", "c2"]}},
            {"jsonrpc": "2.0", "id": null, "method": "call", "params": {"verb": READ_OWN.as_str(), "args": null}},
            {"jsonrpc": "2.0", "id": "last", "method": "linked", "params": {}}
        ])
        .to_string();
        let (reply, stop) = host.answer_line(&batch, Side::Owners, None);
        assert!(stop.is_none());
        let arr: Vec<Value> = serde_json::from_str(&reply).expect("batch array");
        // Notification (beat without id) is omitted; explicit `"id": null` is preserved.
        assert_eq!(arr.len(), 4, "{reply}");
        assert_eq!(arr[0]["id"], 10);
        assert!(arr[0]["result"]["machine"].is_string());
        assert_eq!(arr[1]["id"], 11);
        assert_eq!(arr[1]["result"]["challenges"].as_array().unwrap().len(), 2);
        assert_eq!(arr[2]["id"], Value::Null);
        assert_eq!(arr[2]["result"]["answer"], "done");
        assert_eq!(arr[3]["id"], "last");
        assert!(arr[3]["result"]["packs"].is_array());
    }

    #[test]
    fn empty_oversized_and_all_notification_batches_enforce_jsonrpc_and_dos_bounds() {
        let mut bench = Bench::open();
        let host = &mut bench.host;

        // Empty batch `[]` -> -32600 Invalid Request.
        let (empty, _) = host.answer_line("[]", Side::Owners, None);
        let empty: Value = serde_json::from_str(&empty).unwrap();
        assert_eq!(empty["error"]["code"], -32600);

        // Oversized item count (> MAX_DOOR_BATCH_ITEMS) -> -32600 with DOOR_BATCH_LIMIT.
        let too_many: Vec<Value> = (0..=MAX_DOOR_BATCH_ITEMS)
            .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "beat"}))
            .collect();
        let (over, _) = host.answer_line(&Value::Array(too_many).to_string(), Side::Owners, None);
        let over: Value = serde_json::from_str(&over).unwrap();
        assert_eq!(over["error"]["code"], -32600);
        assert_eq!(over["error"]["data"]["word"], DOOR_BATCH_LIMIT);

        // All-notification batch returns empty string (no response per JSON-RPC 2.0 section 6).
        let notif = json!([{"jsonrpc": "2.0", "method": "beat"}]).to_string();
        let (none, stop) = host.answer_line(&notif, Side::Owners, None);
        assert!(none.is_empty());
        assert!(stop.is_none());

        // `stop` inside a batch is refused with -32600 and never stops the host.
        let with_stop = json!([
            {"jsonrpc": "2.0", "id": 1, "method": "stop"},
            {"jsonrpc": "2.0", "id": 2, "method": "status"}
        ])
        .to_string();
        let (reply, stop) = host.answer_line(&with_stop, Side::Owners, None);
        assert!(stop.is_none());
        let arr: Vec<Value> = serde_json::from_str(&reply).unwrap();
        assert_eq!(arr[0]["error"]["code"], -32600);
        assert!(arr[1]["result"]["commit"].is_u64());
    }

    #[test]
    fn seats_side_isolation_and_unquoted_errors_hold_per_batch_item() {
        const SECRET: &str = "batch-secret-sentinel-8812";
        let mut bench = Bench::open();
        let host = &mut bench.host;
        let batch = json!([
            {"jsonrpc": "2.0", "id": 1, "method": "started_as"},
            {"jsonrpc": "2.0", "id": 2, "method": "call", "params": {"verb": READ_OWN.as_str()}},
            {"jsonrpc": "2.0", "id": 3, "method": "call", "params": {"verb": READ_OWN.as_str(), "omit_raw": SECRET}},
            "not-an-object",
            {}
        ])
        .to_string();
        let (reply, _) = host.answer_line(&batch, Side::Seats, None);
        assert!(!reply.contains(SECRET), "secret value leaked: {reply}");
        let arr: Vec<Value> = serde_json::from_str(&reply).unwrap();
        assert_eq!(arr.len(), 5);
        assert_eq!(arr[0]["error"]["data"]["word"], NOT_THE_OWNERS_SIDE);
        assert_eq!(arr[1]["error"]["data"]["word"], NOT_THE_OWNERS_SIDE);
        assert_eq!(arr[2]["error"]["code"], -32602);
        assert_eq!(arr[3]["error"]["code"], -32600);
        assert_eq!(arr[4]["error"]["code"], -32600);
        assert_eq!(arr[4]["id"], Value::Null);
    }
}
