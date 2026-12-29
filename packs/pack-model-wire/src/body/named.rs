//! One request at a named endpoint. The server map is a Setting in force; authority
//! to change it was checked at write time. Only the chosen entry goes into the frame.

use super::{WireBody, answered, bounded, embedded, failed, send_refused};
use crate::forms::{
    Failure, FailureClass, Message, Part, Route, SlotAnswer, SlotRequest, StreamEvent, Terminal,
    WireReply, WireResult,
};
use crate::requests::{SERVERS, generation_path, servers_path};
use crate::wire_common::{EventData, EventRecord, fail};
use crate::{Wire, chat, embed, messages, responses, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{
    Endpoint, Finished, Frame, Outcome, Piece, Price, Quote, Reader, Reported, Transport, Usage,
};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls, FarAnswer, PortAnswer};
use serde_json::Value as Json;

#[cfg(test)]
mod tests;

pub(super) struct Server<'a> {
    name: &'a str,
    pub endpoint: Endpoint,
}

pub(super) fn entry<'a>(
    wire: Wire,
    cx: &'a ActContext,
    provider: &str,
    route: Option<&str>,
) -> Result<Option<Server<'a>>, SlotAnswer> {
    let Some(map) = servers_path(wire)
        .and_then(|_| cx.settings.get(&wire.name(SERVERS)))
        .and_then(Value::as_map)
    else {
        return Ok(None);
    };
    let refused = || failed(FailureClass::RouteRefused, "named route");
    // A catalogue offer can select its own endpoint. Older maps name only the
    // provider. Never substitute a provider for a malformed selected entry.
    let selected = route.and_then(|name| map.get_key_value(name));
    let Some((name, value)) = selected.or_else(|| map.get_key_value(provider)) else {
        return Ok(None);
    };
    let endpoint = Endpoint::parse(value).map_err(|_| refused())?;
    Ok(Some(Server { name, endpoint }))
}

fn matches_route(endpoint: &Endpoint, route: &Route, name: &str) -> bool {
    let Some(host) = &route.host else {
        return false;
    };
    let base = route
        .base_path
        .strip_suffix('/')
        .unwrap_or(&route.base_path);
    (host == &endpoint.host
        || host == &endpoint.server_name
        || host == &route.provider
        || host == name)
        && base == endpoint.base
        && route.login.map(|h| (h.login, h.account)) == endpoint.login.zip(endpoint.account)
}

// Codec options can also become top-level JSON fields. Do not let either source of
// raw fields choose the transport, route or identity, even if a codec overwrites it.
fn reserved(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().replace('-', "_").as_str(),
        "stream"
            | "stream_options"
            | "transport"
            | "background"
            | "store"
            | "previous_response_id"
            | "host"
            | "url"
            | "base_url"
            | "base_path"
            | "path"
            | "method"
            | "query"
            | "headers"
            | "route"
            | "provider"
            | "server"
            | "endpoint"
            | "codec"
            | "model"
            | "login"
            | "account"
            | "auth"
            | "authorization"
            | "api_key"
            | "x_api_key"
            | "cookie"
    )
}

fn overrides(request: &SlotRequest) -> bool {
    let raw_options = |text: &String| match serde_json::from_str(text) {
        Ok(Json::Object(fields)) => fields.keys().any(|key| reserved(key)),
        _ => false,
    };
    request
        .params
        .keys()
        .chain(request.provider_options.keys())
        .any(|key| reserved(key))
        || request.provider_options.values().any(raw_options)
}

