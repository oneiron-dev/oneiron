//! Discover the door and send one JSON-RPC request per connection.

use crate::answers::{call_answers, host_moments, parse_answer};
use crate::clock::{Clock, Wait, read_line};
use serde::de;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The variable a client finds the door by.
pub const DOOR_VAR: &str = "ONEIRON_DOOR";

/// The door of the vault whose keystore is `keys`.
pub fn door_in(keys: &Path) -> PathBuf {
    keys.join("door")
}

/// The file where the serving host writes the bound address of its WebSocket door.
pub fn ws_door_in(keys: &Path) -> PathBuf {
    keys.join("ws-door")
}

/// Reads the serving host's bound WebSocket door address from `keys`.
pub fn read_ws_door(keys: &Path) -> io::Result<String> {
    let text = std::fs::read_to_string(ws_door_in(keys))?;
    let addr = text.trim();
    if addr.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "empty WebSocket door address file",
        ));
    }
    Ok(addr.to_owned())
}

/// The file where the serving host writes the bound loopback address of its HTTP MCP door.
pub fn mcp_http_door_in(keys: &Path) -> PathBuf {
    keys.join("mcp-http-door")
}

/// Reads the serving host's bound loopback HTTP MCP door address from `keys`.
pub fn read_mcp_http_door(keys: &Path) -> io::Result<String> {
    let text = std::fs::read_to_string(mcp_http_door_in(keys))?;
    let addr = text.trim();
    if addr.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "empty MCP HTTP door address file",
        ));
    }
    Ok(addr.to_owned())
}

/// The host-kept books file for the loopback HTTP MCP door inside `keys`.
pub fn mcp_books_in(keys: &Path) -> PathBuf {
    keys.join("mcp-books.json")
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

/// Maximum JSON-RPC requests accepted on a single Unix door batch line.
pub const MAX_DOOR_BATCH_ITEMS: usize = 64;

/// Maximum raw byte length of a single Unix door batch line (4 MiB).
pub const MAX_DOOR_BATCH_BYTES: usize = 4 << 20;

/// Machine-readable refusal word for oversized batch requests.
pub const DOOR_BATCH_LIMIT: &str = "host.door_batch_limit";

fn batch_limit(why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{DOOR_BATCH_LIMIT}: {why}"),
    )
}

/// Sends a JSON-RPC 2.0 batch array (`[{...}, {...}]`) on ONE Unix door line and returns the
/// ordered array of response envelopes. Returns `InvalidData` if the door replied with a top-level
/// batch error (e.g. empty or oversized batch).
pub fn ask_batch(door: &Path, requests: &[Value]) -> io::Result<Vec<Value>> {
    let raw = serde_json::to_string(requests)?;
    let reply = ask_batch_raw(door, &raw)?;
    match reply {
        Value::Array(items) => Ok(items),
        Value::Object(obj) => {
            let msg = obj
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("the door rejected the JSON-RPC batch");
            Err(io::Error::new(io::ErrorKind::InvalidData, msg.to_owned()))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the door's batch answer is neither a JSON array nor an error object",
        )),
    }
}

/// Sends a raw JSON-RPC 2.0 batch array string (`[{...}, ...]`) on ONE Unix door line and returns
/// the parsed JSON reply value (either a JSON array of item replies or a single error object).
pub fn ask_batch_raw(door: &Path, batch_json: &str) -> io::Result<Value> {
    let raw = serde_json::from_str::<&RawValue>(batch_json).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the batch is no JSON: {e}"),
        )
    })?;
    if !raw.get().trim_start().starts_with('[') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the batch must be a JSON array",
        ));
    }
    let clean = batch_json.replace(['\n', '\r'], " ");
    if !heard_lately(door) && !beat_answered(door)? {
        return Err(path_silent(door, false));
    }
    let (mut stream, _stop) = open_request(door).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("no host answers at the door {}: {e}", door.display()),
        )
    })?;
    let mut answers = BufReader::new(stream.try_clone()?);
    let watch = Watch::beside(door, &stream);
    // This connection carries just one line. End the write side so the door can signal EOF
    // after a notification-only batch, for which JSON-RPC specifies no response line.
    let written = writeln!(stream, "{clean}")
        .and_then(|()| stream.flush())
        .and_then(|()| stream.shutdown(Shutdown::Write));
    let mut line = Vec::new();
    let read = written.and_then(|()| read_line(&mut answers, &mut line, None));
    let silent = watch.end();
    if Deadline::remaining() == Some(Duration::ZERO) {
        return Err(expired());
    }
    if !line.ends_with(b"\n") || read.is_err() {
        if silent {
            return Err(path_silent(door, true));
        }
        read?;
        if line.is_empty() {
            let items: Vec<Value> = serde_json::from_str(batch_json)?;
            if !items.is_empty()
                && items
                    .iter()
                    .all(|item| item.get("id").is_none() && item["method"].is_string())
            {
                return Ok(Value::Array(Vec::new()));
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "no batch reply",
            ));
        }
    }
    heard_now(door);
    let text = String::from_utf8(line).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the door's batch answer is no text: {e}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the door's batch answer is no JSON: {e}"),
        )
    })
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

