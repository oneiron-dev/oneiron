//! Live loopback HTTP MCP door controller for `oneiron run`
//! (`the-home-serves-its-mcp-door-on-loopback-with-host-kept-books`).
//!
//! - Unset (`""`, default) -> nothing listens.
//! - Non-loopback address -> refused (never calls `TcpListener::bind`).
//! - Valid loopback address without `--seats` -> refused (never calls `TcpListener::bind`).
//! - Valid loopback address -> binds that loopback TCP socket only, publishes `<keys>/mcp-http-door`
//!   and `status["mcp_http_door"]`, reads live `talk.lead.defaults` (`mcp.http_*`) limits and
//!   `<keys>/mcp-books.json` on every request, and dispatches every request through
//!   `host_mcp::http::serve_verified_books_stream` (the landed access rule). Only a stalled or
//!   disconnected Owner's door leaves the last live limits in force, or the shipped caps if cold.
//! - A connection that sends nothing waits for its first byte beside the workers and takes none of
//!   them ([`Stage`]); it is still told `408` when its live `mcp.http_io_ms` is over.
//! - The stop ends every wait on the Owner's door ([`DoorWait`]), also when a supplied listener
//!   still stands there and nobody accepts on it any more.

#[path = "media_cache.rs"]
mod media_cache;

use host_mcp::Replies;
use host_mcp::http::books::BooksAccess;
use host_mcp::http::{DEFAULT_HTTP_IO_TIMEOUT, Limits, serve_verified_books_stream};
use host_node::door::{LoopbackListen, McpHttpController, mcp_books_in, mcp_http_door_in};
use host_node::forms::Forms;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";
const SETTING_UNKNOWN_KEY: &str = "setting.unknown_key";
const HTTP_WORKERS: usize = 16;

/// The most connections that wait for their first byte at once: one more closes the oldest.
const SILENT_ROOM: usize = 256;

/// A silent connection is looked at again after half its age, within these two.
const LOOK_SOONEST: Duration = Duration::from_micros(50);
const LOOK_LATEST: Duration = Duration::from_millis(5);

/// How long a connection is silent before the Owner's door is asked for its bound.
const ASK_BOUND_AFTER: Duration = Duration::from_millis(100);

/// Total budget for a live limits read, including a reconnect on a lost connection.
const LIVE_LIMITS_WAIT: Duration = Duration::from_millis(500);

/// How long one wait on the Owner's door lasts before the stop is looked at again.
const DOOR_SLICE: Duration = Duration::from_millis(100);

/// What a connection that never spoke is told when its bound is over: what `host_mcp::http`, whose
/// writer is its own, tells a request that did not come whole in time.
const REQUEST_TIMEOUT: &[u8] = b"HTTP/1.1 408 Request Timeout\r\n\
    Content-Type: application/json\r\nContent-Length: 27\r\nCache-Control: no-store\r\n\
    Connection: close\r\n\r\n{\"error\":\"request_timeout\"}";

static ADDR_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

type RepliesPool = Arc<Mutex<BTreeMap<(String, String, String), Replies>>>;

/// A connection whose first byte is there: all that a worker is ever given. Only [`Silent::look`]
/// makes one.
struct HttpJob {
    stream: TcpStream,
    actual: SocketAddr,
    seat_door: PathBuf,
}

/// An accepted connection that sent nothing yet: it costs its socket and no worker.
struct Silent {
    stream: TcpStream,
    actual: SocketAddr,
    seat_door: PathBuf,
    since: Instant,
    look_at: Instant,
}

/// What a look at a [`Silent`] connection finds.
enum Look {
    Spoke(HttpJob),
    Silent(Silent),
    /// Its peer closed it, or it broke.
    Gone,
}

