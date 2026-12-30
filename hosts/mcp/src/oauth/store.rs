//! Host-kept OAuth 2.1 state files stored strictly under `<keys>` (mode `0o600`, atomic temp +
//! fsync + rename, exclusive lockfiles, refusing symlinks and duplicate JSON object keys):
//! - `<keys>/mcp-oauth-seats.json`
//! - `<keys>/mcp-oauth-clients.json`
//! - `<keys>/mcp-oauth-state.json`
//!
//! Raw consent codes, authorization codes, access tokens, refresh tokens, and client secrets are
//! never representable in any serialized disk type: only domain-separated 32-byte BLAKE3 digests
//! are persisted.

use super::http::{parse_redirect_uri, valid_scope, valid_subject, validate_redirect_uri};
use super::pkce::validate_code_challenge;
use crate::http::books::{
    BearerDigest, DEFAULT_SCOPE, SeatEntry, canonical_key_folder, canonical_place_json,
    validate_entry,
};
use crate::http::parse_json_unique;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use host_door_client::OwnKey;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use zeroize::Zeroizing;

/// Schema version of the host-kept OAuth JSON files.
pub const OAUTH_STORE_VERSION: u32 = 1;
/// Default maximum number of dynamically registered clients retained in `<keys>/mcp-oauth-clients.json`.
pub const MAX_DCR_CLIENTS: usize = 64;
/// Default TTL (7 days) after which an unused DCR client may be evicted when capacity is reached.
pub const DEFAULT_UNUSED_DCR_CLIENT_TTL_SECS: u64 = 7 * 24 * 3_600;
/// Single-retry grace window in seconds for the immediately-preceding rotated refresh token digest.
pub const REFRESH_GRACE_WINDOW_SECS: u64 = 60;

pub use super::server::{
    list_clients_in, list_connections_in, remove_client_in, revoke_connection_in,
    set_connection_length_in,
};

const CONSENT_CODE_CTX: &str = "oneiron.host.mcp.oauth.consent-code.v1";
const AUTH_CODE_CTX: &str = "oneiron.host.mcp.oauth.auth-code.v1";
const REFRESH_TOKEN_CTX: &str = "oneiron.host.mcp.oauth.refresh-token.v1";
const CLIENT_SECRET_CTX: &str = "oneiron.host.mcp.oauth.client-secret.v1";

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Path to `<keys>/mcp-oauth-seats.json`.
pub fn oauth_seats_in(keys_dir: &Path) -> PathBuf {
    keys_dir.join("mcp-oauth-seats.json")
}

/// Path to `<keys>/mcp-oauth-clients.json`.
pub fn oauth_clients_in(keys_dir: &Path) -> PathBuf {
    keys_dir.join("mcp-oauth-clients.json")
}

/// Path to `<keys>/mcp-oauth-state.json`.
pub fn oauth_state_in(keys_dir: &Path) -> PathBuf {
    keys_dir.join("mcp-oauth-state.json")
}

/// Mints a 256-bit CSPRNG opaque token encoded as 43 unpadded base64url chars in a zeroizing buffer.
pub fn mint_opaque_token() -> io::Result<Zeroizing<String>> {
    let mut raw = Zeroizing::new([0u8; 32]);
    getrandom::getrandom(&mut *raw)
        .map_err(|e| io::Error::other(format!("CSPRNG failure while minting OAuth token: {e}")))?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(*raw)))
}

/// Mints a random non-secret identifier (`<prefix>_<32 lowercase hex chars>`).
pub fn mint_random_id(prefix: &str) -> io::Result<String> {
    let mut raw = [0u8; 16];
    getrandom::getrandom(&mut raw)
        .map_err(|e| io::Error::other(format!("CSPRNG failure while minting OAuth id: {e}")))?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(prefix.len() + 1 + 32);
    out.push_str(prefix);
    out.push('_');
    for b in raw {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialOrd, Ord, Hash)]
#[allow(clippy::derived_hash_with_manual_eq)]
struct Digest32([u8; 32]);

