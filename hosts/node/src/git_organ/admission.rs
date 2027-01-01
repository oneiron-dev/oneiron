//! Caller authentication, Smart-HTTP ref-advertisement filtering, non-overridable
//! per-exchange door `pre-receive` admission, and post-exchange realized-update
//! verification.

use crate::git_organ::backend::{
    BackendMode, ChildGuard, HideRefsConfigFile, PINNED_GIT_CONFIG_ARGS, host_path_env,
    validate_repo_name, write_hide_refs_config,
};
use crate::git_organ::secret_scan::{SecretScanPolicy, scan_quarantined_push_for_secrets};
use crate::git_organ::{GitOrganError, PrivateTempDir, random_hex};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Git's 40-zero all-null SHA-1 object ID representing ref creation or deletion.
pub const ZERO_OID: &str = "0000000000000000000000000000000000000000";

/// Hard limit on incoming door-hook payload bytes (8 MiB).
const MAX_DOOR_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;

/// Maximum rejected invalid-token attempts per exchange before closing the door.
const MAX_INVALID_TOKEN_ATTEMPTS: usize = 8;

/// Maximum ref name length accepted by `validate_ref_name`.
const MAX_REF_NAME_BYTES: usize = 1024;

/// Timeout for local `git` helpers, including the secret scan.
pub(super) const GIT_HELPER_TIMEOUT: Duration = Duration::from_secs(15);

/// Portable Python 3 `pre-receive` hook script installed into the server's `0700`
/// door hooks directory. Fail-closed on any missing env, socket error, wrong
/// token, or reply other than exact `ALLOW`.
const DOOR_PRE_RECEIVE_SCRIPT: &str = r#"#!/usr/bin/env python3
import os
import socket
import sys


def fail(msg):
    sys.stderr.write("oneiron-git-door: " + msg + "\n")
    sys.stderr.flush()
    sys.exit(1)


def main():
    sock_path = os.environ.get("ONEIRON_GIT_DOOR_SOCK", "")
    token = os.environ.get("ONEIRON_GIT_DOOR_TOKEN", "")
    if not sock_path or not token or "\n" in token or "\r" in token:
        fail("missing door hook environment")

    raw_lines = sys.stdin.buffer.read()
    obj_dir = os.environ.get("GIT_OBJECT_DIRECTORY", "")
    if "\n" in obj_dir or "\r" in obj_dir:
        obj_dir = ""

    header = f"TOKEN {token}\n"
    if obj_dir:
        header += f"OBJ_DIR {obj_dir}\n"
    header += "UPDATES\n"
    payload = header.encode("utf-8") + raw_lines

    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
            sock.settimeout(30.0)
            sock.connect(sock_path)
            sock.sendall(payload)
            sock.shutdown(socket.SHUT_WR)
            chunks = []
            total = 0
            while True:
                chunk = sock.recv(4096)
                if not chunk:
                    break
                total += len(chunk)
                if total > 65536:
                    fail("oversized verdict from door")
                chunks.append(chunk)
    except Exception as exc:
        fail(f"door communication error: {exc}")

    reply = b"".join(chunks).decode("utf-8", errors="replace").strip()
    if reply == "ALLOW":
        sys.exit(0)
    if reply.startswith("DENY "):
        fail(reply[5:])
    fail("unexpected verdict from door")


if __name__ == "__main__":
    main()
"#;

/// Constant-time byte-slice equality comparison without early exit.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let da = ring::digest::digest(&ring::digest::SHA256, a);
    let db = ring::digest::digest(&ring::digest::SHA256, b);
    let mut diff = 0u8;
    for (&x, &y) in da.as_ref().iter().zip(db.as_ref().iter()) {
        diff |= x ^ y;
    }
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let xa = a.get(i).copied().unwrap_or(0);
        let xb = b.get(i).copied().unwrap_or(0);
        diff |= xa ^ xb;
    }
    let len_diff = (a.len() ^ b.len()) as u64;
    let combined = len_diff | u64::from(std::hint::black_box(diff));
    std::hint::black_box(combined) == 0
}

/// Filter controlling which Git refs a caller may see or push.
///
/// `refs/replace/*` is unconditionally blocked regardless of filter settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefFilter {
    /// Permit all valid refs (except `refs/replace/*`).
    All,
    /// Permit no refs.
    None,
    /// Permit refs matching any exact ref name or prefix.
    AllowList {
        exact: BTreeSet<String>,
        prefixes: Vec<String>,
    },
}

impl RefFilter {
    pub fn all() -> Self {
        Self::All
    }

    pub fn none() -> Self {
        Self::None
    }

    pub fn exact<I, S>(refs: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::AllowList {
            exact: refs.into_iter().map(Into::into).collect(),
            prefixes: Vec::new(),
        }
    }

    pub fn prefixes<I, S>(prefixes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::AllowList {
            exact: BTreeSet::new(),
            prefixes: prefixes.into_iter().map(Into::into).collect(),
        }
    }

    pub fn allow_list<IE, SE, IP, SP>(exact: IE, prefixes: IP) -> Self
    where
        IE: IntoIterator<Item = SE>,
        SE: Into<String>,
        IP: IntoIterator<Item = SP>,
        SP: Into<String>,
    {
        Self::AllowList {
            exact: exact.into_iter().map(Into::into).collect(),
            prefixes: prefixes.into_iter().map(Into::into).collect(),
        }
    }

    fn permits_head(&self, target: Option<&str>) -> bool {
        match target {
            Some(name) => self.permits(name),
            None => matches!(self, Self::All),
        }
    }

