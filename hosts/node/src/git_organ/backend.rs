//! Strict repository-name validation, closed-environment `git http-backend`
//! invocation, streaming CGI header parsing, and zombie-free child process
//! management.

use crate::git_organ::admission::AdmittedUpload;
use crate::git_organ::{GitOrganError, PrivateTempDir};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Hard ceiling (64 KiB) on the CGI response header block from `git http-backend`.
pub const CGI_HEADER_MAX_BYTES: usize = 64 * 1024;

/// Default maximum HTTP request body size (64 MiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

/// Default timeout for a `git http-backend` child exchange.
pub const DEFAULT_BACKEND_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum stderr bytes retained from a `git` child process.
const MAX_STDERR_CAPTURE: usize = 64 * 1024;

/// Maximum buffered response bytes for `info/refs` and `git-receive-pack`.
pub(crate) const MAX_BUFFERED_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

/// Pinned `-c` overrides disable background, fsmonitor, and GPG side effects,
/// disallow unadvertised upload-pack wants, and check incoming objects on receive
/// and fetch. Receive checks the pack before `pre-receive` and its secret scan.
/// Promote Git's dot-entry warnings and informational `.gitmodules` parse failures
/// to errors on both paths.
pub const PINNED_GIT_CONFIG_ARGS: &[&str] = &[
    "receive.autogc=false",
    "receive.fsckObjects=true",
    "fetch.fsckObjects=true",
    "receive.fsck.hasDot=error",
    "receive.fsck.hasDotdot=error",
    "receive.fsck.hasDotgit=error",
    "receive.fsck.gitmodulesParse=error",
    "fetch.fsck.hasDot=error",
    "fetch.fsck.hasDotdot=error",
    "fetch.fsck.hasDotgit=error",
    "fetch.fsck.gitmodulesParse=error",
    "gc.auto=0",
    "maintenance.auto=false",
    "core.fsmonitor=false",
    "gpg.program=false",
    "gpg.ssh.program=false",
    "gpg.x509.program=false",
    "uploadpack.allowTipSHA1InWant=false",
    "uploadpack.allowReachableSHA1InWant=false",
    "uploadpack.allowAnySHA1InWant=false",
];

/// Validates a repository path segment and returns its canonical bare-repo key
/// (with an optional single trailing `.git` suffix stripped).
///
/// Rules:
/// - `1..=128` ASCII bytes
/// - Starts with an ASCII alphanumeric character `[A-Za-z0-9]`
/// - Consists strictly of `[A-Za-z0-9._-]`
/// - Contains no `..`, `/`, `\`, or control characters
pub fn validate_repo_name(raw: &str) -> Result<String, GitOrganError> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return Err(GitOrganError::InvalidRepoName(format!(
            "length must be 1..=128 bytes, got {}",
            bytes.len()
        )));
    }
    if !bytes[0].is_ascii_alphanumeric() {
        return Err(GitOrganError::InvalidRepoName(
            "repository name must start with an ASCII alphanumeric character".to_string(),
        ));
    }
    if raw.contains("..") {
        return Err(GitOrganError::InvalidRepoName(
            "repository name must not contain '..'".to_string(),
        ));
    }
    if !bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(GitOrganError::InvalidRepoName(
            "repository name contains disallowed characters".to_string(),
        ));
    }
    let stripped = raw.strip_suffix(".git").unwrap_or(raw);
    if stripped.is_empty() {
        return Err(GitOrganError::InvalidRepoName(
            "repository name must not be empty".to_string(),
        ));
    }
    Ok(stripped.to_string())
}

/// Execution mode for `git http-backend`.
///
/// Making mode an enum guarantees by construction that door-hook socket/token
/// environment variables and a writable `core.hooksPath` are only ever passed
/// during an authorized writable `git-receive-pack` exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendMode<'a> {
    /// Base read-only configuration.
    ReadOnly,
    /// Caller-scoped `git-upload-pack` (`info/refs` or `POST`): the config file that holds
    /// the caller's `transfer.hideRefs` rules in Git match order.
    UploadPack { hide_refs_config: &'a Path },
    /// `GET /info/refs?service=git-receive-pack` advertisement on a writable repo.
    ReceivePackAdvertisement,
    /// `POST /git-receive-pack` on a writable repo behind the per-exchange door hook.
    WritableReceivePack {
        hooks_dir: &'a Path,
        door_sock: &'a Path,
        door_token: &'a str,
    },
}

/// Typed parameters for constructing a closed-environment `git http-backend` invocation.
#[derive(Debug, Clone)]
pub struct BackendRequest<'a> {
    pub bare_dir: &'a Path,
    pub method: &'a str,
    pub endpoint: &'a str,
    pub query_string: &'a str,
    pub content_type: Option<&'a str>,
    pub content_length: Option<usize>,
    pub content_encoding: Option<&'a str>,
    pub remote_user: &'a str,
    pub remote_addr: &'a str,
    pub mode: BackendMode<'a>,
}

