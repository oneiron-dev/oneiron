//! Literal credentials at the two Git transfer boundaries. A match records only
//! the family and line, never a capture, snippet or copy of the matched value.

use super::admission::{
    GIT_HELPER_TIMEOUT, ProposedRefUpdate, RefUpdateKind, git_helper, validate_ref_name,
};
use super::backend::{ChildGuard, MAX_BUFFERED_RESPONSE_BYTES};
use std::fmt;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::thread;
use std::time::Instant;
use zeroize::Zeroizing;

const MAX_SCAN_COMMITS: usize = 1024;
const MAX_BLOB_BYTES: usize = 2 * 1024 * 1024;
const SCAN_FAILED: &str = "secret scan: Git helper failed";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SecretScanPolicy {
    #[default]
    Enforce,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretMatch {
    pub rule: &'static str,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretFinding {
    pub ref_name: String,
    pub commit: String,
    pub path: Option<String>,
    pub rule: &'static str,
    pub line: usize,
}

impl fmt::Display for SecretFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "secret: {}, line {}, {} on {}",
            self.rule, self.line, self.commit, self.ref_name
        )?;
        if let Some(path) = &self.path {
            write!(f, ":{path}")?;
        }
        Ok(())
    }
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn key(b: u8) -> bool {
    word(b) || b == b'-'
}

// Inspect just the required body, even for very long lines or repeated prefixes.
fn token(bytes: &[u8], prefixes: &[&[u8]], len: usize, allowed: fn(u8) -> bool) -> bool {
    prefixes.iter().any(|prefix| {
        bytes
            .strip_prefix(*prefix)
            .and_then(|body| body.get(..len))
            .is_some_and(|body| body.iter().copied().all(allowed))
    })
}

fn private_key(bytes: &[u8]) -> bool {
    let Some(label) = bytes.strip_prefix(b"-----BEGIN ") else {
        return false;
    };
    let kinds: &[&[u8]] = &[
        b"",
        b"RSA ",
        b"EC ",
        b"OPENSSH ",
        b"PGP ",
        b"ED25519 ",
        b"ENCRYPTED ",
    ];
    label.starts_with(b"PGP PRIVATE KEY BLOCK-----")
        || kinds.iter().any(|kind| {
            label
                .strip_prefix(*kind)
                .is_some_and(|tail| tail.starts_with(b"PRIVATE KEY-----"))
        })
}

/// Return the first literal match (lines start at one). Git blobs with a NUL
/// in their first 8 KiB are binary. Text need not be valid UTF-8.
pub fn scan_bytes_for_secrets(bytes: &[u8]) -> Option<SecretMatch> {
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return None;
    }
    scan_text(bytes)
}

fn scan_text(bytes: &[u8]) -> Option<SecretMatch> {
    let mut line = 1;
    for (i, &b) in bytes.iter().enumerate() {
        let rest = &bytes[i..];
        let rule = match b {
            b'\n' => {
                line += 1;
                continue;
            }
            b'-' if private_key(rest) => "PEM private key headers",
            b'g' if token(
                rest,
                &[b"ghp_", b"gho_", b"ghu_", b"ghs_", b"ghr_"],
                20,
                |b| b.is_ascii_alphanumeric(),
            ) || token(rest, &[b"github_pat_"], 20, word) =>
            {
                "GitHub personal/OAuth/fine-grained tokens"
            }
            b'A' if (i == 0 || !word(bytes[i - 1]))
                && token(rest, &[b"AKIA", b"ASIA"], 16, |b| {
                    b.is_ascii_uppercase() || b.is_ascii_digit()
                })
                && !rest.get(20).is_some_and(|&b| word(b)) =>
            {
                "AWS access key IDs"
            }
            b's' if token(rest, &[b"sk-ant-api", b"sk-proj-", b"sk-svcacct-"], 20, key) => {
                "Anthropic / OpenAI API keys"
            }
            b'x' if token(
                rest,
                &[b"xoxb-", b"xoxp-", b"xoxa-", b"xoxr-", b"xoxs-"],
                10,
                |b| b.is_ascii_alphanumeric() || b == b'-',
            ) =>
            {
                "Slack tokens"
            }
            b'A' if token(rest, &[b"AIza"], 35, key) => "Google API keys",
            b's' | b'r'
                if token(rest, &[b"sk_live_", b"rk_live_"], 16, |b| {
                    b.is_ascii_alphanumeric()
                }) =>
            {
                "Stripe live keys"
            }
            _ => continue,
        };
        return Some(SecretMatch { rule, line });
    }
    None
}