    /// Returns `true` iff `ref_name` is permitted by this filter and is not in `refs/replace/`.
    pub fn permits(&self, ref_name: &str) -> bool {
        if is_replace_ref(ref_name) {
            return false;
        }
        match self {
            Self::All => true,
            Self::None => false,
            Self::AllowList { exact, prefixes } => {
                exact.contains(ref_name)
                    || prefixes.iter().any(|p| ref_name.starts_with(p.as_str()))
            }
        }
    }
}

pub(crate) fn is_replace_ref(ref_name: &str) -> bool {
    ref_name == "refs/replace" || ref_name.starts_with("refs/replace/")
}

/// Authenticated caller capabilities scoped to a target repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCaller {
    pub principal: String,
    pub can_read: bool,
    pub can_push: bool,
    pub can_force_push: bool,
    pub allowed_refs: RefFilter,
}

#[derive(Clone)]
struct TokenGrant {
    repo_name: String,
    expected_username: Option<String>,
    token: Zeroizing<Vec<u8>>,
    caller: GitCaller,
}

/// Repository-scoped caller authentication table supporting `Authorization: Basic`
/// and `Authorization: Bearer` with constant-time secret verification.
#[derive(Clone, Default)]
pub struct GitAccessPolicy {
    grants: Vec<TokenGrant>,
}

impl std::fmt::Debug for GitAccessPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitAccessPolicy")
            .field("grant_count", &self.grants.len())
            .finish()
    }
}

impl GitAccessPolicy {
    pub fn new() -> Self {
        Self { grants: Vec::new() }
    }

    /// Registers a bearer/basic token grant scoped to `repo` (accepting any Basic
    /// username or `Bearer <token>` as long as the secret token matches).
    pub fn add_grant(
        &mut self,
        repo: impl AsRef<str>,
        token: impl AsRef<[u8]>,
        caller: GitCaller,
    ) -> Result<(), GitOrganError> {
        self.push_grant(repo.as_ref(), None, token.as_ref(), caller)
    }

    /// Registers a Basic-auth grant requiring both `username` and `token` for `repo`.
    pub fn add_grant_with_username(
        &mut self,
        repo: impl AsRef<str>,
        username: impl Into<String>,
        token: impl AsRef<[u8]>,
        caller: GitCaller,
    ) -> Result<(), GitOrganError> {
        let user = username.into();
        if user.is_empty() || user.contains(':') || user.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(GitOrganError::InvalidConfig(
                "grant username must be non-empty printable ASCII without ':'".to_string(),
            ));
        }
        self.push_grant(repo.as_ref(), Some(user), token.as_ref(), caller)
    }

    fn push_grant(
        &mut self,
        repo: &str,
        expected_username: Option<String>,
        token: &[u8],
        caller: GitCaller,
    ) -> Result<(), GitOrganError> {
        let canonical_repo = validate_repo_name(repo)?;
        if token.is_empty() {
            return Err(GitOrganError::InvalidConfig(
                "grant token must not be empty".to_string(),
            ));
        }
        if caller.principal.is_empty()
            || caller
                .principal
                .bytes()
                .any(|b| b == 0 || b == b'\r' || b == b'\n')
        {
            return Err(GitOrganError::InvalidConfig(
                "caller principal must be non-empty without control characters".to_string(),
            ));
        }
        self.grants.push(TokenGrant {
            repo_name: canonical_repo,
            expected_username,
            token: Zeroizing::new(token.to_vec()),
            caller,
        });
        Ok(())
    }

    /// Authenticates an HTTP `Authorization` header for `repo_name`.
    ///
    /// Never trusts `REMOTE_USER` or client-supplied identity headers.
    pub fn authenticate(
        &self,
        repo_name: &str,
        authorization_header: Option<&str>,
    ) -> Option<GitCaller> {
        let raw_header = authorization_header?.trim();
        let (scheme, value) = raw_header.split_once(' ')?;
        let value = value.trim();
        if value.is_empty() {
            return None;
        }

        if scheme.eq_ignore_ascii_case("bearer") {
            if value.bytes().any(|b| b <= 0x20 || b == 0x7f) {
                return None;
            }
            let presented = Zeroizing::new(value.as_bytes().to_vec());
            let mut matched: Option<GitCaller> = None;
            for grant in &self.grants {
                if grant.repo_name != repo_name || grant.expected_username.is_some() {
                    continue;
                }
                if constant_time_eq(&grant.token, &presented) && matched.is_none() {
                    matched = Some(grant.caller.clone());
                }
            }
            return matched;
        }

        if scheme.eq_ignore_ascii_case("basic") {
            let decoded = Zeroizing::new(STANDARD.decode(value).ok()?);
            let colon = decoded.iter().position(|&b| b == b':')?;
            let user_bytes = &decoded[..colon];
            let token_bytes = &decoded[colon + 1..];
            if token_bytes.is_empty() {
                return None;
            }
            let mut matched: Option<GitCaller> = None;
            for grant in &self.grants {
                if grant.repo_name != repo_name {
                    continue;
                }
                let token_ok = constant_time_eq(&grant.token, token_bytes);
                let user_ok = match &grant.expected_username {
                    Some(expected) => constant_time_eq(expected.as_bytes(), user_bytes),
                    None => true,
                };
                if token_ok && user_ok && matched.is_none() {
                    matched = Some(grant.caller.clone());
                }
            }
            return matched;
        }

        None
    }
}

/// Validates a 40-character lowercase hexadecimal Git SHA-1 object ID.
pub fn validate_oid(oid: &str) -> Result<(), GitOrganError> {
    if oid.len() != 40 || !oid.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(GitOrganError::InvalidOid(format!(
            "expected 40 lowercase hex chars, got {oid:?}"
        )));
    }
    Ok(())
}

