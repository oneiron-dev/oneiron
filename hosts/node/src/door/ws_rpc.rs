//! Typed calls of admitted WebSockets, on the read pool or in the writer queue.
//!
//! A connection reaches a [`Route`] upgraded, its hello done and its key proved: who may connect is decided before it
//! and is no matter of this file. It brings a [`Wire`] and the [`BoundKey`] the Gate gave for its one handshake, and
//! every `rpc.request` on it is then one call through the Gate, made by that key's caller.
//!
//! THE REQUEST is a JSON object with those params of a line's `call` that mean something here, under their names there:
//! `verb`; `args`, the JSON of the verb's input form (none is `null`); `place`; `call`, the call's name;
//! `acts_raw`, the acts the caller's own device signed for that call; and `omit_raw` and `wire`. Any other field
//! is refused, so a request can name no caller (`as`), no method, and no bytes in the place of typed arguments
//! (`args_raw`, `stdin`). The arguments go through the verb's projected binding ([`Forms::rpc_request_bytes`]) and by no
//! other way: a verb that does not project is refused, as are arguments that are not its form, with the door's word for
//! it and no value the request held. None of that reaches the Gate.
//!
//! THE ANSWER is made by the function that answers a line's `call`, and it is that line: the JSON-RPC answer to a
//! request of one call, with its LF, as `host_door_client::ws` reads it. Its `id` is always 1, for the envelope's id
//! says which call it answers. `output` is the JSON of the projected output form ([`Forms::rpc_result_value`]), or
//! `null` when the bytes are not that form. `output_raw` carries the bytes in hex unless the request or its
//! batch sets `omit_raw: true` or `wire: "compact"`. A subscription keeps that choice for every update.
//!
//! THE CALLER is looked at again before each call, on the published view or on the door's loop. Once the key
//! no longer speaks for the caller it was bound to, the call is refused and the connection is closed. A caller refused
//! for any other reason stays connected.

use super::read_pool::ReadPoolHandle;
use super::ws_sub::{
    CoalescePolicy, ConnId, MAX_SUB_BATCH_BYTES, MAX_SUB_BATCH_ITEMS, SubBook, SubClose,
    SubCloseBatch, SubOpen, SubOpenBatch, SubOpenItem, sub_line, sub_value,
};
use super::{
    Asked, Ends, Reply, What, call_named, error, not_the_form, place_of, refused,
    refused_call_for_declared, result, signed_acts, unquoted_text,
};
use crate::Host;
use crate::forms::{DOOR_FRAME, Forms};
use crate::ws::{Answer, Complete, DoorHandler, Sink, Socket, SubBatchEntry, SubRegistrar, Wire};
use core_base::register::Name;
use core_gate::call::BoundKey;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_people::Presented;
use core_rows::scope::Place;
use core_secret::Signature;
use core_vault::SignedAct;
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use std::convert::Infallible;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;

/// What the loop's trace calls these calls: the kind of their envelope.
pub(super) const METHOD: &str = "rpc.request";
pub(super) const METHOD_BATCH: &str = "rpc.batch";

/// Maximum total items (`calls.len() + subscriptions.len()`) permitted in one `rpc.batch` frame.
pub(super) const MAX_WS_BATCH_ITEMS: usize = 64;

/// Maximum raw byte length of one `rpc.batch` payload (1 MiB).
pub(super) const MAX_WS_BATCH_BYTES: usize = 1 << 20;

/// Machine-readable refusal word for oversized batch envelopes.
const WS_BATCH_LIMIT: &str = "host.door_batch_limit";

/// What is no answer of a done or held call: the code, the message and the data of a JSON-RPC error.
pub(super) type NotDone = (i64, String, Option<Value>);

/// A call as its caller writes it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    verb: String,
    #[serde(default)]
    args: Value,
    #[serde(default)]
    place: Option<Value>,
    #[serde(default)]
    call: Option<String>,
    #[serde(default)]
    acts_raw: Vec<String>,
    #[serde(default)]
    omit_raw: bool,
    #[serde(default)]
    wire: Option<String>,
}

/// A `sub.open` payload as its caller writes it, with optional bounded coalescing policy.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SubOpenRequest {
    verb: String,
    #[serde(default)]
    args: Value,
    #[serde(default)]
    place: Option<Value>,
    #[serde(default)]
    #[allow(dead_code)]
    call: Option<String>,
    #[serde(default)]
    acts_raw: Vec<String>,
    #[serde(default)]
    coalesce_ms: Option<u64>,
    #[serde(default)]
    max_wait_ms: Option<u64>,
    #[serde(default)]
    omit_raw: bool,
    #[serde(default)]
    wire: Option<String>,
}

/// One subscription element inside `rpc.batch` or `sub.open_batch`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchSubRequest {
    id: u64,
    verb: String,
    #[serde(default)]
    args: Value,
    #[serde(default)]
    place: Option<Value>,
    #[serde(default)]
    #[allow(dead_code)]
    call: Option<String>,
    #[serde(default)]
    acts_raw: Vec<String>,
    #[serde(default)]
    coalesce_ms: Option<u64>,
    #[serde(default)]
    max_wait_ms: Option<u64>,
    #[serde(default)]
    omit_raw: bool,
    #[serde(default)]
    wire: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RpcBatchEnvelope {
    #[serde(default)]
    calls: Vec<Box<RawValue>>,
    #[serde(default)]
    subscriptions: Vec<Box<RawValue>>,
    #[serde(default)]
    omit_raw: bool,
    #[serde(default)]
    wire: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SubOpenBatchEnvelope {
    subscriptions: Vec<Box<RawValue>>,
    #[serde(default)]
    omit_raw: bool,
    #[serde(default)]
    wire: Option<String>,
}

fn omits_raw(omit_raw: bool, wire: Option<&str>) -> bool {
    omit_raw || wire == Some("compact")
}

pub(super) fn bad_request(why: &str) -> NotDone {
    (-32602, why.to_owned(), None)
}

fn rpc_text(payload: &[u8]) -> Result<&str, NotDone> {
    let text = std::str::from_utf8(payload).map_err(|_| bad_request("the call is no JSON text"))?;
    // A list would be read as the fields in their order.
    if !text.trim_start().starts_with('{') {
        return Err(bad_request("the call is no JSON object"));
    }
    Ok(text)
}

pub(super) fn parse_rpc_object(payload: &[u8]) -> Result<Map<String, Value>, NotDone> {
    match serde_json::from_str::<Value>(rpc_text(payload)?) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(bad_request("the call does not read as a JSON object")),
    }
}

fn read_request(payload: &[u8]) -> Result<Request, NotDone> {
    let text = rpc_text(payload)?;
    serde_json::from_str(text).map_err(|e| {
        let why = unquoted_text(&e, text);
        bad_request(&format!("the call does not read: {why}"))
    })
}

fn typed_args(forms: &Forms, verb: &str, args: Value) -> Result<(Name, Vec<u8>), NotDone> {
    // The error of a text that is no name holds the text.
    let verb = Name::parse(verb).map_err(|_| bad_request("the call's verb is no name"))?;
    match forms.rpc_request_bytes(&verb, args) {
        Some(Ok(bytes)) => Ok((verb, bytes)),
        Some(Err(not)) => Err(not_the_form(&not)),
        None => Err(not_projected(&verb)),
    }
}

/// One typed call as the loop takes it, read and converted on the connection's own thread. Its caller is the key the
/// connection proved, which the Gate alone makes: nothing in a request could name another.
pub(super) struct Call {
    conn: Option<ConnId>,
    pub(super) key: BoundKey,
    call: CallId,
    verb: Name,
    args: Vec<u8>,
    place: Place,
    pub(super) acts: Vec<SignedAct>,
    pub(super) omit_raw: bool,
}

impl Call {
    pub(super) fn verb(&self) -> &Name {
        &self.verb
    }

    pub(super) fn conn(&self) -> Option<ConnId> {
        self.conn
    }

    pub(super) fn bound_req(&self, place_from_input: &std::collections::BTreeSet<Name>) -> CallReq {
        // Gate reads the bound key instead of the proof. No other entry would accept this.
        CallReq {
            call: self.call,
            verb: self.verb.clone(),
            input: super::frame_input(place_from_input, &self.verb, self.args.clone(), self.place),
            presented: Presented::Key {
                key: self.key.key(),
                signature: Signature::from_stored(&[0]).expect("a format byte"),
            },
            for_whom: None,
            place: self.place,
        }
    }

    fn with_conn(mut self, conn: ConnId) -> Self {
        self.conn = Some(conn);
        self
    }

    fn read(key: &BoundKey, forms: &Forms, payload: &[u8]) -> Result<Call, NotDone> {
        let request = read_request(payload)?;
        let (verb, args) = typed_args(forms, &request.verb, request.args)?;
        Ok(Call {
            conn: None,
            key: key.clone(),
            call: call_named(request.call.as_deref()),
            verb,
            args,
            place: place_of(forms, request.place)?,
            acts: signed_acts(request.acts_raw)?,
            omit_raw: omits_raw(request.omit_raw, request.wire.as_deref()),
        })
    }
}

/// One validated or door-frame-rejected call inside an [`RpcBatch`].
pub(super) enum ParsedBatchCall {
    Ready(Call),
    Rejected(NotDone),
}

/// One validated `rpc.batch` frame carrying ordered typed calls and optional inline subscriptions.
pub(super) struct RpcBatch {
    conn: ConnId,
    key: BoundKey,
    pub(super) calls: Vec<ParsedBatchCall>,
    pub(super) subs: Vec<SubOpenItem>,
}

impl RpcBatch {
    pub(super) fn conn(&self) -> ConnId {
        self.conn
    }

    pub(super) fn verbs(&self) -> String {
        let mut out = Vec::with_capacity(self.calls.len() + self.subs.len());
        for item in &self.calls {
            match item {
                ParsedBatchCall::Ready(call) => out.push(call.verb.as_str().to_owned()),
                ParsedBatchCall::Rejected(_) => out.push("-".into()),
            }
        }
        for item in &self.subs {
            out.push(
                item.verb()
                    .map(|v| v.as_str().to_owned())
                    .unwrap_or_else(|| "-".into()),
            );
        }
        if out.is_empty() {
            "-".into()
        } else {
            out.join("+")
        }
    }

    pub(super) fn any_call_verb(&self, mut pred: impl FnMut(&str) -> bool) -> bool {
        self.calls.iter().any(|item| match item {
            ParsedBatchCall::Ready(call) => pred(call.verb.as_str()),
            ParsedBatchCall::Rejected(_) => false,
        })
    }
}

/// The refusal of a verb this host has no typed binding for: its input or its output is bytes, or it is no verb here.
fn not_projected(verb: &Name) -> NotDone {
    let why = "this host projects no typed form of it";
    let message = format!("{DOOR_FRAME}: {verb} is no typed call: {why}");
    let data = json!({"word": DOOR_FRAME, "verb": verb.as_str(), "why": why});
    (-32602, message, Some(data))
}

/// The answer's payload: the line the door gives a request of one call.
pub(super) fn line(answered: Result<Value, NotDone>) -> String {
    let id = Value::from(1);
    let mut line = match answered {
        Ok(value) => result(id, value),
        Err((code, message, data)) => error(id, code, &message, data),
    };
    line.push('\n');
    line
}

fn read_sub_open_request(payload: &[u8]) -> Result<SubOpenRequest, NotDone> {
    let text = rpc_text(payload)?;
    serde_json::from_str(text).map_err(|e| {
        let why = unquoted_text(&e, text);
        bad_request(&format!("the call does not read: {why}"))
    })
}

