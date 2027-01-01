//! The Oneiron-native / raw API driver, in pure Rust over the host's own `TcpStream` and `rustls` (no new crate):
//! OpenAI-compatible `/v1/chat/completions` and Anthropic `/v1/messages`, on a loopback CPA or any endpoint, with
//! streaming SSE or whole JSON answers (`reasoning_content`, `content`, tool calls, `usage`), retry on 429 and 5xx,
//! and policy-stop detection. `muse-ember-1.1` on `max` is first-class: `reasoning_effort: "max"`.
//!
//! It retires `sol` and `rlm.spawn`: the model may call `fork.spawn_shadow`, which spawns a Shadow Clone anchored at
//! this attempt (through the vault door: `dispatch.spawn`, then `dispatch.forks.list` for its takeaway, see
//! [`DoorShadowSpawner`]; or natively in-process, [`LocalShadowSpawner`]), and the takeaway is fed back into the next
//! model turn. A clone may spawn clones of its own, to the depth the driver allows: multi-level self-forking with no
//! Python.

use super::{
    DriverError, HarnessDriver, ParkReceipt, ProbeReport, SessionRef, TurnEvent, TurnObserver, TurnOutcome,
    TurnRequest, WORD_POLICY_STOP, WORD_REFUSED, WORD_TURN_FAILED,
};
use crate::kagebunshin::door::{DoorError, KagebunshinDoor, actor_of};
use crate::kagebunshin::process::CancelToken;
use crate::kagebunshin::{Effort, ForkArchetype, HarnessKind, ModelHarnessTuple, attempt_id};
use core_base::Id;
use core_base::register::Name;
use core_rows::store::RowKey;
use forms_dispatch::{
    CloneArchetype, ForkAnchor, ForkArgs, ForkLifecycle, ForkLifecycleArgs, ForkSpec, ForkState, ForkSummary,
    ForksListArgs, ForksListed, LaneId, LaneKey, SpawnInput, Spawned, this_vault,
};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub const SPAWN_SHADOW: &str = "fork.spawn_shadow";
pub const MUSE_EMBER: &str = "muse-ember-1.1";
pub const WORD_TOO_MANY_STEPS: &str = "kagebunshin.too_many_steps";

// ---------------------------------------------------------------------------------------------------------------
// HTTP/1.1 over TcpStream, with rustls for https.

/// Where the API is: `http://127.0.0.1:8317/v1` or `https://api.example.com`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    pub base: String,
}

impl Endpoint {
    pub fn parse(url: &str) -> Result<Self, String> {
        let (tls, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(format!("{url}: not an http(s) url"));
        };
        let (authority, base) = rest.split_once('/').map_or((rest, ""), |(a, b)| (a, b));
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().map_err(|_| format!("{url}: bad port"))?),
            None => (authority, if tls { 443 } else { 80 }),
        };
        if host.is_empty() {
            return Err(format!("{url}: no host"));
        }
        let base = base.trim_end_matches('/');
        Ok(Self {
            tls,
            host: host.into(),
            port,
            base: if base.is_empty() { String::new() } else { format!("/{base}") },
        })
    }

    /// The request path for an API path (`/chat/completions`), under the base (`/v1`).
    pub fn path(&self, api: &str) -> String {
        format!("{}{api}", self.base)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn tls_config() -> io::Result<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map(|b| Arc::new(b.with_root_certificates(roots).with_no_client_auth()))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(io::Error::other)
}

fn connect(ep: &Endpoint, timeout: Duration) -> io::Result<Box<dyn ReadWrite>> {
    let addrs: Vec<_> = (ep.host.as_str(), ep.port).to_socket_addrs()?.collect();
    let mut last = io::Error::new(io::ErrorKind::AddrNotAvailable, "no address");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(tcp) => {
                tcp.set_read_timeout(Some(timeout))?;
                tcp.set_write_timeout(Some(timeout))?;
                tcp.set_nodelay(true)?;
                if !ep.tls {
                    return Ok(Box::new(tcp));
                }
                let name = ServerName::try_from(ep.host.clone())
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
                let conn = ClientConnection::new(tls_config()?, name).map_err(io::Error::other)?;
                return Ok(Box::new(StreamOwned::new(conn, tcp)));
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

trait ReadWrite: Read + Write + Send {}
impl<T: Read + Write + Send> ReadWrite for T {}

/// The body of a chunked answer, decoded as it is read.
struct Chunked<R: BufRead> {
    inner: R,
    left: usize,
    done: bool,
}

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done {
            return Ok(0);
        }
        if self.left == 0 {
            let mut size = String::new();
            self.inner.read_line(&mut size)?;
            let size = size.trim();
            if size.is_empty() {
                // The CRLF after a chunk: read the next size line.
                let mut next = String::new();
                self.inner.read_line(&mut next)?;
                return self.read_size(next.trim(), buf);
            }
            return self.read_size(size, buf);
        }
        let max = buf.len().min(self.left);
        let n = self.inner.read(&mut buf[..max])?;
        self.left -= n;
        Ok(n)
    }
}

impl<R: BufRead> Chunked<R> {
    fn read_size(&mut self, size: &str, buf: &mut [u8]) -> io::Result<usize> {
        let hex = size.split(';').next().unwrap_or("").trim();
        self.left = usize::from_str_radix(hex, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, format!("bad chunk size {hex:?}")))?;
        if self.left == 0 {
            self.done = true;
            return Ok(0);
        }
        self.read(buf)
    }
}

/// POST `body` as JSON to `path`. When the answer is an event stream, each line is handed to `on_line` as it
/// arrives (the stream ends early when `on_line` says `false`).
pub fn post_json(
    ep: &Endpoint,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
    on_line: Option<&mut dyn FnMut(&str) -> bool>,
) -> io::Result<HttpResponse> {
    let mut stream = connect(ep, timeout)?;
    let mut head = format!(
        "POST {path} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
        ep.host,
        ep.port,
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("bad status line {status_line:?}")))?;
    let mut response = HttpResponse {
        status,
        ..HttpResponse::default()
    };
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            response.headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    let chunked = response
        .header("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let length = response.header("content-length").and_then(|v| v.parse::<u64>().ok());
    let mut body_reader: Box<dyn BufRead> = if chunked {
        Box::new(BufReader::new(Chunked {
            inner: reader,
            left: 0,
            done: false,
        }))
    } else if let Some(n) = length {
        Box::new(BufReader::new(reader.take(n)))
    } else {
        Box::new(reader)
    };
    let streaming = response.status < 300
        && response
            .header("content-type")
            .is_some_and(|v| v.contains("text/event-stream"));
    match on_line {
        Some(on_line) if streaming => {
            let mut line = String::new();
            loop {
                line.clear();
                if body_reader.read_line(&mut line)? == 0 {
                    break;
                }
                response.body.extend_from_slice(line.as_bytes());
                if !on_line(line.trim_end_matches(['\r', '\n'])) {
                    break;
                }
            }
        }
        _ => {
            body_reader.read_to_end(&mut response.body)?;
        }
    }
    Ok(response)
}

// ---------------------------------------------------------------------------------------------------------------
// The model exchange.

/// Which wire the endpoint speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiFlavor {
    /// `/chat/completions` (CPA, OpenAI-compatible).
    OpenAiChat,
    /// `/messages` (Anthropic).
    AnthropicMessages,
}

