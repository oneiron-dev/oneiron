//! MCP `io.modelcontextprotocol/events` (`events/list` and `events/poll`) backed by live typed
//! reads at the server's configured place.
//!
//! Stateless per poll: replies stay private, no subscriber state is kept, and every poll checks
//! availability and Grants before running the real read verb as the proved seat.

use super::event_reads::{
    AskCursor, AskRef, CursorState, DESCRIPTORS, EventDescriptor, SnapshotProjection,
    ValidatedArgs, ask_cursor_for, ask_prefix_digest, cursor_bind, decode_cursor, descriptor,
    encode_cursor, invalid_cursor, poll_interval_ms, project_asks, project_board, project_job,
    read_verb, validate_args,
};
use super::{
    Group, Refusal, Replies, Request, Server, format_moment, framed, framed_error, queries,
    readable_here,
};
use crate::{head, kind};
use serde_json::{Map, Value, json};

const EVENTS_EXTENSION: &str = "io.modelcontextprotocol/events";
const EVENTS_LIST: &str = "events/list";
const EVENTS_POLL: &str = "events/poll";

const POLL_PARAM_KEYS: [&str; 6] = [
    "_meta",
    "name",
    "arguments",
    "cursor",
    "maxEvents",
    "maxAgeMs",
];

pub(super) const GROUP: Group = Group {
    methods: &[EVENTS_LIST, EVENTS_POLL],
    fresh: &[EVENTS_LIST, EVENTS_POLL],
    extension: Some(EVENTS_EXTENSION),
    answer,
};

fn answer(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    if !request.declares(EVENTS_EXTENSION) {
        return Err(Refusal::Method(format!(
            "{} requires the {EVENTS_EXTENSION} add-on in clientCapabilities.extensions",
            request.method
        )));
    }
    match request.method {
        EVENTS_LIST => listed(server, request.params),
        EVENTS_POLL => polled(server, replies, request),
        other => Err(Refusal::Method(format!(
            "unsupported events method {other}"
        ))),
    }
}

/// Expose only event types backed by an available, granted read here.
fn listed(server: &Server, params: &Map<String, Value>) -> Result<Value, Refusal> {
    for key in params.keys() {
        if key != "_meta" && key != "cursor" {
            return Err(Refusal::Params(format!(
                "{EVENTS_LIST} does not accept param {key:?}"
            )));
        }
    }
    if let Some(cursor) = params.get("cursor") {
        let shown = head(&cursor.to_string());
        return Err(Refusal::Params(format!(
            "{EVENTS_LIST} gives every event type on one page: the cursor {shown} names none"
        )));
    }
    let verbs = server.verbs().map_err(Refusal::of)?;
    let mut descriptors: Vec<&EventDescriptor> = DESCRIPTORS
        .iter()
        .filter(|desc| readable_here(&verbs, desc.verb))
        .collect();
    descriptors.sort_by_key(|desc| desc.name);
    let mut events = Vec::with_capacity(descriptors.len());
    for desc in descriptors {
        events.push(checked_event_type(desc)?);
    }
    Ok(json!({"events": events}))
}

fn checked_event_type(desc: &EventDescriptor) -> Result<Value, Refusal> {
    let input_schema = (desc.input_schema)();
    let payload_schema = (desc.payload_schema)();
    let fault = queries::root_fault(&input_schema, "inputSchema", true)
        .or_else(|| queries::root_fault(&payload_schema, "payloadSchema", true));
    if let Some(why) = fault {
        return Err(Refusal::Internal(format!(
            "event type {} has an invalid JSON Schema 2020-12: {why}",
            desc.name
        )));
    }
    Ok(json!({
        "name": desc.name,
        "description": desc.description,
        "delivery": ["poll"],
        "inputSchema": input_schema,
        "payloadSchema": payload_schema,
    }))
}

struct PollParams<'a> {
    name: &'a str,
    arguments: Option<&'a Map<String, Value>>,
    cursor: Option<&'a str>,
    max_events: Option<u64>,
    max_age_ms: Option<u64>,
}

