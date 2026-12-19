//! A generation to a server the Owner names, through the real entry with a scripted core, and its
//! answer through the wire's own reader (`CompiledBody::named_reader`): what leaves and by which
//! operation, what is answered before anything leaves, what a run again answers, and how a whole
//! or streamed answer of each wire reads into one final answer and what the far side reported.

use crate::declaration::{defaults, operation};
use crate::forms::{
    CallKind, FailureClass, Finish, LoginHandle, Message, ModelLimits, Part, Role, Route,
    SlotAnswer, SlotRequest, StreamEvent, Terminal, ToolSpec, WireRequest,
};
use crate::{Wire, body, chat, codecs, messages, responses};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{
    Endpoint, Finished, Frame, Outcome, Piece, Price, Quote, Reader, Reported, Transport,
    Usage as Counted,
};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, FarAnswer, HeldAct,
    InnerCall, LoginUse, PortAnswer, PortCall, RequestFrame, SettingOrigin, SettingsInForce,
};
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

const WIRES: [Wire; 3] = [Wire::Chat, Wire::Messages, Wire::Responses];
const URL: &str = "https://box.example/infer/v1";
const HOST: &str = "box.example:443";
const UNIT: &str = "model.unit.micro_usd";
const JSON: &str = "application/json";
const SSE: &str = "text/event-stream";
/// The words every answer of these tests says, a character of two bytes among them.
const SAID: &str = "Héllo there.";

fn id(text: &str) -> Id {
    Id::of(Purpose::new("model-wire.tests"), &[text.as_bytes()])
}

fn stand_in(why: &str) -> Refusal {
    Refusal::new(Name::new("model-wire.tests.stand_in"), why.to_string())
}

/// A core that answers each port call with the next scripted answer (none left: it holds the
/// act), keeps every call, tells the kept outcome of a named send it was given, and counts every
/// question of who wrote a Setting.
#[derive(Default)]
struct Core {
    outcome: Option<Outcome>,
    answers: RefCell<VecDeque<PortAnswer>>,
    calls: RefCell<Vec<(PortCall, Vec<u8>)>>,
    origins_asked: Cell<usize>,
}

impl Core {
    fn after(outcome: Outcome) -> Core {
        Core {
            outcome: Some(outcome),
            ..Core::default()
        }
    }

    fn answering(answer: PortAnswer) -> Core {
        Core {
            answers: RefCell::new(VecDeque::from([answer])),
            ..Core::default()
        }
    }

    fn origin_asked(&self) {
        self.origins_asked.set(self.origins_asked.get() + 1);
    }

    /// The named frame of the one call this core was handed.
    fn sent(&self) -> Frame {
        let calls = self.calls.borrow();
        assert_eq!(calls.len(), 1, "one send");
        Frame::read(&calls[0].1).expect("a named frame")
    }
}

impl CoreCalls for Core {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(stand_in("no verb here"))
    }
    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        assert!(bound.is_none(), "a send carries no bound envelope");
        self.calls
            .borrow_mut()
            .push((call.clone(), request.to_vec()));
        let held = || PortAnswer::Held(HeldAct(id("the send")));
        self.answers.borrow_mut().pop_front().unwrap_or_else(held)
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(stand_in("no bytes here"))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(stand_in("no bytes here"))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn named_outcome(&self) -> Option<Outcome> {
        self.outcome.clone()
    }
    // Who wrote a Setting is never the send's question (ruling 0409 §3). Asked, this core would
    // tell of an Owner who is not the one who wrote the entry (one under a Grant of his did).
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        self.origin_asked();
        Ok(vec![id("the owner")])
    }
    fn setting_origin(&self, _: &Name) -> Result<SettingOrigin, Refusal> {
        self.origin_asked();
        Err(stand_in("no origin here"))
    }
}

struct NoRows;

impl View for NoRows {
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

fn text(value: &str) -> Value {
    Value::Text(value.to_string())
}

/// An entry of `<pack>.servers` of `pairs`.
fn entry_of(pairs: &[(&str, &str)]) -> Value {
    Value::Map(
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), text(value)))
            .collect(),
    )
}

/// An entry of `<pack>.servers` at `url`, of `transport`, signed in with the login and account of
/// [`handles`].
fn entry(url: &str, transport: &str) -> Value {
    let (login, account) = (id("login").to_hex(), id("account").to_hex());
    entry_of(&[
        ("url", url),
        ("transport", transport),
        ("login", &login),
        ("account", &account),
    ])
}

/// The Owner's map `<pack>.servers` of `wire`, with `entry` named `box`.
fn servers(wire: Wire, entry: Value) -> SettingsInForce {
    let map = BTreeMap::from([("box".to_string(), entry)]);
    SettingsInForce::from([(wire.name("servers"), Value::Map(map))])
}

fn handles() -> LoginHandle {
    LoginHandle {
        login: id("login"),
        account: id("account"),
    }
}

/// A generation of `wire` routed to the entry `box`: one user message, one tool, a temperature
/// and a cap, and a deadline.
fn request(wire: Wire) -> SlotRequest {
    let route = Route {
        provider: "box".into(),
        codec: codecs(wire)[0].into(),
        host: Some(HOST.into()),
        base_path: "/infer/v1".into(),
        login: Some(handles()),
    };
    let ask = Part::Text {
        text: "Say hello.".into(),
        signature: None,
    };
    let tool = ToolSpec {
        name: "lookup".into(),
        description: "Looks a word up.".into(),
        input_schema: r#"{"type":"object"}"#.into(),
    };
    let params = [("temperature", "0.5"), ("max_output_tokens", "256")];
    SlotRequest {
        kind: CallKind::Generate,
        model: "box-model".into(),
        route,
        messages: vec![Message {
            role: Role::User,
            parts: vec![ask],
        }],
        tools: vec![tool],
        params: params
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline: Some(Moment(50)),
        limits: ModelLimits::not_stated(),
        voice: None,
        raw_controls: Vec::new(),
    }
}

fn cx(settings: SettingsInForce) -> ActContext {
    let owner = Holder {
        kind: HolderKind::Person,
        id: id("owner"),
    };
    let place = Place::whole_world(id("home"));
    let scope = ScopeValue::nothing(owner.id, Moment(10));
    let at = Moment(10);
    ActContext {
        actor: owner,
        for_whom: owner,
        place,
        settings,
        at,
        act: id("act"),
        scope,
    }
}

