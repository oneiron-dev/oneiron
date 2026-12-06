//! The door: a host that stays up behind a Unix socket, and the client side a program uses to call any verb through
//! it (the host's door, run 1, pieces 1a and 1b).
//!
//! The socket is `<keys folder>/door`; a client finds it by `ONEIRON_DOOR`. On it, one JSON object per line in the
//! shape of JSON-RPC 2.0 (`{"jsonrpc":"2.0","id":..,"method":..,"params":{..}}`), one answer per line. Four methods:
//!
//! - `status`: the vault, this machine, the commit number and the first person.
//! - `challenge` (`call`: the call's name): the challenge a caller's key signs for that call.
//! - `call` (`verb`; `args` as JSON or `args_raw` in hex; `place` as the JSON of a place; `call`: the call's name):
//!   one call through the Gate, proved by the key this machine signs with. A done call gives its output in hex
//!   (`output_raw`) and its receipt; a held one its hold; a refused one is an error whose `data` is the refusal.
//! - `stop`: the host answers, stops serving, and closes the vault.
//!
//! The host decides nothing here: every refusal of a call is the Gate's.

use crate::Host;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId};
use core_rows::scope::Place;
use serde::de;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// The variable a client finds the door by.
pub const DOOR_VAR: &str = "ONEIRON_DOOR";

/// The door of the vault whose keystore is `keys`.
pub fn door_in(keys: &Path) -> PathBuf {
    keys.join("door")
}

/// The longest the host sleeps between two looks at its door when no work is due.
const LONGEST_SLEEP: Duration = Duration::from_millis(50);

/// One line that came in at the door, and where its answer goes.
struct Asked {
    line: String,
    reply: mpsc::Sender<String>,
}