impl WireBody {
    fn named_frame(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        server: Server<'_>,
        chain: &responses::ResponsesChain,
    ) -> WireResult<Frame> {
        let refused = || fail(FailureClass::RouteRefused, "named route");
        let Server { name, endpoint } = server;
        let route = &request.route;
        if route.provider.trim().is_empty()
            || !matches_route(&endpoint, route, name)
            || (self.wire == Wire::Embed && endpoint.transport == Transport::Sse)
        {
            return Err(refused());
        }
        if overrides(request) {
            return Err(fail(FailureClass::InvalidRequest, "named request control"));
        }
        let mut built =
            self.build_request(cx, request, endpoint.transport == Transport::Sse, chain)?;
        built.path = endpoint.path(&built.path).map_err(|_| refused())?;
        // Quote the cap the codec actually wrote, after applying limits and Settings.
        let body: Json = serde_json::from_slice(&built.body).expect("codec wrote JSON");
        let cap = body
            .get("max_tokens")
            .or_else(|| body.get("max_output_tokens"));
        Ok(Frame {
            key: self.wire.name(SERVERS),
            name: name.to_owned(),
            digest: endpoint.digest,
            transport: endpoint.transport,
            request: self.request_frame(route, &endpoint.host, built),
            quote: Quote {
                model: request.model.clone(),
                max_output_tokens: cap.and_then(Json::as_u64).unwrap_or_default(),
                // The slot gives a window size, not a count of the prompt tokens.
                ..Quote::default()
            },
        })
    }

    /// The held act already chose and sent its request. Even its deadline and the
    /// map may have changed. Never start a new attempt to recover a kept answer.
    pub(super) fn resume(
        &self,
        cx: &ActContext,
        view: &dyn View,
        request: &SlotRequest,
        route: Option<&str>,
        core: &dyn CoreCalls,
        outcome: Outcome,
    ) -> Result<Answer, Refusal> {
        match outcome {
            Outcome::Finished(done) if self.wire == Wire::Responses => {
                let (answer, link) = response(&done, self)?;
                let Some((endpoint, id)) = link else {
                    return Ok(answered(&answer));
                };
                let chain = self.chain(cx, view, core, request, route, Some(endpoint))?;
                Ok(chain.finish(cx, request, Some(&id), &answer))
            }
            Outcome::Finished(done) => Ok(Answer {
                output: done.answer,
                ..Answer::default()
            }),
            Outcome::Failed { word } => Ok(send_refused(&word)),
            Outcome::Unknown => Ok(answered(&failed(
                FailureClass::CutAfterSend,
                "send not confirmed",
            ))),
        }
    }

    pub(super) fn send_named(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        server: Server<'_>,
        chain: super::chain::Chain,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame = match self.named_frame(cx, request, server, &chain.prior) {
            Ok(frame) => frame,
            Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        };
        let call = self.port_call(crate::declaration::OP_NAMED_SEND, request.deadline);
        match core.call_port(&call, &frame.encode(), None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(why) => Ok(send_refused(&why.word)),
            PortAnswer::Answered(bytes) => {
                let bad = || self.refusal(words::UNREADABLE, "named reply");
                let far = FarAnswer::read(&bytes).ok_or_else(bad)?;
                let mut reader = reader(self.wire, &frame).ok_or_else(bad)?;
                reader.head(far.status, &far.headers)?;
                reader.body(&far.body)?;
                let (_, done) = reader.end()?;
                let (answer, link) = response(&done, self)?;
                Ok(chain.finish(
                    cx,
                    request,
                    link.as_ref().map(|(_, id)| id.as_str()),
                    &answer,
                ))
            }
            _ => Err(self.refusal(words::ANSWER_NOT_AT_HAND, "the named send was not held")),
        }
    }
}

// Only the private reader-to-act message carries the endpoint and response id.
// Neither is part of the public slot answer.
fn response(
    done: &Finished,
    wire: &WireBody,
) -> Result<(SlotAnswer, Option<(Id, String)>), Refusal> {
    let unreadable = |_| wire.refusal(words::UNREADABLE, "named response");
    let (answer, tail) = postcard::take_from_bytes(&done.answer).map_err(unreadable)?;
    let link = if tail.is_empty() {
        None
    } else {
        Some(postcard::from_bytes(tail).map_err(unreadable)?)
    };
    Ok((answer, link))
}

/// HTTP errors have a whole body even when the request asked for a stream.
struct Reply {
    wire: Wire,
    far: FarAnswer,
    mode: ReplyMode,
    stored_at: Option<Id>,
}

enum ReplyMode {
    Whole,
    Stream(Stream),
    Embed {
        shape: embed::EmbedShape,
        count: usize,
        dimensions: Option<String>,
    },
}