/// `<wire>.serve`, called as the core calls it.
fn serve(
    wire: Wire,
    settings: SettingsInForce,
    request: &SlotRequest,
    core: &Core,
) -> Result<Answer, Refusal> {
    let args = postcard::to_allocvec(request).expect("plain data");
    let input = ActInput {
        args,
        ..ActInput::default()
    };
    let input = postcard::to_allocvec(&input).expect("plain data");
    body(wire).call(&wire.serve(), &cx(settings), &NoRows, &input, core)
}

/// `request` of `wire` served to the map with `entry` named `box`.
fn serve_to(wire: Wire, entry: Value, request: &SlotRequest, core: &Core) -> Answer {
    serve(wire, servers(wire, entry), request, core).expect("an answer")
}

/// The one port answer of an entry's output, with nothing after it.
fn slot(output: &[u8]) -> SlotAnswer {
    let (answer, rest) = postcard::take_from_bytes::<SlotAnswer>(output).expect("a port answer");
    assert!(rest.is_empty(), "nothing after the port answer");
    answer
}

fn class(answer: &SlotAnswer) -> Option<FailureClass> {
    match answer {
        SlotAnswer::Failed(failure) => Some(failure.class),
        SlotAnswer::Served { .. } => None,
    }
}

fn class_of(finished: &Finished) -> Option<FailureClass> {
    class(&slot(&finished.answer))
}

/// What the codec's public builder makes of `request`, with the wire's Settings at their
/// defaults.
fn built(wire: Wire, request: &SlotRequest, stream: bool) -> WireRequest {
    let limits = &request.limits;
    let most = defaults::MESSAGES_MAX_OUTPUT_TOKENS as u64;
    let chain = responses::ResponsesChain::default();
    let built = match wire {
        Wire::Chat => chat::build_request(request, limits, stream),
        Wire::Messages => messages::build_request(request, limits, most, stream),
        _ => responses::build_turn(request, limits, &chain, false, stream).map(|turn| turn.request),
    };
    built.expect("the request builds")
}

fn json_of(bytes: &[u8]) -> Json {
    serde_json::from_slice(bytes).expect("JSON")
}

fn bytes_of(value: &Json) -> Vec<u8> {
    serde_json::to_vec(value).expect("JSON")
}

/// A frame under `key`, as the core hands one back to find its reader.
fn frame_of(key: Name, transport: Transport) -> Frame {
    let (request, quote) = (RequestFrame::default(), Quote::default());
    Frame {
        key,
        name: "box".into(),
        digest: id("digest"),
        transport,
        request,
        quote,
    }
}

/// The reader `wire` hands for a frame of its own map of servers.
fn reader_of(wire: Wire, transport: Transport) -> Box<dyn Reader> {
    let frame = frame_of(wire.name("servers"), transport);
    body(wire).named_reader(&frame).expect("a reader")
}

fn events_of(pieces: Vec<Piece>) -> Vec<StreamEvent> {
    let event = |piece: &Piece| postcard::from_bytes(&piece.event).expect("a port event");
    pieces.iter().map(event).collect()
}

/// An answer read by the wire's reader: its head with the content type `kind`, its body in the
/// chunks the offsets `cuts` (rising) make of it, its end. The events handed on, and the end.
fn read(
    wire: Wire,
    status: u16,
    kind: &str,
    body: &[u8],
    cuts: &[usize],
) -> (Vec<StreamEvent>, Finished) {
    let mut reader = reader_of(
        wire,
        if kind == SSE {
            Transport::Sse
        } else {
            Transport::Json
        },
    );
    let head = [("Content-Type".to_string(), kind.to_string())];
    let mut events = events_of(reader.head(status, &head).expect("the head"));
    let mut at = 0;
    for &cut in cuts.iter().chain([body.len()].iter()) {
        events.extend(events_of(reader.body(&body[at..cut]).expect("a chunk")));
        at = cut;
    }
    (events, reader.end().expect("the end"))
}

/// The words of the text deltas handed on, joined.
fn joined_text(events: &[StreamEvent]) -> String {
    let text = |event: &StreamEvent| match event {
        StreamEvent::TextDelta { text, .. } => text.clone(),
        _ => String::new(),
    };
    events.iter().map(text).collect()
}

fn is_final(event: &StreamEvent) -> bool {
    matches!(event, StreamEvent::Done { .. } | StreamEvent::Failed(_))
}

/// How many final events (`Done`, `Failed`) were handed on.
fn finals(events: &[StreamEvent]) -> usize {
    events.iter().filter(|event| is_final(event)).count()
}

fn any_done(events: &[StreamEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, StreamEvent::Done { .. }))
}

fn any_call_end(events: &[StreamEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, StreamEvent::ToolCallEnd { .. }))
}

/// What the codec's whole decoder reads of `whole`.
fn decoded(wire: Wire, whole: &Json) -> SlotAnswer {
    let refusal_max = defaults::CHAT_REFUSAL_MESSAGE_MAX_BYTES as usize;
    let decoded = match wire {
        Wire::Chat => chat::parse_response(whole, refusal_max),
        Wire::Messages => messages::parse_response(whole),
        _ => responses::parse_output(whole),
    };
    match decoded {
        Ok((parts, terminal)) => SlotAnswer::Served { parts, terminal },
        Err(failure) => SlotAnswer::Failed(failure),
    }
}

/// The five counts of the usage of an answer's terminal.
fn usage_of(answer: &SlotAnswer) -> Option<Counted> {
    let SlotAnswer::Served { terminal, .. } = answer else {
        return None;
    };
    terminal.usage.map(|usage| Counted {
        input_tokens: usage.input.total,
        cache_read_tokens: usage.input.cache_read,
        cache_write_tokens: usage.input.cache_write,
        output_tokens: usage.output.total,
        reasoning_tokens: usage.output.reasoning,
    })
}

fn finish_of(answer: &SlotAnswer) -> Option<(Finish, bool)> {
    let SlotAnswer::Served { terminal, .. } = answer else {
        return None;
    };
    Some((terminal.finish.clone(), terminal.usage.is_some()))
}

fn priced(mut value: Json, price: Option<Json>) -> Json {
    if let Some(price) = price {
        value["price"] = price;
    }
    value
}

fn price(amount: u64) -> Json {
    json!({ "amount": amount, "unit": UNIT })
}

fn stated(amount: u64) -> Option<Price> {
    Some(Price {
        amount,
        unit: Name::new(UNIT),
    })
}

fn chat_usage() -> Json {
    json!({
        "prompt_tokens": 20,
        "completion_tokens": 9,
        "prompt_tokens_details": { "cached_tokens": 4 },
        "completion_tokens_details": { "reasoning_tokens": 3 }
    })
}