impl Digest32 {
    fn derive_one(ctx: &str, value: &str) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key(ctx);
        hasher.update(&(value.len() as u64).to_le_bytes());
        hasher.update(value.as_bytes());
        Self(*hasher.finalize().as_bytes())
    }

    fn derive_two(ctx: &str, a: &str, b: &str) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key(ctx);
        hasher.update(&(a.len() as u64).to_le_bytes());
        hasher.update(a.as_bytes());
        hasher.update(&(b.len() as u64).to_le_bytes());
        hasher.update(b.as_bytes());
        Self(*hasher.finalize().as_bytes())
    }

    fn ct_eq(&self, other: &Self) -> bool {
        let mut diff = 0u8;
        for (&a, &b) in self.0.iter().zip(other.0.iter()) {
            diff |= a ^ b;
        }
        std::hint::black_box(diff) == 0
    }

    fn from_hex(raw: &str) -> io::Result<Self> {
        let bytes = raw.as_bytes();
        if bytes.len() != 64 {
            return Err(invalid_data("digest must be 64 lowercase hex chars"));
        }
        let mut out = [0u8; 32];
        for (i, chunk) in bytes.chunks_exact(2).enumerate() {
            let hi =
                lower_hex(chunk[0]).ok_or_else(|| invalid_data("digest must be lowercase hex"))?;
            let lo =
                lower_hex(chunk[1]).ok_or_else(|| invalid_data("digest must be lowercase hex"))?;
            out[i] = (hi << 4) | lo;
        }
        Ok(Self(out))
    }

    fn to_hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &b in &self.0 {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }
}

impl PartialEq for Digest32 {
    fn eq(&self, other: &Self) -> bool {
        self.ct_eq(other)
    }
}

impl Eq for Digest32 {}

impl fmt::Debug for Digest32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for Digest32 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Digest32 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::from_hex(&raw).map_err(serde::de::Error::custom)
    }
}

fn lower_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

/// Domain-separated BLAKE3 digest of a one-time Owner consent code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConsentDigest(Digest32);

impl ConsentDigest {
    pub fn for_consent_code(code: &str) -> Self {
        Self(Digest32::derive_one(CONSENT_CODE_CTX, code))
    }

    pub fn ct_eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0)
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex()
    }
}

/// Domain-separated BLAKE3 digest of a single-use authorization code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AuthCodeDigest(Digest32);

impl AuthCodeDigest {
    pub fn for_auth_code(code: &str) -> Self {
        Self(Digest32::derive_one(AUTH_CODE_CTX, code))
    }

    pub fn ct_eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0)
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex()
    }
}

/// Domain-separated BLAKE3 digest of an OAuth refresh token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RefreshDigest(Digest32);

impl RefreshDigest {
    pub fn for_refresh_token(token: &str) -> Self {
        Self(Digest32::derive_one(REFRESH_TOKEN_CTX, token))
    }

    pub fn ct_eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0)
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex()
    }
}

/// Domain-separated BLAKE3 digest of a DCR client secret bound to its client_id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClientSecretDigest(Digest32);

impl ClientSecretDigest {
    pub fn for_client(client_id: &str, secret: &str) -> Self {
        Self(Digest32::derive_two(CLIENT_SECRET_CTX, client_id, secret))
    }

    pub fn ct_eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0)
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex()
    }
}