// The reader gets the sent frame, not the slot request. Recover the expected
// count from that request, never from the number of rows in the reply.
fn embed_mode(frame: &Frame) -> Option<ReplyMode> {
    let body: Json = serde_json::from_slice(&frame.request.body).ok()?;
    let path = &frame.request.path;
    let (shape, inputs) = if path.ends_with(embed::COHERE_PATH) {
        (
            embed::EmbedShape::Cohere,
            body.get("texts").or_else(|| body.get("images"))?,
        )
    } else if path.ends_with(embed::OPENAI_PATH) {
        // Infinity and Jina use the same indexed reply and usage as OpenAI.
        (
            embed::EmbedShape::OpenAi,
            body.get("input").or_else(|| body.get("messages"))?,
        )
    } else {
        return None;
    };
    let count = inputs.as_array()?.len();
    (count > 0).then(|| ReplyMode::Embed {
        shape,
        count,
        dimensions: body.get("dimensions").map(Json::to_string),
    })
}

pub(super) fn reader(wire: Wire, frame: &Frame) -> Option<Box<dyn Reader>> {
    servers_path(wire)?;
    if frame.key != wire.name(SERVERS) {
        return None;
    }
    let mode = match frame.transport {
        Transport::Sse => {
            generation_path(wire)?;
            ReplyMode::Stream(Stream::new(wire))
        }
        Transport::Json if wire == Wire::Embed => embed_mode(frame)?,
        Transport::Json => ReplyMode::Whole,
    };
    Some(Box::new(Reply {
        wire,
        far: FarAnswer::default(),
        mode,
        stored_at: (wire == Wire::Responses
            && serde_json::from_slice::<Json>(&frame.request.body).ok()?["store"] == true)
            .then_some(frame.digest),
    }))
}

impl Reader for Reply {
    fn head(&mut self, status: u16, headers: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        self.far.status = status;
        self.far.headers = headers.to_vec();
        if !(200..300).contains(&status) && matches!(self.mode, ReplyMode::Stream(_)) {
            self.mode = ReplyMode::Whole;
        }
        Ok(Vec::new())
    }

    fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal> {
        if let ReplyMode::Stream(stream) = &mut self.mode {
            return Ok(stream.push(chunk));
        }
        self.far.body.extend_from_slice(chunk);
        Ok(Vec::new())
    }

    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        let (pieces, mut done, id) = if let ReplyMode::Stream(stream) = self.mode {
            let id = stream.response_id.clone();
            let (pieces, done) = stream.end();
            (pieces, done, id)
        } else {
            let json = serde_json::from_slice(&self.far.body).unwrap_or(Json::Null);
            let answer = whole(self.wire, &self.far, &json, self.mode);
            let id = json["id"].as_str().map(str::to_owned);
            (Vec::new(), finished(answer, price(&json)), id)
        };
        if let Some(endpoint) = self.stored_at {
            let link = (endpoint, id.unwrap_or_default());
            done.answer
                .extend(postcard::to_allocvec(&link).expect("plain data"));
        }
        Ok((pieces, done))
    }
}

const REFUSAL_BYTES: usize = crate::declaration::defaults::CHAT_REFUSAL_MESSAGE_MAX_BYTES as usize;

fn whole(wire: Wire, far: &FarAnswer, json: &Json, mode: ReplyMode) -> SlotAnswer {
    if !(200..300).contains(&far.status) {
        let reply = WireReply {
            status: far.status,
            headers: &far.headers,
            body: &far.body,
        };
        let failure = match wire {
            Wire::Messages => messages::classify_status(reply),
            _ => chat::classify_status(reply),
        };
        return SlotAnswer::Failed(bounded(failure));
    }
    if let ReplyMode::Embed {
        shape,
        count,
        dimensions,
    } = mode
    {
        return match shape.vectors(json, count) {
            Some(vectors) => embedded(vectors, shape.tokens(json), dimensions.as_deref()),
            None => failed(FailureClass::Empty, "vectors"),
        };
    }
    let served = match wire {
        Wire::Chat => chat::parse_response(json, REFUSAL_BYTES),
        Wire::Messages => messages::parse_response(json),
        Wire::Responses => responses::parse_output(json),
        _ => unreachable!("only generation wires parse whole generation replies"),
    };
    match served {
        Ok((parts, terminal)) => SlotAnswer::Served { parts, terminal },
        Err(failure) => SlotAnswer::Failed(bounded(failure)),
    }
}

