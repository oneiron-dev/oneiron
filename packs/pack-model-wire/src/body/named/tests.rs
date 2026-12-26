//! Drive the real filler entry and the reader of the exact frame it sent.

use super::*;
use crate::body;
use crate::body::codecs;
use crate::forms::{CallKind, Finish, LoginHandle, ReasoningKind, Role, limits_not_stated};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::{
    ActInput, BoundEnvelope, CompiledBody, HeldAct, InnerCall, PortCall, SettingOrigin,
};
use serde_json::json;
use std::cell::RefCell;
use std::collections::BTreeMap;

const WIRES: [Wire; 3] = [Wire::Chat, Wire::Messages, Wire::Responses];

fn id(label: &str) -> Id {
    Id::of(Purpose::new("model-wire.tests"), &[label.as_bytes()])
}

#[derive(Default)]
struct Script {
    sent: RefCell<Vec<(PortCall, Frame)>>,
    outcome: Option<Outcome>,
}

impl CoreCalls for Script {
    fn named_outcome(&self) -> Option<Outcome> {
        self.outcome.clone()
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        assert!(bound.is_none());
        self.sent
            .borrow_mut()
            .push((call.clone(), Frame::read(request).unwrap()));
        PortAnswer::Held(HeldAct(id("send")))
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
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        panic!("unexpected blob")
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

impl View for Script {
    fn get(&self, _: &RowKey) -> Option<Row> {
        None
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

fn setup(wire: Wire, transport: Transport) -> (ActContext, SlotRequest) {
    let handle = LoginHandle {
        login: id("blue"),
        account: id("green"),
    };
    let entry = Value::Map(BTreeMap::from([
        (
            "url".into(),
            Value::Text("https://quill.example:9443/infer/v1/".into()),
        ),
        ("transport".into(), Value::Text(transport.as_str().into())),
        ("login".into(), Value::Text(handle.login.to_hex())),
        ("account".into(), Value::Text(handle.account.to_hex())),
    ]));
    let servers = Value::Map(BTreeMap::from([("ink".into(), entry)]));
    let who = Holder {
        kind: HolderKind::Person,
        id: id("reader"),
    };
    let cx = ActContext {
        actor: who,
        for_whom: who,
        place: Place::whole_world(id("paper")),
        settings: BTreeMap::from([(wire.name("servers"), servers)]),
        at: Moment(1),
        act: id("serve"),
        scope: ScopeValue::nothing(who.id, Moment(1)),
    };
    let request = SlotRequest {
        kind: CallKind::Generate,
        model: "sketch".into(),
        route: Route {
            provider: "ink".into(),
            codec: codecs(wire)[0].into(),
            host: Some("quill.example".into()),
            base_path: "/infer/v1/".into(),
            login: Some(handle),
        },
        messages: vec![Message {
            role: Role::User,
            parts: vec![Part::Text {
                text: "Hi".into(),
                signature: None,
            }],
        }],
        tools: Vec::new(),
        params: BTreeMap::from([
            ("temperature".into(), "0.5".into()),
            ("max_output_tokens".into(), "77".into()),
        ]),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline: Some(Moment(99)),
        limits: limits_not_stated(),
        voice: None,
        raw_controls: Vec::new(),
    };
    (cx, request)
}

fn serve(wire: Wire, cx: &ActContext, request: &SlotRequest, core: &Script) -> Answer {
    let input = ActInput {
        args: postcard::to_allocvec(request).unwrap(),
        ..ActInput::default()
    };
    body(wire)
        .call(
            &wire.serve(),
            cx,
            core,
            &postcard::to_allocvec(&input).unwrap(),
            core,
        )
        .unwrap()
}

fn sent(wire: Wire, transport: Transport) -> Frame {
    let (cx, request) = setup(wire, transport);
    let core = Script::default();
    let answer = serve(wire, &cx, &request, &core);
    assert_eq!(answer.waits_on, Some(HeldAct(id("send"))));
    let calls = core.sent.into_inner();
    assert_eq!(calls.len(), 1);
    let (call, frame) = calls.into_iter().next().unwrap();
    let expected =
        PortCall::new(wire.provider_port(), wire.name("provider.named_send")).until(Moment(99));
    assert_eq!(call, expected);
    let key = wire.name("servers");
    let entry = &cx.settings[&key].as_map().unwrap()["ink"];
    assert_eq!(frame.key, key);
    assert_eq!(frame.name, "ink");
    assert_eq!(frame.digest, Endpoint::parse(entry).unwrap().digest);
    assert_eq!(frame.transport, transport);
    frame
}

#[test]
fn one_awaited_frame_uses_the_selected_entry_and_codec_controls() {
    for wire in WIRES {
        for transport in [Transport::Json, Transport::Sse] {
            let frame = sent(wire, transport);
            let target = frame.request;
            assert_eq!(target.host, "quill.example:9443");
            assert_eq!(target.method, "POST");
            assert_eq!(
                target.path,
                format!("/infer/v1{}", generation_path(wire).unwrap())
            );
            assert!(target.query.is_empty() && target.look_up.is_none());
            let login = target.login.unwrap();
            assert_eq!((login.login, login.account), (id("blue"), id("green")));
            assert_eq!(login.destination.host, target.host);
            assert!(!login.destination.subdomains);
            assert!(
                target
                    .headers
                    .iter()
                    .all(|(k, _)| matches!(k.as_str(), "content-type" | "anthropic-version"))
            );
            let json: Json = serde_json::from_slice(&target.body).unwrap();
            assert_eq!(json["model"], "sketch");
            assert_eq!(frame.quote.model, "sketch");
            assert_eq!(frame.quote.max_output_tokens, 77);
            assert_eq!(json["temperature"], 0.5);
            assert_eq!(
                json["stream"].as_bool().unwrap_or(false),
                transport == Transport::Sse
            );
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

fn rejected(wire: Wire, cx: &ActContext, request: &SlotRequest) {
    let core = Script::default();
    let answer = serve(wire, cx, request, &core);
    assert!(core.sent.borrow().is_empty());
    assert!(matches!(
        postcard::from_bytes(&answer.output),
        Ok(SlotAnswer::Failed(_))
    ));
}

#[test]
fn wire_embed_named_server_sends_parses_vectors_and_rejects_unlisted_host() {
    let wire = Wire::Embed;
    let (cx, mut request) = setup(wire, Transport::Json);
    request.kind = CallKind::Embed;
    request.params.clear();
    request.messages.push(request.messages[0].clone());
    let mut wrong = request.clone();
    wrong.route.host = Some("elsewhere.example".into());
    rejected(wire, &cx, &wrong);
    wrong = request.clone();
    wrong.route.provider = "absent".into();
    rejected(wire, &cx, &wrong);

    let filler = body(wire);
    for codec in codecs(wire) {
        request.route.codec = (*codec).into();
        let mut core = Script::default();
        let waiting = serve(wire, &cx, &request, &core);
        assert_eq!(waiting.waits_on, Some(HeldAct(id("send"))));
        let [(call, frame)]: [_; 1] = core.sent.take().try_into().unwrap();
        assert_eq!(call.operation, wire.name("provider.named_send"));
        assert_eq!(frame.key, wire.name("servers"));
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
        let mut reader = filler.named_reader(&frame).unwrap();
        reader.head(200, &[]).unwrap();
        reader.body(reply.to_string().as_bytes()).unwrap();
        let (pieces, done) = reader.end().unwrap();
        assert!(pieces.is_empty());
        assert_eq!(done.reported.usage.unwrap().input_tokens, 4);
        core.outcome = Some(Outcome::Finished(done));
        let mut resumed = cx.clone();
        resumed.settings.clear();
        let output = serve(wire, &resumed, &request, &core).output;
        let SlotAnswer::Served { parts, terminal } = proofs_host::decode(&output) else {
            panic!("{codec} did not return its vectors");
        };
        assert_eq!(
            parts,
            [
                Part::Vector { values: vec![0.5] },
                Part::Vector { values: vec![1.0] }
            ]
        );
        assert_eq!(terminal.usage.unwrap().input.total, 4);
        assert!(core.sent.borrow().is_empty());
    }
}

#[test]
fn a_named_embedding_requires_one_json_request() {
    let wire = Wire::Embed;
    let (cx, mut request) = setup(wire, Transport::Json);
    request.kind = CallKind::Embed;
    request.route.codec = "infinity.embed".into();
    request.params.clear();
    let (sse, _) = setup(wire, Transport::Sse);
    rejected(wire, &sse, &request);
    request.messages[0].parts.push(Part::Audio {
        media_type: "audio/wav".into(),
        data: "AQID".into(),
    });
    let core = Script::default();
    let output = serve(wire, &cx, &request, &core).output;
    let SlotAnswer::Failed(failure) = proofs_host::decode(&output) else {
        panic!("one named frame cannot carry two requests");
    };
    assert_eq!(failure.class, FailureClass::InvalidRequest);
    assert!(core.sent.borrow().is_empty());
}

#[test]
fn named_embeddings_require_success_and_a_complete_finite_batch_of_the_requested_width() {
    let wire = Wire::Embed;
    let (cx, mut request) = setup(wire, Transport::Json);
    request.kind = CallKind::Embed;
    request.params = BTreeMap::from([("dimensions".into(), "1".into())]);
    request.messages.push(request.messages[0].clone());
    let core = Script::default();
    serve(wire, &cx, &request, &core);
    let (_, mut frame) = core.sent.take().pop().unwrap();
    let filler = body(wire);
    let batch = |second: Json| {
        json!({"data":[
            {"index":0,"embedding":[1]}, {"index":1,"embedding":second}
        ]})
    };
    for (status, reply) in [
        (401, batch(json!([1]))),
        (200, json!({"data":[{"index":0,"embedding":[1]}]})),
        (200, batch(json!([]))),
        (200, batch(json!([1e100]))),
        (200, batch(json!([2, 3]))),
        (
            200,
            json!({"data":[{"index":0,"embedding":[1,2]},{"index":1,"embedding":[2,3]}]}),
        ),
    ] {
        let mut reader = filler.named_reader(&frame).unwrap();
        reader.head(status, &[]).unwrap();
        reader.body(reply.to_string().as_bytes()).unwrap();
        assert!(matches!(
            answer(&reader.end().unwrap().1),
            SlotAnswer::Failed(_)
        ));
    }
    frame.transport = Transport::Sse;
    assert!(filler.named_reader(&frame).is_none());
}

#[test]
fn no_send_with_wrong_pins_missing_capability_or_raw_overrides() {
    for wire in WIRES {
        let (cx, request) = setup(wire, Transport::Sse);
        let mut wrong = request.clone();
        wrong.route.base_path.push('/');
        rejected(wire, &cx, &wrong);
        wrong = request.clone();
        wrong.route.login.as_mut().unwrap().account = id("red");
        rejected(wire, &cx, &wrong);
        wrong = request.clone();
        wrong.route.provider = "not-in-map".into();
        rejected(wire, &cx, &wrong);
        wrong = request.clone();
        wrong.route.host = Some("other.example".into());
        rejected(wire, &cx, &wrong);
        wrong = request.clone();
        wrong.route.codec = "wrong".into();
        rejected(wire, &cx, &wrong);
        wrong = request.clone();
        wrong.limits.streaming = false;
        rejected(wire, &cx, &wrong);
        for key in ["stream", "host", "Authorization", "x-api-key", "account"] {
            let mut raw = request.clone();
            raw.params.insert(key.into(), "true".into());
            rejected(wire, &cx, &raw);
            raw.params.remove(key);
            raw.provider_options
                .insert("openai".into(), json!({(key): true}).to_string());
            rejected(wire, &cx, &raw);
        }
    }
}

fn read(
    wire: Wire,
    transport: Transport,
    status: u16,
    bytes: &[u8],
    width: usize,
) -> (Vec<StreamEvent>, Finished) {
    let frame = sent(wire, transport);
    let mut reader = body(wire).named_reader(&frame).unwrap();
    let kind = if transport == Transport::Sse && status == 200 {
        "text/event-stream"
    } else {
        "application/json"
    };
    let mut pieces = reader
        .head(status, &[("content-type".into(), kind.into())])
        .unwrap();
    for chunk in bytes.chunks(width) {
        pieces.extend(reader.body(chunk).unwrap());
    }
    let (last, finished) = reader.end().unwrap();
    if transport == Transport::Sse && matches!(answer(&finished), SlotAnswer::Served { .. }) {
        assert!(!pieces.is_empty(), "live events before end");
    }
    pieces.extend(last);
    let events = pieces
        .into_iter()
        .map(|p| postcard::from_bytes(&p.event).unwrap())
        .collect();
    (events, finished)
}

fn answer(done: &Finished) -> SlotAnswer {
    let (answer, tail) = postcard::take_from_bytes(&done.answer).unwrap();
    assert!(tail.is_empty());
    answer
}

fn sse(json: Json) -> String {
    let name = json["type"]
        .as_str()
        .map(|kind| format!("event: {kind}\r\n"))
        .unwrap_or_default();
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
    let price = amount.map(|amount| Price {
        amount,
        unit: Name::new("test.credit"),
    });
    let (whole, stream) = replies(wire, n, json!(price));
    let (_, plain) = read(
        wire,
        Transport::Json,
        200,
        whole.to_string().as_bytes(),
        width,
    );
    let (events, live) = read(wire, Transport::Sse, 200, stream.as_bytes(), width);
    assert_eq!(live, plain);
    let SlotAnswer::Served { parts, terminal } = answer(&live) else {
        panic!("failed: {events:?}")
    };
    let u = terminal.usage.unwrap();
    assert_eq!(terminal.finish, Finish::Length);
    assert_eq!(live.reported.price, price);
    let counts = live.reported.usage.unwrap();
    assert_eq!(counts.input_tokens, n + 5);
    assert_eq!(counts.output_tokens, n + 3);
    assert_eq!(counts.input_tokens, u.input.total);
    assert_eq!(counts.cache_read_tokens, u.input.cache_read);
    assert_eq!(counts.cache_write_tokens, u.input.cache_write);
    assert_eq!(counts.output_tokens, u.output.total);
    assert_eq!(counts.reasoning_tokens, u.output.reasoning);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, StreamEvent::Done { .. }))
            .count(),
        1
    );
    assert!(matches!(parts.first(), Some(Part::Text { text, .. }) if text == "hé"));
    if wire == Wire::Chat {
        let first = events.iter().find(|e| {
            matches!(
                e,
                StreamEvent::TextDelta { .. } | StreamEvent::ReasoningDelta { .. }
            )
        });
        assert!(matches!(first, Some(StreamEvent::ReasoningDelta { .. })));
    }
    let message = Message {
        role: Role::Assistant,
        parts,
    };
    assert_eq!(
        events.last(),
        Some(&StreamEvent::Done { message, terminal })
    );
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
            let price = Price {
                amount,
                unit: Name::new("test.credit"),
            };
            let json = json!({"error":{"type":"authentication_error"}, "price":price});
            let (_, done) = read(wire, Transport::Json, 401, json.to_string().as_bytes(), 7);
            assert!(
                matches!(answer(&done), SlotAnswer::Failed(f) if f.class == FailureClass::Auth)
            );
            assert_eq!(
                done.reported,
                Reported {
                    usage: None,
                    price: Some(price)
                }
            );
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
        let mut core = Script {
            outcome: Some(Outcome::Finished(finished.clone())),
            ..Script::default()
        };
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
    assert!(
        matches!(answer(&done), SlotAnswer::Failed(f) if f.class == expected),
        "{wire:?}: {events:?}"
    );
    assert!(matches!(events.last(), Some(StreamEvent::Failed(f)) if f.class == expected));
    assert!(!events.iter().any(|e| matches!(
        e,
        StreamEvent::Done { .. } | StreamEvent::ToolCallEnd { .. }
    )));
    assert_eq!(done.reported.usage, None);
}

#[test]
fn only_an_early_provider_error_keeps_its_quota_class() {
    let quota =
        sse(json!({"type":"error","error":{"type":"billing_error","code":"insufficient_quota"}}));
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
            stream_failure(
                wire,
                &format!("{prefix}{invalid}{suffix}"),
                FailureClass::CutAfterSend,
            );
        }
        stream_failure(
            wire,
            &format!("{stream}{quota}"),
            FailureClass::CutAfterSend,
        );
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
    let start = sse(
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"type":"function","id":"c",
        "function":{"name":"lookup","arguments":"{"}}]}}]}),
    );
    let end = sse(json!({"choices":[{"finish_reason":"tool_calls"}]}));
    let rest = sse(
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]}}]}),
    );
    stream_failure(
        Wire::Chat,
        &format!("{start}{end}data: [DONE]\n\n"),
        FailureClass::CutAfterSend,
    );
    stream_failure(
        Wire::Chat,
        &format!("{start}{rest}{end}"),
        FailureClass::CutAfterSend,
    );
    let valid = format!("{start}{rest}{end}data: [DONE]\n\n");
    let (events, _) = read(Wire::Chat, Transport::Sse, 200, valid.as_bytes(), 3);
    assert!(matches!(events.last(), Some(StreamEvent::Done { .. })));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, StreamEvent::ToolCallEnd { input, .. } if input == "{}"))
    );
}