fn parse_poll_params(params: &Map<String, Value>) -> Result<PollParams<'_>, Refusal> {
    for key in params.keys() {
        if !POLL_PARAM_KEYS.contains(&key.as_str()) {
            return Err(Refusal::Params(format!(
                "{EVENTS_POLL} does not accept param {key:?}"
            )));
        }
    }
    let name = match params.get("name") {
        Some(Value::String(name)) => name.as_str(),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.name is {}: an event type name is a text",
                kind(other)
            )));
        }
        None => {
            return Err(Refusal::Params(
                "params.name is missing: events/poll names the event type".into(),
            ));
        }
    };
    let arguments = match params.get("arguments") {
        None => None,
        Some(Value::Object(map)) => Some(map),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.arguments is {}: arguments must be an object",
                kind(other)
            )));
        }
    };
    let cursor = match params.get("cursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.as_str()),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.cursor is {}: cursor must be a string or null",
                kind(other)
            )));
        }
    };
    let max_events = parse_min_u64(params.get("maxEvents"), "maxEvents", 1)?;
    let max_age_ms = parse_min_u64(params.get("maxAgeMs"), "maxAgeMs", 0)?;
    Ok(PollParams {
        name,
        arguments,
        cursor,
        max_events,
        max_age_ms,
    })
}

fn parse_min_u64(value: Option<&Value>, field: &str, min: u64) -> Result<Option<u64>, Refusal> {
    let Some(value) = value else {
        return Ok(None);
    };
    match value.as_u64() {
        Some(n) if n >= min => Ok(Some(n)),
        _ => Err(Refusal::Params(format!(
            "params.{field} must be an integer >= {min}"
        ))),
    }
}

fn polled(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    let poll = parse_poll_params(request.params)?;
    let desc = descriptor(poll.name)
        .ok_or_else(|| Refusal::Params(format!("unknown event type {}", head(poll.name))))?;
    let args = validate_args(desc.kind, poll.arguments)?;
    let verbs = server.verbs().map_err(Refusal::of)?;
    if !readable_here(&verbs, desc.verb) {
        return Err(Refusal::Params(format!(
            "event type {} is not available or not granted for this seat at this place",
            desc.name
        )));
    }
    let bind = cursor_bind(server, desc.name, &args.canonical());
    let cursor = poll
        .cursor
        .map(|raw| decode_cursor(raw, &bind, desc.kind))
        .transpose()?;
    let read = read_verb(server, desc.verb, args.door_args())?;
    let reply = PollReply {
        id: request.id,
        budget: replies.budget,
        name: desc.name,
        bind,
        receipt_at: read.receipt_at,
        next_poll_ms: poll_interval_ms(server)?,
    };
    match args {
        ValidatedArgs::AskOpen => {
            let prev = match cursor {
                None => None,
                Some(CursorState::Ask(previous)) => Some(previous),
                Some(_) => return Err(invalid_cursor()),
            };
            reply.asks(&poll, prev, &project_asks(&read.output)?)
        }
        ValidatedArgs::BoardChanged { after } => {
            let board = project_board(&read.output, after.as_ref().map(|id| id.as_str()))?;
            reply.snapshot(cursor, board)
        }
        ValidatedArgs::JobChanged { order } => {
            let job = project_job(&read.output, order.as_str())?;
            reply.snapshot(cursor, job)
        }
    }
}

struct PollReply<'a> {
    id: &'a Value,
    budget: usize,
    name: &'static str,
    bind: String,
    receipt_at: u64,
    next_poll_ms: u64,
}