fn chat_call() -> Json {
    json!({
        "id": "call_1",
        "type": "function",
        "function": { "name": "lookup", "arguments": "{\"word\": \"hello\"}" }
    })
}

fn chat_whole() -> Json {
    let message = json!({
        "role": "assistant",
        "content": SAID,
        "reasoning_content": "Think first.",
        "tool_calls": [chat_call()]
    });
    json!({
        "id": "c1",
        "model": "box-model-2",
        "choices": [{ "index": 0, "message": message, "finish_reason": "tool_calls" }],
        "usage": chat_usage()
    })
}

fn messages_whole() -> Json {
    json!({
        "id": "m1",
        "type": "message",
        "role": "assistant",
        "model": "box-model-2",
        "content": [
            { "type": "thinking", "thinking": "Think first.", "signature": "sig-1" },
            { "type": "text", "text": SAID }
        ],
        "stop_reason": "end_turn",
        "usage": {
            "input_tokens": 10,
            "cache_read_input_tokens": 3,
            "cache_creation_input_tokens": 2,
            "output_tokens": 42
        }
    })
}

fn responses_whole() -> Json {
    json!({
        "id": "r1",
        "object": "response",
        "status": "completed",
        "model": "box-model-2",
        "output": [{
            "type": "message",
            "role": "assistant",
            "content": [{ "type": "output_text", "text": SAID }]
        }],
        "usage": {
            "input_tokens": 12,
            "output_tokens": 7,
            "input_tokens_details": { "cached_tokens": 2 },
            "output_tokens_details": { "reasoning_tokens": 1 }
        }
    })
}

fn whole_of(wire: Wire) -> Json {
    match wire {
        Wire::Chat => chat_whole(),
        Wire::Messages => messages_whole(),
        _ => responses_whole(),
    }
}

