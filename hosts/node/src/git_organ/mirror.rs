//! Clean bare-repository mirror push (`mirror_refs`) with closed-environment
//! `git`, pinned-off hooks/gc/gpg flags, short-lived `0700` `GIT_ASKPASS`
//! credential delivery, and secret redaction on all outputs and errors.

use crate::git_organ::admission::{is_replace_ref, validate_ref_name};
use crate::git_organ::backend::{ChildGuard, PINNED_GIT_CONFIG_ARGS, host_path_env};
use crate::git_organ::secret_scan::scan_mirror_refs_for_secrets;
use crate::git_organ::{GitOrganError, PrivateTempDir};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroize;

/// Timeout for a single `mirror_refs` `git push` execution.
const MIRROR_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum stdout/stderr bytes captured from a mirror `git push`.
const MAX_MIRROR_OUTPUT_BYTES: usize = 256 * 1024;

/// Portable Python 3 `GIT_ASKPASS` helper reading username/token from sibling
/// `0600` files inside the same `0700` ephemeral directory.
const ASKPASS_SCRIPT: &str = r#"#!/usr/bin/env python3
import os
import sys


def main():
    base = os.path.dirname(os.path.abspath(__file__))
    prompt = (sys.argv[1] if len(sys.argv) > 1 else "").strip().lower()
    head = prompt.split(" for ", 1)[0].split(":", 1)[0].strip()
    if "password" in head or "passphrase" in head or "token" in head:
        target = os.path.join(base, "secret")
    elif "username" in head:
        target = os.path.join(base, "user")
    else:
        sys.exit(1)
    with open(target, "r", encoding="utf-8") as fh:
        sys.stdout.write(fh.read())
        sys.stdout.write("\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
"#;

/// Credentials delivered to `git push` exclusively via an ephemeral `0700`
/// `GIT_ASKPASS` script (never via URL, CLI args, or error messages).
#[derive(Clone)]
pub struct MirrorCredentials {
    pub username: String,
    pub secret_token: String,
}

impl MirrorCredentials {
    pub fn new(username: impl Into<String>, secret_token: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            secret_token: secret_token.into(),
        }
    }
}

impl fmt::Debug for MirrorCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MirrorCredentials")
            .field("username", &self.username)
            .field("secret_token", &"[REDACTED]")
            .finish()
    }
}

impl Drop for MirrorCredentials {
    fn drop(&mut self) {
        self.secret_token.zeroize();
    }
}

/// Summary of a completed `mirror_refs` push with all credential secrets redacted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorReport {
    pub remote_url: String,
    pub pushed_refs: Vec<String>,
    pub mirror_all: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Redacts every non-empty secret substring in `secrets` from `text`.
pub fn redact_secrets(text: &str, secrets: &[&str]) -> String {
    let mut scrubbed = text.to_string();
    for secret in secrets {
        if !secret.is_empty() {
            scrubbed = scrubbed.replace(secret, "[REDACTED]");
        }
    }
    scrubbed
}