/// Canonicalizes `raw` as a directory and refuses any path that matches or aliases `owner_keys_dir`
/// (including symlinks to `owner_keys_dir` or symlinked `key.public` pointing into `owner_keys_dir`).
/// When `require_open_key` is true, also verifies `OwnKey::open` succeeds on the canonical folder.
pub fn verify_seat_key_folder(
    raw: &Path,
    owner_keys_dir: &Path,
    require_open_key: bool,
) -> io::Result<PathBuf> {
    if raw == owner_keys_dir {
        return Err(invalid_input(
            "seat key folder must not be the vault's Owner keys directory",
        ));
    }
    let canonical = canonical_key_folder(raw)?;
    if canonical == owner_keys_dir {
        return Err(invalid_input(
            "seat key folder must not be the vault's Owner keys directory",
        ));
    }
    let canon_owner = fs::canonicalize(owner_keys_dir).map_err(|e| {
        invalid_input(format!(
            "unable to resolve Owner keys directory {}: {e}",
            owner_keys_dir.display()
        ))
    })?;
    if canonical == canon_owner {
        return Err(invalid_input(
            "seat key folder must not alias or symlink to the vault's Owner keys directory",
        ));
    }
    // Defense in depth: refuse a seat folder whose key.public is a symlink or resolves into Owner keys.
    let key_pub = canonical.join(host_door_client::OWN_KEY_FILE);
    if let Ok(meta) = fs::symlink_metadata(&key_pub) {
        if meta.file_type().is_symlink() {
            return Err(invalid_input("seat key.public must not be a symlink"));
        }
        if let Ok(canon_pub) = fs::canonicalize(&key_pub)
            && canon_pub.starts_with(&canon_owner)
        {
            return Err(invalid_input(
                "seat key file must not reside inside the vault's Owner keys directory",
            ));
        }
    }
    if require_open_key {
        OwnKey::open(&canonical)
            .map_err(|e| invalid_input(format!("invalid seat key folder: {e}")))?;
    }
    Ok(canonical)
}

/// One Owner-pre-approved seat entry in `<keys>/mcp-oauth-seats.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OAuthSeat {
    pub subject: String,
    pub key_folder: PathBuf,
    pub place: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_budget: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_view: Option<String>,
}

impl OAuthSeat {
    /// Validates every field using the exact [`SeatEntry`] validation rules.
    pub fn validate(&self) -> io::Result<()> {
        let synthetic = SeatEntry {
            connection: None,
            digest: BearerDigest::for_bearer("https://issuer.invalid", "validation-only"),
            issuer: "https://issuer.invalid".to_string(),
            subject: self.subject.clone(),
            scope: DEFAULT_SCOPE.to_string(),
            key_folder: self.key_folder.clone(),
            place: self.place.clone(),
            revoked: false,
            expires_at: None,
            tools: self.tools.clone(),
            reply_budget: self.reply_budget,
            reply_view: self.reply_view.clone(),
        };
        validate_entry(&synthetic)
    }
}

/// Host-kept catalog of Owner-pre-approved OAuth seats (`<keys>/mcp-oauth-seats.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OAuthSeats {
    pub version: u32,
    #[serde(default)]
    pub seats: BTreeMap<String, OAuthSeat>,
}

impl Default for OAuthSeats {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuthSeats {
    pub fn new() -> Self {
        Self {
            version: OAUTH_STORE_VERSION,
            seats: BTreeMap::new(),
        }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let parsed: Self = load_json_regular(path)?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn load_or_empty(path: &Path) -> io::Result<Self> {
        match Self::load(path) {
            Ok(seats) => Ok(seats),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::new()),
            Err(e) => Err(e),
        }
    }

    pub fn validate(&self) -> io::Result<()> {
        if self.version != OAUTH_STORE_VERSION {
            return Err(invalid_data(format!(
                "unsupported mcp-oauth-seats version {}",
                self.version
            )));
        }
        for (key, seat) in &self.seats {
            if key != &seat.subject {
                return Err(invalid_data(
                    "mcp-oauth-seats map key does not match seat subject",
                ));
            }
            seat.validate()?;
        }
        Ok(())
    }

    pub fn with_lock<T>(path: &Path, op: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        with_file_lock(path, ".mcp-oauth-seats.lock", op)
    }

    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        save_json_atomic(path, "mcp-oauth-seats.json", self)
    }

    /// Registers one pre-approved seat after canonicalizing `key_folder`, canonicalizing `place`,
    /// enforcing exact `SeatEntry` validation, verifying `OwnKey::open` when `require_open_key`
    /// is true, and refusing any Owner keys directory or symlink alias.
    pub fn add_seat(
        &mut self,
        mut seat: OAuthSeat,
        owner_keys_dir: &Path,
        require_open_key: bool,
    ) -> io::Result<OAuthSeat> {
        seat.place = canonical_place_json(&seat.place)?;
        seat.key_folder =
            verify_seat_key_folder(&seat.key_folder, owner_keys_dir, require_open_key)?;
        seat.validate()?;
        if self.seats.contains_key(&seat.subject) {
            return Err(invalid_input(format!(
                "OAuth seat {:?} is already registered",
                seat.subject
            )));
        }
        self.seats.insert(seat.subject.clone(), seat.clone());
        Ok(seat)
    }

