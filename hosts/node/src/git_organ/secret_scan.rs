//! Literal credentials at the two Git transfer boundaries. A match records only
//! the family and line, never a capture, snippet or copy of the matched value.

use super::GitOrganError;
use super::admission::{
    GIT_HELPER_TIMEOUT, ProposedRefUpdate, RefUpdateKind, git_helper, validate_ref_name,
};
use super::backend::{ChildGuard, MAX_BUFFERED_RESPONSE_BYTES};
use std::collections::HashSet;
use std::fmt;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const MAX_SCAN_COMMITS: usize = 1024;
const MAX_BLOB_BYTES: usize = 2 * 1024 * 1024;
const PUSH_SCAN_TIMEOUT: Duration = Duration::from_secs(25);
const BATCH_BYTES: usize = 8 * 1024 * 1024;
const BATCH_OBJECTS: usize = 4096;
// Limit the number of names in rev-parse argv and commits per buffered diff.
const BATCH_REVISIONS: usize = 256;
// Full SHA-256 name, type, decimal size, spaces and both newlines.
const BATCH_FRAMING: usize = 96;
const TIMED_OUT: &str = "secret scan timed out";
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

fn field<'a>(bytes: &mut &'a [u8], delimiter: u8) -> Result<&'a [u8], String> {
    let end = bytes
        .iter()
        .position(|&b| b == delimiter)
        .ok_or(SCAN_FAILED)?;
    let value = &bytes[..end];
    *bytes = &bytes[end + 1..];
    Ok(value)
}

struct Commit {
    ref_name: String,
    oid: String,
}

// Sets are only for membership. The vectors retain the first ref, commit and
// path in traversal order, including when a merge reports the same blob twice.
#[derive(Default)]
struct Commits {
    seen: HashSet<String>,
    ordered: Vec<Commit>,
}

impl Commits {
    fn add(&mut self, name: &str, oid: &[u8]) -> Result<(), String> {
        let oid = full_oid(oid)?;
        if self.seen.insert(oid.to_owned()) {
            self.ordered.push(Commit {
                ref_name: name.to_owned(),
                oid: oid.to_owned(),
            });
        }
        Ok(())
    }
}

#[derive(Default)]
struct Blobs<'a> {
    seen: HashSet<String>,
    ordered: Vec<Object<'a>>,
}

impl<'a> Blobs<'a> {
    // With rename detection off, every raw record has exactly one path.
    fn change(&mut self, commit: &'a Commit, header: &[u8], path: &[u8]) -> Result<(), String> {
        let mut raw = header.strip_prefix(b":").ok_or(SCAN_FAILED)?;
        let old_mode = field(&mut raw, b' ')?;
        let mode = field(&mut raw, b' ')?;
        let old = full_oid(field(&mut raw, b' ')?)?;
        let oid = field(&mut raw, b' ')?;
        let added = raw == b"A";
        if !matches!(raw, b"A" | b"M" | b"T")
            || !matches!(
                old_mode,
                b"000000" | b"100644" | b"100755" | b"120000" | b"160000"
            )
            || (old_mode == b"000000") != added
            || old.len() != commit.oid.len()
            || old.bytes().all(|b| b == b'0') != added
        {
            return Err(SCAN_FAILED.into());
        }
        self.add(commit, mode, oid, path)
    }

    fn add(
        &mut self,
        commit: &'a Commit,
        mode: &[u8],
        oid: &[u8],
        path: &[u8],
    ) -> Result<(), String> {
        let oid = full_oid(oid)?;
        if oid.len() != commit.oid.len() || path.is_empty() || oid.bytes().all(|b| b == b'0') {
            return Err(SCAN_FAILED.into());
        }
        match mode {
            b"160000" => return Ok(()), // gitlink, not a blob
            b"100644" | b"100755" | b"120000" => (),
            _ => return Err(SCAN_FAILED.into()),
        }
        if !self.seen.contains(oid) {
            self.seen.insert(oid.to_owned());
            self.ordered.push(Object::Blob {
                commit,
                oid: oid.to_owned(),
                path: path.to_vec(),
            });
        }
        Ok(())
    }
}

enum Object<'a> {
    Message(&'a Commit),
    Blob {
        commit: &'a Commit,
        oid: String,
        path: Vec<u8>,
    },
}