/// Validates a Git ref name against strict Smart-HTTP push grammar.
///
/// Rules:
/// - Must start with `refs/` with at least two path components
/// - No empty components (`//`, leading/trailing `/`)
/// - No `..`, no `@{`
/// - No whitespace or ASCII control characters
/// - No leading `.` on any component, no trailing `/` or `.`
/// - No `.lock` suffix on any component
/// - None of `~`, `^`, `:`, `?`, `*`, `[`, `\`
pub fn validate_ref_name(ref_name: &str) -> Result<(), GitOrganError> {
    if ref_name.len() > MAX_REF_NAME_BYTES {
        return Err(GitOrganError::InvalidRefName(
            "ref name exceeds maximum length".to_string(),
        ));
    }
    if !ref_name.starts_with("refs/") {
        return Err(GitOrganError::InvalidRefName(
            "ref name must start with 'refs/'".to_string(),
        ));
    }
    if ref_name.ends_with('/') || ref_name.ends_with('.') {
        return Err(GitOrganError::InvalidRefName(
            "ref name must not end with '/' or '.'".to_string(),
        ));
    }
    if ref_name.contains("..") || ref_name.contains("@{") {
        return Err(GitOrganError::InvalidRefName(
            "ref name must not contain '..' or '@{'".to_string(),
        ));
    }
    for b in ref_name.bytes() {
        if b < 0x21 || b == 0x7f || matches!(b, b'~' | b'^' | b':' | b'?' | b'*' | b'[' | b'\\') {
            return Err(GitOrganError::InvalidRefName(format!(
                "ref name contains forbidden byte 0x{b:02x}"
            )));
        }
    }

    let mut count = 0usize;
    for component in ref_name.split('/') {
        count += 1;
        if component.is_empty() {
            return Err(GitOrganError::InvalidRefName(
                "ref name contains an empty path component".to_string(),
            ));
        }
        if component.starts_with('.') || component.ends_with('.') {
            return Err(GitOrganError::InvalidRefName(
                "ref component must not start or end with '.'".to_string(),
            ));
        }
        if component.ends_with(".lock") {
            return Err(GitOrganError::InvalidRefName(
                "ref component must not end with '.lock'".to_string(),
            ));
        }
    }
    if count < 2 {
        return Err(GitOrganError::InvalidRefName(
            "ref name must contain a namespace after 'refs/'".to_string(),
        ));
    }
    Ok(())
}

/// One snapshot drives both Git's ordered visibility rules and POST admission.
///
/// The rules are a file that the scope owns: it must stay alive until the backend that
/// was given `mode()` has ended and is reaped.
pub(super) struct UploadPackScope {
    hide_refs_config: HideRefsConfigFile,
    permitted_oids: BTreeSet<String>,
}

pub(super) enum UploadPackDenial {
    Malformed,
    Forbidden,
}

/// Only `UploadPackScope::admit` can supply the bytes to the streaming backend.
pub(super) struct AdmittedUpload<'a>(&'a [u8]);

impl<'a> AdmittedUpload<'a> {
    pub(super) fn body(&self) -> &'a [u8] {
        self.0
    }
}

impl UploadPackScope {
    pub(super) fn resolve(bare_dir: &Path, allowed: &RefFilter) -> Result<Self, GitOrganError> {
        let listing = git_ref_output(
            bare_dir,
            &[
                "for-each-ref",
                "--format=%(objectname)%00%(*objectname)%00%(refname)",
            ],
        )?;
        let mut permitted_oids = BTreeSet::new();
        let mut permitted_refs = Vec::new();
        for line in listing.lines() {
            let mut fields = line.split('\0');
            let (Some(oid), Some(peeled), Some(name), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err(GitOrganError::InvalidConfig(
                    "invalid git ref listing".into(),
                ));
            };
            if !allowed.permits(name) {
                continue;
            }
            permitted_refs.push(name);
            validate_oid(oid)?;
            permitted_oids.insert(oid.to_owned());
            if !peeled.is_empty() {
                validate_oid(peeled)?;
                permitted_oids.insert(peeled.to_owned());
            }
        }

        let target = head_value(bare_dir, &["symbolic-ref", "-q", "HEAD"])?;
        let head = head_value(bare_dir, &["rev-parse", "--verify", "-q", "HEAD"])?;
        let mut head_permitted = false;
        if let Some(oid) = head
            && allowed.permits_head(target.as_deref())
        {
            validate_oid(&oid)?;
            // A symbolic HEAD cannot confer an extra tip if it changed between queries.
            // A detached HEAD can be the only reference to a still-existing object.
            if permitted_oids.contains(&oid) {
                head_permitted = true;
            } else if target.is_none()
                && head_value(
                    bare_dir,
                    &["rev-parse", "--verify", "-q", &format!("{oid}^{{object}}")],
                )?
                .is_some()
            {
                permitted_oids.insert(oid);
                head_permitted = true;
            }
        }

        let mut hide_refs: Vec<String> = match allowed {
            RefFilter::All => vec!["refs/replace/".into()],
            RefFilter::None => vec!["refs/".into()],
            RefFilter::AllowList { .. } => {
                let mut rules = vec!["refs/".into()];
                rules.extend(permitted_refs.into_iter().map(|name| format!("!{name}")));
                rules.push("refs/replace/".into());
                rules
            }
        };
        if !head_permitted {
            hide_refs.push("HEAD".into());
        }
        let hide_refs_config = write_hide_refs_config(&hide_refs)?;
        Ok(Self {
            hide_refs_config,
            permitted_oids,
        })
    }