impl Host {
    /// Serves the door at `door` until a `stop` comes in: between two turns of the loop, every line that came in is
    /// answered. A door file that no host answers is taken over; one a living host answers is refused.
    pub fn serve(&mut self, door: &Path) -> io::Result<()> {
        if door.exists() {
            if UnixStream::connect(door).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AddrInUse, format!("a host already serves the door {}", door.display())));
            }
            std::fs::remove_file(door)?;
        }
        let listener = UnixListener::bind(door)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let (send, asked) = mpsc::channel::<Asked>();
        let accepting = {
            let stopped = stopped.clone();
            std::thread::spawn(move || accept(listener, send, stopped))
        };
        let budget = TickBudget::default();
        let mut stop = false;
        while !stop {
            let turn = self.turn(budget);
            let wait = if turn.tick.more || self.gate.owes_work() { Duration::ZERO } else { self.until(turn.tick.next_wake).min(LONGEST_SLEEP) };
            let mut next = match asked.recv_timeout(wait) {
                Ok(one) => Some(one),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            while let Some(one) = next {
                let (answer, stops) = self.answer_line(&one.line);
                let _ = one.reply.send(answer);
                if stops {
                    stop = true;
                    break;
                }
                next = asked.try_recv().ok();
            }
        }
        stopped.store(true, Ordering::SeqCst);
        // The acceptor waits in `accept`: one knock lets it see the stop.
        let _ = UnixStream::connect(door);
        let _ = accepting.join();
        let _ = std::fs::remove_file(door);
        Ok(())
    }

    /// The answer to one line, and whether it stops the host.
    fn answer_line(&mut self, line: &str) -> (String, bool) {
        let request: Request = match serde_json::from_str(line) {
            Ok(request) => request,
            Err(e) => return (error(Value::Null, -32700, &format!("the line is no request: {e}"), None), false),
        };
        let id = request.id.unwrap_or(Value::Null);
        let params: Params = match request.params.as_deref().map(|raw| serde_json::from_str(raw.get())).transpose() {
            Ok(params) => params.unwrap_or_default(),
            Err(e) => return (error(id, -32602, &format!("the params do not read: {e}"), None), false),
        };
        let Some(method) = request.method else {
            return (error(id, -32600, "the request names no method", None), false);
        };
        let answered = match method.as_str() {
            "status" => Ok(self.door_status()),
            "challenge" => Ok(self.door_challenge(&params)),
            "call" => self.door_call(params),
            "stop" => return (result(id, json!({"stopping": true, "commit": self.gate.seq()})), true),
            other => Err((-32601, format!("no method {other} at the door"), None)),
        };
        match answered {
            Ok(value) => (result(id, value), false),
            Err((code, message, data)) => (error(id, code, &message, data), false),
        }
    }

    fn door_status(&self) -> Value {
        let vault = self.gate.open_report().ok().and_then(|r| r.vault).map(|v| v.0.to_hex());
        json!({
            "vault": vault,
            "machine": self.gate.machine().to_hex(),
            "commit": self.gate.seq(),
            "first_person": self.gate.first_person().map(|p| serde_json::to_value(p).unwrap_or(Value::Null)),
        })
    }

    fn door_challenge(&mut self, params: &Params) -> Value {
        let call = call_id(params);
        let challenge = self.challenge(call);
        json!({"call": serde_json::to_value(call).unwrap_or(Value::Null), "challenge": serde_json::to_value(challenge).unwrap_or(Value::Null)})
    }

    fn door_call(&mut self, params: Params) -> Result<Value, (i64, String, Option<Value>)> {
        let bad = |message: String| (-32602, message, None);
        let call = call_id(&params);
        let verb = params.verb.ok_or_else(|| bad("the call names no verb".into()))?;
        let verb = Name::parse(&verb).map_err(|e| bad(format!("the verb {verb} is no name: {e:?}")))?;
        let args = match (params.args_raw, params.args) {
            (Some(text), _) => core_base::hex::decode_vec_any_case(&text).ok_or_else(|| bad(format!("args_raw is not hex: {text}")))?,
            (None, Some(args)) => plain_bytes(args.get()).map_err(bad)?,
            (None, None) => Vec::new(),
        };
        let place = match params.place {
            Some(place) if !place.is_null() => serde_json::from_value::<Place>(place).map_err(|e| bad(format!("the place does not read: {e}")))?,
            _ => core_vault::log::log_place(),
        };
        let input = core_pack_api::ActInput { args, ..core_pack_api::ActInput::default() }.encode();
        let Some(answer) = self.call_with_this_machines_key(call, verb, input, place) else {
            return Err((-32001, "this machine keeps no key it signs with".into(), None));
        };
        match answer {
            CallAnswer::Done { output, receipt } => Ok(json!({
                "answer": "done",
                "output_raw": core_base::hex::encode(&output),
                "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
            })),
            CallAnswer::Held { held, receipt } => Ok(json!({
                "answer": "held",
                "held": serde_json::to_value(held).unwrap_or(Value::Null),
                "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
            })),
            CallAnswer::Refused { refusal, receipt } => Err((
                1,
                refusal.to_string(),
                Some(json!({"word": refusal.word.as_str(), "why": refusal.why, "receipt": receipt.map(|r| serde_json::to_value(r).unwrap_or(Value::Null))})),
            )),
        }
    }
}

/// One request at the door.
#[derive(serde::Deserialize)]
struct Request {
    id: Option<Value>,
    method: Option<String>,
    params: Option<Box<RawValue>>,
}

/// The params of every method; each reads the ones it needs.
#[derive(serde::Deserialize, Default)]
struct Params {
    verb: Option<String>,
    args: Option<Box<RawValue>>,
    args_raw: Option<String>,
    place: Option<Value>,
    call: Option<String>,
}

/// The call's id: from its name when the caller gives one, else fresh.
fn call_id(params: &Params) -> CallId {
    match params.call.as_deref() {
        Some(name) => CallId::of(&[name.as_bytes()]),
        None => CallId::of(&[&fresh_bytes()]),
    }
}

fn fresh_bytes() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).expect("this machine's random numbers");
    bytes
}

/// A new world's place, as the JSON a call's `place` takes.
pub fn new_world_place() -> String {
    let place = Place::whole_world(Id::of(Purpose::new("host.door.world"), &[&fresh_bytes()]));
    serde_json::to_string(&place).expect("a place is plain data")
}