impl Object<'_> {
    fn oid(&self) -> &str {
        match self {
            Self::Message(commit) => &commit.oid,
            Self::Blob { oid, .. } => oid,
        }
    }

    // Both cat-file modes use the same header. Accept only the requested
    // full name, type and a canonical decimal size, never Git diagnostics.
    fn header(&self, bytes: &mut &[u8]) -> Result<usize, String> {
        let kind = match self {
            Self::Message(_) => " commit ",
            Self::Blob { .. } => " blob ",
        };
        let size = field(bytes, b'\n')?
            .strip_prefix(self.oid().as_bytes())
            .and_then(|rest| rest.strip_prefix(kind.as_bytes()))
            .ok_or(SCAN_FAILED)?;
        if !size.iter().all(u8::is_ascii_digit) || (size.len() > 1 && size[0] == b'0') {
            return Err(SCAN_FAILED.into());
        }
        std::str::from_utf8(size)
            .map_err(|_| SCAN_FAILED)?
            .parse()
            .map_err(|_| SCAN_FAILED.into())
    }

    fn scan(&self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::Message(commit) => {
                let separator = bytes
                    .windows(2)
                    .position(|w| w == b"\n\n")
                    .ok_or(SCAN_FAILED)?;
                if let Some(hit) = scan_text(&bytes[separator + 2..]) {
                    return Err(finding(&commit.ref_name, &commit.oid, None, hit));
                }
            }
            Self::Blob { commit, path, .. } => {
                if let Some(hit) = scan_bytes_for_secrets(bytes) {
                    return Err(finding(&commit.ref_name, &commit.oid, Some(path), hit));
                }
            }
        }
        Ok(())
    }
}

struct Checked<'a> {
    object: &'a Object<'a>,
    size: usize,
}

fn request<'a>(oids: impl Iterator<Item = &'a str>) -> String {
    let mut input = String::new();
    for oid in oids {
        input.push_str(oid);
        input.push('\n');
    }
    input
}

struct Scan<'a> {
    bare: &'a Path,
    quarantine: Option<&'a Path>,
    // Only pre-receive has an overall budget (inside the door socket timeout).
    deadline: Option<Instant>,
}