/// Mirrors refs from `bare_dir` to `remote_url` using stock `git` in a closed
/// environment with pinned-off gc/fsmonitor/gpg/hook flags.
///
/// - When `refs` is empty, pushes with `--mirror`.
/// - Otherwise expands each ref `r` to explicit refspec `r:r` (or validates an
///   already-explicit `src:dst` refspec).
/// - When `credentials` is `Some`, delivers them strictly through a short-lived
///   `0700` `GIT_ASKPASS` script inside a `0700` temp directory removed on drop,
///   and redacts any secret token from captured output and error messages.
pub fn mirror_refs(
    bare_dir: &Path,
    remote_url: &str,
    refs: &[String],
    credentials: Option<&MirrorCredentials>,
) -> Result<MirrorReport, GitOrganError> {
    let secret_strings = build_redaction_list(credentials);
    let secret_refs: Vec<&str> = secret_strings.iter().map(String::as_str).collect();

    if !bare_dir.is_dir() {
        return Err(GitOrganError::MirrorFailed(format!(
            "bare repository directory does not exist: {}",
            bare_dir.display()
        )));
    }
    validate_remote_url(remote_url, &secret_refs)?;

    let (mirror_all, refspecs) = if refs.is_empty() {
        (true, Vec::new())
    } else {
        let mut specs = Vec::with_capacity(refs.len());
        for raw in refs {
            specs.push(normalize_mirror_refspec(raw)?);
        }
        (false, specs)
    };

    scan_mirror_refs_for_secrets(bare_dir, &refspecs)
        .map_err(|reason| GitOrganError::MirrorFailed(redact_secrets(&reason, &secret_refs)))?;

    let askpass_guard = match credentials {
        Some(creds) => Some(create_askpass_dir(creds)?),
        None => None,
    };

    let mut cmd = Command::new("git");
    cmd.env_clear();
    cmd.env("GIT_DIR", bare_dir);
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.env("GIT_NO_REPLACE_OBJECTS", "1");
    cmd.env("PATH", host_path_env());
    if let Some((_, askpass_path)) = &askpass_guard {
        cmd.env("GIT_ASKPASS", askpass_path);
    }

    for setting in PINNED_GIT_CONFIG_ARGS {
        cmd.arg("-c").arg(setting);
    }
    cmd.arg("-c").arg("credential.helper=");
    cmd.arg("-c").arg("core.hooksPath=/dev/null");
    cmd.arg("push");
    if mirror_all {
        cmd.arg("--mirror");
    }
    cmd.arg("--");
    cmd.arg(remote_url);
    for spec in &refspecs {
        cmd.arg(spec);
    }

    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut guard = ChildGuard::spawn(&mut cmd).map_err(|err| {
        GitOrganError::MirrorFailed(redact_secrets(&err.to_string(), &secret_refs))
    })?;
    let (_, stdout_opt, stderr_opt) = guard.take_stdio()?;
    let stdout_pipe =
        stdout_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stdout")))?;
    let stderr_pipe =
        stderr_opt.ok_or_else(|| GitOrganError::Io(io::Error::other("missing stderr")))?;

    let deadline = Instant::now() + MIRROR_TIMEOUT;
    let run_res = thread::scope(|scope| {
        let out_handle =
            scope.spawn(move || read_bounded_pipe(stdout_pipe, MAX_MIRROR_OUTPUT_BYTES));
        let err_handle =
            scope.spawn(move || read_bounded_pipe(stderr_pipe, MAX_MIRROR_OUTPUT_BYTES));
        let status = guard.wait_until(deadline)?;
        let out_bytes = out_handle.join().unwrap_or_default();
        let err_bytes = err_handle.join().unwrap_or_default();
        Ok::<_, GitOrganError>((status, out_bytes, err_bytes))
    });

    // Drop ephemeral askpass directory immediately after git exits.
    drop(askpass_guard);

    let (status, out_bytes, err_bytes) = match run_res {
        Ok(tuple) => tuple,
        Err(err) => {
            return Err(GitOrganError::MirrorFailed(redact_secrets(
                &err.to_string(),
                &secret_refs,
            )));
        }
    };

    let stdout = redact_secrets(&String::from_utf8_lossy(&out_bytes), &secret_refs);
    let stderr = redact_secrets(&String::from_utf8_lossy(&err_bytes), &secret_refs);
    let safe_url = redact_secrets(remote_url, &secret_refs);

    if !status.success() {
        return Err(GitOrganError::MirrorFailed(format!(
            "git push to {safe_url} exited with {:?}: {}",
            status.code(),
            stderr.trim()
        )));
    }

    Ok(MirrorReport {
        remote_url: safe_url,
        pushed_refs: refspecs,
        mirror_all,
        stdout,
        stderr,
    })
}