fn result(id: Value, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

fn error(id: Value, code: i64, message: &str, data: Option<Value>) -> String {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
}

/// Takes every connection to the door, each on a thread of its own that hands its lines to the host's loop.
fn accept(listener: UnixListener, send: mpsc::Sender<Asked>, stopped: Arc<AtomicBool>) {
    for stream in listener.incoming() {
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else { continue };
        let send = send.clone();
        std::thread::spawn(move || converse(stream, send));
    }
}

fn converse(stream: UnixStream, send: mpsc::Sender<Asked>) {
    let Ok(mut out) = stream.try_clone() else { return };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let (reply, answer) = mpsc::channel();
        if send.send(Asked { line, reply }).is_err() {
            return;
        }
        let Ok(answer) = answer.recv() else { return };
        if writeln!(out, "{answer}").and_then(|()| out.flush()).is_err() {
            return;
        }
    }
}

/// The client: one request through the door at `door`, and its answer as it came (`result` or `error`).
pub fn ask(door: &Path, method: &str, params: &Value) -> io::Result<Value> {
    ask_raw(door, method, &params.to_string())
}

/// The same, with the params as JSON text: the order of an object's fields is kept as written.
pub fn ask_raw(door: &Path, method: &str, params: &str) -> io::Result<Value> {
    serde_json::from_str::<&RawValue>(params).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("the params are no JSON: {e}")))?;
    let mut stream = UnixStream::connect(door).map_err(|e| io::Error::new(e.kind(), format!("no host answers at the door {}: {e}", door.display())))?;
    writeln!(stream, "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":{},\"params\":{params}}}", json!(method))?;
    stream.flush()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    serde_json::from_str(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("the door's answer is no JSON: {e}")))
}

/// Where a client finds the door: `ONEIRON_DOOR`.
pub fn found_door() -> Option<PathBuf> {
    std::env::var_os(DOOR_VAR).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// A verb's arguments written as JSON, in the plain bytes of the verb's form: an object's fields in the order they
/// are written, a number as a variable-length integer, a text and a list with their lengths, `null` as an absent
/// value, a list of numbers that is not a field as it reads.
// TRIAL[door-1]: the verb's declared form is not walked here; the FormWalker seam (row form-walker) gives each field its declared type, and this stand-in reads the JSON by its shape alone.
pub fn plain_bytes(args_json: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut reader = serde_json::Deserializer::from_str(args_json);
    de::DeserializeSeed::deserialize(Plain(&mut out), &mut reader).map_err(|e| format!("the arguments do not read: {e}"))?;
    reader.end().map_err(|e| format!("the arguments do not read: {e}"))?;
    Ok(out)
}

/// Writes the value it reads, in the order it is written.
struct Plain<'a>(&'a mut Vec<u8>);

impl<'de> de::DeserializeSeed<'de> for Plain<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> de::Visitor<'de> for Plain<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        self.0.push(0);
        Ok(())
    }
    fn visit_bool<E>(self, b: bool) -> Result<(), E> {
        self.0.push(u8::from(b));
        Ok(())
    }
    fn visit_u64<E>(self, n: u64) -> Result<(), E> {
        varint(n, self.0);
        Ok(())
    }
    fn visit_i64<E>(self, i: i64) -> Result<(), E> {
        varint(((i << 1) ^ (i >> 63)) as u64, self.0);
        Ok(())
    }
    fn visit_f64<E>(self, x: f64) -> Result<(), E> {
        self.0.extend_from_slice(&x.to_le_bytes());
        Ok(())
    }
    fn visit_str<E>(self, s: &str) -> Result<(), E> {
        varint(s.len() as u64, self.0);
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut items: A) -> Result<(), A::Error> {
        let mut inner = Vec::new();
        let mut count = 0u64;
        while items.next_element_seed(Plain(&mut inner))?.is_some() {
            count += 1;
        }
        varint(count, self.0);
        self.0.extend_from_slice(&inner);
        Ok(())
    }
    fn visit_map<A: de::MapAccess<'de>>(self, mut fields: A) -> Result<(), A::Error> {
        while fields.next_key::<de::IgnoredAny>()?.is_some() {
            fields.next_value_seed(Plain(&mut *self.0))?;
        }
        Ok(())
    }
}

fn varint(mut n: u64, out: &mut Vec<u8>) {
    while n >= 0x80 {
        out.push((n as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}