    pub(super) fn mode(&self) -> BackendMode<'_> {
        BackendMode::UploadPack {
            hide_refs_config: self.hide_refs_config.path(),
        }
    }

    pub(super) fn admit<'a>(&self, body: &'a [u8]) -> Result<AdmittedUpload<'a>, UploadPackDenial> {
        use UploadPackDenial::{Forbidden, Malformed};
        if body.is_empty() {
            return Err(Malformed);
        }
        let mut input = body;
        while !input.is_empty() {
            let PktLine::Data(data) = read_pkt_line(&mut input).map_err(|_| Malformed)? else {
                continue;
            };
            let line = data.strip_suffix(b"\n").unwrap_or(data);
            if line.starts_with(b"command=") || line.starts_with(b"want-ref ") {
                return Err(Malformed);
            }
            if !line.starts_with(b"want") {
                continue;
            }
            let rest = line.strip_prefix(b"want ").ok_or(Malformed)?;
            let rest = std::str::from_utf8(rest).map_err(|_| Malformed)?;
            let oid = match rest.split_once(' ') {
                Some((_, caps))
                    if caps.trim().is_empty() || caps.bytes().any(|b| b.is_ascii_control()) =>
                {
                    return Err(Malformed);
                }
                Some((oid, _)) => oid,
                None => rest,
            };
            validate_oid(oid).map_err(|_| Malformed)?;
            if !self.permitted_oids.contains(oid) {
                return Err(Forbidden);
            }
        }
        Ok(AdmittedUpload(body))
    }
}

/// Quiet symbolic-ref and rev-parse report detached and unborn HEADs with exit 1.
fn head_value(bare_dir: &Path, args: &[&str]) -> Result<Option<String>, GitOrganError> {
    match git_ref_output(bare_dir, args) {
        Ok(value) => Ok(Some(value.trim_end_matches('\n').to_owned())),
        Err(GitOrganError::ProcessFailed {
            status: Some(1), ..
        }) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Filters a Git Smart-HTTP `info/refs` pkt-line advertisement body according to
/// `allowed_refs` while unconditionally stripping `refs/replace/*` and any
/// `symref=HEAD:<target>` pointing to an unpermitted ref.
///
/// Preserves valid Smart-HTTP v0/v1 pkt-line framing, re-attaching capabilities
/// to the first surviving ref line or synthesizing a
/// `0000...0000 capabilities^{}\0<caps>\n` packet when all refs are filtered out.
pub fn filter_ref_advertisement(
    raw_body: &[u8],
    allowed_refs: &RefFilter,
) -> Result<Vec<u8>, GitOrganError> {
    let packets = parse_pkt_lines(raw_body)?;
    if packets.len() < 2 {
        return Err(GitOrganError::InvalidPktLine(
            "advertisement missing service header and flush".to_string(),
        ));
    }
    let service_pkt = match &packets[0] {
        PktLine::Data(bytes) if bytes.starts_with(b"# service=") => bytes,
        _ => {
            return Err(GitOrganError::InvalidPktLine(
                "first advertisement packet is not '# service=...'".to_string(),
            ));
        }
    };
    if !matches!(packets[1], PktLine::Flush) {
        return Err(GitOrganError::InvalidPktLine(
            "missing flush packet after service header".to_string(),
        ));
    }

    let mut capabilities_raw: Option<String> = None;
    let mut head_symref_target: Option<String> = None;
    let mut parsed_refs: Vec<(String, String)> = Vec::new();
    let mut saw_trailing_flush = false;

    for pkt in &packets[2..] {
        match pkt {
            PktLine::Flush => {
                saw_trailing_flush = true;
                break;
            }
            PktLine::Data(data) => {
                let (ref_part, caps_part) = match data.iter().position(|&b| b == 0) {
                    Some(nul) => (&data[..nul], Some(&data[nul + 1..])),
                    None => (*data, None),
                };
                if capabilities_raw.is_none()
                    && let Some(raw_caps) = caps_part
                {
                    let caps_str = std::str::from_utf8(raw_caps).map_err(|_| {
                        GitOrganError::InvalidPktLine(
                            "capabilities suffix is not valid UTF-8".to_string(),
                        )
                    })?;
                    let trimmed_caps = caps_str.trim_end_matches('\n');
                    for token in trimmed_caps.split(' ') {
                        if let Some(target) = token.strip_prefix("symref=HEAD:") {
                            head_symref_target = Some(target.to_string());
                        }
                    }
                    capabilities_raw = Some(trimmed_caps.to_string());
                }

                let line = std::str::from_utf8(ref_part).map_err(|_| {
                    GitOrganError::InvalidPktLine("ref line is not valid UTF-8".to_string())
                })?;
                let line = line.trim_end_matches('\n');
                let Some((oid, ref_name)) = line.split_once(' ') else {
                    return Err(GitOrganError::InvalidPktLine(
                        "ref advertisement line missing space separator".to_string(),
                    ));
                };
                validate_oid(oid)?;
                if ref_name == "capabilities^{}" && oid == ZERO_OID {
                    continue;
                }
                parsed_refs.push((oid.to_string(), ref_name.to_string()));
            }
        }
    }

    if !saw_trailing_flush {
        return Err(GitOrganError::InvalidPktLine(
            "advertisement missing trailing flush packet".to_string(),
        ));
    }

    let head_permitted = allowed_refs.permits_head(head_symref_target.as_deref());

    let filtered_caps = capabilities_raw
        .as_deref()
        .map(|caps| filter_capabilities(caps, allowed_refs))
        .unwrap_or_default();

    let mut surviving: Vec<(String, String)> = Vec::new();
    for (oid, ref_name) in parsed_refs {
        if ref_name == "HEAD" {
            if head_permitted {
                surviving.push((oid, ref_name));
            }
            continue;
        }
        let check_name = ref_name.strip_suffix("^{}").unwrap_or(&ref_name);
        if is_replace_ref(check_name) || !allowed_refs.permits(check_name) {
            continue;
        }
        surviving.push((oid, ref_name));
    }

    let mut out = Vec::with_capacity(raw_body.len());
    write_pkt_line(&mut out, service_pkt)?;
    out.extend_from_slice(b"0000");

    if surviving.is_empty() {
        let mut line = Vec::with_capacity(ZERO_OID.len() + 20 + filtered_caps.len());
        line.extend_from_slice(ZERO_OID.as_bytes());
        line.extend_from_slice(b" capabilities^{}\0");
        line.extend_from_slice(filtered_caps.as_bytes());
        line.push(b'\n');
        write_pkt_line(&mut out, &line)?;
    } else {
        for (idx, (oid, ref_name)) in surviving.iter().enumerate() {
            let mut line = Vec::new();
            line.extend_from_slice(oid.as_bytes());
            line.push(b' ');
            line.extend_from_slice(ref_name.as_bytes());
            if idx == 0 && !filtered_caps.is_empty() {
                line.push(0);
                line.extend_from_slice(filtered_caps.as_bytes());
            }
            line.push(b'\n');
            write_pkt_line(&mut out, &line)?;
        }
    }

    out.extend_from_slice(b"0000");
    Ok(out)
}

fn filter_capabilities(caps: &str, allowed_refs: &RefFilter) -> String {
    let mut kept = Vec::new();
    for token in caps.split(' ') {
        if token.is_empty() {
            continue;
        }
        if let Some(target) = token.strip_prefix("symref=HEAD:")
            && (is_replace_ref(target) || !allowed_refs.permits(target))
        {
            continue;
        }
        kept.push(token);
    }
    kept.join(" ")
}

#[derive(Debug)]
enum PktLine<'a> {
    Flush,
    Data(&'a [u8]),
}

fn read_pkt_line<'a>(input: &mut &'a [u8]) -> Result<PktLine<'a>, GitOrganError> {
    let (prefix, rest) = input
        .split_at_checked(4)
        .ok_or_else(|| GitOrganError::InvalidPktLine("truncated pkt-line length prefix".into()))?;
    let len = std::str::from_utf8(prefix)
        .ok()
        .filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|s| usize::from_str_radix(s, 16).ok())
        .ok_or_else(|| GitOrganError::InvalidPktLine("invalid pkt-line hex length".into()))?;
    if len == 0 {
        *input = rest;
        return Ok(PktLine::Flush);
    }
    if !(4..=65520).contains(&len) {
        return Err(GitOrganError::InvalidPktLine(format!(
            "unsupported pkt-line length {len:04x}"
        )));
    }
    let (data, rest) = rest
        .split_at_checked(len - 4)
        .ok_or_else(|| GitOrganError::InvalidPktLine("truncated pkt-line payload".into()))?;
    *input = rest;
    Ok(PktLine::Data(data))
}