fn validate_remote_url(remote_url: &str, secrets: &[&str]) -> Result<(), GitOrganError> {
    if remote_url.is_empty()
        || remote_url.starts_with('-')
        || remote_url.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return Err(GitOrganError::MirrorFailed(
            "invalid mirror remote URL".to_string(),
        ));
    }
    if let Some((_, after_scheme)) = remote_url.split_once("://") {
        let authority = after_scheme.split('/').next().unwrap_or("");
        if authority.contains('@') {
            return Err(GitOrganError::MirrorFailed(redact_secrets(
                "mirror remote URL must not embed credentials",
                secrets,
            )));
        }
    }
    Ok(())
}

fn normalize_mirror_refspec(raw: &str) -> Result<String, GitOrganError> {
    if raw.is_empty() || raw.starts_with('-') || raw.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(GitOrganError::InvalidRefName(
            "invalid mirror refspec".to_string(),
        ));
    }
    if let Some((src_raw, dst)) = raw.split_once(':') {
        if dst.contains(':') {
            return Err(GitOrganError::InvalidRefName(
                "mirror refspec contains multiple ':'".to_string(),
            ));
        }
        let (force_prefix, src) = match src_raw.strip_prefix('+') {
            Some(s) => ("+", s),
            None => ("", src_raw),
        };
        if !src.is_empty() {
            validate_ref_name(src)?;
            if is_replace_ref(src) {
                return Err(GitOrganError::InvalidRefName(
                    "refs/replace/ cannot be mirrored".to_string(),
                ));
            }
        }
        if dst.is_empty() {
            return Err(GitOrganError::InvalidRefName(
                "mirror refspec destination must not be empty".to_string(),
            ));
        }
        validate_ref_name(dst)?;
        if is_replace_ref(dst) {
            return Err(GitOrganError::InvalidRefName(
                "refs/replace/ cannot be mirrored".to_string(),
            ));
        }
        Ok(format!("{force_prefix}{src}:{dst}"))
    } else {
        validate_ref_name(raw)?;
        if is_replace_ref(raw) {
            return Err(GitOrganError::InvalidRefName(
                "refs/replace/ cannot be mirrored".to_string(),
            ));
        }
        Ok(format!("{raw}:{raw}"))
    }
}

pub(super) fn create_askpass_dir(
    creds: &MirrorCredentials,
) -> Result<(PrivateTempDir, PathBuf), GitOrganError> {
    if creds.username.is_empty()
        || creds.secret_token.is_empty()
        || creds
            .username
            .bytes()
            .any(|b| b == 0 || b == b'\r' || b == b'\n')
        || creds
            .secret_token
            .bytes()
            .any(|b| b == 0 || b == b'\r' || b == b'\n')
    {
        return Err(GitOrganError::InvalidConfig(
            "mirror credentials must be non-empty without control characters".to_string(),
        ));
    }

    let temp_dir = PrivateTempDir::create("ogit-askpass")?;

    let user_path = temp_dir.path().join("user");
    write_private_file(&user_path, creds.username.as_bytes(), 0o600)?;

    let secret_path = temp_dir.path().join("secret");
    write_private_file(&secret_path, creds.secret_token.as_bytes(), 0o600)?;

    let askpass_path = temp_dir.path().join("askpass.py");
    write_private_file(&askpass_path, ASKPASS_SCRIPT.as_bytes(), 0o700)?;

    Ok((temp_dir, askpass_path))
}

fn write_private_file(path: &Path, data: &[u8], mode: u32) -> Result<(), GitOrganError> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(path)?;
    file.write_all(data)?;
    file.flush()?;
    drop(file);
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

fn build_redaction_list(credentials: Option<&MirrorCredentials>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(creds) = credentials
        && !creds.secret_token.is_empty()
    {
        out.push(creds.secret_token.clone());
        let pair = format!("{}:{}", creds.username, creds.secret_token);
        out.push(STANDARD.encode(pair.as_bytes()));
        let pct = percent_encode_ascii(&creds.secret_token);
        if pct != creds.secret_token {
            out.push(pct);
        }
    }
    out
}

fn percent_encode_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn read_bounded_pipe<R: Read>(mut reader: R, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        if out.len() < max_bytes {
            let take = (max_bytes - out.len()).min(n);
            out.extend_from_slice(&buf[..take]);
        }
    }
    out
}