    pub fn remove_seat(&mut self, subject: &str) -> Option<OAuthSeat> {
        self.seats.remove(subject)
    }

    pub fn get(&self, subject: &str) -> Option<&OAuthSeat> {
        self.seats.get(subject)
    }
}

/// Supported OAuth 2.1 token endpoint authentication methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenEndpointAuthMethod {
    None,
    ClientSecretPost,
}

/// One dynamically registered OAuth client in `<keys>/mcp-oauth-clients.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredClient {
    #[serde(default)]
    pub name: String,
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret_digest: Option<ClientSecretDigest>,
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: TokenEndpointAuthMethod,
    pub created_at: u64,
    pub last_used_at: u64,
}

/// Host-kept DCR client registry (`<keys>/mcp-oauth-clients.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OAuthClients {
    pub version: u32,
    #[serde(default)]
    pub clients: Vec<RegisteredClient>,
}

impl Default for OAuthClients {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuthClients {
    pub fn new() -> Self {
        Self {
            version: OAUTH_STORE_VERSION,
            clients: Vec::new(),
        }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let parsed: Self = load_json_regular(path)?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn load_or_empty(path: &Path) -> io::Result<Self> {
        match Self::load(path) {
            Ok(clients) => Ok(clients),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::new()),
            Err(e) => Err(e),
        }
    }

    pub fn validate(&self) -> io::Result<()> {
        if self.version != OAUTH_STORE_VERSION {
            return Err(invalid_data(format!(
                "unsupported mcp-oauth-clients version {}",
                self.version
            )));
        }
        let mut seen = BTreeSet::new();
        for client in &self.clients {
            if client.client_id.is_empty()
                || client.client_id.starts_with("https://")
                || client.client_id.starts_with("http://")
                || !client.client_id.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err(invalid_data("invalid DCR client_id in mcp-oauth-clients"));
            }
            if !seen.insert(client.client_id.as_str()) {
                return Err(invalid_data("duplicate client_id in mcp-oauth-clients"));
            }
            if client.redirect_uris.is_empty() {
                return Err(invalid_data(
                    "DCR client must have at least one redirect_uri",
                ));
            }
            // The file holds no allowlist: it is held to the same shape predicate the DCR and CIMD
            // checks build on (`parse_redirect_uri`), so every URI they accept is also a valid
            // stored one; the allowlist is checked again when the client is resolved.
            for uri in &client.redirect_uris {
                if parse_redirect_uri(uri).is_err() {
                    return Err(invalid_data("invalid redirect_uri in mcp-oauth-clients"));
                }
            }
            match (
                client.token_endpoint_auth_method,
                client.client_secret_digest,
            ) {
                (TokenEndpointAuthMethod::None, Some(_)) => {
                    return Err(invalid_data(
                        "public DCR client must not store a client_secret_digest",
                    ));
                }
                (TokenEndpointAuthMethod::ClientSecretPost, None) => {
                    return Err(invalid_data(
                        "client_secret_post DCR client must store a client_secret_digest",
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn with_lock<T>(path: &Path, op: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        with_file_lock(path, ".mcp-oauth-clients.lock", op)
    }

    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        save_json_atomic(path, "mcp-oauth-clients.json", self)
    }

    pub fn find(&self, client_id: &str) -> Option<&RegisteredClient> {
        self.clients.iter().find(|c| c.client_id == client_id)
    }

    pub fn touch_used(&mut self, client_id: &str, now: u64) -> bool {
        if let Some(client) = self.clients.iter_mut().find(|c| c.client_id == client_id)
            && now > client.last_used_at
        {
            client.last_used_at = now;
            return true;
        }
        false
    }

    /// Evicts clients whose `last_used_at` is at least `unused_ttl_secs` old at `now`.
    pub fn evict_expired_unused(&mut self, now: u64, unused_ttl_secs: u64) -> usize {
        let before = self.clients.len();
        self.clients
            .retain(|c| now.saturating_sub(c.last_used_at) < unused_ttl_secs);
        before - self.clients.len()
    }
}

/// Validates redirect URIs for a registered or CIMD client against the current Owner allowlist.
/// DCR, CIMD and the resolution of a stored client all call this, so they share one predicate
/// ([`validate_redirect_uri`]) and cannot disagree on what a valid redirect URI is.
pub fn validate_client_redirect_uris(
    uris: &[String],
    allowed_hosts: &[String],
) -> Result<(), String> {
    if uris.is_empty() || uris.len() > 16 {
        return Err("redirect_uris must contain between 1 and 16 entries".into());
    }
    let mut seen = BTreeSet::new();
    for uri in uris {
        if !seen.insert(uri.as_str()) {
            return Err("redirect_uris must not contain duplicates".into());
        }
        validate_redirect_uri(uri, allowed_hosts)?;
    }
    Ok(())
}

/// One-time Owner consent code record (digest only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentCodeRecord {
    pub consent_digest: ConsentDigest,
    pub subject: String,
    pub expires_at: u64,
    pub used: bool,
}

/// Whether `length` is one of the contract connection lengths (`mcp.oauth.*`):
/// `"7d" | "30d" | "90d" | "until_revoked"`. Day lengths slide on every refresh.
pub fn valid_connection_length(length: &str) -> bool {
    SessionLength::parse(length).is_some()
}

/// Sliding idle session length for an OAuth refresh token family.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum SessionLength {
    #[serde(rename = "7d")]
    Days7,
    #[default]
    #[serde(rename = "30d")]
    Days30,
    #[serde(rename = "90d")]
    Days90,
    #[serde(rename = "until_revoked")]
    UntilRevoked,
}

impl SessionLength {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::Days90 => "90d",
            Self::UntilRevoked => "until_revoked",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "7d" => Some(Self::Days7),
            "30d" => Some(Self::Days30),
            "90d" => Some(Self::Days90),
            "until_revoked" => Some(Self::UntilRevoked),
            _ => None,
        }
    }

