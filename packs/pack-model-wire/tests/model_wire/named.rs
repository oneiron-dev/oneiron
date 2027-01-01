//! Drive the real filler entry and the reader of the exact frame it sent.

use crate::terminal::check_end;
use crate::test_slot::{message, request};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, Finished, Frame, Outcome, Price, Reported, Transport, Usage};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, PortAnswer};
use core_pack_api::{BoundEnvelope, CompiledBody, HeldAct, InnerCall, PortCall, SettingOrigin};
use pack_model_wire::forms::{
    CallKind, FailureClass, Finish, LoginHandle, Part, ReasoningKind, Role, SlotAnswer, SlotRequest, StreamEvent,
    limits_not_stated,
};
use pack_model_wire::{Wire, body, codecs};
use proofs_host::models::{Rows, call_of_a_person, encode, id};
use serde_json::Value as Json;
use serde_json::json;
use std::cell::RefCell;
use std::collections::BTreeMap;

const WIRES: [Wire; 3] = [Wire::Chat, Wire::Messages, Wire::Responses];

pub(super) struct Script {
    pub(super) held: HeldAct,
    pub(super) sent: RefCell<Vec<(PortCall, Frame)>>,
    pub(super) outcome: Option<Outcome>,
}

impl Script {
    pub(super) fn new(held: HeldAct) -> Self {
        Self { held, sent: RefCell::default(), outcome: None }
    }
}

impl CoreCalls for Script {
    fn named_outcome(&self) -> Option<Outcome> {
        self.outcome.clone()
    }

    fn call_port(&self, call: &PortCall, request: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        assert!(bound.is_none());
        self.sent.borrow_mut().push((call.clone(), Frame::read(request).unwrap()));
        PortAnswer::Held(self.held)
    }