thread_local! {
    static UNTIL: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    static ANSWER_WAIT: std::cell::Cell<Option<(Instant, Duration)>> =
        const { std::cell::Cell::new(None) };
}

/// Bound all one-shot requests on this thread, including proofs and retries.
/// A nested operation may shorten the deadline but cannot extend its caller's.
pub struct Deadline(Option<Instant>, std::marker::PhantomData<std::rc::Rc<()>>);

impl Deadline {
    pub fn enter(end: Instant) -> Self {
        let prior = UNTIL.get();
        UNTIL.set(Some(prior.map_or(end, |outer| outer.min(end))));
        Self(prior, std::marker::PhantomData)
    }

    /// Now, on the clock that this thread's deadlines are counted on.
    pub fn now() -> Instant {
        Clock::here().now()
    }

    pub fn remaining() -> Option<Duration> {
        UNTIL
            .get()
            .map(|end| end.saturating_duration_since(Self::now()))
    }
}

impl Drop for Deadline {
    fn drop(&mut self) {
        UNTIL.set(self.0);
    }
}

/// Bounds how long a call of this thread is waited for once it has LEFT, and nothing before it:
/// what asks for its proof has no end by it, and the call is told however late it is. The door does
/// what it was told with nobody waiting, so a call given up on may stand: read back before you tell
/// it again.
pub struct AnswerWait(
    Option<(Instant, Duration)>,
    std::marker::PhantomData<std::rc::Rc<()>>,
);

impl AnswerWait {
    /// An answer is waited for until `until`, and `more` past that; for a call that leaves later,
    /// `more` past its leaving.
    pub fn enter(until: Instant, more: Duration) -> Self {
        Self(
            ANSWER_WAIT.replace(Some((until, more))),
            std::marker::PhantomData,
        )
    }
}

impl Drop for AnswerWait {
    fn drop(&mut self) {
        ANSWER_WAIT.set(self.0);
    }
}

fn expired() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "door request deadline exceeded")
}

/// What a request under a deadline holds until it is over: its timer's stop, and its wait.
type Timed = (mpsc::Sender<()>, Option<Wait>);