/// One server-sent event: the type its `event:` line names, if any, and its data.
type Record = (Option<&'static str>, String);

fn record(event: Option<&'static str>, data: Json) -> Record {
    (event, data.to_string())
}

fn chat_chunk(delta: Json, finish: Option<&str>) -> Record {
    let choice = json!({ "index": 0, "delta": delta, "finish_reason": finish });
    record(
        None,
        json!({ "id": "c1", "model": "box-model-2", "choices": [choice] }),
    )
}

/// The stream of `chat_whole`: reasoning before the text, a call's input in two fragments, the
/// finish, the usage (and the price) in a chunk of its own, then `[DONE]`.
fn chat_records(price: Option<Json>) -> Vec<Record> {
    let opened = json!({
        "index": 0,
        "id": "call_1",
        "type": "function",
        "function": { "name": "lookup", "arguments": "{\"word\":" }
    });
    let more = json!({ "index": 0, "function": { "arguments": "\"hello\"}" } });
    let usage = json!({ "id": "c1", "model": "box-model-2", "choices": [], "usage": chat_usage() });
    vec![
        chat_chunk(
            json!({ "role": "assistant", "reasoning_content": "Think " }),
            None,
        ),
        chat_chunk(json!({ "reasoning_content": "first." }), None),
        chat_chunk(json!({ "content": "Héllo " }), None),
        chat_chunk(json!({ "content": "there." }), None),
        chat_chunk(json!({ "tool_calls": [opened] }), None),
        chat_chunk(json!({ "tool_calls": [more] }), None),
        chat_chunk(json!({}), Some("tool_calls")),
        record(None, priced(usage, price)),
        (None, "[DONE]".to_string()),
    ]
}

fn message_start() -> Record {
    let message = json!({
        "id": "m1",
        "type": "message",
        "role": "assistant",
        "model": "box-model-2",
        "content": [],
        "stop_reason": null,
        "usage": {
            "input_tokens": 10,
            "cache_read_input_tokens": 3,
            "cache_creation_input_tokens": 2,
            "output_tokens": 1
        }
    });
    record(
        Some("message_start"),
        json!({ "type": "message_start", "message": message }),
    )
}

fn block_start(index: u64, block: Json) -> Record {
    let start = json!({ "type": "content_block_start", "index": index, "content_block": block });
    record(Some("content_block_start"), start)
}

fn block_delta(index: u64, delta: Json) -> Record {
    let event = json!({ "type": "content_block_delta", "index": index, "delta": delta });
    record(Some("content_block_delta"), event)
}

fn block_stop(index: u64) -> Record {
    record(
        Some("content_block_stop"),
        json!({ "type": "content_block_stop", "index": index }),
    )
}

/// The stream of `messages_whole`: a ping, the thinking block with its signature, the text in two
/// deltas, the usage that counts the output (and the price), `message_stop`.
fn messages_records(price: Option<Json>) -> Vec<Record> {
    let ended = json!({
        "type": "message_delta",
        "delta": { "stop_reason": "end_turn", "stop_sequence": null },
        "usage": { "output_tokens": 42 }
    });
    vec![
        message_start(),
        record(Some("ping"), json!({ "type": "ping" })),
        block_start(0, json!({ "type": "thinking", "thinking": "" })),
        block_delta(
            0,
            json!({ "type": "thinking_delta", "thinking": "Think first." }),
        ),
        block_delta(
            0,
            json!({ "type": "signature_delta", "signature": "sig-1" }),
        ),
        block_stop(0),
        block_start(1, json!({ "type": "text", "text": "" })),
        block_delta(1, json!({ "type": "text_delta", "text": "Héllo " })),
        block_delta(1, json!({ "type": "text_delta", "text": "there." })),
        block_stop(1),
        record(Some("message_delta"), priced(ended, price)),
        record(Some("message_stop"), json!({ "type": "message_stop" })),
    ]
}

fn response_created() -> Record {
    let response = json!({
        "id": "r1",
        "object": "response",
        "status": "in_progress",
        "model": "box-model-2",
        "output": []
    });
    record(
        Some("response.created"),
        json!({ "type": "response.created", "response": response }),
    )
}

fn text_delta(text: &str) -> Record {
    let delta = json!({
        "type": "response.output_text.delta",
        "output_index": 0,
        "content_index": 0,
        "delta": text
    });
    record(Some("response.output_text.delta"), delta)
}

fn response_ended(kind: &'static str, response: Json) -> Record {
    record(Some(kind), json!({ "type": kind, "response": response }))
}

/// The stream of `responses_whole`: the text in two deltas, then `response.completed` with the
/// whole response (and the price) as its terminal.
fn responses_records(price: Option<Json>) -> Vec<Record> {
    let item = json!({ "type": "message", "role": "assistant", "content": [] });
    let added = json!({ "type": "response.output_item.added", "output_index": 0, "item": item });
    let done = json!({
        "type": "response.output_text.done",
        "output_index": 0,
        "content_index": 0,
        "text": SAID
    });
    vec![
        response_created(),
        record(Some("response.output_item.added"), added),
        text_delta("Héllo "),
        text_delta("there."),
        record(Some("response.output_text.done"), done),
        response_ended("response.completed", priced(responses_whole(), price)),
    ]
}

fn records_of(wire: Wire, price: Option<Json>) -> Vec<Record> {
    match wire {
        Wire::Chat => chat_records(price),
        Wire::Messages => messages_records(price),
        _ => responses_records(price),
    }
}

/// Server-sent events: a comment, then each record's `event:` line when it names one, its
/// `data:` line and a blank line.
fn sse(records: &[Record]) -> String {
    let mut text = String::from(": the stream opens\n\n");
    for (event, data) in records {
        if let Some(event) = event {
            text.push_str(&format!("event: {event}\n"));
        }
        text.push_str(&format!("data: {data}\n\n"));
    }
    text
}

/// The records up to and with the first that carries words of the answer, then `more`.
fn after_first_words(records: &[Record], more: Record) -> Vec<Record> {
    let at = records
        .iter()
        .position(|(_, data)| data.contains("Héllo"))
        .expect("words");
    let mut taken = records[..=at].to_vec();
    taken.push(more);
    taken
}

/// What a stream of `records` reads as, handed whole: the events handed on and the end.
fn streamed(wire: Wire, records: &[Record]) -> (Vec<StreamEvent>, Finished) {
    read(wire, 200, SSE, sse(records).as_bytes(), &[])
}

/// An answer that began and was cut: `cut_after_send`, never a finished answer, told once at
/// most, with no usage reported.
fn assert_cut(wire: Wire, records: &[Record], why: &str) {
    let (events, finished) = streamed(wire, records);
    let at = format!("{wire:?}: {why}");
    assert_eq!(
        class_of(&finished),
        Some(FailureClass::CutAfterSend),
        "{at}"
    );
    assert!(!any_done(&events), "{at}: never a finished answer");
    assert!(finals(&events) <= 1, "{at}: told once at most");
    assert_eq!(finished.reported.usage, None, "{at}");
}

/// What leaves for a server the Owner names: the codec's own request, whole or streamed, at the
/// entry's authority and base, with the entry's login sent to that authority alone, by ONE call
/// of the awaited named send that states the call's deadline; the act waits on it. Nobody is
/// asked who wrote the entry (ruling 0409 §3), and no model is named for the act.
#[test]
fn a_named_server_is_sent_the_codecs_own_request_once_by_the_awaited_named_send() {
    for wire in WIRES {
        for (transport, stream) in [("json", false), ("sse", true)] {
            let at = format!("{wire:?} {transport}");
            let endpoint = Endpoint::parse(&entry(URL, transport)).expect("the entry reads");
            let asked = request(wire);
            let core = Core::default();
            let answer = serve_to(wire, entry(URL, transport), &asked, &core);
            assert_eq!(answer.waits_on, Some(HeldAct(id("the send"))), "{at}");
            assert_eq!(answer.served_by_model, None, "{at}");
            let frame = core.sent();
            let named_send = PortCall::new(wire.provider_port(), operation(wire, "named_send"));
            assert_eq!(
                core.calls.borrow()[0].0,
                named_send.until(Moment(50)),
                "{at}"
            );
            assert_eq!(
                (&frame.key, frame.name.as_str()),
                (&wire.name("servers"), "box"),
                "{at}"
            );
            assert_eq!(
                (frame.digest, frame.transport),
                (endpoint.digest, endpoint.transport)
            );
            let codec = built(wire, &asked, stream);
            let sent = &frame.request;
            assert_eq!(
                (sent.host.as_str(), sent.method.as_str()),
                (HOST, "POST"),
                "{at}"
            );
            assert_eq!(sent.path, format!("/infer/v1{}", codec.path), "{at}");
            assert!(sent.query.is_empty() && sent.look_up.is_none(), "{at}");
            assert_eq!(
                json_of(&sent.body),
                json_of(&codec.body),
                "{at}: the builder's request"
            );
            assert!(
                codec
                    .headers
                    .iter()
                    .all(|header| sent.headers.contains(header)),
                "{at}"
            );
            let accept = ("accept".to_string(), SSE.to_string());
            assert_eq!(sent.headers.contains(&accept), stream, "{at}");
            let destination = Destination {
                host: HOST.into(),
                subdomains: false,
            };
            let login = LoginUse {
                login: id("login"),
                account: id("account"),
                destination,
            };
            assert_eq!(sent.login, Some(login), "{at}");
            assert_eq!(frame.quote.model, "box-model", "{at}");
            assert_eq!(frame.quote.max_output_tokens, 256, "{at}");
            assert_eq!(
                core.origins_asked.get(),
                0,
                "{at}: nobody is asked who wrote it"
            );
        }
    }
}

/// A route that names its entry with no login of its own is signed in with the entry's; an entry
/// with none sends none.
#[test]
fn the_login_a_named_send_carries_is_the_entrys_alone() {
    for wire in WIRES {
        let mut asked = request(wire);
        asked.route.login = None;
        let core = Core::default();
        serve_to(wire, entry(URL, "json"), &asked, &core);
        let login = core.sent().request.login.expect("the entry's login");
        assert_eq!(
            (login.login, login.account),
            (id("login"), id("account")),
            "{wire:?}"
        );
        assert_eq!(login.destination.host, HOST, "{wire:?}");
        let core = Core::default();
        serve_to(
            wire,
            entry_of(&[("url", URL), ("transport", "json")]),
            &asked,
            &core,
        );
        assert_eq!(core.sent().request.login, None, "{wire:?}");
    }
}

/// `request` with `change`, served to the entry `entry`, is answered before anything is sent:
/// a refusal, or the failure the port's answer has.
fn refused(wire: Wire, entry: Value, change: &dyn Fn(&mut SlotRequest), why: &str) {
    let mut asked = request(wire);
    change(&mut asked);
    let core = Core::default();
    let answer = serve(wire, servers(wire, entry), &asked, &core);
    assert!(
        core.calls.borrow().is_empty(),
        "{wire:?}: {why}: nothing is sent"
    );
    if let Ok(answer) = answer {
        assert_eq!(answer.waits_on, None, "{wire:?}: {why}");
        assert!(
            matches!(slot(&answer.output), SlotAnswer::Failed(_)),
            "{wire:?}: {why}"
        );
    }
}

/// What a named send does not carry is answered before anything is sent: a route that does not
/// match its entry (another authority, one with no port, another base, another account, a login
/// the entry does not name), an entry that does not read, a stream the model cannot take, a raw
/// control of the transport, the login or the route, a deadline passed, another codec.
#[test]
fn a_request_its_entry_does_not_admit_is_answered_before_anything_is_sent() {
    let same = |_: &mut SlotRequest| {};
    let unsigned = || entry_of(&[("url", URL), ("transport", "json")]);
    let other_account = LoginHandle {
        login: id("login"),
        account: id("another account"),
    };
    let forged = r#"{"headers":{"authorization":"Bearer forged"}}"#;
    for wire in WIRES {
        let good = || entry(URL, "json");
        let host = |host: Option<&'static str>| {
            move |asked: &mut SlotRequest| {
                asked.route.host = host.map(str::to_string);
            }
        };
        refused(
            wire,
            good(),
            &host(Some("other.example:443")),
            "another host",
        );
        refused(wire, good(), &host(Some("box.example")), "no port");
        refused(wire, good(), &host(None), "no host");
        refused(
            wire,
            good(),
            &|asked| asked.route.base_path = "/v1".into(),
            "another base",
        );
        refused(
            wire,
            good(),
            &|asked| asked.route.login = Some(other_account),
            "another account",
        );
        refused(wire, unsigned(), &same, "a login the entry does not name");
        refused(
            wire,
            entry("http://box.example/infer/v1", "json"),
            &same,
            "plain http",
        );
        refused(wire, entry(URL, "websocket"), &same, "another transport");
        refused(wire, text(URL), &same, "an entry that is no map");
        refused(
            wire,
            entry(URL, "sse"),
            &|asked| asked.limits.streaming = false,
            "no stream",
        );
        for key in [
            "stream",
            "transport",
            "authorization",
            "Authorization",
            "host",
            "path",
        ] {
            let raw = |asked: &mut SlotRequest| {
                asked.params.insert(key.into(), "\"x\"".into());
            };
            refused(wire, good(), &raw, key);
        }
        for namespace in ["openai", "anthropic"] {
            let raw = |asked: &mut SlotRequest| {
                asked
                    .provider_options
                    .insert(namespace.into(), forged.into());
            };
            refused(wire, good(), &raw, "headers.authorization");
        }
        refused(
            wire,
            good(),
            &|asked| asked.deadline = Some(Moment(5)),
            "a deadline passed",
        );
        let other_codec = |asked: &mut SlotRequest| asked.route.codec = "gemini.generate".into();
        refused(wire, good(), &other_codec, "another codec");
    }
}