    fn setting_origin(&self, _: &Name) -> Result<SettingOrigin, Refusal> {
        panic!("the Setting in force suffices")
    }

    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        panic!("unexpected verb")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        panic!("unexpected blob")
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        panic!("unexpected blob")
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

fn setup(wire: Wire, transport: Transport) -> (ActContext, SlotRequest) {
    let handle = LoginHandle { login: id("blue"), account: id("green") };
    let entry = Value::Map(
        [
            ("url".into(), Value::Text("https://quill.example:9443/infer/v1/".into())),
            ("transport".into(), Value::Text(transport.as_str().into())),
            ("login".into(), Value::Text(handle.login.to_hex())),
            ("account".into(), Value::Text(handle.account.to_hex())),
        ]
        .into(),
    );
    let servers = Value::Map([("ink".into(), entry)].into());
    let settings = [(wire.name("servers"), servers)].into();
    let cx = call_of_a_person(Place::whole_world(id("paper")), 1, settings);
    let kind = if wire == Wire::Embed { CallKind::Embed } else { CallKind::Generate };
    let mut r = request(kind, "sketch", "ink", codecs(wire)[0]);
    r.route.host = Some("quill.example".into());
    r.route.base_path = "/infer/v1/".into();
    r.route.login = Some(handle);
    r.messages.push(message(Role::User, "Hi"));
    if wire != Wire::Embed {
        r.params.insert("temperature".into(), "0.5".into());
        r.params.insert("max_output_tokens".into(), "77".into());
    }
    r.limits = limits_not_stated();
    r.deadline = Some(Moment(99));
    (cx, r)
}

fn serve(wire: Wire, cx: &ActContext, request: &SlotRequest, core: &Script) -> Answer {
    let input = proofs_host::frame(encode(request));
    body(wire).call(&wire.serve(), cx, &Rows::default(), &input, core).unwrap()
}

fn start(wire: Wire, cx: &ActContext, req: &SlotRequest, transport: Transport) -> (Script, Frame) {
    let core = Script::new(HeldAct(id("send")));
    let answer = serve(wire, cx, req, &core);
    assert_eq!(answer.waits_on, Some(HeldAct(id("send"))));
    let [(call, frame)]: [_; 1] = core.sent.take().try_into().unwrap();
    let expected = PortCall::new(wire.provider_port(), wire.name("provider.named_send")).until(Moment(99));
    assert_eq!(call, expected);
    let key = wire.name("servers");
    let entry = &cx.settings[&key].as_map().unwrap()["ink"];
    assert_eq!(frame.key, key);
    assert_eq!(frame.name, "ink");
    assert_eq!(frame.digest, Endpoint::parse(entry).unwrap().digest);
    assert_eq!(frame.transport, transport);
    (core, frame)
}

fn sent(wire: Wire, transport: Transport) -> Frame {
    let (cx, request) = setup(wire, transport);
    start(wire, &cx, &request, transport).1
}

#[test]
fn one_awaited_frame_uses_the_selected_entry_and_codec_controls() {
    for (wire, path) in [
        (Wire::Chat, "/infer/v1/chat/completions"),
        (Wire::Messages, "/infer/v1/messages"),
        (Wire::Responses, "/infer/v1/responses"),
    ] {
        for transport in [Transport::Json, Transport::Sse] {
            let frame = sent(wire, transport);
            let target = frame.request;
            assert_eq!(target.host, "quill.example:9443");
            assert_eq!(target.method, "POST");
            assert_eq!(target.path, path);
            assert!(target.query.is_empty() && target.look_up.is_none());
            let login = target.login.unwrap();
            assert_eq!((login.login, login.account), (id("blue"), id("green")));
            assert_eq!(login.destination.host, target.host);
            assert!(!login.destination.subdomains);
            assert!(target.headers.iter().all(|(k, _)| matches!(k.as_str(), "content-type" | "anthropic-version")));
            let json: Json = serde_json::from_slice(&target.body).unwrap();
            assert_eq!(json["model"], "sketch");
            assert_eq!(frame.quote.model, "sketch");
            assert_eq!(frame.quote.max_output_tokens, 77);
            assert_eq!(json["temperature"], 0.5);
            assert_eq!(json["stream"].as_bool().unwrap_or(false), transport == Transport::Sse);
            if wire == Wire::Responses {
                assert_eq!(json["max_output_tokens"], 77);
                assert_eq!(json["store"], false);
                assert!(json["input"].is_array());
            } else {
                assert_eq!(json["max_tokens"], 77);
                assert!(json["messages"].is_array());
            }
            if wire == Wire::Chat && transport == Transport::Sse {
                assert_eq!(json["stream_options"]["include_usage"], true);
            }
        }
    }
}

fn rejected(wire: Wire, cx: &ActContext, request: &SlotRequest) -> FailureClass {
    let core = Script::new(HeldAct(id("send")));
    let answer = serve(wire, cx, request, &core);
    assert!(core.sent.borrow().is_empty());
    let SlotAnswer::Failed(failure) = proofs_host::decode(&answer.output) else {
        panic!("expected refusal from {wire:?}")
    };
    failure.class
}

fn embedding(frame: &Frame, status: u16, reply: Json) -> Finished {
    let mut reader = body(Wire::Embed).named_reader(frame).unwrap();
    reader.head(status, &[]).unwrap();
    reader.body(reply.to_string().as_bytes()).unwrap();
    let (pieces, done) = reader.end().unwrap();
    assert!(pieces.is_empty());
    done
}

#[test]
fn wire_embed_named_server_sends_parses_vectors_and_rejects_unlisted_host() {
    let wire = Wire::Embed;
    let (cx, mut request) = setup(wire, Transport::Json);
    request.messages.push(request.messages[0].clone());
    let mut wrong = request.clone();
    wrong.route.host = Some("elsewhere.example".into());
    rejected(wire, &cx, &wrong);
    wrong = request.clone();
    wrong.route.provider = "absent".into();
    rejected(wire, &cx, &wrong);

    for codec in codecs(wire) {
        request.route.codec = (*codec).into();
        let (mut core, frame) = start(wire, &cx, &request, Transport::Json);
        assert_eq!(frame.request.host, "quill.example:9443");
        let (path, reply) = if *codec == "cohere.embed" {
            (
                "/infer/v1/embed",
                json!({
                    "embeddings":{"float":[[0.5], [1.0]]},
                    "meta":{"billed_units":{"input_tokens":4}}
                }),
            )
        } else {
            (
                "/infer/v1/embeddings",
                json!({
                    "data":[{"index":1,"embedding":[1.0]}, {"index":0,"embedding":[0.5]}],
                    "usage":{"total_tokens":4}
                }),
            )
        };
        assert_eq!(frame.request.path, path);
        if *codec == "cohere.embed" {
            let empty = embedding(&frame, 200, json!({"embeddings":{"float":[[0.5],[]]}}));
            assert!(matches!(answer(&empty), SlotAnswer::Failed(_)));
            let unmetered = embedding(&frame, 200, json!({"embeddings":{"float":[[0.5],[1.0]]}}));
            assert!(matches!(answer(&unmetered), SlotAnswer::Served { .. }));
            assert_eq!(unmetered.reported.usage, None);
        }
        let done = embedding(&frame, 200, reply);
        assert_eq!(done.reported.usage.unwrap().input_tokens, 4);
        core.outcome = Some(Outcome::Finished(done));
        let mut resumed = cx.clone();
        resumed.settings.clear();
        let output = serve(wire, &resumed, &request, &core).output;
        let SlotAnswer::Served { parts, terminal } = proofs_host::decode(&output) else {
            panic!("{codec} did not return its vectors");
        };
        assert_eq!(parts, [Part::Vector { values: vec![0.5] }, Part::Vector { values: vec![1.0] }]);
        assert_eq!(terminal.usage.unwrap().input.total, 4);
        assert!(core.sent.borrow().is_empty());
    }
}

#[test]
fn a_named_embedding_requires_one_json_request() {
    let wire = Wire::Embed;
    let (cx, mut request) = setup(wire, Transport::Json);
    request.route.codec = "infinity.embed".into();
    let (sse, _) = setup(wire, Transport::Sse);
    rejected(wire, &sse, &request);
    request.messages[0].parts.push(Part::Audio { media_type: "audio/wav".into(), data: "AQID".into() });
    assert_eq!(rejected(wire, &cx, &request), FailureClass::InvalidRequest);
}

#[test]
fn named_embeddings_require_success_and_a_complete_finite_batch_of_the_requested_width() {
    let wire = Wire::Embed;
    let (cx, mut request) = setup(wire, Transport::Json);
    request.params = BTreeMap::from([("dimensions".into(), "1".into())]);
    request.messages.push(request.messages[0].clone());
    let (_, mut frame) = start(wire, &cx, &request, Transport::Json);
    let batch = |second: Json| {
        json!({"data":[
            {"index":0,"embedding":[1]}, {"index":1,"embedding":second}
        ]})
    };
    for (status, reply) in [
        (401, batch(json!([1]))),
        (200, json!({"data":[{"index":0,"embedding":[1]}]})),
        (200, json!({"data":[{"index":0,"embedding":[1]},{"index":0,"embedding":[2]}]})),
        (200, batch(json!([]))),
        (200, batch(json!([1e100]))),
        (200, batch(json!([2, 3]))),
        (200, json!({"data":[{"index":0,"embedding":[1,2]},{"index":1,"embedding":[2,3]}]})),
    ] {
        let done = embedding(&frame, status, reply);
        assert!(matches!(answer(&done), SlotAnswer::Failed(_)));
    }
    frame.transport = Transport::Sse;
    assert!(body(wire).named_reader(&frame).is_none());
}

#[test]
fn no_send_with_wrong_pins_missing_capability_or_raw_overrides() {
    for wire in WIRES {
        let (cx, request) = setup(wire, Transport::Sse);
        let edits: &[fn(&mut SlotRequest)] = &[
            |r| r.route.base_path.push('/'),
            |r| r.route.login.as_mut().unwrap().account = id("red"),
            |r| r.route.provider = "not-in-map".into(),
            |r| r.route.host = Some("other.example".into()),
            |r| r.route.codec = "wrong".into(),
            |r| r.limits.streaming = false,
        ];
        for edit in edits {
            let mut wrong = request.clone();
            edit(&mut wrong);
            rejected(wire, &cx, &wrong);
        }
        for key in ["stream", "host", "Authorization", "x-api-key", "account"] {
            let mut raw = request.clone();
            raw.params.insert(key.into(), "true".into());
            rejected(wire, &cx, &raw);
            raw.params.remove(key);
            raw.provider_options.insert("openai".into(), json!({(key): true}).to_string());
            rejected(wire, &cx, &raw);
        }
    }
}

fn read(wire: Wire, transport: Transport, status: u16, bytes: &[u8], width: usize) -> (Vec<StreamEvent>, Finished) {
    let frame = sent(wire, transport);
    let mut reader = body(wire).named_reader(&frame).unwrap();
    let kind = if transport == Transport::Sse && status == 200 { "text/event-stream" } else { "application/json" };
    let mut pieces = reader.head(status, &[("content-type".into(), kind.into())]).unwrap();
    for chunk in bytes.chunks(width) {
        pieces.extend(reader.body(chunk).unwrap());
    }
    let (last, finished) = reader.end().unwrap();
    if transport == Transport::Sse && matches!(answer(&finished), SlotAnswer::Served { .. }) {
        assert!(!pieces.is_empty(), "live events before end");
    }
    pieces.extend(last);
    let events = pieces.into_iter().map(|p| postcard::from_bytes(&p.event).unwrap()).collect();
    (events, finished)
}

fn answer(done: &Finished) -> SlotAnswer {
    let (answer, tail) = postcard::take_from_bytes(&done.answer).unwrap();
    assert!(tail.is_empty());
    answer
}

fn sse(json: Json) -> String {
    let name = json["type"].as_str().map(|kind| format!("event: {kind}\r\n")).unwrap_or_default();
    format!("{name}data: {json}\r\n\r\n")
}

fn replies(wire: Wire, n: u64, price: Json) -> (Json, String) {
    match wire {
        Wire::Chat => {
            let usage = json!({
                "prompt_tokens": n+5, "prompt_tokens_details":{"cached_tokens":2},
                "completion_tokens": n+3, "completion_tokens_details":{"reasoning_tokens":3}
            });
            let message = json!({"role":"assistant", "content":"hé", "reasoning_content":"plan"});
            let whole = json!({
                "choices": [{"message": message, "finish_reason": "length"}],
                "usage": usage, "price": price
            });
            let stream = [
                sse(json!({"choices":[{"delta":{"reasoning_content":"plan"}}]})),
                sse(json!({"choices":[{"delta":{"content":"hé"}}]})),
                sse(json!({"choices":[{"delta":{},"finish_reason":"length"}]})),
                sse(json!({"choices":[],"usage":{"completion_tokens":1}})),
                sse(json!({"choices":[],"usage":usage,"price":price})),
                "data: [DONE]\n\n".into(),
            ]
            .concat();
            (whole, stream)
        }
        Wire::Messages => {
            let mut usage = json!({
                "input_tokens": n, "cache_read_input_tokens": 2,
                "cache_creation_input_tokens": 3, "output_tokens": 0
            });
            let start = sse(json!({
                "type": "message_start",
                "message": {"role": "assistant", "content": [], "usage": usage}
            }));
            usage["output_tokens"] = (n + 3).into();
            let whole = json!({
                "type": "message", "role": "assistant",
                "content": [{"type": "text", "text": "hé"}],
                "stop_reason": "max_tokens", "usage": usage, "price": price
            });
            let stream = [
                start,
                sse(json!({
                    "type": "content_block_start", "index": 0,
                    "content_block": {"type": "text", "text": ""}
                })),
                sse(json!({
                    "type": "content_block_delta", "index": 0,
                    "delta": {"type": "text_delta", "text": "hé"}
                })),
                sse(json!({"type": "content_block_stop", "index": 0})),
                sse(json!({
                    "type": "message_delta", "delta": {"stop_reason": "max_tokens"},
                    "usage": {"output_tokens": n+3}, "price": price
                })),
                sse(json!({"type": "ping"})),
                sse(json!({"type": "message_stop"})),
            ]
            .concat();
            (whole, stream)
        }
        Wire::Responses => {
            let whole = json!({
                "status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"},
                "output": [{
                    "type": "message", "role": "assistant",
                    "content": [{"type": "output_text", "text": "hé"}]
                }],
                "usage": {
                    "input_tokens": n+5, "input_tokens_details": {"cached_tokens": 2},
                    "output_tokens": n+3, "output_tokens_details": {"reasoning_tokens": 3}
                },
                "price": price
            });
            let stream = [
                sse(json!({"type": "response.created", "response": {"status": "in_progress"}})),
                sse(json!({
                    "type": "response.output_text.delta",
                    "output_index": 0, "content_index": 0, "delta": "hé"
                })),
                sse(json!({"type": "response.incomplete", "response": whole})),
            ]
            .concat();
            (whole, stream)
        }
        _ => panic!("not a named wire"),
    }
}