impl Silent {
    fn new(stream: TcpStream, actual: SocketAddr, seat_door: PathBuf) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        let since = Instant::now();
        Ok(Self {
            stream,
            actual,
            seat_door,
            since,
            look_at: since + LOOK_SOONEST,
        })
    }

    /// Looks for the first byte and leaves it there: the worker reads the request whole.
    fn look(self) -> Look {
        match self.stream.peek(&mut [0u8; 1]) {
            Ok(0) => Look::Gone,
            Ok(_) if self.stream.set_nonblocking(false).is_ok() => Look::Spoke(HttpJob {
                stream: self.stream,
                actual: self.actual,
                seat_door: self.seat_door,
            }),
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Look::Silent(self)
            }
            _ => Look::Gone,
        }
    }

    /// Tells the peer that its bound is over, and closes. Nothing was written on this socket
    /// before, so the few bytes find room and nobody waits for them.
    fn time_out(mut self) {
        let _ = self.stream.write_all(REQUEST_TIMEOUT);
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// The connections that sent nothing yet, oldest first.
struct Stage {
    silent: VecDeque<Silent>,
    room: usize,
    /// When `mcp.http_io_ms` was last asked for, and what it was: it holds for each connection that
    /// had come by then.
    bound: Option<(Instant, Duration)>,
    asking: bool,
    looker: Option<JoinHandle<()>>,
}

impl Stage {
    /// How long `silent` may stay so, once its bound is known.
    fn bound_of(&self, silent: &Silent) -> Option<Duration> {
        let (asked_at, bound) = self.bound?;
        (asked_at >= silent.since).then_some(bound)
    }

    /// Looks at every connection that is due: those that spoke are given back, those whose bound is
    /// over are told so.
    fn look(&mut self, now: Instant) -> Vec<HttpJob> {
        let mut spoke = Vec::new();
        for _ in 0..self.silent.len() {
            let Some(silent) = self.silent.pop_front() else {
                break;
            };
            if silent.look_at > now {
                self.silent.push_back(silent);
                continue;
            }
            match silent.look() {
                Look::Spoke(job) => spoke.push(job),
                Look::Silent(mut silent) => {
                    let age = now.saturating_duration_since(silent.since);
                    if self.bound_of(&silent).is_some_and(|bound| age >= bound) {
                        silent.time_out();
                    } else {
                        silent.look_at = now + (age / 2).clamp(LOOK_SOONEST, LOOK_LATEST);
                        self.silent.push_back(silent);
                    }
                }
                Look::Gone => {}
            }
        }
        spoke
    }

    /// Whether the Owner's door is to be asked now, for all whose bound is not known: one question
    /// at a time, and none for a connection that may yet speak at once.
    fn asks_bound(&mut self, now: Instant) -> bool {
        let waits = |silent: &Silent| {
            self.bound_of(silent).is_none()
                && now.saturating_duration_since(silent.since) >= ASK_BOUND_AFTER
        };
        let asks = !self.asking && self.silent.iter().any(waits);
        self.asking |= asks;
        asks
    }
}

struct PoolState {
    queue: VecDeque<HttpJob>,
    idle: usize,
    spawned: usize,
    closed: bool,
}

struct WorkerPool {
    owner_door: PathBuf,
    keys_dir: PathBuf,
    books_path: PathBuf,
    forms: Arc<Forms>,
    replies_pool: RepliesPool,
    media_cache: Arc<media_cache::MediaCache>,
    conn_stop: Arc<AtomicBool>,
    last_limits: Mutex<Option<Limits>>,
    stage: Mutex<Stage>,
    /// A connection came to the stage, or the stop did.
    arrived: Condvar,
    state: Mutex<PoolState>,
    wake: Condvar,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl WorkerPool {
    fn new(
        owner_door: PathBuf,
        keys_dir: PathBuf,
        books_path: PathBuf,
        forms: Arc<Forms>,
        replies_pool: RepliesPool,
        conn_stop: Arc<AtomicBool>,
    ) -> Arc<Self> {
        Arc::new(Self {
            owner_door,
            media_cache: Arc::new(media_cache::MediaCache::in_keys_dir(&keys_dir)),
            keys_dir,
            books_path,
            forms,
            replies_pool,
            conn_stop,
            last_limits: Mutex::new(None),
            stage: Mutex::new(Stage {
                silent: VecDeque::new(),
                room: SILENT_ROOM,
                bound: None,
                asking: false,
                looker: None,
            }),
            arrived: Condvar::new(),
            state: Mutex::new(PoolState {
                queue: VecDeque::new(),
                idle: 0,
                spawned: 0,
                closed: false,
            }),
            wake: Condvar::new(),
            threads: Mutex::new(Vec::new()),
        })
    }

    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives an accepted connection to the workers once it spoke: at once when its request is there
    /// already, else by way of the stage, where the oldest makes room when there is none.
    fn admit(self: &Arc<Self>, accepted: Silent) {
        let silent = match accepted.look() {
            Look::Spoke(job) => return self.enqueue(job),
            Look::Silent(silent) => silent,
            Look::Gone => return,
        };
        let mut stage = self.stage();
        let full = stage.silent.len() >= stage.room;
        let oldest = full.then(|| stage.silent.pop_front()).flatten();
        stage.silent.push_back(silent);
        if stage.looker.is_none() {
            let pool = Arc::clone(self);
            stage.looker = Some(thread::spawn(move || pool.look_loop()));
        }
        drop(stage);
        self.arrived.notify_one();
        // Its first byte may have come since it was looked at last.
        if let Some(Look::Spoke(job)) = oldest.map(Silent::look) {
            self.enqueue(job);
        }
    }

    /// The one thread of the stage: looks at the silent connections until the stop.
    fn look_loop(self: Arc<Self>) {
        let pool = &self;
        thread::scope(|beside| {
            let mut stage = pool.stage();
            while !pool.conn_stop.load(Ordering::Acquire) {
                let now = Instant::now();
                let Some(due) = stage.silent.iter().map(|silent| silent.look_at).min() else {
                    let woken = pool.arrived.wait(stage);
                    stage = woken.unwrap_or_else(PoisonError::into_inner);
                    continue;
                };
                if due > now {
                    let woken = pool.arrived.wait_timeout(stage, due - now);
                    stage = woken.unwrap_or_else(PoisonError::into_inner).0;
                    continue;
                }
                let spoke = stage.look(now);
                let asks = stage.asks_bound(now);
                drop(stage);
                for job in spoke {
                    pool.enqueue(job);
                }
                if asks {
                    beside.spawn(move || pool.ask_bound());
                }
                stage = pool.stage();
            }
            stage.silent.clear();
        });
    }

    fn last_limits(&self) -> MutexGuard<'_, Option<Limits>> {
        self.last_limits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Always ask first, without holding the cache lock. Only transport failures can use an
    /// earlier answer; a refusal or malformed snapshot must reach the HTTP server as an error.
    fn resolve_live_limits(&self, conn: &mut Option<UnixStream>) -> io::Result<Limits> {
        let live = read_live_limits_on_with_wait(
            conn,
            &self.owner_door,
            &self.conn_stop,
            LIVE_LIMITS_WAIT,
        );
        match live {
            Ok(limits) => {
                *self.last_limits() = Some(limits);
                Ok(limits)
            }
            Err(err)
                if !self.conn_stop.load(Ordering::Acquire) && transient_door_error(err.kind()) =>
            {
                *conn = None;
                let cached = *self.last_limits();
                Ok(cached.unwrap_or_else(shipped_default_limits))
            }
            Err(err) => Err(err),
        }
    }

    /// Asks for the live bound beside the looks and the workers, on a connection of its own.
    fn ask_bound(&self) {
        let asked_at = Instant::now();
        let limits = self.resolve_live_limits(&mut None);
        let bound = limits.ok().and_then(|limits| limits.io_timeout());
        let mut stage = self.stage();
        stage.bound = Some((asked_at, bound.unwrap_or(DEFAULT_HTTP_IO_TIMEOUT)));
        stage.asking = false;
    }

    fn enqueue(self: &Arc<Self>, job: HttpJob) {
        let should_spawn = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.closed {
                return;
            }
            state.queue.push_back(job);
            let need = state.idle < state.queue.len() && state.spawned < HTTP_WORKERS;
            if need {
                state.spawned += 1;
            }
            need
        };
        if should_spawn {
            let pool = Arc::clone(self);
            let handle = thread::spawn(move || pool.worker_loop());
            self.threads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(handle);
        }
        self.wake.notify_one();
    }

    fn worker_loop(self: Arc<Self>) {
        // Clone `Forms` ONCE per persistent worker thread and keep a reusable Unix connection to
        // `owner_door` for live limits instead of reconnecting per HTTP request.
        let mut forms = (*self.forms).clone();
        let mut owner_conn: Option<UnixStream> = None;
        loop {
            let job = {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    if let Some(job) = state.queue.pop_front() {
                        break Some(job);
                    }
                    if state.closed {
                        break None;
                    }
                    state.idle += 1;
                    state = self
                        .wake
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                    state.idle -= 1;
                }
            };
            let Some(job) = job else {
                return;
            };
            let limits = self.resolve_live_limits(&mut owner_conn);
            let mut access = BooksAccess::new_for_bound(
                self.books_path.clone(),
                self.keys_dir.clone(),
                job.seat_door,
                forms,
                job.actual,
                Arc::clone(&self.replies_pool),
            )
            .with_media_resolver(self.media_cache.clone());
            serve_verified_books_stream(
                job.actual,
                job.stream,
                limits,
                now_unix_secs,
                &mut access,
                Some(&self.conn_stop),
            );
            forms = access.into_forms();
        }
    }

    fn shutdown(&self) {
        // The looker first: once it ended, the workers are given nothing more. It reads the stop
        // under the stage's lock, so taking that lock behind the store leaves it no wake to miss.
        self.conn_stop.store(true, Ordering::Release);
        let looker = self.stage().looker.take();
        self.arrived.notify_all();
        if let Some(looker) = looker {
            let _ = looker.join();
        }
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.closed = true;
            state.queue.clear();
        }
        self.wake.notify_all();
        let handles: Vec<JoinHandle<()>> = {
            let mut list = self.threads.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *list)
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}

