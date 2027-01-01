//! Authenticated Smart-HTTP/1.1 server for the Vault-as-Origin Git Organ.

use crate::git_organ::admission::{
    DoorHookOutcome, DoorHookSession, GitAccessPolicy, PushAdmissionHook, RealizedRefUpdate,
    RefPolicy, UploadPackDenial, UploadPackScope, filter_ref_advertisement, install_door_hooks_dir,
    realized_updates,
};
use crate::git_organ::backend::{
    BackendMode, BackendRequest, CgiResponseHead, DEFAULT_BACKEND_TIMEOUT, DEFAULT_MAX_BODY_BYTES,
    MAX_BUFFERED_RESPONSE_BYTES, decode_gzip, default_status_reason, is_valid_header_name,
    run_http_backend_buffered, run_http_backend_streaming, validate_repo_name,
};
use crate::git_organ::{GitOrganError, PrivateTempDir, SecretScanPolicy};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Hard ceiling (64 KiB) on incoming HTTP/1.1 request headers.
pub const HTTP_HEADER_MAX_BYTES: usize = 64 * 1024;

/// Maximum length of a single chunked transfer-encoding size line.
const MAX_CHUNK_LINE_BYTES: usize = 4096;

/// Maximum total bytes accepted for HTTP chunked trailers.
const MAX_TRAILER_BYTES: usize = 16 * 1024;

/// Default bounded worker thread count.
const DEFAULT_MAX_WORKERS: usize = 8;

/// Default per-connection socket read/write timeout.
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Registration entry for a vault-managed bare Git repository.
#[derive(Debug, Clone)]
pub struct RepoRegistration {
    pub bare_dir: PathBuf,
    pub read_only: bool,
    pub ref_policy: RefPolicy,
    pub secret_scan: SecretScanPolicy,
}

impl RepoRegistration {
    pub fn writable(bare_dir: impl Into<PathBuf>) -> Self {
        Self {
            bare_dir: bare_dir.into(),
            read_only: false,
            ref_policy: RefPolicy::Standard,
            secret_scan: SecretScanPolicy::Enforce,
        }
    }

    pub fn read_only(bare_dir: impl Into<PathBuf>) -> Self {
        Self {
            bare_dir: bare_dir.into(),
            read_only: true,
            ref_policy: RefPolicy::Standard,
            secret_scan: SecretScanPolicy::Enforce,
        }
    }

    pub fn with_secret_scan(mut self, policy: SecretScanPolicy) -> Self {
        self.secret_scan = policy;
        self
    }

    pub fn with_ref_policy(mut self, ref_policy: RefPolicy) -> Self {
        self.ref_policy = ref_policy;
        self
    }
}

/// Verified push audit entry recorded only after `git-receive-pack` exits `0`
/// and post-exchange ref state is confirmed via [`realized_updates`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushAuditRecord {
    pub repo_name: String,
    pub principal: String,
    pub updates: Vec<RealizedRefUpdate>,
}

/// Callback invoked whenever verified push updates land in a bare repository.
pub type PushAuditCallback = Arc<dyn Fn(&PushAuditRecord) + Send + Sync>;

/// Configuration for [`GitOrganServer`].
pub struct GitOrganConfig {
    pub repos: BTreeMap<String, RepoRegistration>,
    pub policy: GitAccessPolicy,
    pub max_body_bytes: usize,
    pub max_workers: usize,
    pub request_timeout: Duration,
    pub backend_timeout: Duration,
    pub admission_hook: Option<Arc<dyn PushAdmissionHook>>,
    pub on_push_realized: Option<PushAuditCallback>,
}

impl Default for GitOrganConfig {
    fn default() -> Self {
        Self {
            repos: BTreeMap::new(),
            policy: GitAccessPolicy::new(),
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            max_workers: DEFAULT_MAX_WORKERS,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            backend_timeout: DEFAULT_BACKEND_TIMEOUT,
            admission_hook: None,
            on_push_realized: None,
        }
    }
}

impl GitOrganConfig {
    pub fn new(policy: GitAccessPolicy) -> Self {
        Self {
            policy,
            ..Self::default()
        }
    }

    pub fn register_repo(
        &mut self,
        name: impl AsRef<str>,
        registration: RepoRegistration,
    ) -> Result<(), GitOrganError> {
        let canonical = validate_repo_name(name.as_ref())?;
        if self.repos.contains_key(&canonical) {
            return Err(GitOrganError::DuplicateRepo(canonical));
        }
        self.repos.insert(canonical, registration);
        Ok(())
    }
}

struct ServerState {
    repos: BTreeMap<String, RepoRegistration>,
    policy: GitAccessPolicy,
    max_body_bytes: usize,
    request_timeout: Duration,
    backend_timeout: Duration,
    admission_hook: Option<Arc<dyn PushAdmissionHook>>,
    on_push_realized: Option<PushAuditCallback>,
    hooks_dir: PathBuf,
    push_audit_log: Mutex<Vec<PushAuditRecord>>,
    spawn_count: AtomicU64,
}

