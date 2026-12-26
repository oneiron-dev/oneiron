//! Live loopback HTTP MCP door controller for `oneiron run`
//! (`the-home-serves-its-mcp-door-on-loopback-with-host-kept-books`).
//!
//! - Unset (`""`, default) -> nothing listens.
//! - Non-loopback address -> refused (never calls `TcpListener::bind`).
//! - Valid loopback address -> binds that loopback TCP socket only, publishes `<keys>/mcp-http-door`
//!   and `status["mcp_http_door"]`, reads live `talk.lead.defaults` (`mcp.http_*`) limits and
//!   `<keys>/mcp-books.json` FRESH on every request, and dispatches every request through
//!   `host_mcp::http::serve_verified_stream` (the landed access rule).

use host_mcp::Replies;
use host_mcp::http::books::{Books, BooksAccess};
use host_mcp::http::{Limits, serve_verified_stream};
use host_node::door::{self, LoopbackListen, McpHttpController, mcp_books_in, mcp_http_door_in};
use host_node::forms::Forms;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";
const SETTING_UNKNOWN_KEY: &str = "setting.unknown_key";
const ACCEPT_POLL: Duration = Duration::from_millis(5);

static ADDR_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

type RepliesPool = Arc<Mutex<BTreeMap<(String, String, String), Replies>>>;

struct RunningAcceptor {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RunningAcceptor {
    fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum ListenState {
    /// Not yet settled (never reconciled, or last bind/setup failed transiently).
    Unsettled,
    /// Settled without a listener (disabled/empty, syntactically invalid, or stopped).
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
    owner_door: PathBuf,
    seat_door: PathBuf,
    keys_dir: PathBuf,
    books_path: PathBuf,
    addr_file: PathBuf,
    forms: Arc<Forms>,
    replies_pool: RepliesPool,
    state: ListenState,
    conn_stop: Arc<AtomicBool>,
    workers: Arc<Mutex<Vec<JoinHandle<()>>>>,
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
    let seat_door = seats_door.unwrap_or(owner_door).to_path_buf();
    Box::new(Manager {
        owner_door: owner_door.to_path_buf(),
        seat_door,
        keys_dir,
        books_path,
        addr_file,
        forms,
        replies_pool: Arc::new(Mutex::new(BTreeMap::new())),
        state: ListenState::Unsettled,
        conn_stop: Arc::new(AtomicBool::new(false)),
        workers: Arc::new(Mutex::new(Vec::new())),
    })
}

impl Manager {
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