struct RunningAcceptor {
    stop: Arc<AtomicBool>,
    actual: SocketAddr,
    thread: Option<JoinHandle<()>>,
}

impl RunningAcceptor {
    fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        // Wake blocking `TcpListener::accept()` immediately with zero polling latency.
        let _ = TcpStream::connect_timeout(&self.actual, Duration::from_millis(200));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum ListenState {
    /// Not yet settled (never reconciled, or last bind/setup failed transiently).
    Unsettled,
    /// Settled without a listener (disabled/empty, syntactically invalid, refused, or stopped).
    SettledInactive { configured: String },
    /// Bound and accepting on a validated loopback socket.
    Bound {
        configured: String,
        bound: String,
        acceptor: RunningAcceptor,
    },
}

impl ListenState {
    fn configured(&self) -> Option<&str> {
        match self {
            Self::Unsettled => None,
            Self::SettledInactive { configured } | Self::Bound { configured, .. } => {
                Some(configured.as_str())
            }
        }
    }

    fn bound(&self) -> Option<&str> {
        match self {
            Self::Bound { bound, .. } => Some(bound.as_str()),
            Self::Unsettled | Self::SettledInactive { .. } => None,
        }
    }
}

struct Manager {
    seat_door: Option<PathBuf>,
    addr_file: PathBuf,
    state: ListenState,
    conn_stop: Arc<AtomicBool>,
    pool: Arc<WorkerPool>,
    #[cfg(test)]
    binder: Box<dyn FnMut(SocketAddr) -> io::Result<TcpListener> + Send>,
}

/// Factory registered via `host_node::door::install_mcp_http`.
pub fn start(
    owner_door: &Path,
    seats_door: Option<&Path>,
    forms: Arc<Forms>,
) -> Box<dyn McpHttpController> {
    Box::new(manager(owner_door, seats_door, forms))
}

/// The controller that [`start`] hands out, unboxed.
fn manager(owner_door: &Path, seats_door: Option<&Path>, forms: Arc<Forms>) -> Manager {
    let keys_dir = owner_door
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let books_path = mcp_books_in(&keys_dir);
    let addr_file = mcp_http_door_in(&keys_dir);
    let seat_door = seats_door.map(Path::to_path_buf);
    let conn_stop = Arc::new(AtomicBool::new(false));
    let replies_pool = Arc::new(Mutex::new(BTreeMap::new()));
    let pool = WorkerPool::new(
        owner_door.to_path_buf(),
        keys_dir,
        books_path,
        forms,
        replies_pool,
        Arc::clone(&conn_stop),
    );
    Manager {
        seat_door,
        addr_file,
        state: ListenState::Unsettled,
        conn_stop,
        pool,
        #[cfg(test)]
        binder: Box::new(|addr| TcpListener::bind(addr)),
    }
}

impl Manager {
    fn bind_listener(&mut self, addr: SocketAddr) -> io::Result<TcpListener> {
        #[cfg(test)]
        {
            (self.binder)(addr)
        }
        #[cfg(not(test))]
        {
            TcpListener::bind(addr)
        }
    }

