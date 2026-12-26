//! Host-kept books for the loopback MCP HTTP door (`the-home-serves-its-mcp-door-on-loopback-with-host-kept-books`):
//! - Stores the single trusted `issuer`, required `scope`, optional allowed `origins`, and a table
//!   mapping each bearer's domain-separated BLAKE3 digest to its ONE keyed seat
//!   (`issuer`, `subject`, `scope`, `key_folder`, `place`) and `revoked` flag.
//! - NEVER stores raw bearer bytes — only their 64-char lowercase hex BLAKE3 digest.
//! - Read fresh from disk on every request with fail-closed validation and constant-time digest
//!   comparison; zero credential or revocation caching across requests.

use super::access::{
    Access, Configured, Resource, Seat, Token, parse_origin, parse_url, valid_scope, valid_subject,
};
use super::parse_json_unique;
use crate::{DEFAULT_BUDGET, Replies, Server};
use host_door_client::OwnKey;
use host_node::forms::Forms;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::net::SocketAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Domain separation context for host-kept bearer digests.
const BEARER_DIGEST_CTX: &str = "oneiron.host.mcp.http.bearer.v1";

/// Schema version of `<keys>/mcp-books.json`.
pub const BOOKS_VERSION: u32 = 1;

/// Default required scope when creating a new books file without `--scope`.
pub const DEFAULT_SCOPE: &str = "mcp";

/// Cap on idle per-seat `Replies` paging buffers retained across requests.
const MAX_REPLY_BUFFERS: usize = 256;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Whether `token` satisfies the exact HTTP `Bearer` token syntax admitted by `routes::parse_bearer`.
pub fn valid_bearer(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b',' | b';' | b'"' | b'\\'))
}

/// Domain-separated 32-byte BLAKE3 digest of `(issuer, bearer)`.
/// Raw bearers are never kept in this type or serialized to disk.
#[derive(Clone, Copy, PartialOrd, Ord, Hash)]
pub struct BearerDigest([u8; 32]);

impl BearerDigest {
    /// Compute the issuer-bound BLAKE3 digest of a raw bearer token.
    pub fn for_bearer(issuer: &str, bearer: &str) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key(BEARER_DIGEST_CTX);
        hasher.update(&(issuer.len() as u64).to_le_bytes());
        hasher.update(issuer.as_bytes());
        hasher.update(&(bearer.len() as u64).to_le_bytes());
        hasher.update(bearer.as_bytes());
        Self(*hasher.finalize().as_bytes())
    }

    /// Parse a canonical 64-character lowercase hexadecimal digest.
    pub fn from_hex(raw: &str) -> io::Result<Self> {
        let bytes = raw.as_bytes();
        if bytes.len() != 64 {
            return Err(invalid_data("bearer digest must be 64 lowercase hex chars"));
        }
        let mut out = [0u8; 32];
        for (i, chunk) in bytes.chunks_exact(2).enumerate() {
            let hi = lower_hex_nibble(chunk[0])
                .ok_or_else(|| invalid_data("bearer digest must be lowercase hex"))?;
            let lo = lower_hex_nibble(chunk[1])
                .ok_or_else(|| invalid_data("bearer digest must be lowercase hex"))?;
            out[i] = (hi << 4) | lo;
        }
        Ok(Self(out))
    }

    /// Encode as 64 lowercase hexadecimal characters.
    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &b in &self.0 {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }

    /// Constant-time equality over all 32 digest bytes.
    pub fn ct_eq(&self, other: &Self) -> bool {
        let mut diff = 0u8;
        for (a, b) in self.0.iter().zip(other.0.iter()) {
            diff |= a ^ b;
        }
        diff == 0
    }
}

impl PartialEq for BearerDigest {
    fn eq(&self, other: &Self) -> bool {
        self.ct_eq(other)
    }
}

impl Eq for BearerDigest {}

impl fmt::Debug for BearerDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("BearerDigest").field(&self.to_hex()).finish()
    }
}

impl fmt::Display for BearerDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for BearerDigest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for BearerDigest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_hex(&text).map_err(serde::de::Error::custom)
    }
}

fn lower_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

/// One entry in the host-kept books: a bearer digest bound to its ONE keyed seat and revoked state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatEntry {
    pub digest: BearerDigest,
    pub issuer: String,
    pub subject: String,
    pub scope: String,
    pub key_folder: PathBuf,
    pub place: String,
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
}

/// Host-kept MCP HTTP books stored in `<keys>/mcp-books.json` (mode `0o600`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Books {
    pub version: u32,
    pub issuer: String,
    pub scope: String,
    #[serde(default)]
    pub origins: Vec<String>,
    #[serde(default)]
    pub entries: Vec<SeatEntry>,
}