/// Builds the exact pinned-off `git` arguments preceding `http-backend`.
pub fn build_backend_args(mode: &BackendMode<'_>) -> Vec<OsString> {
    let mut args = Vec::with_capacity(PINNED_GIT_CONFIG_ARGS.len() * 2 + 9);
    for setting in PINNED_GIT_CONFIG_ARGS {
        args.push(OsString::from("-c"));
        args.push(OsString::from(setting));
    }
    match mode {
        BackendMode::ReadOnly | BackendMode::UploadPack { .. } => {
            args.push(OsString::from("-c"));
            args.push(OsString::from("http.receivepack=false"));
            args.push(OsString::from("-c"));
            args.push(OsString::from("http.uploadpack=true"));
            args.push(OsString::from("-c"));
            args.push(OsString::from("core.hooksPath=/dev/null"));
        }
        BackendMode::ReceivePackAdvertisement => {
            args.push(OsString::from("-c"));
            args.push(OsString::from("http.receivepack=true"));
            args.push(OsString::from("-c"));
            args.push(OsString::from("http.uploadpack=true"));
            args.push(OsString::from("-c"));
            args.push(OsString::from("core.hooksPath=/dev/null"));
        }
        BackendMode::WritableReceivePack { hooks_dir, .. } => {
            args.push(OsString::from("-c"));
            args.push(OsString::from("http.receivepack=true"));
            args.push(OsString::from("-c"));
            let mut kv = OsString::from("core.hooksPath=");
            kv.push(hooks_dir.as_os_str());
            args.push(kv);
        }
    }
    if let BackendMode::UploadPack { hide_refs_config } = mode {
        // One argument for all rules: Git puts every `-c` into one environment string
        // (`GIT_CONFIG_PARAMETERS`), which a rule per ref overflows (`E2BIG`) at a few
        // thousand refs. An include named by `-c` is read after the repository's config.
        args.push(OsString::from("-c"));
        let mut kv = OsString::from("include.path=");
        kv.push(hide_refs_config.as_os_str());
        args.push(kv);
    }
    args.push(OsString::from("http-backend"));
    args
}

/// File name of an exchange's `transfer.hideRefs` config inside its private directory.
const HIDE_REFS_CONFIG_NAME: &str = "hiderefs.cfg";

/// One exchange's `transfer.hideRefs` rules as a `0600` Git config file in a `0700`
/// directory of its own. Dropping it removes the file and the directory, and Git silently
/// ignores an include that is missing: it must outlive the `git` child that is given its path.
pub(super) struct HideRefsConfigFile {
    _dir: PrivateTempDir,
    path: PathBuf,
}

impl HideRefsConfigFile {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

/// Writes `rules` under `[transfer]` in the order given, which is Git's match order.
///
/// Fails closed on an empty rule and on a rule with an ASCII control byte (NUL, CR and LF
/// among them): neither can stand as one quoted config value.
pub(super) fn write_hide_refs_config(
    rules: &[String],
) -> Result<HideRefsConfigFile, GitOrganError> {
    let mut text = String::from("[transfer]\n");
    for rule in rules {
        if rule.is_empty() || rule.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(GitOrganError::InvalidConfig(
                "transfer.hideRefs rule is empty or contains a control character".to_string(),
            ));
        }
        text.push_str("\thideRefs = \"");
        for ch in rule.chars() {
            if matches!(ch, '\\' | '"') {
                text.push('\\');
            }
            text.push(ch);
        }
        text.push_str("\"\n");
    }

    let dir = PrivateTempDir::create("og-cfg")?;
    // Git takes an include named by `-c` only as an absolute path, and expands a leading `~`.
    let dir_bytes = dir.path().as_os_str().as_bytes();
    if !dir.path().is_absolute()
        || dir_bytes.starts_with(b"~")
        || dir_bytes.iter().any(|&b| matches!(b, 0 | b'\r' | b'\n'))
    {
        return Err(GitOrganError::InvalidConfig(
            "transfer.hideRefs config directory is not a plain absolute path".to_string(),
        ));
    }
    let path = dir.path().join(HIDE_REFS_CONFIG_NAME);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    file.write_all(text.as_bytes())?;
    file.flush()?;
    // Closed before any `git` runs; the file stays on disk until the guard drops.
    drop(file);
    Ok(HideRefsConfigFile { _dir: dir, path })
}