    fn reset_state(&mut self) {
        if let ListenState::Bound { acceptor, .. } =
            std::mem::replace(&mut self.state, ListenState::Unsettled)
        {
            acceptor.stop();
        }
        self.remove_addr_file();
    }

    fn write_addr_file(&self, bound: &str) {
        let Some(parent) = self.addr_file.parent() else {
            return;
        };
        let seq = ADDR_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".mcp-http-door.tmp.{}.{seq}", std::process::id()));
        let write = (|| -> io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            writeln!(file, "{bound}")?;
            file.flush()?;
            fs::rename(&tmp, &self.addr_file)?;
            Ok(())
        })();
        if let Err(err) = write {
            let _ = fs::remove_file(&tmp);
            eprintln!(
                "host.mcp_http: failed to write {}: {err}",
                self.addr_file.display()
            );
        }
    }

    fn remove_addr_file(&self) {
        if fs::symlink_metadata(&self.addr_file).is_ok_and(|meta| meta.file_type().is_file()) {
            let _ = fs::remove_file(&self.addr_file);
        }
    }

    fn spawn_acceptor(
        &self,
        listener: TcpListener,
        actual: SocketAddr,
        seat_door: PathBuf,
    ) -> RunningAcceptor {
        let stop = Arc::new(AtomicBool::new(false));
        let accept_stop = Arc::clone(&stop);
        let pool = Arc::clone(&self.pool);
        let thread = thread::spawn(move || {
            accept_loop(listener, actual, accept_stop, seat_door, pool);
        });
        RunningAcceptor {
            stop,
            actual,
            thread: Some(thread),
        }
    }
}

impl McpHttpController for Manager {
    fn initialized(&self) -> bool {
        self.state.configured().is_some()
    }

    fn bound(&self) -> Option<&str> {
        self.state.bound()
    }

    fn reconcile(&mut self, configured: &str) {
        if self.state.configured() == Some(configured) {
            return;
        }
        self.reset_state();

        let parsed = match LoopbackListen::parse(configured) {
            Ok(Some(addr)) => addr.addr(),
            Ok(None) => {
                self.state = ListenState::SettledInactive {
                    configured: configured.to_owned(),
                };
                return;
            }
            Err(refusal) => {
                eprintln!(
                    "host.mcp_http: refused MCP HTTP address {configured:?}: {}",
                    refusal.why
                );
                self.state = ListenState::SettledInactive {
                    configured: configured.to_owned(),
                };
                return;
            }
        };
        let Some(seat_door) = self.seat_door.clone() else {
            eprintln!("host.mcp_http: refused MCP HTTP listener without --seats door");
            self.state = ListenState::SettledInactive {
                configured: configured.to_owned(),
            };
            return;
        };
        let listener = match self.bind_listener(parsed) {
            Ok(listener) => listener,
            Err(err) => {
                eprintln!("host.mcp_http: failed to bind MCP HTTP door at {parsed}: {err}");
                return;
            }
        };
        let actual = match listener.local_addr() {
            Ok(addr)
                if addr.ip().is_loopback()
                    && addr.port() != 0
                    && (parsed.port() == 0 || addr == parsed) =>
            {
                addr
            }
            Ok(addr) => {
                eprintln!(
                    "host.mcp_http: refused bound socket {addr} (expected loopback {parsed})"
                );
                return;
            }
            Err(err) => {
                eprintln!("host.mcp_http: failed to inspect bound socket at {parsed}: {err}");
                return;
            }
        };
        if let Err(err) = listener.set_nonblocking(false) {
            eprintln!("host.mcp_http: failed to configure blocking listener at {actual}: {err}");
            return;
        }
        let acceptor = self.spawn_acceptor(listener, actual, seat_door);
        let bound = actual.to_string();
        self.write_addr_file(&bound);
        self.state = ListenState::Bound {
            configured: configured.to_owned(),
            bound,
            acceptor,
        };
    }

    fn stop_accepting(&mut self) {
        self.state = match std::mem::replace(&mut self.state, ListenState::Unsettled) {
            ListenState::Bound {
                configured,
                acceptor,
                ..
            } => {
                acceptor.stop();
                ListenState::SettledInactive { configured }
            }
            other => other,
        };
        self.remove_addr_file();
    }

    fn shutdown(&mut self) {
        self.stop_accepting();
        self.conn_stop.store(true, Ordering::Release);
        self.pool.shutdown();
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn accept_loop(
    listener: TcpListener,
    actual: SocketAddr,
    accept_stop: Arc<AtomicBool>,
    seat_door: PathBuf,
    pool: Arc<WorkerPool>,
) {
    while !accept_stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if accept_stop.load(Ordering::Acquire) {
                    drop(stream);
                    break;
                }
                let local_ok = stream.local_addr().ok() == Some(actual);
                if !local_ok || !peer.ip().is_loopback() {
                    drop(stream);
                    continue;
                }
                if let Ok(accepted) = Silent::new(stream, actual, seat_door.clone()) {
                    pool.admit(accepted);
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

/// What ends a wait on the Owner's door: the stop of the MCP HTTP door, or `end`.
struct DoorWait<'a> {
    stop: &'a AtomicBool,
    end: Instant,
}

impl DoorWait<'_> {
    fn go_on(&self) -> io::Result<()> {
        if self.stop.load(Ordering::Acquire) {
            return Err(io::Error::new(
                ErrorKind::Interrupted,
                "the MCP HTTP door is stopping",
            ));
        }
        if Instant::now() >= self.end {
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                "the Owner's door gave no answer in time",
            ));
        }
        Ok(())
    }