fn price(json: &Json) -> Option<Price> {
    let value = json.get("price")?;
    Some(Price {
        amount: value.get("amount")?.as_u64()?,
        unit: Name::parse(value.get("unit")?.as_str()?).ok()?,
    })
}

// The terminal is the only source of counts. The codecs have already included cache
// and reasoning in their totals. Price belongs to the report alone.
fn finished(answer: SlotAnswer, price: Option<Price>) -> Finished {
    let usage = match &answer {
        SlotAnswer::Served { terminal, .. } => terminal.usage.map(|u| Usage {
            input_tokens: u.input.total,
            cache_read_tokens: u.input.cache_read,
            cache_write_tokens: u.input.cache_write,
            output_tokens: u.output.total,
            reasoning_tokens: u.output.reasoning,
        }),
        SlotAnswer::Failed(_) => None,
    };
    Finished {
        answer: postcard::to_allocvec(&answer).expect("slot answer"),
        reported: Reported { usage, price },
    }
}

fn piece(event: StreamEvent) -> Piece {
    let bytes = postcard::to_allocvec(&event).expect("stream event");
    let content = match event {
        StreamEvent::TextDelta { text, .. } | StreamEvent::ReasoningDelta { text, .. } => text,
        StreamEvent::ToolCallDelta { input_fragment, .. } => input_fragment,
        _ => String::new(),
    };
    Piece {
        event: bytes,
        content,
    }
}

fn cut() -> Failure {
    Failure::of(FailureClass::CutAfterSend)
}

struct Stream {
    data: EventData,
    codec: Codec,
    price: Option<Price>,
    progress: bool,
    response_id: Option<String>,
    // Deltas are live. Never release executable tools or Done until the terminator
    // and the framing of the entire stream have both been verified.
    tools: Vec<Piece>,
    result: Option<WireResult<(Message, Terminal)>>,
}

enum Codec {
    Chat(Chat),
    Messages(messages::MessagesStream),
    Responses(Responses),
}

impl Stream {
    fn new(wire: Wire) -> Self {
        let codec = match wire {
            Wire::Chat => Codec::Chat(Chat::default()),
            Wire::Messages => Codec::Messages(messages::MessagesStream::new()),
            Wire::Responses => Codec::Responses(Responses::default()),
            _ => unreachable!("only generation wires have a named stream"),
        };
        Self {
            data: EventData::new(),
            codec,
            price: None,
            progress: false,
            response_id: None,
            tools: Vec::new(),
            result: None,
        }
    }

    fn push(&mut self, chunk: &[u8]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for record in self.data.push(chunk) {
            if matches!(self.result, Some(Err(_))) {
                break;
            }
            match self.read(record) {
                Ok(events) => self.release(events, &mut pieces),
                Err(failure) => self.result = Some(Err(failure)),
            }
        }
        pieces
    }

    fn read(&mut self, record: WireResult<EventRecord>) -> WireResult<Vec<StreamEvent>> {
        let record = record.map_err(|_| cut())?;
        if self.result.is_some() {
            return Err(cut());
        }
        if record.data == "[DONE]" && record.event.is_none() {
            return match &mut self.codec {
                Codec::Chat(chat) => chat.end().map_err(|_| cut()),
                _ => Err(cut()),
            };
        }
        let json: Json = serde_json::from_str(&record.data).map_err(|_| cut())?;
        let kind = json.get("type").and_then(Json::as_str);
        if !json.is_object() || record.event.is_some() && record.event.as_deref() != kind {
            return Err(cut());
        }
        if let Some(price) = price(&json).or_else(|| price(&json["response"])) {
            self.price = Some(price);
        }
        let error = matches!(kind, Some("error" | "response.failed")) || !json["error"].is_null();
        if matches!(kind, Some("response.completed" | "response.incomplete")) {
            self.response_id = json["response"]["id"].as_str().map(str::to_owned);
        }
        let ping = kind == Some("ping");
        let events = self.codec.push(json).map_err(|failure| {
            if error && !self.progress {
                failure
            } else {
                cut()
            }
        })?;
        if error {
            // An error is never also content or a valid protocol terminator.
            return Err(cut());
        }
        self.progress |= !ping;
        Ok(events)
    }