    pub const fn ttl_secs(self) -> Option<u64> {
        match self {
            Self::Days7 => Some(7 * 86_400),
            Self::Days30 => Some(30 * 86_400),
            Self::Days90 => Some(90 * 86_400),
            Self::UntilRevoked => None,
        }
    }

    pub const fn expires_at_from(self, now: u64) -> Option<u64> {
        match self.ttl_secs() {
            Some(secs) => Some(now.saturating_add(secs)),
            None => None,
        }
    }
}

impl fmt::Display for SessionLength {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for SessionLength {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| {
            format!("invalid session_length {s:?}: expected 7d, 30d, 90d, or until_revoked")
        })
    }
}

/// Single-retry grace slot holding ONLY the immediately-preceding rotated refresh token digest
/// and its inclusive expiry timestamp (`grace_until`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshGraceSlot {
    pub digest: RefreshDigest,
    pub grace_until: u64,
}

/// Single-use authorization code record (digest only, 60s TTL).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthCodeRecord {
    pub code_digest: AuthCodeDigest,
    pub client_id: String,
    pub redirect_uri: String,
    pub resource: String,
    pub scope: String,
    pub code_challenge: String,
    pub subject: String,
    pub expires_at: u64,
    pub used: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minted_family_id: Option<String>,
    #[serde(default)]
    pub session_length: SessionLength,
    /// Vault connection this code was minted for (`mcp.oauth.*`), if linked by the caller.
    /// Copied onto the RefreshFamily at token exchange; `None` is the standalone path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
}