/// One tool call a model asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// One model answer, whichever the wire.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelReply {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish: String,
    pub usage: Value,
    pub served_model: String,
    pub refusal: Option<String>,
}

impl ModelReply {
    /// A stop the provider's policy made (content filter, refusal).
    pub fn policy_stop(&self) -> Option<&'static str> {
        if self.refusal.is_some() || self.finish == "refusal" {
            return Some(WORD_REFUSED);
        }
        if self.finish == "content_filter" {
            return Some(WORD_POLICY_STOP);
        }
        None
    }
}

/// Read a whole (not streamed) answer.
pub fn read_reply(flavor: ApiFlavor, v: &Value) -> ModelReply {
    match flavor {
        ApiFlavor::OpenAiChat => {
            let choice = &v["choices"][0];
            let msg = &choice["message"];
            ModelReply {
                content: msg["content"].as_str().unwrap_or("").into(),
                reasoning: msg["reasoning_content"]
                    .as_str()
                    .or(msg["reasoning"].as_str())
                    .unwrap_or("")
                    .into(),
                tool_calls: msg["tool_calls"]
                    .as_array()
                    .map(|calls| {
                        calls
                            .iter()
                            .map(|c| ToolCall {
                                id: c["id"].as_str().unwrap_or("").into(),
                                name: c["function"]["name"].as_str().unwrap_or("").into(),
                                args: parse_args(&c["function"]["arguments"]),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                finish: choice["finish_reason"].as_str().unwrap_or("").into(),
                usage: v["usage"].clone(),
                served_model: v["model"].as_str().unwrap_or("").into(),
                refusal: msg["refusal"].as_str().map(str::to_owned),
            }
        }
        ApiFlavor::AnthropicMessages => {
            let mut reply = ModelReply {
                finish: v["stop_reason"].as_str().unwrap_or("").into(),
                usage: v["usage"].clone(),
                served_model: v["model"].as_str().unwrap_or("").into(),
                ..ModelReply::default()
            };
            for block in v["content"].as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    Some("text") => reply.content.push_str(block["text"].as_str().unwrap_or("")),
                    Some("thinking") => reply.reasoning.push_str(block["thinking"].as_str().unwrap_or("")),
                    Some("tool_use") => reply.tool_calls.push(ToolCall {
                        id: block["id"].as_str().unwrap_or("").into(),
                        name: block["name"].as_str().unwrap_or("").into(),
                        args: block["input"].clone(),
                    }),
                    _ => {}
                }
            }
            reply
        }
    }
}

fn parse_args(args: &Value) -> Value {
    match args {
        Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({"raw": s})),
        other => other.clone(),
    }
}

/// Builds a streamed answer from SSE lines, handing each delta on as an event.
#[derive(Default)]
pub struct SseAccumulator {
    pub reply: ModelReply,
    args: HashMap<u64, String>,
    event: String,
}

impl SseAccumulator {
    /// One SSE line; the events it says (text and reasoning deltas). `false` at the stream's end.
    pub fn line(&mut self, flavor: ApiFlavor, line: &str, out: &mut Vec<TurnEvent>) -> bool {
        if let Some(event) = line.strip_prefix("event:") {
            self.event = event.trim().into();
            return true;
        }
        let Some(data) = line.strip_prefix("data:") else {
            return true;
        };
        let data = data.trim();
        if data == "[DONE]" {
            return false;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return true;
        };
        match flavor {
            ApiFlavor::OpenAiChat => {
                if let Some(model) = v["model"].as_str() {
                    self.reply.served_model = model.into();
                }
                if !v["usage"].is_null() {
                    self.reply.usage = v["usage"].clone();
                }
                let choice = &v["choices"][0];
                let delta = &choice["delta"];
                if let Some(t) = delta["reasoning_content"].as_str().or(delta["reasoning"].as_str()) {
                    self.reply.reasoning.push_str(t);
                    out.push(TurnEvent::Reasoning { text: t.into() });
                }
                if let Some(t) = delta["content"].as_str() {
                    self.reply.content.push_str(t);
                    out.push(TurnEvent::Text { text: t.into() });
                }
                if let Some(r) = delta["refusal"].as_str() {
                    self.reply.refusal.get_or_insert_with(String::new).push_str(r);
                }
                for call in delta["tool_calls"].as_array().into_iter().flatten() {
                    let index = call["index"].as_u64().unwrap_or(0);
                    let slot = index as usize;
                    while self.reply.tool_calls.len() <= slot {
                        self.reply.tool_calls.push(ToolCall {
                            id: String::new(),
                            name: String::new(),
                            args: Value::Null,
                        });
                    }
                    if let Some(id) = call["id"].as_str() {
                        self.reply.tool_calls[slot].id = id.into();
                    }
                    if let Some(name) = call["function"]["name"].as_str() {
                        self.reply.tool_calls[slot].name.push_str(name);
                    }
                    if let Some(a) = call["function"]["arguments"].as_str() {
                        self.args.entry(index).or_default().push_str(a);
                    }
                }
                if let Some(f) = choice["finish_reason"].as_str() {
                    self.reply.finish = f.into();
                }
            }
            ApiFlavor::AnthropicMessages => match v["type"].as_str().unwrap_or(self.event.as_str()) {
                "message_start" => {
                    self.reply.served_model = v["message"]["model"].as_str().unwrap_or("").into();
                    self.reply.usage = v["message"]["usage"].clone();
                }
                "content_block_start" => {
                    let block = &v["content_block"];
                    if block["type"] == "tool_use" {
                        let index = v["index"].as_u64().unwrap_or(0);
                        self.args.insert(index, String::new());
                        self.reply.tool_calls.push(ToolCall {
                            id: block["id"].as_str().unwrap_or("").into(),
                            name: block["name"].as_str().unwrap_or("").into(),
                            args: json!({"__index": index}),
                        });
                    }
                }
                "content_block_delta" => {
                    let delta = &v["delta"];
                    match delta["type"].as_str() {
                        Some("text_delta") => {
                            let t = delta["text"].as_str().unwrap_or("");
                            self.reply.content.push_str(t);
                            out.push(TurnEvent::Text { text: t.into() });
                        }
                        Some("thinking_delta") => {
                            let t = delta["thinking"].as_str().unwrap_or("");
                            self.reply.reasoning.push_str(t);
                            out.push(TurnEvent::Reasoning { text: t.into() });
                        }
                        Some("input_json_delta") => {
                            let index = v["index"].as_u64().unwrap_or(0);
                            self.args
                                .entry(index)
                                .or_default()
                                .push_str(delta["partial_json"].as_str().unwrap_or(""));
                        }
                        _ => {}
                    }
                }
                "message_delta" => {
                    if let Some(s) = v["delta"]["stop_reason"].as_str() {
                        self.reply.finish = s.into();
                    }
                    if !v["usage"].is_null() {
                        self.reply.usage = v["usage"].clone();
                    }
                }
                "message_stop" => return false,
                _ => {}
            },
        }
        true
    }

    pub fn finish(mut self, flavor: ApiFlavor) -> ModelReply {
        match flavor {
            ApiFlavor::OpenAiChat => {
                for (i, call) in self.reply.tool_calls.iter_mut().enumerate() {
                    call.args = parse_args(&Value::String(self.args.remove(&(i as u64)).unwrap_or_default()));
                }
            }
            ApiFlavor::AnthropicMessages => {
                for call in &mut self.reply.tool_calls {
                    let index = call.args["__index"].as_u64().unwrap_or(0);
                    let raw = self.args.remove(&index).unwrap_or_default();
                    call.args = if raw.is_empty() { json!({}) } else { parse_args(&Value::String(raw)) };
                }
            }
        }
        self.reply
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Shadow Clones from inside the loop.

/// What the model asked of a Shadow Clone.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowAsk {
    pub parent_run: String,
    pub ordinal: u64,
    pub brief: String,
    pub tuple: ModelHarnessTuple,
    pub depth: u32,
}

/// What a settled Shadow Clone gave back. Through the vault `deliverable` is the key of its last try's row, which
/// `dispatch.exhaust` reads; in-process it is the report itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShadowSettle {
    pub child: String,
    pub deliverable: String,
    pub takeaway: String,
}

pub trait ShadowSpawner: Send + Sync {
    /// Runs the clone to its settle, or until `cancel` stops the attempt it belongs to.
    fn spawn_shadow(&self, ask: &ShadowAsk, cancel: &CancelToken) -> Result<ShadowSettle, String>;
}

/// Spawns through the vault: the brief becomes a record, `dispatch.spawn` starts the Shadow Clone anchored at the
/// parent's attempt with the asked tuple as its `want`, and `dispatch.forks.list` is read until that child has ended.
/// The dispatcher settles it by itself (`fork.on_settle`) when its try ends. Call names are derived from the parent run
/// and the ordinal, so a retried spawn is the same spawn.
pub struct DoorShadowSpawner<D: KagebunshinDoor> {
    pub door: Arc<D>,
    pub poll: Duration,
    pub timeout: Duration,
}

impl<D: KagebunshinDoor> DoorShadowSpawner<D> {
    pub fn new(door: Arc<D>) -> Self {
        Self {
            door,
            poll: Duration::from_millis(500),
            timeout: Duration::from_secs(6 * 3600),
        }
    }

    /// The being that spawned: whom the spawn's receipt names, else whom the door says it is.
    fn principal(&self, spawned: &Value) -> Result<Id, String> {
        let actor = match actor_of(spawned) {
            Some(actor) => Some(actor),
            None => match self.door.call("scope.read_rooms", &Value::Null, None, None) {
                Ok(answer) => actor_of(&answer),
                Err(DoorError::Refusal { actor, .. }) => actor,
                Err(e) => return Err(e.to_string()),
            },
        };
        read("the spawning being", actor.map_or(Value::Null, Value::String))
    }

    /// The fork `child` is, once it has ended.
    fn ended(&self, listing: &Value, child: Id) -> Result<Option<ForkSummary>, DoorError> {
        let listed = match self.door.output("dispatch.forks.list", listing, None, None) {
            // The clone works on while the door is away.
            Err(DoorError::Unreachable(_)) => return Ok(None),
            listed => listed?,
        };
        let listed: ForksListed = read("dispatch.forks.list", listed).map_err(DoorError::Unreachable)?;
        let of_child = |fork: &ForkSummary| fork.child == Some(child) && fork.state == ForkState::Ended;
        Ok(listed.forks.into_iter().find(of_child))
    }
}

fn read<T: DeserializeOwned>(what: &str, value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("{what} does not read: {e}"))
}