fn parse_pkt_lines(mut input: &[u8]) -> Result<Vec<PktLine<'_>>, GitOrganError> {
    let mut packets = Vec::new();
    while !input.is_empty() {
        packets.push(read_pkt_line(&mut input)?);
    }
    Ok(packets)
}

fn write_pkt_line(out: &mut Vec<u8>, payload: &[u8]) -> Result<(), GitOrganError> {
    let total = payload
        .len()
        .checked_add(4)
        .ok_or_else(|| GitOrganError::InvalidPktLine("pkt-line length overflow".to_string()))?;
    if total > 65520 {
        return Err(GitOrganError::InvalidPktLine(
            "pkt-line exceeds 65520-byte protocol maximum".to_string(),
        ));
    }
    out.extend_from_slice(format!("{total:04x}").as_bytes());
    out.extend_from_slice(payload);
    Ok(())
}

/// Classification of a proposed ref update during `pre-receive` admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefUpdateKind {
    Create,
    FastForward,
    Rewrite,
    Delete,
}

/// Per-repository landing rule for standing refs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RefPolicy {
    /// Allows branch/ref creation and fast-forward moves with `can_push`;
    /// deletes and non-fast-forward rewrites always require `can_force_push`.
    #[default]
    Standard,
    /// Only creation of new refs is allowed without `can_force_push`; ANY move
    /// (including fast-forward) or deletion of a standing ref requires `can_force_push`.
    CreateOnly,
    /// Standard rules, except refs matching `protected` require `can_force_push`
    /// for any move or deletion.
    Protected { protected: RefFilter },
}

/// A single validated ref update proposed during `git-receive-pack`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedRefUpdate {
    pub old_oid: String,
    pub new_oid: String,
    pub ref_name: String,
    pub kind: RefUpdateKind,
}

/// A ref update confirmed to have landed in the bare repository after
/// `git-receive-pack` exited `0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealizedRefUpdate {
    pub old_oid: String,
    pub new_oid: String,
    pub ref_name: String,
    pub kind: RefUpdateKind,
}

/// Context passed to an optional [`PushAdmissionHook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushAdmissionRequest {
    pub repo_name: String,
    pub caller: GitCaller,
    pub updates: Vec<ProposedRefUpdate>,
}

/// Pluggable fail-closed callback for Gate/pack push admission.
pub trait PushAdmissionHook: Send + Sync {
    fn admit(&self, request: &PushAdmissionRequest) -> Result<(), String>;
}

