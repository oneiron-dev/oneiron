//! Live loopback HTTP MCP door controller for `oneiron run`
//! (`the-home-serves-its-mcp-door-on-loopback-with-host-kept-books`).
//!
//! - Unset (`""`, default) -> nothing listens.
//! - Non-loopback address -> refused (never calls `TcpListener::bind`).
//! - Valid loopback address without `--seats` -> refused (never calls `TcpListener::bind`).
//! - Valid loopback address -> binds that loopback TCP socket only, publishes `<keys>/mcp-http-door`
//!   and `status["mcp_http_door"]`, reads live `talk.lead.defaults` (`mcp.http_*`) limits and
//!   `<keys>/mcp-books.json` FRESH on every request, and dispatches every request through
//!   `host_mcp::http::serve_verified_books_stream` (the landed access rule).

use host_mcp::Replies;
use host_mcp::http::books::BooksAccess;
use host_mcp::http::{Limits, serve_verified_books_stream};
use host_node::door::{
    self, ClientConnection, LoopbackListen, McpHttpController, mcp_books_in, mcp_http_door_in,
};
use host_node::forms::Forms;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";
const SETTING_UNKNOWN_KEY: &str = "setting.unknown_key";
const HTTP_WORKERS: usize = 16;

static ADDR_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

type RepliesPool = Arc<Mutex<BTreeMap<(String, String, String), Replies>>>;

struct HttpJob {
    stream: TcpStream,
    actual: SocketAddr,
    seat_door: PathBuf,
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
    conn_stop: Arc<AtomicBool>,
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
            keys_dir,
            books_path,
            forms,
            replies_pool,
            conn_stop,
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
        // Clone `Forms` ONCE per persistent worker thread and keep a reusable Unix `ClientConnection`
        // to `owner_door` for `read_live_limits` instead of reconnecting per HTTP request.
        let mut forms = (*self.forms).clone();
        let mut owner_conn: Option<ClientConnection> = None;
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
            let limits = read_live_limits_on(&mut owner_conn, &self.owner_door);
            let mut access = BooksAccess::new_for_bound(
                self.books_path.clone(),
                self.keys_dir.clone(),
                job.seat_door,
                forms,
                job.actual,
                Arc::clone(&self.replies_pool),
            );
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
    Box::new(Manager {
        seat_door,
        addr_file,
        state: ListenState::Unsettled,
        conn_stop,
        pool,
        #[cfg(test)]
        binder: Box::new(|addr| TcpListener::bind(addr)),
    })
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
                pool.enqueue(HttpJob {
                    stream,
                    actual,
                    seat_door: seat_door.clone(),
                });
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn read_live_limits_on(
    conn: &mut Option<ClientConnection>,
    owner_door: &Path,
) -> io::Result<Limits> {
    let params = json!({
        "verb": "setting.read",
        "args": LEAD_DEFAULTS_KEY,
    })
    .to_string();
    let reply = match conn.as_ref().map(|c| c.ask("call", &params)) {
        Some(Ok(reply)) => reply,
        _ => {
            *conn = None;
            match ClientConnection::connect(owner_door) {
                Ok(fresh) => match fresh.ask("call", &params) {
                    Ok(reply) => {
                        *conn = Some(fresh);
                        reply
                    }
                    Err(_) => door::ask_raw(owner_door, "call", &params)?,
                },
                Err(_) => door::ask_raw(owner_door, "call", &params)?,
            }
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
    Limits::from_lead_defaults(output)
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
}