/// Builds the exact allowlisted closed environment for `git http-backend`.
///
/// `HTTP_GIT_PROTOCOL` is intentionally unrepresentable here so Smart-HTTP
/// always negotiates v0/v1 and ref advertisements are filtered server-side.
pub fn build_backend_env(
    req: &BackendRequest<'_>,
    host_path: &OsStr,
) -> Result<BTreeMap<OsString, OsString>, GitOrganError> {
    let parent = req.bare_dir.parent().ok_or_else(|| {
        GitOrganError::InvalidConfig("bare repository path has no parent directory".to_string())
    })?;
    let dir_name = req
        .bare_dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| {
            GitOrganError::InvalidConfig("bare repository directory name is not UTF-8".to_string())
        })?;
    let endpoint = req.endpoint.trim_start_matches('/');
    let path_info = format!("/{dir_name}/{endpoint}");

    let mut env = BTreeMap::new();
    env.insert(
        OsString::from("GIT_DIR"),
        req.bare_dir.as_os_str().to_os_string(),
    );
    env.insert(
        OsString::from("GIT_PROJECT_ROOT"),
        parent.as_os_str().to_os_string(),
    );
    env.insert(OsString::from("GIT_HTTP_EXPORT_ALL"), OsString::from("1"));
    env.insert(OsString::from("GIT_NO_LAZY_FETCH"), OsString::from("1"));
    env.insert(
        OsString::from("GIT_NO_REPLACE_OBJECTS"),
        OsString::from("1"),
    );
    env.insert(OsString::from("PATH"), host_path.to_os_string());
    env.insert(
        OsString::from("REQUEST_METHOD"),
        sanitize_cgi_value("REQUEST_METHOD", req.method)?,
    );
    env.insert(
        OsString::from("PATH_INFO"),
        sanitize_cgi_value("PATH_INFO", &path_info)?,
    );
    env.insert(
        OsString::from("QUERY_STRING"),
        sanitize_cgi_value("QUERY_STRING", req.query_string)?,
    );
    if let Some(ct) = req.content_type {
        env.insert(
            OsString::from("CONTENT_TYPE"),
            sanitize_cgi_value("CONTENT_TYPE", ct)?,
        );
    }
    if let Some(cl) = req.content_length {
        env.insert(
            OsString::from("CONTENT_LENGTH"),
            OsString::from(cl.to_string()),
        );
    }
    if let Some(ce) = req.content_encoding {
        env.insert(
            OsString::from("HTTP_CONTENT_ENCODING"),
            sanitize_cgi_value("HTTP_CONTENT_ENCODING", ce)?,
        );
    }
    env.insert(
        OsString::from("REMOTE_USER"),
        sanitize_cgi_value("REMOTE_USER", req.remote_user)?,
    );
    env.insert(
        OsString::from("REMOTE_ADDR"),
        sanitize_cgi_value("REMOTE_ADDR", req.remote_addr)?,
    );

    if let BackendMode::WritableReceivePack {
        door_sock,
        door_token,
        ..
    } = req.mode
    {
        env.insert(
            OsString::from("ONEIRON_GIT_DOOR_SOCK"),
            door_sock.as_os_str().to_os_string(),
        );
        env.insert(
            OsString::from("ONEIRON_GIT_DOOR_TOKEN"),
            sanitize_cgi_value("ONEIRON_GIT_DOOR_TOKEN", door_token)?,
        );
    }

    Ok(env)
}

fn sanitize_cgi_value(key: &str, value: &str) -> Result<OsString, GitOrganError> {
    if value.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n') {
        return Err(GitOrganError::MalformedHttp(format!(
            "CGI value for {key} contains forbidden control characters"
        )));
    }
    Ok(OsString::from(value))
}

/// Returns the host `PATH` (falling back to `/usr/bin:/bin` if absent).
pub(crate) fn host_path_env() -> OsString {
    std::env::var_os("PATH").unwrap_or_else(|| OsString::from("/usr/bin:/bin"))
}

/// Parsed CGI response status and headers emitted by `git http-backend`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CgiResponseHead {
    pub status_code: u16,
    pub status_reason: String,
    pub headers: Vec<(String, String)>,
}

/// Streaming CGI response reader enforcing the `64 KiB` header ceiling and
/// yielding any body bytes buffered past the header terminator before reading
/// from the underlying stream.
pub struct CgiHeadReader<R> {
    reader: R,
    buf: Vec<u8>,
    body_pos: usize,
    max_header_bytes: usize,
    head_parsed: bool,
}

impl<R: Read> CgiHeadReader<R> {
    /// Creates a `CgiHeadReader` with the default `CGI_HEADER_MAX_BYTES` (`64 KiB`) limit.
    pub fn new(reader: R) -> Self {
        Self::with_limit(reader, CGI_HEADER_MAX_BYTES)
    }

    /// Creates a `CgiHeadReader` with an explicit header byte limit.
    pub fn with_limit(reader: R, max_header_bytes: usize) -> Self {
        Self {
            reader,
            buf: Vec::new(),
            body_pos: 0,
            max_header_bytes,
            head_parsed: false,
        }
    }