fn compare(wire: Wire, n: u64, width: usize, amount: Option<u64>) {
    let price = amount.map(|amount| Price { amount, unit: Name::new("test.credit") });
    let (whole, stream) = replies(wire, n, json!(price));
    let (_, plain) = read(wire, Transport::Json, 200, whole.to_string().as_bytes(), width);
    let (events, live) = read(wire, Transport::Sse, 200, stream.as_bytes(), width);
    assert_eq!(live, plain);
    let SlotAnswer::Served { parts, terminal } = answer(&live) else { panic!("failed: {events:?}") };
    let u = terminal.usage.unwrap();
    assert_eq!(terminal.finish, Finish::Length);
    assert_eq!(live.reported.price, price);
    assert_eq!((u.input.total, u.output.total), (n + 5, n + 3));
    assert_eq!(
        live.reported.usage,
        Some(Usage {
            input_tokens: u.input.total,
            output_tokens: u.output.total,
            cache_read_tokens: u.input.cache_read,
            cache_write_tokens: u.input.cache_write,
            reasoning_tokens: u.output.reasoning,
        })
    );
    assert!(matches!(parts.first(), Some(Part::Text { text, .. }) if text == "hé"));
    if wire == Wire::Chat {
        let first =
            events.iter().find(|e| matches!(e, StreamEvent::TextDelta { .. } | StreamEvent::ReasoningDelta { .. }));
        assert!(matches!(first, Some(StreamEvent::ReasoningDelta { .. })));
    }
    check_end(&events, parts, terminal);
}