struct ConnectionQueue {
    state: Mutex<(VecDeque<TcpStream>, bool)>,
    notify: Condvar,
    max_pending: usize,
}

impl ConnectionQueue {
    fn new(max_pending: usize) -> Self {
        Self {
            state: Mutex::new((VecDeque::new(), false)),
            notify: Condvar::new(),
            max_pending,
        }
    }

    fn push(&self, stream: TcpStream) -> Result<(), TcpStream> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.1 || guard.0.len() >= self.max_pending {
            return Err(stream);
        }
        guard.0.push_back(stream);
        self.notify.notify_one();
        Ok(())
    }

    fn pop(&self) -> Option<TcpStream> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(stream) = guard.0.pop_front() {
                return Some(stream);
            }
            if guard.1 {
                return None;
            }
            guard = self.notify.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn close(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.1 = true;
        guard.0.clear();
        self.notify.notify_all();
    }
}

/// Live authenticated Smart-HTTP Git Organ server backed by a bounded worker
/// thread pool with deterministic [`GitOrganServer::shutdown`] and `Drop` cleanup.
pub struct GitOrganServer {
    local_addr: SocketAddr,
    state: Arc<ServerState>,
    shutdown_flag: Arc<AtomicBool>,
    queue: Arc<ConnectionQueue>,
    accept_handle: Option<JoinHandle<()>>,
    worker_handles: Vec<JoinHandle<()>>,
    _runtime_dir: PrivateTempDir,
    stopped: AtomicBool,
}

impl GitOrganServer {
    /// Binds a `TcpListener` at `addr` and starts serving Smart-HTTP requests.
    pub fn bind<A: ToSocketAddrs>(addr: A, config: GitOrganConfig) -> Result<Self, GitOrganError> {
        let listener = TcpListener::bind(addr)?;
        Self::from_listener(listener, config)
    }