    /// Reads and parses the CGI response header block (`\r\n\r\n` or `\n\n`).
    pub fn read_head(&mut self) -> Result<CgiResponseHead, GitOrganError> {
        if self.head_parsed {
            return Err(GitOrganError::MalformedCgiHeader(
                "CGI header already parsed".to_string(),
            ));
        }

        let mut chunk = [0u8; 1024];
        loop {
            if let Some((term_pos, term_len)) = find_cgi_terminator(&self.buf) {
                if term_pos + term_len > self.max_header_bytes {
                    return Err(GitOrganError::CgiHeaderTooLarge);
                }
                let head = parse_cgi_header_block(&self.buf[..term_pos])?;
                self.body_pos = term_pos + term_len;
                self.head_parsed = true;
                return Ok(head);
            }
            if self.buf.len() >= self.max_header_bytes {
                return Err(GitOrganError::CgiHeaderTooLarge);
            }
            let remaining = (self.max_header_bytes - self.buf.len() + 1).min(chunk.len());
            let n = self.reader.read(&mut chunk[..remaining])?;
            if n == 0 {
                return Err(GitOrganError::MalformedCgiHeader(
                    "unexpected EOF before CGI header terminator".to_string(),
                ));
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

impl<R: Read> Read for CgiHeadReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.body_pos < self.buf.len() {
            let available = &self.buf[self.body_pos..];
            let count = available.len().min(out.len());
            out[..count].copy_from_slice(&available[..count]);
            self.body_pos += count;
            if self.body_pos == self.buf.len() {
                self.buf.clear();
                self.body_pos = 0;
            }
            return Ok(count);
        }
        self.reader.read(out)
    }
}

/// Finds the earliest `\r\n\r\n` or `\n\n` terminator in `buf`.
fn find_cgi_terminator(buf: &[u8]) -> Option<(usize, usize)> {
    let crlf = buf.windows(4).position(|w| w == b"\r\n\r\n");
    let lf = buf.windows(2).position(|w| w == b"\n\n");
    match (crlf, lf) {
        (Some(a), Some(b)) => {
            if a <= b {
                Some((a, 4))
            } else {
                Some((b, 2))
            }
        }
        (Some(a), None) => Some((a, 4)),
        (None, Some(b)) => Some((b, 2)),
        (None, None) => None,
    }
}

fn parse_cgi_header_block(raw: &[u8]) -> Result<CgiResponseHead, GitOrganError> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| GitOrganError::MalformedCgiHeader("CGI headers are not valid UTF-8".into()))?;
    let mut status: Option<(u16, String)> = None;
    let mut headers = Vec::new();

    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        let Some((name_raw, value_raw)) = line.split_once(':') else {
            return Err(GitOrganError::MalformedCgiHeader(
                "CGI header line missing ':'".to_string(),
            ));
        };
        let name = name_raw.trim();
        let value = value_raw.trim();
        if !is_valid_header_name(name) {
            return Err(GitOrganError::MalformedCgiHeader(format!(
                "invalid CGI header name: {name:?}"
            )));
        }
        if value.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n') {
            return Err(GitOrganError::MalformedCgiHeader(
                "CGI header value contains control characters".to_string(),
            ));
        }

        if name.eq_ignore_ascii_case("status") {
            if status.is_some() {
                return Err(GitOrganError::MalformedCgiHeader(
                    "duplicate CGI Status header".to_string(),
                ));
            }
            status = Some(parse_cgi_status_value(value)?);
        } else {
            headers.push((name.to_string(), value.to_string()));
        }
    }

    let (status_code, status_reason) = status.unwrap_or_else(|| (200, "OK".to_string()));
    Ok(CgiResponseHead {
        status_code,
        status_reason,
        headers,
    })
}

fn parse_cgi_status_value(value: &str) -> Result<(u16, String), GitOrganError> {
    let trimmed = value.trim();
    if trimmed.len() < 3 {
        return Err(GitOrganError::MalformedCgiHeader(format!(
            "unparsable CGI Status value: {value:?}"
        )));
    }
    let code_str = &trimmed[..3];
    if !code_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(GitOrganError::MalformedCgiHeader(format!(
            "unparsable CGI Status code: {value:?}"
        )));
    }
    let rest = &trimmed[3..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return Err(GitOrganError::MalformedCgiHeader(format!(
            "unparsable CGI Status code separator: {value:?}"
        )));
    }
    let code: u16 = code_str.parse().map_err(|_| {
        GitOrganError::MalformedCgiHeader(format!("unparsable CGI Status code: {value:?}"))
    })?;
    if !(100..=599).contains(&code) {
        return Err(GitOrganError::MalformedCgiHeader(format!(
            "CGI Status code out of range: {code}"
        )));
    }
    let reason = rest.trim();
    let reason_text = if reason.is_empty() {
        default_status_reason(code).to_string()
    } else {
        reason.to_string()
    };
    Ok((code, reason_text))
}