proptest::proptest! {
    #[test]
    fn streaming_and_json_agree_across_chunk_boundaries(
        n in 0u64..64, width in 1usize..65, amount in proptest::option::of(0u64..1_000_000)
    ) {
        for wire in WIRES {
            compare(wire, n, width, amount);
        }
    }
}

#[test]
fn zero_is_a_report_and_fractions_are_not_rounded() {
    for wire in WIRES {
        compare(wire, 0, 1, Some(0));
        let (whole, stream) = replies(wire, 1, json!({"amount":1.9,"unit":"test.credit"}));
        let (_, a) = read(wire, Transport::Json, 200, whole.to_string().as_bytes(), 5);
        let (_, b) = read(wire, Transport::Sse, 200, stream.as_bytes(), 5);
        assert_eq!(a.reported.price, None);
        assert_eq!(b.reported.price, None);
    }
}

#[test]
fn auth_error_keeps_price_but_has_no_terminal_counts() {
    for wire in WIRES {
        for amount in [0, 13] {
            let price = Price { amount, unit: Name::new("test.credit") };
            let json = json!({"error":{"type":"authentication_error"}, "price":price});
            let (_, done) = read(wire, Transport::Json, 401, json.to_string().as_bytes(), 7);
            assert!(matches!(answer(&done), SlotAnswer::Failed(f) if f.class == FailureClass::Auth));
            assert_eq!(done.reported, Reported { usage: None, price: Some(price) });
        }
    }
}