    fn spawn_acceptor(&self, listener: TcpListener, actual: SocketAddr) -> RunningAcceptor {
        let stop = Arc::new(AtomicBool::new(false));
        let accept_stop = Arc::clone(&stop);
        let conn_stop = Arc::clone(&self.conn_stop);
        let owner_door = self.owner_door.clone();
        let seat_door = self.seat_door.clone();
        let keys_dir = self.keys_dir.clone();
        let books_path = self.books_path.clone();
        let forms = Arc::clone(&self.forms);
        let replies_pool = Arc::clone(&self.replies_pool);
        let workers = Arc::clone(&self.workers);
        let thread = thread::spawn(move || {
            accept_loop(
                listener,
                actual,
                accept_stop,
                conn_stop,
                owner_door,
                seat_door,
                keys_dir,
                books_path,
                forms,
                replies_pool,
                workers,
            );
        });
        RunningAcceptor {
            stop,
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
        let listener = match TcpListener::bind(parsed) {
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
        if let Err(err) = listener.set_nonblocking(true) {
            eprintln!("host.mcp_http: failed to configure nonblocking listener at {actual}: {err}");
            return;
        }
        let acceptor = self.spawn_acceptor(listener, actual);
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
        let handles: Vec<JoinHandle<()>> = {
            let mut list = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *list)
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[allow(clippy::too_many_arguments)]
fn accept_loop(
    listener: TcpListener,
    actual: SocketAddr,
    accept_stop: Arc<AtomicBool>,
    conn_stop: Arc<AtomicBool>,
    owner_door: PathBuf,
    seat_door: PathBuf,
    keys_dir: PathBuf,
    books_path: PathBuf,
    forms: Arc<Forms>,
    replies_pool: RepliesPool,
    workers: Arc<Mutex<Vec<JoinHandle<()>>>>,
) {
    let endpoint = format!("http://{actual}/mcp");
    while !accept_stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, peer)) => {
                let local_ok = stream.local_addr().ok() == Some(actual);
                if !local_ok || !peer.ip().is_loopback() {
                    drop(stream);
                    continue;
                }
                let owner_door = owner_door.clone();
                let seat_door = seat_door.clone();
                let keys_dir = keys_dir.clone();
                let books_path = books_path.clone();
                let forms = (*forms).clone();
                let endpoint = endpoint.clone();
                let replies_pool = Arc::clone(&replies_pool);
                let conn_stop = Arc::clone(&conn_stop);
                let handle = thread::spawn(move || {
                    let limits = read_live_limits(&owner_door);
                    let mut access = BooksAccess::new(
                        books_path.clone(),
                        keys_dir,
                        seat_door,
                        forms,
                        endpoint,
                        replies_pool,
                    );
                    serve_verified_stream(
                        actual,
                        || Books::load(&books_path).and_then(|books| books.resource_for(actual)),
                        stream,
                        limits,
                        now_unix_secs,
                        &mut access,
                        Some(&conn_stop),
                    );
                });
                let mut list = workers.lock().unwrap_or_else(PoisonError::into_inner);
                list.retain(|h| !h.is_finished());
                list.push(handle);
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL);
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn read_live_limits(owner_door: &Path) -> io::Result<Limits> {
    let reply = door::ask(
        owner_door,
        "call",
        &json!({
            "verb": "setting.read",
            "args": LEAD_DEFAULTS_KEY,
        }),
    )?;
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

    #[test]
    fn reconcile_retries_same_address_after_transient_bind_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let owner_door = dir.path().join("owner.door");
        let mut manager = start(&owner_door, None, Arc::new(Forms::default()));

        // Fresh manager is unset and not yet initialized.
        assert!(!manager.initialized());
        assert!(manager.bound().is_none());

        // Hold an ephemeral loopback port to cause a transient bind failure on startup.
        let blocker = TcpListener::bind("127.0.0.1:0").expect("bind blocker");
        let addr = blocker.local_addr().expect("blocker addr").to_string();

        manager.reconcile(&addr);
        assert!(manager.bound().is_none());
        assert!(!manager.initialized());
        assert!(!mcp_http_door_in(dir.path()).exists());

        // Once the port frees, reconciling the same address retries and binds cleanly.
        drop(blocker);
        manager.reconcile(&addr);
        assert_eq!(manager.bound(), Some(addr.as_str()));
        assert!(manager.initialized());
        assert_eq!(
            fs::read_to_string(mcp_http_door_in(dir.path()))
                .expect("addr file")
                .trim(),
            addr
        );

        // Reconciling the unchanged bound address keeps it bound.
        manager.reconcile(&addr);
        assert_eq!(manager.bound(), Some(addr.as_str()));
        assert!(manager.initialized());

        // Explicitly disabled and invalid syntax settings settle without binding.
        manager.reconcile("");
        assert!(manager.initialized());
        assert!(manager.bound().is_none());
        assert!(!mcp_http_door_in(dir.path()).exists());

        manager.reconcile("0.0.0.0:1");
        assert!(manager.initialized());
        assert!(manager.bound().is_none());

        // Switching from a settled setting to a transiently busy valid address leaves the manager
        // unsettled so a retry binds once the port frees.
        let blocker2 = TcpListener::bind("127.0.0.1:0").expect("bind second blocker");
        let addr2 = blocker2
            .local_addr()
            .expect("second blocker addr")
            .to_string();

        manager.reconcile(&addr2);
        assert!(manager.bound().is_none());
        assert!(!manager.initialized());

        drop(blocker2);
        manager.reconcile(&addr2);
        assert_eq!(manager.bound(), Some(addr2.as_str()));
        assert!(manager.initialized());

        manager.shutdown();
    }
}