pub(crate) fn default_status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        204 => "No Content",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Status",
    }
}

pub(crate) fn is_valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// Sends `SIGKILL` to the child's own process group (while unreaped).
#[allow(unsafe_code)]
fn kill_process_group(pid: u32) {
    if pid > 0 && pid <= i32::MAX as u32 {
        unsafe {
            let _ = libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
    }
}

/// RAII child process guard that kills the entire child process group and reaps
/// the child on error, timeout, or drop so no zombie process ever survives.
pub(crate) struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    pub(crate) fn spawn(cmd: &mut Command) -> Result<Self, GitOrganError> {
        cmd.process_group(0);
        let child = cmd.spawn()?;
        Ok(Self { child: Some(child) })
    }

    pub(crate) fn take_stdio(
        &mut self,
    ) -> Result<
        (
            Option<std::process::ChildStdin>,
            Option<std::process::ChildStdout>,
            Option<std::process::ChildStderr>,
        ),
        GitOrganError,
    > {
        let child = self
            .child
            .as_mut()
            .ok_or_else(|| GitOrganError::Io(io::Error::other("child process already reaped")))?;
        Ok((child.stdin.take(), child.stdout.take(), child.stderr.take()))
    }

    pub(crate) fn kill_and_reap(&mut self) {
        if let Some(mut child) = self.child.take() {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            kill_process_group(child.id());
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub(crate) fn wait_until(&mut self, deadline: Instant) -> Result<ExitStatus, GitOrganError> {
        let Some(child) = self.child.as_mut() else {
            return Err(GitOrganError::Io(io::Error::other(
                "child process already reaped",
            )));
        };
        let mut sleep_ms = 2u64;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    self.child = None;
                    return Ok(status);
                }
                Ok(None) => {
                    let now = Instant::now();
                    if now >= deadline {
                        self.kill_and_reap();
                        return Err(GitOrganError::Timeout(
                            "git child process exceeded deadline".to_string(),
                        ));
                    }
                    let remaining = deadline.saturating_duration_since(now);
                    std::thread::sleep(remaining.min(Duration::from_millis(sleep_ms)));
                    sleep_ms = (sleep_ms * 2).min(15);
                }
                Err(err) => {
                    self.kill_and_reap();
                    return Err(GitOrganError::Io(err));
                }
            }
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill_and_reap();
    }
}

/// Ensures `ChildGuard::kill_and_reap()` executes *before* `std::thread::scope`
/// joins its I/O helper threads on any error, timeout, or panic.
struct ScopeChildCleanup<'a> {
    guard: &'a mut ChildGuard,
}

impl<'a> ScopeChildCleanup<'a> {
    fn new(guard: &'a mut ChildGuard) -> Self {
        Self { guard }
    }
}

impl Drop for ScopeChildCleanup<'_> {
    fn drop(&mut self) {
        self.guard.kill_and_reap();
    }
}

struct ChannelReader {
    rx: mpsc::Receiver<io::Result<Vec<u8>>>,
    current: Vec<u8>,
    pos: usize,
    deadline: Instant,
}

impl ChannelReader {
    fn new(rx: mpsc::Receiver<io::Result<Vec<u8>>>, deadline: Instant) -> Self {
        Self {
            rx,
            current: Vec::new(),
            pos: 0,
            deadline,
        }
    }
}

impl Read for ChannelReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.pos < self.current.len() {
                let avail = &self.current[self.pos..];
                let count = avail.len().min(out.len());
                out[..count].copy_from_slice(&avail[..count]);
                self.pos += count;
                if self.pos == self.current.len() {
                    self.current.clear();
                    self.pos = 0;
                }
                return Ok(count);
            }
            let now = Instant::now();
            if now >= self.deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "git http-backend stdout timed out",
                ));
            }
            let remaining = self.deadline.saturating_duration_since(now);
            match self.rx.recv_timeout(remaining) {
                Ok(Ok(chunk)) => {
                    if chunk.is_empty() {
                        return Ok(0);
                    }
                    self.current = chunk;
                    self.pos = 0;
                }
                Ok(Err(err)) => return Err(err),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "git http-backend stdout timed out",
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
    }
}

/// Output of a buffered `git http-backend` execution.
pub(crate) struct BufferedBackendResponse {
    pub(crate) head: CgiResponseHead,
    pub(crate) body: Vec<u8>,
    pub(crate) status: ExitStatus,
    pub(crate) stderr: String,
}

