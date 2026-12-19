//! A generation to a server the Owner names in `<pack>.servers` (row
//! wire-serves-named-generations), for the three wires with a generation path: Chat, Messages and
//! Responses. `serve` sends it (`WireBody::serve_named`); `GenerationReader` reads its answer.
//!
//! Ruling 0409 §3: the send reads the map in force as every Setting is read. Who may write an
//! entry was judged when it was written (`core-setting`, `may_change`: the Owner, one under a
//! Grant of his that names the key, or anyone once the Owner moved the mark), so the send asks no
//! origin and no Owner. No default, preset or pack names a server: only an entry of the map does,
//! by the name a route gives as its provider (`Route::provider`), and the route pins the entry's
//! host and base. What does not match, a raw control of the transport, the login or the route,
//! and a stream the model cannot take are answered before anything is sent. One request leaves,
//! by the wire's awaited `named_send`, whole or streamed alike; the act's run again reads the
//! outcome the core kept of it before any Setting, and selects, asks and sends nothing again.
//!
//! Ruling 0654: the reader decodes an answer once, a whole one by the codec's own decoder, a
//! stream by the codec's own stream, into ONE final answer and what the far side reported of it:
//! the usage of that answer's terminal, and a price only as the far side stated it.

use super::{SEND_NOT_CONFIRMED, WireBody, answered, bounded, codecs, failed, kinds};
use crate::Wire;
use crate::declaration::{defaults, operation};
use crate::forms::{
    Failure, FailureClass, Part, Served, SlotAnswer, SlotRequest, StreamEvent, Usage, WireReply,
    WireRequest, WireResult,
};
use crate::requests::{SERVERS, generation_path};
use crate::wire_common::{EventData, EventRecord};
use crate::{chat, keys, messages, responses, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::outside::named::{
    Endpoint, Finished, Frame, Outcome, Piece, Price, Quote, Reader, Reported, Transport,
    Usage as Counted,
};
use core_pack_api::{
    ActContext, Answer, CoreCalls, FarAnswer, LoginUse, PortAnswer, PortCall, RequestFrame,
};
use serde_json::Value;

#[cfg(test)]
mod tests;

/// The last segment of the awaited operation a named generation leaves by:
/// `<pack>.provider.named_send`.
const NAMED_SEND: &str = "named_send";

/// The controls a named send keeps for its entry and its codec: the stream and the transport, the
/// login, the host, the path and the headers. A parameter of one, or a field of one in a
/// provider's options of any namespace, in any case, is refused before anything is built.
const RAW_CONTROLS: [&str; 7] = [
    "stream",
    "transport",
    "authorization",
    "host",
    "path",
    "headers",
    "extra_headers",
];

/// The bound of a refusal's message the Chat decoder is handed: the reader reaches no Setting, so
/// it is the key's default (`wire_chat.refusal_message_max_bytes`).
const REFUSAL_MAX: usize = defaults::CHAT_REFUSAL_MESSAGE_MAX_BYTES as usize;

impl WireBody {
    /// `serve` of a generation whose route names an entry of `<pack>.servers`: `None` when the
    /// wire has no generation path or the route names no entry, and the legacy send serves it as
    /// before. The outcome the core kept of this act's named send comes first: a run again
    /// answers it, before any Setting is read.
    pub(super) fn serve_named(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        core: &dyn CoreCalls,
    ) -> Option<Result<Answer, Refusal>> {
        generation_path(self.wire)?;
        if let Some(outcome) = core.named_outcome() {
            return Some(self.named_again(outcome));
        }
        let servers = cx.settings.get(&self.wire.name(SERVERS))?.as_map()?;
        let entry = servers.get(&request.route.provider)?;
        Some(self.send_named(cx, request, entry, core))
    }

    /// `CompiledBody::named_reader`: a reader for a frame of this wire's own `<pack>.servers`, of
    /// a wire with a generation path; none for any other frame.
    pub(super) fn reader_for(&self, frame: &Frame) -> Option<Box<dyn Reader>> {
        generation_path(self.wire)?;
        if frame.key != self.wire.name(SERVERS) {
            return None;
        }
        Some(Box::new(GenerationReader::new(self.wire, frame.transport)))
    }

    /// The answer of the named send this act started, as the core kept it: the reader's answer
    /// as its very bytes; a send that surely did not leave, with its word; one nobody can tell of.
    fn named_again(&self, outcome: Outcome) -> Result<Answer, Refusal> {
        match outcome {
            Outcome::Finished(finished) => self.kept(finished.answer),
            Outcome::Failed { word } => Ok(answered(&failed(not_sent(&word), word.as_str()))),
            Outcome::Unknown => Ok(answered(&failed(
                FailureClass::CutAfterSend,
                SEND_NOT_CONFIRMED,
            ))),
        }
    }

    /// Bytes the reader made, answered as they are: one port answer and nothing after it.
    fn kept(&self, answer: Vec<u8>) -> Result<Answer, Refusal> {
        let whole =
            postcard::take_from_bytes::<SlotAnswer>(&answer).is_ok_and(|(_, rest)| rest.is_empty());
        if !whole {
            return Err(self.refusal(words::UNREADABLE, "the kept answer is no port answer"));
        }
        Ok(Answer {
            output: answer,
            ..Answer::default()
        })
    }

    /// One named send: admitted and built, then the awaited operation, once, stating the call's
    /// deadline. A refusal proves the request did not leave, but `gate.send_not_confirmed`, an
    /// end nobody can tell (as the legacy awaited send reads it); a hold keeps the act waiting.
    fn send_named(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        entry: &Setting,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame = match self.named_frame(cx, request, entry) {
            Ok(frame) => frame,
            Err(answer) => return Ok(answered(&answer)),
        };
        let call = PortCall::new(self.wire.provider_port(), operation(self.wire, NAMED_SEND));
        let call = match request.deadline {
            Some(deadline) => call.until(deadline),
            None => call,
        };
        match core.call_port(&call, &frame.encode(), None) {
            PortAnswer::Refused(refusal) => {
                let word = refusal.word;
                Ok(answered(&failed(not_sent(&word), word.as_str())))
            }
            answer => match self.far_answer(answer) {
                Ok(far) => self.read_at_once(frame.transport, &far),
                Err(answer) => answer,
            },
        }
    }

    /// A far answer handed back inside the act, read by the reader a kept one is read by.
    fn read_at_once(&self, transport: Transport, far: &FarAnswer) -> Result<Answer, Refusal> {
        let mut reader = GenerationReader::new(self.wire, transport);
        reader.head(far.status, &far.headers)?;
        reader.body(&far.body)?;
        let finished = reader.end()?;
        Ok(Answer {
            output: finished.answer,
            ..Answer::default()
        })
    }

    /// The frame of a named send, or the answer that ends the call before anything is sent.
    fn named_frame(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        entry: &Setting,
    ) -> Result<Frame, SlotAnswer> {
        self.admit_named(request)?;
        let refused = |detail: &str| failed(FailureClass::RouteRefused, detail);
        let endpoint = Endpoint::parse(entry).map_err(|_| refused("server entry"))?;
        let login = pinned(request, &endpoint)?;
        if request.deadline.is_some_and(|deadline| cx.at >= deadline) {
            return Err(failed(FailureClass::Timeout, "deadline"));
        }
        let built = self.build_named(cx, request, endpoint.transport == Transport::Sse);
        let built = built.map_err(|failure| SlotAnswer::Failed(bounded(failure)))?;
        let path = endpoint
            .path(&built.path)
            .map_err(|_| refused("server path"))?;
        Ok(frame(
            self.wire,
            request,
            &endpoint,
            login,
            WireRequest { path, ..built },
        ))
    }

    /// What a named send carries: this wire's kind and codec, and no raw control of the
    /// transport, the login or the route (`RAW_CONTROLS`).
    fn admit_named(&self, request: &SlotRequest) -> Result<(), SlotAnswer> {
        if !kinds(self.wire).contains(&request.kind) {
            return Err(failed(FailureClass::Unsupported, "kind"));
        }
        if !codecs(self.wire).contains(&request.route.codec.as_str()) {
            return Err(failed(FailureClass::Unsupported, "codec"));
        }
        if writes_raw_control(request) {
            return Err(failed(FailureClass::Unsupported, "raw control"));
        }
        Ok(())
    }

    /// The codec's own request, whole or streamed: what its public builder makes of the request,
    /// with the wire's Settings in force as the legacy build reads them.
    fn build_named(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        stream: bool,
    ) -> WireResult<WireRequest> {
        let limits = &request.limits;
        // As the legacy build: a mask needs a wire that carries one, and none of these does.
        if super::parts(request).any(|part| matches!(part, Part::ImageMask { .. })) {
            return Err(unsupported("mask"));
        }
        match self.wire {
            Wire::Chat => chat::build_request(request, limits, stream),
            Wire::Messages => {
                let most = self.number(cx, &keys::MESSAGES_MAX_OUTPUT_TOKENS);
                messages::build_request(request, limits, most, stream)
            }
            Wire::Responses => {
                let store = self.switch(cx, &keys::RESPONSES_STORE_AT_PROVIDER);
                let chain = responses::ResponsesChain::default();
                let turn = responses::build_turn(request, limits, &chain, store, stream);
                turn.map(|turn| turn.request)
            }
            _ => Err(unsupported("codec")),
        }
    }
}

fn unsupported(detail: &str) -> Failure {
    Failure {
        detail: detail.into(),
        ..Failure::of(FailureClass::Unsupported)
    }
}

/// The class of a send's end with `word`: it did not leave, but for the word nobody can tell by.
fn not_sent(word: &Name) -> FailureClass {
    if word.as_str() == SEND_NOT_CONFIRMED {
        FailureClass::CutAfterSend
    } else {
        FailureClass::NotSent
    }
}

/// True when the request writes a control `RAW_CONTROLS` names: as a parameter, or as a field
/// of a provider's options of any namespace.
fn writes_raw_control(request: &SlotRequest) -> bool {
    let raw = |key: &String| {
        RAW_CONTROLS
            .iter()
            .any(|control| key.eq_ignore_ascii_case(control))
    };
    let in_options = |text: &String| {
        let options = serde_json::from_str::<Value>(text).ok();
        let fields = options.as_ref().and_then(Value::as_object);
        fields.is_some_and(|fields| fields.keys().any(raw))
    };
    request.params.keys().any(raw) || request.provider_options.values().any(in_options)
}

/// The route's pins against the entry it names: the entry's authority and base, and a login
/// only as the entry names one (a route that names none: the entry's). The handles to carry.
fn pinned(request: &SlotRequest, endpoint: &Endpoint) -> Result<Option<(Id, Id)>, SlotAnswer> {
    let route = &request.route;
    if route.host.as_deref() != Some(endpoint.host.as_str()) {
        return Err(failed(FailureClass::RouteRefused, "server host"));
    }
    if route.base_path.trim_end_matches('/') != endpoint.base {
        return Err(failed(FailureClass::RouteRefused, "server path"));
    }
    let named = endpoint.login.zip(endpoint.account);
    match route.login {
        Some(handle) if named != Some((handle.login, handle.account)) => {
            Err(failed(FailureClass::RouteRefused, "server account"))
        }
        _ => Ok(named),
    }
}

/// The named frame of a built request: to the entry's authority, at its path, with the codec's
/// headers (and `accept` for a stream), the login only as the entry names it, sent to that
/// authority alone; no query of its own and no look-up.
fn frame(
    wire: Wire,
    request: &SlotRequest,
    endpoint: &Endpoint,
    login: Option<(Id, Id)>,
    built: WireRequest,
) -> Frame {
    let quote = quote(wire, request, &built.body);
    let mut headers = built.headers;
    if endpoint.transport == Transport::Sse {
        headers.push(("accept".into(), "text/event-stream".into()));
    }
    let destination = Destination {
        host: endpoint.host.clone(),
        subdomains: false,
    };
    let login = login.map(|(login, account)| LoginUse {
        login,
        account,
        destination,
    });
    let sent = RequestFrame {
        host: endpoint.host.clone(),
        method: built.method,
        path: built.path,
        query: built.query,
        headers,
        body: built.body,
        login,
        look_up: None,
    };
    Frame {
        key: wire.name(SERVERS),
        name: request.route.provider.clone(),
        digest: endpoint.digest,
        transport: endpoint.transport,
        request: sent,
        quote,
    }
}

/// The quote of a named request: the model asked; the context's tokens bounded by the window
/// the offer's model states (the body counts no tokens; none stated, no bound); the cap the
/// request writes, else the model's own, else none.
fn quote(wire: Wire, request: &SlotRequest, body: &[u8]) -> Quote {
    let stated = |count: u64| Some(count).filter(|count| (1..u64::MAX).contains(count));
    let field = if wire == Wire::Responses {
        "max_output_tokens"
    } else {
        "max_tokens"
    };
    let sent = serde_json::from_slice::<Value>(body).ok();
    let cap = sent
        .as_ref()
        .and_then(|sent| sent.get(field))
        .and_then(Value::as_u64);
    let limits = &request.limits;
    Quote {
        model: request.model.clone(),
        context_tokens: stated(limits.context_tokens).unwrap_or(u64::MAX),
        max_output_tokens: cap.or(stated(limits.max_output_tokens)).unwrap_or(u64::MAX),
    }
}

/// The reader of ONE named generation's answer: the head once, the chunks in order, the end
/// once. It is handed bytes and answers bytes: it reaches no Setting, no core and no login.
pub(super) struct GenerationReader {
    wire: Wire,
    transport: Transport,
    read: Read,
}

/// How far an answer is read.
enum Read {
    /// No head yet.
    Head,
    /// A whole answer, or one with a status of no success, gathered for its end.
    Whole {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    /// A stream of server-sent events, read as it comes.
    Events(Box<Events>),
    /// The end is read.
    Ended,
}

impl GenerationReader {
    pub(super) fn new(wire: Wire, transport: Transport) -> GenerationReader {
        GenerationReader {
            wire,
            transport,
            read: Read::Head,
        }
    }

    /// Whether a successful answer is a stream: its content type says so, else the entry's
    /// transport does.
    fn streams(&self, headers: &[(String, String)]) -> bool {
        let named = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"));
        let kind = named
            .map(|(_, value)| value.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if kind.starts_with("text/event-stream") {
            return true;
        }
        !kind.contains("json") && self.transport == Transport::Sse
    }

    /// A whole answer: a status of no success classed as the legacy send classes it, else the
    /// codec's own decoder; with the price the answer states.
    fn whole(
        &self,
        status: u16,
        headers: &[(String, String)],
        body: &[u8],
    ) -> (SlotAnswer, Option<Price>) {
        let reply = WireReply {
            status,
            headers,
            body,
        };
        if !(200..300).contains(&status) {
            let failure = match self.wire {
                Wire::Messages => messages::classify_status(reply),
                _ => chat::classify_status(reply),
            };
            return (SlotAnswer::Failed(bounded(failure)), None);
        }
        let Ok(json) = serde_json::from_slice::<Value>(body) else {
            return (failed(FailureClass::Empty, "answer is not JSON"), None);
        };
        let decoded = match self.wire {
            Wire::Chat => chat::parse_response(&json, REFUSAL_MAX),
            Wire::Messages => messages::parse_response(&json),
            _ => responses::parse_output(&json),
        };
        (slot_answer(decoded), stated_price(&json))
    }
}

impl Reader for GenerationReader {
    fn head(&mut self, status: u16, headers: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        if !matches!(self.read, Read::Head) {
            return Err(out_of_order(self.wire));
        }
        self.read = if (200..300).contains(&status) && self.streams(headers) {
            Read::Events(Box::new(Events::new(self.wire)))
        } else {
            Read::Whole {
                status,
                headers: headers.to_vec(),
                body: Vec::new(),
            }
        };
        Ok(Vec::new())
    }

    fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal> {
        match &mut self.read {
            Read::Whole { body, .. } => {
                body.extend_from_slice(chunk);
                Ok(Vec::new())
            }
            Read::Events(events) => Ok(events.chunk(chunk)),
            Read::Head | Read::Ended => Err(out_of_order(self.wire)),
        }
    }

    fn end(&mut self) -> Result<Finished, Refusal> {
        let (answer, price) = match std::mem::replace(&mut self.read, Read::Ended) {
            Read::Whole {
                status,
                headers,
                body,
            } => self.whole(status, &headers, &body),
            Read::Events(mut events) => (events.finish(), events.price.take()),
            Read::Head | Read::Ended => return Err(out_of_order(self.wire)),
        };
        let reported = reported(&answer, price);
        let answer = postcard::to_allocvec(&answer).expect("plain data");
        Ok(Finished { answer, reported })
    }
}

/// The refusal of a reader handed an answer out of its order: one head, the chunks, one end.
fn out_of_order(wire: Wire) -> Refusal {
    let why = "a named answer is read as one head, its chunks, then one end";
    Refusal::new(wire.name(words::UNREADABLE), why)
}

/// A decoded answer as the port's.
fn slot_answer(decoded: WireResult<Served>) -> SlotAnswer {
    match decoded {
        Ok((parts, terminal)) => SlotAnswer::Served { parts, terminal },
        Err(failure) => SlotAnswer::Failed(bounded(failure)),
    }
}

/// What the far side reported of an answer: the usage of its terminal (a failure has none), and
/// the price it stated.
fn reported(answer: &SlotAnswer, price: Option<Price>) -> Reported {
    let usage = match answer {
        SlotAnswer::Served { terminal, .. } => terminal.usage.map(counted),
        SlotAnswer::Failed(_) => None,
    };
    Reported { usage, price }
}

/// The five counts of a usage, each as the far side stated it: cached tokens inside the input,
/// reasoning tokens inside the output.
fn counted(usage: Usage) -> Counted {
    Counted {
        input_tokens: usage.input.total,
        cache_read_tokens: usage.input.cache_read,
        cache_write_tokens: usage.input.cache_write,
        output_tokens: usage.output.total,
        reasoning_tokens: usage.output.reasoning,
    }
}

/// The price a reply or an event states: `price`, a whole `amount` in a `unit` that is a name.
/// An amount that is no whole number of the unit (a fraction, a negative, past the largest) is
/// no price: never rounded. None stated is none.
fn stated_price(at: &Value) -> Option<Price> {
    let price = at.get("price")?;
    let amount = price.get("amount")?.as_u64()?;
    let unit = Name::parse(price.get("unit")?.as_str()?).ok()?;
    Some(Price { amount, unit })
}

/// A stream being read: its framer and the codec's own stream, what the far side stated beside
/// them, and the one final answer once it is reached.
struct Events {
    wire: Wire,
    data: EventData,
    codec: Codec,
    /// An event of the answer was handed on: a failure after it is no failure before content.
    progressed: bool,
    /// The events that close the answer (its parts' ends and `Done`), until its terminator.
    closing: Vec<StreamEvent>,
    /// The last usage a Chat chunk reported: the last counts stand, past the codec's finish too.
    usage: Option<Usage>,
    /// The price the far side stated last.
    price: Option<Price>,
    /// The last whole message the far side sent beside its events.
    snapshot: Option<Snapshot>,
    /// The one final answer: nothing is read after it.
    end: Option<SlotAnswer>,
}

/// The codec's own stream of a wire.
enum Codec {
    Chat(chat::ChatStream),
    Messages(messages::MessagesStream),
    Responses(responses::ResponsesStream),
}

impl Codec {
    fn push(&mut self, event: Value) -> WireResult<Vec<StreamEvent>> {
        match self {
            Codec::Chat(stream) => stream.push_chunk(event),
            Codec::Messages(stream) => stream.push_event(event),
            Codec::Responses(stream) => stream.push_event(&event),
        }
    }
}

impl Events {
    fn new(wire: Wire) -> Events {
        let codec = match wire {
            Wire::Messages => Codec::Messages(messages::MessagesStream::new()),
            Wire::Responses => Codec::Responses(responses::ResponsesStream::new()),
            _ => Codec::Chat(chat::ChatStream::new()),
        };
        Events {
            wire,
            data: EventData::new(),
            codec,
            progressed: false,
            closing: Vec::new(),
            usage: None,
            price: None,
            snapshot: None,
            end: None,
        }
    }

    /// The pieces of one chunk: each record its blank line completes, in order.
    fn chunk(&mut self, chunk: &[u8]) -> Vec<Piece> {
        let records = self.data.push(chunk);
        records
            .into_iter()
            .flat_map(|record| self.record(record))
            .collect()
    }

    /// One record. Nothing is read after the final answer; a record that does not read (no
    /// UTF-8, no JSON object) cuts the answer; `[DONE]` is the Chat stream's terminator; a
    /// record of no data is none.
    fn record(&mut self, record: WireResult<EventRecord>) -> Vec<Piece> {
        if self.end.is_some() {
            return Vec::new();
        }
        let Ok(record) = record else {
            return self.cut("event");
        };
        let data = record.data.trim();
        if data.is_empty() {
            return Vec::new();
        }
        if data == "[DONE]" {
            return self.terminator();
        }
        match serde_json::from_str::<Value>(data) {
            Ok(Value::Object(mut event)) => {
                // The `event:` line names the type an event of Messages or Responses leaves out.
                if let Some(named) = record.event.filter(|_| self.wire != Wire::Chat) {
                    event.entry("type").or_insert(Value::String(named));
                }
                self.event(Value::Object(event))
            }
            _ => self.cut("event"),
        }
    }

    /// One event of the far side's own form, through the codec's stream. A failure the far side
    /// tells before any content is classed as the codec classes it; after content it cuts the
    /// answer, as an event the codec cannot read does.
    fn event(&mut self, event: Value) -> Vec<Piece> {
        self.note(&event);
        let told = self.tells_failure(&event);
        if told && self.progressed {
            return self.cut("late error");
        }
        match self.codec.push(event) {
            Ok(events) => self.pass(events),
            Err(failure) if told || self.blank(&failure) => self.fail(failure),
            Err(_) => self.cut("event"),
        }
    }

    /// What the far side states beside the codec's reading: a price where its wire states one,
    /// the last usage of a Chat chunk, a whole message beside the events.
    fn note(&mut self, event: &Value) {
        match (self.wire, kind(event)) {
            (Wire::Chat, _) => self.note_chunk(event),
            (Wire::Messages, "message_delta") => self.note_price(event),
            (Wire::Responses, "response.completed" | "response.incomplete") => {
                let response = event.get("response").unwrap_or(&Value::Null);
                self.note_price(response);
                let output = response.get("output").and_then(Value::as_array);
                if output.is_some_and(|output| !output.is_empty()) {
                    self.snapshot = Some(Snapshot::of(responses::parse_output(response)));
                }
            }
            _ => {}
        }
    }

    /// A Chat chunk's usage and the price stated with it, and a whole `message` in its choice.
    fn note_chunk(&mut self, chunk: &Value) {
        if let Some(usage) = chunk.get("usage").filter(|usage| !usage.is_null()) {
            self.usage = Some(chat::parse_usage(usage));
            self.note_price(chunk);
        }
        let message = chunk
            .pointer("/choices/0/message")
            .filter(|message| message.is_object());
        if let Some(message) = message {
            self.snapshot = Some(Snapshot::of_chat(message));
        }
    }

    fn note_price(&mut self, at: &Value) {
        if at.get("price").is_some_and(|price| !price.is_null()) {
            self.price = stated_price(at);
        }
    }

    /// An event that tells a failure of the far side, as the codec's stream classes one.
    fn tells_failure(&self, event: &Value) -> bool {
        match self.wire {
            Wire::Chat => event
                .get("error")
                .is_some_and(|error| error.is_object() || error.is_string()),
            Wire::Messages => kind(event) == "error",
            _ => matches!(kind(event), "error" | "response.failed"),
        }
    }

    /// The codec's events, handed on as they come; the `Done` and the ends of parts that close
    /// the answer with it are held for the answer's terminator: a Chat stream's `[DONE]`, at
    /// once for the others, whose terminator is the event that made them.
    fn pass(&mut self, mut events: Vec<StreamEvent>) -> Vec<Piece> {
        if events.is_empty() {
            return Vec::new();
        }
        self.progressed = true;
        let closing = events.split_off(closing_at(&events));
        let mut pieces: Vec<Piece> = events.iter().map(piece).collect();
        if !closing.is_empty() {
            self.closing = closing;
            if self.wire != Wire::Chat {
                pieces.extend(self.release());
            }
        }
        pieces
    }

    /// `[DONE]`, the end of a Chat stream: it releases the answer the finish made (a finish no
    /// usage followed ends here); a Chat stream with no finish before it was cut. The other
    /// wires end with an event of their own: theirs is read past.
    fn terminator(&mut self) -> Vec<Piece> {
        let Codec::Chat(stream) = &mut self.codec else {
            return Vec::new();
        };
        let mut pieces = Vec::new();
        if self.closing.is_empty() {
            match stream.finish_eof() {
                Ok(events) => pieces = self.pass(events),
                Err(failure) if self.blank(&failure) => return self.fail(failure),
                Err(_) => return self.cut("event"),
            }
        }
        if self.closing.is_empty() {
            pieces.extend(self.cut("no finish"));
        } else {
            pieces.extend(self.release());
        }
        pieces
    }

    /// The held closing events, as the final answer they make; a whole message the far side
    /// sent beside the events that says otherwise cuts the answer instead.
    fn release(&mut self) -> Vec<Piece> {
        let mut closing = std::mem::take(&mut self.closing);
        let Some(StreamEvent::Done { message, terminal }) = closing.last_mut() else {
            return self.cut("no finish");
        };
        if self.contradicts(&message.parts) {
            return self.cut("final snapshot");
        }
        if self.wire == Wire::Chat && self.usage.is_some() {
            terminal.usage = self.usage;
        }
        let (parts, terminal) = (message.parts.clone(), terminal.clone());
        self.end = Some(SlotAnswer::Served { parts, terminal });
        closing.iter().map(piece).collect()
    }

    /// True when a whole message the far side sent beside its events says other than `parts`.
    fn contradicts(&self, parts: &[Part]) -> bool {
        match &self.snapshot {
            None => false,
            Some(Snapshot::Unreadable) => true,
            Some(Snapshot::Said(said)) => said.contradicts(&Said::of(parts)),
        }
    }

    /// A failure the codec's stream finds in an answer that says nothing (`empty`,
    /// `content_filtered`): classed as the whole decoder classes it, unless a whole message the
    /// far side sent beside the events says something.
    fn blank(&self, failure: &Failure) -> bool {
        let blank = matches!(
            failure.class,
            FailureClass::Empty | FailureClass::ContentFiltered
        );
        blank && !self.contradicts(&[])
    }

    fn cut(&mut self, detail: &str) -> Vec<Piece> {
        self.fail(Failure {
            detail: detail.into(),
            ..Failure::of(FailureClass::CutAfterSend)
        })
    }

    /// The final answer, a failure: what was held for a finish is dropped, and the failure is
    /// the last event handed on.
    fn fail(&mut self, failure: Failure) -> Vec<Piece> {
        if self.end.is_some() {
            return Vec::new();
        }
        self.closing.clear();
        let failure = bounded(failure);
        self.end = Some(SlotAnswer::Failed(failure.clone()));
        vec![piece(&StreamEvent::Failed(failure))]
    }

    /// The final answer at the end of the body: a stream that ends before its terminator, or
    /// inside a record, was cut.
    fn finish(&mut self) -> SlotAnswer {
        if let Some(answer) = &self.end {
            return answer.clone();
        }
        let inside = std::mem::take(&mut self.data).finish().is_err();
        failed(
            FailureClass::CutAfterSend,
            if inside {
                "truncated event"
            } else {
                "no terminator"
            },
        )
    }
}

/// The type an event of Messages or Responses names.
fn kind(event: &Value) -> &str {
    event
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Where the events that close an answer start in a batch that ends in `Done`: the `Done` and
/// the ends of parts just before it. The length of a batch that does not end in `Done`.
fn closing_at(events: &[StreamEvent]) -> usize {
    let Some((StreamEvent::Done { .. }, before)) = events.split_last() else {
        return events.len();
    };
    before.len()
        - before
            .iter()
            .rev()
            .take_while(|event| ends_a_part(event))
            .count()
}

fn ends_a_part(event: &StreamEvent) -> bool {
    matches!(
        event,
        StreamEvent::TextEnd { .. }
            | StreamEvent::ReasoningEnd { .. }
            | StreamEvent::ToolCallEnd { .. }
            | StreamEvent::ToolResultEnd { .. }
            | StreamEvent::ImageEnd { .. }
    )
}

/// An event as the core is handed it: the port's own form, and the model's words it carries.
fn piece(event: &StreamEvent) -> Piece {
    let bytes = postcard::to_allocvec(event).expect("plain data");
    Piece {
        event: bytes,
        content: carried(event),
    }
}

/// The model's words an event carries: a delta's, a call's whole input, a finished message's.
fn carried(event: &StreamEvent) -> String {
    match event {
        StreamEvent::TextDelta { text, .. } | StreamEvent::ReasoningDelta { text, .. } => {
            text.clone()
        }
        StreamEvent::ToolCallDelta { input_fragment, .. } => input_fragment.clone(),
        StreamEvent::ToolCallEnd { input, .. } => input.clone(),
        StreamEvent::Done { message, .. } => message.parts.iter().map(part_words).collect(),
        _ => String::new(),
    }
}

fn part_words(part: &Part) -> &str {
    match part {
        Part::Text { text, .. } | Part::Reasoning { text, .. } => text,
        Part::ToolCall { input, .. } => input,
        _ => "",
    }
}

/// A whole message the far side sent beside its events: what it says, or that it does not read.
enum Snapshot {
    Said(Said),
    Unreadable,
}

impl Snapshot {
    /// A whole message as the codec's decoder read it: an answer of no words says none. It says
    /// nothing of reasoning: a response holds that as summaries and items the stream gives in
    /// events of their own.
    fn of(decoded: WireResult<Served>) -> Snapshot {
        let parts = match decoded {
            Ok((parts, _)) => parts,
            Err(failure)
                if matches!(
                    failure.class,
                    FailureClass::Empty | FailureClass::ContentFiltered
                ) =>
            {
                Vec::new()
            }
            Err(_) => return Snapshot::Unreadable,
        };
        Snapshot::Said(Said {
            reasoning: None,
            ..Said::of(&parts)
        })
    }

    /// A Chat `message` beside the deltas: its text, its reasoning and its calls where it names
    /// them (read as the whole decoder reads them); it says nothing of what it leaves out.
    fn of_chat(message: &Value) -> Snapshot {
        let words = message
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let reasoning = message
            .get("reasoning_content")
            .or_else(|| message.get("reasoning"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let calls = match message.get("tool_calls") {
            None | Some(Value::Null) => None,
            Some(Value::Array(calls)) => match calls.iter().map(chat_call).collect::<Option<_>>() {
                Some(calls) => Some(calls),
                None => return Snapshot::Unreadable,
            },
            Some(_) => return Snapshot::Unreadable,
        };
        Snapshot::Said(Said {
            words,
            reasoning,
            calls,
        })
    }
}

/// What a message says, for the check of a snapshot: the words of its text joined, the words of
/// its reasoning joined, and each call's id, tool and input as its JSON reads; `None` where a
/// snapshot says nothing.
#[derive(Debug, PartialEq, Eq)]
struct Said {
    words: Option<String>,
    reasoning: Option<String>,
    calls: Option<Vec<(String, String, String)>>,
}

impl Said {
    fn of(parts: &[Part]) -> Said {
        let (mut words, mut reasoning, mut calls) = (String::new(), String::new(), Vec::new());
        for part in parts {
            match part {
                Part::Text { text, .. } => words.push_str(text),
                Part::Reasoning { text, .. } => reasoning.push_str(text),
                Part::ToolCall {
                    call_id,
                    name,
                    input,
                    ..
                } => {
                    calls.push((call_id.clone(), name.clone(), json_again(input)));
                }
                _ => {}
            }
        }
        Said {
            words: Some(words),
            reasoning: Some(reasoning),
            calls: Some(calls),
        }
    }

    /// True when this snapshot says other than `answer`, where it says anything.
    fn contradicts(&self, answer: &Said) -> bool {
        let words = self.words.is_some() && self.words != answer.words;
        let reasoning = self.reasoning.is_some() && self.reasoning != answer.reasoning;
        let calls = self.calls.is_some() && self.calls != answer.calls;
        words || reasoning || calls
    }
}

/// A call of a whole Chat message: its id, its tool and its input.
fn chat_call(call: &Value) -> Option<(String, String, String)> {
    let function = call.get("function")?;
    let arguments = function
        .get("arguments")
        .and_then(Value::as_str)
        .unwrap_or("{}");
    let id = call.get("id")?.as_str()?.to_owned();
    Some((
        id,
        function.get("name")?.as_str()?.to_owned(),
        json_again(arguments),
    ))
}

/// A call's input as its JSON reads, whatever spacing it is written with.
fn json_again(input: &str) -> String {
    let read = serde_json::from_str::<Value>(input);
    read.map_or_else(|_| input.to_owned(), |value| value.to_string())
}
