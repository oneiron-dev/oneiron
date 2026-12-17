//! Discover the door and send one JSON-RPC request per connection.

use crate::answers::{call_answers, parse_answer};
use serde::de;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The variable a client finds the door by.
pub const DOOR_VAR: &str = "ONEIRON_DOOR";

/// The door of the vault whose keystore is `keys`.
pub fn door_in(keys: &Path) -> PathBuf {
    keys.join("door")
}

/// The word the Gate answers a call with when the caller's own device must sign an act first.
pub const SIGN_THIS_FIRST: &str = "gate.sign_this_first";

/// The word a client ends a request with when the path to the door went silent under it, or was
/// silent before it (row hole-call-is-told-the-path-is-down): `not sent` when nothing of the
/// request left, `not confirmed: read back before you send again` when it had left. The same call
/// told again under its own name (`call`) is applied once.
pub const PATH_SILENT: &str = "door.path_silent";

/// How long the path to the door may answer no beat before a request through it is told the path
/// is silent. The bound is on the path's silence alone: a slow call on a path that beats is never
/// cut.
pub const SILENT_AFTER: Duration = Duration::from_secs(10);

/// How often the client beats beside a request it waits on, and how often it looks.
const BEAT_EVERY: Duration = Duration::from_secs(2);
const BEAT_LOOK: Duration = Duration::from_millis(250);

/// The door's heartbeat method.
pub const BEAT: &str = "beat";

/// The client: one request through the door at `door`, and its answer as it came (`result` or
/// `error`).
pub fn ask(door: &Path, method: &str, params: &Value) -> io::Result<Value> {
    ask_raw(door, method, &params.to_string())
}

/// The same, with the params as JSON text: the order of an object's fields is kept as written.
pub fn ask_raw(door: &Path, method: &str, params: &str) -> io::Result<Value> {
    ask_line(door, method, params, false)
}

/// The door this process heard last through its path, and when (row
/// hole-hook-start-time-red-on-head): an answer that came whole through the path within
/// [`BEAT_EVERY`] is a beat heard, and the next request needs none before it.
static HEARD: std::sync::Mutex<Option<(PathBuf, Instant)>> = std::sync::Mutex::new(None);

fn heard_now(door: &Path) {
    if let Ok(mut heard) = HEARD.lock() {
        *heard = Some((door.to_path_buf(), Instant::now()));
    }
}

fn heard_lately(door: &Path) -> bool {
    HEARD
        .lock()
        .ok()
        .and_then(|heard| {
            heard
                .as_ref()
                .map(|(at, when)| at == door && when.elapsed() < BEAT_EVERY)
        })
        .unwrap_or(false)
}

/// One request through the door; `fresh`: a challenge for names no call was told under before,
/// which needs no beat before it (nothing it does can be applied twice, and its names are never
/// told again), and whose silent path says its calls were `not sent`.
pub(crate) fn ask_line(door: &Path, method: &str, params: &str, fresh: bool) -> io::Result<Value> {
    serde_json::from_str::<&RawValue>(params).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the params are no JSON: {e}"),
        )
    })?;
    // A request is one line. JSON that reads holds a line break only between its tokens, where a
    // space reads the same.
    let params = params.replace(['\n', '\r'], " ");
    // The path is heard first, on a connection of its own opened and closed before the request's
    // (a door may answer one line a connection, one connection at a time): through a path that
    // answers no beat, nothing is written. A path that answered this process within a beat's
    // interval was heard already (a hook's start is three lines).
    if !fresh && !heard_lately(door) && !beat_answered(door)? {
        return Err(path_silent(door, false));
    }
    let mut stream = UnixStream::connect(door).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("no host answers at the door {}: {e}", door.display()),
        )
    })?;
    let mut answers = BufReader::new(stream.try_clone()?);
    let watch = Watch::beside(door, &stream);
    let written = writeln!(
        stream,
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":{},\"params\":{params}}}",
        json!(method)
    )
    .and_then(|()| stream.flush());
    let mut line = Vec::new();
    let read = written.and_then(|()| answers.read_until(b'\n', &mut line));
    let silent = watch.end();
    // An answer that came whole stands, even when the watch spoke at the same moment.
    if !line.ends_with(b"\n") || read.is_err() {
        if silent {
            return Err(path_silent(door, !fresh));
        }
        read?;
    }
    heard_now(door);
    let line = String::from_utf8(line).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the door's answer is no text: {e}"),
        )
    })?;
    parse_answer(&line)
}