// Paths and ref names are also supplied by the sender. Never put a credential
// (or a control character) from one of them into a verdict.
fn safe_label(text: &str) -> String {
    if text.chars().any(char::is_control) || scan_text(text.as_bytes()).is_some() {
        "[REDACTED]".into()
    } else {
        text.to_owned()
    }
}

fn finding(ref_name: &str, commit: &str, path: Option<&[u8]>, hit: SecretMatch) -> String {
    SecretFinding {
        ref_name: safe_label(ref_name),
        commit: commit[..12].into(),
        path: path
            .and_then(|p| std::str::from_utf8(p).ok())
            .map(safe_label),
        rule: hit.rule,
        line: hit.line,
    }
    .to_string()
}

fn full_oid(bytes: &[u8]) -> Result<&str, String> {
    if !matches!(bytes.len(), 40 | 64) || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return Err(SCAN_FAILED.into());
    }
    std::str::from_utf8(bytes).map_err(|_| SCAN_FAILED.into())
}

struct Scan<'a> {
    bare: &'a Path,
    quarantine: Option<&'a Path>,
    deadline: Instant,
}

impl Scan<'_> {
    // Drain concurrently with the timed wait. Never propagate Git diagnostics:
    // they can contain arbitrary object data. No partial output is accepted.
    fn git(&self, args: &[&str], limit: usize) -> Result<Zeroizing<Vec<u8>>, String> {
        if Instant::now() >= self.deadline {
            return Err("secret scan timed out".into());
        }
        let mut cmd = git_helper(self.bare, self.quarantine);
        cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut guard = ChildGuard::spawn(&mut cmd).map_err(|_| SCAN_FAILED)?;
        let (_, stdout, _) = guard.take_stdio().map_err(|_| SCAN_FAILED)?;
        let stdout = stdout.ok_or(SCAN_FAILED)?;
        thread::scope(|scope| {
            let reader = scope.spawn(move || {
                let mut bytes = Zeroizing::new(Vec::new());
                stdout.take(limit as u64 + 1).read_to_end(&mut bytes)?;
                Ok::<_, std::io::Error>(bytes)
            });
            let status = guard.wait_until(self.deadline).map_err(|_| SCAN_FAILED)?;
            let bytes = reader
                .join()
                .map_err(|_| SCAN_FAILED)?
                .map_err(|_| SCAN_FAILED)?;
            if !status.success() || bytes.len() > limit {
                return Err(SCAN_FAILED.into());
            }
            Ok(bytes)
        })
    }

    fn message(&self, name: &str, commit: &str) -> Result<(), String> {
        let raw = self.git(&["cat-file", "commit", commit], MAX_BUFFERED_RESPONSE_BYTES)?;
        let separator = raw
            .windows(2)
            .position(|w| w == b"\n\n")
            .ok_or(SCAN_FAILED)?;
        if let Some(hit) = scan_text(&raw[separator + 2..]) {
            return Err(finding(name, commit, None, hit));
        }
        Ok(())
    }

    fn blob(&self, name: &str, commit: &str, path: &[u8], oid: &str) -> Result<(), String> {
        let size = self.git(&["cat-file", "-s", oid], 32)?;
        let size: usize = std::str::from_utf8(&size)
            .map_err(|_| SCAN_FAILED)?
            .trim()
            .parse()
            .map_err(|_| SCAN_FAILED)?;
        if size > MAX_BLOB_BYTES {
            return Err("secret scan: blob exceeds 2 MiB".into());
        }
        let bytes = self.git(&["cat-file", "blob", oid], size)?;
        if bytes.len() != size {
            return Err(SCAN_FAILED.into());
        }
        if let Some(hit) = scan_bytes_for_secrets(&bytes) {
            return Err(finding(name, commit, Some(path), hit));
        }
        Ok(())
    }

    fn incoming_commit(&self, name: &str, commit: &str) -> Result<(), String> {
        self.message(name, commit)?;
        // -m includes merge resolutions. With rename detection off, each raw
        // record has exactly one NUL-delimited path, even for non-UTF-8 names.
        let diff = self.git(
            &[
                "diff-tree",
                "--no-commit-id",
                "-r",
                "--root",
                "-m",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                "--diff-filter=AMT",
                commit,
                "--",
            ],
            MAX_BUFFERED_RESPONSE_BYTES,
        )?;
        if diff.is_empty() {
            return Ok(());
        }
        let mut fields = diff
            .strip_suffix(b"\0")
            .ok_or(SCAN_FAILED)?
            .split(|&b| b == 0);
        while let Some(header) = fields.next() {
            let path = fields.next().ok_or(SCAN_FAILED)?;
            let mut columns = header.split(|&b| b == b' ');
            let mode = columns.nth(1).ok_or(SCAN_FAILED)?;
            let oid = full_oid(columns.nth(1).ok_or(SCAN_FAILED)?)?;
            if mode != b"160000" {
                // a gitlink names a commit, not a blob
                self.blob(name, commit, path, oid)?;
            }
        }
        Ok(())
    }

    fn mirror_tip(&self, name: &str) -> Result<(), String> {
        validate_ref_name(name).map_err(|_| SCAN_FAILED)?;
        let tip = self.git(
            &["rev-parse", "--verify", &format!("{name}^{{commit}}")],
            65,
        )?;
        let commit = full_oid(tip.strip_suffix(b"\n").ok_or(SCAN_FAILED)?)?;
        self.message(name, commit)?;
        // No remote negotiation: even unchanged files in the tip can be new
        // to the destination. Walk the snapshot, not just the last diff.
        let tree = self.git(
            &["ls-tree", "-r", "-z", commit],
            MAX_BUFFERED_RESPONSE_BYTES,
        )?;
        if tree.is_empty() {
            return Ok(());
        }
        for entry in tree
            .strip_suffix(b"\0")
            .ok_or(SCAN_FAILED)?
            .split(|&b| b == 0)
        {
            let mut parts = entry.splitn(2, |&b| b == b'\t');
            let mut columns = parts.next().ok_or(SCAN_FAILED)?.split(|&b| b == b' ');
            let path = parts.next().ok_or(SCAN_FAILED)?;
            match columns.nth(1) {
                Some(b"blob") => self.blob(
                    name,
                    commit,
                    path,
                    full_oid(columns.next().ok_or(SCAN_FAILED)?)?,
                )?,
                Some(b"commit") => continue, // gitlink
                _ => return Err(SCAN_FAILED.into()),
            }
        }
        Ok(())
    }
}