    /// Does `step`, which lasts a [`DOOR_SLICE`] at most, again and again until it is done or the
    /// wait is over.
    fn until_done<T>(&self, mut step: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        loop {
            self.go_on()?;
            match step() {
                Err(err)
                    if matches!(
                        err.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) => {}
                done => return done,
            }
        }
    }
}

/// Connects on a thread of its own, left behind when the wait is over: before a socket whose queue
/// of callers is full, `connect` stands for as long as nobody accepts there.
fn connect_owner_door(owner_door: &Path, wait: &DoorWait<'_>) -> io::Result<UnixStream> {
    wait.go_on()?;
    let (send, connected) = mpsc::channel();
    let path = owner_door.to_path_buf();
    thread::Builder::new().spawn(move || {
        let _ = send.send(UnixStream::connect(path));
    })?;
    let stream = wait.until_done(|| match connected.recv_timeout(DOOR_SLICE) {
        Ok(connected) => connected,
        Err(RecvTimeoutError::Timeout) => Err(ErrorKind::TimedOut.into()),
        Err(RecvTimeoutError::Disconnected) => Err(ErrorKind::NotConnected.into()),
    })?;
    stream.set_read_timeout(Some(DOOR_SLICE))?;
    stream.set_write_timeout(Some(DOOR_SLICE))?;
    Ok(stream)
}

/// Sends the one line `question` and reads the one line that answers it.
fn ask_owner_door(
    stream: &mut UnixStream,
    question: &str,
    wait: &DoorWait<'_>,
) -> io::Result<Value> {
    let mut unsent = question.as_bytes();
    while !unsent.is_empty() {
        let sent = wait.until_done(|| stream.write(unsent))?;
        unsent = &unsent[sent..];
    }
    let mut answer = Vec::new();
    let mut chunk = [0u8; 8_192];
    while !answer.ends_with(b"\n") {
        match wait.until_done(|| stream.read(&mut chunk))? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            read => answer.extend_from_slice(&chunk[..read]),
        }
    }
    let answer: Value = serde_json::from_slice(&answer)
        .map_err(|err| io::Error::new(ErrorKind::InvalidData, err))?;
    if answer["id"] != 1 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "the Owner's door answered another question",
        ));
    }
    Ok(answer)
}

fn transient_door_error(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::TimedOut
            | ErrorKind::WouldBlock
            | ErrorKind::BrokenPipe
            | ErrorKind::ConnectionReset
            | ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionRefused
            | ErrorKind::NotFound
    )
}

fn shipped_default_limits() -> Limits {
    Limits::from_lead_defaults(&json!({"Map": {"mcp": {"Map": {}}}}))
        .expect("an empty mcp group selects the shipped limits")
}

#[cfg(test)]
fn read_live_limits_on(
    conn: &mut Option<UnixStream>,
    owner_door: &Path,
    conn_stop: &AtomicBool,
) -> io::Result<Limits> {
    read_live_limits_on_with_wait(conn, owner_door, conn_stop, host_node::door::SILENT_AFTER)
}

/// Reads the live limits on the connection kept in `conn`, else on a new one. Only a connection
/// whose last question was answered whole is kept: the next line on it answers the next question.
fn read_live_limits_on_with_wait(
    conn: &mut Option<UnixStream>,
    owner_door: &Path,
    conn_stop: &AtomicBool,
    budget: Duration,
) -> io::Result<Limits> {
    let question = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "call",
        "params": {"verb": "setting.read", "args": LEAD_DEFAULTS_KEY},
    });
    let question = format!("{question}\n");
    let wait = DoorWait {
        stop: conn_stop,
        end: Instant::now() + budget,
    };
    let mut lost = false;
    let reply = loop {
        let mut stream = match conn.take() {
            Some(kept) => kept,
            None => connect_owner_door(owner_door, &wait)?,
        };
        match ask_owner_door(&mut stream, &question, &wait) {
            Ok(reply) => {
                *conn = Some(stream);
                break reply;
            }
            // The door let go of the connection: a read may be asked again, once, on a new one.
            Err(err)
                if !lost
                    && matches!(
                        err.kind(),
                        ErrorKind::UnexpectedEof
                            | ErrorKind::BrokenPipe
                            | ErrorKind::ConnectionReset
                    ) =>
            {
                lost = true;
            }
            Err(err) => return Err(err),
        }
    };
    parse_live_limits(reply)
}