/// Evaluates raw `(old_oid, new_oid, ref_name)` triples whole-or-none against
/// ref grammar, duplicate detection, unconditional `refs/replace/` denial,
/// `caller.allowed_refs`, force-push / `RefPolicy` rules, and an optional
/// [`PushAdmissionHook`].
pub fn evaluate_push_updates<F>(
    repo_name: &str,
    caller: &GitCaller,
    policy: &RefPolicy,
    raw_updates: &[(String, String, String)],
    admission_hook: Option<&dyn PushAdmissionHook>,
    mut is_ancestor: F,
) -> Result<Vec<ProposedRefUpdate>, String>
where
    F: FnMut(&str, &str) -> Result<bool, String>,
{
    if !caller.can_push {
        return Err("caller lacks push permission".to_string());
    }
    if raw_updates.is_empty() {
        return Err("empty push update list".to_string());
    }

    let mut seen_refs = BTreeSet::new();
    let mut classified = Vec::with_capacity(raw_updates.len());

    for (old_oid, new_oid, ref_name) in raw_updates {
        validate_oid(old_oid).map_err(|e| e.to_string())?;
        validate_oid(new_oid).map_err(|e| e.to_string())?;
        validate_ref_name(ref_name).map_err(|e| e.to_string())?;

        if !seen_refs.insert(ref_name.as_str()) {
            return Err(format!("duplicate ref update in single push: {ref_name}"));
        }
        if is_replace_ref(ref_name) {
            return Err(format!(
                "refs/replace/ is unconditionally forbidden: {ref_name}"
            ));
        }
        if !caller.allowed_refs.permits(ref_name) {
            return Err(format!("caller is not permitted to push ref: {ref_name}"));
        }

        let old_is_zero = old_oid == ZERO_OID;
        let new_is_zero = new_oid == ZERO_OID;
        if old_is_zero && new_is_zero {
            return Err(format!("null-to-null update rejected for {ref_name}"));
        }

        let kind = if old_is_zero {
            RefUpdateKind::Create
        } else if new_is_zero {
            RefUpdateKind::Delete
        } else if is_ancestor(old_oid, new_oid)? {
            RefUpdateKind::FastForward
        } else {
            RefUpdateKind::Rewrite
        };

        let requires_force = match kind {
            RefUpdateKind::Create => false,
            RefUpdateKind::Delete | RefUpdateKind::Rewrite => true,
            RefUpdateKind::FastForward => match policy {
                RefPolicy::Standard => false,
                RefPolicy::CreateOnly => true,
                RefPolicy::Protected { protected } => protected.permits(ref_name),
            },
        };

        if requires_force && !caller.can_force_push {
            return Err(format!(
                "{kind:?} on {ref_name} requires force-push permission"
            ));
        }

        classified.push(ProposedRefUpdate {
            old_oid: old_oid.clone(),
            new_oid: new_oid.clone(),
            ref_name: ref_name.clone(),
            kind,
        });
    }

    if let Some(hook) = admission_hook {
        let req = PushAdmissionRequest {
            repo_name: repo_name.to_string(),
            caller: caller.clone(),
            updates: classified.clone(),
        };
        hook.admit(&req)?;
    }

    Ok(classified)
}

/// Installs the `0700` door hooks directory containing the `0700` portable
/// Python 3 `pre-receive` script inside `parent_dir`.
pub(crate) fn install_door_hooks_dir(parent_dir: &Path) -> Result<PathBuf, GitOrganError> {
    let hooks_dir = parent_dir.join("door-hooks");
    DirBuilder::new().mode(0o700).create(&hooks_dir)?;
    fs::set_permissions(&hooks_dir, fs::Permissions::from_mode(0o700))?;

    let hook_path = hooks_dir.join("pre-receive");
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o700)
        .open(&hook_path)?;
    file.write_all(DOOR_PRE_RECEIVE_SCRIPT.as_bytes())?;
    file.flush()?;
    drop(file);
    fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o700))?;
    Ok(hooks_dir)
}

/// Result reported by a per-exchange door `pre-receive` socket listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoorHookOutcome {
    /// `git-receive-pack` never invoked `pre-receive` (e.g. unpack failure or empty push).
    NotInvoked,
    /// `pre-receive` ran and the door denied the push.
    Denied(String),
    /// `pre-receive` ran and the door admitted the full update batch.
    Admitted(Vec<ProposedRefUpdate>),
}

/// Per-exchange Unix domain socket listener and one-time 32-byte random hex nonce
/// for the door `pre-receive` hook.
pub(crate) struct DoorHookSession {
    _temp_dir: PrivateTempDir,
    sock_path: PathBuf,
    token: Zeroizing<String>,
    done: Arc<AtomicBool>,
    handle: Option<JoinHandle<DoorHookOutcome>>,
}

impl DoorHookSession {
    pub(crate) fn start(
        bare_dir: PathBuf,
        repo_name: String,
        caller: GitCaller,
        policy: RefPolicy,
        secret_scan: SecretScanPolicy,
        admission_hook: Option<Arc<dyn PushAdmissionHook>>,
    ) -> Result<Self, GitOrganError> {
        let temp_dir = PrivateTempDir::create("ogit-door")?;
        let sock_path = temp_dir.path().join("d.sock");
        let listener = UnixListener::bind(&sock_path)?;
        fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o600))?;

        let token = Zeroizing::new(random_hex(32)?);
        let expected_token = token.clone();
        let done = Arc::new(AtomicBool::new(false));
        let done_thread = Arc::clone(&done);

        let handle = thread::Builder::new()
            .name("git-organ-door".to_string())
            .spawn(move || {
                run_door_listener(
                    listener,
                    done_thread,
                    expected_token,
                    bare_dir,
                    repo_name,
                    caller,
                    policy,
                    secret_scan,
                    admission_hook,
                )
            })?;

        Ok(Self {
            _temp_dir: temp_dir,
            sock_path,
            token,
            done,
            handle: Some(handle),
        })
    }

    pub(crate) fn sock_path(&self) -> &Path {
        &self.sock_path
    }

    pub(crate) fn token(&self) -> &str {
        self.token.as_str()
    }

    /// Stops the listener, joins the thread, cleans up the socket dir, and returns the outcome.
    pub(crate) fn finish(mut self) -> DoorHookOutcome {
        self.stop_and_join()
    }

    fn stop_and_join(&mut self) -> DoorHookOutcome {
        self.done.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.sock_path);
        match self.handle.take() {
            Some(handle) => handle.join().unwrap_or_else(|_| {
                DoorHookOutcome::Denied("door listener thread panicked".to_string())
            }),
            None => DoorHookOutcome::NotInvoked,
        }
    }
}