impl PollReply<'_> {
    fn result(
        &self,
        cursor: CursorState,
        events: Vec<Value>,
        truncated: bool,
        more: bool,
    ) -> Value {
        json!({
            "events": events,
            "cursor": encode_cursor(&self.bind, &cursor),
            "truncated": truncated,
            "hasMore": more,
            "nextPollMs": self.next_poll_ms,
        })
    }

    /// Fit whole events only. A budget too small for one event must leave the cursor unchanged.
    fn asks(
        &self,
        poll: &PollParams,
        prev: Option<AskCursor>,
        asks: &[AskRef],
    ) -> Result<Value, Refusal> {
        let (start, truncated) = ask_window(prev, asks, self.receipt_at, poll.max_age_ms);
        let pending = &asks[start..];
        let cap = poll
            .max_events
            .and_then(|n| usize::try_from(n).ok())
            .map_or(pending.len(), |n| pending.len().min(n));
        let batch = |n: usize| {
            let cursor = CursorState::Ask(ask_cursor_for(&asks[..start + n]));
            let events = pending[..n].iter().map(AskRef::occurrence).collect();
            self.result(cursor, events, truncated, n < pending.len())
        };
        if self.budget == 0 || cap == 0 {
            return self.fit(batch(cap));
        }
        let mut best = self.fit(batch(1))?;
        let (mut lo, mut hi) = (1, cap);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            let candidate = batch(mid);
            if framed(self.id, &candidate).len() <= self.budget {
                lo = mid;
                best = candidate;
            } else {
                hi = mid - 1;
            }
        }
        Ok(best)
    }

    fn snapshot(
        &self,
        cursor: Option<CursorState>,
        projection: SnapshotProjection,
    ) -> Result<Value, Refusal> {
        let (changed, generation) = match cursor {
            None => (true, 0),
            Some(CursorState::Snapshot { generation, digest }) if digest == projection.digest => {
                (false, generation)
            }
            Some(CursorState::Snapshot { generation, .. }) => {
                let next = generation
                    .checked_add(1)
                    .ok_or_else(|| Refusal::Internal("snapshot generation overflow".into()))?;
                (true, next)
            }
            Some(_) => return Err(invalid_cursor()),
        };
        let events = if changed {
            vec![json!({
                "eventId": format!("{}:g{generation}:{}", self.name, projection.digest),
                "name": self.name,
                "timestamp": format_moment(self.receipt_at),
                "data": projection.data,
            })]
        } else {
            Vec::new()
        };
        let next = CursorState::Snapshot {
            generation,
            digest: projection.digest,
        };
        self.fit(self.result(next, events, false, false))
    }

    fn fit(&self, result: Value) -> Result<Value, Refusal> {
        if self.budget > 0 {
            let needed = framed(self.id, &result).len();
            if needed > self.budget {
                return Err(budget_refusal(self.id, self.budget, self.name, needed));
            }
        }
        Ok(result)
    }
}

/// A fresh poll ignores `maxAgeMs`. On continuation, a prefix mismatch requires rebasing to
/// include late arrivals. Only skipping older pending asks sets `truncated`.
fn ask_window(
    prev: Option<AskCursor>,
    asks: &[AskRef],
    receipt_at: u64,
    max_age_ms: Option<u64>,
) -> (usize, bool) {
    let Some(prev) = prev else {
        return (0, false);
    };
    let (start, count, digest) = match prev {
        AskCursor::Empty { digest } => (0, 0, digest),
        AskCursor::At {
            at,
            turn,
            count,
            digest,
        } => {
            let end =
                asks.partition_point(|ask| (ask.at, ask.turn.as_str()) <= (at, turn.as_str()));
            (end, count.get(), digest)
        }
    };
    let start = if start as u64 == count && ask_prefix_digest(&asks[..start]) == digest {
        start
    } else {
        0
    };
    let Some(max_age) = max_age_ms else {
        return (start, false);
    };
    let floor = receipt_at.saturating_sub(max_age);
    let skipped = asks[start..].partition_point(|ask| ask.at < floor);
    (start + skipped, skipped > 0)
}

fn budget_refusal(id: &Value, budget: usize, name: &str, needed: usize) -> Refusal {
    let full = format!(
        "events/poll: reply budget ({budget} bytes) cannot fit one {name} event ({needed} bytes); raise --reply-budget"
    );
    if framed_error(id, Refusal::Params(full.clone())).len() <= budget {
        return Refusal::Params(full);
    }
    let base = framed_error(id, Refusal::Params(String::new())).len();
    let room = budget.saturating_sub(base);
    Refusal::Params(full[..room.min(full.len())].to_string())
}

#[cfg(test)]
mod tests {
    use crate::{
        OwnKey, Replies, Server,
        door_tests::{Door, current, current_line, id_hex},
    };
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    fn capabilities() -> Value {
        json!({"extensions":{"io.modelcontextprotocol/events":{}}})
    }