fn spawn_backend_command(req: &BackendRequest<'_>) -> Result<ChildGuard, GitOrganError> {
    let host_path = host_path_env();
    let args = build_backend_args(&req.mode);
    let env = build_backend_env(req, &host_path)?;
    let mut cmd = Command::new("git");
    cmd.current_dir(req.bare_dir);
    cmd.env_clear();
    cmd.envs(env);
    cmd.args(args);
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    ChildGuard::spawn(&mut cmd)
}

fn drain_bounded_stderr(mut stderr: std::process::ChildStderr) -> String {
    let mut captured = Vec::new();
    let mut buf = [0u8; 4096];
    while let Ok(n) = stderr.read(&mut buf) {
        if n == 0 {
            break;
        }
        if captured.len() < MAX_STDERR_CAPTURE {
            let take = (MAX_STDERR_CAPTURE - captured.len()).min(n);
            captured.extend_from_slice(&buf[..take]);
        }
    }
    String::from_utf8_lossy(&captured).into_owned()
}

fn pump_stdout(mut stdout: std::process::ChildStdout, tx: mpsc::SyncSender<io::Result<Vec<u8>>>) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match stdout.read(&mut buf) {
            Ok(0) => {
                let _ = tx.send(Ok(Vec::new()));
                break;
            }
            Ok(n) => {
                if tx.send(Ok(buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                let _ = tx.send(Err(err));
                break;
            }
        }
    }
}

fn write_all_stdin(mut stdin: std::process::ChildStdin, body: &[u8]) {
    for chunk in body.chunks(16 * 1024) {
        if stdin.write_all(chunk).is_err() {
            break;
        }
    }
    let _ = stdin.flush();
}

/// Only accept gzip (not the other formats understood by `gzip -d`). Closing
/// stdout at the first excess byte stops expansion even for a tiny input.
pub(super) fn decode_gzip(
    body: &[u8],
    limit: usize,
    timeout: Duration,
) -> Result<Vec<u8>, GitOrganError> {
    if !body.starts_with(b"\x1f\x8b") {
        return Err(GitOrganError::MalformedHttp("not a gzip stream".into()));
    }
    let deadline = Instant::now() + timeout;
    let mut cmd = Command::new("gzip");
    cmd.env_clear()
        .env("PATH", host_path_env())
        .arg("-dc")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut guard = ChildGuard::spawn(&mut cmd)?;
    let (Some(stdin), Some(stdout), _) = guard.take_stdio()? else {
        return Err(GitOrganError::Io(io::Error::other("missing gzip pipe")));
    };
    std::thread::scope(|scope| {
        let cleanup = ScopeChildCleanup::new(&mut guard);
        scope.spawn(move || write_all_stdin(stdin, body));
        let reader = scope.spawn(move || {
            let mut decoded = Vec::new();
            stdout
                .take(limit.saturating_add(1) as u64)
                .read_to_end(&mut decoded)?;
            Ok::<_, io::Error>(decoded)
        });
        let status = cleanup.guard.wait_until(deadline)?;
        let decoded = reader
            .join()
            .map_err(|_| io::Error::other("gzip reader failed"))??;
        if decoded.len() > limit {
            return Err(GitOrganError::HttpBodyTooLarge { limit });
        }
        if !status.success() {
            return Err(GitOrganError::MalformedHttp("invalid gzip stream".into()));
        }
        Ok(decoded)
    })
}

/// Runs `git http-backend`, buffers its CGI header and body (up to `max_body`),
/// and guarantees child process reaping on every path.
pub(crate) fn run_http_backend_buffered(
    req: &BackendRequest<'_>,
    request_body: &[u8],
    timeout: Duration,
    max_response_bytes: usize,
) -> Result<BufferedBackendResponse, GitOrganError> {
    let deadline = Instant::now() + timeout;
    let mut child_guard = spawn_backend_command(req)?;
    let (stdin_opt, stdout_opt, stderr_opt) = child_guard.take_stdio()?;
    let stdin = stdin_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stdin")))?;
    let stdout = stdout_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stdout")))?;
    let stderr = stderr_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stderr")))?;

    let (tx, rx) = mpsc::sync_channel(8);

    std::thread::scope(|scope| {
        let cleanup = ScopeChildCleanup::new(&mut child_guard);
        let stdin_handle = scope.spawn(move || write_all_stdin(stdin, request_body));
        let stderr_handle = scope.spawn(move || drain_bounded_stderr(stderr));
        let stdout_handle = scope.spawn(move || pump_stdout(stdout, tx));

        let mut cgi = CgiHeadReader::new(ChannelReader::new(rx, deadline));
        let head = match cgi.read_head() {
            Ok(h) => h,
            Err(GitOrganError::Io(e)) if e.kind() == io::ErrorKind::TimedOut => {
                drop(cgi);
                return Err(GitOrganError::Timeout(
                    "git http-backend header read timed out".to_string(),
                ));
            }
            Err(err) => {
                drop(cgi);
                return Err(err);
            }
        };

        let mut body = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            match cgi.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if body.len().saturating_add(n) > max_response_bytes {
                        drop(cgi);
                        return Err(GitOrganError::MalformedCgiHeader(format!(
                            "buffered git http-backend response exceeds {max_response_bytes} bytes"
                        )));
                    }
                    body.extend_from_slice(&chunk[..n]);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                    drop(cgi);
                    return Err(GitOrganError::Timeout(
                        "git http-backend body read timed out".to_string(),
                    ));
                }
                Err(e) => {
                    drop(cgi);
                    return Err(GitOrganError::Io(e));
                }
            }
        }
        drop(cgi);

        let status = cleanup.guard.wait_until(deadline)?;
        let _ = stdin_handle.join();
        let _ = stdout_handle.join();
        let stderr_text = stderr_handle.join().unwrap_or_default();

        Ok(BufferedBackendResponse {
            head,
            body,
            status,
            stderr: stderr_text,
        })
    })
}