fn read_sub_open(
    conn: ConnId,
    id: u64,
    generation: u64,
    key: &BoundKey,
    forms: &Forms,
    payload: &[u8],
    sink: Sink,
) -> Result<SubOpen, NotDone> {
    let request = read_sub_open_request(payload)?;
    if !request.acts_raw.is_empty() {
        return Err(bad_request("a subscription takes no signed acts"));
    }
    let policy = CoalescePolicy::from_options(request.coalesce_ms, request.max_wait_ms)?;
    let (verb, args) = typed_args(forms, &request.verb, request.args)?;
    Ok(SubOpen {
        conn,
        id,
        generation,
        key: key.clone(),
        verb,
        args,
        place: place_of(forms, request.place)?,
        policy,
        omit_raw: omits_raw(request.omit_raw, request.wire.as_deref()),
        sink,
    })
}

fn parse_batch_sub_items(
    conn: ConnId,
    key: &BoundKey,
    forms: &Forms,
    raw_subs: &[Box<RawValue>],
    env_omit_raw: bool,
    registrar: &mut SubRegistrar<'_>,
    sink: &Sink,
) -> Result<Vec<SubOpenItem>, NotDone> {
    let mut items = Vec::with_capacity(raw_subs.len());
    for raw in raw_subs {
        let text = raw.get();
        if !text.trim_start().starts_with('{') {
            return Err(bad_request("a batch subscription item is no JSON object"));
        }
        let req: BatchSubRequest = serde_json::from_str(text).map_err(|e| {
            let why = unquoted_text(&e, text);
            bad_request(&format!("the batch subscription does not read: {why}"))
        })?;
        let Some(generation) = registrar.try_reserve(req.id) else {
            return Err(bad_request(
                "subscription id already open or duplicated in batch",
            ));
        };
        if !req.acts_raw.is_empty() {
            items.push(SubOpenItem::Rejected {
                id: req.id,
                generation,
                error: bad_request("a subscription takes no signed acts"),
            });
            continue;
        }
        let policy = match CoalescePolicy::from_options(req.coalesce_ms, req.max_wait_ms) {
            Ok(policy) => policy,
            Err(error) => {
                items.push(SubOpenItem::Rejected {
                    id: req.id,
                    generation,
                    error,
                });
                continue;
            }
        };
        let (verb, args) = match typed_args(forms, &req.verb, req.args) {
            Ok(pair) => pair,
            Err(error) => {
                items.push(SubOpenItem::Rejected {
                    id: req.id,
                    generation,
                    error,
                });
                continue;
            }
        };
        let place = match place_of(forms, req.place) {
            Ok(place) => place,
            Err(error) => {
                items.push(SubOpenItem::Rejected {
                    id: req.id,
                    generation,
                    error,
                });
                continue;
            }
        };
        items.push(SubOpenItem::Ready(SubOpen {
            conn,
            id: req.id,
            generation,
            key: key.clone(),
            verb,
            args,
            place,
            policy,
            omit_raw: env_omit_raw || omits_raw(req.omit_raw, req.wire.as_deref()),
            sink: sink.clone(),
        }));
    }
    Ok(items)
}

pub(super) fn rpc_item_value(answered: Result<Value, NotDone>) -> Value {
    match answered {
        Ok(value) => json!({"jsonrpc": "2.0", "id": 1, "result": value}),
        Err((code, message, data)) => {
            let mut err = json!({"code": code, "message": message});
            if let Some(data) = data {
                err["data"] = data;
            }
            json!({"jsonrpc": "2.0", "id": 1, "error": err})
        }
    }
}

pub(super) fn batch_payload(
    commit: u64,
    results: Vec<Value>,
    subscriptions: Vec<Value>,
    aborted: bool,
) -> Vec<u8> {
    let mut payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "commit": commit,
        "result": {"results": results, "subscriptions": subscriptions, "aborted": aborted}
    })
    .to_string();
    payload.push('\n');
    payload.into_bytes()
}

fn batch_limit_not_done(message: &str, data: Value) -> NotDone {
    (-32600, message.to_owned(), Some(data))
}

/// The way of admitted WebSockets into the queue of the door that gave it ([`Host::serve_with_sockets`]).
#[derive(Clone)]
pub struct Route {
    pub(super) queue: mpsc::Sender<Asked>,
    /// Raised with each call, as with each line: a tick of the loop yields to it.
    pub(super) waiting: Arc<AtomicBool>,
    forms: Arc<Forms>,
    pub(super) commit: Arc<AtomicU64>,
    next_conn: Arc<AtomicU64>,
    read_pool: Option<ReadPoolHandle>,
}

impl Route {
    #[cfg(test)]
    pub(super) fn new(
        queue: mpsc::Sender<Asked>,
        waiting: Arc<AtomicBool>,
        forms: Arc<Forms>,
    ) -> Self {
        Self::with_commit(queue, waiting, forms, Arc::new(AtomicU64::new(0)))
    }

    pub(super) fn with_commit(
        queue: mpsc::Sender<Asked>,
        waiting: Arc<AtomicBool>,
        forms: Arc<Forms>,
        commit: Arc<AtomicU64>,
    ) -> Self {
        Self {
            queue,
            waiting,
            forms,
            commit,
            next_conn: Arc::new(AtomicU64::new(1)),
            read_pool: None,
        }
    }

    pub(super) fn with_read_pool(mut self, pool: ReadPoolHandle) -> Self {
        self.read_pool = Some(pool);
        self
    }

    /// Serves one admitted connection as the caller `key` was bound to, on the calling thread: each connection has its
    /// own. Independent reads go straight to the pool. More requests may come before one is
    /// answered. `Ok` once the peer closed it, or once this end did because the key no longer speaks for that caller;
    /// an error when the connection breaks or the door has stopped. The connection ends with it.
    pub fn serve<S: Socket>(&self, mut wire: Wire<S>, key: BoundKey) -> io::Result<()> {
        let conn = ConnId(self.next_conn.fetch_add(1, Ordering::Relaxed));
        let mut handler = ConnHandler {
            route: self,
            conn,
            key,
            opened_any_sub: false,
            pending_writer_calls: Arc::default(),
        };
        wire.pump_door(&mut handler)
    }

    /// Hands the loop one call, and the way back for its answer.
    fn submit(&self, call: Call, complete: Complete<Answer>) -> io::Result<()> {
        let asked = Asked::rpc(What::Rpc(Box::new(call)), complete, Instant::now());
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_rpc_batch(&self, batch: RpcBatch, complete: Complete<Answer>) -> io::Result<()> {
        let asked = Asked::rpc(What::RpcBatch(Box::new(batch)), complete, Instant::now());
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_sub_open(&self, open: SubOpen) -> io::Result<()> {
        let asked = Asked {
            what: What::SubOpen(Box::new(open)),
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_sub_open_batch(&self, batch: SubOpenBatch) -> io::Result<()> {
        let asked = Asked {
            what: What::SubOpenBatch(Box::new(batch)),
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_sub_close(&self, close: SubClose) -> io::Result<()> {
        let asked = Asked {
            what: What::SubClose(close),
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_sub_close_batch(&self, batch: SubCloseBatch) -> io::Result<()> {
        let asked = Asked {
            what: What::SubCloseBatch(batch),
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_sub_flush(&self, conn: ConnId) -> io::Result<()> {
        let asked = Asked {
            what: What::SubFlush(conn),
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.queue.send(asked).map_err(|_| stopped())?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn submit_conn_closed(&self, conn: ConnId) {
        let asked = Asked {
            what: What::WsConnClosed(conn),
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        let _ = self.queue.send(asked);
        self.waiting.store(true, Ordering::SeqCst);
    }
}

struct ConnHandler<'a> {
    route: &'a Route,
    conn: ConnId,
    key: BoundKey,
    opened_any_sub: bool,
    pending_writer_calls: Arc<AtomicUsize>,
}

struct PendingWriter(Arc<AtomicUsize>);

impl Drop for PendingWriter {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

impl ConnHandler<'_> {
    fn available_pool(&self) -> Option<&ReadPoolHandle> {
        self.route
            .read_pool
            .as_ref()
            .filter(|_| self.pending_writer_calls.load(Ordering::Acquire) == 0)
    }

    // Capture the guard before enqueue: a send failure or an unanswered call also releases it.
    fn writer_reply(&self, complete: Complete<Answer>) -> Complete<Answer> {
        self.pending_writer_calls.fetch_add(1, Ordering::AcqRel);
        let pending = PendingWriter(self.pending_writer_calls.clone());
        Box::new(move |answer| {
            drop(pending);
            complete(answer)
        })
    }

    fn submit_rpc_batch(&self, batch: RpcBatch, complete: Complete<Answer>) -> io::Result<()> {
        let (batch, complete) = if let Some(pool) = self.available_pool() {
            match pool.try_offload_rpc_batch(batch, complete, Instant::now()) {
                Ok(()) => return Ok(()),
                Err(work) => work,
            }
        } else {
            (batch, complete)
        };
        self.route
            .submit_rpc_batch(batch, self.writer_reply(complete))
    }
}

impl DoorHandler for ConnHandler<'_> {
    fn on_rpc(&mut self, request: Vec<u8>, complete: Complete<Answer>) -> io::Result<()> {
        let call = match Call::read(&self.key, &self.route.forms, &request) {
            Ok(call) => call.with_conn(self.conn),
            Err(not) => return complete(line(Err(not)).into_bytes().into()),
        };
        let (call, complete) = if let Some(pool) = self.available_pool() {
            match pool.try_offload_rpc(call, complete, Instant::now()) {
                Ok(()) => return Ok(()),
                Err(work) => work,
            }
        } else {
            (call, complete)
        };
        self.route.submit(call, self.writer_reply(complete))
    }

    fn on_rpc_batch(
        &mut self,
        request: Vec<u8>,
        subs: &mut SubRegistrar<'_>,
        sink: Sink,
        complete: Complete<Answer>,
    ) -> io::Result<()> {
        if request.len() > MAX_WS_BATCH_BYTES {
            let err = batch_limit_not_done(
                "rpc.batch exceeds maximum byte limit",
                json!({"word": WS_BATCH_LIMIT, "max_bytes": MAX_WS_BATCH_BYTES}),
            );
            return complete(line(Err(err)).into_bytes().into());
        }
        let text = match rpc_text(&request) {
            Ok(text) => text,
            Err(not) => return complete(line(Err(not)).into_bytes().into()),
        };
        let envelope: RpcBatchEnvelope = match serde_json::from_str(text) {
            Ok(env) => env,
            Err(e) => {
                let why = unquoted_text(&e, text);
                return complete(
                    line(Err(bad_request(&format!(
                        "the rpc.batch does not read: {why}"
                    ))))
                    .into_bytes()
                    .into(),
                );
            }
        };
        let total = envelope
            .calls
            .len()
            .saturating_add(envelope.subscriptions.len());
        if total == 0 {
            return complete(
                line(Err((-32600, "empty rpc.batch".into(), None)))
                    .into_bytes()
                    .into(),
            );
        }
        if total > MAX_WS_BATCH_ITEMS {
            let err = batch_limit_not_done(
                "rpc.batch exceeds maximum item count",
                json!({"word": WS_BATCH_LIMIT, "max_items": MAX_WS_BATCH_ITEMS}),
            );
            return complete(line(Err(err)).into_bytes().into());
        }

        let env_omit_raw = omits_raw(envelope.omit_raw, envelope.wire.as_deref());
        let mut calls = Vec::with_capacity(envelope.calls.len());
        for raw in &envelope.calls {
            match Call::read(&self.key, &self.route.forms, raw.get().as_bytes()) {
                Ok(mut call) => {
                    call.omit_raw |= env_omit_raw;
                    calls.push(ParsedBatchCall::Ready(call.with_conn(self.conn)));
                }
                Err(not) => calls.push(ParsedBatchCall::Rejected(not)),
            }
        }
        let sub_items = match parse_batch_sub_items(
            self.conn,
            &self.key,
            &self.route.forms,
            &envelope.subscriptions,
            env_omit_raw,
            subs,
            &sink,
        ) {
            Ok(items) => items,
            Err(not) => {
                // `SubRegistrar` rolls back all tentative reservations on drop.
                return complete(line(Err(not)).into_bytes().into());
            }
        };

        let any_ready_call = calls.iter().any(|c| matches!(c, ParsedBatchCall::Ready(_)));
        let any_ready_sub = sub_items.iter().any(|s| matches!(s, SubOpenItem::Ready(_)));
        if !any_ready_call && !any_ready_sub {
            // Every item was refused at the door frame: answer locally without touching the loop.
            let commit = self.route.commit.load(Ordering::Relaxed);
            let results: Vec<Value> = calls
                .into_iter()
                .map(|c| match c {
                    ParsedBatchCall::Rejected(not) => rpc_item_value(Err(not)),
                    ParsedBatchCall::Ready(_) => unreachable!(),
                })
                .collect();
            let sub_snapshots: Vec<Value> = sub_items
                .into_iter()
                .map(|s| match s {
                    SubOpenItem::Rejected { id, error, .. } => json!({
                        "id": id,
                        "open": false,
                        "commit": commit,
                        "data": sub_value(Err(error), commit),
                    }),
                    SubOpenItem::Ready(_) => unreachable!(),
                })
                .collect();
            return complete(batch_payload(commit, results, sub_snapshots, false).into());
        }

        if !sub_items.is_empty() {
            self.opened_any_sub = true;
        }
        let batch = RpcBatch {
            conn: self.conn,
            key: self.key.clone(),
            calls,
            subs: sub_items,
        };
        self.submit_rpc_batch(batch, complete)?;
        subs.commit();
        Ok(())
    }

    fn on_sub_open(
        &mut self,
        id: u64,
        generation: u64,
        request: Vec<u8>,
        sink: Sink,
    ) -> io::Result<()> {
        match read_sub_open(
            self.conn,
            id,
            generation,
            &self.key,
            &self.route.forms,
            &request,
            sink.clone(),
        ) {
            Ok(open) => {
                self.opened_any_sub = true;
                self.route.submit_sub_open(open)
            }
            Err(not) => {
                let commit = self.route.commit.load(Ordering::Relaxed);
                let bytes = sub_line(Err(not), commit).into_bytes();
                sink.push_sub(id, generation, bytes, false, false)
            }
        }
    }

    fn on_sub_open_batch(
        &mut self,
        request: Vec<u8>,
        subs: &mut SubRegistrar<'_>,
        sink: Sink,
    ) -> io::Result<()> {
        if request.len() > MAX_SUB_BATCH_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "sub.open_batch exceeds maximum byte limit",
            ));
        }
        let text = rpc_text(&request).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "sub.open_batch is no JSON object",
            )
        })?;
        let envelope: SubOpenBatchEnvelope = serde_json::from_str(text).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "invalid sub.open_batch payload")
        })?;
        if envelope.subscriptions.is_empty() || envelope.subscriptions.len() > MAX_SUB_BATCH_ITEMS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "sub.open_batch count out of bounds",
            ));
        }
        let items = parse_batch_sub_items(
            self.conn,
            &self.key,
            &self.route.forms,
            &envelope.subscriptions,
            omits_raw(envelope.omit_raw, envelope.wire.as_deref()),
            subs,
            &sink,
        )
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid or duplicate subscription in sub.open_batch",
            )
        })?;
        let any_ready = items.iter().any(|s| matches!(s, SubOpenItem::Ready(_)));
        if !any_ready {
            let commit = self.route.commit.load(Ordering::Relaxed);
            let mut entries = Vec::with_capacity(items.len());
            for item in items {
                if let SubOpenItem::Rejected {
                    id,
                    generation,
                    error,
                } = item
                {
                    entries.push(SubBatchEntry {
                        id,
                        generation,
                        bytes: sub_line(Err(error), commit).into_bytes(),
                        keep_open: false,
                    });
                }
            }
            subs.commit();
            if entries.len() == 1 {
                let entry = entries.pop().expect("single entry");
                return sink.push_sub(entry.id, entry.generation, entry.bytes, false, false);
            }
            return sink.push_sub_batch(entries, false);
        }
        self.opened_any_sub = true;
        let batch = SubOpenBatch {
            conn: self.conn,
            sink,
            items,
        };
        self.route.submit_sub_open_batch(batch)?;
        subs.commit();
        Ok(())
    }

    fn on_sub_close(&mut self, id: u64, generation: u64) -> io::Result<()> {
        if self.opened_any_sub {
            self.route.submit_sub_close(SubClose {
                conn: self.conn,
                id,
                generation,
            })
        } else {
            Ok(())
        }
    }

    fn on_sub_close_batch(&mut self, closed: Vec<(u64, u64)>) -> io::Result<()> {
        if self.opened_any_sub && !closed.is_empty() {
            self.route.submit_sub_close_batch(SubCloseBatch {
                conn: self.conn,
                items: closed,
            })
        } else {
            Ok(())
        }
    }

    fn on_sub_flush(&mut self) -> io::Result<()> {
        if self.opened_any_sub {
            self.route.submit_sub_flush(self.conn)
        } else {
            Ok(())
        }
    }

    fn on_close(&mut self) {
        if self.opened_any_sub {
            self.route.submit_conn_closed(self.conn);
        }
    }
}