/// A route that names no entry of the map takes the wire's legacy send, as before: the
/// provider's own host, by the legacy operation, never by the named one.
#[test]
fn a_provider_no_entry_names_is_served_by_the_legacy_send_as_before() {
    let wire = Wire::Chat;
    let mut asked = request(wire);
    asked.route = Route {
        provider: "openai".into(),
        codec: "openai.chat".into(),
        host: Some("api.openai.com".into()),
        base_path: "/v1".into(),
        login: Some(handles()),
    };
    for settings in [servers(wire, entry(URL, "json")), SettingsInForce::new()] {
        let core = Core::default();
        let answer = serve(wire, settings, &asked, &core).expect("the act waits");
        assert!(answer.waits_on.is_some());
        let calls = core.calls.borrow();
        assert_eq!(calls.len(), 1);
        let (call, bytes) = &calls[0];
        assert_eq!(call.operation, operation(wire, "send"));
        let sent = RequestFrame::read(bytes).expect("a request frame");
        let at = (sent.host.as_str(), sent.path.as_str());
        assert_eq!(at, ("api.openai.com", "/v1/chat/completions"));
        assert_eq!(
            json_of(&sent.body),
            json_of(&built(wire, &asked, false).body)
        );
        assert!(Frame::read(bytes).is_err(), "no named frame");
    }
}

/// A run again reads the outcome the core kept before any Setting: the reader's answer as its
/// very bytes, though the Owner moved the server or took its entry away since; no new selection,
/// no question of origin, no second send. A send that surely did not leave hands on; one nobody
/// can tell of does not. Kept bytes that are no one port answer are refused.
#[test]
fn a_run_again_answers_the_kept_outcome_and_selects_asks_and_sends_nothing() {
    let wire = Wire::Chat;
    let (usage, model_answered, partial) = (None, None, None);
    let terminal = Terminal {
        finish: Finish::Stop,
        usage,
        model_answered,
        partial,
    };
    let parts = vec![Part::Text {
        text: SAID.into(),
        signature: None,
    }];
    let bytes = postcard::to_allocvec(&SlotAnswer::Served { parts, terminal }).expect("plain data");
    let kept = |answer: Vec<u8>| Finished {
        answer,
        reported: Reported::default(),
    };
    let moved = servers(wire, entry("https://elsewhere.example", "sse"));
    for settings in [moved, SettingsInForce::new()] {
        let core = Core::after(Outcome::Finished(kept(bytes.clone())));
        let answer = serve(wire, settings, &request(wire), &core).expect("the kept answer");
        assert_eq!((answer.output, answer.waits_on), (bytes.clone(), None));
        assert!(core.calls.borrow().is_empty(), "no second send");
        assert_eq!(core.origins_asked.get(), 0);
    }
    let ended = |outcome: Outcome| {
        let core = Core::after(outcome);
        let answer = serve_to(wire, entry(URL, "json"), &request(wire), &core);
        assert!(core.calls.borrow().is_empty(), "no second send");
        class(&slot(&answer.output))
    };
    let word = Name::new("gate.request_not_declared");
    assert_eq!(ended(Outcome::Failed { word }), Some(FailureClass::NotSent));
    assert_eq!(ended(Outcome::Unknown), Some(FailureClass::CutAfterSend));
    for wrong in [
        vec![0xff, 0xff, 0xff],
        [bytes.as_slice(), &[0u8][..]].concat(),
    ] {
        let core = Core::after(Outcome::Finished(kept(wrong)));
        assert!(
            serve(
                wire,
                servers(wire, entry(URL, "json")),
                &request(wire),
                &core
            )
            .is_err()
        );
        assert!(core.calls.borrow().is_empty());
    }
}