#[test]
fn reentry_checks_the_kept_outcome_before_the_changed_map_or_deadline() {
    for wire in WIRES {
        let (mut cx, request) = setup(wire, Transport::Json);
        let (whole, _) = replies(wire, 7, Json::Null);
        let (_, finished) = read(wire, Transport::Json, 200, whole.to_string().as_bytes(), 8);
        cx.settings.clear();
        cx.at = Moment(150);
        let mut core = Script::new(HeldAct(id("send")));
        core.outcome = Some(Outcome::Finished(finished.clone()));
        assert_eq!(serve(wire, &cx, &request, &core).output, finished.answer);
        core.outcome = Some(Outcome::Unknown);
        let output = serve(wire, &cx, &request, &core).output;
        assert!(matches!(postcard::from_bytes(&output),
                Ok(SlotAnswer::Failed(f)) if f.class == FailureClass::CutAfterSend));
        assert!(core.sent.borrow().is_empty());
    }
}

fn stream_failure(wire: Wire, stream: &str, expected: FailureClass) {
    let (events, done) = read(wire, Transport::Sse, 200, stream.as_bytes(), 3);
    assert!(matches!(answer(&done), SlotAnswer::Failed(f) if f.class == expected), "{wire:?}: {events:?}");
    assert!(matches!(events.last(), Some(StreamEvent::Failed(f)) if f.class == expected));
    assert!(!events.iter().any(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::ToolCallEnd { .. })));
    assert_eq!(done.reported.usage, None);
}