impl Drop for DoorHookSession {
    fn drop(&mut self) {
        if self.handle.is_some() {
            let _ = self.stop_and_join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_door_listener(
    listener: UnixListener,
    done: Arc<AtomicBool>,
    expected_token: Zeroizing<String>,
    bare_dir: PathBuf,
    repo_name: String,
    caller: GitCaller,
    policy: RefPolicy,
    secret_scan: SecretScanPolicy,
    admission_hook: Option<Arc<dyn PushAdmissionHook>>,
) -> DoorHookOutcome {
    let mut token_consumed = false;
    let mut invalid_attempts = 0usize;
    let mut outcome = DoorHookOutcome::NotInvoked;

    for incoming in listener.incoming() {
        if done.load(Ordering::Acquire) {
            break;
        }
        let mut stream = match incoming {
            Ok(s) => s,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        if done.load(Ordering::Acquire) {
            break;
        }
        let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

        let payload = match read_bounded_stream(&mut stream, MAX_DOOR_PAYLOAD_BYTES) {
            Ok(bytes) => bytes,
            Err(msg) => {
                write_door_verdict(&mut stream, &format!("DENY {msg}"));
                continue;
            }
        };

        let parsed = match parse_door_payload(&payload) {
            Ok(p) => p,
            Err(msg) => {
                write_door_verdict(&mut stream, &format!("DENY {msg}"));
                continue;
            }
        };

        if !constant_time_eq(expected_token.as_bytes(), parsed.token.as_bytes()) {
            invalid_attempts += 1;
            write_door_verdict(&mut stream, "DENY invalid door token");
            if invalid_attempts >= MAX_INVALID_TOKEN_ATTEMPTS {
                if matches!(outcome, DoorHookOutcome::NotInvoked) {
                    outcome = DoorHookOutcome::Denied("repeated invalid door tokens".to_string());
                }
                break;
            }
            continue;
        }

        if token_consumed {
            write_door_verdict(&mut stream, "DENY one-time door token replay rejected");
            continue;
        }
        token_consumed = true;

        let validated_obj_dir = match parsed.obj_dir.as_deref() {
            Some(raw_dir) => match validate_quarantine_obj_dir(&bare_dir, raw_dir) {
                Ok(dir) => Some(dir),
                Err(reason) => {
                    write_door_verdict(&mut stream, &format!("DENY {reason}"));
                    outcome = DoorHookOutcome::Denied(reason);
                    continue;
                }
            },
            None => None,
        };

        let eval = evaluate_push_updates(
            &repo_name,
            &caller,
            &policy,
            &parsed.updates,
            admission_hook.as_deref(),
            |old_oid, new_oid| {
                git_is_ancestor(&bare_dir, validated_obj_dir.as_deref(), old_oid, new_oid)
            },
        )
        .and_then(|updates| {
            if secret_scan == SecretScanPolicy::Enforce {
                scan_quarantined_push_for_secrets(
                    &bare_dir,
                    validated_obj_dir.as_deref(),
                    &updates,
                )?;
            }
            Ok(updates)
        });

        match eval {
            Ok(admitted) => {
                write_door_verdict(&mut stream, "ALLOW");
                outcome = DoorHookOutcome::Admitted(admitted);
            }
            Err(reason) => {
                write_door_verdict(&mut stream, &format!("DENY {reason}"));
                outcome = DoorHookOutcome::Denied(reason);
            }
        }
    }

    outcome
}

fn read_bounded_stream(stream: &mut UnixStream, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => return Ok(out),
            Ok(n) => {
                if out.len().saturating_add(n) > max_bytes {
                    return Err("door payload exceeds maximum size".to_string());
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("door read error: {err}")),
        }
    }
}

fn write_door_verdict(stream: &mut UnixStream, verdict: &str) {
    let sanitized: String = verdict
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .take(1024)
        .collect();
    let _ = stream.write_all(sanitized.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
}

struct ParsedDoorPayload {
    token: Zeroizing<String>,
    obj_dir: Option<String>,
    updates: Vec<(String, String, String)>,
}

fn parse_door_payload(raw: &[u8]) -> Result<ParsedDoorPayload, String> {
    let text =
        std::str::from_utf8(raw).map_err(|_| "door payload is not valid UTF-8".to_string())?;
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut token: Option<Zeroizing<String>> = None;
    let mut obj_dir: Option<String> = None;
    let mut updates = Vec::new();
    let mut in_updates = false;

    for raw_line in body.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if !in_updates {
            if line == "UPDATES" {
                in_updates = true;
                continue;
            }
            if let Some(tok) = line.strip_prefix("TOKEN ") {
                if token.is_some() {
                    return Err("duplicate TOKEN line".to_string());
                }
                token = Some(Zeroizing::new(tok.to_string()));
            } else if let Some(dir) = line.strip_prefix("OBJ_DIR ") {
                if obj_dir.is_some() {
                    return Err("duplicate OBJ_DIR line".to_string());
                }
                obj_dir = Some(dir.to_string());
            } else {
                return Err("malformed door header line".to_string());
            }
        } else {
            let mut parts = line.split(' ');
            let (Some(old_oid), Some(new_oid), Some(ref_name), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Err("malformed pre-receive update line".to_string());
            };
            updates.push((
                old_oid.to_string(),
                new_oid.to_string(),
                ref_name.to_string(),
            ));
        }
    }

    if !in_updates {
        return Err("missing UPDATES marker in door payload".to_string());
    }
    let token = token.ok_or_else(|| "missing TOKEN line in door payload".to_string())?;
    Ok(ParsedDoorPayload {
        token,
        obj_dir,
        updates,
    })
}

fn validate_quarantine_obj_dir(bare_dir: &Path, raw_obj_dir: &str) -> Result<PathBuf, String> {
    let base_objects = fs::canonicalize(bare_dir.join("objects"))
        .map_err(|e| format!("failed to canonicalize bare objects dir: {e}"))?;
    let candidate = fs::canonicalize(Path::new(raw_obj_dir))
        .map_err(|e| format!("failed to canonicalize quarantine objects dir: {e}"))?;
    if !candidate.starts_with(&base_objects) {
        return Err("quarantine GIT_OBJECT_DIRECTORY escapes bare repo objects dir".to_string());
    }
    Ok(candidate)
}

pub(super) fn git_helper(bare_dir: &Path, quarantine_obj_dir: Option<&Path>) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(bare_dir);
    cmd.env_clear();
    cmd.env("GIT_DIR", bare_dir);
    cmd.env("GIT_NO_REPLACE_OBJECTS", "1");
    cmd.env("GIT_NO_LAZY_FETCH", "1");
    cmd.env("PATH", host_path_env());
    if let Some(obj_dir) = quarantine_obj_dir {
        cmd.env("GIT_OBJECT_DIRECTORY", obj_dir);
        cmd.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", bare_dir.join("objects"));
    }
    for setting in PINNED_GIT_CONFIG_ARGS {
        cmd.arg("-c").arg(setting);
    }
    cmd.arg("-c").arg("core.hooksPath=/dev/null");
    cmd.stdin(Stdio::null());
    cmd
}

fn git_is_ancestor(
    bare_dir: &Path,
    quarantine_obj_dir: Option<&Path>,
    old_oid: &str,
    new_oid: &str,
) -> Result<bool, String> {
    let mut cmd = git_helper(bare_dir, quarantine_obj_dir);
    cmd.args(["merge-base", "--is-ancestor", old_oid, new_oid]);
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());

    let mut guard =
        ChildGuard::spawn(&mut cmd).map_err(|e| format!("failed to spawn git merge-base: {e}"))?;
    let status = guard
        .wait_until(Instant::now() + GIT_HELPER_TIMEOUT)
        .map_err(|e| format!("git merge-base error: {e}"))?;
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        other => Err(format!(
            "git merge-base --is-ancestor exited unexpectedly ({other:?})"
        )),
    }
}