/// Runs `git http-backend` and streams its CGI response directly into `sink`,
/// invoking `write_head` once the CGI header block is parsed.
///
/// Any client write error (early disconnect) or timeout immediately kills and
/// reaps the child process group before returning.
pub(super) fn run_http_backend_streaming<W, F>(
    req: &BackendRequest<'_>,
    upload: AdmittedUpload<'_>,
    timeout: Duration,
    sink: &mut W,
    write_head: F,
) -> Result<ExitStatus, GitOrganError>
where
    W: Write,
    F: FnOnce(&mut W, &CgiResponseHead) -> io::Result<()>,
{
    let request_body = upload.body();
    let deadline = Instant::now() + timeout;
    let mut child_guard = spawn_backend_command(req)?;
    let (stdin_opt, stdout_opt, stderr_opt) = child_guard.take_stdio()?;
    let stdin = stdin_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stdin")))?;
    let stdout = stdout_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stdout")))?;
    let stderr = stderr_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stderr")))?;

    let (tx, rx) = mpsc::sync_channel(8);

    std::thread::scope(|scope| {
        let cleanup = ScopeChildCleanup::new(&mut child_guard);
        let stdin_handle = scope.spawn(move || write_all_stdin(stdin, request_body));
        let stderr_handle = scope.spawn(move || drain_bounded_stderr(stderr));
        let stdout_handle = scope.spawn(move || pump_stdout(stdout, tx));

        let mut cgi = CgiHeadReader::new(ChannelReader::new(rx, deadline));
        let head = match cgi.read_head() {
            Ok(h) => h,
            Err(GitOrganError::Io(e)) if e.kind() == io::ErrorKind::TimedOut => {
                drop(cgi);
                return Err(GitOrganError::Timeout(
                    "git http-backend header read timed out".to_string(),
                ));
            }
            Err(err) => {
                drop(cgi);
                return Err(err);
            }
        };

        if let Err(err) = write_head(sink, &head) {
            drop(cgi);
            return Err(GitOrganError::Io(err));
        }

        let mut chunk = [0u8; 16 * 1024];
        loop {
            match cgi.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(err) = sink.write_all(&chunk[..n]) {
                        drop(cgi);
                        return Err(GitOrganError::Io(err));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                    drop(cgi);
                    return Err(GitOrganError::Timeout(
                        "git http-backend body stream timed out".to_string(),
                    ));
                }
                Err(e) => {
                    drop(cgi);
                    return Err(GitOrganError::Io(e));
                }
            }
        }
        let _ = sink.flush();
        drop(cgi);

        let status = cleanup.guard.wait_until(deadline)?;
        let _ = stdin_handle.join();
        let _ = stdout_handle.join();
        let _ = stderr_handle.join();
        Ok(status)
    })
}

#[cfg(test)]
mod fsck_tests {
    use super::*;
    use crate::git_organ::{
        GitCaller, GitOrganConfig, GitOrganServer, RefFilter, RepoRegistration, ZERO_OID,
    };
    use proofs_host::program::{fed, said, script};
    use proofs_host::{Machine, output_of};