impl Books {
    /// Create a validated empty books record for `issuer`, `scope`, and exact allowed `origins`.
    pub fn new(issuer: String, scope: String, origins: Vec<String>) -> io::Result<Self> {
        let books = Self {
            version: BOOKS_VERSION,
            issuer,
            scope,
            origins,
            entries: Vec::new(),
        };
        books.validate()?;
        Ok(books)
    }

    /// Read and validate `<keys>/mcp-books.json` fresh from disk. Refuses symlinks, duplicate
    /// JSON object keys, unknown fields, duplicate digests, or inconsistent seat bindings.
    pub fn load(path: &Path) -> io::Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.file_type().is_file() {
            return Err(invalid_data("books path must be a regular file"));
        }
        let raw = fs::read_to_string(path)?;
        let value = parse_json_unique(&raw)
            .map_err(|_| invalid_data("books JSON is invalid or has duplicate keys"))?;
        let books: Self = serde_json::from_value(value)
            .map_err(|e| invalid_data(format!("books schema invalid: {e}")))?;
        books.validate()?;
        Ok(books)
    }

    /// Validate every invariant of the books file. Fails closed on any violation.
    pub fn validate(&self) -> io::Result<()> {
        if self.version != BOOKS_VERSION {
            return Err(invalid_data(format!(
                "unsupported books version {}",
                self.version
            )));
        }
        if parse_url(&self.issuer, false).is_none() {
            return Err(invalid_data("books issuer must be a valid http(s) URL"));
        }
        if !valid_scope(&self.scope) {
            return Err(invalid_data("books scope is invalid"));
        }
        for origin in &self.origins {
            if parse_origin(origin).is_none() {
                return Err(invalid_data(format!(
                    "books origin is invalid or wildcard: {origin:?}"
                )));
            }
        }
        let mut seen_digests = BTreeSet::new();
        let mut seat_bindings: BTreeMap<(&str, &str, &str), (&Path, &str)> = BTreeMap::new();
        for entry in &self.entries {
            validate_entry(entry)?;
            if !seen_digests.insert(entry.digest) {
                return Err(invalid_data(
                    "books file contains duplicate bearer digest entry",
                ));
            }
            let key = (
                entry.issuer.as_str(),
                entry.subject.as_str(),
                entry.scope.as_str(),
            );
            let target = (entry.key_folder.as_path(), entry.place.as_str());
            if let Some(&existing) = seat_bindings.get(&key) {
                if existing.1 != target.1 || !same_folder(existing.0, target.0) {
                    return Err(invalid_data(
                        "books file binds one (issuer, subject, scope) to conflicting seats",
                    ));
                }
            } else {
                seat_bindings.insert(key, target);
            }
        }
        Ok(())
    }

    /// Serialize and atomically replace `path` with mode `0o600`.
    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        if let Ok(meta) = fs::symlink_metadata(path)
            && !meta.file_type().is_file()
        {
            return Err(invalid_data("books path exists and is not a regular file"));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| invalid_data(format!("books serialize error: {e}")))?;
        bytes.push(b'\n');
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".mcp-books.json.tmp.{}.{seq}", std::process::id()));
        let write_result = (|| -> io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        write_result
    }

    /// Run a read-modify-write operation serialized by an exclusive lockfile beside `path`.
    pub fn with_lock<T>(path: &Path, op: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let lock_path = parent.join(".mcp-books.lock");
        if let Ok(meta) = fs::symlink_metadata(&lock_path)
            && !meta.file_type().is_file()
        {
            return Err(invalid_data("books lock path is not a regular file"));
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .open(&lock_path)?;
        lock.lock()?;
        let out = op();
        let _ = lock.unlock();
        out
    }

    /// Update issuer and optionally scope and allowed origins, preserving existing entries.
    pub fn set_issuer(
        &mut self,
        issuer: String,
        scope: Option<String>,
        origins: Option<Vec<String>>,
    ) -> io::Result<()> {
        let mut next = self.clone();
        next.issuer = issuer;
        if let Some(scope) = scope {
            next.scope = scope;
        }
        if let Some(origins) = origins {
            next.origins = origins;
        }
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Add one validated seat entry. Refuses relative key folders, duplicate digests, conflicting
    /// seat bindings, or a key folder pointing at the vault's Owner keys directory. Canonicalizes
    /// existing absolute key folders so two spellings of one folder store the same path.
    pub fn add_entry(
        &mut self,
        mut entry: SeatEntry,
        owner_keys_dir: Option<&Path>,
    ) -> io::Result<()> {
        validate_entry(&entry)?;
        if let Ok(canonical) = fs::canonicalize(&entry.key_folder) {
            entry.key_folder = canonical;
        }
        if let Some(owner_keys) = owner_keys_dir
            && same_folder(&entry.key_folder, owner_keys)
        {
            return Err(invalid_input(
                "seat key folder must not be the vault's Owner keys directory",
            ));
        }
        let mut next = self.clone();
        next.entries.push(entry);
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Mark the entry with `digest` as revoked. Returns `true` if matched, `false` if absent.
    pub fn revoke_by_digest(&mut self, digest: &BearerDigest) -> bool {
        let mut found = false;
        for entry in &mut self.entries {
            if entry.digest.ct_eq(digest) {
                entry.revoked = true;
                found = true;
            }
        }
        found
    }

    /// Mark all entries matching `(issuer, subject, scope)` as revoked and return their digests.
    pub fn revoke_by_subject(
        &mut self,
        issuer: Option<&str>,
        subject: &str,
        scope: Option<&str>,
    ) -> Vec<BearerDigest> {
        let mut revoked = Vec::new();
        for entry in &mut self.entries {
            let issuer_ok = issuer.is_none_or(|want| entry.issuer == want);
            let scope_ok = scope.is_none_or(|want| entry.scope == want);
            if issuer_ok && entry.subject == subject && scope_ok {
                entry.revoked = true;
                revoked.push(entry.digest);
            }
        }
        revoked
    }

    /// Build and strictly validate the loopback [`Resource`] for one bound socket address.
    pub fn resource_for(&self, bound: SocketAddr) -> io::Result<Resource> {
        self.validate()?;
        let resource = Resource {
            endpoint: format!("http://{bound}/mcp"),
            metadata_url: format!("http://{bound}/.well-known/oauth-protected-resource"),
            origins: self.origins.clone(),
            issuer: self.issuer.clone(),
            scope: self.scope.clone(),
        };
        Configured::parse_strict_loopback(&resource, bound).map_err(invalid_input)?;
        Ok(resource)
    }

    /// Look up one presented bearer against `issuer` using constant-time digest comparison across
    /// every entry. Never short-circuits on match.
    pub fn lookup_token(&self, issuer: &str, bearer: &str, endpoint: &str) -> Option<Token> {
        if self.issuer != issuer || !valid_bearer(bearer) {
            return None;
        }
        let wanted = BearerDigest::for_bearer(issuer, bearer);
        let mut matched: Option<&SeatEntry> = None;
        for entry in &self.entries {
            let digest_ok = entry.digest.ct_eq(&wanted);
            if digest_ok && entry.issuer == issuer {
                matched = Some(entry);
            }
        }
        let entry = matched?;
        Some(Token {
            issuer: entry.issuer.clone(),
            subject: entry.subject.clone(),
            audience: endpoint.to_string(),
            scopes: vec![entry.scope.clone()],
            expires_at: entry.expires_at.unwrap_or(u64::MAX),
            active: true,
            revoked: entry.revoked,
        })
    }

    /// Resolve the ONE active (non-revoked) seat binding for `(issuer, subject, scope)`.
    pub fn resolve_seat_entry(
        &self,
        issuer: &str,
        subject: &str,
        scope: &str,
    ) -> Option<&SeatEntry> {
        if self.issuer != issuer || self.scope != scope {
            return None;
        }
        let mut found: Option<&SeatEntry> = None;
        for entry in &self.entries {
            if !entry.revoked
                && entry.issuer == issuer
                && entry.subject == subject
                && entry.scope == scope
            {
                if let Some(prev) = found {
                    if !same_folder(&prev.key_folder, &entry.key_folder)
                        || prev.place != entry.place
                    {
                        return None;
                    }
                } else {
                    found = Some(entry);
                }
            }
        }
        found
    }
}

/// Validates every field of one [`SeatEntry`].
pub fn validate_entry(entry: &SeatEntry) -> io::Result<()> {
    if parse_url(&entry.issuer, false).is_none() {
        return Err(invalid_data(
            "seat entry issuer must be a valid http(s) URL",
        ));
    }
    if !valid_subject(&entry.subject) {
        return Err(invalid_data("seat entry subject is invalid"));
    }
    if !valid_scope(&entry.scope) {
        return Err(invalid_data("seat entry scope is invalid"));
    }
    if entry.key_folder.as_os_str().is_empty() {
        return Err(invalid_data("seat entry key_folder must not be empty"));
    }
    if !entry.key_folder.is_absolute() {
        return Err(invalid_data(format!(
            "seat entry key_folder must be an absolute path (refused relative path {:?})",
            entry.key_folder
        )));
    }
    let parsed_place = parse_json_unique(&entry.place)
        .map_err(|_| invalid_data("seat entry place must be valid JSON without duplicate keys"))?;
    if !parsed_place
        .as_object()
        .is_some_and(|fields| !fields.is_empty())
    {
        return Err(invalid_data(
            "seat entry place must be a non-empty JSON object",
        ));
    }
    Ok(())
}

/// Resolve and canonicalize a seat key folder path as opened by the caller, returning its
/// canonical absolute directory path.
pub fn canonical_key_folder(raw: &Path) -> io::Result<PathBuf> {
    if raw.as_os_str().is_empty() {
        return Err(invalid_input("seat key folder must not be empty"));
    }
    let canonical = fs::canonicalize(raw)?;
    if !canonical.is_absolute() {
        return Err(invalid_data("canonical seat key folder must be absolute"));
    }
    if !fs::metadata(&canonical)?.is_dir() {
        return Err(invalid_input(format!(
            "seat key folder is not a directory: {}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

/// Canonicalize a place JSON string (verifying it is a non-empty JSON object without duplicate
/// keys).
pub fn canonical_place_json(raw: &str) -> io::Result<String> {
    let parsed = parse_json_unique(raw)
        .map_err(|_| invalid_input("place must be valid JSON without duplicate keys"))?;
    if !parsed.as_object().is_some_and(|fields| !fields.is_empty()) {
        return Err(invalid_input("place must be a non-empty JSON object"));
    }
    serde_json::to_string(&parsed).map_err(|e| invalid_input(format!("place JSON error: {e}")))
}

fn same_folder(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Per-request [`Access`] backed by fresh disk reads of `<keys>/mcp-books.json`.
/// Never caches bearers, digests, revoked flags, or seat keys across requests.
pub struct BooksAccess {
    books_path: PathBuf,
    owner_keys_dir: PathBuf,
    seat_door: PathBuf,
    forms: Forms,
    endpoint: String,
    replies_pool: Arc<Mutex<BTreeMap<(String, String, String), Replies>>>,
    active: Option<Seat>,
}

impl BooksAccess {
    pub fn new(
        books_path: PathBuf,
        owner_keys_dir: PathBuf,
        seat_door: PathBuf,
        forms: Forms,
        endpoint: String,
        replies_pool: Arc<Mutex<BTreeMap<(String, String, String), Replies>>>,
    ) -> Self {
        Self {
            books_path,
            owner_keys_dir,
            seat_door,
            forms,
            endpoint,
            replies_pool,
            active: None,
        }
    }

    fn release_active(&mut self) {
        self.active = None;
    }
}

impl Access for BooksAccess {
    fn lookup(&mut self, issuer: &str, bearer: &str) -> Option<Token> {
        self.release_active();
        let books = Books::load(&self.books_path).ok()?;
        let token = books.lookup_token(issuer, bearer, &self.endpoint)?;
        if token.revoked {
            // Drop any in-memory page buffer for a seat that has no remaining active bearer.
            for scope in &token.scopes {
                if books
                    .resolve_seat_entry(&token.issuer, &token.subject, scope)
                    .is_none()
                {
                    let mut pool = self
                        .replies_pool
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    pool.remove(&(token.issuer.clone(), token.subject.clone(), scope.clone()));
                }
            }
        }
        Some(token)
    }

    fn seat(&mut self, issuer: &str, subject: &str, scope: &str) -> Option<&Seat> {
        self.release_active();
        let books = Books::load(&self.books_path).ok()?;
        let entry = books.resolve_seat_entry(issuer, subject, scope)?;
        if !entry.key_folder.is_absolute() || same_folder(&entry.key_folder, &self.owner_keys_dir) {
            return None;
        }
        let key = OwnKey::open(&entry.key_folder).ok()?;
        let seat_key = (
            entry.issuer.clone(),
            entry.subject.clone(),
            entry.scope.clone(),
        );
        let replies = {
            let mut pool = self
                .replies_pool
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(existing) = pool.get(&seat_key) {
                existing.touch();
                existing.shared()
            } else {
                // Evict the least-recently-used idle buffer (falling back to overall LRU if every
                // pooled entry has an in-flight handle) so an admitted seat is always pooled within
                // `MAX_REPLY_BUFFERS` and never issues an unresolvable continuation cursor.
                while pool.len() >= MAX_REPLY_BUFFERS {
                    let victim = pool
                        .iter()
                        .filter(|(_, r)| r.is_idle())
                        .min_by_key(|(_, r)| r.last_used())
                        .or_else(|| pool.iter().min_by_key(|(_, r)| r.last_used()))
                        .map(|(k, _)| k.clone());
                    match victim {
                        Some(key) => {
                            pool.remove(&key);
                        }
                        None => break,
                    }
                }
                let fresh = Replies::new(DEFAULT_BUDGET);
                pool.insert(seat_key, fresh.shared());
                fresh
            }
        };
        let server = Server {
            door: self.seat_door.clone(),
            key: Some(key),
            folder: Some(entry.key_folder.clone()),
            place: Some(entry.place.clone()),
            forms: self.forms.clone(),
        };
        self.active = Some(Seat {
            issuer: entry.issuer.clone(),
            subject: entry.subject.clone(),
            scope: entry.scope.clone(),
            server,
            replies,
        });
        self.active.as_ref()
    }
}

fn invalid_data(msg: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, msg.into())
}

fn invalid_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, msg.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "host-mcp-books-{tag}-{}-{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_entry(
        issuer: &str,
        bearer: &str,
        subject: &str,
        scope: &str,
        key_folder: PathBuf,
    ) -> SeatEntry {
        SeatEntry {
            digest: BearerDigest::for_bearer(issuer, bearer),
            issuer: issuer.into(),
            subject: subject.into(),
            scope: scope.into(),
            key_folder,
            place: r#"{"world":"w1"}"#.into(),
            revoked: false,
            expires_at: None,
        }
    }

    #[test]
    fn books_store_only_digests_and_read_revocations_fresh_from_disk() {
        let dir = temp_dir("fresh");
        let keys_dir = dir.join("keys");
        let seat_dir = dir.join("seat-alice");
        fs::create_dir_all(&keys_dir).unwrap();
        fs::create_dir_all(&seat_dir).unwrap();
        let _ = OwnKey::make(&seat_dir).unwrap();
        let books_path = keys_dir.join("mcp-books.json");

        let issuer = "https://front.example.test";
        let bearer_a = "bearer-secret-alpha-12345";
        let bearer_b = "bearer-secret-beta-67890";
        let mut books = Books::new(issuer.into(), DEFAULT_SCOPE.into(), vec![]).unwrap();
        books
            .add_entry(
                sample_entry(issuer, bearer_a, "alice", DEFAULT_SCOPE, seat_dir.clone()),
                Some(&keys_dir),
            )
            .unwrap();
        books
            .add_entry(
                sample_entry(issuer, bearer_b, "bob", "other-scope", seat_dir.clone()),
                Some(&keys_dir),
            )
            .unwrap();
        books.save_atomic(&books_path).unwrap();

        // Mode 0600 and zero raw bearer bytes on disk.
        let mode = fs::metadata(&books_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let bytes = fs::read(&books_path).unwrap();
        assert!(
            !bytes
                .windows(bearer_a.len())
                .any(|w| w == bearer_a.as_bytes())
        );
        assert!(
            !bytes
                .windows(bearer_b.len())
                .any(|w| w == bearer_b.as_bytes())
        );
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains(&BearerDigest::for_bearer(issuer, bearer_a).to_hex()));
        assert!(text.contains(&BearerDigest::for_bearer(issuer, bearer_b).to_hex()));

        // Fresh lookup works, then immediate revocation on disk takes effect on the next lookup.
        let pool = Arc::new(Mutex::new(BTreeMap::new()));
        let mut access = BooksAccess::new(
            books_path.clone(),
            keys_dir.clone(),
            dir.join("seats"),
            Forms::walked(&[]),
            "http://127.0.0.1:41234/mcp".into(),
            pool,
        );
        let tok = access.lookup(issuer, bearer_a).expect("active bearer");
        assert!(!tok.revoked);
        assert_eq!(tok.subject, "alice");
        assert!(access.seat(issuer, "alice", DEFAULT_SCOPE).is_some());

        // Revoke on disk and re-query the SAME BooksAccess instance with zero restart.
        let mut reloaded = Books::load(&books_path).unwrap();
        assert!(reloaded.revoke_by_digest(&BearerDigest::for_bearer(issuer, bearer_a)));
        reloaded.save_atomic(&books_path).unwrap();

        let after = access
            .lookup(issuer, bearer_a)
            .expect("revoked token record");
        assert!(after.revoked);
        assert!(access.seat(issuer, "alice", DEFAULT_SCOPE).is_none());
        assert!(access.lookup(issuer, "unknown-bearer").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn books_fail_closed_on_duplicates_conflicts_symlinks_and_owner_keys() {
        let dir = temp_dir("fail-closed");
        let keys_dir = dir.join("keys");
        let seat_a = dir.join("seat-a");
        let seat_b = dir.join("seat-b");
        fs::create_dir_all(&keys_dir).unwrap();
        fs::create_dir_all(&seat_a).unwrap();
        fs::create_dir_all(&seat_b).unwrap();
        let issuer = "https://front.example.test";

        // Reject owner keys dir as seat key folder.
        let mut books = Books::new(issuer.into(), DEFAULT_SCOPE.into(), vec![]).unwrap();
        assert!(
            books
                .add_entry(
                    sample_entry(
                        issuer,
                        "tok-owner",
                        "alice",
                        DEFAULT_SCOPE,
                        keys_dir.clone()
                    ),
                    Some(&keys_dir),
                )
                .is_err()
        );

        // Reject duplicate digest.
        let e1 = sample_entry(issuer, "tok-1", "alice", DEFAULT_SCOPE, seat_a.clone());
        books.add_entry(e1.clone(), Some(&keys_dir)).unwrap();
        assert!(books.add_entry(e1, Some(&keys_dir)).is_err());

        // Reject conflicting seat folder for same (issuer, subject, scope).
        let conflict = sample_entry(issuer, "tok-2", "alice", DEFAULT_SCOPE, seat_b);
        assert!(books.add_entry(conflict, Some(&keys_dir)).is_err());

        // Reject symlink at books path.
        let real = keys_dir.join("real.json");
        books.save_atomic(&real).unwrap();
        let link = keys_dir.join("link.json");
        symlink(&real, &link).unwrap();
        assert!(Books::load(&link).is_err());

        // Reject duplicate JSON keys and unknown fields on disk.
        let dup_json = keys_dir.join("dup.json");
        fs::write(
            &dup_json,
            r#"{"version":1,"issuer":"https://a.test","issuer":"https://b.test","scope":"mcp","entries":[]}"#,
        )
        .unwrap();
        assert!(Books::load(&dup_json).is_err());

        let unknown_field = keys_dir.join("unknown.json");
        fs::write(
            &unknown_field,
            r#"{"version":1,"issuer":"https://a.test","scope":"mcp","extra":true,"entries":[]}"#,
        )
        .unwrap();
        assert!(Books::load(&unknown_field).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn books_load_refuses_relative_key_folder_by_name() {
        let dir = temp_dir("rel-refused");
        let books_path = dir.join("mcp-books.json");
        let digest = BearerDigest::for_bearer("https://front.example.test", "tok-rel").to_hex();
        let payload = serde_json::json!({
            "version": 1,
            "issuer": "https://front.example.test",
            "scope": "mcp",
            "origins": [],
            "entries": [{
                "digest": digest,
                "issuer": "https://front.example.test",
                "subject": "alice",
                "scope": "mcp",
                "key_folder": "relative/seat-alice",
                "place": r#"{"world":"w1"}"#,
                "revoked": false,
            }],
        });
        fs::write(&books_path, serde_json::to_vec(&payload).unwrap()).unwrap();
        let err = Books::load(&books_path).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("relative/seat-alice"),
            "error must name the refused relative path: {msg}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_seat_entry_requires_matching_books_scope() {
        let dir = temp_dir("scope-check");
        let seat_dir = dir.join("seat-alice");
        fs::create_dir_all(&seat_dir).unwrap();
        let issuer = "https://front.example.test";
        let mut books = Books::new(issuer.into(), DEFAULT_SCOPE.into(), vec![]).unwrap();
        books
            .add_entry(
                sample_entry(issuer, "tok-mcp", "alice", DEFAULT_SCOPE, seat_dir.clone()),
                None,
            )
            .unwrap();
        books
            .add_entry(
                sample_entry(issuer, "tok-other", "alice", "other-scope", seat_dir),
                None,
            )
            .unwrap();

        assert!(
            books
                .resolve_seat_entry(issuer, "alice", DEFAULT_SCOPE)
                .is_some()
        );
        assert!(
            books
                .resolve_seat_entry(issuer, "alice", "other-scope")
                .is_none()
        );

        books
            .set_issuer(issuer.into(), Some("mcp:narrow".into()), None)
            .unwrap();
        assert!(
            books
                .resolve_seat_entry(issuer, "alice", DEFAULT_SCOPE)
                .is_none()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overlapping_books_access_handles_share_one_locked_replies() {
        let dir = temp_dir("shared-replies");
        let keys_dir = dir.join("keys");
        let seat_dir = dir.join("seat-alice");
        fs::create_dir_all(&keys_dir).unwrap();
        fs::create_dir_all(&seat_dir).unwrap();
        let _ = OwnKey::make(&seat_dir).unwrap();
        let books_path = keys_dir.join("mcp-books.json");

        let issuer = "https://front.example.test";
        let mut books = Books::new(issuer.into(), DEFAULT_SCOPE.into(), vec![]).unwrap();
        books
            .add_entry(
                sample_entry(issuer, "tok-1", "alice", DEFAULT_SCOPE, seat_dir),
                Some(&keys_dir),
            )
            .unwrap();
        books.save_atomic(&books_path).unwrap();

        let pool = Arc::new(Mutex::new(BTreeMap::new()));
        let make_access = || {
            BooksAccess::new(
                books_path.clone(),
                keys_dir.clone(),
                dir.join("seats"),
                Forms::walked(&[]),
                "http://127.0.0.1:41234/mcp".into(),
                Arc::clone(&pool),
            )
        };

        let mut a1 = make_access();
        let mut a2 = make_access();
        let long_one = serde_json::json!({
            "content": [{"type": "text", "text": format!("ONE-{}", "x".repeat(10_000))}],
            "isError": false
        });
        let long_two = serde_json::json!({
            "content": [{"type": "text", "text": format!("TWO-{}", "y".repeat(10_000))}],
            "isError": false
        });

        let cursor_of = |res: &serde_json::Value| -> String {
            let line = res["content"][0]["text"]
                .as_str()
                .unwrap()
                .lines()
                .next()
                .unwrap();
            line.split_whitespace()
                .find(|w| w.contains('@'))
                .unwrap()
                .trim_end_matches(|c: char| {
                    !c.is_ascii_alphanumeric() && c != '-' && c != '@' && c != '_'
                })
                .to_string()
        };

        let (c1, c2) = {
            let s1 = a1.seat(issuer, "alice", DEFAULT_SCOPE).expect("seat 1");
            let s2 = a2.seat(issuer, "alice", DEFAULT_SCOPE).expect("seat 2");
            let r1 = s1.replies.budgeted(&serde_json::json!(1), long_one);
            let r2 = s2.replies.budgeted(&serde_json::json!(2), long_two);
            (cursor_of(&r1), cursor_of(&r2))
        };
        assert_ne!(c1, c2, "overlapping requests must receive distinct cursors");
        drop(a1);
        drop(a2);

        let mut a3 = make_access();
        let s3 = a3.seat(issuer, "alice", DEFAULT_SCOPE).expect("seat 3");
        let m1 = s3.replies.more(&serde_json::json!(3), &c1);
        let m2 = s3.replies.more(&serde_json::json!(4), &c2);
        assert_eq!(m1["isError"], serde_json::json!(false), "{m1}");
        assert_eq!(m2["isError"], serde_json::json!(false), "{m2}");
        assert!(m1["content"][0]["text"].as_str().unwrap().contains('x'));
        assert!(m2["content"][0]["text"].as_str().unwrap().contains('y'));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_reply_pool_at_cap_never_issues_unresolvable_cursor() {
        let dir = temp_dir("pool-cap-lru");
        let keys_dir = dir.join("keys");
        let recent_dir = dir.join("seat-recent");
        let newcomer_dir = dir.join("seat-newcomer");
        let second_newcomer_dir = dir.join("seat-newcomer-2");
        for d in [&keys_dir, &recent_dir, &newcomer_dir, &second_newcomer_dir] {
            fs::create_dir_all(d).unwrap();
        }
        let _ = OwnKey::make(&recent_dir).unwrap();
        let _ = OwnKey::make(&newcomer_dir).unwrap();
        let _ = OwnKey::make(&second_newcomer_dir).unwrap();
        let books_path = keys_dir.join("mcp-books.json");

        let issuer = "https://front.example.test";
        let mut books = Books::new(issuer.into(), DEFAULT_SCOPE.into(), vec![]).unwrap();
        for (tok, sub, folder) in [
            ("tok-recent", "recent", recent_dir),
            ("tok-newcomer", "newcomer", newcomer_dir),
            ("tok-newcomer-2", "newcomer-2", second_newcomer_dir),
        ] {
            books
                .add_entry(
                    sample_entry(issuer, tok, sub, DEFAULT_SCOPE, folder),
                    Some(&keys_dir),
                )
                .unwrap();
        }
        books.save_atomic(&books_path).unwrap();

        let pool = Arc::new(Mutex::new(BTreeMap::new()));
        let oldest_key = (
            issuer.to_string(),
            "idle-oldest".to_string(),
            DEFAULT_SCOPE.to_string(),
        );
        let recent_key = (
            issuer.to_string(),
            "recent".to_string(),
            DEFAULT_SCOPE.to_string(),
        );
        {
            let mut guard = pool.lock().unwrap();
            // Insert oldest first so it has the smallest LRU timestamp, then recent, then fill to cap.
            guard.insert(oldest_key.clone(), Replies::new(DEFAULT_BUDGET));
            guard.insert(recent_key.clone(), Replies::new(DEFAULT_BUDGET));
            for i in 0..(MAX_REPLY_BUFFERS - 2) {
                guard.insert(
                    (
                        issuer.to_string(),
                        format!("idle-{i:03}"),
                        DEFAULT_SCOPE.to_string(),
                    ),
                    Replies::new(DEFAULT_BUDGET),
                );
            }
            assert_eq!(guard.len(), MAX_REPLY_BUFFERS);
        }

        let make_access = || {
            BooksAccess::new(
                books_path.clone(),
                keys_dir.clone(),
                dir.join("seats"),
                Forms::walked(&[]),
                "http://127.0.0.1:41234/mcp".into(),
                Arc::clone(&pool),
            )
        };
        let extract_cursor = |res: &serde_json::Value| -> String {
            let line = res["content"][0]["text"]
                .as_str()
                .unwrap()
                .lines()
                .next()
                .unwrap();
            line.split_whitespace()
                .find(|w| w.contains('@'))
                .unwrap()
                .trim_end_matches(|c: char| {
                    !c.is_ascii_alphanumeric() && c != '-' && c != '@' && c != '_'
                })
                .to_string()
        };

        // Touch `recent` and cut a cursor so it becomes newer than `idle-oldest`.
        let recent_cursor = {
            let mut a = make_access();
            let s = a
                .seat(issuer, "recent", DEFAULT_SCOPE)
                .expect("recent seat");
            let long = serde_json::json!({
                "content": [{"type": "text", "text": format!("RECENT-{}", "r".repeat(10_000))}],
                "isError": false
            });
            let first = s.replies.budgeted(&serde_json::json!(1), long);
            extract_cursor(&first)
        };

        // Admit a new seat while the pool is already at MAX_REPLY_BUFFERS.
        let newcomer_cursor = {
            let mut a = make_access();
            let s = a
                .seat(issuer, "newcomer", DEFAULT_SCOPE)
                .expect("newcomer seat");
            let long = serde_json::json!({
                "content": [{"type": "text", "text": format!("NEW-{}", "n".repeat(10_000))}],
                "isError": false
            });
            let first = s.replies.budgeted(&serde_json::json!(2), long);
            extract_cursor(&first)
        };

        // Cap is preserved, oldest idle entry was evicted, recent and newcomer are both pooled.
        {
            let guard = pool.lock().unwrap();
            assert_eq!(guard.len(), MAX_REPLY_BUFFERS);
            assert!(
                !guard.contains_key(&oldest_key),
                "least-recently-used idle entry must be evicted"
            );
            assert!(guard.contains_key(&recent_key));
            assert!(guard.contains_key(&(
                issuer.to_string(),
                "newcomer".to_string(),
                DEFAULT_SCOPE.to_string(),
            )));
        }

        // Next request for newcomer MUST resolve the continuation cursor it was just issued.
        {
            let mut a = make_access();
            let s = a
                .seat(issuer, "newcomer", DEFAULT_SCOPE)
                .expect("newcomer follow-up");
            let next = s.replies.more(&serde_json::json!(3), &newcomer_cursor);
            assert_eq!(next["isError"], serde_json::json!(false), "{next}");
            assert!(next["content"][0]["text"].as_str().unwrap().contains('n'));
        }
        // Recently used existing seat's cursor MUST still resolve too.
        {
            let mut a = make_access();
            let s = a
                .seat(issuer, "recent", DEFAULT_SCOPE)
                .expect("recent follow-up");
            let next = s.replies.more(&serde_json::json!(4), &recent_cursor);
            assert_eq!(next["isError"], serde_json::json!(false), "{next}");
            assert!(next["content"][0]["text"].as_str().unwrap().contains('r'));
        }

        // Even if every entry in the pool holds an extra live handle (no idle entries),
        // admitting another seat still evicts overall LRU and pools the newcomer so its cursor resolves.
        let live_handles: Vec<Replies> = {
            let guard = pool.lock().unwrap();
            guard.values().map(Replies::shared).collect()
        };
        let second_cursor = {
            let mut a = make_access();
            let s = a
                .seat(issuer, "newcomer-2", DEFAULT_SCOPE)
                .expect("newcomer-2 seat");
            let long = serde_json::json!({
                "content": [{"type": "text", "text": format!("TWO-{}", "z".repeat(10_000))}],
                "isError": false
            });
            let first = s.replies.budgeted(&serde_json::json!(5), long);
            extract_cursor(&first)
        };
        drop(live_handles);
        assert_eq!(pool.lock().unwrap().len(), MAX_REPLY_BUFFERS);
        {
            let mut a = make_access();
            let s = a
                .seat(issuer, "newcomer-2", DEFAULT_SCOPE)
                .expect("newcomer-2 follow-up");
            let next = s.replies.more(&serde_json::json!(6), &second_cursor);
            assert_eq!(next["isError"], serde_json::json!(false), "{next}");
            assert!(next["content"][0]["text"].as_str().unwrap().contains('z'));
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