pub(super) fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "the door has stopped")
}

impl Host {
    /// The answer to one typed call, and whether its connection ends with it.
    pub(super) fn answer_rpc(&mut self, call: &Call) -> (String, Ends) {
        if let Err(refusal) = self.gate.check_bound(&call.key, self.clock.now()) {
            let answer = CallAnswer::Refused {
                refusal,
                receipt: None,
            };
            return (self.rpc_line(call, answer), Ends::Connection);
        }
        // An empty list would take back what the caller's device handed in on a line.
        if !call.acts.is_empty() {
            self.gate.hand_signed_acts(call.call, call.acts.clone());
        }
        let Ok(answer) =
            self.with_report_intake::<Infallible>(&call.verb, |host| Ok(host.call_as_bound(call)));
        (self.rpc_line(call, answer), Ends::Nothing)
    }

    fn rpc_line(&self, call: &Call, answer: CallAnswer) -> String {
        line(self.call_answer_with_raw(
            call.verb.clone(),
            answer,
            Forms::rpc_result_value,
            call.omit_raw,
        ))
    }

    fn rpc_value(&self, item: &ParsedBatchCall, answer: CallAnswer) -> Value {
        let (verb, omit_raw) = match item {
            ParsedBatchCall::Ready(call) => (call.verb.clone(), call.omit_raw),
            ParsedBatchCall::Rejected(_) => (Name::new("rpc.batch"), false),
        };
        rpc_item_value(self.call_answer_with_raw(verb, answer, Forms::rpc_result_value, omit_raw))
    }

    /// Answers one `rpc.batch` frame on the door's main loop: executes ordered calls (grouping
    /// writes with `begin_line`/`end_line`) and evaluates/registers optional inline subscriptions,
    /// re-verifying [`core_gate::Gate::check_bound`] before EVERY item and aborting remaining
    /// items + closing the connection cleanly on mid-batch key revocation.
    pub(super) fn answer_rpc_batch(
        &mut self,
        batch: &RpcBatch,
        mut subs: Option<(&mut SubBook, &mut u64, &AtomicU64)>,
    ) -> (Answer, Ends) {
        let mut results = Vec::with_capacity(batch.calls.len());
        let mut sub_snapshots = Vec::with_capacity(batch.subs.len());
        let mut closed_subs = Vec::new();
        let mut aborted = false;

        if !batch.calls.is_empty() {
            self.gate.begin_line();
            for item in &batch.calls {
                if let Err(refusal) = self.gate.check_bound(&batch.key, self.clock.now()) {
                    let answer = CallAnswer::Refused {
                        refusal,
                        receipt: None,
                    };
                    results.push(self.rpc_value(item, answer));
                    aborted = true;
                    break;
                }
                match item {
                    ParsedBatchCall::Ready(call) => {
                        if !call.acts.is_empty() {
                            self.gate.hand_signed_acts(call.call, call.acts.clone());
                        }
                        let Ok(answer) = self
                            .with_report_intake::<Infallible>(&call.verb, |host| {
                                Ok(host.call_as_bound(call))
                            });
                        results.push(self.rpc_value(item, answer));
                    }
                    ParsedBatchCall::Rejected(not) => {
                        results.push(rpc_item_value(Err(not.clone())));
                    }
                }
            }
            if let Err(refusal) = self.gate.end_line() {
                for item in &batch.subs {
                    closed_subs.push(item.id_and_gen());
                }
                let err_line = line(Err(refused(refusal))).into_bytes();
                let ends = if aborted {
                    Ends::Connection
                } else {
                    Ends::Nothing
                };
                return (
                    Answer::with_closed_subs(err_line, aborted, closed_subs),
                    ends,
                );
            }
        }

        if aborted {
            for item in &batch.subs {
                closed_subs.push(item.id_and_gen());
            }
            if let Some((book, _, _)) = &mut subs {
                (*book).remove_conn(batch.conn);
            }
        } else if !batch.subs.is_empty() {
            if let Some((book, seq, commit_seq)) = &mut subs {
                self.flush_conn_subscriptions(batch.conn, *book, *seq, *commit_seq);
                let mut iter = batch.subs.iter();
                while let Some(item) = iter.next() {
                    if let Err(refusal) = self.gate.check_bound(&batch.key, self.clock.now()) {
                        let (id, generation) = item.id_and_gen();
                        closed_subs.push((id, generation));
                        let verb = item
                            .verb()
                            .cloned()
                            .unwrap_or_else(|| Name::new("sub.open"));
                        let not = refused_call_for_declared(&verb, refusal, None, |k| {
                            self.key_admitted_by_known_decl(&verb, k)
                        });
                        let commit = self.gate.seq();
                        sub_snapshots.push(json!({
                            "id": id,
                            "open": false,
                            "commit": commit,
                            "data": sub_value(Err(not), commit),
                        }));
                        for remaining in iter {
                            closed_subs.push(remaining.id_and_gen());
                        }
                        (*book).remove_conn(batch.conn);
                        aborted = true;
                        break;
                    }
                    match item {
                        SubOpenItem::Ready(open) => {
                            let eval =
                                self.register_sub_for_batch(open.clone(), *book, *commit_seq);
                            let data: Value =
                                serde_json::from_slice(&eval.bytes).unwrap_or(Value::Null);
                            if eval.disconnect {
                                closed_subs.push((eval.id, eval.generation));
                                sub_snapshots.push(json!({
                                    "id": eval.id,
                                    "open": false,
                                    "commit": eval.commit,
                                    "data": data,
                                }));
                                for remaining in iter {
                                    closed_subs.push(remaining.id_and_gen());
                                }
                                (*book).remove_conn(batch.conn);
                                aborted = true;
                                break;
                            }
                            if !eval.keep_open {
                                closed_subs.push((eval.id, eval.generation));
                            }
                            sub_snapshots.push(json!({
                                "id": eval.id,
                                "open": eval.keep_open,
                                "commit": eval.commit,
                                "data": data,
                            }));
                        }
                        SubOpenItem::Rejected {
                            id,
                            generation,
                            error,
                        } => {
                            closed_subs.push((*id, *generation));
                            let commit = self.gate.seq();
                            sub_snapshots.push(json!({
                                "id": id,
                                "open": false,
                                "commit": commit,
                                "data": sub_value(Err(error.clone()), commit),
                            }));
                        }
                    }
                }
            } else {
                for item in &batch.subs {
                    closed_subs.push(item.id_and_gen());
                }
            }
        }

        let payload = batch_payload(self.gate.seq(), results, sub_snapshots, aborted);
        let ends = if aborted {
            Ends::Connection
        } else {
            Ends::Nothing
        };
        (
            Answer::with_closed_subs(payload, aborted, closed_subs),
            ends,
        )
    }