// A socket timeout alone restarts with each fragment. Instead a timer owns a
// duplicate of the socket until the caller drops its sender. Connect here too:
// a full accept queue must not block the requesting thread past the same end.
fn open_request(door: &Path) -> io::Result<(UnixStream, Option<Timed>)> {
    let Some(end) = UNTIL.get() else {
        return UnixStream::connect(door).map(|stream| (stream, None));
    };
    let clock = Clock::here();
    if clock.now() >= end {
        return Err(expired());
    }
    let wait = clock.wait(end);
    let path = door.to_owned();
    let (send, opened) = mpsc::channel();
    let (stop, done) = mpsc::channel();
    let timer = clock.clone();
    std::thread::Builder::new().spawn(move || {
        let socket = UnixStream::connect(path);
        let copy = socket
            .as_ref()
            .map_err(|e| io::Error::new(e.kind(), e.to_string()))
            .and_then(UnixStream::try_clone);
        if send.send(copy).is_ok()
            && let Ok(socket) = socket
            && let Err(mpsc::RecvTimeoutError::Timeout) = timer.recv(&done, end)
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
    })?;
    let stream = clock.recv(&opened, end).map_err(|_| expired())??;
    if clock.now() >= end {
        return Err(expired());
    }
    Ok((stream, Some((stop, wait))))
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
    let (mut stream, _stop) = open_request(door).map_err(|e| {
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
    let mut wait = None;
    if method == "call"
        && let Some((until, more)) = ANSWER_WAIT.get()
    {
        let clock = Clock::here();
        let left = until.saturating_duration_since(clock.now()) + more;
        wait = clock.bound_reads(&stream, left.max(Duration::from_millis(1)))?;
    }
    let mut line = Vec::new();
    let read = written.and_then(|()| read_line(&mut answers, &mut line, wait.as_ref()));
    let silent = watch.end();
    if Deadline::remaining() == Some(Duration::ZERO) {
        return Err(expired());
    }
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
    let (mut stream, _stop) = open_request(door).map_err(|e| {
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
    if Deadline::remaining() == Some(Duration::ZERO) {
        return Err(expired());
    }
    heard
}

/// Entry tracked by the shared lazy watchdog until `due` (`started + BEAT_EVERY`).
/// A fast request removes its entry without starting a heartbeat thread.
struct WatchEntry {
    id: u64,
    started: Instant,
    due: Instant,
    door: PathBuf,
    call: UnixStream,
    done: Arc<AtomicBool>,
    silent: Arc<AtomicBool>,
}

struct Watchdog {
    next_id: AtomicU64,
    pending: Mutex<Vec<WatchEntry>>,
    wake: Condvar,
}

fn watchdog() -> &'static Arc<Watchdog> {
    static WATCHDOG: OnceLock<Arc<Watchdog>> = OnceLock::new();
    WATCHDOG.get_or_init(|| {
        let dog = Arc::new(Watchdog {
            next_id: AtomicU64::new(1),
            pending: Mutex::new(Vec::new()),
            wake: Condvar::new(),
        });
        let bg = Arc::clone(&dog);
        std::thread::Builder::new()
            .name("door-watchdog".into())
            .spawn(move || watchdog_loop(bg))
            .expect("start the door watchdog");
        dog
    })
}

fn watchdog_loop(dog: Arc<Watchdog>) {
    let mut pending = lock_unpoisoned(&dog.pending);
    loop {
        let now = Instant::now();
        let mut due_now = Vec::new();
        let mut i = 0;
        while i < pending.len() {
            if pending[i].done.load(Ordering::Acquire) {
                pending.swap_remove(i);
            } else if now >= pending[i].due {
                due_now.push(pending.swap_remove(i));
            } else {
                i += 1;
            }
        }
        if !due_now.is_empty() {
            drop(pending);
            for entry in due_now {
                std::thread::spawn(move || {
                    watch_from(
                        &entry.door,
                        &entry.call,
                        &entry.done,
                        &entry.silent,
                        entry.started,
                    );
                });
            }
            pending = lock_unpoisoned(&dog.pending);
            continue;
        }
        let next_due = pending.iter().map(|e| e.due).min();
        match next_due {
            Some(at) => {
                let wait = at.saturating_duration_since(Instant::now());
                if !wait.is_zero() {
                    pending = dog
                        .wake
                        .wait_timeout(pending, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
            None => {
                pending = dog
                    .wake
                    .wait(pending)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }
}

/// The heartbeat beside one request: a second connection to the same door, opened when the request
/// was not answered in [`BEAT_EVERY`], beats every [`BEAT_EVERY`]; when no beat was answered for
/// [`SILENT_AFTER`], the request's connection is shut so that its read ends, and the watch says
/// so. Fast requests (< [`BEAT_EVERY`]) spawn zero OS threads and drop their fd immediately.
struct Watch {
    id: Option<u64>,
    done: Arc<AtomicBool>,
    silent: Arc<AtomicBool>,
}

impl Watch {
    fn beside(door: &Path, call: &UnixStream) -> Watch {
        let (done, silent) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let id = if let Ok(call) = call.try_clone() {
            let dog = watchdog();
            let id = dog.next_id.fetch_add(1, Ordering::Relaxed);
            let mut pending = lock_unpoisoned(&dog.pending);
            // Timestamp under the lock: no new deadline can precede a pending one,
            // so the watchdog only needs a wake on the transition from empty.
            let started = Instant::now();
            let due = started + BEAT_EVERY;
            let was_empty = pending.is_empty();
            pending.push(WatchEntry {
                id,
                started,
                due,
                door: door.to_path_buf(),
                call,
                done: done.clone(),
                silent: silent.clone(),
            });
            if was_empty {
                dog.wake.notify_one();
            }
            Some(id)
        } else {
            None
        };
        Watch { id, done, silent }
    }

    fn stop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        if let Some(id) = self.id.take() {
            let dog = watchdog();
            let mut pending = lock_unpoisoned(&dog.pending);
            if let Some(pos) = pending.iter().position(|e| e.id == id) {
                pending.swap_remove(pos);
            }
        }
    }

    /// The request is answered or failed: the watch stops; whether it found the path silent.
    fn end(mut self) -> bool {
        self.stop();
        self.silent.load(Ordering::SeqCst)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop();
    }
}

fn watch_from(
    door: &Path,
    call: &UnixStream,
    done: &AtomicBool,
    silent: &AtomicBool,
    started: Instant,
) {
    let mut heard = started;
    let mut beat: Option<(UnixStream, BufReader<UnixStream>)> = None;
    let (mut waiting, mut next) = (false, Instant::now());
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
    ask_calls_with_moments(door, calls, arrived).map(|(answers, arrived, _)| (answers, arrived))
}

/// As [`ask_calls_with`], also returning the host moments advertised with the answers.
pub fn ask_calls_with_moments(
    door: &Path,
    calls: &[String],
    arrived: Option<&Value>,
) -> io::Result<(Vec<Value>, Option<Value>, Vec<String>)> {
    let more = arrived
        .map(|a| format!(",\"arrived\":{a}"))
        .unwrap_or_default();
    let asked = ask_raw(
        door,
        "calls",
        &format!("{{\"calls\":[{}]{more}}}", calls.join(",")),
    )?;
    let (answers, arrived) = call_answers(&asked, calls.len())?;
    Ok((answers, arrived, host_moments(&asked)))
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

/// A held client connection to the host's Unix door: callers share one `Connection` through `Arc`
/// and may send overlapping JSON-RPC 2.0 requests on the same stream.
pub struct Connection {
    writer: Mutex<UnixStream>,
    shared: Arc<Shared>,
    reader: Option<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<PendingState>,
}

struct PendingState {
    next_id: Option<u64>,
    pending: HashMap<u64, mpsc::Sender<io::Result<Reply>>>,
    // The Unix door answers one line before reading the next. Batch IDs are contiguous
    // and allocated under the writer lock, so first ID order is batch wire order.
    batches: BTreeMap<u64, u64>,
    failed: Option<StreamError>,
}

/// A reply matched to its request: the envelope, and the line it came in, every byte with its LF.
type Reply = (Value, Vec<u8>);

#[derive(Clone)]
struct StreamError {
    kind: io::ErrorKind,
    message: String,
}

impl StreamError {
    fn from_io(err: &io::Error) -> Self {
        Self {
            kind: err.kind(),
            message: err.to_string(),
        }
    }

    fn to_io(&self) -> io::Error {
        io::Error::new(self.kind, self.message.clone())
    }
}

impl Shared {
    fn new() -> Self {
        Self {
            state: Mutex::new(PendingState {
                next_id: Some(1),
                pending: HashMap::new(),
                batches: BTreeMap::new(),
                failed: None,
            }),
        }
    }

    fn is_failed(&self) -> bool {
        lock_unpoisoned(&self.state).failed.is_some()
    }

    fn stored_error(&self) -> io::Error {
        lock_unpoisoned(&self.state)
            .failed
            .as_ref()
            .map(StreamError::to_io)
            .unwrap_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "door connection closed"))
    }

    fn register(&self) -> io::Result<(u64, mpsc::Receiver<io::Result<Reply>>)> {
        let mut state = lock_unpoisoned(&self.state);
        if let Some(err) = state.failed.as_ref() {
            return Err(err.to_io());
        }
        let Some(id) = state.next_id else {
            return Err(io::Error::other("request id space exhausted"));
        };
        state.next_id = id.checked_add(1);
        let (tx, rx) = mpsc::channel();
        state.pending.insert(id, tx);
        Ok((id, rx))
    }

    fn register_batch(
        &self,
        items: &[(String, String)],
    ) -> io::Result<(Vec<u8>, Vec<mpsc::Receiver<io::Result<Reply>>>)> {
        let mut state = lock_unpoisoned(&self.state);
        if let Some(err) = state.failed.as_ref() {
            return Err(err.to_io());
        }
        let Some(first_id) = state.next_id else {
            return Err(io::Error::other("request id space exhausted"));
        };
        let Some(last_id) = first_id.checked_add(items.len() as u64 - 1) else {
            return Err(io::Error::other("request id space exhausted"));
        };
        // Count the actual JSON line, including IDs and escaped methods but not its LF.
        // Don't consume IDs or install waiters for a line we can't send.
        let mut frame = vec![b'['];
        for (id, (method, params)) in (first_id..=last_id).zip(items) {
            if id != first_id {
                frame.push(b',');
            }
            write!(
                frame,
                r#"{{"jsonrpc":"2.0","id":{id},"method":{method},"params":{params}}}"#
            )?;
        }
        frame.push(b']');
        if frame.len() > MAX_DOOR_BATCH_BYTES {
            return Err(batch_limit("door batch exceeds maximum byte limit"));
        }
        frame.push(b'\n');
        state.next_id = last_id.checked_add(1);
        state.batches.insert(first_id, last_id);
        let mut waiters = Vec::with_capacity(items.len());
        for id in first_id..=last_id {
            let (tx, rx) = mpsc::channel();
            state.pending.insert(id, tx);
            waiters.push(rx);
        }
        Ok((frame, waiters))
    }

    fn reject_batch(&self, error: &Value) -> io::Result<()> {
        let mut state = lock_unpoisoned(&self.state);
        let Some((first, last)) = state.batches.pop_first() else {
            return Err(invalid_reply("unexpected null reply id"));
        };
        let message = error["message"].as_str().unwrap_or_default();
        let why = match error["data"]["word"].as_str() {
            Some(word) => format!("{word}: {message}"),
            None => message.to_owned(),
        };
        for id in first..=last {
            if let Some(tx) = state.pending.remove(&id) {
                let _ = tx.send(Err(invalid_reply(&why)));
            }
        }
        Ok(())
    }

    fn deliver(&self, id: u64, reply: Reply) -> io::Result<()> {
        let sender = {
            let mut state = lock_unpoisoned(&self.state);
            if state.failed.is_some() {
                return Ok(());
            }
            // The entire array arrives on one line, in any item order. Seeing its first
            // request ID retires the batch from null-ID routing before the next line.
            state.batches.remove(&id);
            state.pending.remove(&id)
        };
        let Some(sender) = sender else {
            return Err(invalid_reply(format!(
                "unexpected or duplicate reply id {id}"
            )));
        };
        let _ = sender.send(Ok(reply));
        Ok(())
    }

    fn fail(&self, err: io::Error) {
        let (waiters, snapshot) = {
            let mut state = lock_unpoisoned(&self.state);
            let stored = state
                .failed
                .get_or_insert_with(|| StreamError::from_io(&err));
            let snapshot = stored.clone();
            state.batches.clear();
            let waiters: Vec<_> = state.pending.drain().map(|(_, tx)| tx).collect();
            (waiters, snapshot)
        };
        for tx in waiters {
            let _ = tx.send(Err(snapshot.to_io()));
        }
    }
}

impl Connection {
    /// Connect once to the Unix door socket at `door`.
    pub fn connect(door: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(door).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("no host answers at the door {}: {e}", door.display()),
            )
        })?;
        Self::from_stream(stream)
    }

    fn from_stream(stream: UnixStream) -> io::Result<Self> {
        let read_stream = stream.try_clone()?;
        let shared = Arc::new(Shared::new());
        let reader_shared = Arc::clone(&shared);
        let reader = std::thread::Builder::new()
            .name("door-connection".into())
            .spawn(move || read_replies(read_stream, reader_shared))?;
        Ok(Self {
            writer: Mutex::new(stream),
            shared,
            reader: Some(reader),
        })
    }

    /// Send one JSON-RPC 2.0 request on this held stream and wait for the envelope carrying its
    /// matching id.
    pub fn ask(&self, method: &str, params: &str) -> io::Result<Value> {
        self.exchange(method, params).map(|(answer, _)| answer)
    }

    /// The same request as [`Connection::ask`], answered by the whole line the host wrote for it:
    /// every byte as it came, with its LF.
    pub(crate) fn ask_reply_line(&self, method: &str, params: &str) -> io::Result<Vec<u8>> {
        self.exchange(method, params).map(|(_, line)| line)
    }

    fn exchange(&self, method: &str, params: &str) -> io::Result<Reply> {
        let clean_params = validate_params_object(params)?;
        let method_json = serde_json::to_string(method).map_err(|e| {
            io::Error::new(io::ErrorKind::InvalidInput, format!("invalid method: {e}"))
        })?;
        let rx = self.send_request(&method_json, &clean_params)?;
        match rx.recv() {
            Ok(answer) => answer,
            Err(_) => Err(self.shared.stored_error()),
        }
    }

    /// Send separately proved reads in one `calls` request on this stream. Keep each read's
    /// JSON fields in their original order and return every answer, including refusals, in order.
    pub fn ask_reads(&self, reads: &[String]) -> io::Result<Vec<Value>> {
        let params = format!(r#"{{"calls":[{}]}}"#, reads.join(","));
        let asked = self.ask("calls", &params)?;
        call_answers(&asked, reads.len()).map(|(answers, _)| answers)
    }

    /// Sends a JSON-RPC 2.0 batch array of `(method, params_json)` requests on this held stream in
    /// ONE roundtrip and returns every reply envelope in exact request order. Rejects more
    /// than 64 items or a JSON line over 4 MiB locally, before registering any request.
    pub fn ask_batch(&self, requests: &[(&str, &str)]) -> io::Result<Vec<Value>> {
        if requests.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty JSON-RPC batch",
            ));
        }
        if requests.len() > MAX_DOOR_BATCH_ITEMS {
            return Err(batch_limit("door batch exceeds maximum item count"));
        }
        let mut remaining = MAX_DOOR_BATCH_BYTES;
        let mut prepared = Vec::with_capacity(requests.len());
        for (method, params) in requests {
            if params.len().saturating_add(method.len()) > remaining {
                return Err(batch_limit("door batch exceeds maximum byte limit"));
            }
            let clean_params = validate_params_object(params)?;
            let method_json = serde_json::to_string(method).map_err(|e| {
                io::Error::new(io::ErrorKind::InvalidInput, format!("invalid method: {e}"))
            })?;
            remaining = remaining
                .checked_sub(method_json.len() + clean_params.len())
                .ok_or_else(|| batch_limit("door batch exceeds maximum byte limit"))?;
            prepared.push((method_json, clean_params));
        }
        let waiters = self.send_batch(&prepared)?;
        let mut answers = Vec::with_capacity(waiters.len());
        for rx in waiters {
            let (value, _) = match rx.recv() {
                Ok(answer) => answer?,
                Err(_) => return Err(self.shared.stored_error()),
            };
            answers.push(value);
        }
        Ok(answers)
    }

    fn send_batch(
        &self,
        items: &[(String, String)],
    ) -> io::Result<Vec<mpsc::Receiver<io::Result<Reply>>>> {
        let mut writer = lock_unpoisoned(&self.writer);
        let (frame, waiters) = self.shared.register_batch(items)?;
        if let Err(err) = writer.write_all(&frame).and_then(|()| writer.flush()) {
            self.shared.fail(err);
            let _ = writer.shutdown(Shutdown::Both);
        }
        Ok(waiters)
    }

    fn send_request(
        &self,
        method_json: &str,
        clean_params: &str,
    ) -> io::Result<mpsc::Receiver<io::Result<Reply>>> {
        let mut writer = lock_unpoisoned(&self.writer);
        let (id, rx) = self.shared.register()?;
        let frame = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":{method_json},\
             \"params\":{clean_params}}}\n"
        );
        if let Err(err) = writer
            .write_all(frame.as_bytes())
            .and_then(|()| writer.flush())
        {
            self.shared.fail(err);
            let _ = writer.shutdown(Shutdown::Both);
        }
        Ok(rx)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.shared.fail(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "door connection closed",
        ));
        let _ = lock_unpoisoned(&self.writer).shutdown(Shutdown::Both);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn invalid_reply(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn validate_params_object(params: &str) -> io::Result<String> {
    let raw = serde_json::from_str::<&RawValue>(params).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the params are no JSON: {e}"),
        )
    })?;
    if !raw.get().trim_start().starts_with('{') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the params must be a JSON object",
        ));
    }
    Ok(params.replace(['\n', '\r'], " "))
}