/// Verifies post-exchange ref state in `bare_dir` and returns ONLY those proposed
/// updates whose actual post-exchange OID matches `new_oid` (`None` for delete,
/// `Some(new_oid)` for create/update).
pub fn realized_updates(
    bare_dir: &Path,
    proposed: &[ProposedRefUpdate],
) -> Result<Vec<RealizedRefUpdate>, GitOrganError> {
    if proposed.is_empty() {
        return Ok(Vec::new());
    }
    let current = read_bare_refs(bare_dir)?;
    let mut realized = Vec::new();
    for u in proposed {
        let landed = if u.new_oid == ZERO_OID {
            !current.contains_key(&u.ref_name)
        } else {
            current.get(&u.ref_name).map(String::as_str) == Some(u.new_oid.as_str())
        };
        if landed {
            realized.push(RealizedRefUpdate {
                old_oid: u.old_oid.clone(),
                new_oid: u.new_oid.clone(),
                ref_name: u.ref_name.clone(),
                kind: u.kind,
            });
        }
    }
    Ok(realized)
}

fn git_ref_output(bare_dir: &Path, args: &[&str]) -> Result<String, GitOrganError> {
    let mut cmd = git_helper(bare_dir, None);
    cmd.args(args);
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut guard = ChildGuard::spawn(&mut cmd)?;
    let (_, stdout_opt, stderr_opt) = guard.take_stdio()?;
    let mut stdout = stdout_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("no stdout")))?;
    let mut stderr = stderr_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("no stderr")))?;

    let deadline = Instant::now() + GIT_HELPER_TIMEOUT;
    let (out_bytes, err_bytes, status) = thread::scope(|scope| {
        let out_handle = scope.spawn(move || {
            let mut buf = Vec::new();
            stdout.read_to_end(&mut buf)?;
            Ok::<_, io::Error>(buf)
        });
        let err_handle = scope.spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            buf
        });
        let status = guard.wait_until(deadline)?;
        let out_bytes = out_handle
            .join()
            .map_err(|_| io::Error::other("git ref reader failed"))??;
        let err_bytes = err_handle.join().unwrap_or_default();
        Ok::<_, GitOrganError>((out_bytes, err_bytes, status))
    })?;

    if !status.success() {
        return Err(GitOrganError::ProcessFailed {
            context: format!("git {}", args[0]),
            status: status.code(),
            stderr: String::from_utf8_lossy(&err_bytes).into_owned(),
        });
    }

    String::from_utf8(out_bytes).map_err(|_| GitOrganError::ProcessFailed {
        context: format!("git {}", args[0]),
        status: status.code(),
        stderr: "non-UTF-8 ref listing".to_string(),
    })
}

fn read_bare_refs(bare_dir: &Path) -> Result<BTreeMap<String, String>, GitOrganError> {
    let text = git_ref_output(
        bare_dir,
        &["for-each-ref", "--format=%(objectname) %(refname)"],
    )?;
    let mut refs = BTreeMap::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        if let Some((oid, ref_name)) = line.split_once(' ') {
            refs.insert(ref_name.to_string(), oid.to_string());
        }
    }
    Ok(refs)
}