/// Refresh token family tracking rotation, single-retry grace window, reuse detection,
/// sliding session length, and active access digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshFamily {
    pub family_id: String,
    pub client_id: String,
    pub subject: String,
    pub resource: String,
    pub scope: String,
    pub revoked: bool,
    pub active_access_digest: BearerDigest,
    pub active_refresh_digest: RefreshDigest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace_refresh: Option<RefreshGraceSlot>,
    #[serde(default)]
    pub retired_refresh_digests: Vec<RefreshDigest>,
    #[serde(default)]
    pub session_length: SessionLength,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub last_used_at: u64,
    #[serde(default)]
    pub expires_at: Option<u64>,
    /// Vault connection this family belongs to (`mcp.oauth.*`), copied from the
    /// AuthCodeRecord at token exchange and propagated unchanged on every rotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
}

impl RefreshFamily {
    /// Marks this family permanently revoked and moves any pending grace-window digest into
    /// `retired_refresh_digests` so a revoked family never holds an active grace slot.
    pub fn mark_revoked(&mut self) -> bool {
        let mut changed = false;
        if !self.revoked {
            self.revoked = true;
            changed = true;
        }
        if let Some(slot) = self.grace_refresh.take() {
            self.retired_refresh_digests.push(slot.digest);
            changed = true;
        }
        changed
    }
}

/// Digest-free summary of one OAuth connection (refresh token family).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionSummary {
    pub family_id: String,
    pub client_id: String,
    pub subject: String,
    pub resource: String,
    pub scope: String,
    pub session_length: SessionLength,
    pub created_at: u64,
    pub last_used_at: u64,
    pub expires_at: Option<u64>,
    pub revoked: bool,
}

impl From<&RefreshFamily> for ConnectionSummary {
    fn from(fam: &RefreshFamily) -> Self {
        Self {
            family_id: fam.family_id.clone(),
            client_id: fam.client_id.clone(),
            subject: fam.subject.clone(),
            resource: fam.resource.clone(),
            scope: fam.scope.clone(),
            session_length: fam.session_length,
            created_at: fam.created_at,
            last_used_at: fam.last_used_at,
            expires_at: fam.expires_at,
            revoked: fam.revoked,
        }
    }
}

/// Digest-free summary of one dynamically registered OAuth client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientSummary {
    pub client_id: String,
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: TokenEndpointAuthMethod,
    pub created_at: u64,
    pub last_used_at: u64,
    pub has_client_secret: bool,
}

impl From<&RegisteredClient> for ClientSummary {
    fn from(client: &RegisteredClient) -> Self {
        Self {
            client_id: client.client_id.clone(),
            redirect_uris: client.redirect_uris.clone(),
            token_endpoint_auth_method: client.token_endpoint_auth_method,
            created_at: client.created_at,
            last_used_at: client.last_used_at,
            has_client_secret: client.client_secret_digest.is_some(),
        }
    }
}

/// Digest-free result of removing an OAuth client and revoking its token families.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedClientSummary {
    pub client_id: String,
    pub removed_registration: bool,
    pub revoked_connections: usize,
    pub revoked_family_ids: Vec<String>,
}

/// Host-kept OAuth runtime state (`<keys>/mcp-oauth-state.json`): digests only, zero raw secrets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OAuthState {
    pub version: u32,
    #[serde(default)]
    pub consent_codes: Vec<ConsentCodeRecord>,
    #[serde(default)]
    pub auth_codes: Vec<AuthCodeRecord>,
    #[serde(default)]
    pub families: Vec<RefreshFamily>,
}

impl Default for OAuthState {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuthState {
    pub fn new() -> Self {
        Self {
            version: OAUTH_STORE_VERSION,
            consent_codes: Vec::new(),
            auth_codes: Vec::new(),
            families: Vec::new(),
        }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let parsed: Self = load_json_regular(path)?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn load_or_empty(path: &Path) -> io::Result<Self> {
        match Self::load(path) {
            Ok(state) => Ok(state),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::new()),
            Err(e) => Err(e),
        }
    }