fn parse_live_limits(reply: Value) -> io::Result<Limits> {
    if let Some(error) = reply.get("error") {
        if error.pointer("/data/word").and_then(Value::as_str) == Some(SETTING_UNKNOWN_KEY) {
            return Ok(Limits::unbounded());
        }
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "setting.read talk.lead.defaults was refused",
        ));
    }
    if reply.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "setting.read talk.lead.defaults did not complete",
        ));
    }
    let output = reply.pointer("/result/output").ok_or_else(|| {
        io::Error::new(
            ErrorKind::InvalidData,
            "setting.read talk.lead.defaults returned no output",
        )
    })?;
    Limits::from_lead_defaults(output).map_err(|err| io::Error::new(ErrorKind::InvalidData, err))
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use host_mcp::http::books::Books;
    use proofs_host::program::wait_for;
    use proofs_host::seats::at_a_door;
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::AtomicUsize;

    fn start_with_binder(
        owner_door: &Path,
        seats_door: Option<&Path>,
        binder: impl FnMut(SocketAddr) -> io::Result<TcpListener> + Send + 'static,
    ) -> Box<dyn McpHttpController> {
        let keys_dir = owner_door
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let books_path = mcp_books_in(&keys_dir);
        let addr_file = mcp_http_door_in(&keys_dir);
        let seat_door = seats_door.map(Path::to_path_buf);
        let conn_stop = Arc::new(AtomicBool::new(false));
        let replies_pool = Arc::new(Mutex::new(BTreeMap::new()));
        let pool = WorkerPool::new(
            owner_door.to_path_buf(),
            keys_dir,
            books_path,
            Arc::new(Forms::default()),
            replies_pool,
            Arc::clone(&conn_stop),
        );
        Box::new(Manager {
            seat_door,
            addr_file,
            state: ListenState::Unsettled,
            conn_stop,
            pool,
            binder: Box::new(binder),
        })
    }

    #[test]
    fn reconcile_retries_same_address_after_transient_bind_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let owner_door = dir.path().join("owner.door");
        let seats_door = dir.path().join("seats.door");
        let fail_next = Arc::new(AtomicBool::new(true));
        let bind_calls = Arc::new(AtomicUsize::new(0));
        let fail_flag = Arc::clone(&fail_next);
        let call_count = Arc::clone(&bind_calls);

        // Inject deterministic transient AddrInUse failures without dropping and re-binding an OS
        // ephemeral port (which races against other concurrent processes on shared machines).
        // Successful attempts bind a real loopback socket via TcpListener::bind.
        let mut manager = start_with_binder(&owner_door, Some(&seats_door), move |addr| {
            call_count.fetch_add(1, Ordering::SeqCst);
            if fail_flag.load(Ordering::SeqCst) {
                return Err(io::Error::new(
                    ErrorKind::AddrInUse,
                    "injected transient bind failure",
                ));
            }
            TcpListener::bind(addr)
        });

        // Fresh manager is unset and not yet initialized.
        assert!(!manager.initialized());
        assert!(manager.bound().is_none());

        // Transient bind failure on startup leaves manager unsettled and writes no addr file.
        let configured = "127.0.0.1:0";
        manager.reconcile(configured);
        assert!(manager.bound().is_none());
        assert!(!manager.initialized());
        assert!(!mcp_http_door_in(dir.path()).exists());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 1);

        // Once the transient failure clears, reconciling the same address retries and binds cleanly.
        fail_next.store(false, Ordering::SeqCst);
        manager.reconcile(configured);
        let first_bound = manager
            .bound()
            .expect("bound after transient failure clears")
            .to_owned();
        assert!(first_bound.starts_with("127.0.0.1:"), "{first_bound}");
        assert!(manager.initialized());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            fs::read_to_string(mcp_http_door_in(dir.path()))
                .expect("addr file")
                .trim(),
            first_bound
        );

        // Reconciling the unchanged bound address keeps the same listener without rebinding.
        manager.reconcile(configured);
        assert_eq!(manager.bound(), Some(first_bound.as_str()));
        assert!(manager.initialized());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 2);

        // Explicitly disabled and invalid syntax settings settle without binding.
        manager.reconcile("");
        assert!(manager.initialized());
        assert!(manager.bound().is_none());
        assert!(!mcp_http_door_in(dir.path()).exists());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 2);

        manager.reconcile("0.0.0.0:1");
        assert!(manager.initialized());
        assert!(manager.bound().is_none());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 2);

        // Switching from a settled setting to a transiently busy valid address leaves the manager
        // unsettled so a retry of the same address binds once the failure clears.
        fail_next.store(true, Ordering::SeqCst);
        manager.reconcile(configured);
        assert!(manager.bound().is_none());
        assert!(!manager.initialized());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 3);

        fail_next.store(false, Ordering::SeqCst);
        manager.reconcile(configured);
        let second_bound = manager
            .bound()
            .expect("bound on second retry")
            .to_owned();
        assert!(second_bound.starts_with("127.0.0.1:"), "{second_bound}");
        assert!(manager.initialized());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 4);
        assert_eq!(
            fs::read_to_string(mcp_http_door_in(dir.path()))
                .expect("second addr file")
                .trim(),
            second_bound
        );

        manager.shutdown();

        // Also exercise the default production start() factory on an ephemeral loopback port.
        let mut default_manager = start(&owner_door, Some(&seats_door), Arc::new(Forms::default()));
        default_manager.reconcile("127.0.0.1:0");
        assert!(default_manager.bound().is_some());
        assert!(default_manager.initialized());
        default_manager.shutdown();
    }

    #[test]
    fn refuses_to_bind_without_seats_door() {
        let dir = tempfile::tempdir().expect("tempdir");
        let owner_door = dir.path().join("owner.door");
        let seats_door = dir.path().join("seats.door");
        let bind_calls = Arc::new(AtomicUsize::new(0));
        let call_count = Arc::clone(&bind_calls);

        let mut manager = start_with_binder(&owner_door, None, move |addr| {
            call_count.fetch_add(1, Ordering::SeqCst);
            TcpListener::bind(addr)
        });
        manager.reconcile("127.0.0.1:0");
        assert!(manager.bound().is_none());
        assert!(manager.initialized());
        assert!(!mcp_http_door_in(dir.path()).exists());
        assert_eq!(bind_calls.load(Ordering::SeqCst), 0);
        manager.shutdown();

        let mut prod_none = start(&owner_door, None, Arc::new(Forms::default()));
        prod_none.reconcile("127.0.0.1:0");
        assert!(prod_none.bound().is_none());
        assert!(prod_none.initialized());
        assert!(!mcp_http_door_in(dir.path()).exists());
        prod_none.shutdown();

        let mut prod_seats = start(&owner_door, Some(&seats_door), Arc::new(Forms::default()));
        prod_seats.reconcile("127.0.0.1:0");
        let bound = prod_seats
            .bound()
            .expect("bound with explicit seats door")
            .to_owned();
        assert!(bound.starts_with("127.0.0.1:"), "{bound}");
        assert!(prod_seats.initialized());
        assert_eq!(
            fs::read_to_string(mcp_http_door_in(dir.path()))
                .expect("addr file")
                .trim(),
            bound
        );
        prod_seats.shutdown();
    }

    /// What the Owner's door answers when it is asked for the lead's defaults, `mcp` their group of
    /// that name.
    fn lead_defaults(mcp: Value) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "answer": "done",
                "output": {"key": LEAD_DEFAULTS_KEY, "value": {"Map": {"mcp": {"Map": mcp}}}},
            },
        })
    }

    /// The MCP HTTP door beside the Owner's door at `owner_door`, and the address it serves.
    fn served(owner_door: &Path) -> (Manager, SocketAddr) {
        let seats_door = owner_door.with_file_name("seats.door");
        let mut door = manager(owner_door, Some(&seats_door), Arc::new(Forms::default()));
        door.reconcile("127.0.0.1:0");
        let at = door.bound().expect("bound").parse().expect("an address");
        (door, at)
    }

    /// A new connection on which `words` were said.
    fn says(at: SocketAddr, words: &str) -> TcpStream {
        let mut stream = TcpStream::connect(at).expect("connect");
        stream.write_all(words.as_bytes()).expect("send");
        stream
    }

    /// A whole request that names no bearer: the landed access rule answers it 401.
    fn request(at: SocketAddr) -> String {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
        let head = "POST /mcp HTTP/1.1\r\nContent-Type: application/json";
        let length = body.len();
        format!("{head}\r\nHost: {at}\r\nContent-Length: {length}\r\n\r\n{body}")
    }

    /// All that comes back on `stream` until the door closes it, which is waited for 2 s.
    fn answer_on(mut stream: TcpStream) -> String {
        let patience = Some(Duration::from_secs(2));
        stream.set_read_timeout(patience).expect("a bound");
        let mut answer = String::new();
        let read = stream.read_to_string(&mut answer);
        read.expect("an answer and its end within 2 s");
        answer
    }

    fn is_open_and_unanswered(stream: &TcpStream) -> bool {
        stream.set_nonblocking(true).expect("a look");
        let look = stream.peek(&mut [0u8; 1]);
        look.is_err_and(|err| err.kind() == ErrorKind::WouldBlock)
    }

    #[test]
    fn stop_unblocks_promptly_when_supplied_owner_door_stops_accepting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let owner_door = dir.path().join("owner.door");
        // The supplier's socket still listens once the host's acceptors ended: a caller connects
        // there, and nobody takes it.
        let _supplied = UnixListener::bind(&owner_door).expect("the supplier's socket");
        let (mut door, at) = served(&owner_door);
        let _client = says(at, &request(at));
        wait_for("a worker that asks for the limits", || {
            let state = door.pool.state.lock().expect("the pool");
            (state.spawned == 1 && state.idle == 0 && state.queue.is_empty()).then_some(())
        });
        // It took the request, and gets no further without the limits. The pause lets its question
        // leave, so that the stop finds it waiting for the answer.
        thread::sleep(DOOR_SLICE / 2);

        let (send, stopped) = mpsc::channel();
        thread::spawn(move || {
            door.shutdown();
            let _ = send.send(());
        });
        stopped
            .recv_timeout(Duration::from_secs(2))
            .expect("the stop hangs on an Owner's door where nobody accepts");
    }

    #[test]
    fn stalled_owner_door_falls_back_to_last_known_and_shipped_limits_without_500() {
        let machine = proofs_host::Machine::new();
        let owner_door = machine.folder().join("owner.door");
        let (door, at) = served(&owner_door);
        let issuer = "https://issuer.example.test".to_owned();
        let books = Books::new(issuer, "mcp".to_owned(), Vec::new()).expect("books");
        books
            .save_atomic(&door.pool.books_path)
            .expect("save books");

        let stalled = || {
            let _silent = UnixListener::bind(&owner_door).expect("nobody accepts here");
            let started = Instant::now();
            let client = says(at, &request(at));
            // Observe the limits alongside the HTTP request, on the same stalled door.
            let limits = door.pool.resolve_live_limits(&mut None).expect("fallback");
            let answer = answer_on(client);
            let took = started.elapsed();
            assert!(answer.starts_with("HTTP/1.1 401 "), "{answer}");
            assert!(took < Duration::from_secs(2), "answered after {took:?}");
            fs::remove_file(&owner_door).expect("remove silent door");
            limits
        };
        let live = |ms: u64| {
            at_a_door(
                machine.folder(),
                |_| Some(lead_defaults(json!({"http_io_ms": {"Int": ms}}))),
                |path| {
                    std::os::unix::fs::symlink(path, &owner_door).expect("live door");
                    let answer = answer_on(says(at, &request(at)));
                    assert!(answer.starts_with("HTTP/1.1 401 "), "{answer}");
                },
            );
            fs::remove_file(&owner_door).expect("remove live door");
            let limits = door
                .pool
                .last_limits()
                .expect("this request read live limits");
            assert_eq!(limits.io_ms(), Some(ms));
        };

        let cold = stalled();
        assert_eq!(cold.header_bytes(), Some(64 * 1024));
        assert_eq!(cold.body_bytes(), Some(32 * 1024 * 1024));
        assert_eq!(cold.io_timeout(), None);
        live(250);
        assert_eq!(stalled().io_ms(), Some(250));
        live(100);
    }

    #[test]
    fn malformed_setting_read_answer_still_fails_closed() {
        let machine = proofs_host::Machine::new();
        let mut replies = [
            json!({"id": 1, "error": {"data": {"word": "gate.not_available_here"}}}),
            lead_defaults(json!({"http_io_ms": {"Int": 250}})),
            lead_defaults(json!({"http_io_ms": {"Int": 0}})),
        ]
        .into_iter();
        at_a_door(
            machine.folder(),
            |_| replies.next(),
            |owner_door| {
                let (door, _) = served(owner_door);
                let read = || door.pool.resolve_live_limits(&mut None);
                assert_eq!(read().unwrap_err().kind(), ErrorKind::InvalidData);
                assert_eq!(read().unwrap().io_ms(), Some(250));
                assert_eq!(read().unwrap_err().kind(), ErrorKind::InvalidData);
            },
        );
    }

    #[test]
    fn silent_connections_exceeding_worker_cap_do_not_stall_active_request() {
        let dir = tempfile::tempdir().expect("tempdir");
        let issuer = "https://issuer.example.test".to_owned();
        let books = Books::new(issuer, "mcp".to_owned(), Vec::new()).expect("books");
        let kept = books.save_atomic(&mcp_books_in(dir.path()));
        kept.expect("the file of the books");
        at_a_door(
            dir.path(),
            |_| Some(lead_defaults(json!({}))),
            |owner_door| {
                let (mut door, at) = served(owner_door);
                // More than HTTP_WORKERS, each accepted before the request behind them.
                let silent: Vec<TcpStream> = (0..24).map(|_| says(at, "")).collect();
                let asked = Instant::now();
                let answer = answer_on(says(at, &request(at)));
                let took = asked.elapsed();
                assert!(answer.starts_with("HTTP/1.1 401 "), "{answer}");
                assert!(took < Duration::from_secs(1), "answered after {took:?}");
                assert!(silent.iter().all(is_open_and_unanswered));
                door.shutdown();
            },
        );
    }

    #[test]
    fn a_connection_that_never_speaks_is_told_408_at_its_live_bound_and_takes_no_worker() {
        let dir = tempfile::tempdir().expect("tempdir");
        at_a_door(
            dir.path(),
            |_| Some(lead_defaults(json!({"http_io_ms": {"Int": 300}}))),
            |owner_door| {
                let (mut door, at) = served(owner_door);
                let came = Instant::now();
                let unspoken = answer_on(says(at, ""));
                assert!(came.elapsed() >= Duration::from_millis(300));
                assert!(unspoken.starts_with("HTTP/1.1 408 "), "{unspoken}");
                let spawned = door.pool.state.lock().expect("the pool").spawned;
                assert_eq!(spawned, 0);
                // To a request that stops short, a worker says the same in the server's own words.
                assert_eq!(unspoken, answer_on(says(at, "POST ")));
                door.shutdown();
            },
        );
    }

    #[test]
    fn one_silent_connection_more_than_there_is_room_for_closes_the_oldest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut door, at) = served(&dir.path().join("owner.door"));
        door.pool.stage().room = 2;
        let [oldest, older, newest] = [(); 3].map(|()| says(at, ""));
        assert_eq!(answer_on(oldest), "");
        assert!(is_open_and_unanswered(&older) && is_open_and_unanswered(&newest));
        door.shutdown();
    }

    #[test]
    fn the_limits_are_read_on_one_kept_connection_and_once_it_is_lost_on_a_new_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let owner_door = dir.path().join("owner.door");
        let listener = UnixListener::bind(&owner_door).expect("the Owner's door");
        // Two answers on the first connection, which the door then lets go of; one more on the next.
        let answered = thread::spawn(move || {
            for answers in [2, 1] {
                let (mut stream, _) = listener.accept().expect("a caller");
                let lines = stream.try_clone().expect("its lines");
                let mut lines = BufReader::new(lines).lines();
                for _ in 0..answers {
                    let question = lines.next().expect("one more question here");
                    question.expect("a line");
                    let answer = lead_defaults(json!({}));
                    writeln!(stream, "{answer}").expect("the answer");
                }
            }
        });
        let (mut conn, stop) = (None, AtomicBool::new(false));
        for _ in 0..3 {
            read_live_limits_on(&mut conn, &owner_door, &stop).expect("the limits");
        }
        answered.join().expect("each question on its connection");
    }

    #[test]
    fn an_owner_door_that_never_answers_is_given_up_at_the_end_of_the_wait() {
        let dir = tempfile::tempdir().expect("tempdir");
        let owner_door = dir.path().join("owner.door");
        let _never_accepts = UnixListener::bind(&owner_door).expect("the Owner's door");
        let stop = AtomicBool::new(false);
        let end = Instant::now() + DOOR_SLICE;
        let wait = DoorWait { stop: &stop, end };
        let asked = connect_owner_door(&owner_door, &wait)
            .and_then(|mut stream| ask_owner_door(&mut stream, "{}\n", &wait));
        assert_eq!(asked.unwrap_err().kind(), ErrorKind::TimedOut);
        assert!(Instant::now() >= end);
    }
}