/// The arguments of `dispatch.spawn` for one Shadow Clone. What it runs on and the attempt it belongs to stand in its
/// `fork_spec`.
fn shadow_start(ask: &ShadowAsk, prompt: RowKey) -> SpawnInput {
    SpawnInput::WithSpec {
        anchor: None,
        args: ForkArgs {
            kind: ForkArchetype::ShadowClone.wire().into(),
            template: None,
            one_shot: None,
            need: Name::new("shadow_clone"),
            prompt,
            narrowing: None,
            id: None,
        },
        context: None,
        spec: Box::new(ForkSpec::shadow_clone(attempt_id(&ask.parent_run), None, ask.tuple.want())),
    }
}

/// The arguments of `dispatch.forks.list` for the Shadow Clones of one attempt, the ended ones too.
fn shadows_of(principal: Id, attempt: Id) -> ForksListArgs {
    ForksListArgs {
        principal,
        include_ended: true,
        archetype: Some(CloneArchetype::ShadowClone),
        anchor: Some(ForkAnchor::Attempt { task: None, attempt }),
        size: None,
        brief: false,
        driven_by: None,
    }
}

impl<D: KagebunshinDoor> ShadowSpawner for DoorShadowSpawner<D> {
    fn spawn_shadow(&self, ask: &ShadowAsk, cancel: &CancelToken) -> Result<ShadowSettle, String> {
        let tag = format!("{}-{}", ask.parent_run, ask.ordinal);
        let origin = format!("kagebunshin.shadow:{tag}");
        let prompt = self
            .door
            .output(
                "memory.put_record",
                &json!({"kind": core_rows::memory::TABLE_RECORD.as_str(), "origin": origin.as_bytes(),
                    "text": ask.brief, "fields": {}, "source": "Observed", "level": 0, "written_from": []}),
                None,
                Some(&format!("kagebunshin-shadow-brief-{tag}")),
            )
            .map_err(|e| e.to_string())?;
        let start = json!(shadow_start(ask, read("the key of the brief", prompt)?));
        let spawned = self
            .door
            .call("dispatch.spawn", &start, None, Some(&format!("kagebunshin-shadow-spawn-{tag}")))
            .map_err(|e| e.to_string())?;
        let Spawned { child } = read("dispatch.spawn", spawned["output"].clone())?;
        let principal = self.principal(&spawned)?;
        let listing = json!(shadows_of(principal, attempt_id(&ask.parent_run)));
        let began = Instant::now();
        loop {
            if let Some(fork) = self.ended(&listing, child).map_err(|e| e.to_string())? {
                if fork.stop_rev > 0 {
                    return Err(format!("shadow clone {} was stopped", child.to_hex()));
                }
                return Ok(ShadowSettle {
                    child: child.to_hex(),
                    deliverable: fork.deliverable.map_or_else(String::new, |row| json!(row).to_string()),
                    takeaway: fork.takeaway.unwrap_or_default(),
                });
            }
            if began.elapsed() >= self.timeout {
                return Err(format!("shadow clone {} did not settle in time", child.to_hex()));
            }
            let next = Instant::now() + self.poll;
            while Instant::now() < next && !cancel.load(Ordering::Acquire) {
                thread::sleep(self.poll.min(Duration::from_millis(20)));
            }
            if cancel.load(Ordering::Acquire) {
                // The clone goes with its attempt.
                let lane = LaneKey { vault: this_vault(), principal, lane: LaneId::Child(child) };
                let stop = ForkLifecycleArgs { lane, step: ForkLifecycle::Stop, fence: None };
                let stopped = self.door.output("dispatch.fork.transition", &json!(stop), None, None);
                let how = stopped.map_or_else(|e| format!("it was not stopped: {e}"), |_| "it was stopped too".into());
                return Err(format!("the attempt of shadow clone {} was stopped; {how}", child.to_hex()));
            }
        }
    }
}

/// Spawns in-process: the Shadow Clone runs at once on a fresh raw API driver one level deeper, and may spawn its
/// own (through this same spawner) until the driver's depth limit. Its report is its deliverable and its takeaway.
pub struct LocalShadowSpawner {
    pub make: Box<dyn Fn() -> RawApiDriver + Send + Sync>,
    pub workdir: std::path::PathBuf,
}