    pub fn validate(&self) -> io::Result<()> {
        if self.version != OAUTH_STORE_VERSION {
            return Err(invalid_data(format!(
                "unsupported mcp-oauth-state version {}",
                self.version
            )));
        }
        let mut seen_consent = BTreeSet::new();
        for c in &self.consent_codes {
            if !valid_subject(&c.subject) {
                return Err(invalid_data("invalid subject in consent_codes"));
            }
            if !seen_consent.insert(c.consent_digest) {
                return Err(invalid_data("duplicate consent_digest in mcp-oauth-state"));
            }
        }
        let mut seen_auth = BTreeSet::new();
        for a in &self.auth_codes {
            if !valid_subject(&a.subject)
                || !valid_scope(&a.scope)
                || !validate_code_challenge(&a.code_challenge)
                || a.client_id.is_empty()
                || a.redirect_uri.is_empty()
                || a.resource.is_empty()
                || a.connection.as_deref().is_some_and(|c| c.is_empty())
            {
                return Err(invalid_data("invalid auth_code record in mcp-oauth-state"));
            }
            if !seen_auth.insert(a.code_digest) {
                return Err(invalid_data("duplicate code_digest in mcp-oauth-state"));
            }
        }
        let mut seen_families = BTreeSet::new();
        let mut seen_refresh = BTreeSet::new();
        for fam in &self.families {
            if fam.family_id.is_empty()
                || fam.client_id.is_empty()
                || !valid_subject(&fam.subject)
                || !valid_scope(&fam.scope)
                || fam.resource.is_empty()
                || fam.connection.as_deref().is_some_and(|c| c.is_empty())
            {
                return Err(invalid_data("invalid refresh family in mcp-oauth-state"));
            }
            if !seen_families.insert(fam.family_id.as_str()) {
                return Err(invalid_data("duplicate family_id in mcp-oauth-state"));
            }
            match (fam.session_length, fam.expires_at) {
                (SessionLength::UntilRevoked, Some(_)) => {
                    return Err(invalid_data(
                        "until_revoked refresh family must not have expires_at",
                    ));
                }
                (SessionLength::Days7 | SessionLength::Days30 | SessionLength::Days90, None) => {
                    return Err(invalid_data(
                        "bounded-length refresh family must have expires_at",
                    ));
                }
                _ => {}
            }
            if !seen_refresh.insert(fam.active_refresh_digest) {
                return Err(invalid_data("duplicate refresh digest in mcp-oauth-state"));
            }
            if let Some(slot) = fam.grace_refresh
                && !seen_refresh.insert(slot.digest)
            {
                return Err(invalid_data(
                    "duplicate grace refresh digest in mcp-oauth-state",
                ));
            }
            for retired in &fam.retired_refresh_digests {
                if !seen_refresh.insert(*retired) {
                    return Err(invalid_data(
                        "duplicate retired refresh digest in mcp-oauth-state",
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn with_lock<T>(path: &Path, op: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        with_file_lock(path, ".mcp-oauth-state.lock", op)
    }

    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        save_json_atomic(path, "mcp-oauth-state.json", self)
    }
}

fn load_json_regular<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(invalid_data(format!(
            "OAuth store path must be a regular file: {}",
            path.display()
        )));
    }
    let raw = fs::read_to_string(path)?;
    let value = parse_json_unique(&raw)
        .map_err(|_| invalid_data("OAuth store JSON is invalid or has duplicate keys"))?;
    serde_json::from_value(value)
        .map_err(|e| invalid_data(format!("OAuth store schema invalid: {e}")))
}

fn save_json_atomic<T: Serialize>(path: &Path, tmp_prefix: &str, value: &T) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && !meta.file_type().is_file()
    {
        return Err(invalid_data(format!(
            "OAuth store path exists and is not a regular file: {}",
            path.display()
        )));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| invalid_data(format!("OAuth store serialize error: {e}")))?;
    bytes.push(b'\n');
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{tmp_prefix}.tmp.{}.{seq}", std::process::id()));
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

fn with_file_lock<T>(
    path: &Path,
    lock_name: &str,
    op: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let lock_path = parent.join(lock_name);
    if let Ok(meta) = fs::symlink_metadata(&lock_path)
        && !meta.file_type().is_file()
    {
        return Err(invalid_data("OAuth lock path is not a regular file"));
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock_path)?;
    lock.lock()?;
    let out = op();
    let _ = lock.unlock();
    out
}

fn invalid_data(msg: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, msg.into())
}

fn invalid_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, msg.into())
}