// Deserialize these fields before building a Value: a map alone would silently
// accept a second code or message. Keep the rest of the error (including data).
#[derive(serde::Deserialize)]
struct RpcError {
    code: i64,
    message: String,
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
}

struct ParsedReply {
    id: Option<u64>,
    value: Value,
}

impl<'de> de::Deserialize<'de> for ParsedReply {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ReplyVisitor;
        impl<'de> de::Visitor<'de> for ReplyVisitor {
            type Value = ParsedReply;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON-RPC 2.0 reply object")
            }
            fn visit_map<A: de::MapAccess<'de>>(
                self,
                mut access: A,
            ) -> Result<Self::Value, A::Error> {
                let mut map = serde_json::Map::new();
                let mut jsonrpc: Option<String> = None;
                let mut id = None;
                let mut has_result = false;
                let mut has_error = false;
                while let Some(key) = access.next_key::<String>()? {
                    match key.as_str() {
                        "jsonrpc" => {
                            if jsonrpc.is_some() {
                                return Err(de::Error::duplicate_field("jsonrpc"));
                            }
                            let v = access.next_value::<String>()?;
                            jsonrpc = Some(v.clone());
                            map.insert(key, Value::String(v));
                        }
                        "id" => {
                            if id.is_some() {
                                return Err(de::Error::duplicate_field("id"));
                            }
                            let v = access.next_value::<Option<u64>>()?;
                            id = Some(v);
                            map.insert(key, Value::from(v));
                        }
                        "result" => {
                            if has_result {
                                return Err(de::Error::duplicate_field("result"));
                            }
                            has_result = true;
                            map.insert(key, access.next_value::<Value>()?);
                        }
                        "error" => {
                            if has_error {
                                return Err(de::Error::duplicate_field("error"));
                            }
                            has_error = true;
                            let error = access.next_value::<RpcError>()?;
                            let mut fields = error.fields;
                            fields.insert("code".into(), error.code.into());
                            fields.insert("message".into(), error.message.into());
                            map.insert(key, Value::Object(fields));
                        }
                        _ => {
                            map.insert(key, access.next_value::<Value>()?);
                        }
                    }
                }
                let jsonrpc = jsonrpc.ok_or_else(|| de::Error::missing_field("jsonrpc"))?;
                if jsonrpc != "2.0" {
                    return Err(de::Error::custom("the door's answer is not JSON-RPC 2.0"));
                }
                let id = id.ok_or_else(|| de::Error::missing_field("id"))?;
                if has_result == has_error {
                    return Err(de::Error::custom(
                        "the door's answer must hold exactly one of result or error",
                    ));
                }
                if id.is_none() && !has_error {
                    return Err(de::Error::custom("null reply id without an error"));
                }
                Ok(ParsedReply {
                    id,
                    value: Value::Object(map),
                })
            }
        }
        deserializer.deserialize_map(ReplyVisitor)
    }
}