#[test]
fn only_an_early_provider_error_keeps_its_quota_class() {
    let quota = sse(json!({"type":"error","error":{"type":"billing_error","code":"insufficient_quota"}}));
    for wire in WIRES {
        stream_failure(wire, &quota, FailureClass::QuotaSpent);
        let (_, stream) = replies(wire, 1, Json::Null);
        let end = match wire {
            Wire::Chat => "data: [DONE]",
            Wire::Messages => "event: message_stop",
            _ => "event: response.incomplete",
        };
        let (prefix, suffix) = stream.split_at(stream.find(end).unwrap());
        stream_failure(wire, prefix, FailureClass::CutAfterSend);
        for invalid in [&quota, "data: {\n\n", "data: 42\n\n"] {
            stream_failure(wire, &format!("{prefix}{invalid}{suffix}"), FailureClass::CutAfterSend);
        }
        stream_failure(wire, &format!("{stream}{quota}"), FailureClass::CutAfterSend);
        if wire != Wire::Chat {
            let injected = format!("{prefix}data: [DONE]\n\n{suffix}");
            stream_failure(wire, &injected, FailureClass::CutAfterSend);
            let conflict = stream.replace(end, "event: error");
            stream_failure(wire, &conflict, FailureClass::CutAfterSend);
        }
    }
}

#[test]
fn every_snapshot_must_agree_not_just_the_last_one() {
    let first = sse(json!({"choices":[{"index":0,"delta":{"content":"seen"}}]}));
    let snapshot = |text| {
        sse(json!({"choices":[{
            "index":0, "message":{"role":"assistant","content":text}, "finish_reason":"stop"
        }]}))
    };
    let right = snapshot("seen");
    let wrong = snapshot("not seen");
    let good = format!("{first}{right}data: [DONE]\n\n");
    let (_, done) = read(Wire::Chat, Transport::Sse, 200, good.as_bytes(), 5);
    assert!(matches!(answer(&done), SlotAnswer::Served { .. }));
    assert_eq!(done.reported, Reported::default());
    let bad = format!("{first}{wrong}{right}data: [DONE]\n\n");
    stream_failure(Wire::Chat, &bad, FailureClass::CutAfterSend);
    let (_, stream) = replies(Wire::Responses, 4, Json::Null);
    let bad = stream.replacen("hé", "different", 1);
    stream_failure(Wire::Responses, &bad, FailureClass::CutAfterSend);
}

#[test]
fn no_tool_end_from_partial_json_or_a_missing_terminator() {
    let start = sse(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"type":"function","id":"c",
        "function":{"name":"lookup","arguments":"{"}}]}}]}));
    let end = sse(json!({"choices":[{"finish_reason":"tool_calls"}]}));
    let rest = sse(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]}}]}));
    stream_failure(Wire::Chat, &format!("{start}{end}data: [DONE]\n\n"), FailureClass::CutAfterSend);
    stream_failure(Wire::Chat, &format!("{start}{rest}{end}"), FailureClass::CutAfterSend);
    let valid = format!("{start}{rest}{end}data: [DONE]\n\n");
    let (events, _) = read(Wire::Chat, Transport::Sse, 200, valid.as_bytes(), 3);
    assert!(matches!(events.last(), Some(StreamEvent::Done { .. })));
    assert!(events.iter().any(|e| matches!(e, StreamEvent::ToolCallEnd { input, .. } if input == "{}")));
}