impl Scan<'_> {
    fn check_time(&self) -> Result<(), String> {
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(TIMED_OUT.into());
        }
        Ok(())
    }

    // Keep all pipes moving during the timed wait. The guard lives inside
    // the scope so it kills and reaps before the scope joins on any error.
    fn git(&self, args: &[&str], input: &str, limit: usize) -> Result<Zeroizing<Vec<u8>>, String> {
        self.check_time()?;
        let helper_end = Instant::now() + GIT_HELPER_TIMEOUT;
        let deadline = self.deadline.map_or(helper_end, |end| end.min(helper_end));
        let mut cmd = git_helper(self.bare, self.quarantine);
        let diff_tree = args.first() == Some(&"diff-tree");
        cmd.args(args).stdout(Stdio::piped());
        cmd.stderr(if diff_tree {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        if !input.is_empty() {
            cmd.stdin(Stdio::piped());
        }
        // Avoid reallocating (and leaving copies of) object bodies.
        let capacity = if args == ["cat-file", "--batch"] {
            limit + 1
        } else {
            0
        };
        thread::scope(|scope| {
            let mut guard = ChildGuard::spawn(&mut cmd).map_err(|_| SCAN_FAILED)?;
            let (stdin, stdout, stderr) = guard.take_stdio().map_err(|_| SCAN_FAILED)?;
            let stdout = stdout.ok_or(SCAN_FAILED)?;
            let writer =
                stdin.map(|mut pipe| scope.spawn(move || pipe.write_all(input.as_bytes())));
            let reader = scope.spawn(move || {
                let mut bytes = Zeroizing::new(Vec::with_capacity(capacity));
                stdout.take(limit as u64 + 1).read_to_end(&mut bytes)?;
                Ok::<_, std::io::Error>(bytes)
            });
            let diagnostics = stderr.map(|mut pipe| {
                // diff-tree can skip commits and exit zero. Drain in constant
                // space and keep only the byte count, never the diagnostic.
                scope.spawn(move || std::io::copy(&mut pipe, &mut std::io::sink()))
            });
            let status = guard.wait_until(deadline).map_err(|err| match err {
                GitOrganError::Timeout(_) => TIMED_OUT,
                _ => SCAN_FAILED,
            })?;
            if let Some(writer) = writer {
                writer
                    .join()
                    .map_err(|_| SCAN_FAILED)?
                    .map_err(|_| SCAN_FAILED)?;
            }
            let bytes = reader
                .join()
                .map_err(|_| SCAN_FAILED)?
                .map_err(|_| SCAN_FAILED)?;
            if diff_tree && !matches!(diagnostics.ok_or(SCAN_FAILED)?.join(), Ok(Ok(0))) {
                return Err(SCAN_FAILED.into());
            }
            if Instant::now() >= deadline {
                return Err(TIMED_OUT.into());
            }
            if !status.success() || bytes.len() > limit {
                return Err(SCAN_FAILED.into());
            }
            Ok(bytes)
        })
    }

    // Preflight the entire set before requesting any bodies, even if it takes
    // multiple batches to learn all the sizes.
    fn check_sizes<'a>(&self, objects: &'a [Object<'a>]) -> Result<Vec<Checked<'a>>, String> {
        let mut checked = Vec::with_capacity(objects.len());
        for chunk in objects.chunks(BATCH_OBJECTS) {
            let input = request(chunk.iter().map(Object::oid));
            let raw = self.git(
                &[
                    "cat-file",
                    "--batch-check=%(objectname) %(objecttype) %(objectsize)",
                ],
                &input,
                chunk.len() * BATCH_FRAMING,
            )?;
            let mut bytes = raw.as_slice();
            for object in chunk {
                let size = object.header(&mut bytes)?;
                match object {
                    Object::Blob { .. } if size > MAX_BLOB_BYTES => {
                        return Err("secret scan: blob exceeds 2 MiB".into());
                    }
                    Object::Message(_) if size > MAX_BUFFERED_RESPONSE_BYTES => {
                        return Err(SCAN_FAILED.into());
                    }
                    _ => checked.push(Checked { object, size }),
                }
            }
            if !bytes.is_empty() {
                return Err(SCAN_FAILED.into());
            }
        }
        Ok(checked)
    }

    fn scan_objects(&self, objects: &[Object<'_>]) -> Result<(), String> {
        let checked = self.check_sizes(objects)?;
        let mut pending = checked.as_slice();
        while !pending.is_empty() {
            // Bound tiny-object framing too. A valid commit larger than the
            // payload budget gets its own batch, still bounded by its check.
            let mut payload = 0;
            let mut count = 0;
            for item in pending.iter().take(BATCH_OBJECTS) {
                if count != 0 && payload + item.size > BATCH_BYTES {
                    break;
                }
                payload += item.size;
                count += 1;
            }
            let (chunk, rest) = pending.split_at(count);
            let input = request(chunk.iter().map(|item| item.object.oid()));
            let raw = self.git(
                &["cat-file", "--batch"],
                &input,
                payload + count * BATCH_FRAMING,
            )?;
            let mut bytes = raw.as_slice();
            for item in chunk {
                if item.object.header(&mut bytes)? != item.size {
                    return Err(SCAN_FAILED.into());
                }
                let (body, tail) = bytes.split_at_checked(item.size).ok_or(SCAN_FAILED)?;
                bytes = tail.strip_prefix(b"\n").ok_or(SCAN_FAILED)?;
                item.object.scan(body)?;
                self.check_time()?;
            }
            if !bytes.is_empty() {
                return Err(SCAN_FAILED.into());
            }
            pending = rest;
        }
        self.check_time()
    }

    fn messages(&self, commits: &[Commit]) -> Result<(), String> {
        let messages: Vec<_> = commits.iter().map(Object::Message).collect();
        self.scan_objects(&messages)
    }

    fn incoming(&self, updates: &[ProposedRefUpdate]) -> Result<Vec<Commit>, String> {
        let mut commits = Commits::default();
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
            let raw = self.git(&args, "", (MAX_SCAN_COMMITS + 1) * 65)?;
            let mut bytes = raw.as_slice();
            let mut count = 0;
            while !bytes.is_empty() {
                count += 1;
                if count > MAX_SCAN_COMMITS {
                    return Err("secret scan: too many commits".into());
                }
                commits.add(&update.ref_name, field(&mut bytes, b'\n')?)?;
            }
        }
        Ok(commits.ordered)
    }

    fn changes<'a>(&self, commits: &'a [Commit], blobs: &mut Blobs<'a>) -> Result<(), String> {
        let input = request(commits.iter().map(|c| c.oid.as_str()));
        let diff = self.git(
            &[
                "diff-tree",
                "--stdin",
                "-r",
                "--root",
                "-m",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                "--diff-filter=AMT",
                "--always",
            ],
            &input,
            MAX_BUFFERED_RESPONSE_BYTES,
        )?;
        // --always gives even a filtered commit a header. Only -m can
        // repeat the current header; every new one must be the next input.
        let mut next_idx = 0;
        let mut current: Option<&Commit> = None;
        let mut bytes = diff.as_slice();
        while !bytes.is_empty() {
            let record = field(&mut bytes, 0)?;
            if record.starts_with(b":") {
                let commit = current.ok_or(SCAN_FAILED)?;
                let path = field(&mut bytes, 0)?;
                blobs.change(commit, record, path)?;
                continue;
            }
            let oid = full_oid(record)?;
            if current.is_some_and(|c| c.oid == oid) {
                continue;
            }
            let next = commits.get(next_idx).ok_or(SCAN_FAILED)?;
            if next.oid != oid {
                return Err(SCAN_FAILED.into());
            }
            current = Some(next);
            next_idx += 1;
        }
        if next_idx != commits.len() {
            return Err(SCAN_FAILED.into());
        }
        Ok(())
    }

    fn all_tips(&self) -> Result<Vec<Commit>, String> {
        let refs = self.git(
            &[
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(*objectname)%00%(*objecttype)",
            ],
            "",
            MAX_BUFFERED_RESPONSE_BYTES,
        )?;
        let mut commits = Commits::default();
        let mut bytes = refs.as_slice();
        while !bytes.is_empty() {
            let mut line = field(&mut bytes, b'\n')?;
            let name = std::str::from_utf8(field(&mut line, 0)?).map_err(|_| SCAN_FAILED)?;
            validate_ref_name(name).map_err(|_| SCAN_FAILED)?;
            let oid = full_oid(field(&mut line, 0)?)?;
            let kind = field(&mut line, 0)?;
            let peeled = field(&mut line, 0)?;
            match (kind, line) {
                (b"commit", b"") if peeled.is_empty() => commits.add(name, oid.as_bytes())?,
                (b"tag", b"commit") => commits.add(name, peeled)?,
                // Starred atoms can peel just one level of a tag of a tag.
                (b"tag", b"tag") => {
                    let target = format!("{}^{{commit}}", full_oid(peeled)?);
                    let tip = self.git(&["rev-parse", "--verify", &target], "", 65)?;
                    commits.add(name, tip.strip_suffix(b"\n").ok_or(SCAN_FAILED)?)?;
                }
                _ => return Err(SCAN_FAILED.into()),
            }
        }
        Ok(commits.ordered)
    }

    fn explicit_tips(&self, specs: &[String]) -> Result<Vec<Commit>, String> {
        let mut names = Vec::new();
        for spec in specs {
            let (source, _) = spec.split_once(':').ok_or(SCAN_FAILED)?;
            let name = source.strip_prefix('+').unwrap_or(source);
            if !name.is_empty() {
                validate_ref_name(name).map_err(|_| SCAN_FAILED)?;
                names.push(name);
            }
        }
        // Bound argv and require exactly one full commit per source. In
        // particular --revs-only must not silently skip a missing name.
        let mut commits = Commits::default();
        for chunk in names.chunks(BATCH_REVISIONS) {
            let revs: Vec<_> = chunk
                .iter()
                .map(|name| format!("{name}^{{commit}}"))
                .collect();
            let mut args = vec!["rev-parse", "--revs-only"];
            args.extend(revs.iter().map(String::as_str));
            let raw = self.git(&args, "", chunk.len() * 65)?;
            let mut bytes = raw.as_slice();
            for name in chunk {
                commits.add(name, field(&mut bytes, b'\n')?)?;
            }
            if !bytes.is_empty() {
                return Err(SCAN_FAILED.into());
            }
        }
        Ok(commits.ordered)
    }

    // No remote negotiation: even unchanged files in the tip can be new to
    // the destination. Walk the snapshot, not just the last diff.
    fn snapshot<'a>(&self, commit: &'a Commit, blobs: &mut Blobs<'a>) -> Result<(), String> {
        let tree = self.git(
            &["ls-tree", "-r", "-z", &commit.oid],
            "",
            MAX_BUFFERED_RESPONSE_BYTES,
        )?;
        let mut bytes = tree.as_slice();
        while !bytes.is_empty() {
            let mut path = field(&mut bytes, 0)?;
            let mut header = field(&mut path, b'\t')?;
            let mode = field(&mut header, b' ')?;
            let kind = field(&mut header, b' ')?;
            let expected: &[u8] = if mode == b"160000" {
                b"commit"
            } else {
                b"blob"
            };
            if kind != expected {
                return Err(SCAN_FAILED.into());
            }
            blobs.add(commit, mode, header, path)?;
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
        deadline: Some(Instant::now() + PUSH_SCAN_TIMEOUT),
    };
    let commits = scan.incoming(updates)?;
    scan.messages(&commits)?;
    let mut blobs = Blobs::default();
    for chunk in commits.chunks(BATCH_REVISIONS) {
        scan.changes(chunk, &mut blobs)?;
    }
    scan.scan_objects(&blobs.ordered)
}

pub(crate) fn scan_mirror_refs_for_secrets(
    bare_dir: &Path,
    resolved_refspecs: &[String],
) -> Result<(), String> {
    let bare = bare_dir.canonicalize().map_err(|_| SCAN_FAILED)?;
    let scan = Scan {
        bare: &bare,
        quarantine: None,
        deadline: None,
    };
    let commits = if resolved_refspecs.is_empty() {
        scan.all_tips()?
    } else {
        scan.explicit_tips(resolved_refspecs)?
    };
    scan.messages(&commits)?;
    let mut blobs = Blobs::default();
    for commit in &commits {
        scan.snapshot(commit, &mut blobs)?;
    }
    scan.scan_objects(&blobs.ordered)
}