fn parse_reply(line: &[u8]) -> io::Result<(Option<u64>, Value)> {
    let text = std::str::from_utf8(line)
        .map_err(|e| invalid_reply(format!("the door's answer is no text: {e}")))?;
    if !text.trim_start().starts_with('{') {
        return Err(invalid_reply("the door's answer is no JSON object"));
    }
    let reply: ParsedReply = serde_json::from_str(text)
        .map_err(|e| invalid_reply(format!("the door's answer is no JSON-RPC reply: {e}")))?;
    Ok((reply.id, reply.value))
}

fn next_replies(
    answers: &mut BufReader<UnixStream>,
    line: &mut Vec<u8>,
    shared: &Shared,
) -> io::Result<()> {
    line.clear();
    let read = answers.read_until(b'\n', line)?;
    if read == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the door closed the connection",
        ));
    }
    if !line.ends_with(b"\n") {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the door closed mid-line",
        ));
    }
    if line.trim_ascii_start().starts_with(b"[") {
        // Batch waiters consume the parsed envelopes only. Validate each once with the same
        // visitor as single replies, without serializing them back into individual lines.
        let items: Vec<ParsedReply> = serde_json::from_slice(line)
            .map_err(|e| invalid_reply(format!("invalid JSON-RPC batch answer: {e}")))?;
        if items.is_empty() {
            return Err(invalid_reply("the door's batch answer is empty"));
        }
        for item in items {
            let id = item.id.ok_or_else(|| invalid_reply("null batch item id"))?;
            shared.deliver(id, (item.value, Vec::new()))?;
        }
        Ok(())
    } else {
        let (id, value) = parse_reply(line)?;
        match id {
            Some(id) => shared.deliver(id, (value, std::mem::take(line))),
            None => shared.reject_batch(&value["error"]),
        }
    }
}