impl ShadowSpawner for LocalShadowSpawner {
    fn spawn_shadow(&self, ask: &ShadowAsk, cancel: &CancelToken) -> Result<ShadowSettle, String> {
        let mut driver = (self.make)();
        let child = format!("{}.{}", ask.parent_run, ask.ordinal);
        let req = TurnRequest {
            run_id: child.clone(),
            archetype: ForkArchetype::ShadowClone,
            tuple: ask.tuple.clone(),
            prompt: ask.brief.clone(),
            workdir: self.workdir.clone(),
            native_ref: None,
            env: vec![],
            depth: ask.depth,
            cancel: cancel.clone(),
        };
        match super::run_turn(&mut driver, &req, &mut super::Collect::default()) {
            TurnOutcome::Report { text, .. } => Ok(ShadowSettle {
                child,
                deliverable: text.clone(),
                takeaway: text,
            }),
            other => Err(format!("shadow clone {child}: {other:?}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The driver.

pub struct RawApiDriver {
    pub kind: HarnessKind,
    pub endpoint: Endpoint,
    pub flavor: ApiFlavor,
    pub api_key: Option<String>,
    pub stream: bool,
    pub max_tokens: u64,
    pub timeout: Duration,
    pub max_retries: u32,
    pub retry_base: Duration,
    /// Model turns in one fork turn (each tool round is one).
    pub max_steps: u32,
    /// How deep Shadow Clones may nest (the tool is not offered at this depth).
    pub max_depth: u32,
    pub system: Option<String>,
    pub spawner: Option<Arc<dyn ShadowSpawner>>,
    transcripts: HashMap<String, Vec<Value>>,
    buffered: Vec<TurnEvent>,
    /// Every request body sent, for the record.
    pub sent: Vec<Value>,
}

/// The Oneiron-native driver is the raw API driver under the vault's own name: Oneiron assembles the context and
/// calls the model itself.
pub type OneironNativeDriver = RawApiDriver;

static SPAWNS: AtomicU64 = AtomicU64::new(0);

impl RawApiDriver {
    pub fn new(kind: HarnessKind, endpoint: Endpoint, flavor: ApiFlavor) -> Self {
        Self {
            kind,
            endpoint,
            flavor,
            api_key: None,
            stream: false,
            max_tokens: 32_000,
            timeout: Duration::from_secs(900),
            max_retries: 4,
            retry_base: Duration::from_secs(2),
            max_steps: 24,
            max_depth: 3,
            system: None,
            spawner: None,
            transcripts: HashMap::new(),
            buffered: Vec::new(),
            sent: Vec::new(),
        }
    }

    /// The Oneiron-native driver on a loopback CPA.
    pub fn oneiron_native(endpoint: Endpoint) -> Self {
        Self::new(HarnessKind::OneironNative, endpoint, ApiFlavor::OpenAiChat)
    }

    fn tools(&self, depth: u32) -> Option<Value> {
        if self.spawner.is_none() || depth >= self.max_depth {
            return None;
        }
        let schema = json!({"type": "object", "required": ["brief"], "properties": {
            "brief": {"type": "string", "description": "The Shadow Clone's whole task; its report comes back to you."},
            "model": {"type": "string", "description": "The model it runs on; yours when omitted."},
            "harness": {"type": "string", "description": "oneiron-native, raw-api-cpa, claude-code, antigravity-cli, antigravity-acp or codex."},
            "effort": {"type": "string", "description": "light, medium, high, xhigh or max."}}});
        let description = "Spawn a Shadow Clone of yourself, anchored at this attempt and sharing your memory, on any \
            model, harness and effort. It works the brief and settles; its takeaway is the tool's result.";
        Some(match self.flavor {
            ApiFlavor::OpenAiChat => json!([{"type": "function", "function": {
                "name": SPAWN_SHADOW, "description": description, "parameters": schema}}]),
            ApiFlavor::AnthropicMessages => json!([{"name": SPAWN_SHADOW, "description": description,
                "input_schema": schema}]),
        })
    }

    /// The request body for `messages` on `tuple`.
    pub fn body(&self, tuple: &ModelHarnessTuple, messages: &[Value], depth: u32) -> Value {
        let mut body = match self.flavor {
            ApiFlavor::OpenAiChat => {
                let mut all = Vec::new();
                if let Some(system) = &self.system {
                    all.push(json!({"role": "system", "content": system}));
                }
                all.extend(messages.iter().cloned());
                let mut body = json!({"model": tuple.model, "messages": all, "stream": self.stream,
                    "max_tokens": self.max_tokens});
                if let Some(effort) = tuple.effort.reasoning_effort() {
                    body["reasoning_effort"] = json!(effort);
                }
                if self.stream {
                    body["stream_options"] = json!({"include_usage": true});
                }
                body
            }
            ApiFlavor::AnthropicMessages => {
                let mut body = json!({"model": tuple.model, "messages": messages, "stream": self.stream,
                    "max_tokens": self.max_tokens});
                if let Some(system) = &self.system {
                    body["system"] = json!(system);
                }
                if let Some(budget) = tuple.effort.thinking_budget() {
                    body["thinking"] = json!({"type": "enabled", "budget_tokens": budget.min(self.max_tokens.saturating_sub(1))});
                }
                body
            }
        };
        if let Some(tools) = self.tools(depth) {
            body["tools"] = tools;
        }
        body
    }

    fn headers(&self) -> Vec<(String, String)> {
        let mut h = Vec::new();
        match self.flavor {
            ApiFlavor::OpenAiChat => {
                if let Some(key) = &self.api_key {
                    h.push(("Authorization".into(), format!("Bearer {key}")));
                }
            }
            ApiFlavor::AnthropicMessages => {
                if let Some(key) = &self.api_key {
                    h.push(("x-api-key".into(), key.clone()));
                }
                h.push(("anthropic-version".into(), "2023-06-01".into()));
            }
        }
        h
    }

    fn api_path(&self) -> String {
        self.endpoint.path(match self.flavor {
            ApiFlavor::OpenAiChat => "/chat/completions",
            ApiFlavor::AnthropicMessages => "/messages",
        })
    }

    /// One model call, retried on 429, 5xx and a lost connection; `Err` is the turn's end.
    fn call(&mut self, body: &Value, req: &TurnRequest, obs: &mut dyn TurnObserver) -> Result<ModelReply, TurnOutcome> {
        self.sent.push(body.clone());
        let bytes = serde_json::to_vec(body).map_err(|e| TurnOutcome::failed(WORD_TURN_FAILED, e.to_string()))?;
        let path = self.api_path();
        let headers = self.headers();
        let mut attempt = 0;
        loop {
            if req.cancelled() || obs.cancelled() {
                return Err(TurnOutcome::Cancelled);
            }
            let mut acc = SseAccumulator::default();
            let mut events = Vec::new();
            let flavor = self.flavor;
            let cancel = req.cancel.clone();
            let mut on_line = |line: &str| {
                let more = acc.line(flavor, line, &mut events);
                more && !cancel.load(Ordering::Acquire)
            };
            let answer = post_json(&self.endpoint, &path, &headers, &bytes, self.timeout, Some(&mut on_line));
            for e in events {
                self.buffered.push(e.clone());
                obs.event(e);
            }
            obs.tick();
            let retry_after = match answer {
                Ok(resp) if resp.status < 300 => {
                    if req.cancelled() {
                        return Err(TurnOutcome::Cancelled);
                    }
                    let sse = resp.header("content-type").is_some_and(|v| v.contains("text/event-stream"));
                    if sse {
                        return Ok(acc.finish(flavor));
                    }
                    let v: Value = serde_json::from_slice(&resp.body).map_err(|e| {
                        TurnOutcome::failed(WORD_TURN_FAILED, format!("the answer does not read: {e}"))
                    })?;
                    return Ok(read_reply(flavor, &v));
                }
                Ok(resp) if resp.status == 429 || resp.status >= 500 => {
                    let why = format!("HTTP {}: {}", resp.status, String::from_utf8_lossy(&resp.body));
                    if attempt >= self.max_retries {
                        return Err(TurnOutcome::classified(why, None));
                    }
                    resp.header("retry-after")
                        .and_then(|s| s.parse::<u64>().ok())
                        .map(|s| Duration::from_secs(s.min(60)))
                }
                Ok(resp) => {
                    let text = String::from_utf8_lossy(&resp.body).into_owned();
                    return Err(TurnOutcome::classified(format!("HTTP {}: {text}", resp.status), None));
                }
                Err(e) => {
                    if attempt >= self.max_retries {
                        return Err(TurnOutcome::failed(WORD_TURN_FAILED, format!("{}: {e}", self.api_path())));
                    }
                    None
                }
            };
            let wait = retry_after.unwrap_or(self.retry_base * 2u32.saturating_pow(attempt));
            attempt += 1;
            let until = Instant::now() + wait;
            while Instant::now() < until {
                if req.cancelled() {
                    return Err(TurnOutcome::Cancelled);
                }
                thread::sleep(Duration::from_millis(10).min(wait));
            }
        }
    }

    /// One tool call's result text.
    fn tool(&mut self, call: &ToolCall, req: &TurnRequest, obs: &mut dyn TurnObserver) -> String {
        if call.name != SPAWN_SHADOW {
            return json!({"error": format!("no tool {} here", call.name)}).to_string();
        }
        let Some(spawner) = self.spawner.clone() else {
            return json!({"error": "no Shadow Clone spawner here"}).to_string();
        };
        if req.depth >= self.max_depth {
            return json!({"error": "Shadow Clones may not nest deeper here"}).to_string();
        }
        let a = &call.args;
        let model = a["model"].as_str().unwrap_or(&req.tuple.model);
        let harness = a["harness"]
            .as_str()
            .and_then(HarnessKind::parse)
            .or_else(|| a["model"].as_str().and_then(HarnessKind::for_model))
            .unwrap_or(req.tuple.harness);
        let effort = a["effort"].as_str().and_then(Effort::parse).unwrap_or(req.tuple.effort);
        let ask = ShadowAsk {
            parent_run: req.run_id.clone(),
            ordinal: SPAWNS.fetch_add(1, Ordering::Relaxed),
            brief: a["brief"].as_str().unwrap_or("").into(),
            tuple: ModelHarnessTuple::new(model, harness, effort),
            depth: req.depth + 1,
        };
        let e = TurnEvent::ToolCall {
            name: call.name.clone(),
            args: call.args.clone(),
        };
        self.buffered.push(e.clone());
        obs.event(e);
        match spawner.spawn_shadow(&ask, &req.cancel) {
            Ok(settle) => {
                let e = TurnEvent::ShadowSettled {
                    child: settle.child.clone(),
                    takeaway: settle.takeaway.clone(),
                };
                self.buffered.push(e.clone());
                obs.event(e);
                json!({"child": settle.child, "takeaway": settle.takeaway, "deliverable": settle.deliverable})
                    .to_string()
            }
            Err(why) => json!({"error": why}).to_string(),
        }
    }

    fn assistant_message(&self, reply: &ModelReply) -> Value {
        match self.flavor {
            ApiFlavor::OpenAiChat => {
                let mut m = json!({"role": "assistant", "content": reply.content});
                if !reply.tool_calls.is_empty() {
                    m["tool_calls"] = reply
                        .tool_calls
                        .iter()
                        .map(|c| json!({"id": c.id, "type": "function",
                            "function": {"name": c.name, "arguments": c.args.to_string()}}))
                        .collect();
                }
                m
            }
            ApiFlavor::AnthropicMessages => {
                let mut blocks = Vec::new();
                if !reply.content.is_empty() {
                    blocks.push(json!({"type": "text", "text": reply.content}));
                }
                for c in &reply.tool_calls {
                    blocks.push(json!({"type": "tool_use", "id": c.id, "name": c.name, "input": c.args}));
                }
                json!({"role": "assistant", "content": blocks})
            }
        }
    }

    fn tool_results(&self, results: Vec<(String, String)>) -> Vec<Value> {
        match self.flavor {
            ApiFlavor::OpenAiChat => results
                .into_iter()
                .map(|(id, text)| json!({"role": "tool", "tool_call_id": id, "content": text}))
                .collect(),
            ApiFlavor::AnthropicMessages => vec![json!({"role": "user", "content": results.into_iter()
                .map(|(id, text)| json!({"type": "tool_result", "tool_use_id": id, "content": text}))
                .collect::<Vec<_>>()})],
        }
    }
}

impl HarnessDriver for RawApiDriver {
    fn kind(&self) -> HarnessKind {
        self.kind
    }

    fn probe(&mut self) -> Result<ProbeReport, DriverError> {
        let reached = connect(&self.endpoint, Duration::from_secs(3)).is_ok();
        Ok(ProbeReport {
            harness: self.kind,
            instance: format!("{}:{}{}", self.endpoint.host, self.endpoint.port, self.endpoint.base),
            ready: reached,
            detail: if reached { "reached".into() } else { "not reached".into() },
        })
    }

    fn open_or_resume(&mut self, req: &TurnRequest) -> Result<SessionRef, DriverError> {
        // A resident fork is assembled each turn: a known transcript continues, anything else starts fresh.
        let known = req.native_ref.as_ref().filter(|r| self.transcripts.contains_key(*r));
        Ok(SessionRef {
            harness: self.kind,
            instance: format!("{}:{}", self.endpoint.host, self.endpoint.port),
            native_ref: Some(known.cloned().unwrap_or_else(|| format!("raw:{}", req.run_id))),
            resumed: known.is_some(),
        })
    }

    fn submit_turn(&mut self, session: &SessionRef, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        let transcript_id = session.native_ref.clone().unwrap_or_else(|| format!("raw:{}", req.run_id));
        let mut messages = self.transcripts.get(&transcript_id).cloned().unwrap_or_default();
        messages.push(json!({"role": "user", "content": req.prompt}));
        let mut usage = Vec::new();
        for _ in 0..self.max_steps {
            let body = self.body(&req.tuple, &messages, req.depth);
            let reply = match self.call(&body, req, obs) {
                Ok(reply) => reply,
                Err(end) => return end,
            };
            if !reply.usage.is_null() {
                usage.push(reply.usage.clone());
                let e = TurnEvent::Usage { usage: reply.usage.clone() };
                self.buffered.push(e.clone());
                obs.event(e);
            }
            if !self.stream {
                if !reply.reasoning.is_empty() {
                    obs.event(TurnEvent::Reasoning { text: reply.reasoning.clone() });
                }
                if !reply.content.is_empty() {
                    obs.event(TurnEvent::Text { text: reply.content.clone() });
                }
            }
            if let Some(word) = reply.policy_stop() {
                let why = reply.refusal.clone().unwrap_or_else(|| format!("finish_reason {}", reply.finish));
                return TurnOutcome::failed(word, why);
            }
            messages.push(self.assistant_message(&reply));
            if reply.tool_calls.is_empty() {
                let text = reply.content.trim().to_owned();
                if text.is_empty() {
                    return TurnOutcome::failed(WORD_TURN_FAILED, format!("no text (finish_reason {})", reply.finish));
                }
                self.transcripts.insert(transcript_id.clone(), messages);
                let served = if reply.served_model.is_empty() { req.tuple.model.clone() } else { reply.served_model };
                return TurnOutcome::Report {
                    text,
                    served_model: served,
                    native_ref: Some(transcript_id),
                    usage: Value::Array(usage),
                };
            }
            let mut results = Vec::new();
            for call in &reply.tool_calls {
                if req.cancelled() {
                    return TurnOutcome::Cancelled;
                }
                results.push((call.id.clone(), self.tool(call, req, obs)));
            }
            messages.extend(self.tool_results(results));
        }
        TurnOutcome::failed(WORD_TOO_MANY_STEPS, format!("more than {} model turns", self.max_steps))
    }

    fn stream_events(&mut self) -> Vec<TurnEvent> {
        std::mem::take(&mut self.buffered)
    }

    fn park(&mut self, session: &SessionRef) -> Result<ParkReceipt, DriverError> {
        Ok(ParkReceipt {
            native_ref: session.native_ref.clone(),
            released_process: false,
        })
    }

    fn cancel(&mut self, _run_id: &str) -> Result<bool, DriverError> {
        Ok(false)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::kagebunshin::door::ScriptedDoor;
    use crate::kagebunshin::process::cancel_token;
    use crate::kagebunshin::drivers::{Collect, run_turn};
    use core_base::Purpose;
    use forms_dispatch::{CareEffort, HarnessWant};
    use std::net::TcpListener;
    use std::sync::Mutex;

    /// A mock CPA on 127.0.0.1:0: answers each request with the next scripted (status, content type, body), and
    /// keeps every request body it read.
    pub(crate) struct MockCpa {
        pub url: String,
        pub bodies: Arc<Mutex<Vec<Value>>>,
        pub paths: Arc<Mutex<Vec<String>>>,
    }

    pub(crate) fn mock_cpa(script: Vec<(u16, &'static str, String)>) -> MockCpa {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let paths = Arc::new(Mutex::new(Vec::new()));
        let (b, p) = (Arc::clone(&bodies), Arc::clone(&paths));
        thread::spawn(move || {
            for (status, kind, answer) in script {
                let Ok((stream, _)) = listener.accept() else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                p.lock().unwrap().push(line.split_whitespace().nth(1).unwrap_or("").to_owned());
                let mut length = 0;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                b.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
                let mut out = stream;
                // The client may hang up once it read what it needed (`[DONE]`): a failed write is no error here.
                if kind == "text/event-stream" {
                    // Chunked, one chunk per line, as a streaming server sends it.
                    let _ = write!(out, "HTTP/1.1 {status} OK\r\nContent-Type: {kind}\r\nTransfer-Encoding: chunked\r\n\r\n");
                    for l in answer.lines() {
                        let chunk = format!("{l}\n\n");
                        let _ = write!(out, "{:x}\r\n{chunk}\r\n", chunk.len());
                        let _ = out.flush();
                    }
                    let _ = write!(out, "0\r\n\r\n");
                } else {
                    let _ = write!(out, "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
                }
                let _ = out.flush();
            }
        });
        MockCpa { url, bodies, paths }
    }

    fn ember_request(dir: &std::path::Path, run: &str) -> TurnRequest {
        TurnRequest {
            run_id: run.into(),
            archetype: ForkArchetype::WoodClone,
            tuple: ModelHarnessTuple::new(MUSE_EMBER, HarnessKind::OneironNative, Effort::Max),
            prompt: "audit the ledger".into(),
            workdir: dir.to_path_buf(),
            native_ref: None,
            env: vec![],
            depth: 0,
            cancel: cancel_token(),
        }
    }

    fn json_reply(content: Option<&str>, tool: Option<(&str, Value)>) -> String {
        let mut msg = json!({"role": "assistant", "content": content, "reasoning_content": "deep thought"});
        if let Some((id, args)) = tool {
            msg["tool_calls"] = json!([{"id": id, "type": "function",
                "function": {"name": SPAWN_SHADOW, "arguments": args.to_string()}}]);
        }
        json!({"model": MUSE_EMBER, "choices": [{"message": msg,
            "finish_reason": if content.is_some() { "stop" } else { "tool_calls" }}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}})
        .to_string()
    }

    /// `sol` retired: `muse-ember-1.1` on `max`, natively; the model's tool call spawns a Shadow Clone through the
    /// vault door (`memory.put_record`, `dispatch.spawn`, `dispatch.forks.list`), whose takeaway is fed into turn 2.
    #[test]
    fn muse_ember_max_spawns_a_shadow_clone_through_the_door_and_settles_it_into_turn_two() {
        let cpa = mock_cpa(vec![
            (200, "application/json", json_reply(None, Some(("call-1", json!({"brief": "count the rows", "effort": "high"}))))),
            (200, "application/json", json_reply(Some("The ledger holds 42 rows (from my clone)."), None)),
        ]);
        let door = Arc::new(dispatcher(Some("42 rows"), 0));
        let mut driver = OneironNativeDriver::oneiron_native(Endpoint::parse(&cpa.url).unwrap());
        let mut spawner = DoorShadowSpawner::new(Arc::clone(&door));
        spawner.poll = Duration::from_millis(1);
        driver.spawner = Some(Arc::new(spawner));
        let dir = tempfile::tempdir().unwrap();
        let mut obs = Collect::default();
        let out = run_turn(&mut driver, &ember_request(dir.path(), "run-ember"), &mut obs);
        let TurnOutcome::Report { text, served_model, .. } = out else { panic!("{out:?}") };
        assert_eq!(text, "The ledger holds 42 rows (from my clone).");
        assert_eq!(served_model, MUSE_EMBER);
        let bodies = cpa.bodies.lock().unwrap().clone();
        assert_eq!(bodies.len(), 2);
        for body in &bodies {
            assert_eq!(body["model"], "muse-ember-1.1");
            assert_eq!(body["reasoning_effort"], "max");
        }
        assert_eq!(bodies[0]["tools"][0]["function"]["name"], SPAWN_SHADOW);
        // Turn 2 carries the assistant's tool call and the settled clone's takeaway.
        let turn2 = bodies[1]["messages"].as_array().unwrap();
        let tool_msg = turn2.iter().find(|m| m["role"] == "tool").unwrap();
        assert_eq!(tool_msg["tool_call_id"], "call-1");
        let result: Value = serde_json::from_str(tool_msg["content"].as_str().unwrap()).unwrap();
        assert_eq!(result["takeaway"], "42 rows");
        let child = id("child").to_hex();
        assert_eq!(result["child"], child);
        assert_eq!(result["deliverable"], json!(deliverable()).to_string());
        assert_eq!(cpa.paths.lock().unwrap()[0], "/v1/chat/completions");
        // The first look finds the clone at work, the second finds it ended.
        let listed = "dispatch.forks.list";
        assert_eq!(door.verbs(), ["memory.put_record", "dispatch.spawn", listed, listed]);
        let want = &door.calls()[1].1["fork_spec"]["want"];
        assert_eq!(*want, json!({"model": MUSE_EMBER, "harness": "oneiron-native", "effort": "High"}));
        assert!(obs.events.contains(&TurnEvent::ShadowSettled { child, takeaway: "42 rows".into() }));
        assert!(obs.events.contains(&TurnEvent::Reasoning { text: "deep thought".into() }));
    }

    pub(crate) fn id(name: &str) -> Id {
        Id::of(Purpose::new("kagebunshin.test"), &[name.as_bytes()])
    }

    fn deliverable() -> RowKey {
        RowKey::new(Name::new("dispatch.exhaust"), b"the last try".to_vec())
    }

    /// The dispatcher as the real forms have it: every argument is read and every answer written by the types
    /// `pack-agent-dispatch` publishes. The child works at the first look at it and has ended at the next.
    fn dispatcher(takeaway: Option<&'static str>, stop_rev: u64) -> ScriptedDoor {
        let started = Mutex::new(None::<ForkSpec>);
        let looks = AtomicU64::new(0);
        ScriptedDoor::new(move |verb, args| match verb {
            "memory.put_record" => ScriptedDoor::done(json!(RowKey::by_id(core_rows::memory::TABLE_RECORD, id("brief")))),
            "dispatch.spawn" => {
                let input: SpawnInput = serde_json::from_value(args.clone()).unwrap();
                let SpawnInput::WithSpec { anchor: None, context: None, spec, args: fork } = input else { panic!("{args}") };
                assert_eq!(fork.prompt, RowKey::by_id(core_rows::memory::TABLE_RECORD, id("brief")));
                *started.lock().unwrap() = Some(*spec);
                Ok(json!({"answer": "done", "output": Spawned { child: id("child") },
                    "receipt": {"actor": {"kind": "Person", "id": id("being")}}}))
            }
            "dispatch.forks.list" => {
                let asked: ForksListArgs = serde_json::from_value(args.clone()).unwrap();
                assert!(asked.include_ended && asked.principal == id("being"));
                let spec = started.lock().unwrap().clone().unwrap();
                assert_eq!((asked.archetype, asked.anchor), (Some(spec.archetype.clone()), Some(spec.anchor.clone())));
                let fork = |child: &str, ended: bool| ForkSummary {
                    fork: spec.key(this_vault(), id("being")),
                    lane: spec.lane(this_vault(), id("being"), id(child)),
                    child: Some(id(child)),
                    parent: None,
                    spec: spec.clone(),
                    state: if ended { ForkState::Ended } else { ForkState::Active },
                    generation: 1,
                    stop_rev: if ended { stop_rev } else { 0 },
                    queue_rev: 0,
                    native_thread_ref: None,
                    takeaway: takeaway.filter(|_| ended).map(str::to_owned),
                    deliverable: ended.then(deliverable),
                    at: core_rows::scope::Moment(1),
                };
                // A clone of the same attempt that ended before is not the one asked for.
                let forks = vec![fork("other", true), fork("child", looks.fetch_add(1, Ordering::Relaxed) > 0)];
                ScriptedDoor::done(json!(ForksListed { total: 2, forks, line: None }))
            }
            "dispatch.fork.transition" => {
                let asked: ForkLifecycleArgs = serde_json::from_value(args.clone()).unwrap();
                assert_eq!((asked.step, asked.lane.lane), (ForkLifecycle::Stop, LaneId::Child(id("child"))));
                ScriptedDoor::done(json!({}))
            }
            other => panic!("unexpected verb {other}"),
        })
    }

    /// The very JSON this spawner sends is what `forms-dispatch` reads, and no more than it reads: both forms refuse an
    /// unknown field, and each reads back as the value that was meant.
    #[test]
    fn the_spawn_and_the_listing_are_the_forms_of_dispatch() {
        let door = Arc::new(dispatcher(Some("done"), 0));
        let mut spawner = DoorShadowSpawner::new(Arc::clone(&door));
        spawner.poll = Duration::from_millis(1);
        let parent = id("parent attempt");
        let ask = ShadowAsk {
            parent_run: parent.to_hex(),
            ordinal: 3,
            brief: "count the rows".into(),
            tuple: ModelHarnessTuple::new("claude-opus-5-5", HarnessKind::ClaudeCode, Effort::XHigh),
            depth: 1,
        };
        let settle = spawner.spawn_shadow(&ask, &cancel_token()).unwrap();
        assert_eq!((settle.child, settle.takeaway.as_str()), (id("child").to_hex(), "done"));
        assert_eq!(serde_json::from_str::<RowKey>(&settle.deliverable).unwrap(), deliverable());
        let calls = door.calls();
        let want = HarnessWant {
            model: Some("claude-opus-5-5".into()),
            harness: Some("claude-code".into()),
            effort: Some(CareEffort::XHigh),
        };
        let spawn = &calls[1].1;
        let input: SpawnInput = serde_json::from_value(spawn.clone()).unwrap();
        let SpawnInput::WithSpec { spec, .. } = &input else { panic!("{input:?}") };
        assert_eq!(**spec, ForkSpec::shadow_clone(parent, None, want));
        assert_eq!(json!(input), *spawn);
        assert_eq!(calls[1].2.as_deref(), Some(format!("kagebunshin-shadow-spawn-{}-3", parent.to_hex()).as_str()));
        for field in ["model", "harness", "effort", "depth", "anchor"] {
            assert!(spawn.get(field).is_none(), "{field} is no field of a spawn");
            let mut wrong = spawn.clone();
            wrong[field] = json!("x");
            assert!(serde_json::from_value::<SpawnInput>(wrong).is_err(), "{field}");
        }
        // The door keeps the arguments in the binary form: the spec is there too.
        let bytes = postcard::to_allocvec(&input).unwrap();
        assert_eq!(postcard::from_bytes::<SpawnInput>(&bytes).unwrap(), input);
        let listing: ForksListArgs = serde_json::from_value(calls[2].1.clone()).unwrap();
        assert_eq!(listing, shadows_of(id("being"), parent));
        assert_eq!(json!(listing), calls[2].1);
        // A run that is no id of the vault's anchors its clones at an id of its own, the same each time.
        assert_eq!(attempt_id("room-turn-1"), attempt_id("room-turn-1"));
        assert_ne!(attempt_id("room-turn-1"), attempt_id("room-turn-2"));
    }

    /// A clone somebody stopped gives no takeaway, and a stop of the attempt ends the wait and stops the clone.
    #[test]
    fn a_stopped_clone_and_a_stopped_attempt_end_the_wait() {
        let ask = ShadowAsk {
            parent_run: id("parent attempt").to_hex(),
            ordinal: 0,
            brief: "b".into(),
            tuple: ModelHarnessTuple::new(MUSE_EMBER, HarnessKind::RawApiCpa, Effort::Max),
            depth: 1,
        };
        let mut spawner = DoorShadowSpawner::new(Arc::new(dispatcher(None, 1)));
        spawner.poll = Duration::from_millis(1);
        assert!(spawner.spawn_shadow(&ask, &cancel_token()).unwrap_err().ends_with("was stopped"));
        let door = Arc::new(dispatcher(Some("never read"), 0));
        let mut spawner = DoorShadowSpawner::new(Arc::clone(&door));
        spawner.poll = Duration::from_secs(600);
        let cancel = cancel_token();
        cancel.store(true, Ordering::Release);
        let began = Instant::now();
        assert!(spawner.spawn_shadow(&ask, &cancel).unwrap_err().ends_with("it was stopped too"));
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_eq!(door.count("dispatch.fork.transition"), 1);
    }

    /// Multi-level self-forking in-process: the clone spawns a clone of its own, to the driver's depth limit, and
    /// every level settles back into its parent's next turn. SSE streaming and a 429 retry on the way.
    #[test]
    fn nested_shadow_clones_stream_retry_and_settle_level_by_level() {
        let sse = |content: &str| -> String {
            [
                json!({"model": MUSE_EMBER, "choices": [{"delta": {"reasoning_content": "hm"}}]}).to_string(),
                json!({"choices": [{"delta": {"content": content}}]}).to_string(),
                json!({"choices": [{"delta": {}, "finish_reason": "stop"}], "usage": {"total_tokens": 3}}).to_string(),
            ]
            .iter()
            .map(|d| format!("data: {d}"))
            .chain(["data: [DONE]".to_string()])
            .collect::<Vec<_>>()
            .join("\n")
        };
        let sse_tool = |id: &str, brief: &str| -> String {
            let args = json!({"brief": brief}).to_string();
            let (a, b) = args.split_at(args.len() / 2);
            [
                json!({"model": MUSE_EMBER, "choices": [{"delta": {"tool_calls": [{"index": 0, "id": id,
                    "function": {"name": SPAWN_SHADOW, "arguments": a}}]}}]}).to_string(),
                json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": b}}]}}]}).to_string(),
                json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}).to_string(),
            ]
            .iter()
            .map(|d| format!("data: {d}"))
            .chain(["data: [DONE]".to_string()])
            .collect::<Vec<_>>()
            .join("\n")
        };
        let cpa = mock_cpa(vec![
            (429, "application/json", r#"{"error":"rate limited"}"#.into()),
            (200, "text/event-stream", sse_tool("c0", "level one")),
            (200, "text/event-stream", sse_tool("c1", "level two")),
            (200, "text/event-stream", sse("leaf answer")),
            (200, "text/event-stream", sse("middle saw: leaf answer")),
            (200, "text/event-stream", sse("root saw: middle saw: leaf answer")),
        ]);
        let url = cpa.url.clone();
        let spawner: Arc<Mutex<Option<Arc<dyn ShadowSpawner>>>> = Arc::new(Mutex::new(None));
        let make = {
            let url = url.clone();
            let spawner = Arc::clone(&spawner);
            move || {
                let mut d = RawApiDriver::new(HarnessKind::RawApiCpa, Endpoint::parse(&url).unwrap(), ApiFlavor::OpenAiChat);
                d.stream = true;
                d.max_depth = 2;
                d.retry_base = Duration::from_millis(5);
                d.spawner = spawner.lock().unwrap().clone();
                d
            }
        };
        let dir = tempfile::tempdir().unwrap();
        let local: Arc<dyn ShadowSpawner> = Arc::new(LocalShadowSpawner {
            make: Box::new(make.clone()),
            workdir: dir.path().to_path_buf(),
        });
        *spawner.lock().unwrap() = Some(local);
        let mut root = make();
        let mut obs = Collect::default();
        let out = run_turn(&mut root, &ember_request(dir.path(), "run-root"), &mut obs);
        let TurnOutcome::Report { text, .. } = out else { panic!("{out:?}") };
        assert_eq!(text, "root saw: middle saw: leaf answer");
        let bodies = cpa.bodies.lock().unwrap().clone();
        assert_eq!(bodies.len(), 6, "one retried call, then two levels down and back up");
        assert!(bodies.iter().all(|b| b["reasoning_effort"] == "max" && b["stream"] == true));
        // The grandchild (depth 2) is not offered the tool: the nesting stops at the driver's limit.
        assert!(bodies[1]["tools"].is_array() && bodies[2]["tools"].is_array());
        assert!(bodies[3].get("tools").is_none());
        assert_eq!(bodies[3]["messages"][0]["content"], "level two");
        let tool_msg = bodies[4]["messages"].as_array().unwrap().iter().find(|m| m["role"] == "tool").unwrap().clone();
        assert!(tool_msg["content"].as_str().unwrap().contains("leaf answer"));
        assert!(obs.events.iter().any(|e| matches!(e, TurnEvent::Text { text } if text.starts_with("root saw"))));
    }

    #[test]
    fn anthropic_messages_policy_stops_and_endpoints() {
        let reply = json!({"model": "claude-x", "stop_reason": "tool_use", "content": [
            {"type": "thinking", "thinking": "plan"}, {"type": "text", "text": "ok"},
            {"type": "tool_use", "id": "tu1", "name": SPAWN_SHADOW, "input": {"brief": "b"}}],
            "usage": {"input_tokens": 1}});
        let r = read_reply(ApiFlavor::AnthropicMessages, &reply);
        assert_eq!((r.content.as_str(), r.reasoning.as_str()), ("ok", "plan"));
        assert_eq!(r.tool_calls[0].args["brief"], "b");
        let filtered = json!({"choices": [{"message": {"content": ""}, "finish_reason": "content_filter"}]});
        assert_eq!(read_reply(ApiFlavor::OpenAiChat, &filtered).policy_stop(), Some(WORD_POLICY_STOP));
        let refused = json!({"choices": [{"message": {"content": null, "refusal": "no"}, "finish_reason": "stop"}]});
        assert_eq!(read_reply(ApiFlavor::OpenAiChat, &refused).policy_stop(), Some(WORD_REFUSED));
        let ep = Endpoint::parse("https://api.anthropic.com/v1/").unwrap();
        assert_eq!((ep.tls, ep.port, ep.path("/messages").as_str()), (true, 443, "/v1/messages"));
        assert!(Endpoint::parse("ftp://x").is_err());
        let mut d = RawApiDriver::new(HarnessKind::RawApiCpa, ep, ApiFlavor::AnthropicMessages);
        let body = d.body(&ModelHarnessTuple::new("claude-x", HarnessKind::RawApiCpa, Effort::Max), &[], 0);
        assert_eq!(body["thinking"]["type"], "enabled");
        assert!(body.get("tools").is_none(), "no spawner, no tool");
        d.spawner = Some(Arc::new(LocalShadowSpawner { make: Box::new(|| -> RawApiDriver { unreachable!() }), workdir: ".".into() }));
        assert_eq!(d.body(&ModelHarnessTuple::new("m", HarnessKind::RawApiCpa, Effort::Max), &[], 0)["tools"][0]["name"], SPAWN_SHADOW);
        // A policy stop ends the turn with its word, over the wire.
        let cpa = mock_cpa(vec![(200, "application/json", filtered.to_string())]);
        let mut native = RawApiDriver::oneiron_native(Endpoint::parse(&cpa.url).unwrap());
        let dir = tempfile::tempdir().unwrap();
        let out = run_turn(&mut native, &ember_request(dir.path(), "r"), &mut Collect::default());
        assert_eq!(out.word(), Some(WORD_POLICY_STOP));
    }
}