    /// Starts serving Smart-HTTP requests on an already-bound `TcpListener`.
    pub fn from_listener(
        listener: TcpListener,
        config: GitOrganConfig,
    ) -> Result<Self, GitOrganError> {
        let local_addr = listener.local_addr()?;

        let mut normalized_repos = BTreeMap::new();
        for (raw_name, reg) in config.repos {
            let canonical = validate_repo_name(&raw_name)?;
            if normalized_repos.contains_key(&canonical) {
                return Err(GitOrganError::DuplicateRepo(canonical));
            }
            if !reg.bare_dir.is_dir() {
                return Err(GitOrganError::InvalidConfig(format!(
                    "registered bare repo directory does not exist: {}",
                    reg.bare_dir.display()
                )));
            }
            let canon_dir = fs::canonicalize(&reg.bare_dir)?;
            normalized_repos.insert(
                canonical,
                RepoRegistration {
                    bare_dir: canon_dir,
                    ..reg
                },
            );
        }

        let max_workers = config.max_workers.clamp(1, 64);
        let runtime_dir = PrivateTempDir::create("ogit-srv")?;
        let hooks_dir = install_door_hooks_dir(runtime_dir.path())?;

        let state = Arc::new(ServerState {
            repos: normalized_repos,
            policy: config.policy,
            max_body_bytes: config.max_body_bytes,
            request_timeout: config.request_timeout,
            backend_timeout: config.backend_timeout,
            admission_hook: config.admission_hook,
            on_push_realized: config.on_push_realized,
            hooks_dir,
            push_audit_log: Mutex::new(Vec::new()),
            spawn_count: AtomicU64::new(0),
        });

        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(ConnectionQueue::new(max_workers * 4));

        let mut worker_handles = Vec::with_capacity(max_workers);
        for idx in 0..max_workers {
            let q = Arc::clone(&queue);
            let st = Arc::clone(&state);
            let handle = thread::Builder::new()
                .name(format!("git-organ-w{idx}"))
                .spawn(move || {
                    while let Some(stream) = q.pop() {
                        handle_connection(stream, &st);
                    }
                })?;
            worker_handles.push(handle);
        }

        let accept_flag = Arc::clone(&shutdown_flag);
        let accept_queue = Arc::clone(&queue);
        let accept_handle = thread::Builder::new()
            .name("git-organ-accept".to_string())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if accept_flag.load(Ordering::Acquire) {
                        break;
                    }
                    let stream = match incoming {
                        Ok(s) => s,
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    if accept_flag.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(mut rejected) = accept_queue.push(stream) {
                        let _ = write_simple_response(
                            &mut rejected,
                            503,
                            "Service Unavailable",
                            &[],
                            "server overloaded\n",
                        );
                    }
                }
            })?;

        Ok(Self {
            local_addr,
            state,
            shutdown_flag,
            queue,
            accept_handle: Some(accept_handle),
            worker_handles,
            _runtime_dir: runtime_dir,
            stopped: AtomicBool::new(false),
        })
    }

    /// Returns the bound local socket address.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Returns the Smart-HTTP URL for a registered repository (`http://<addr>/<repo>.git`).
    pub fn repo_url(&self, repo_name: &str) -> Result<String, GitOrganError> {
        let canonical = validate_repo_name(repo_name)?;
        Ok(format!("http://{}/{canonical}.git", self.local_addr))
    }

    /// Returns a snapshot of all verified push audit records recorded so far.
    pub fn push_audit_log(&self) -> Vec<PushAuditRecord> {
        self.state
            .push_audit_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Returns the number of times `git http-backend` has been spawned.
    pub fn spawn_count(&self) -> u64 {
        self.state.spawn_count.load(Ordering::Acquire)
    }

    /// Stops accepting connections, joins all worker threads, and cleans up resources.
    pub fn shutdown(&mut self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        self.shutdown_flag.store(true, Ordering::Release);
        let wake_addr = wake_socket_addr(self.local_addr);
        let _ = TcpStream::connect_timeout(&wake_addr, Duration::from_millis(200));

        if let Some(handle) = self.accept_handle.take() {
            let _ = handle.join();
        }
        self.queue.close();
        for handle in self.worker_handles.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for GitOrganServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn wake_socket_addr(addr: SocketAddr) -> SocketAddr {
    match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port())
        }
        IpAddr::V6(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), addr.port())
        }
        _ => addr,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HttpMethod {
    Get,
    Post,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyFraming {
    None,
    ContentLength(usize),
    Chunked,
}

#[derive(Debug)]
struct ParsedHttpRequestHead {
    method: HttpMethod,
    target: String,
    authorization: Option<String>,
    content_type: Option<String>,
    content_encoding: Option<String>,
    expect_100_continue: bool,
    framing: BodyFraming,
}

enum HeadParseFailure {
    BadRequest(&'static str),
    MethodNotAllowed,
    PayloadTooLarge,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GitRoute {
    InfoRefsUploadPack { repo_name: String },
    InfoRefsReceivePack { repo_name: String },
    PostUploadPack { repo_name: String },
    PostReceivePack { repo_name: String },
}

fn handle_connection(stream: TcpStream, state: &ServerState) {
    let remote_addr = stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "0.0.0.0".to_string());
    let _ = stream.set_read_timeout(Some(state.request_timeout));
    let _ = stream.set_write_timeout(Some(state.request_timeout));

    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);

    let head = match read_http_request_head(&mut reader, state.max_body_bytes) {
        Ok(h) => h,
        Err(HeadParseFailure::Closed) => return,
        Err(HeadParseFailure::BadRequest(msg)) => {
            let _ = write_simple_response(&mut writer, 400, "Bad Request", &[], msg);
            return;
        }
        Err(HeadParseFailure::MethodNotAllowed) => {
            let _ = write_simple_response(
                &mut writer,
                405,
                "Method Not Allowed",
                &[("Allow", "GET, POST")],
                "method not allowed\n",
            );
            return;
        }
        Err(HeadParseFailure::PayloadTooLarge) => {
            let _ = write_simple_response(
                &mut writer,
                413,
                "Payload Too Large",
                &[],
                "request body exceeds maximum size\n",
            );
            return;
        }
    };

    let route = match parse_route(head.method, &head.target, &state.repos) {
        Ok(r) => r,
        Err((code, reason, extra_headers, msg)) => {
            let _ = write_simple_response(&mut writer, code, reason, extra_headers, msg);
            return;
        }
    };

    let (repo_name, is_write_service) = match &route {
        GitRoute::InfoRefsUploadPack { repo_name } | GitRoute::PostUploadPack { repo_name } => {
            (repo_name.as_str(), false)
        }
        GitRoute::InfoRefsReceivePack { repo_name } | GitRoute::PostReceivePack { repo_name } => {
            (repo_name.as_str(), true)
        }
    };

    let Some(repo) = state.repos.get(repo_name) else {
        let _ = write_simple_response(&mut writer, 404, "Not Found", &[], "repository not found\n");
        return;
    };

    let Some(caller) = state
        .policy
        .authenticate(repo_name, head.authorization.as_deref())
    else {
        let _ = write_simple_response(
            &mut writer,
            401,
            "Unauthorized",
            &[("WWW-Authenticate", "Basic realm=\"oneiron-git\"")],
            "authentication required\n",
        );
        return;
    };

    if is_write_service {
        if repo.read_only || !caller.can_push {
            let _ = write_simple_response(
                &mut writer,
                403,
                "Forbidden",
                &[],
                "push is forbidden for this caller or repository\n",
            );
            return;
        }
    } else if !caller.can_read {
        let _ = write_simple_response(
            &mut writer,
            403,
            "Forbidden",
            &[],
            "read access is forbidden for this caller\n",
        );
        return;
    }

    if head.expect_100_continue
        && head.method == HttpMethod::Post
        && writer
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
            .and_then(|()| writer.flush())
            .is_err()
    {
        return;
    }

    let request_body = match read_request_body(&mut reader, head.framing, state.max_body_bytes) {
        Ok(b) => b,
        Err(GitOrganError::HttpBodyTooLarge { .. }) => {
            let _ = write_simple_response(
                &mut writer,
                413,
                "Payload Too Large",
                &[],
                "request body exceeds maximum size\n",
            );
            return;
        }
        Err(_) => {
            let _ = write_simple_response(
                &mut writer,
                400,
                "Bad Request",
                &[],
                "malformed request body\n",
            );
            return;
        }
    };

    match route {
        GitRoute::InfoRefsUploadPack { .. } | GitRoute::PostUploadPack { .. } => {
            serve_upload_pack(
                state,
                repo,
                &caller,
                &head,
                request_body,
                &remote_addr,
                &mut writer,
            );
        }
        GitRoute::InfoRefsReceivePack { .. } => {
            serve_info_refs(
                state,
                repo,
                &caller,
                &remote_addr,
                "service=git-receive-pack",
                BackendMode::ReceivePackAdvertisement,
                &mut writer,
            );
        }
        GitRoute::PostReceivePack { ref repo_name } => {
            serve_receive_pack(
                state,
                repo,
                repo_name,
                &caller,
                &head,
                &request_body,
                &remote_addr,
                &mut writer,
            );
        }
    }
}

fn decode_upload_body(
    state: &ServerState,
    encoding: Option<&str>,
    body: Vec<u8>,
) -> Result<Vec<u8>, u16> {
    let encoding = encoding.unwrap_or("identity");
    if encoding.eq_ignore_ascii_case("identity") {
        return Ok(body);
    }
    if !encoding.eq_ignore_ascii_case("gzip") && !encoding.eq_ignore_ascii_case("x-gzip") {
        return Err(415);
    }
    decode_gzip(&body, state.max_body_bytes, state.backend_timeout).map_err(|err| match err {
        GitOrganError::HttpBodyTooLarge { .. } => 413,
        GitOrganError::MalformedHttp(_) => 400,
        GitOrganError::Timeout(_) => 504,
        _ => 502,
    })
}

fn serve_upload_pack(
    state: &ServerState,
    repo: &RepoRegistration,
    caller: &crate::git_organ::GitCaller,
    head: &ParsedHttpRequestHead,
    request_body: Vec<u8>,
    remote_addr: &str,
    writer: &mut TcpStream,
) {
    let decoded = if head.method == HttpMethod::Post {
        match decode_upload_body(state, head.content_encoding.as_deref(), request_body) {
            Ok(body) => body,
            Err(code) => {
                let _ = write_simple_response(
                    writer,
                    code,
                    default_status_reason(code),
                    &[],
                    "upload-pack body rejected\n",
                );
                return;
            }
        }
    } else {
        request_body
    };
    let scope = match UploadPackScope::resolve(&repo.bare_dir, &caller.allowed_refs) {
        Ok(scope) => scope,
        Err(_) => {
            let _ =
                write_simple_response(writer, 502, "Bad Gateway", &[], "cannot resolve git refs\n");
            return;
        }
    };
    if head.method == HttpMethod::Get {
        return serve_info_refs(
            state,
            repo,
            caller,
            remote_addr,
            "service=git-upload-pack",
            scope.mode(),
            writer,
        );
    }

    let upload = match scope.admit(&decoded) {
        Ok(upload) => upload,
        Err(denial) => {
            let code = match denial {
                UploadPackDenial::Malformed => 400,
                UploadPackDenial::Forbidden => 403,
            };
            let _ = write_simple_response(
                writer,
                code,
                default_status_reason(code),
                &[],
                "upload-pack request denied\n",
            );
            return;
        }
    };
    let backend_req = BackendRequest {
        bare_dir: &repo.bare_dir,
        method: "POST",
        endpoint: "git-upload-pack",
        query_string: "",
        content_type: head.content_type.as_deref(),
        content_length: Some(upload.body().len()),
        content_encoding: None,
        remote_user: &caller.principal,
        remote_addr,
        mode: scope.mode(),
    };
    state.spawn_count.fetch_add(1, Ordering::AcqRel);
    let mut wrote_head = false;
    let streamed = run_http_backend_streaming(
        &backend_req,
        upload,
        state.backend_timeout,
        writer,
        |w, cgi_head| {
            wrote_head = true;
            write_cgi_http_head(w, cgi_head, None)
        },
    );
    // A backend that failed before its CGI head has sent the client nothing yet: say so,
    // instead of closing on an empty response. Past the head, the status line is gone.
    if let Err(err) = streamed
        && !wrote_head
    {
        let (code, body) = match err {
            GitOrganError::Timeout(_) => (504, "git backend timed out\n"),
            _ => (502, "git backend error\n"),
        };
        let _ = write_simple_response(writer, code, default_status_reason(code), &[], body);
    }
}

fn serve_info_refs(
    state: &ServerState,
    repo: &RepoRegistration,
    caller: &crate::git_organ::GitCaller,
    remote_addr: &str,
    query_string: &str,
    mode: BackendMode<'_>,
    writer: &mut TcpStream,
) {
    state.spawn_count.fetch_add(1, Ordering::AcqRel);
    let backend_req = BackendRequest {
        bare_dir: &repo.bare_dir,
        method: "GET",
        endpoint: "info/refs",
        query_string,
        content_type: None,
        content_length: None,
        content_encoding: None,
        remote_user: &caller.principal,
        remote_addr,
        mode,
    };

    let resp = match run_http_backend_buffered(
        &backend_req,
        &[],
        state.backend_timeout,
        MAX_BUFFERED_RESPONSE_BYTES,
    ) {
        Ok(r) => r,
        Err(GitOrganError::Timeout(_)) => {
            let _ = write_simple_response(
                writer,
                504,
                "Gateway Timeout",
                &[],
                "git backend timed out\n",
            );
            return;
        }
        Err(_) => {
            let _ = write_simple_response(writer, 502, "Bad Gateway", &[], "git backend error\n");
            return;
        }
    };

    let body = if resp.head.status_code == 200 {
        match filter_ref_advertisement(&resp.body, &caller.allowed_refs) {
            Ok(filtered) => filtered,
            Err(_) => {
                let _ = write_simple_response(
                    writer,
                    502,
                    "Bad Gateway",
                    &[],
                    "failed to filter git ref advertisement\n",
                );
                return;
            }
        }
    } else {
        let _ = &resp.stderr;
        resp.body
    };

    if write_cgi_http_head(writer, &resp.head, Some(body.len())).is_ok() {
        let _ = writer.write_all(&body);
        let _ = writer.flush();
    }
}

#[allow(clippy::too_many_arguments)]
fn serve_receive_pack(
    state: &ServerState,
    repo: &RepoRegistration,
    repo_name: &str,
    caller: &crate::git_organ::GitCaller,
    head: &ParsedHttpRequestHead,
    request_body: &[u8],
    remote_addr: &str,
    writer: &mut TcpStream,
) {
    let door_session = match DoorHookSession::start(
        repo.bare_dir.clone(),
        repo_name.to_string(),
        caller.clone(),
        repo.ref_policy.clone(),
        repo.secret_scan,
        state.admission_hook.clone(),
    ) {
        Ok(s) => s,
        Err(_) => {
            let _ = write_simple_response(
                writer,
                500,
                "Internal Server Error",
                &[],
                "failed to initialize push admission door\n",
            );
            return;
        }
    };

    state.spawn_count.fetch_add(1, Ordering::AcqRel);
    let backend_req = BackendRequest {
        bare_dir: &repo.bare_dir,
        method: "POST",
        endpoint: "git-receive-pack",
        query_string: "",
        content_type: head.content_type.as_deref(),
        content_length: Some(request_body.len()),
        content_encoding: head.content_encoding.as_deref(),
        remote_user: &caller.principal,
        remote_addr,
        mode: BackendMode::WritableReceivePack {
            hooks_dir: &state.hooks_dir,
            door_sock: door_session.sock_path(),
            door_token: door_session.token(),
        },
    };

    let backend_result = run_http_backend_buffered(
        &backend_req,
        request_body,
        state.backend_timeout,
        MAX_BUFFERED_RESPONSE_BYTES,
    );
    let door_outcome = door_session.finish();

    let resp = match backend_result {
        Ok(r) => r,
        Err(GitOrganError::Timeout(_)) => {
            let _ = write_simple_response(
                writer,
                504,
                "Gateway Timeout",
                &[],
                "git receive-pack timed out\n",
            );
            return;
        }
        Err(_) => {
            let _ =
                write_simple_response(writer, 502, "Bad Gateway", &[], "git receive-pack failed\n");
            return;
        }
    };

    let _ = &resp.stderr;
    if resp.status.success()
        && let DoorHookOutcome::Admitted(proposed) = door_outcome
        && !proposed.is_empty()
        && let Ok(realized) = realized_updates(&repo.bare_dir, &proposed)
        && !realized.is_empty()
    {
        let record = PushAuditRecord {
            repo_name: repo_name.to_string(),
            principal: caller.principal.clone(),
            updates: realized,
        };
        {
            let mut log = state
                .push_audit_log
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            log.push(record.clone());
        }
        if let Some(cb) = &state.on_push_realized {
            cb(&record);
        }
    }

    if write_cgi_http_head(writer, &resp.head, Some(resp.body.len())).is_ok() {
        let _ = writer.write_all(&resp.body);
        let _ = writer.flush();
    }
}

fn read_http_request_head<R: BufRead>(
    reader: &mut R,
    max_body_bytes: usize,
) -> Result<ParsedHttpRequestHead, HeadParseFailure> {
    let mut header_bytes = Vec::new();
    let mut line_buf = Vec::new();
    loop {
        line_buf.clear();
        let remaining = HTTP_HEADER_MAX_BYTES.saturating_sub(header_bytes.len());
        if remaining == 0 {
            return Err(HeadParseFailure::BadRequest("HTTP headers exceed 64 KiB\n"));
        }
        let n = read_line_bounded(reader, remaining, &mut line_buf).map_err(|e| match e {
            LineReadError::TooLong => HeadParseFailure::BadRequest("HTTP headers exceed 64 KiB\n"),
            LineReadError::Io => HeadParseFailure::Closed,
        })?;
        if n == 0 {
            if header_bytes.is_empty() {
                return Err(HeadParseFailure::Closed);
            }
            return Err(HeadParseFailure::BadRequest(
                "unexpected EOF in HTTP headers\n",
            ));
        }
        header_bytes.extend_from_slice(&line_buf);
        if line_buf == b"\r\n" || line_buf == b"\n" {
            break;
        }
    }

    let text = std::str::from_utf8(&header_bytes)
        .map_err(|_| HeadParseFailure::BadRequest("HTTP headers are not UTF-8\n"))?;
    let mut lines = text.split('\n');
    let first_raw = lines
        .next()
        .ok_or(HeadParseFailure::BadRequest("missing HTTP request line\n"))?;
    let request_line = first_raw.strip_suffix('\r').unwrap_or(first_raw);

    let mut rl_parts = request_line.split(' ');
    let (Some(method_str), Some(target), Some(version), None) = (
        rl_parts.next(),
        rl_parts.next(),
        rl_parts.next(),
        rl_parts.next(),
    ) else {
        return Err(HeadParseFailure::BadRequest(
            "malformed HTTP request line\n",
        ));
    };

    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(HeadParseFailure::BadRequest("unsupported HTTP version\n"));
    }
    if !is_valid_header_name(method_str) {
        return Err(HeadParseFailure::BadRequest("malformed HTTP method\n"));
    }
    let method = match method_str {
        "GET" => HttpMethod::Get,
        "POST" => HttpMethod::Post,
        _ => return Err(HeadParseFailure::MethodNotAllowed),
    };

    if !target.starts_with('/') || target.bytes().any(|b| b < 0x21 || b == 0x7f) {
        return Err(HeadParseFailure::BadRequest(
            "malformed HTTP request target\n",
        ));
    }

    let mut authorization: Option<String> = None;
    let mut content_type: Option<String> = None;
    let mut content_encoding: Option<String> = None;
    let mut expect_100_continue = false;
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;

    for raw_line in lines {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            break;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            return Err(HeadParseFailure::BadRequest("obs-fold header rejected\n"));
        }
        let Some((name_raw, val_raw)) = line.split_once(':') else {
            return Err(HeadParseFailure::BadRequest("malformed HTTP header line\n"));
        };
        if !is_valid_header_name(name_raw) {
            return Err(HeadParseFailure::BadRequest("invalid HTTP header name\n"));
        }
        let val = val_raw.trim();
        if val.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n') {
            return Err(HeadParseFailure::BadRequest("invalid HTTP header value\n"));
        }

        if name_raw.eq_ignore_ascii_case("authorization") {
            if authorization.is_some() {
                return Err(HeadParseFailure::BadRequest(
                    "duplicate Authorization header\n",
                ));
            }
            authorization = Some(val.to_string());
        } else if name_raw.eq_ignore_ascii_case("content-type") {
            content_type = Some(val.to_string());
        } else if name_raw.eq_ignore_ascii_case("content-encoding") {
            // Multiple fields are one coding list, never a last-value override.
            if let Some(encodings) = &mut content_encoding {
                encodings.push(',');
                encodings.push_str(val);
            } else {
                content_encoding = Some(val.to_string());
            }
        } else if name_raw.eq_ignore_ascii_case("expect") {
            expect_100_continue |= val.eq_ignore_ascii_case("100-continue");
        } else if name_raw.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(HeadParseFailure::BadRequest(
                    "duplicate Content-Length header\n",
                ));
            }
            if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HeadParseFailure::BadRequest(
                    "invalid Content-Length header\n",
                ));
            }
            let parsed: usize = val.parse().map_err(|_| HeadParseFailure::PayloadTooLarge)?;
            if parsed > max_body_bytes {
                return Err(HeadParseFailure::PayloadTooLarge);
            }
            content_length = Some(parsed);
        } else if name_raw.eq_ignore_ascii_case("transfer-encoding") {
            if is_chunked {
                return Err(HeadParseFailure::BadRequest(
                    "duplicate Transfer-Encoding header\n",
                ));
            }
            if !val.eq_ignore_ascii_case("chunked") {
                return Err(HeadParseFailure::BadRequest(
                    "unsupported Transfer-Encoding\n",
                ));
            }
            is_chunked = true;
        }
        // Intentionally ignore Git-Protocol, Remote-User, and all other untrusted headers.
    }

    if is_chunked && content_length.is_some() {
        return Err(HeadParseFailure::BadRequest(
            "conflicting Transfer-Encoding and Content-Length\n",
        ));
    }

    let framing = if is_chunked {
        BodyFraming::Chunked
    } else if let Some(len) = content_length {
        BodyFraming::ContentLength(len)
    } else {
        BodyFraming::None
    };

    Ok(ParsedHttpRequestHead {
        method,
        target: target.to_string(),
        authorization,
        content_type,
        content_encoding,
        expect_100_continue,
        framing,
    })
}