/// The round through the real entry and its reader: the send waits, the core reads the far
/// side's answer with the reader the wire hands for the frame it sent, and the run again answers
/// what the reader made of it.
#[test]
fn the_entry_and_its_reader_make_one_round() {
    for wire in WIRES {
        let core = Core::default();
        serve_to(wire, entry(URL, "sse"), &request(wire), &core);
        let mut reader = body(wire)
            .named_reader(&core.sent())
            .expect("a reader of the frame");
        reader
            .head(200, &[("content-type".into(), SSE.into())])
            .expect("the head");
        reader
            .body(sse(&records_of(wire, None)).as_bytes())
            .expect("the body");
        let finished = reader.end().expect("the end");
        let again = Core::after(Outcome::Finished(finished.clone()));
        let answer = serve_to(wire, entry(URL, "sse"), &request(wire), &again);
        assert_eq!(answer.output, finished.answer, "{wire:?}");
        assert!(again.calls.borrow().is_empty());
        assert_eq!(
            slot(&answer.output),
            decoded(wire, &whole_of(wire)),
            "{wire:?}"
        );
    }
}

/// A far answer the port hands back inside the act is read by the same reader; a refusal of the
/// send proves it did not leave.
#[test]
fn a_far_answer_handed_back_at_once_is_read_by_the_same_reader() {
    for wire in WIRES {
        let headers = vec![("content-type".to_string(), JSON.to_string())];
        let far = FarAnswer {
            status: 200,
            headers,
            body: bytes_of(&whole_of(wire)),
        };
        let core = Core::answering(PortAnswer::Answered(far.encode()));
        let answer = serve_to(wire, entry(URL, "json"), &request(wire), &core);
        assert_eq!(
            slot(&answer.output),
            decoded(wire, &whole_of(wire)),
            "{wire:?}"
        );
        let refusal = Refusal::new(Name::new("gate.request_not_declared"), "stand-in");
        let core = Core::answering(PortAnswer::Refused(refusal));
        let answer = serve_to(wire, entry(URL, "json"), &request(wire), &core);
        assert_eq!(
            class(&slot(&answer.output)),
            Some(FailureClass::NotSent),
            "{wire:?}"
        );
    }
}

/// A reader is handed for a frame of the wire's own map of servers alone, and only by the three
/// wires with a generation path.
#[test]
fn a_reader_is_handed_for_a_frame_of_the_wires_own_servers_alone() {
    let handed = |wire: Wire, key: Name| body(wire).named_reader(&frame_of(key, Transport::Json));
    for wire in WIRES {
        assert!(handed(wire, wire.name("servers")).is_some(), "{wire:?}");
        assert!(handed(wire, wire.name("own_server")).is_none(), "{wire:?}");
    }
    assert!(handed(Wire::Chat, Wire::Messages.name("servers")).is_none());
    assert!(handed(Wire::Gemini, Wire::Gemini.name("servers")).is_none());
}

/// A whole answer of each wire reads as the codec's own decoder reads it, and the usage reported
/// is the usage of that answer's terminal, count for count (cached inside the input, reasoning
/// inside the output); a stated price arrives as stated, a stated zero as zero, none as none.
#[test]
fn a_whole_answer_reads_as_its_decoder_with_the_terminals_usage_and_the_stated_price() {
    let counts = |input, cache_read, cache_write, output, reasoning| Counted {
        input_tokens: input,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        output_tokens: output,
        reasoning_tokens: reasoning,
    };
    let cases = [
        (Wire::Chat, counts(20, 4, 0, 9, 3)),
        (Wire::Messages, counts(15, 3, 2, 42, 0)),
        (Wire::Responses, counts(12, 2, 0, 7, 1)),
    ];
    for (wire, usage) in cases {
        for amount in [Some(1250), Some(0), None] {
            let reply = priced(whole_of(wire), amount.map(price));
            let (events, finished) = read(wire, 200, JSON, &bytes_of(&reply), &[7]);
            assert!(
                events.is_empty(),
                "{wire:?}: a whole answer is handed on at its end"
            );
            let answer = slot(&finished.answer);
            assert_eq!(answer, decoded(wire, &reply), "{wire:?}");
            assert!(matches!(answer, SlotAnswer::Served { .. }), "{wire:?}");
            assert_eq!(finished.reported.usage, Some(usage), "{wire:?}");
            assert_eq!(finished.reported.usage, usage_of(&answer), "{wire:?}");
            assert_eq!(finished.reported.price, amount.and_then(stated), "{wire:?}");
        }
    }
}

/// A price that is no whole number of its unit is never rounded: it is none; so is one with no
/// unit, or a unit that is no name. The answer stands.
#[test]
fn a_price_that_is_no_whole_amount_of_a_named_unit_is_none() {
    let prices = [
        json!({ "amount": 12.5, "unit": UNIT }),
        json!({ "amount": -3, "unit": UNIT }),
        json!({ "amount": "12", "unit": UNIT }),
        json!({ "amount": 1e30, "unit": UNIT }),
        json!({ "amount": 12, "unit": "Micro USD" }),
        json!({ "amount": 12 }),
    ];
    for price in prices {
        let reply = priced(chat_whole(), Some(price.clone()));
        let (_, finished) = read(Wire::Chat, 200, JSON, &bytes_of(&reply), &[]);
        assert_eq!(finished.reported.price, None, "{price}");
        assert!(
            matches!(slot(&finished.answer), SlotAnswer::Served { .. }),
            "{price}"
        );
    }
}

/// A status of no success is classed as the legacy send classes it, whatever its content type:
/// an authentication error is `auth`, and nothing is reported of it.
#[test]
fn an_authentication_error_is_auth_on_every_wire() {
    let openai = json!({
        "error": {
            "message": "Incorrect API key provided.",
            "type": "invalid_request_error",
            "code": "invalid_api_key"
        }
    });
    let anthropic = json!({
        "type": "error",
        "error": { "type": "authentication_error", "message": "invalid x-api-key" }
    });
    let cases = [
        (Wire::Chat, &openai),
        (Wire::Messages, &anthropic),
        (Wire::Responses, &openai),
    ];
    for (wire, reply) in cases {
        for kind in [JSON, SSE] {
            let (events, finished) = read(wire, 401, kind, &bytes_of(reply), &[]);
            assert!(events.is_empty(), "{wire:?} {kind}");
            assert_eq!(
                class_of(&finished),
                Some(FailureClass::Auth),
                "{wire:?} {kind}"
            );
            assert_eq!(finished.reported, Reported::default(), "{wire:?} {kind}");
        }
    }
}