pub(crate) fn scan_quarantined_push_for_secrets(
    bare_dir: &Path,
    quarantine_obj_dir: Option<&Path>,
    updates: &[ProposedRefUpdate],
) -> Result<(), String> {
    let scan = Scan {
        bare: bare_dir,
        quarantine: quarantine_obj_dir,
        deadline: Instant::now() + GIT_HELPER_TIMEOUT,
    };
    // Ask for one more than the bound so a truncated walk can never admit a push.
    let limit = format!("--max-count={}", MAX_SCAN_COMMITS + 1);
    for update in updates {
        if update.kind == RefUpdateKind::Delete {
            continue;
        }
        let new = format!("{}^{{commit}}", update.new_oid);
        let old = format!("^{}", update.old_oid);
        let mut args = vec!["rev-list", &limit, &new];
        if update.kind == RefUpdateKind::Create {
            args.extend(["--not", "--all"]);
        } else {
            args.push(&old);
        }
        args.push("--");
        let raw = scan.git(&args, (MAX_SCAN_COMMITS + 1) * 65)?;
        let commits = std::str::from_utf8(&raw).map_err(|_| SCAN_FAILED)?;
        if commits.lines().count() > MAX_SCAN_COMMITS {
            return Err("secret scan: too many commits".into());
        }
        for oid in commits.lines() {
            scan.incoming_commit(&update.ref_name, full_oid(oid.as_bytes())?)?;
        }
    }
    Ok(())
}

pub(crate) fn scan_mirror_refs_for_secrets(
    bare_dir: &Path,
    resolved_refspecs: &[String],
) -> Result<(), String> {
    let bare = bare_dir.canonicalize().map_err(|_| SCAN_FAILED)?;
    let scan = Scan {
        bare: &bare,
        quarantine: None,
        deadline: Instant::now() + GIT_HELPER_TIMEOUT,
    };
    if resolved_refspecs.is_empty() {
        let refs = scan.git(
            &["for-each-ref", "--format=%(refname)"],
            MAX_BUFFERED_RESPONSE_BYTES,
        )?;
        for name in std::str::from_utf8(&refs).map_err(|_| SCAN_FAILED)?.lines() {
            scan.mirror_tip(name)?;
        }
    } else {
        for spec in resolved_refspecs {
            let (source, _) = spec.split_once(':').ok_or(SCAN_FAILED)?;
            let name = source.strip_prefix('+').unwrap_or(source);
            if !name.is_empty() {
                scan.mirror_tip(name)?;
            }
        }
    }
    Ok(())
}