fn parse_route(
    method: HttpMethod,
    target: &str,
    repos: &BTreeMap<String, RepoRegistration>,
) -> Result<
    GitRoute,
    (
        u16,
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static str,
    ),
> {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };

    if path.contains("..") || path.contains("//") || path.contains('\\') || path.contains('%') {
        return Err((400, "Bad Request", &[], "invalid request path\n"));
    }

    let trimmed = path.strip_prefix('/').unwrap_or(path);
    let segments: Vec<&str> = trimmed.split('/').collect();

    match segments.as_slice() {
        [repo_seg, "info", "refs"] => {
            let repo_name = validate_repo_name(repo_seg)
                .map_err(|_| (400, "Bad Request", &[][..], "invalid repository name\n"))?;
            if method != HttpMethod::Get {
                return Err((
                    405,
                    "Method Not Allowed",
                    &[("Allow", "GET")],
                    "GET required for info/refs\n",
                ));
            }
            if !repos.contains_key(&repo_name) {
                return Err((404, "Not Found", &[], "repository not found\n"));
            }
            match query {
                Some("service=git-upload-pack") => Ok(GitRoute::InfoRefsUploadPack { repo_name }),
                Some("service=git-receive-pack") => Ok(GitRoute::InfoRefsReceivePack { repo_name }),
                _ => Err((
                    403,
                    "Forbidden",
                    &[],
                    "dumb HTTP or unsupported service is forbidden\n",
                )),
            }
        }
        [repo_seg, "git-upload-pack"] => {
            let repo_name = validate_repo_name(repo_seg)
                .map_err(|_| (400, "Bad Request", &[][..], "invalid repository name\n"))?;
            if method != HttpMethod::Post {
                return Err((
                    405,
                    "Method Not Allowed",
                    &[("Allow", "POST")],
                    "POST required for git-upload-pack\n",
                ));
            }
            if !repos.contains_key(&repo_name) {
                return Err((404, "Not Found", &[], "repository not found\n"));
            }
            Ok(GitRoute::PostUploadPack { repo_name })
        }
        [repo_seg, "git-receive-pack"] => {
            let repo_name = validate_repo_name(repo_seg)
                .map_err(|_| (400, "Bad Request", &[][..], "invalid repository name\n"))?;
            if method != HttpMethod::Post {
                return Err((
                    405,
                    "Method Not Allowed",
                    &[("Allow", "POST")],
                    "POST required for git-receive-pack\n",
                ));
            }
            if !repos.contains_key(&repo_name) {
                return Err((404, "Not Found", &[], "repository not found\n"));
            }
            Ok(GitRoute::PostReceivePack { repo_name })
        }
        [repo_seg, rest @ ..] if !rest.is_empty() => {
            let repo_name = validate_repo_name(repo_seg)
                .map_err(|_| (400, "Bad Request", &[][..], "invalid repository name\n"))?;
            if (rest.len() >= 2 && rest[rest.len() - 2] == "info" && rest[rest.len() - 1] == "refs")
                || matches!(
                    rest.last().copied(),
                    Some("git-upload-pack" | "git-receive-pack")
                )
            {
                return Err((
                    400,
                    "Bad Request",
                    &[],
                    "invalid multi-segment repository name\n",
                ));
            }
            if repos.contains_key(&repo_name) {
                Err((403, "Forbidden", &[], "dumb HTTP endpoint is forbidden\n"))
            } else {
                Err((404, "Not Found", &[], "repository not found\n"))
            }
        }
        _ => Err((400, "Bad Request", &[], "invalid git HTTP route\n")),
    }
}