    fn release(&mut self, events: Vec<StreamEvent>, pieces: &mut Vec<Piece>) {
        for event in events {
            match event {
                StreamEvent::Done { message, terminal } => {
                    self.result = Some(Ok((message, terminal)))
                }
                StreamEvent::ToolCallEnd { .. } => self.tools.push(piece(event)),
                _ => pieces.push(piece(event)),
            }
        }
    }

    fn end(mut self) -> (Vec<Piece>, Finished) {
        if self.data.finish().is_err() {
            self.result = Some(Err(cut()));
        }
        match self.result.unwrap_or_else(|| Err(cut())) {
            Ok((message, terminal)) => {
                let answer = SlotAnswer::Served {
                    parts: message.parts.clone(),
                    terminal: terminal.clone(),
                };
                self.tools
                    .push(piece(StreamEvent::Done { message, terminal }));
                (self.tools, finished(answer, self.price))
            }
            Err(failure) => {
                let failure = bounded(failure);
                let pieces = vec![piece(StreamEvent::Failed(failure.clone()))];
                (pieces, finished(SlotAnswer::Failed(failure), self.price))
            }
        }
    }
}

impl Codec {
    fn push(&mut self, json: Json) -> WireResult<Vec<StreamEvent>> {
        match self {
            Self::Chat(chat) => chat.push(json),
            Self::Messages(stream) => {
                match json["type"].as_str() {
                    Some("message_start") if json["message"].is_object() => (),
                    Some("content_block_start" | "content_block_delta" | "content_block_stop")
                        if json["index"].is_u64() =>
                    {
                        ()
                    }
                    Some("message_delta" | "message_stop" | "ping" | "error") => (),
                    _ => return Err(cut()),
                }
                stream.push_event(json)
            }
            Self::Responses(stream) => stream.push(json),
        }
    }
}

// The Chat codec normally finishes as soon as it has both usage and a reason.
// Hold the last non-null report until [DONE] so neither can end the stream early.
#[derive(Default)]
struct Chat {
    stream: chat::ChatStream,
    usage: Option<Json>,
    snapshot: Option<Vec<Part>>,
}

impl Chat {
    fn push(&mut self, mut json: Json) -> WireResult<Vec<StreamEvent>> {
        if !json["error"].is_null() {
            return self.stream.push_chunk(json);
        }
        if !json["usage"].is_null() {
            self.usage = Some(json["usage"].take());
        }
        let choice = &json["choices"][0];
        if choice.is_null() {
            if json.get("usage").is_none() && json.get("price").is_none() {
                return Err(cut());
            }
            return self.stream.push_chunk(json);
        }
        let delta = &choice["delta"];
        for field in ["content", "reasoning_content", "reasoning"] {
            if !delta[field].is_null() && !delta[field].is_string() {
                return Err(cut());
            }
        }
        if !choice["message"].is_null() {
            let (parts, _) = chat::parse_response(&json, REFUSAL_BYTES)?;
            // A later matching snapshot cannot repair an earlier contradiction.
            if self.snapshot.as_ref().is_some_and(|prior| *prior != parts) {
                return Err(cut());
            }
            self.snapshot = Some(parts);
        }
        self.stream.push_chunk(json)
    }

    fn end(&mut self) -> WireResult<Vec<StreamEvent>> {
        let events = match self.usage.take() {
            Some(usage) => self
                .stream
                .push_chunk(serde_json::json!({"usage": usage}))?,
            None => self.stream.finish_eof()?,
        };
        let Some(StreamEvent::Done { message, .. }) = events.last() else {
            return Err(cut());
        };
        if self
            .snapshot
            .take()
            .is_some_and(|parts| parts != message.parts)
        {
            return Err(cut());
        }
        Ok(events)
    }
}

