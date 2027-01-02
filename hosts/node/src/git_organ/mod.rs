//! Fail-closed Smart-HTTP Vault-as-Origin Git Organ.
//!
//! Serves vault-managed bare Git repositories over authenticated Smart-HTTP (`v0/v1`)
//! with strict repository-name validation, closed-environment `git http-backend`
//! execution, ref-advertisement filtering, non-overridable per-exchange door
//! `pre-receive` admission, post-exchange realized-update verification, and clean
//! bare mirror pushing.

pub mod admission;
pub mod backend;
pub mod mirror;
pub mod secret_scan;
pub mod server;

#[cfg(test)]
mod conformance_tests;
#[cfg(test)]
pub(crate) mod tests;

pub use admission::{
    DoorHookOutcome, GitAccessPolicy, GitCaller, ProposedRefUpdate, PushAdmissionHook,
    PushAdmissionRequest, RealizedRefUpdate, RefFilter, RefPolicy, RefUpdateKind, ZERO_OID,
    constant_time_eq, evaluate_push_updates, filter_ref_advertisement, realized_updates,
    validate_oid, validate_ref_name,
};
pub use backend::{
    BackendMode, BackendRequest, CGI_HEADER_MAX_BYTES, CgiHeadReader, CgiResponseHead,
    DEFAULT_BACKEND_TIMEOUT, DEFAULT_MAX_BODY_BYTES, PINNED_GIT_CONFIG_ARGS, build_backend_args,
    build_backend_env, validate_repo_name,
};
pub use mirror::{MirrorCredentials, MirrorReport, mirror_refs, redact_secrets};
pub use secret_scan::{SecretFinding, SecretMatch, SecretScanPolicy, scan_bytes_for_secrets};
pub use server::{
    GitOrganConfig, GitOrganServer, HTTP_HEADER_MAX_BYTES, PushAuditCallback, PushAuditRecord,
    RepoRegistration, decode_chunked_body,
};

use std::fmt;
use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Errors produced by the Vault-as-Origin Git Organ.
#[derive(Debug)]
pub enum GitOrganError {
    InvalidRepoName(String),
    RepoNotFound(String),
    DuplicateRepo(String),
    InvalidRefName(String),
    InvalidOid(String),
    InvalidConfig(String),
    CgiHeaderTooLarge,
    MalformedCgiHeader(String),
    InvalidPktLine(String),
    HttpBodyTooLarge {
        limit: usize,
    },
    MalformedHttp(String),
    ProcessFailed {
        context: String,
        status: Option<i32>,
        stderr: String,
    },
    Timeout(String),
    MirrorFailed(String),
    Io(io::Error),
}

impl fmt::Display for GitOrganError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitOrganError::InvalidRepoName(msg) => write!(f, "invalid repository name: {msg}"),
            GitOrganError::RepoNotFound(name) => write!(f, "repository not found: {name}"),
            GitOrganError::DuplicateRepo(name) => write!(f, "duplicate repository name: {name}"),
            GitOrganError::InvalidRefName(msg) => write!(f, "invalid ref name: {msg}"),
            GitOrganError::InvalidOid(msg) => write!(f, "invalid git oid: {msg}"),
            GitOrganError::InvalidConfig(msg) => write!(f, "invalid git organ config: {msg}"),
            GitOrganError::CgiHeaderTooLarge => {
                write!(f, "CGI header block exceeds {CGI_HEADER_MAX_BYTES} bytes")
            }
            GitOrganError::MalformedCgiHeader(msg) => write!(f, "malformed CGI header: {msg}"),
            GitOrganError::InvalidPktLine(msg) => write!(f, "invalid git pkt-line: {msg}"),
            GitOrganError::HttpBodyTooLarge { limit } => {
                write!(f, "HTTP request body exceeds {limit} bytes")
            }
            GitOrganError::MalformedHttp(msg) => write!(f, "malformed HTTP request: {msg}"),
            GitOrganError::ProcessFailed {
                context,
                status,
                stderr,
            } => write!(f, "{context} failed (status={status:?}): {stderr}"),
            GitOrganError::Timeout(msg) => write!(f, "operation timed out: {msg}"),
            GitOrganError::MirrorFailed(msg) => write!(f, "mirror push failed: {msg}"),
            GitOrganError::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for GitOrganError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GitOrganError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for GitOrganError {
    fn from(err: io::Error) -> Self {
        GitOrganError::Io(err)
    }
}

/// Generates `n` cryptographically random bytes encoded as lowercase hex.
pub(crate) fn random_hex(byte_len: usize) -> Result<String, GitOrganError> {
    let mut raw = vec![0u8; byte_len];
    getrandom::getrandom(&mut raw)
        .map_err(|err| GitOrganError::Io(io::Error::other(format!("getrandom failed: {err}"))))?;
    let mut out = String::with_capacity(byte_len * 2);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for b in raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    Ok(out)
}

/// A `0700` temporary directory owned by the caller and removed recursively on drop.
pub(crate) struct PrivateTempDir {
    path: PathBuf,
}

impl PrivateTempDir {
    /// Creates a fresh `0700` directory with a short path suitable for Unix domain sockets.
    pub(crate) fn create(prefix: &str) -> Result<Self, GitOrganError> {
        let base = short_temp_base();
        for _ in 0..32 {
            let suffix = random_hex(8)?;
            let candidate = base.join(format!("{prefix}-{suffix}"));
            match DirBuilder::new().mode(0o700).create(&candidate) {
                Ok(()) => {
                    fs::set_permissions(&candidate, fs::Permissions::from_mode(0o700))?;
                    return Ok(Self { path: candidate });
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(GitOrganError::Io(err)),
            }
        }
        Err(GitOrganError::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "failed to allocate unique private temp dir",
        )))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Picks an absolute base temp directory whose path stays short enough for Unix domain socket
/// `sun_path`. A relative `TMPDIR` is passed over: `git` runs in another working directory.
fn short_temp_base() -> PathBuf {
    let env_tmp = std::env::temp_dir();
    if env_tmp.is_absolute() && env_tmp.as_os_str().len() <= 56 && env_tmp.is_dir() {
        env_tmp
    } else {
        PathBuf::from("/tmp")
    }
}