fn read_request_body<R: BufRead>(
    reader: &mut R,
    framing: BodyFraming,
    max_body_bytes: usize,
) -> Result<Vec<u8>, GitOrganError> {
    match framing {
        BodyFraming::None => Ok(Vec::new()),
        BodyFraming::ContentLength(len) => read_exact_bounded(reader, len, max_body_bytes),
        BodyFraming::Chunked => decode_chunked_body(reader, max_body_bytes),
    }
}

fn read_exact_bounded<R: Read>(
    reader: &mut R,
    expected: usize,
    max_bytes: usize,
) -> Result<Vec<u8>, GitOrganError> {
    if expected > max_bytes {
        return Err(GitOrganError::HttpBodyTooLarge { limit: max_bytes });
    }
    let mut out = Vec::with_capacity(expected.min(64 * 1024));
    let mut remaining = expected;
    let mut buf = [0u8; 16 * 1024];
    while remaining > 0 {
        let to_read = remaining.min(buf.len());
        let n = reader.read(&mut buf[..to_read])?;
        if n == 0 {
            return Err(GitOrganError::MalformedHttp(
                "unexpected EOF while reading HTTP request body".to_string(),
            ));
        }
        out.extend_from_slice(&buf[..n]);
        remaining -= n;
    }
    Ok(out)
}