/// A stream of each wire reads, however its bytes are cut (inside a record, inside a character,
/// lines ended LF or CRLF), into the answer the whole decoder reads of the same answer: its parts
/// in the decoder's order though reasoning streamed first, its finish, the last counts reported
/// and the price stated beside them; its words handed on as they came, and the answer once, last.
#[test]
fn a_stream_reads_into_the_whole_decoders_answer_however_its_bytes_are_cut() {
    for wire in WIRES {
        let expected = decoded(wire, &whole_of(wire));
        assert!(matches!(expected, SlotAnswer::Served { .. }), "{wire:?}");
        let stream = sse(&records_of(wire, Some(price(1250))));
        for text in [stream.clone(), stream.replace('\n', "\r\n")] {
            let bytes = text.as_bytes();
            let (events, finished) = read(wire, 200, SSE, bytes, &[]);
            assert_eq!(slot(&finished.answer), expected, "{wire:?}");
            assert_eq!(finished.reported.usage, usage_of(&expected), "{wire:?}");
            assert_eq!(finished.reported.price, stated(1250), "{wire:?}");
            assert_eq!(
                (joined_text(&events), finals(&events)),
                (SAID.to_string(), 1),
                "{wire:?}"
            );
            let Some(StreamEvent::Done { message, terminal }) = events.last() else {
                panic!("{wire:?}: the answer comes last");
            };
            let (parts, terminal) = (message.parts.clone(), terminal.clone());
            assert_eq!(SlotAnswer::Served { parts, terminal }, expected, "{wire:?}");
            for cut in 1..bytes.len() {
                let (cut_events, cut_finished) = read(wire, 200, SSE, bytes, &[cut]);
                assert_eq!(cut_finished, finished, "{wire:?}: cut at {cut}");
                assert_eq!(joined_text(&cut_events), SAID, "{wire:?}: cut at {cut}");
                assert_eq!(finals(&cut_events), 1, "{wire:?}: cut at {cut}");
            }
            let every_byte: Vec<usize> = (1..bytes.len()).collect();
            let (_, byte_by_byte) = read(wire, 200, SSE, bytes, &every_byte);
            assert_eq!(byte_by_byte, finished, "{wire:?}: byte by byte");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// However many cuts a stream's bytes are handed in, wherever they fall, it reads as when it
    /// is handed whole: the same end, the same words handed on, one final answer.
    #[test]
    fn however_a_stream_is_cut_it_reads_as_handed_whole(
        at in 0..WIRES.len(),
        crlf in any::<bool>(),
        cuts in proptest::collection::vec(any::<proptest::sample::Index>(), 0..24),
    ) {
        let wire = WIRES[at];
        let stream = sse(&records_of(wire, Some(price(9))));
        let text = if crlf { stream.replace('\n', "\r\n") } else { stream };
        let bytes = text.as_bytes();
        let mut cuts: Vec<usize> = cuts.iter().map(|cut| cut.index(bytes.len())).collect();
        cuts.sort_unstable();
        let (whole_events, whole) = read(wire, 200, SSE, bytes, &[]);
        let (cut_events, cut) = read(wire, 200, SSE, bytes, &cuts);
        prop_assert_eq!(cut, whole);
        prop_assert_eq!(joined_text(&cut_events), joined_text(&whole_events));
        prop_assert_eq!(finals(&cut_events), 1);
    }
}

/// Words are handed on before the answer ends; a call's end comes only with its whole input, with
/// the final answer at the stream's terminator (`[DONE]` after the finish and the usage); one
/// final answer, last, and nothing after it.
#[test]
fn words_are_live_a_calls_end_comes_with_the_final_answer_and_nothing_follows_it() {
    let wire = Wire::Chat;
    let mut reader = reader_of(wire, Transport::Sse);
    reader
        .head(200, &[("content-type".into(), SSE.into())])
        .expect("the head");
    let mut handed = Vec::new();
    for record in chat_records(None) {
        let done = record.1 == "[DONE]";
        let events = events_of(reader.body(sse(&[record]).as_bytes()).expect("a chunk"));
        assert_eq!(
            any_call_end(&events),
            done,
            "a call ends with the final answer alone"
        );
        assert_eq!(finals(&events), usize::from(done));
        handed.extend(events);
    }
    assert!(
        matches!(handed.last(), Some(StreamEvent::Done { .. })),
        "the answer comes last"
    );
    let words = handed
        .iter()
        .position(|event| matches!(event, StreamEvent::TextDelta { .. }));
    let whole_input = |event: &StreamEvent| match event {
        StreamEvent::ToolCallEnd { input, .. } => input == "{\"word\":\"hello\"}",
        _ => false,
    };
    let call_end = handed
        .iter()
        .position(whole_input)
        .expect("a call's end with its whole input");
    assert!(
        words.expect("words") < call_end,
        "words before the answer ends"
    );
    let after = sse(&[chat_chunk(json!({ "content": "More." }), None)]);
    let more = reader.body(after.as_bytes()).expect("a chunk");
    assert!(more.is_empty(), "nothing after the answer");
    let finished = reader.end().expect("the end");
    assert_eq!(slot(&finished.answer), decoded(wire, &chat_whole()));
}

/// A failure the far side tells before any content is classed as it would be whole: a spent
/// quota is `quota_spent` on each wire, told once.
#[test]
fn a_spent_quota_told_before_any_content_is_quota_spent() {
    let chat = json!({
        "error": {
            "message": "You exceeded your current quota.",
            "type": "insufficient_quota",
            "code": "insufficient_quota"
        }
    });
    let messages = json!({
        "type": "error",
        "error": { "type": "billing_error", "message": "Your credit balance is too low." }
    });
    let responses = json!({
        "type": "error",
        "code": "insufficient_quota",
        "message": "You exceeded your current quota."
    });
    let cases = [
        (Wire::Chat, vec![record(None, chat)]),
        (
            Wire::Messages,
            vec![message_start(), record(Some("error"), messages)],
        ),
        (
            Wire::Responses,
            vec![response_created(), record(Some("error"), responses)],
        ),
    ];
    for (wire, records) in cases {
        let (events, finished) = streamed(wire, &records);
        assert_eq!(
            class_of(&finished),
            Some(FailureClass::QuotaSpent),
            "{wire:?}"
        );
        let [StreamEvent::Failed(failure)] = events.as_slice() else {
            panic!("{wire:?}: one failure handed on");
        };
        assert_eq!(failure.class, FailureClass::QuotaSpent, "{wire:?}");
        assert_eq!(finished.reported, Reported::default(), "{wire:?}");
    }
}

/// What cuts an answer that began is `cut_after_send`, never a finished answer, never a class
/// that hands on, told once: an error after the first words, an event that does not read, bytes
/// that are no UTF-8, a stream that ends before its terminator or inside a record.
#[test]
fn a_late_error_an_unreadable_event_or_no_terminator_cuts_the_answer() {
    for wire in WIRES {
        let records = records_of(wire, None);
        let error = match wire {
            Wire::Chat => record(None, json!({ "error": { "type": "server_error" } })),
            Wire::Messages => {
                let error = json!({ "type": "error", "error": { "type": "rate_limit_error" } });
                record(Some("error"), error)
            }
            _ => record(
                Some("error"),
                json!({ "type": "error", "code": "rate_limit_exceeded" }),
            ),
        };
        assert_cut(
            wire,
            &after_first_words(&records, error),
            "an error after the first words",
        );
        let not_json = (None, "{not json".to_string());
        assert_cut(
            wire,
            &after_first_words(&records, not_json),
            "an event that does not read",
        );
        let no_object = (None, "[1, 2]".to_string());
        assert_cut(
            wire,
            &after_first_words(&records, no_object),
            "an event that is no object",
        );
        assert_cut(wire, &records[..records.len() - 1], "no terminator");
        let mut bytes = sse(&after_first_words(&records, (None, "{}".into()))).into_bytes();
        bytes.extend_from_slice(b"data: {\"a\": \"\xff\"}\n\n");
        let (events, finished) = read(wire, 200, SSE, &bytes, &[]);
        assert_eq!(
            class_of(&finished),
            Some(FailureClass::CutAfterSend),
            "{wire:?}: no UTF-8"
        );
        assert_eq!(finals(&events), 1, "{wire:?}: no UTF-8");
        let inside = format!("{}data: {{\"type\":", sse(&records[..records.len() - 1]));
        let (_, finished) = read(wire, 200, SSE, inside.as_bytes(), &[]);
        assert_eq!(
            class_of(&finished),
            Some(FailureClass::CutAfterSend),
            "{wire:?}: inside"
        );
    }
}

/// A whole message the far side sends beside its events must say what the events said: one that
/// says otherwise cuts the answer (its words are never added to the answer); one that agrees
/// changes nothing. A Messages opening that carries its content is no event the reader takes.
#[test]
fn a_snapshot_that_says_otherwise_cuts_the_answer_and_one_that_agrees_changes_nothing() {
    let records = chat_records(None);
    let (head, terminator) = records.split_at(records.len() - 1);
    let beside = |message: Json| {
        let chunk = json!({ "id": "c1", "choices": [{ "index": 0, "message": message }] });
        vec![record(None, chunk)]
    };
    let other = beside(json!({ "role": "assistant", "content": "Something else." }));
    let with_other = [head, &other, terminator].concat();
    assert_cut(
        Wire::Chat,
        &with_other,
        "a Chat message that says otherwise",
    );
    let other = beside(json!({ "role": "assistant", "reasoning_content": "Think again." }));
    let with_other = [head, &other, terminator].concat();
    assert_cut(
        Wire::Chat,
        &with_other,
        "a Chat message whose reasoning says otherwise",
    );
    let agreeing = json!({
        "role": "assistant",
        "content": SAID,
        "reasoning_content": "Think first.",
        "tool_calls": [chat_call()]
    });
    let agreeing = beside(agreeing);
    let (_, finished) = streamed(Wire::Chat, &[head, &agreeing, terminator].concat());
    assert_eq!(slot(&finished.answer), decoded(Wire::Chat, &chat_whole()));
    let mut records = responses_records(None);
    let mut otherwise = responses_whole();
    otherwise["output"][0]["content"][0]["text"] = json!("Something else.");
    let last = records.len() - 1;
    records[last] = response_ended("response.completed", otherwise);
    assert_cut(
        Wire::Responses,
        &records,
        "a Responses output that says otherwise",
    );
    let mut records = messages_records(None);
    let content = json!([{ "type": "text", "text": "Something else." }]);
    let opening = json!({ "id": "m1", "role": "assistant", "content": content });
    let start = json!({ "type": "message_start", "message": opening });
    records[0] = record(Some("message_start"), start);
    assert_cut(
        Wire::Messages,
        &records,
        "a Messages opening with its content",
    );
}

/// A call cut before its input is whole never ends: no call's end is handed on, and the answer
/// is cut.
#[test]
fn a_call_cut_before_its_input_is_whole_never_ends() {
    let records = chat_records(None);
    let opened = records
        .iter()
        .position(|(_, data)| data.contains("tool_calls"))
        .expect("a call");
    let block = json!({ "type": "tool_use", "id": "toolu_1", "name": "lookup", "input": {} });
    let fragment = json!({ "type": "input_json_delta", "partial_json": "{\"word\":" });
    let messages = vec![
        message_start(),
        block_start(0, block),
        block_delta(0, fragment),
    ];
    for (wire, records) in [
        (Wire::Chat, records[..=opened].to_vec()),
        (Wire::Messages, messages),
    ] {
        let (events, finished) = streamed(wire, &records);
        let fragment = |event: &StreamEvent| matches!(event, StreamEvent::ToolCallDelta { .. });
        assert!(events.iter().any(fragment), "{wire:?}");
        assert!(!any_call_end(&events), "{wire:?}");
        assert_eq!(
            class_of(&finished),
            Some(FailureClass::CutAfterSend),
            "{wire:?}"
        );
    }
}

/// A Responses answer the far side ended `incomplete` at its cap finishes `length`, with the
/// counts of its terminal; a Chat finish with no usage after it ends at `[DONE]` with none.
#[test]
fn the_terminators_keep_the_finish_and_the_last_counts() {
    let mut whole = responses_whole();
    whole["status"] = json!("incomplete");
    whole["incomplete_details"] = json!({ "reason": "max_output_tokens" });
    let mut records = responses_records(None);
    let last = records.len() - 1;
    records[last] = response_ended("response.incomplete", whole.clone());
    let (_, finished) = streamed(Wire::Responses, &records);
    let answer = slot(&finished.answer);
    assert_eq!(finish_of(&answer), Some((Finish::Length, true)));
    assert_eq!(answer, decoded(Wire::Responses, &whole));
    assert_eq!(finished.reported.usage, usage_of(&answer));
    let mut records = chat_records(None);
    records.remove(records.len() - 2);
    let (_, finished) = streamed(Wire::Chat, &records);
    assert_eq!(
        finish_of(&slot(&finished.answer)),
        Some((Finish::ToolCalls, false))
    );
    assert_eq!(finished.reported, Reported::default());
}