fn read_replies(stream: UnixStream, shared: Arc<Shared>) {
    let mut answers = BufReader::new(stream);
    let mut line = Vec::new();
    while !shared.is_failed() {
        if let Err(err) = next_replies(&mut answers, &mut line, &shared) {
            shared.fail(err);
            break;
        }
    }
    let _ = answers.get_ref().shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn a_completed_request_releases_the_watched_socket_before_the_first_beat() {
        let (call, mut peer) = UnixStream::pair().unwrap();
        let watch = Watch::beside(Path::new("unused"), &call);
        drop(call);
        peer.set_nonblocking(true).unwrap();
        assert!(!watch.end());
        assert_eq!(std::io::Read::read(&mut peer, &mut [0]).unwrap(), 0);
    }

    #[test]
    fn a_reply_with_ambiguous_rpc_error_fields_is_rejected() {
        for fields in [
            r#""code":1,"message":"error","code":2"#,
            r#""code":1,"message":"error","message":"other""#,
        ] {
            let reply = format!(r#"{{"jsonrpc":"2.0","id":1,"error":{{{fields}}}}}"#);
            let err = parse_reply(reply.as_bytes()).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn request_ids_never_wrap_into_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let door = door_in(dir.path());
        let listener = UnixListener::bind(&door).unwrap();
        let conn = Connection::connect(&door).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        lock_unpoisoned(&conn.shared.state).next_id = Some(u64::MAX);
        let server = std::thread::spawn(move || {
            let mut req = String::new();
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            reader.read_line(&mut req).unwrap();
            let parsed: Value = serde_json::from_str(&req).unwrap();
            assert_eq!(parsed["id"].as_u64(), Some(u64::MAX));
            writeln!(
                peer,
                "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"ok\":true}}}}",
                u64::MAX
            )
            .unwrap();
            peer.flush().unwrap();
            // After exhaustion, no further frame may be sent before the client drops.
            req.clear();
            assert_eq!(reader.read_line(&mut req).unwrap(), 0);
        });

        let answer = conn.ask("status", "{}").unwrap();
        assert_eq!(answer["id"].as_u64(), Some(u64::MAX));
        assert_eq!(answer["result"]["ok"], true);
        let err = conn.ask("status", "{}").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        drop(conn);
        server.join().unwrap();
    }

    // A reply holding both a result and an error must never pass as a completed call.
    #[test]
    fn a_reply_with_both_result_and_error_is_no_completed_call() {
        let dir = tempfile::tempdir().unwrap();
        let door = door_in(dir.path());
        let listener = UnixListener::bind(&door).unwrap();
        let conn = Connection::connect(&door).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let server = std::thread::spawn(move || {
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            let mut req = String::new();
            reader.read_line(&mut req).unwrap();
            let parsed: Value = serde_json::from_str(&req).unwrap();
            let id = parsed["id"].as_u64().unwrap();
            writeln!(
                peer,
                "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"ok\":true}},\"error\":{{\"code\":-32000,\"message\":\"refused\"}}}}"
            )
            .unwrap();
            peer.flush().unwrap();
        });
        let err = conn.ask("status", "{}").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
        assert!(err.to_string().contains("exactly one"), "{err}");
        drop(conn);
        server.join().unwrap();
    }

    // Where no test's clock is entered, the machine's time alone ends each wait for a door that
    // never answers.
    #[test]
    fn a_wait_on_the_machines_clock_ends_by_itself() {
        let dir = tempfile::tempdir().unwrap();
        let door = door_in(dir.path());
        let _never_answers = UnixListener::bind(&door).unwrap();
        let short = Duration::from_millis(50);
        let end = Instant::now() + short;
        let held = Deadline::enter(end);
        match open_request(&door) {
            Ok((stream, _timed)) => {
                // The deadline shuts it. If it never did, this would fail the test, not hang it.
                let patience = Duration::from_secs(120);
                stream.set_read_timeout(Some(patience)).unwrap();
                let read = BufReader::new(stream).read_line(&mut String::new());
                assert_eq!(read.unwrap(), 0);
            }
            // The machine was too slow to connect before the deadline.
            Err(e) => assert_eq!(e.kind(), io::ErrorKind::TimedOut),
        }
        assert!(Instant::now() >= end);
        drop(held);
        let _again = AnswerWait::enter(end, short);
        let unanswered = ask_line(&door, "call", "{}", true).unwrap_err();
        assert_eq!(unanswered.kind(), io::ErrorKind::WouldBlock);
        assert!(Instant::now() >= end + short);
    }

    // A write that left and whose answer never comes must be told not confirmed, never not sent.
    #[test]
    #[ignore = "takes 10 s: a guard of the Five-Loss Guard List in NOTES.md, run by name with --include-ignored"]
    fn a_write_whose_answer_goes_silent_is_told_not_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let door = door_in(dir.path());
        let listener = UnixListener::bind(&door).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let request_left = Arc::new(AtomicBool::new(false));
        let server = {
            let stop = stop.clone();
            let request_left = request_left.clone();
            std::thread::spawn(move || {
                let mut first = true;
                while !stop.load(Ordering::SeqCst) {
                    let mut stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                        Err(_) => break,
                    };
                    let request_left = request_left.clone();
                    let answer_first = std::mem::replace(&mut first, false);
                    std::thread::spawn(move || {
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        let mut line = String::new();
                        if answer_first {
                            // The beat before the request: answered, so the request is written.
                            if reader.read_line(&mut line).is_ok() {
                                let _ = writeln!(
                                    stream,
                                    "{{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{{}}}}"
                                );
                                let _ = stream.flush();
                            }
                        } else if reader.read_line(&mut line).is_ok() && line.contains("\"call\"") {
                            request_left.store(true, Ordering::SeqCst);
                        }
                        // Held open and never answered: silence under the request and its beats.
                        line.clear();
                        while matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
                            line.clear();
                        }
                    });
                }
            })
        };
        let err = ask_raw(&door, "call", "{\"call\":\"x\"}").unwrap_err();
        stop.store(true, Ordering::SeqCst);
        let _ = server.join();
        assert!(request_left.load(Ordering::SeqCst), "the request had left");
        let said = err.to_string();
        assert!(said.contains("not confirmed"), "{said}");
        assert!(said.contains("read back before you send again"), "{said}");
        assert!(!said.contains("not sent"), "{said}");
    }

    #[test]
    fn held_connection_ask_batch_enforces_limit_and_survives_null_id_error() {
        let (stream, peer) = UnixStream::pair().unwrap();
        let conn = Connection::from_stream(stream).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut peer = BufReader::new(peer);
        let read = |peer: &mut BufReader<UnixStream>| -> Value {
            let mut line = String::new();
            peer.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        };
        let status = ("status", "{}");
        // The parameters fit by themselves, but the full JSON-RPC array does not.
        let large = format!(r#"{{"x":"{}"}}"#, "x".repeat((4 << 20) - 16));
        let server = std::thread::spawn(move || {
            // Neither refusal should put anything on the stream.
            let single = read(&mut peer);
            assert_eq!(single["method"], "linked");
            let batch = read(&mut peer);
            assert_eq!(batch.as_array().unwrap().len(), 64);
            let refusal = json!({"jsonrpc":"2.0", "id":null, "error":{
                "code":-32600, "message":"refused", "data":{"word":"host.door_batch_limit"}
            }});
            writeln!(peer.get_mut(), "{refusal}").unwrap();
            let ok = |id: &Value| json!({"jsonrpc":"2.0", "id":id, "result":{"ok":true}});
            writeln!(peer.get_mut(), "{}", ok(&single["id"])).unwrap();
            let next = read(&mut peer);
            writeln!(peer.get_mut(), "[{}]", ok(&next[0]["id"])).unwrap();
        });
        for err in [
            conn.ask_batch(&[status; 65]).unwrap_err(),
            conn.ask_batch(&[("status", &large)]).unwrap_err(),
        ] {
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(err.to_string().contains("host.door_batch_limit"));
        }
        let single = conn.send_request(r#""linked""#, "{}").unwrap();
        let err = conn.ask_batch(&[status; 64]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("host.door_batch_limit"));
        let (reply, _) = single.recv().unwrap().unwrap();
        assert_eq!(reply["result"]["ok"], true);
        assert_eq!(conn.ask_batch(&[status]).unwrap()[0]["result"]["ok"], true);
        server.join().unwrap();
    }

    #[test]
    fn connection_ask_batch_sends_one_array_line_and_routes_ordered_replies() {
        let dir = tempfile::tempdir().unwrap();
        let door = door_in(dir.path());
        let listener = UnixListener::bind(&door).unwrap();
        let conn = Connection::connect(&door).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        let server = std::thread::spawn(move || {
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let batch: Vec<Value> = serde_json::from_str(&line).unwrap();
            assert_eq!(batch.len(), 2);
            let id0 = batch[0]["id"].as_u64().unwrap();
            let id1 = batch[1]["id"].as_u64().unwrap();
            assert_eq!(batch[0]["method"], "status");
            assert_eq!(batch[1]["method"], "linked");
            // Return in reverse order to verify ID-based routing restores request order.
            writeln!(
                peer,
                "[{{\"jsonrpc\":\"2.0\",\"id\":{id1},\"result\":{{\"packs\":[]}}}},\
                  {{\"jsonrpc\":\"2.0\",\"id\":{id0},\"result\":{{\"commit\":7}}}}]"
            )
            .unwrap();
            peer.flush().unwrap();
        });

        let replies = conn
            .ask_batch(&[("status", "{}"), ("linked", "{}")])
            .unwrap();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0]["result"]["commit"], 7);
        assert_eq!(replies[1]["result"]["packs"], json!([]));
        drop(conn);
        server.join().unwrap();
    }
}