/// Decodes an HTTP/1.1 `Transfer-Encoding: chunked` body enforcing `max_bytes`.
pub fn decode_chunked_body<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Vec<u8>, GitOrganError> {
    let mut decoded = Vec::new();
    let mut line = Vec::new();

    loop {
        line.clear();
        let n =
            read_line_bounded(reader, MAX_CHUNK_LINE_BYTES, &mut line).map_err(|e| match e {
                LineReadError::TooLong => {
                    GitOrganError::MalformedHttp("chunk size line exceeds limit".to_string())
                }
                LineReadError::Io => {
                    GitOrganError::MalformedHttp("I/O error reading chunk size line".to_string())
                }
            })?;
        if n == 0 {
            return Err(GitOrganError::MalformedHttp(
                "unexpected EOF in chunked body".to_string(),
            ));
        }
        let Some(trimmed) = line.strip_suffix(b"\r\n") else {
            return Err(GitOrganError::MalformedHttp(
                "chunk size line missing CRLF terminator".to_string(),
            ));
        };
        let line_str = std::str::from_utf8(trimmed)
            .map_err(|_| GitOrganError::MalformedHttp("non-UTF-8 chunk size line".to_string()))?;
        let size_hex = line_str.split(';').next().unwrap_or("").trim();
        if size_hex.is_empty() || !size_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(GitOrganError::MalformedHttp(format!(
                "invalid chunk size: {size_hex:?}"
            )));
        }
        let chunk_size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| GitOrganError::HttpBodyTooLarge { limit: max_bytes })?;

        if chunk_size == 0 {
            let mut trailer_total = 0usize;
            loop {
                line.clear();
                let rem = MAX_TRAILER_BYTES.saturating_sub(trailer_total);
                if rem == 0 {
                    return Err(GitOrganError::MalformedHttp(
                        "chunked trailers exceed limit".to_string(),
                    ));
                }
                let tn = read_line_bounded(reader, rem, &mut line).map_err(|_| {
                    GitOrganError::MalformedHttp("invalid chunked trailer".to_string())
                })?;
                if tn == 0 {
                    return Err(GitOrganError::MalformedHttp(
                        "unexpected EOF in chunked trailers".to_string(),
                    ));
                }
                trailer_total += tn;
                if line == b"\r\n" {
                    return Ok(decoded);
                }
                if !line.ends_with(b"\r\n") {
                    return Err(GitOrganError::MalformedHttp(
                        "chunked trailer missing CRLF".to_string(),
                    ));
                }
            }
        }

        let new_total = decoded
            .len()
            .checked_add(chunk_size)
            .ok_or(GitOrganError::HttpBodyTooLarge { limit: max_bytes })?;
        if new_total > max_bytes {
            return Err(GitOrganError::HttpBodyTooLarge { limit: max_bytes });
        }

        let mut remaining = chunk_size;
        let mut buf = [0u8; 16 * 1024];
        while remaining > 0 {
            let to_read = remaining.min(buf.len());
            let r = reader.read(&mut buf[..to_read])?;
            if r == 0 {
                return Err(GitOrganError::MalformedHttp(
                    "unexpected EOF inside chunk data".to_string(),
                ));
            }
            decoded.extend_from_slice(&buf[..r]);
            remaining -= r;
        }

        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).map_err(|_| {
            GitOrganError::MalformedHttp("unexpected EOF waiting for chunk CRLF".to_string())
        })?;
        if crlf != *b"\r\n" {
            return Err(GitOrganError::MalformedHttp(
                "missing CRLF after chunk data".to_string(),
            ));
        }
    }
}