/// The refusal of a request whose path to `door` was silent: `left` when the request had been
/// written.
fn path_silent(door: &Path, left: bool) -> io::Error {
    let secs = SILENT_AFTER.as_secs();
    let said = if left {
        format!(
            "{PATH_SILENT}: not confirmed: read back before you send again: the request left, \
             and the path to the door {} answered no beat for {secs} s before its answer came \
             (a call told again under its own name `call` is applied once)",
            door.display()
        )
    } else {
        format!(
            "{PATH_SILENT}: not sent: the path to the door {} answered no beat for {secs} s, \
             and nothing of the request was written",
            door.display()
        )
    };
    io::Error::new(io::ErrorKind::TimedOut, said)
}

/// One beat on a connection of its own before the request: whether any answer came within
/// [`SILENT_AFTER`] (a door older than the beat answers it too, with its error for a method it
/// does not know).
fn beat_answered(door: &Path) -> io::Result<bool> {
    let mut stream = UnixStream::connect(door).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("no host answers at the door {}: {e}", door.display()),
        )
    })?;
    let mut answers = BufReader::new(stream.try_clone()?);
    stream.set_read_timeout(Some(SILENT_AFTER))?;
    stream.set_write_timeout(Some(SILENT_AFTER))?;
    let mut line = Vec::new();
    let heard = match writeln!(
        stream,
        "{}",
        json!({"jsonrpc": "2.0", "id": 0, "method": BEAT})
    )
    .and_then(|()| stream.flush())
    {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
        Ok(()) => loop {
            match answers.read_until(b'\n', &mut line) {
                Ok(0) => {
                    break Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the door closed without an answer",
                    ));
                }
                Ok(_) if line.ends_with(b"\n") => {
                    heard_now(door);
                    break Ok(true);
                }
                Ok(_) => continue,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    break Ok(false);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(e),
            }
        },
    };
    heard
}

/// The heartbeat beside one request: a second connection to the same door, opened when the request
/// was not answered in [`BEAT_EVERY`], beats every [`BEAT_EVERY`]; when no beat was answered for
/// [`SILENT_AFTER`], the request's connection is shut so that its read ends, and the watch says
/// so.
struct Watch {
    done: Arc<AtomicBool>,
    silent: Arc<AtomicBool>,
}

impl Watch {
    fn beside(door: &Path, call: &UnixStream) -> Watch {
        let (done, silent) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        if let Ok(call) = call.try_clone() {
            let (door, done, silent) = (door.to_path_buf(), done.clone(), silent.clone());
            std::thread::spawn(move || watch(&door, &call, &done, &silent));
        }
        Watch { done, silent }
    }
    /// The request is answered or failed: the watch stops; whether it found the path silent.
    fn end(self) -> bool {
        self.done.store(true, Ordering::SeqCst);
        self.silent.load(Ordering::SeqCst)
    }
}