    #[test]
    fn pinned_git_config_enables_receive_and_fetch_fsck_objects() {
        let args = build_backend_args(&BackendMode::WritableReceivePack {
            hooks_dir: Path::new("hooks"),
            door_sock: Path::new("door.sock"),
            door_token: "test",
        });
        let backend: Vec<_> = args
            .windows(2)
            .filter(|pair| pair[0] == "-c")
            .map(|pair| pair[1].to_str().unwrap())
            .collect();
        for settings in [PINNED_GIT_CONFIG_ARGS, backend.as_slice()] {
            assert!(settings.contains(&"receive.fsckObjects=true"));
            assert!(settings.contains(&"fetch.fsckObjects=true"));
            for check in ["hasDot", "hasDotdot", "hasDotgit", "gitmodulesParse"] {
                for side in ["receive", "fetch"] {
                    let required = format!("{side}.fsck.{check}=error");
                    assert!(settings.contains(&required.as_str()), "missing {required}");
                }
            }
            for setting in settings {
                let (key, value) = setting.split_once('=').unwrap();
                let key = key.to_ascii_lowercase();
                if key.ends_with(".fsckobjects") {
                    assert_eq!(value, "true", "{setting}");
                } else if key.contains("fsck.") {
                    assert_eq!(value, "error", "{setting}");
                }
            }
        }
    }

    fn git(dir: &Path) -> Command {
        let mut cmd = Command::new("git");
        cmd.current_dir(dir)
            .env_clear()
            .env("PATH", host_path_env())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=Writer"])
            .args(["-c", "user.email=writer@example.com"]);
        cmd
    }

    fn run(dir: &Path, args: &[&str]) -> String {
        said(output_of(git(dir).args(args))).trim().to_owned()
    }

    fn repositories(root: &Path) -> (PathBuf, PathBuf) {
        let work = root.join("work");
        run(root, &["init", "-q", "-b", "main", "work"]);
        run(&work, &["commit", "--allow-empty", "-qm", "base"]);
        run(root, &["clone", "-q", "--bare", "work", "remote.git"]);
        (work, root.join("remote.git"))
    }

    #[test]
    fn receive_pack_rejects_malformed_commit_as_tree_object_before_hooks() {
        let machine = Machine::new();
        let (work, bare) = repositories(machine.folder());
        let before = run(&bare, &["for-each-ref"]);
        let commit = run(&bare, &["rev-parse", "HEAD"]);
        let who = "Writer <writer@example.com> 1700000000 +0000";
        let raw = format!("tree {commit}\nauthor {who}\ncommitter {who}\n\nbad tree\n");
        let oid = said(fed(
            git(&work).args([
                "hash-object",
                "-w",
                "--literally",
                "-t",
                "commit",
                "--stdin",
            ]),
            raw.as_bytes(),
        ));

        // Pack by OID without a client-side walk. The receiver already has the
        // referenced object, but it is a commit, not a tree.
        let pack = fed(
            git(&work).args(["pack-objects", "--stdout"]),
            oid.as_bytes(),
        );
        assert!(pack.status.success(), "{pack:?}");
        let update = format!("{ZERO_OID} {} refs/heads/bad\0report-status\n", oid.trim());
        let mut request = format!("{:04x}{update}0000", update.len() + 4).into_bytes();
        request.extend(pack.stdout);

        script(&bare, "pre-receive", "#!/bin/sh\n: >hook-ran\n");
        let mut receive = git(&bare);
        for setting in PINNED_GIT_CONFIG_ARGS {
            receive.arg("-c").arg(setting);
        }
        receive.args(["-c", "core.hooksPath=."]);
        let out = fed(
            receive.args(["receive-pack", "--stateless-rpc", "."]),
            &request,
        );
        // receive-pack reports per-ref failures on the wire, not via its exit code.
        let report = String::from_utf8_lossy(&out.stdout);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            report.contains("ng refs/heads/bad unpacker error"),
            "{out:?}"
        );
        assert!(error.contains("type") || error.contains("tree"), "{error}");
        assert!(!bare.join("hook-ran").exists());
        assert_eq!(run(&bare, &["for-each-ref"]), before);
    }

    #[test]
    fn normal_clean_push_still_succeeds_with_fsck_objects_enabled() {
        let machine = Machine::new();
        let (work, bare) = repositories(machine.folder());
        let mut config = GitOrganConfig::default();
        config
            .register_repo("demo", RepoRegistration::writable(&bare))
            .unwrap();
        let writer = GitCaller {
            principal: "writer".into(),
            can_read: true,
            can_push: true,
            can_force_push: false,
            allowed_refs: RefFilter::All,
        };
        config.policy.add_grant("demo", "writer", writer).unwrap();
        let server = GitOrganServer::bind("127.0.0.1:0", config).unwrap();
        let url = server.repo_url("demo").unwrap();
        fs::write(work.join("README"), "clean content\n").unwrap();
        run(&work, &["add", "README"]);
        run(&work, &["commit", "-qm", "add readme"]);
        run(
            &work,
            &[
                "-c",
                "http.extraHeader=Authorization: Bearer writer",
                "push",
                &url,
                "main",
            ],
        );
        assert_eq!(
            run(&bare, &["rev-parse", "refs/heads/main"]),
            run(&work, &["rev-parse", "HEAD"])
        );
        assert_eq!(server.push_audit_log().len(), 1);
    }
}