enum LineReadError {
    TooLong,
    Io,
}

fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<usize, LineReadError> {
    let mut total = 0usize;
    loop {
        let available = match reader.fill_buf() {
            Ok(buf) => buf,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(LineReadError::Io),
        };
        if available.is_empty() {
            return Ok(total);
        }
        if let Some(nl_pos) = available.iter().position(|&b| b == b'\n') {
            let take = nl_pos + 1;
            if total + take > max_bytes {
                return Err(LineReadError::TooLong);
            }
            out.extend_from_slice(&available[..take]);
            reader.consume(take);
            return Ok(total + take);
        }
        let take = available.len();
        if total + take > max_bytes {
            return Err(LineReadError::TooLong);
        }
        out.extend_from_slice(available);
        reader.consume(take);
        total += take;
    }
}

fn write_cgi_http_head<W: Write>(
    writer: &mut W,
    head: &CgiResponseHead,
    override_content_length: Option<usize>,
) -> io::Result<()> {
    let reason = if head.status_reason.is_empty() {
        default_status_reason(head.status_code)
    } else {
        head.status_reason.as_str()
    };
    write!(
        writer,
        "HTTP/1.1 {} {}\r\nConnection: close\r\n",
        head.status_code, reason
    )?;
    for (name, value) in &head.headers {
        if name.eq_ignore_ascii_case("connection") || name.eq_ignore_ascii_case("transfer-encoding")
        {
            continue;
        }
        if override_content_length.is_some() && name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        write!(writer, "{name}: {value}\r\n")?;
    }
    if let Some(len) = override_content_length {
        write!(writer, "Content-Length: {len}\r\n")?;
    }
    writer.write_all(b"\r\n")?;
    writer.flush()
}

fn write_simple_response(
    writer: &mut TcpStream,
    code: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> io::Result<()> {
    write!(
        writer,
        "HTTP/1.1 {code} {reason}\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n",
        body.len()
    )?;
    for (name, value) in extra_headers {
        write!(writer, "{name}: {value}\r\n")?;
    }
    writer.write_all(b"\r\n")?;
    writer.write_all(body.as_bytes())?;
    writer.flush()
}