    /// [`Host::call`] for a caller its connection proved: the same clock, speakers and pairing around the Gate's entry
    /// for a bound key.
    fn call_as_bound(&mut self, call: &Call) -> CallAnswer {
        let times = self.clock.now();
        self.speakers_now();
        let mut req = call.bound_req(&self.place_from_input);
        let consent = super::consent::Consent::prepare(&call.verb, &mut req.input);
        let answer = self.gate.call_bound(&call.key, req, times);
        self.vault_ids.refresh(&self.gate);
        self.meet_paired(&call.verb, &answer);
        self.follow_embedder_if_secret_changed(&call.verb, &answer);
        match consent {
            Some(code) => code.deliver(answer),
            None => answer,
        }
    }
}

#[cfg(test)]
pub(in crate::door) mod tests {
    use super::*;
    use crate::Opening;
    use crate::door::DoorQueue;
    use crate::door::read_pool::tests::{bound_machine, put_record, records, with_pool};
    use crate::door::{OwnKey, Side, ask, fresh_bytes, fresh_name, new_world_place, proofs_as};
    use crate::outside::SharedPath;
    use crate::ws::{Frame, Limits};
    use core_base::hex;
    use core_base::register::Refusal;
    use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom};
    use core_checkin::{classes, mode_row_id};
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_gate::core_body::part_a::setting::ValueInForce;
    use core_gate::core_body::part_a::setting::{READ as READ_SETTING, SET, SlotValue};
    use core_gate::core_body::part_b::checkin::{ANSWER, ModeChange, OPEN_ASKS, WRITE_MODE_ROW};
    use core_gate::core_body::part_b::grant::GIVE;
    use core_gate::core_body::part_b::people::{ACCEPT, ENROL_KEY, INVITE, InviteArgs};
    use core_gate::core_body::part_b::people::{READ_OWN, REMOVE_KEY, RemoveKeyArgs};
    use core_gate::tables::keys::RECOVERY_WAIT_MS;
    use core_gate::tick::TickBudget;
    use core_gate::types::Receipt;
    use core_grant::fold::Give;
    use core_grant::{GrantKind, Reach};
    use core_machine::MachineId;
    use core_pack_api::decls::grant::{Holder, powers};
    use core_pack_api::decls::setting::Value as SettingValue;
    use core_pack_api::rows::memory::Source;
    use core_people::{PersonId, PersonKind};
    use core_replica::path::Port;
    use core_secret::{KeyHandle, Keystore};
    use core_setting::SettingPlace;
    use core_vault::ActBody;
    use host_door_client::Caller;
    use host_door_client::answers::RawAnswer;
    use host_door_client::ws::{Frame as ClientFrame, Wire as ClientWire};
    use proofs_host::Machine;
    use serde::Serialize;
    use std::io::Write;
    use std::num::NonZeroUsize;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::thread;
    use std::time::Duration;
    use tungstenite::handshake::server::{Request as Upgrade, Response};
    use tungstenite::{Message, WebSocket};

    /// Longer than any step here takes: past it a test fails and does not hang.
    const PATIENCE: Duration = Duration::from_secs(60);
    const DECODED: usize = 1 << 20;

    type Connection = (Wire<UnixStream>, BoundKey);

    /// A vault of Ann's on this machine.
    pub(in crate::door) struct Bench {
        dir: tempfile::TempDir,
        pub(in crate::door) host: Host,
    }

    /// A person Ann let in, whose key was made in a folder of its own and signs there alone.
    struct Member {
        person: PersonId,
        folder: PathBuf,
    }

    /// The real client of one WebSocket, and the key it proved.
    struct Client {
        wire: ClientWire<UnixStream>,
        key: OwnKey,
        calls: u64,
    }

    /// The Unix door while the host serves it, and each WebSocket's end as [`Route::serve`] gave it.
    struct Doors {
        owner: PathBuf,
        seats: PathBuf,
        ended: mpsc::Receiver<io::Result<()>>,
    }

    /// Stops the host once the work beside it is over, however it ends.
    struct Stop(PathBuf);

    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = ask(&self.0, "stop", &json!({}));
        }
    }

    /// An act of Ann's, told under its one name until it is done. The asks it opens are answered yes, by her hand.
    fn ann_does(
        mut door: impl FnMut(&str, Value) -> Value,
        verb: Name,
        args: impl Serialize,
    ) -> Value {
        let act = json!({"verb": verb.as_str(), "args": args, "call": fresh_name()});
        for _ in 0..20 {
            let answer = door("call", act.clone());
            match answer["result"]["answer"].as_str() {
                Some("done") => return answer["result"]["output"].clone(),
                Some("held") => {}
                _ => panic!("{verb}: {answer}"),
            }
            let asks = door("call", json!({"verb": OPEN_ASKS.as_str()}));
            for ask in asks["result"]["output"].as_array().expect("the open asks") {
                let yes = json!({
                    "ask": ask["ask"],
                    "reply": Reply::ApproveOnce,
                    "proof": ProofKind::ConfirmByHand,
                    "effect": ask["effect"],
                });
                door("call", json!({"verb": ANSWER.as_str(), "args": yes}));
            }
        }
        panic!("{verb}: never done")
    }

    impl Bench {
        pub(in crate::door) fn open() -> Bench {
            let dir = tempfile::tempdir().expect("a folder");
            let (data, keys) = (dir.path().join("data"), dir.path().join("keys"));
            let opening = Opening {
                first_person: "Ann".into(),
                ..Opening::on_this_machine(data, keys)
            };
            let host = Host::open(opening).expect("a vault of Ann's");
            Bench { dir, host }
        }

        /// An act of Ann's on her side of the door, in process.
        pub(in crate::door) fn ann(&mut self, verb: Name, args: impl Serialize) -> Value {
            let door = |method: &str, params: Value| {
                let line = json!({"id": 1, "method": method, "params": params}).to_string();
                let (answer, _) = self.host.answer_line(&line, Side::Owners, None);
                serde_json::from_str(&answer).expect("an answer")
            };
            ann_does(door, verb, args)
        }

        pub(in crate::door) fn subscriber(&mut self) -> (PersonId, OwnKey, BoundKey) {
            let mia = self.let_in("Mia");
            self.give(&mia, &[powers::READ]);
            self.never_ask();
            let (client, (_, bound)) = self.admit(&mia);
            (mia.person, client.key, bound)
        }

        fn let_in(&mut self, label: &str) -> Member {
            let invite = InviteArgs {
                kind: PersonKind::Human,
                label: label.into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            };
            let invited = self.ann(INVITE, invite);
            self.ann(ACCEPT, json!({"invitation": invited["invitation"]}));
            let person = serde_json::from_value(invited["person"].clone()).expect("a person");
            let folder = self.dir.path().join(label);
            let key = OwnKey::make(&folder).expect("a key of one's own");
            let vault = self.host.gate.open_report().expect("an open vault").vault;
            self.ann(ENROL_KEY, key.enrol_args(vault, person));
            Member { person, folder }
        }

        fn give(&mut self, member: &Member, powers: &[Name]) {
            let holder = Holder::person(member.person);
            let powers = powers.iter().cloned().collect();
            let give = Give::new(holder, None, powers, Reach::Vault, GrantKind::Ordinary);
            self.ann(GIVE, give);
        }

        /// Ann's row: reversible work asks nobody.
        fn never_ask(&mut self) {
            let about = Subject::Class(classes::REVERSIBLE_WORK);
            let whom = Whom::Everyone;
            let author = Author::PolicyHolder(self.host.gate.first_person().expect("Ann"));
            let row = ModeRow {
                id: mode_row_id(&about, &Reach::Vault, &whom, &author),
                about,
                at: Reach::Vault,
                whom,
                mode: Mode::NeverAsk,
                author,
            };
            self.ann(WRITE_MODE_ROW, ModeChange::Put(row));
        }

        /// One connection of `member`'s over a real socket pair. The real client proves her key on it: over a
        /// challenge of this Gate, in its upgrade request, for the Gate to bind. This end is what a listener would do
        /// and is nothing a program could reach.
        fn admit(&mut self, member: &Member) -> (Client, Connection) {
            let (near, far) = UnixStream::pair().expect("a socket pair");
            for end in [&near, &far] {
                end.set_read_timeout(Some(PATIENCE)).expect("a timeout");
            }
            let folder = member.folder.clone();
            let client = thread::spawn(move || {
                let key = OwnKey::open(&folder).expect("her key");
                let wire = ClientWire::open(near, "ws://localhost/door", &key, DECODED);
                Client {
                    wire: wire.expect("an admitted client"),
                    key,
                    calls: 0,
                }
            });

            let handshake = CallId::of(&[&fresh_bytes()]);
            let at = self.host.clock.now();
            let challenge = self.host.gate.challenge_for(handshake, at);
            let challenge = serde_json::to_string(&challenge).expect("a challenge");
            writeln!(&far, "{challenge}").expect("the challenge is sent");
            let mut proof = String::new();
            let socket = tungstenite::accept_hdr(far, |upgrade: &Upgrade, response: Response| {
                let header = upgrade.headers()["X-Oneiron-Proof"].to_str();
                proof = header.expect("a proof in text").to_string();
                Ok(response)
            })
            .expect("an upgrade");
            let proof = hex::decode_vec(&proof).expect("a proof in hex");
            let caller: Caller = serde_json::from_slice(&proof).expect("a key and its signature");
            let presented = Presented::Key {
                key: caller.key,
                signature: caller.signature,
            };
            let bound = self.host.gate.bind_key(handshake, &presented, at);
            let limits = Limits {
                decoded: Some(DECODED),
                threshold: DECODED,
                chunk: NonZeroUsize::new(64).expect("a size"),
            };
            let mut wire = Wire::new(socket, limits, Vec::new());
            assert_eq!(wire.receive().expect("her hello").kind, "hello");
            let no_decoders = Frame {
                kind: "hello".into(),
                payload: vec![0x90],
                ..Frame::default()
            };
            wire.send(&no_decoders).expect("this end's hello");
            let client = client.join().expect("the client connects");
            (client, (wire, bound.expect("a standing key")))
        }

        /// Serves the door with `connection` beside it while `work` runs, then stops the host.
        fn serve<T: Send>(
            &mut self,
            connection: Connection,
            work: impl FnOnce(Doors) -> T + Send,
        ) -> T {
            let owner = self.dir.path().join("keys/door");
            let seats = self.dir.path().join("seats");
            let (end, ended) = mpsc::channel();
            let doors = Doors {
                owner: owner.clone(),
                seats: seats.clone(),
                ended,
            };
            thread::scope(|scope| {
                let work = scope.spawn(move || {
                    let _stop = Stop(doors.owner.clone());
                    doors.stand();
                    work(doors)
                });
                let served = self.host.serve_with_sockets(&owner, Some(&seats), |route| {
                    let (wire, key) = connection;
                    thread::spawn(move || end.send(route.serve(wire, key)));
                    Ok(())
                });
                let work = work.join();
                served.expect("the door serves");
                work.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
        }
    }

    impl Doors {
        /// Waits until both sides of the door take a connection.
        fn stand(&self) {
            let from = Instant::now();
            for side in [&self.owner, &self.seats] {
                while UnixStream::connect(side).is_err() {
                    assert!(from.elapsed() < PATIENCE, "no door at {}", side.display());
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }

        fn ann(&self, verb: Name, args: impl Serialize) -> Value {
            let door = |method: &str, params: Value| {
                ask(&self.owner, method, &params).expect("the door answers")
            };
            ann_does(door, verb, args)
        }

        /// `method` for the call `request` names, told as a line of the seats' side by the same person, with her key's
        /// proof for that call.
        fn line(&self, client: &Client, method: &str, request: &Value) -> Value {
            let name = request["call"].as_str().expect("a named call");
            let proof = proofs_as(&self.seats, &client.key, &[name.to_string()]);
            let mut params = request.clone();
            params["as"] = proof.expect("her proof").remove(0);
            ask(&self.seats, method, &params).expect("the door answers")
        }
    }

    impl Client {
        /// What one call was answered: its line, and the output bytes the client took out of it. `None`: no answer
        /// came, for the connection is gone.
        fn send(&mut self, request: &[u8]) -> Option<(String, Option<Vec<u8>>)> {
            self.calls += 1;
            let answer = self
                .wire
                .raw_call(&self.key, self.calls, "one call", request);
            match answer.expect("a whole answer or none") {
                RawAnswer::Reached { line, output } => {
                    Some((String::from_utf8(line).expect("text"), output))
                }
                RawAnswer::NotReached { .. } => None,
            }
        }

        fn call(&mut self, request: &Value) -> Value {
            let (line, _) = self.send(request.to_string().as_bytes()).expect("answered");
            serde_json::from_str(&line).expect("an answer")
        }
    }

    fn receipt(of: &Value) -> Receipt {
        serde_json::from_value(of["receipt"].clone()).expect("a receipt of the Gate's")
    }

    /// Mia, let in by Ann, makes two typed reads with the real client on a WebSocket her own key was proved on. The
    /// Gate's receipt of each names her, and she gets the body's own bytes, raw and as the JSON of their form: her
    /// person, which only a call made as her gives, and a Setting asked for by a typed argument, as a line gives it.
    #[test]
    fn ws_server_typed_rpc_through_same_gate_public() {
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        bench.give(&mia, &[powers::READ]);
        let (mut client, connection) = bench.admit(&mia);
        let who = json!({"verb": READ_OWN.as_str(), "call": "who is mia"});
        let key = RECOVERY_WAIT_MS;
        let wait = json!({"verb": READ_SETTING.as_str(), "args": key.as_str(), "call": "her wait"});
        let (own, setting, on_a_line) = bench.serve(connection, |doors| {
            let own = client.send(who.to_string().as_bytes()).expect("answered");
            let setting = client.send(wait.to_string().as_bytes()).expect("answered");
            (own, setting, doors.line(&client, "call", &wait))
        });

        let (line, output) = own;
        assert!(line.ends_with("}\n"), "one line, whole: {line}");
        let answer: Value = serde_json::from_str(&line).expect("an answer");
        assert_eq!(answer["jsonrpc"], "2.0");
        assert_eq!(answer["id"], 1);
        let result = &answer["result"];
        assert_eq!(result["answer"], "done", "{answer}");
        let hers = receipt(result);
        assert_eq!(hers.actor, Holder::person(mia.person));
        assert_eq!(hers.for_whom, Holder::person(mia.person));
        assert_eq!(hers.verb, READ_OWN);
        assert_eq!(hers.call, CallId::of(&[b"who is mia"]));
        let original = postcard::to_allocvec(&mia.person).expect("a person's id");
        assert_eq!(result["output"], json!(mia.person));
        assert_eq!(result["output_raw"], hex::encode(&original));
        assert_eq!(output, Some(original));

        let (line, output) = setting;
        let answer: Value = serde_json::from_str(&line).expect("an answer");
        let result = &answer["result"];
        assert_eq!(receipt(result).actor, Holder::person(mia.person));
        assert_eq!(receipt(result).verb, READ_SETTING);
        let output = output.expect("the output bytes");
        let read: ValueInForce = postcard::from_bytes(&output).expect("a Setting in force");
        assert_eq!(read.key, RECOVERY_WAIT_MS);
        assert_eq!(result["output"], json!(read));
        assert_eq!(result["output_raw"], hex::encode(&output));
        assert_eq!(result["output"], on_a_line["result"]["output"]);
        assert_eq!(result["output_raw"], on_a_line["result"]["output_raw"]);
    }

    /// Done, held and refused, on the WebSocket as on a line. Each act is told on the WebSocket and then under the same
    /// name on the seats' side. The Gate takes that for the same request of the same caller, so its verb, its framed
    /// arguments and its place are the same bytes, and gives the first answer again: the two results are equal whole.
    #[test]
    fn done_held_and_refused_are_answered_as_on_a_line() {
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        let bob = bench.let_in("Bob");
        bench.give(&mia, &[powers::READ, powers::WORK, powers::GIVE]);
        bench.never_ask();
        let (mut client, connection) = bench.admit(&mia);
        let home: Value = serde_json::from_str(&new_world_place()).expect("a place");
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: "the heirloom tomatoes ripen in august".into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: b"mia's first note".to_vec(),
            occurred: None,
        };
        let note = json!({
            "verb": PUT_RECORD.as_str(),
            "args": record,
            "place": home,
            "call": "mia's note",
        });
        let (holder, reads) = (Holder::person(bob.person), [powers::READ].into());
        let give = Give::new(holder, None, reads, Reach::Vault, GrantKind::Ordinary);
        let widen = json!({"verb": GIVE.as_str(), "args": give, "call": "mia lets bob read"});
        let guest = InviteArgs {
            kind: PersonKind::Human,
            label: "Eve".into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invite = json!({"verb": INVITE.as_str(), "args": guest, "call": "mia invites eve"});

        bench.serve(connection, |doors| {
            for (act, end) in [(&note, "done"), (&widen, "held")] {
                let answer = client.call(act);
                let result = &answer["result"];
                assert_eq!(result["answer"], end, "{answer}");
                assert_eq!(receipt(result).actor, Holder::person(mia.person));
                assert_eq!(result, &doors.line(&client, "call", act)["result"]);
            }

            let answer = client.call(&invite);
            let line = doors.line(&client, "call", &invite);
            let (error, on_a_line) = (&answer["error"], &line["error"]);
            assert_eq!(error["code"], 1, "{answer}");
            assert_eq!(error["data"]["word"], "grant.missing_power");
            assert_eq!(error["code"], on_a_line["code"]);
            assert_eq!(error["message"], on_a_line["message"]);
            let fields = |of: &Value| of.as_object().map(|of| of.keys().cloned().collect());
            let fields: [Option<Vec<String>>; 2] = [&error["data"], &on_a_line["data"]].map(fields);
            assert_eq!(fields[0], fields[1]);
            assert_eq!(error["data"]["why"], on_a_line["data"]["why"]);
        });
    }

    /// Ann takes Mia's key off while Mia is connected. Her next call is refused with People's word and this end closes
    /// the connection by itself. A refusal while she still stands had left it open.
    #[test]
    fn a_caller_whose_key_is_taken_off_is_refused_and_disconnected() {
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        bench.give(&mia, &[powers::READ]);
        let (mut client, connection) = bench.admit(&mia);
        let who = json!({"verb": READ_OWN.as_str()});
        let nobody = json!({"verb": REMOVE_KEY.as_str(), "args": RemoveKeyArgs {
            person: mia.person,
            key: client.key.public(),
        }});
        bench.serve(connection, |doors| {
            assert_eq!(client.call(&who)["result"]["answer"], "done");
            let refused = client.call(&nobody);
            assert_eq!(refused["error"]["data"]["word"], "grant.missing_power");
            assert_eq!(client.call(&who)["result"]["answer"], "done");

            doors.ann(REMOVE_KEY, &nobody["args"]);
            let refused = client.call(&who);
            let data = &refused["error"]["data"];
            assert_eq!(data["word"], "people.key_not_bound", "{refused}");
            assert_eq!(data["receipt"], Value::Null);
            let ended = doors.ended.recv_timeout(PATIENCE);
            ended.expect("the connection ends").expect("and is closed");
            assert!(client.send(who.to_string().as_bytes()).is_none());
        });
    }

    /// An act Mia's own key must sign: the Gate asks for it under the call's name, and takes from the WebSocket what her
    /// device signed for that name, as it was signed, and for no other call.
    #[test]
    fn an_act_the_callers_device_signed_lands_under_its_calls_name() {
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        let this_key = core_grant::judge::setting_key_power(&RECOVERY_WAIT_MS);
        bench.give(&mia, &[SET, this_key.expect("a power")]);
        bench.never_ask();
        let (mut client, connection) = bench.admit(&mia);
        let value = SlotValue {
            key: RECOVERY_WAIT_MS,
            place: SettingPlace::Vault,
            value: SettingValue::Int(86_400_000),
        };
        let set = json!({"verb": SET.as_str(), "args": value, "call": "mia's own set"});
        bench.serve(connection, |doors| {
            let sign_first = json!("gate.sign_this_first");
            let asked = client.call(&set);
            assert_eq!(asked["error"]["data"]["word"], sign_first, "{asked}");

            let frames = doors.line(&client, "acts_to_sign", &json!({"call": set["call"]}));
            let frame = frames["result"]["acts_raw"][0].as_str().expect("a frame");
            let frame = hex::decode_vec(frame).expect("hex");
            let frame: ActBody = postcard::from_bytes(&frame).expect("an act's body");
            let device = Keystore::read(&mia.folder).expect("her key's folder");
            let own = KeyHandle(client.key.public().id());
            let signed = SignedAct::sign(frame, &device, &own).expect("her signature");
            let raw = hex::encode(&postcard::to_allocvec(&signed).expect("a signed act"));

            let mut elsewhere = set.clone();
            elsewhere["call"] = json!("another set of hers");
            elsewhere["acts_raw"] = json!([raw]);
            let asked = client.call(&elsewhere);
            assert_eq!(asked["error"]["data"]["word"], sign_first, "{asked}");

            let mut landed = set.clone();
            landed["acts_raw"] = json!([raw]);
            let landed = client.call(&landed);
            assert_eq!(landed["result"]["answer"], "done", "{landed}");
            let receipt = receipt(&landed["result"]);
            assert_eq!(receipt.acts, [signed.id()]);
            assert_eq!(receipt.actor, Holder::person(mia.person));
            assert_eq!(receipt.call, CallId::of(&[b"mia's own set"]));
        });
    }

    /// A request that is no typed call of a verb this host projects is told what is wrong with it, by the field that
    /// is wrong and never by a value it held. It is not put into the door's queue, and the connection stays.
    #[test]
    fn what_is_no_typed_call_is_told_so_and_never_reaches_the_loop() {
        const KEPT: &str = "sentinel-9f3c-kept-secret";
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        let (mut client, (wire, key)) = bench.admit(&mia);
        let (queue, asked) = mpsc::channel();
        let route = Route::new(queue, Arc::default(), bench.host.forms.clone());
        let serving = thread::spawn(move || route.serve(wire, key));
        let mut told = |request: Vec<u8>| {
            let (line, _) = client.send(&request).expect("answered");
            assert!(!line.contains(KEPT), "{line}");
            let answer: Value = serde_json::from_str(&line).expect("an answer");
            assert_eq!(answer["error"]["code"], -32602, "{line}");
            answer["error"].clone()
        };
        let own = READ_OWN;
        let own = own.as_str();

        let whole: [(Vec<u8>, &str); 9] = [
            (vec![b'"', 0xff, b'"'], "no JSON text"),
            (
                json!([own, null, null, null, []]).to_string().into(),
                "no JSON object",
            ),
            (
                format!(r#"{{"verb":"{own}","args":{KEPT}}}"#).into(),
                "does not read",
            ),
            (
                format!(r#"{{"verb":"{own}","verb":"{KEPT}"}}"#).into(),
                "duplicate field `verb`",
            ),
            (
                json!({"args": KEPT}).to_string().into(),
                "missing field `verb`",
            ),
            (
                json!({"verb": format!("{KEPT} ?")}).to_string().into(),
                "verb is no name",
            ),
            (
                json!({"verb": own, "place": KEPT}).to_string().into(),
                "the place does not read",
            ),
            (
                json!({"verb": own, "acts_raw": [KEPT]}).to_string().into(),
                "is not hex",
            ),
            (
                json!({"verb": own, "acts_raw": ["00"]}).to_string().into(),
                "signed act does not read",
            ),
        ];
        for (request, why) in whole {
            let error = told(request);
            let message = error["message"].as_str().expect("a message");
            assert!(message.contains(why), "{why}: {message}");
        }

        // No other caller, no method, and no bytes in the place of the typed arguments.
        for field in ["as", "method", "args_raw", "stdin"] {
            let mut request = json!({"verb": own});
            request[field] = json!(KEPT);
            let error = told(request.to_string().into());
            let message = error["message"].as_str().expect("a message");
            assert!(
                message.contains(&format!("unknown field `{field}`")),
                "{message}"
            );
        }

        // Arguments that are not the form: the verb, the form, the field that is wrong and what the form wants.
        let lasts = format!("{KEPT} too");
        let mut guest = json!({
            "kind": "Human", "label": KEPT, "lasts": lasts, "by_link": false, "asks_account": false,
        });
        let error = told(
            json!({"verb": INVITE.as_str(), "args": guest})
                .to_string()
                .into(),
        );
        let data = &error["data"];
        assert_eq!(data["word"], DOOR_FRAME, "{error}");
        assert_eq!(data["verb"], INVITE.as_str());
        assert_eq!(data["form"], "people.invite_args");
        let why = "the field lasts: invalid type: string, expected u64";
        assert_eq!(data["why"], why);
        // What is wanted of a number is shown in the object that holds it: here the arguments themselves.
        assert_eq!(data["at"], "");
        let wanted = &data["wants"]["properties"]["lasts"];
        assert_eq!(wanted["type"], "integer", "{error}");
        guest["lasts"] = json!(1);
        guest["stray"] = json!(KEPT);
        let error = told(
            json!({"verb": INVITE.as_str(), "args": guest})
                .to_string()
                .into(),
        );
        let why = error["data"]["why"].as_str().expect("why");
        assert!(why.contains("unknown field `stray`"), "{why}");

        // A verb whose input is bytes, and one nobody declared.
        for verb in ["pack.install", "no.such.verb"] {
            assert!(
                bench
                    .host
                    .forms
                    .rpc_binding(&Name::parse(verb).unwrap())
                    .is_none()
            );
            let error = told(json!({"verb": verb, "args": KEPT}).to_string().into());
            assert_eq!(error["data"]["word"], DOOR_FRAME, "{error}");
            assert_eq!(error["data"]["verb"], verb);
        }

        client.wire.close().expect("the client closes");
        serving
            .join()
            .expect("served")
            .expect("until she closed it");
        assert!(asked.try_recv().is_err(), "nothing was put into the queue");
    }

    /// A path that carries nothing. The loop looks at its path once a turn, first of all: that is said here, and the turn
    /// goes on at the test's word.
    struct EachTurn(mpsc::Sender<&'static str>, mpsc::Receiver<()>);

    impl Port for EachTurn {
        fn send(&mut self, _: MachineId, _: MachineId, _: Vec<Vec<u8>>) -> Result<(), Refusal> {
            Ok(())
        }
        fn take(&mut self, _: MachineId) -> Vec<(MachineId, Vec<u8>)> {
            let _ = self.0.send("a turn");
            let _ = self.1.recv();
            Vec::new()
        }
    }

    /// What came while a turn ran is answered before the next one begins, also when that turn lasted so long that the
    /// next one yields to no line: who asks waits for the host's own work once. A clock asks in this trust whether its
    /// wake still stands, and the turn it runs lives by the answer.
    #[test]
    fn what_came_in_a_long_turn_is_answered_before_the_next_turn() {
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        bench.give(&mia, &[powers::READ]);
        let (_, (_, key)) = bench.admit(&mia);
        while bench.host.turn(TickBudget::default()).tick.more || bench.host.gate.owes_work() {}
        let ((says, said), (go, word)) = (mpsc::channel(), mpsc::channel());
        bench.host.path = SharedPath::new(EachTurn(says.clone(), word));
        let (door, forms) = (bench.dir.path().join("keys/door"), bench.host.forms.clone());
        let (gives, given) = mpsc::channel::<Route>();

        thread::scope(|scope| {
            let stop = Stop(door.clone());
            let test = scope.spawn(move || {
                // However the test ends: first the turns run freely, and then the host is stopped.
                let _stop = stop;
                let go = go;
                let route = given.recv().expect("the way into the queue");
                let next = || said.recv_timeout(PATIENCE).expect("the loop goes on");
                assert_eq!(next(), "a turn");
                // Of two such turns in a row one yields to lines and one does not.
                for turn in 0..3 {
                    for call in 0..3 {
                        let call = format!("{turn} {call}");
                        let who = json!({"verb": READ_OWN.as_str(), "call": call}).to_string();
                        let call = Call::read(&key, &forms, who.as_bytes()).expect("a call");
                        let says = says.clone();
                        let complete = Box::new(move |_| {
                            let _ = says.send("an answer");
                            Ok(())
                        });
                        route.submit(call, complete).expect("queued");
                    }
                    thread::sleep(crate::door::WHOLE_TICK_AT_LEAST);
                    go.send(()).expect("the turn waits for this word");
                    let told = [next(), next(), next(), next()];
                    assert_eq!(told, ["an answer", "an answer", "an answer", "a turn"]);
                }
            });
            let served = bench.host.serve_with_sockets(&door, None, |route| {
                gives.send(route).map_err(|_| stopped())
            });
            let test = test.join();
            served.expect("the door serves");
            test.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        });
    }

    /// A program that could not take its sockets serves nothing, and leaves no door behind.
    #[test]
    fn a_program_without_its_sockets_opens_no_door() {
        let mut bench = Bench::open();
        let door = bench.dir.path().join("keys/door");
        let no_sockets = |_: Route| Err(io::Error::other("no sockets here"));
        let served = bench.host.serve_with_sockets(&door, None, no_sockets);
        assert_eq!(served.unwrap_err().to_string(), "no sockets here");
        assert!(!door.exists());
    }

    #[test]
    fn a_unix_notification_batch_finishes_without_waiting_for_a_reply_line() {
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        let (mut client, connection) = bench.admit(&mia);
        bench.serve(connection, |doors| {
            let notification = json!({"jsonrpc": "2.0", "method": "beat"});
            let replies = crate::door::ask_batch(&doors.owner, &[notification]).unwrap();
            assert!(replies.is_empty());
            client.wire.close().unwrap();
        });
    }

    /// Send JSON options that the typed batch builders do not expose.
    struct Frames(WebSocket<UnixStream>);

    impl Frames {
        fn send(&mut self, kind: &str, id: u64, body: Value) {
            let frame = ClientFrame {
                kind: kind.into(),
                id,
                seq: 0,
                last: None,
                payload: serde_json::to_vec(&body).unwrap(),
            };
            self.0
                .send(Message::binary(frame.encode().unwrap()))
                .unwrap();
        }

        fn read(&mut self, kind: &str) -> Value {
            let Message::Binary(raw) = self.0.read().unwrap() else {
                panic!("expected {kind}");
            };
            let frame = ClientFrame::decode(&raw).unwrap();
            assert_eq!(frame.kind, kind);
            assert_eq!(frame.last, Some(true));
            serde_json::from_slice(&frame.payload).unwrap()
        }

        /// Reads pushes until `expected` updates came, as `(subscription, answer)` in the order they came. A timer flush
        /// yields when its turn budget is spent, so one commit may reach its subscriptions in several frames: a
        /// `sub.batch` for two or more of them, a `sub.data` for one alone.
        fn read_sub_updates(&mut self, expected: usize) -> Vec<(u64, Value)> {
            let mut got = Vec::with_capacity(expected);
            while got.len() < expected {
                let Message::Binary(raw) = self.0.read().unwrap() else {
                    panic!("expected a subscription update");
                };
                let frame = ClientFrame::decode(&raw).unwrap();
                match frame.kind.as_str() {
                    "sub.batch" => {
                        assert_eq!(frame.last, Some(true));
                        let batch: Value = serde_json::from_slice(&frame.payload).unwrap();
                        let items = batch["items"].as_array().unwrap();
                        assert!(!items.is_empty());
                        for item in items {
                            got.push((item["id"].as_u64().unwrap(), item["data"].clone()));
                        }
                    }
                    "sub.data" => {
                        assert_eq!(frame.last, Some(true));
                        got.push((frame.id, serde_json::from_slice(&frame.payload).unwrap()));
                    }
                    kind => panic!("expected a subscription update, not {kind}"),
                }
            }
            got
        }
    }

    fn serve_frames(work: impl FnOnce(&mut Frames, PersonId, Doors) + Send) {
        let mut bench = Bench::open();
        let (mia, _, bound) = bench.subscriber();
        let (peer, wire) = crate::door::ws_sub::tests::socket_pair();
        bench.serve((wire, bound), move |doors| {
            let mut frames = Frames(peer);
            work(&mut frames, mia, doors);
            frames.0.close(None).unwrap();
        });
    }

    fn connected(route: &Route, key: BoundKey) -> (Frames, thread::JoinHandle<io::Result<()>>) {
        let (peer, wire) = crate::door::ws_sub::tests::socket_pair();
        let route = route.clone();
        (Frames(peer), thread::spawn(move || route.serve(wire, key)))
    }

    fn assert_visible(write: Value, read: Value) {
        use core_gate::core_body::part_a::memory::SeenRow;
        use core_rows::store::RowKey;

        for reply in [&write, &read] {
            proofs_host::shows!(reply, {"result": {"answer": "done"}});
        }
        let key: RowKey = postcard::from_bytes(
            &hex::decode_vec(write["result"]["output_raw"].as_str().unwrap()).unwrap(),
        )
        .unwrap();
        let rows: Vec<SeenRow> = postcard::from_bytes(
            &hex::decode_vec(read["result"]["output_raw"].as_str().unwrap()).unwrap(),
        )
        .unwrap();
        assert!(rows.iter().any(|row| row.key == key), "stale read: {read}");
    }

    #[test]
    fn ws_rpc_offload_runs_concurrently_while_writer_blocked() {
        let machine = Machine::new();
        let (mut host, bound) = bound_machine(&machine);
        let (pool, route, asked) = with_pool(&host);
        let (mut writer, _) = connected(&route, bound.clone());
        let (mut reader, _) = connected(&route, bound);
        writer.send(METHOD, 1, put_record("blocked"));
        // This thread owns the writer. Don't let it execute the queued write until the
        // independent read has actually completed on the other WebSocket.
        let write = asked.recv_timeout(PATIENCE).unwrap();
        assert!(matches!(write.what, What::Rpc(_)));
        reader.send(METHOD, 1, records("beside writer"));
        assert_eq!(reader.read("rpc.response")["result"]["answer"], "done");
        assert!(pool.metrics().dispatched > 0);
        let (pending, _) = mpsc::channel();
        host.take_up(write, false, &pending, None, None, None, Some(&pool));
        assert_eq!(writer.read("rpc.response")["result"]["answer"], "done");
    }

    #[test]
    fn ws_rpc_pipelined_write_then_read_preserves_causality() {
        let machine = Machine::new();
        let (mut host, bound) = bound_machine(&machine);
        let (pool, route, asked) = with_pool(&host);
        let (mut socket, _) = connected(&route, bound);
        let (pending, _) = mpsc::channel();
        let mut lines = DoorQueue {
            asked: &asked,
            pending: &pending,
            deferred: Default::default(),
        };
        socket.send(METHOD, 1, put_record("pipelined"));
        socket.send(METHOD, 2, records("after mine"));
        // A local frame error is a fence: the handler has submitted both earlier frames.
        socket.send(METHOD, 3, json!({}));
        assert_eq!(socket.read("rpc.response")["error"]["code"], -32602);
        let write = asked.try_recv().unwrap();
        let write = pool.try_offload(&mut host, write, &pending).err().unwrap();
        lines.before_inline(&mut host, &pool, &write);
        assert_eq!(pool.metrics().dispatched, 0);
        host.take_up(write, false, &pending, None, None, None, Some(&pool));
        let write = socket.read("rpc.response");
        let read = lines
            .next_after_line(&mut host, &pool, true, Instant::now())
            .unwrap();
        assert!(pool.try_offload(&mut host, read, &pending).is_ok());
        assert_visible(write, socket.read("rpc.response"));
    }

    #[test]
    fn ws_rpc_post_write_cross_connection_linearizability() {
        let machine = Machine::new();
        let (mut host, bound) = bound_machine(&machine);
        let (pool, route, asked) = with_pool(&host);
        let (mut writer, _) = connected(&route, bound.clone());
        let (mut reader, _) = connected(&route, bound);
        writer.send(METHOD, 1, put_record("published"));
        let mut write = asked.recv_timeout(PATIENCE).unwrap();
        let super::Reply::Rpc(complete) = write.reply else {
            panic!("expected a writer reply")
        };
        // Run the second connection inside completion, before take_up can return to any
        // post-call maintenance that might otherwise conceal a late publication.
        write.reply = super::Reply::Rpc(Box::new(move |answer| {
            complete(answer)?;
            let write = writer.read("rpc.response");
            reader.send(METHOD, 1, records("after theirs"));
            assert_visible(write, reader.read("rpc.response"));
            Ok(())
        }));
        let (pending, _) = mpsc::channel();
        host.take_up(write, false, &pending, None, None, None, Some(&pool));
        assert_eq!(pool.metrics().dispatched, 1);
    }

    #[test]
    fn ws_rpc_offloaded_revoked_key_refuses_and_disconnects() {
        use tungstenite::protocol::frame::coding::CloseCode;

        let mut bench = Bench::open();
        let (person, key, bound) = bench.subscriber();
        let (pool, route, _asked) = with_pool(&bench.host);
        let (mut single, one) = connected(&route, bound.clone());
        let (mut batch, many) = connected(&route, bound);
        bench.ann(
            REMOVE_KEY,
            RemoveKeyArgs {
                person,
                key: key.public(),
            },
        );
        pool.sync_view(&bench.host.gate);
        single.send(METHOD, 1, records("removed"));
        batch.send(
            METHOD_BATCH,
            1,
            json!({"calls":[records("removed batch"), records("unreachable")]}),
        );
        let refused = single.read("rpc.response");
        let aborted = batch.read("rpc.batch.response");
        assert_eq!(aborted["result"]["aborted"], true);
        let results = aborted["result"]["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        for reply in [&refused, &results[0]] {
            assert_eq!(reply["error"]["data"]["word"], "people.key_not_bound");
            assert!(reply["error"]["data"]["receipt"].is_null());
        }
        for (mut socket, served) in [(single, one), (batch, many)] {
            let Message::Close(Some(close)) = socket.0.read().unwrap() else {
                panic!("expected a policy close")
            };
            assert_eq!(close.code, CloseCode::Policy);
            served.join().unwrap().unwrap();
        }
        assert_eq!(pool.metrics().dispatched, 2);
    }

    #[test]
    fn ws_rpc_batch_pure_read_offloads_and_fallback_executes_atomically() {
        let machine = Machine::new();
        let (mut host, bound) = bound_machine(&machine);
        let (pool, route, asked) = with_pool(&host);
        let (mut socket, _) = connected(&route, bound);
        let commit = host.gate.seq();
        let batch = |first| json!({"wire":"compact", "calls":[records(first), records("repeat")]});
        socket.send(METHOD_BATCH, 1, batch("first"));
        let first = socket.read("rpc.batch.response");
        assert_eq!(first["commit"], commit);
        assert_eq!(pool.metrics().dispatched, 1);
        assert_eq!(pool.metrics().inline_fallback, 0);

        // Only the second name is repeated. The worker must discard the fresh first
        // result and give the writer both calls, with the original completion.
        socket.send(METHOD_BATCH, 2, batch("fresh"));
        assert!(matches!(
            asked.recv_timeout(PATIENCE).unwrap().what,
            What::PeerWake
        ));
        let fallback = pool.try_recv_fallback().unwrap();
        let What::RpcBatch(batch) = &fallback.one.what else {
            panic!("expected a whole batch")
        };
        assert_eq!(batch.calls.len(), 2);
        let (pending, _) = mpsc::channel();
        host.take_up(fallback.one, false, &pending, None, None, None, Some(&pool));
        let retried = socket.read("rpc.batch.response");
        assert_eq!(retried["commit"], host.gate.seq());
        for (reply, name) in [(&first, "first"), (&retried, "fresh")] {
            proofs_host::shows!(reply, {
                "jsonrpc":"2.0", "id":1, "result":{"subscriptions":[], "aborted":false}
            });
            let results = reply["result"]["results"].as_array().unwrap();
            assert_eq!(results.len(), 2);
            for (item, call) in results.iter().zip([name, "repeat"]) {
                proofs_host::shows!(item, {"jsonrpc":"2.0", "id":1, "result":{"answer":"done"}});
                assert_eq!(
                    receipt(&item["result"]).call,
                    CallId::of(&[call.as_bytes()])
                );
                assert!(item["result"].get("output_raw").is_none());
            }
        }
        assert_eq!(
            first["result"]["results"][1],
            retried["result"]["results"][1]
        );
        assert_eq!(pool.metrics().dispatched, 2);
        assert_eq!(pool.metrics().inline_fallback, 1);
        assert!(pool.try_recv_fallback().is_none());
        socket.send(METHOD, 3, records("next reply"));
        assert_eq!(socket.read("rpc.response")["result"]["answer"], "done");
    }

    #[test]
    fn ws_rpc_and_batch_honor_omit_raw_and_compact_wire() {
        serve_frames(|frames, mia, _| {
            let raw = json!(proofs_host::seats::raw(&mia));
            let check = |reply: &Value, full: bool| {
                let result = &reply["result"];
                proofs_host::shows!(result, {"answer": "done", "output": mia});
                assert_eq!(receipt(result).actor, Holder::person(mia));
                assert_eq!(result.get("output_raw"), full.then_some(&raw));
            };
            let own = READ_OWN;
            let verb = own.as_str();
            for (mut envelope, full) in [
                (json!({}), true),
                (json!({"omit_raw": true}), false),
                (json!({"wire": "compact"}), false),
                (json!({"wire": "unknown"}), true),
            ] {
                let mut request = envelope.clone();
                request["verb"] = json!(verb);
                frames.send("rpc.request", 1, request);
                check(&frames.read("rpc.response"), full);

                envelope["calls"] = json!([
                    {"verb": verb},
                    {"verb": verb, "omit_raw": true},
                    {"verb": verb, "wire": "compact"},
                    {"verb": verb, "wire": "full", "omit_raw": false},
                ]);
                frames.send("rpc.batch", 2, envelope);
                let reply = frames.read("rpc.batch.response");
                let results = &reply["result"]["results"];
                for (i, raw) in [full, false, false, full].into_iter().enumerate() {
                    check(&results[i], raw);
                }
            }
        });
    }

    #[test]
    fn ws_sub_open_batch_and_pushes_honor_omit_raw_and_compact_wire() {
        use core_gate::core_body::part_b::people::READ_INVITATIONS;

        serve_frames(|frames, _, doors| {
            let read = READ_INVITATIONS;
            let verb = read.as_str();
            let check = |data: &Value, full: bool, count: usize| {
                let result = &data["result"];
                proofs_host::shows!(result, {"answer": "done", "receipt": null});
                let waiting = result["output"]["invitations"].as_array().unwrap();
                assert_eq!(waiting.len(), count);
                if full {
                    assert!(result["output_raw"].is_string());
                } else {
                    assert!(result.get("output_raw").is_none());
                }
                data["commit"].as_u64().unwrap()
            };
            let invite = |label: &str| {
                doors.ann(
                    INVITE,
                    InviteArgs {
                        kind: PersonKind::Agent,
                        label: label.into(),
                        lasts: 86_400_000,
                        by_link: false,
                        asks_account: false,
                    },
                );
            };
            let modes = [
                (json!({}), true),
                (json!({"omit_raw": true}), false),
                (json!({"wire": "compact"}), false),
            ];
            let mut live = Vec::new();
            for (mut request, full) in modes.clone() {
                request["verb"] = json!(verb);
                frames.send("sub.open", live.len() as u64 + 1, request);
                let commit = check(&frames.read("sub.data"), full, 0);
                live.push((full, commit));
            }
            invite("Scout");
            for &(full, commit) in &live {
                assert!(check(&frames.read("sub.data"), full, 1) > commit);
            }

            for kind in ["sub.open_batch", "rpc.batch"] {
                for (mut envelope, full) in modes.clone() {
                    let id = live.len() + 1;
                    envelope["subscriptions"] = json!([
                        {"id": id, "verb": verb},
                        {"id": id + 1, "verb": verb, "omit_raw": true},
                        {"id": id + 2, "verb": verb, "wire": "compact"},
                        {"id": id + 3, "verb": verb, "wire": "full", "omit_raw": false},
                    ]);
                    frames.send(kind, id as u64, envelope);
                    let reply;
                    let items = if kind == "rpc.batch" {
                        reply = frames.read("rpc.batch.response");
                        &reply["result"]["subscriptions"]
                    } else {
                        reply = frames.read("sub.batch");
                        &reply["items"]
                    };
                    for (i, raw) in [full, false, false, full].into_iter().enumerate() {
                        assert_eq!(items[i]["id"], id + i);
                        let commit = check(&items[i]["data"], raw, 1);
                        live.push((raw, commit));
                    }
                }
            }

            // All these subscriptions share one evaluation a turn, but not one rendering.
            invite("Guide");
            let got = frames.read_sub_updates(live.len());
            assert_eq!(got.len(), live.len());
            for (i, ((id, data), (full, commit))) in got.into_iter().zip(live).enumerate() {
                assert_eq!(id, (i + 1) as u64);
                assert!(check(&data, full, 2) > commit);
            }
        });
    }

    #[test]
    fn sub_batch_snapshots_keep_their_order_while_a_call_waits() {
        use core_gate::core_body::part_b::people::READ;
        use host_door_client::ws::batch::SubBatchOpen;
        use host_door_client::ws::sub::Event;

        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        bench.give(&mia, &[powers::READ]);
        let (mut client, connection) = bench.admit(&mia);
        bench.serve(connection, |_| {
            let opens = [10, 11].map(|id| SubBatchOpen::new(id, READ.as_str(), Value::Null, None));
            client.wire.open_sub_batch(&client.key, 1, &opens).unwrap();
            client.wire.flush_subs(2).unwrap();
            let read = json!({"verb": READ_OWN.as_str()}).to_string();
            client.wire.call(&client.key, 3, read.as_bytes()).unwrap();
            for expected in [10, 11] {
                let Some(Event::Sub(update)) = client.wire.next_timeout(PATIENCE).unwrap() else {
                    panic!("expected a snapshot for {expected}");
                };
                assert_eq!(update.id, expected);
                assert_eq!(update.json().unwrap()["result"]["answer"], "done");
            }
            client.wire.close_sub_batch(4, &[10, 11]).unwrap();
            client
                .wire
                .open_sub_batch(&client.key, 5, &opens[..1])
                .unwrap();
            let Some(Event::Sub(update)) = client.wire.next_timeout(PATIENCE).unwrap() else {
                panic!("closed IDs can be reused");
            };
            assert_eq!(update.id, 10);
            client.wire.close().unwrap();
        });
    }

    #[test]
    fn rpc_batch_executes_calls_and_opens_subscriptions_in_one_roundtrip() {
        use host_door_client::ws::batch::{RpcBatchCall, RpcBatchRequest, SubBatchOpen};
        use host_door_client::ws::sub::Event;

        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        bench.give(&mia, &[powers::READ]);
        let (mut client, connection) = bench.admit(&mia);

        let mut batch = RpcBatchRequest::default();
        batch
            .push_call(
                RpcBatchCall::new(READ_OWN.as_str(), Value::Null, None).with_call("batch-own"),
            )
            .push_call(
                RpcBatchCall::new(
                    READ_SETTING.as_str(),
                    json!(RECOVERY_WAIT_MS.as_str()),
                    None,
                )
                .with_call("batch-setting"),
            )
            .push_sub(
                SubBatchOpen::new(
                    10,
                    core_gate::core_body::part_b::people::READ.as_str(),
                    Value::Null,
                    None,
                )
                .immediate(),
            )
            .push_sub(
                SubBatchOpen::new(
                    11,
                    READ_SETTING.as_str(),
                    json!(RECOVERY_WAIT_MS.as_str()),
                    None,
                )
                .with_coalesce(16, 50),
            );

        bench.serve(connection, |doors| {
            let resp = client
                .wire
                .call_batch(&client.key, 1, &batch)
                .expect("one-roundtrip rpc.batch");
            assert!(!resp.aborted);
            assert_eq!(resp.results.len(), 2);
            assert_eq!(resp.results[0]["result"]["answer"], "done");
            assert_eq!(resp.results[0]["result"]["output"], json!(mia.person));
            assert_eq!(resp.results[1]["result"]["answer"], "done");
            assert_eq!(resp.subscriptions.len(), 2);
            assert!(resp.subscriptions[0].open);
            assert_eq!(resp.subscriptions[0].id, 10);
            assert_eq!(resp.subscriptions[0].data["result"]["answer"], "done");
            assert!(resp.subscriptions[1].open);
            assert_eq!(resp.subscriptions[1].id, 11);

            // Live push arrives on subscription 10 (immediate mode) when Ann invites a new person.
            let invited = doors.ann(
                INVITE,
                InviteArgs {
                    kind: PersonKind::Agent,
                    label: "BatchScout".into(),
                    lasts: 86_400_000,
                    by_link: false,
                    asks_account: false,
                },
            );
            doors.ann(ACCEPT, json!({"invitation": invited["invitation"]}));
            match client.wire.next_timeout(PATIENCE).expect("sub push") {
                Some(Event::Sub(update)) => {
                    assert_eq!(update.id, 10);
                    let body = update.json().expect("json");
                    assert_eq!(body["result"]["answer"], "done");
                }
                other => panic!("expected Event::Sub(10), got {other:?}"),
            }

            // Close both subs in ONE sub.close_batch frame.
            client
                .wire
                .close_sub_batch(1, &[10, 11])
                .expect("sub.close_batch");
            client.wire.close().expect("close");
        });
    }

    #[test]
    fn rpc_batch_enforces_forms_unquoted_bounds_and_revocation_abort() {
        use host_door_client::ws::batch::{RpcBatchCall, RpcBatchRequest, SubBatchOpen};

        const SENTINEL: &str = "ws-batch-secret-9941";
        let mut bench = Bench::open();
        let mia = bench.let_in("Mia");
        bench.give(&mia, &[powers::READ]);
        let (mut client, connection) = bench.admit(&mia);

        bench.serve(connection, |doors| {
            // 1. Mixed batch with one bad-form item: secret sentinel NEVER quoted, sibling still answered.
            let mut mixed = RpcBatchRequest::default();
            mixed
                .push_call(RpcBatchCall::new(READ_OWN.as_str(), Value::Null, None))
                .push_call(RpcBatchCall::new(
                    INVITE.as_str(),
                    json!({"kind": "Human", "label": SENTINEL, "lasts": SENTINEL, "by_link": false, "asks_account": false}),
                    None,
                ));
            let resp = client
                .wire
                .call_batch(&client.key, 1, &mixed)
                .expect("mixed batch answered");
            let wire_text = serde_json::to_string(&resp).unwrap();
            assert!(!wire_text.contains(SENTINEL), "leaked sentinel: {wire_text}");
            assert!(!resp.aborted);
            assert_eq!(resp.results[0]["result"]["answer"], "done");
            assert_eq!(resp.results[1]["error"]["code"], -32602);
            assert_eq!(resp.results[1]["error"]["data"]["word"], DOOR_FRAME);

            // 2. Revoke Mia's key -> next multi-item rpc.batch + sub aborts immediately on item 0
            //    and closes the WebSocket cleanly without executing remaining items or opening subs!
            doors.ann(
                REMOVE_KEY,
                RemoveKeyArgs {
                    person: mia.person,
                    key: client.key.public(),
                },
            );
            let mut after_revoke = RpcBatchRequest::default();
            after_revoke
                .push_call(RpcBatchCall::new(READ_OWN.as_str(), Value::Null, None))
                .push_call(RpcBatchCall::new(
                    READ_SETTING.as_str(),
                    json!(RECOVERY_WAIT_MS.as_str()),
                    None,
                ))
                .push_sub(SubBatchOpen::new(20, READ_OWN.as_str(), Value::Null, None));
            let resp = client
                .wire
                .call_batch(&client.key, 2, &after_revoke)
                .expect("revocation rpc.batch.response arrives before Policy close");
            assert!(resp.aborted);
            assert_eq!(
                resp.results.len(),
                1,
                "remaining items after revocation must abort immediately"
            );
            assert_eq!(
                resp.results[0]["error"]["data"]["word"],
                "people.key_not_bound"
            );
            assert!(
                resp.subscriptions.is_empty(),
                "subscriptions must not open after revocation abort"
            );
            let ended = doors.ended.recv_timeout(PATIENCE);
            ended.expect("connection ends").expect("closed cleanly");
        });
    }

    #[test]
    fn call_as_bound_follows_embedder_on_secret_change() {
        use core_base::fingerprint::{Id, Purpose};
        use core_gate::core_body::part_a::memory::VECTOR_STATUS;
        use core_gate::core_body::part_b::secret::{
            PUT as SECRET_PUT, PutArgs, PutDone, SecretArgs, TAKE_BACK as SECRET_TAKE_BACK,
        };
        use core_memory::index::{Embedder as _, unnamed_space};
        use core_secret::broker::{Binding, Destination, Placement};
        use core_vault::log::log_place;
        use pack_model_routing::forms::{
            CacheWindows, CallKind, Locality, LoginHandle, Model, OfferRow, PaidBy, Prices,
            Provider,
        };
        use pack_model_routing::{keys as model_keys, verbs as model_verbs};
        use pack_model_wire::Wire as ModelWire;
        use std::collections::BTreeMap;

        let dir = tempfile::tempdir().expect("a folder");
        let (data, keys) = (dir.path().join("data"), dir.path().join("keys"));
        let decl = pack_model_routing::declaration();
        let opening = Opening {
            first_person: "Ann".into(),
            compiled: vec![decl.clone()],
            bodies: vec![Arc::new(pack_model_routing::body())],
            forms: vec![pack_model_routing::forms::<crate::forms::Forms>],
            ..Opening::on_this_machine(data, keys)
        };
        let host = Host::open(opening).expect("a vault of Ann's");
        let mut bench = Bench { dir, host };

        let place = log_place();
        let install_input = core_pack_api::ActInput {
            args: decl.encode(),
            ..core_pack_api::ActInput::default()
        }
        .encode();
        let installed = bench
            .host
            .call_with_this_machines_key(
                CallId::of(&[b"install-model-routing"]),
                core_pack::verbs::INSTALL,
                install_input,
                place,
            )
            .expect("owner key signs");
        assert!(
            matches!(installed, CallAnswer::Done { .. }),
            "pack install failed: {installed:?}"
        );
        bench.host.tick(TickBudget::default());

        let account = Id::of(Purpose::new("test.embed.account"), &[b"acct"]);
        let remote_host = "embed.example.test";
        let put_done: PutDone = serde_json::from_value(bench.ann(
            SECRET_PUT,
            PutArgs {
                bindings: vec![Binding {
                    account,
                    destination: Destination {
                        host: remote_host.into(),
                        subdomains: false,
                    },
                    purpose: ModelWire::Embed.serve(),
                }],
                placement: Placement::BearerHeader,
                paid: false,
                value: b"ws-rpc-embedder-secret-v1".to_vec(),
            },
        ))
        .expect("secret.put done");

        let provider = Provider {
            name: "remote".into(),
            filler: ModelWire::Embed.pack(),
            locality: Locality::OwnServer,
            host: Some(remote_host.into()),
            base_path: "/v1".into(),
            login: Some(LoginHandle {
                login: put_done.secret.0,
                account,
            }),
            codecs: BTreeMap::from([(CallKind::Embed, "openai.embed".into())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: true,
            max_output_tokens: 0,
        };
        let model = Model {
            id: "remote/one".into(),
            kinds: vec![CallKind::Embed],
            takes_images: false,
            takes_audio: false,
            context_tokens: 2_048,
            max_output_tokens: 0,
            prices: Prices::default(),
            descriptions: ["remote embedding model", "", "", ""].map(String::from),
            scores: Vec::new(),
            retires_at: None,
            abilities: Vec::new(),
        };
        let offer = OfferRow {
            name: "remote-one".into(),
            model: model.id.clone(),
            provider: provider.name.clone(),
            wire_model: "remote-one".into(),
            kinds: vec![CallKind::Embed],
            paid: PaidBy::Free,
            outside_agent: false,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };
        bench.ann(model_verbs::PROVIDER_PUT, provider);
        bench.ann(model_verbs::MODEL_PUT, model);
        bench.ann(model_verbs::OFFER_PUT, offer);

        let roles = SettingValue::Map(BTreeMap::from([(
            crate::outside::home_embedder::ROLE.to_string(),
            SettingValue::List(vec![SettingValue::Text("remote-one".into())]),
        )]));
        bench.ann(
            SET,
            SlotValue {
                key: model_keys::ROLES,
                place: SettingPlace::Vault,
                value: roles,
            },
        );

        // One tick binds HomeEmbedder to the remote route backed by the kept login.
        bench.host.tick(TickBudget::default());
        let embedder = bench
            .host
            .home_embedder
            .as_ref()
            .expect("host installed HomeEmbedder")
            .clone();
        assert_ne!(
            embedder.space(),
            unnamed_space(),
            "HomeEmbedder must be bound before secret revocation"
        );
        assert_ne!(
            bench.ann(VECTOR_STATUS, Value::Null),
            Value::Null,
            "gate must report bound embedder before secret revocation"
        );

        let mia = bench.let_in("Mia");
        bench.give(&mia, &[SECRET_TAKE_BACK]);
        bench.never_ask();
        let (_client, (_wire, bound)) = bench.admit(&mia);

        // Revoke the embedder login through `call_as_bound` WITHOUT calling `Host::tick`.
        let payload = json!({
            "verb": SECRET_TAKE_BACK.as_str(),
            "args": SecretArgs { secret: put_done.secret },
            "call": "ws-rpc-revoke-embedder-login",
        })
        .to_string();
        let call = Call::read(&bound, &bench.host.forms, payload.as_bytes())
            .expect("valid secret.take_back call");
        let answer = bench.host.call_as_bound(&call);
        assert!(
            matches!(answer, CallAnswer::Done { .. }),
            "secret.take_back via call_as_bound must commit: {answer:?}"
        );

        // HomeEmbedder must follow immediately inside `call_as_bound` without waiting for `Host::tick`.
        assert_eq!(
            embedder.space(),
            unnamed_space(),
            "HomeEmbedder must stop immediately after secret.take_back via call_as_bound"
        );
        assert_eq!(
            bench.ann(VECTOR_STATUS, Value::Null),
            Value::Null,
            "gate must unbind the index embedder immediately without waiting for Host::tick"
        );
        assert!(
            bench
                .host
                .embedder_diagnostics()
                .iter()
                .any(|line| line.contains("its login is refused")),
            "HomeEmbedder follow must record the revoked-login diagnostic immediately: {:?}",
            bench.host.embedder_diagnostics()
        );
    }
}