    fn done(output: Value, at: u64) -> Value {
        json!({"result":{"answer":"done","output":output,"receipt":{"at":at}}})
    }

    fn events() -> (Door, Server, Arc<Mutex<Value>>) {
        let script = Arc::new(Mutex::new(json!({
            "pack.list_verbs":done(json!([
                {"name":"gpu.order.bound","granted":true,"writes":false},
                {"name":"tasks.list","granted":true,"writes":false},
                {"name":"talk.read.asks","granted":true,"writes":false},
            ]),10000),
            "setting.read":{"error":{"code":1,"message":"unknown","data":{"word":"setting.unknown_key"}}},
        })));
        let responses = script.clone();
        let door = Door::scripted(move |p| {
            let verb = p["verb"].as_str().unwrap();
            responses
                .lock()
                .unwrap()
                .get(verb)
                .unwrap_or_else(|| panic!("unexpected {verb}"))
                .clone()
        });
        let server = door.at(json!({"world":"a"}));
        (door, server, script)
    }

    fn poll(server: &Server, params: Value, budget: usize) -> Value {
        let request = current_line("events/poll", params, capabilities());
        let reply = server
            .answer_within(&Replies::new(budget), &request)
            .unwrap();
        assert!(budget == 0 || reply.len() <= budget, "{reply}");
        assert!(!reply.contains("SECRET_BODY"), "{reply}");
        serde_json::from_str(&reply).unwrap()
    }

    #[test]
    fn undeclared_or_unsupported_events_never_reach_the_door() {
        let (door, server, _) = events();
        for (method, params) in [
            ("events/list", json!({})),
            ("events/poll", json!({"name":"ask.open","arguments":{}})),
        ] {
            let answer = current(&server, method, params, json!({}));
            assert_eq!(answer["error"]["code"], -32601);
            assert!(answer.get("result").is_none());
        }
        for method in ["events/stream", "events/subscribe", "events/unsubscribe"] {
            assert_eq!(
                current(&server, method, json!({}), capabilities())["error"]["code"],
                -32601
            );
        }
        for raw in [
            r#"{"jsonrpc":"2.0","id":3,"method":"events/list"}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"events/poll","params":{"name":"ask.open"}}"#,
        ] {
            let answer: Value = serde_json::from_str(&server.answer(raw).unwrap()).unwrap();
            assert_eq!(answer["error"]["code"], -32602);
        }
        assert!(door.calls().is_empty());
    }