// Responses may repeat text at the end of a content part, its item and the
// response. Remember snapshots by index, not another copy of all live deltas.
#[derive(Default)]
struct Responses {
    stream: responses::ResponsesStream,
    texts: std::collections::BTreeMap<(u64, u64), Option<String>>,
}

impl Responses {
    fn snapshot(&mut self, at: (u64, u64), text: &Json) -> WireResult<()> {
        let text = text.as_str().ok_or_else(cut)?;
        let held = self.texts.get_mut(&at).ok_or_else(cut)?;
        if held.get_or_insert_with(|| text.to_owned()) != text {
            return Err(cut());
        }
        Ok(())
    }

    fn push(&mut self, json: Json) -> WireResult<Vec<StreamEvent>> {
        let index = json["output_index"].as_u64().unwrap_or_default();
        let at = (index, json["content_index"].as_u64().unwrap_or_default());
        match responses::event_type(&json) {
            "response.completed" => return self.end(json, "completed"),
            "response.incomplete" => return self.end(json, "incomplete"),
            "response.created" | "response.in_progress" if json["response"].is_object() => (),
            "response.output_text.delta" | "response.refusal.delta"
                if json["delta"].is_string() =>
            {
                if self.texts.entry(at).or_default().is_some() {
                    return Err(cut());
                }
            }
            "response.output_text.done" => self.snapshot(at, &json["text"])?,
            "response.refusal.done" => self.snapshot(at, &json["refusal"])?,
            "response.content_part.added"
            | "response.reasoning_summary_part.added"
            | "response.reasoning_summary_part.done"
                if json["part"].is_object() =>
            {
                ()
            }
            "response.content_part.done" => self.part(at, &json["part"])?,
            "response.output_item.done" => {
                if let Some(parts) = json["item"]["content"].as_array() {
                    for (i, part) in parts.iter().enumerate() {
                        self.part((index, i as u64), part)?;
                    }
                }
            }
            "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta"
            | "response.function_call_arguments.delta"
                if json["delta"].is_string() =>
            {
                ()
            }
            "response.reasoning_summary_text.done" | "response.reasoning_text.done"
                if json["text"].is_string() =>
            {
                ()
            }
            "response.function_call_arguments.done" if json["arguments"].is_string() => (),
            "response.output_text.annotation.added" if json["annotation"].is_object() => (),
            "response.output_item.added" | "response.failed" | "error" => (),
            _ => return Err(cut()),
        }
        self.stream.push_event(&json)
    }

    fn part(&mut self, at: (u64, u64), part: &Json) -> WireResult<()> {
        match part["type"].as_str() {
            Some("output_text") => self.snapshot(at, &part["text"]),
            Some("refusal") => self.snapshot(at, &part["refusal"]),
            _ => Ok(()),
        }
    }

    fn end(&mut self, mut json: Json, expected: &str) -> WireResult<Vec<StreamEvent>> {
        let response = &mut json["response"];
        if !response.is_object() || response.get("status").is_some_and(|s| s != expected) {
            return Err(cut());
        }
        response["status"] = expected.into();
        let events = self.stream.push_event(&json)?;
        let Some(StreamEvent::Done { message, .. }) = events.last() else {
            return Err(cut());
        };
        let mut texts = message.parts.iter().filter_map(|p| match p {
            Part::Text { text, .. } => Some(text),
            _ => None,
        });
        for snapshot in self.texts.values() {
            let text = texts.next().ok_or_else(cut)?;
            if snapshot.as_ref().is_some_and(|s| s != text) {
                return Err(cut());
            }
        }
        // Only the stream codec reads the counts. Check any final output with
        // the whole decoder, never appending it to the deltas.
        if json["response"].get("output").is_some() {
            json["response"]["usage"] = Json::Null;
            let (parts, _) = responses::parse_output(&json["response"])?;
            if parts != message.parts {
                return Err(cut());
            }
        }
        Ok(events)
    }
}