fn watch(door: &Path, call: &UnixStream, done: &AtomicBool, silent: &AtomicBool) {
    let mut heard = Instant::now();
    let mut beat: Option<(UnixStream, BufReader<UnixStream>)> = None;
    let (mut waiting, mut next) = (false, Instant::now() + BEAT_EVERY);
    let mut line = Vec::new();
    while !done.load(Ordering::SeqCst) {
        if heard.elapsed() >= SILENT_AFTER {
            silent.store(true, Ordering::SeqCst);
            let _ = call.shutdown(std::net::Shutdown::Both);
            return;
        }
        let Some((stream, answers)) = beat.as_mut() else {
            let now = Instant::now();
            if now < next {
                std::thread::sleep((next - now).min(BEAT_LOOK));
                continue;
            }
            let opened = UnixStream::connect(door).and_then(|stream| {
                stream.set_read_timeout(Some(BEAT_LOOK))?;
                stream.set_write_timeout(Some(BEAT_LOOK))?;
                let answers = BufReader::new(stream.try_clone()?);
                Ok((stream, answers))
            });
            match opened {
                Ok(pair) => (beat, waiting) = (Some(pair), false),
                Err(_) => std::thread::sleep(BEAT_LOOK),
            }
            line.clear();
            continue;
        };
        if !waiting {
            let now = Instant::now();
            if now < next {
                std::thread::sleep((next - now).min(BEAT_LOOK));
                continue;
            }
            if writeln!(
                stream,
                "{}",
                json!({"jsonrpc": "2.0", "id": 0, "method": BEAT})
            )
            .and_then(|()| stream.flush())
            .is_err()
            {
                beat = None;
                continue;
            }
            waiting = true;
        }
        match answers.read_until(b'\n', &mut line) {
            Ok(0) => {
                beat = None;
                std::thread::sleep(BEAT_LOOK);
            }
            Ok(_) if line.ends_with(b"\n") => {
                (heard, waiting, next) = (Instant::now(), false, Instant::now() + BEAT_EVERY);
                line.clear();
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => beat = None,
        }
    }
}

/// One request through the door at `door`, waiting at most `wait` to connect, write and read: the
/// path's hand-over to another machine's door, which must not hold the host's loop up for longer.
pub fn ask_waiting(door: &Path, method: &str, params: &Value, wait: Duration) -> io::Result<Value> {
    let mut stream = UnixStream::connect(door)?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(wait))?;
    writeln!(
        stream,
        "{}",
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    )?;
    stream.flush()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    if line.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the door closed without an answer",
        ));
    }
    parse_answer(&line)
}

/// Where a client finds the door: `ONEIRON_DOOR`.
pub fn found_door() -> Option<PathBuf> {
    std::env::var_os(DOOR_VAR)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Random bytes for a new call or place.
pub fn fresh_bytes() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).expect("this machine's random numbers");
    bytes
}

/// A name no call was told under before.
pub fn fresh_name() -> String {
    core_base::hex::encode(&fresh_bytes())
}

/// Several calls in ONE request at the door (`calls`): each item is the params of one call as JSON
/// text. The answer to each as it came (`result` or `error`), in their order.
pub fn ask_calls(door: &Path, calls: &[String]) -> io::Result<Vec<Value>> {
    ask_calls_with(door, calls, None).map(|(answers, _)| answers)
}

/// The same, with the door's `arrived` (its params, `room`, `after`, `place` and `calls`, its
/// proofs) answered in the same request after the calls (row hole-hook-start-time-red-on-head: a
/// hook's start is three lines at the door): its answer as it came (`result` or `error`), `None`
/// from a door that does not answer it there.
pub fn ask_calls_with(
    door: &Path,
    calls: &[String],
    arrived: Option<&Value>,
) -> io::Result<(Vec<Value>, Option<Value>)> {
    let more = arrived
        .map(|a| format!(",\"arrived\":{a}"))
        .unwrap_or_default();
    let asked = ask_raw(
        door,
        "calls",
        &format!("{{\"calls\":[{}]{more}}}", calls.join(",")),
    )?;
    call_answers(&asked, calls.len())
}

/// A verb's arguments written as JSON, in the plain bytes of the verb's form: an object's fields
/// in the order they are written, a number as a variable-length integer, a text and a list with
/// their lengths, `null` as an absent value, a list of numbers that is not a field as it reads.
// TRIAL[door-1]: a verb whose form this host has no line for (a pack that lists no `forms` yet, a
// verb it does not know) is read by its shape alone; `host_node::forms` reads every verb whose
// form is walked.
pub fn plain_bytes(args_json: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut reader = serde_json::Deserializer::from_str(args_json);
    de::DeserializeSeed::deserialize(Plain(&mut out), &mut reader)
        .map_err(|e| format!("the arguments do not read: {e}"))?;
    reader
        .end()
        .map_err(|e| format!("the arguments do not read: {e}"))?;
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