#[test]
fn responses_sse_accepts_tool_reasoning_and_annotation_lifecycle_events() {
    let price = Price { amount: 4, unit: Name::new("test.credit") };
    let stream = |id: &str, middle: Vec<Json>, output: Json, counts: [u64; 4]| {
        let [input, cached, generated, reasoning] = counts;
        let start = json!({"id": id, "object": "response", "model": "sketch",
            "status": "in_progress", "output": []});
        let mut complete = start.clone();
        complete["status"] = json!("completed");
        complete["output"] = output;
        complete["price"] = json!(price);
        complete["usage"] = json!({
            "input_tokens": input, "input_tokens_details": {"cached_tokens": cached},
            "output_tokens": generated, "output_tokens_details": {"reasoning_tokens": reasoning},
            "total_tokens": input + generated
        });
        let mut records = vec![
            json!({"type": "response.created", "response": start}),
            json!({"type": "response.in_progress", "response": start}),
        ];
        records.extend(middle);
        records.push(json!({"type": "response.completed", "response": complete}));
        records
            .into_iter()
            .enumerate()
            .map(|(seq, mut event)| {
                event["sequence_number"] = json!(seq);
                sse(event)
            })
            .collect::<String>()
    };
    let check = |text: &str, width, finish, expected: Vec<Part>, counts: [u64; 4]| {
        let (events, done) = read(Wire::Responses, Transport::Sse, 200, text.as_bytes(), width);
        let SlotAnswer::Served { parts, terminal } = answer(&done) else {
            panic!("failed at width {width}: {events:?}");
        };
        let [input_tokens, cache_read_tokens, output_tokens, reasoning_tokens] = counts;
        assert_eq!(
            done.reported,
            Reported {
                price: Some(price.clone()),
                usage: Some(Usage {
                    input_tokens,
                    cache_read_tokens,
                    cache_write_tokens: 0,
                    output_tokens,
                    reasoning_tokens
                }),
            }
        );
        assert_eq!(terminal.finish, finish);
        assert_eq!(parts, expected);
        check_end(&events, parts, terminal);
        events
    };
    let args = r#"{"q":"book"}"#;
    let mut tool = json!({"id":"fc_1","type":"function_call","status":"in_progress",
        "call_id":"call_1","name":"lookup","arguments":""});
    let mut frames = vec![json!({"type":"response.output_item.added","output_index":0,"item":tool})];
    for delta in [r#"{"q":"#, r#""book"}"#] {
        frames.push(json!({"type":"response.function_call_arguments.delta",
            "output_index":0, "item_id":"fc_1", "delta":delta}));
    }
    frames.push(json!({"type":"response.function_call_arguments.done",
        "output_index":0, "item_id":"fc_1", "name":"lookup", "arguments":args}));
    tool["status"] = json!("completed");
    tool["arguments"] = json!(args);
    frames.push(json!({"type":"response.output_item.done", "output_index":0, "item":tool}));
    let tools = stream("resp_1", frames, json!([tool]), [11, 3, 7, 0]);
    for width in [1, 17] {
        let part =
            Part::ToolCall { call_id: "call_1".into(), name: "lookup".into(), input: args.into(), signature: None };
        let events = check(&tools, width, Finish::ToolCalls, vec![part], [11, 3, 7, 0]);
        let mut deltas = String::new();
        let (mut starts, mut ends) = (0, 0);
        for e in events {
            match e {
                StreamEvent::ToolCallStart { call_id, name, .. } => {
                    assert_eq!((call_id.as_str(), name.as_str()), ("call_1", "lookup"));
                    starts += 1;
                }
                StreamEvent::ToolCallDelta { input_fragment, .. } => {
                    assert_eq!((starts, ends), (1, 0));
                    deltas.push_str(&input_fragment);
                }
                StreamEvent::ToolCallEnd { call_id, name, input, .. } => {
                    assert_eq!((call_id.as_str(), name.as_str(), input.as_str()), ("call_1", "lookup", args));
                    ends += 1;
                }
                _ => {}
            }
        }
        assert_eq!((starts, ends, deltas.as_str()), (1, 1, args));
    }

    let note = json!({"type":"url_citation", "url":"https://example.com", "title":"Example",
        "start_index":0, "end_index":6});
    let summary = json!({"type":"summary_text", "text":"plan steps"});
    let detail = json!({"type":"reasoning_text", "text":"check details"});
    let cited = json!({"type":"output_text", "text":"answer cited", "annotations":[note]});
    let reason = json!({"id":"rs_1", "type":"reasoning", "summary":[summary], "content":[detail]});
    let message = json!({"id":"msg_1", "type":"message", "role":"assistant",
        "status":"completed", "content":[cited]});
    let item = |index, kind: &str, value: Json| {
        json!({
            "type": format!("response.output_item.{kind}"), "output_index":index, "item":value
        })
    };
    let part = |id: &str, index, field: &str| {
        let mut header = json!({"item_id":id, "output_index":index});
        header[field] = json!(0);
        move |kind: &str, data: Json| {
            let mut frame = header.clone();
            frame["type"] = json!(format!("response.{kind}"));
            frame.as_object_mut().unwrap().extend(data.as_object().unwrap().clone());
            frame
        }
    };
    let plan = part("rs_1", 0, "summary_index");
    let full = part("rs_1", 0, "content_index");
    let output = part("msg_1", 1, "content_index");
    let frames = vec![
        item(0, "added", json!({"id":"rs_1", "type":"reasoning", "summary":[], "content":[]})),
        plan("reasoning_summary_part.added", json!({"part":{"type":"summary_text", "text":""}})),
        plan("reasoning_summary_text.delta", json!({"delta":"plan "})),
        plan("reasoning_summary_text.delta", json!({"delta":"steps"})),
        plan("reasoning_summary_text.done", json!({"text":"plan steps"})),
        plan("reasoning_summary_part.done", json!({"part":summary})),
        full("content_part.added", json!({"part":{"type":"reasoning_text", "text":""}})),
        full("reasoning_text.delta", json!({"delta":"check "})),
        full("reasoning_text.delta", json!({"delta":"details"})),
        full("reasoning_text.done", json!({"text":"check details"})),
        full("content_part.done", json!({"part":detail})),
        item(0, "done", reason.clone()),
        item(
            1,
            "added",
            json!({"id":"msg_1", "type":"message", "role":"assistant",
            "status":"in_progress", "content":[]}),
        ),
        output("content_part.added", json!({"part":{"type":"output_text", "text":"", "annotations":[]}})),
        output("output_text.delta", json!({"delta":"answer "})),
        output("output_text.delta", json!({"delta":"cited"})),
        output("output_text.annotation.added", json!({"annotation_index":0, "annotation":note})),
        output("output_text.done", json!({"text":"answer cited"})),
        output("content_part.done", json!({"part":cited})),
        item(1, "done", message.clone()),
    ];
    let text = stream("resp_2", frames, json!([reason, message]), [15, 4, 12, 5]);
    for width in [1, 19] {
        let reasoning = |text: &str, kind| Part::Reasoning { text: text.into(), kind, signature: None, data: None };
        let parts = vec![
            reasoning("plan steps", ReasoningKind::Summary),
            reasoning("check details", ReasoningKind::Full),
            Part::Text { text: "answer cited".into(), signature: None },
        ];
        let events = check(&text, width, Finish::Stop, parts, [15, 4, 12, 5]);
        let (mut reasoning, mut answer) = (String::new(), String::new());
        for e in events {
            match e {
                StreamEvent::ReasoningDelta { text, .. } => reasoning.push_str(&text),
                StreamEvent::TextDelta { text, .. } => answer.push_str(&text),
                _ => {}
            }
        }
        assert_eq!(reasoning, "plan stepscheck details");
        assert_eq!(answer, "answer cited");
    }
}

#[test]
fn a_malformed_lifecycle_after_visible_text_must_not_complete_the_response() {
    let prefix = sse(json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"ok"}));
    let end = sse(json!({"type":"response.completed","response":{"status":"completed",
        "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}]}}));
    let bad =
        |event| stream_failure(Wire::Responses, &format!("{prefix}{}{end}", sse(event)), FailureClass::CutAfterSend);
    bad(json!({"type":"response.not_a_real_event","output_index":0}));
    for (kind, field, wrong) in [
        ("function_call_arguments.done", "arguments", json!(7)),
        ("reasoning_summary_part.added", "part", json!("bad")),
        ("reasoning_summary_text.done", "text", json!(9)),
        ("reasoning_summary_part.done", "part", json!([])),
        ("reasoning_text.done", "text", json!({})),
        ("output_text.annotation.added", "annotation", json!("bad")),
    ] {
        let mut event = json!({"type":format!("response.{kind}"),"output_index":0});
        bad(event.clone());
        event[field] = wrong;
        bad(event);
    }
}