    #[test]
    fn listing_and_polling_recheck_current_grants_and_host_availability() {
        let (_door, server, script) = events();
        let list = |params| current(&server, "events/list", params, capabilities());
        let listed = list(json!({}));
        let events = listed["result"]["events"].as_array().unwrap();
        assert_eq!(listed["result"]["resultType"], "complete");
        assert_eq!(
            events
                .iter()
                .map(|e| e["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["ask.open", "board.changed", "job.changed"]
        );
        for event in events {
            assert_eq!(event["delivery"], json!(["poll"]));
            assert_eq!(event["inputSchema"]["type"], "object");
            assert!(event["payloadSchema"].is_object());
        }
        assert_eq!(list(json!({"cursor":"x"}))["error"]["code"], -32602);
        {
            let mut script = script.lock().unwrap();
            let verbs = &mut script["pack.list_verbs"]["result"]["output"];
            verbs[1]["granted"] = json!(false);
            verbs[2]["not_here"] = json!({"in_force":"0.3.0"});
        }
        let filtered = list(json!({}));
        assert_eq!(filtered["result"]["events"], json!([events[2]]));
        for name in ["ask.open", "board.changed"] {
            assert_eq!(
                poll(&server, json!({"name":name}), 0)["error"]["code"],
                -32602
            );
        }
    }

    #[test]
    fn poll_rejects_arbitrary_params_unknown_names_and_door_refusals() {
        let (door, server, script) = events();
        for bad in [
            json!({"name":"ask.open","verb":"notes.create"}),
            json!({"name":"ask.open","place":{"world":"other"}}),
            json!({"name":"ask.open","who":"someone"}),
            json!({"name":"ask.open","table":"memory.entity"}),
            json!({"name":"ask.open","filter":"true"}),
            json!({"name":"ask.open","handler":"shell"}),
            json!({"name":"notes.list","arguments":{}}),
            json!({"name":"ask.open","arguments":{"who":"alice"}}),
            json!({"name":"board.changed","arguments":{"asked":"0100"}}),
            json!({"name":"board.changed","arguments":{"after":"not-hex"}}),
            json!({"name":"job.changed","arguments":{}}),
            json!({"name":"job.changed","arguments":{"order":"not-hex"}}),
            json!({"name":"ask.open","maxEvents":0}),
            json!({"name":"ask.open","maxEvents":-1}),
            json!({"name":"ask.open","maxAgeMs":-5}),
            json!({"name":"ask.open","arguments":null}),
        ] {
            assert_eq!(
                poll(&server, bad.clone(), 0)["error"]["code"],
                -32602,
                "{bad}"
            );
        }
        assert!(door.calls().is_empty());
        script.lock().unwrap()["talk.read.asks"] =
            json!({"error":{"code":1,"message":"grant.missing_power: denied"}});
        script.lock().unwrap()["tasks.list"] =
            json!({"result":{"answer":"held","held":{"ask":"x"},"receipt":{"at":1}}});
        for name in ["ask.open", "board.changed"] {
            let answer = poll(&server, json!({"name":name,"arguments":{}}), 0);
            assert_eq!(answer["error"]["code"], -32603, "{answer}");
            assert!(answer.get("result").is_none());
        }
    }

    #[test]
    fn asks_rebase_on_late_or_answered_items_and_resume_only_for_the_same_reader() {
        let (door, s, script) = events();
        let ask = |turn: u8, at: u64, msg: u8| {
            json!({
                "turn":id_hex(turn),"room":id_hex(0xaa),"thread":null,"asker":id_hex(0xbb),
                "at":at,"messages":[id_hex(msg)],"text":"SECRET_BODY",
            })
        };
        let (a, b, c) = (
            ask(5, 500, 0xc0),
            ask(0x11, 1000, 0xc1),
            ask(0x22, 2000, 0xc2),
        );
        let show =
            |asks| script.lock().unwrap()["talk.read.asks"] = done(json!({"asks":asks}), 10000);
        script.lock().unwrap()["setting.read"] = done(
            json!({"value":{"Map":{"mcp":{"Map":{"poll_ms":{"Int":7500}}}}}}),
            10000,
        );
        let read = |s: &Server, cursor: &Value, budget| {
            poll(
                s,
                json!({"name":"ask.open","arguments":{},"cursor":cursor}),
                budget,
            )
        };
        let one = || {
            poll(
                &s,
                json!({"name":"ask.open","arguments":{},"cursor":null,"maxEvents":1}),
                0,
            )
        };
        let check = |answer: &Value, wanted: Value, more: bool, truncated: bool| {
            let result = &answer["result"];
            let events = result["events"].as_array().unwrap();
            let turns: Vec<_> = events.iter().map(|e| &e["data"]["turn"]).collect();
            assert_eq!(json!(turns), wanted);
            assert_eq!(result["hasMore"], more);
            assert_eq!(result["truncated"], truncated);
            assert_eq!(result["nextPollMs"], 7500);
            assert!(result["cursor"].is_string());
        };
        show(json!([c, b]));
        let first = one();
        check(&first, json!([b["turn"]]), true, false);
        assert_eq!(
            first["result"]["events"][0]["timestamp"],
            "1970-01-01T00:00:01.000Z"
        );
        show(json!([c, b, a]));
        let late = read(&s, &first["result"]["cursor"], 0);
        check(
            &late,
            json!([a["turn"], b["turn"], c["turn"]]),
            false,
            false,
        );
        let cursor = &late["result"]["cursor"];
        check(&read(&s, cursor, 0), json!([]), false, false);
        show(json!([b, a]));
        let aged = poll(
            &s,
            json!({"name":"ask.open","arguments":{},"cursor":cursor,"maxAgeMs":9200}),
            0,
        );
        check(&aged, json!([b["turn"]]), false, true);

        let mut other = door.at(json!({"world":"b"}));
        assert_eq!(read(&other, cursor, 0)["error"]["code"], -32602);
        other.place = s.place.clone();
        other.key = Some(OwnKey::in_memory());
        assert_eq!(read(&other, cursor, 0)["error"]["code"], -32602);
        let keyed = read(&other, &Value::Null, 0);
        let bound = &keyed["result"]["cursor"];
        check(&read(&other, bound, 0), json!([]), false, false);
        other.key = Some(OwnKey::in_memory());
        assert_eq!(read(&other, bound, 0)["error"]["code"], -32602);

        assert_eq!(read(&s, &Value::Null, 220)["error"]["code"], -32602);
        let budget = one().to_string().len() + 20;
        let first = read(&s, &Value::Null, budget);
        check(&first, json!([a["turn"]]), true, false);
        let restarted = door.at(json!({"world":"a"}));
        let next = read(&restarted, &first["result"]["cursor"], budget);
        check(&next, json!([b["turn"]]), false, false);
    }

    #[test]
    fn board_cycles_and_job_transitions_distinguish_occurrences_and_hide_private_details() {
        let (_door, s, script) = events();
        let task = id_hex(0x33);
        let board = |tasks, at, cursor: &Value| {
            let output = json!({"tasks":tasks,"more":false,"unreadable":0,"next":null});
            script.lock().unwrap()["tasks.list"] = done(output, at);
            let answer = poll(
                &s,
                json!({"name":"board.changed","arguments":{},"cursor":cursor}),
                0,
            );
            assert!(!answer.to_string().contains("TITLE"));
            assert_eq!(answer["result"]["nextPollMs"], 5000);
            answer["result"].clone()
        };
        let named = |title: &str| json!([[0,{"task":task,"line":title,"state":"Open","assignee":null,"holder":null,"ready":true}]]);
        let event = |result: &Value| {
            let events = result["events"].as_array().unwrap();
            assert_eq!(events.len(), 1);
            events[0].clone()
        };
        let empty = board(json!([]), 1000, &Value::Null);
        assert_eq!(event(&empty)["data"]["count"], 0);
        let changed = || board(named("TITLE_ONE"), 3000, &empty["cursor"]);
        let added = changed();
        assert_eq!(event(&added)["eventId"], event(&changed())["eventId"]);
        assert_eq!(
            board(named("TITLE_TWO"), 4000, &added["cursor"])["events"],
            json!([])
        );
        let removed = board(json!([]), 5000, &added["cursor"]);
        assert!(!removed.to_string().contains(&task));
        assert_ne!(event(&removed)["eventId"], event(&empty)["eventId"]);

        let order = id_hex(0x44);
        let job = |attempts, at, cursor: &Value| {
            let output = json!({
                "order":{"order":order,"row":{"workload":id_hex(0x99),"secret_field":"PRIVATE_WORKLOAD"},
                    "state":{"state":{"Placed":{"n":1}},"tries_by_cause":{},"retry_not_before":null},
                    "cancelled":null,"placements":[[1,{"machine":id_hex(0x88),"devices":["gpu0"],"key":id_hex(0x77)}]],
                    "attempts":attempts,"outputs":[[1,"report.md",{"bytes":123}]]},
                "ticket":{"secret":"PRIVATE_TICKET"},"authorised_by":id_hex(0x66),
            });
            script.lock().unwrap()["gpu.order.bound"] = done(output, at);
            let answer = poll(
                &s,
                json!({"name":"job.changed","arguments":{"order":order},"cursor":cursor}),
                0,
            );
            for hidden in ["PRIVATE", "report.md", "gpu0", &id_hex(0x88), &id_hex(0x77)] {
                assert!(!answer.to_string().contains(hidden), "{hidden}: {answer}");
            }
            answer["result"].clone()
        };
        let placed = job(json!([]), 1_700_000_002_000, &Value::Null);
        assert_eq!(event(&placed)["data"]["status"], "placed");
        let next = job(
            json!([[1,{"phase":"Unconfirmed"}]]),
            1_700_000_006_000,
            &placed["cursor"],
        );
        assert_eq!(event(&next)["data"]["status"], "unconfirmed");
        assert_eq!(event(&next)["timestamp"], "2023-11-14T22:13:26.000Z");
    }
}