#[test]
fn responses_sse_accepts_tool_reasoning_and_annotation_lifecycle_events() {
    let price = Price {
        amount: 4,
        unit: Name::new("test.credit"),
    };
    let in_progress = |id| {
        json!({
            "id": id, "object": "response", "status": "in_progress",
            "model": "sketch", "output": []
        })
    };
    let tool_done = json!({
        "id": "fc_1", "type": "function_call", "status": "completed",
        "call_id": "call_1", "name": "lookup", "arguments": "{\"q\":\"book\"}"
    });
    let tool_stream = [
        sse(json!({"type": "response.created", "sequence_number": 0,
            "response": in_progress("resp_1")})),
        sse(json!({"type": "response.in_progress", "sequence_number": 1,
            "response": in_progress("resp_1")})),
        sse(
            json!({"type": "response.output_item.added", "sequence_number": 2, "output_index": 0,
            "item": {
                "id": "fc_1", "type": "function_call", "status": "in_progress",
                "call_id": "call_1", "name": "lookup", "arguments": ""
            }}),
        ),
        sse(
            json!({"type": "response.function_call_arguments.delta", "sequence_number": 3,
            "item_id": "fc_1", "output_index": 0, "delta": "{\"q\":"}),
        ),
        sse(
            json!({"type": "response.function_call_arguments.delta", "sequence_number": 4,
            "item_id": "fc_1", "output_index": 0, "delta": "\"book\"}"}),
        ),
        sse(
            json!({"type": "response.function_call_arguments.done", "sequence_number": 5,
            "item_id": "fc_1", "output_index": 0, "name": "lookup",
            "arguments": "{\"q\":\"book\"}"}),
        ),
        sse(
            json!({"type": "response.output_item.done", "sequence_number": 6, "output_index": 0,
            "item": tool_done}),
        ),
        sse(
            json!({"type": "response.completed", "sequence_number": 7, "response": {
                "id": "resp_1", "object": "response", "status": "completed", "model": "sketch",
                "output": [tool_done], "price": price,
                "usage": {
                    "input_tokens": 11, "input_tokens_details": {"cached_tokens": 3},
                    "output_tokens": 7, "output_tokens_details": {"reasoning_tokens": 0},
                    "total_tokens": 18
                }
            }}),
        ),
    ]
    .concat();
    for width in [1, 17] {
        let (events, done) = read(
            Wire::Responses,
            Transport::Sse,
            200,
            tool_stream.as_bytes(),
            width,
        );
        let SlotAnswer::Served { parts, terminal } = answer(&done) else {
            panic!("tool stream failed: {events:?}");
        };
        assert_eq!(terminal.finish, Finish::ToolCalls);
        assert_eq!(
            parts,
            vec![Part::ToolCall {
                call_id: "call_1".into(),
                name: "lookup".into(),
                input: "{\"q\":\"book\"}".into(),
                signature: None,
            }]
        );
        assert_eq!(
            done.reported,
            Reported {
                usage: Some(Usage {
                    input_tokens: 11,
                    cache_read_tokens: 3,
                    cache_write_tokens: 0,
                    output_tokens: 7,
                    reasoning_tokens: 0,
                }),
                price: Some(price.clone()),
            }
        );
        let deltas: String = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolCallDelta { input_fragment, .. } => Some(input_fragment.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(deltas, "{\"q\":\"book\"}");
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, StreamEvent::ToolCallStart { .. }))
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(
                    e,
                    StreamEvent::ToolCallEnd {
                        call_id,
                        name,
                        input,
                        ..
                    } if call_id == "call_1" && name == "lookup" && input == "{\"q\":\"book\"}"
                ))
                .count(),
            1
        );
        assert!(matches!(events.last(), Some(StreamEvent::Done { .. })));
    }

    let note = json!({
        "type": "url_citation", "start_index": 0, "end_index": 6,
        "url": "https://example.com", "title": "Example"
    });
    let reason_done = json!({
        "id": "rs_1", "type": "reasoning",
        "summary": [{"type": "summary_text", "text": "plan steps"}],
        "content": [{"type": "reasoning_text", "text": "check details"}]
    });
    let msg_done = json!({
        "id": "msg_1", "type": "message", "status": "completed", "role": "assistant",
        "content": [{"type": "output_text", "text": "answer cited", "annotations": [note]}]
    });
    let reasoning_stream = [
        sse(json!({"type": "response.created", "sequence_number": 0,
            "response": in_progress("resp_2")})),
        sse(json!({"type": "response.in_progress", "sequence_number": 1,
            "response": in_progress("resp_2")})),
        sse(
            json!({"type": "response.output_item.added", "sequence_number": 2, "output_index": 0,
            "item": {"id": "rs_1", "type": "reasoning", "summary": [], "content": []}}),
        ),
        sse(
            json!({"type": "response.reasoning_summary_part.added", "sequence_number": 3,
            "item_id": "rs_1", "output_index": 0, "summary_index": 0,
            "part": {"type": "summary_text", "text": ""}}),
        ),
        sse(
            json!({"type": "response.reasoning_summary_text.delta", "sequence_number": 4,
            "item_id": "rs_1", "output_index": 0, "summary_index": 0, "delta": "plan "}),
        ),
        sse(
            json!({"type": "response.reasoning_summary_text.delta", "sequence_number": 5,
            "item_id": "rs_1", "output_index": 0, "summary_index": 0, "delta": "steps"}),
        ),
        sse(
            json!({"type": "response.reasoning_summary_text.done", "sequence_number": 6,
            "item_id": "rs_1", "output_index": 0, "summary_index": 0, "text": "plan steps"}),
        ),
        sse(
            json!({"type": "response.reasoning_summary_part.done", "sequence_number": 7,
            "item_id": "rs_1", "output_index": 0, "summary_index": 0,
            "part": {"type": "summary_text", "text": "plan steps"}}),
        ),
        sse(
            json!({"type": "response.content_part.added", "sequence_number": 8,
            "item_id": "rs_1", "output_index": 0, "content_index": 0,
            "part": {"type": "reasoning_text", "text": ""}}),
        ),
        sse(
            json!({"type": "response.reasoning_text.delta", "sequence_number": 9,
            "item_id": "rs_1", "output_index": 0, "content_index": 0, "delta": "check "}),
        ),
        sse(
            json!({"type": "response.reasoning_text.delta", "sequence_number": 10,
            "item_id": "rs_1", "output_index": 0, "content_index": 0, "delta": "details"}),
        ),
        sse(
            json!({"type": "response.reasoning_text.done", "sequence_number": 11,
            "item_id": "rs_1", "output_index": 0, "content_index": 0, "text": "check details"}),
        ),
        sse(
            json!({"type": "response.content_part.done", "sequence_number": 12,
            "item_id": "rs_1", "output_index": 0, "content_index": 0,
            "part": {"type": "reasoning_text", "text": "check details"}}),
        ),
        sse(
            json!({"type": "response.output_item.done", "sequence_number": 13, "output_index": 0,
            "item": reason_done}),
        ),
        sse(
            json!({"type": "response.output_item.added", "sequence_number": 14, "output_index": 1,
            "item": {
                "id": "msg_1", "type": "message", "status": "in_progress",
                "role": "assistant", "content": []
            }}),
        ),
        sse(
            json!({"type": "response.content_part.added", "sequence_number": 15,
            "item_id": "msg_1", "output_index": 1, "content_index": 0,
            "part": {"type": "output_text", "text": "", "annotations": []}}),
        ),
        sse(
            json!({"type": "response.output_text.delta", "sequence_number": 16,
            "item_id": "msg_1", "output_index": 1, "content_index": 0, "delta": "answer "}),
        ),
        sse(
            json!({"type": "response.output_text.delta", "sequence_number": 17,
            "item_id": "msg_1", "output_index": 1, "content_index": 0, "delta": "cited"}),
        ),
        sse(
            json!({"type": "response.output_text.annotation.added", "sequence_number": 18,
            "item_id": "msg_1", "output_index": 1, "content_index": 0,
            "annotation_index": 0, "annotation": note}),
        ),
        sse(
            json!({"type": "response.output_text.done", "sequence_number": 19,
            "item_id": "msg_1", "output_index": 1, "content_index": 0, "text": "answer cited"}),
        ),
        sse(
            json!({"type": "response.content_part.done", "sequence_number": 20,
            "item_id": "msg_1", "output_index": 1, "content_index": 0,
            "part": {"type": "output_text", "text": "answer cited", "annotations": [note]}}),
        ),
        sse(
            json!({"type": "response.output_item.done", "sequence_number": 21, "output_index": 1,
            "item": msg_done}),
        ),
        sse(
            json!({"type": "response.completed", "sequence_number": 22, "response": {
                "id": "resp_2", "object": "response", "status": "completed", "model": "sketch",
                "output": [reason_done, msg_done], "price": price,
                "usage": {
                    "input_tokens": 15, "input_tokens_details": {"cached_tokens": 4},
                    "output_tokens": 12, "output_tokens_details": {"reasoning_tokens": 5},
                    "total_tokens": 27
                }
            }}),
        ),
    ]
    .concat();
    for width in [1, 19] {
        let (events, done) = read(
            Wire::Responses,
            Transport::Sse,
            200,
            reasoning_stream.as_bytes(),
            width,
        );
        let SlotAnswer::Served { parts, terminal } = answer(&done) else {
            panic!("reasoning stream failed: {events:?}");
        };
        assert_eq!(terminal.finish, Finish::Stop);
        assert_eq!(
            parts,
            vec![
                Part::Reasoning {
                    text: "plan steps".into(),
                    signature: None,
                    kind: ReasoningKind::Summary,
                    data: None,
                },
                Part::Reasoning {
                    text: "check details".into(),
                    signature: None,
                    kind: ReasoningKind::Full,
                    data: None,
                },
                Part::Text {
                    text: "answer cited".into(),
                    signature: None,
                },
            ]
        );
        assert_eq!(
            done.reported,
            Reported {
                usage: Some(Usage {
                    input_tokens: 15,
                    cache_read_tokens: 4,
                    cache_write_tokens: 0,
                    output_tokens: 12,
                    reasoning_tokens: 5,
                }),
                price: Some(price.clone()),
            }
        );
        let reasoning_deltas: String = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ReasoningDelta { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let text_deltas: String = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::TextDelta { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(reasoning_deltas, "plan stepscheck details");
        assert_eq!(text_deltas, "answer cited");
        assert!(matches!(events.last(), Some(StreamEvent::Done { .. })));
    }

    let prefix = sse(json!({
        "type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": "ok"
    }));
    let done = sse(json!({"type": "response.completed", "response": {
        "status": "completed",
        "output": [{"type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "ok"}]}]
    }}));
    for bad in [
        json!({"type": "response.not_a_real_event", "output_index": 0}),
        json!({"type": "response.function_call_arguments.done", "output_index": 0}),
        json!({"type": "response.function_call_arguments.done", "output_index": 0, "arguments": 7}),
        json!({"type": "response.reasoning_summary_part.added", "output_index": 0}),
        json!({"type": "response.reasoning_summary_part.added", "output_index": 0, "part": "bad"}),
        json!({"type": "response.reasoning_summary_text.done", "output_index": 0}),
        json!({"type": "response.reasoning_summary_text.done", "output_index": 0, "text": 9}),
        json!({"type": "response.reasoning_summary_part.done", "output_index": 0}),
        json!({"type": "response.reasoning_summary_part.done", "output_index": 0, "part": []}),
        json!({"type": "response.reasoning_text.done", "output_index": 0}),
        json!({"type": "response.reasoning_text.done", "output_index": 0, "text": {}}),
        json!({"type": "response.output_text.annotation.added", "output_index": 0}),
        json!({
            "type": "response.output_text.annotation.added", "output_index": 0, "annotation": "bad"
        }),
    ] {
        stream_failure(
            Wire::Responses,
            &format!("{prefix}{}{done}", sse(bad)),
            FailureClass::CutAfterSend,
        );
    }
}
