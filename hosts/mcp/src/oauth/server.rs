//! OAuth 2.1 Authorization Server endpoints (RFC 8414, RFC 7591 DCR, CIMD, Owner-gated
//! `/authorize` with RFC 9207 `iss` + RFC 8707 `resource`, `/token` with PKCE `S256` & rotating
//! refresh-token reuse detection, RFC 7009 `/revoke`) and strictly loopback-bound TCP server.

use super::bridge;
use super::cimd::{
    CimdFetcher, RustlsCimdFetcher, resolve_cimd_client, validate_optional_string_subset,
};
use super::http::{
    DEFAULT_OAUTH_IO_TIMEOUT, PublicIssuer, WireRequest, borrow_request, content_type_is,
    html_escape, parse_form_unique, percent_encode, read_http_request, redirect_uri_matches,
    trim_ows, validate_allowlist_host, write_http_response,
};
use super::pkce::{validate_code_challenge, verify_pkce_s256};
use super::store::{
    AuthCodeDigest, AuthCodeRecord, ClientSecretDigest, ConsentCodeRecord, ConsentDigest,
    DEFAULT_UNUSED_DCR_CLIENT_TTL_SECS, MAX_DCR_CLIENTS, OAuthClients, OAuthSeat, OAuthSeats,
    OAuthState, RefreshDigest, RefreshFamily, RegisteredClient, TokenEndpointAuthMethod,
    mint_opaque_token, mint_random_id, oauth_clients_in, oauth_seats_in, oauth_state_in,
    validate_client_redirect_uris, verify_seat_key_folder,
};
pub use super::store::{
    ClientSummary, ConnectionSummary, REFRESH_GRACE_WINDOW_SECS, RefreshGraceSlot,
    RemovedClientSummary, SessionLength,
};
use crate::http::books::{
    BearerDigest, Books, DEFAULT_SCOPE, SeatEntry, valid_bearer, validate_public_endpoint,
};
use crate::http::{Request, Response, parse_json_unique};
use host_door_client::mcp_books_in;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

/// Default Owner-allowlisted redirect hosts for remote HTTPS MCP connectors.
pub const DEFAULT_REDIRECT_HOSTS: &[&str] = &["chatgpt.com", "platform.openai.com"];
/// Single-use authorization code lifetime in seconds.
pub const AUTH_CODE_TTL_SECS: u64 = 60;
/// Default one-time Owner consent code lifetime in seconds.
pub const DEFAULT_CONSENT_CODE_TTL_SECS: u64 = 300;
/// Default access token lifetime in seconds (24 hours).
pub const DEFAULT_ACCESS_TTL_SECS: u64 = 24 * 3_600;
/// Default refresh token family lifetime in seconds (30 days, the default connection length).
pub const DEFAULT_REFRESH_TTL_SECS: u64 = 30 * 24 * 3_600;
/// RFC 8414 well-known authorization server metadata prefix.
pub const WELL_KNOWN_OAUTH_AS: &str = "/.well-known/oauth-authorization-server";

const MAX_STATE_BYTES: usize = 512;
const MAX_ACCESS_TTL_SECS: u64 = 86_400;
const MAX_REFRESH_TTL_SECS: u64 = 365 * 86_400;
const MAX_CONSENT_TTL_SECS: u64 = 3_600;
const MAX_INFLIGHT_CONNS: usize = 32;
const ACCEPT_POLL: Duration = Duration::from_millis(5);

/// Validated runtime configuration for [`OAuthService`].
#[derive(Clone, Debug)]
pub struct OAuthConfig {
    pub keys_dir: PathBuf,
    /// Require the vault door for new authorizations. Never inferred from a failed RPC.
    pub managed: bool,
    pub public_issuer: PublicIssuer,
    pub allow_redirect_hosts: Vec<String>,
    pub allow_cimd_hosts: Vec<String>,
    pub access_ttl_secs: u64,
    pub refresh_ttl_secs: u64,
    pub max_dcr_clients: usize,
    pub unused_client_ttl_secs: u64,
    pub configured_resource: Option<String>,
    pub io_timeout: Duration,
}

impl OAuthConfig {
    /// Builds a validated configuration using the default redirect allowlist (`chatgpt.com`,
    /// `platform.openai.com`) plus any Owner-supplied redirect and CIMD hostnames.
    pub fn new(
        keys_dir: PathBuf,
        public_issuer: &str,
        extra_redirect_hosts: &[String],
        extra_cimd_hosts: &[String],
        access_ttl_secs: u64,
        refresh_ttl_secs: u64,
    ) -> io::Result<Self> {
        let issuer = PublicIssuer::parse(public_issuer)?;
        if !(1..=MAX_ACCESS_TTL_SECS).contains(&access_ttl_secs) {
            return Err(invalid_input(format!(
                "access_ttl_secs must be in 1..={MAX_ACCESS_TTL_SECS}"
            )));
        }
        if !(1..=MAX_REFRESH_TTL_SECS).contains(&refresh_ttl_secs) {
            return Err(invalid_input(format!(
                "refresh_ttl_secs must be in 1..={MAX_REFRESH_TTL_SECS}"
            )));
        }
        let mut allow_redirect_hosts: Vec<String> = DEFAULT_REDIRECT_HOSTS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        for raw in extra_redirect_hosts {
            let host = validate_allowlist_host(raw)?;
            if !allow_redirect_hosts.contains(&host) {
                allow_redirect_hosts.push(host);
            }
        }
        let mut allow_cimd_hosts = Vec::new();
        for raw in extra_cimd_hosts {
            let host = validate_allowlist_host(raw)?;
            if !allow_cimd_hosts.contains(&host) {
                allow_cimd_hosts.push(host);
            }
        }
        Ok(Self {
            managed: host_door_client::door_in(&keys_dir).try_exists()?,
            keys_dir,
            public_issuer: issuer,
            allow_redirect_hosts,
            allow_cimd_hosts,
            access_ttl_secs,
            refresh_ttl_secs,
            max_dcr_clients: MAX_DCR_CLIENTS,
            unused_client_ttl_secs: DEFAULT_UNUSED_DCR_CLIENT_TTL_SECS,
            configured_resource: None,
            io_timeout: DEFAULT_OAUTH_IO_TIMEOUT,
        })
    }

    /// Sets an optional fallback RFC 8707 resource URL used only when `<keys>/mcp-books.json`
    /// does not set `public_endpoint`.
    pub fn with_configured_resource(mut self, resource: &str) -> io::Result<Self> {
        validate_public_endpoint(resource)?;
        self.configured_resource = Some(resource.to_string());
        Ok(self)
    }

    pub fn with_dcr_limits(mut self, max_clients: usize, unused_ttl_secs: u64) -> io::Result<Self> {
        if max_clients == 0 {
            return Err(invalid_input("max_dcr_clients must be at least 1"));
        }
        self.max_dcr_clients = max_clients;
        self.unused_client_ttl_secs = unused_ttl_secs;
        Ok(self)
    }
}

/// Mints a one-time Owner consent code for `subject`, persisting ONLY its domain-separated BLAKE3
/// digest in `<keys>/mcp-oauth-state.json`. Verifies the seat exists in `<keys>/mcp-oauth-seats.json`
/// and its key folder is valid and does not alias `keys_dir`.
pub fn mint_consent_code_in(
    keys_dir: &Path,
    subject: &str,
    ttl_secs: u64,
    now: u64,
) -> io::Result<(Zeroizing<String>, u64)> {
    if !(1..=MAX_CONSENT_TTL_SECS).contains(&ttl_secs) {
        return Err(invalid_input(format!(
            "consent code ttl must be in 1..={MAX_CONSENT_TTL_SECS} seconds"
        )));
    }
    let seats_path = oauth_seats_in(keys_dir);
    let seats = OAuthSeats::load(&seats_path)?;
    let seat = seats.get(subject).ok_or_else(|| {
        io::Error::new(
            ErrorKind::NotFound,
            format!("OAuth seat {subject:?} is not registered"),
        )
    })?;
    seat.validate()?;
    let _ = verify_seat_key_folder(&seat.key_folder, keys_dir, true)?;

    let raw_code = mint_opaque_token()?;
    let digest = ConsentDigest::for_consent_code(&raw_code);
    let expires_at = now.saturating_add(ttl_secs);
    let state_path = oauth_state_in(keys_dir);
    OAuthState::with_lock(&state_path, || {
        let mut state = OAuthState::load_or_empty(&state_path)?;
        state.consent_codes.push(ConsentCodeRecord {
            consent_digest: digest,
            subject: subject.to_string(),
            expires_at,
            used: false,
        });
        state.save_atomic(&state_path)?;
        Ok(())
    })?;
    Ok((raw_code, expires_at))
}

/// Reconciles managed OAuth families in `<keys>/mcp-oauth-state.json` and managed seat entries in
/// `<keys>/mcp-books.json` against the vault's `mcp.oauth.list` snapshot over the Owner door.
///
/// Only performs vault-driven revocations and purges when `mcp.oauth.list` succeeds cleanly: if
/// the Owner door is unreachable or refuses, returns `Err` without mutating state or books.
pub fn reconcile_managed_connections_in(keys_dir: &Path) -> io::Result<bool> {
    let state_path = oauth_state_in(keys_dir);
    let books_path = mcp_books_in(keys_dir);
    OAuthState::with_lock(&state_path, || {
        let mut state = OAuthState::load_or_empty(&state_path)?;
        let has_active_managed_family = state
            .families
            .iter()
            .any(|f| f.connection.is_some() && !f.revoked);
        let has_managed_book = match Books::load(&books_path) {
            Ok(books) => books.entries.iter().any(|e| e.connection.is_some()),
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(e) => return Err(e),
        };
        if !has_active_managed_family && !has_managed_book {
            return Ok(false);
        }
        let listing = bridge::list_connections(keys_dir)?;
        reconcile_locked_state_and_books(&mut state, &state_path, &books_path, &listing)
    })
}

/// Lists all OAuth connections (refresh token families) under `keys_dir` as digest-free summaries.
/// When any managed connection exists, best-effort reconciles vault-side revocations, rotations,
/// and expiries against `mcp.oauth.list` over the Owner door first.
pub fn list_connections_in(keys_dir: &Path) -> io::Result<Vec<ConnectionSummary>> {
    let state_path = oauth_state_in(keys_dir);
    let state = OAuthState::load_or_empty(&state_path)?;
    if state.families.iter().any(|f| f.connection.is_some()) {
        let books_path = mcp_books_in(keys_dir);
        return OAuthState::with_lock(&state_path, || {
            let mut locked = OAuthState::load_or_empty(&state_path)?;
            if locked.families.iter().any(|f| f.connection.is_some())
                && let Ok(listing) = bridge::list_connections(keys_dir)
            {
                reconcile_locked_state_and_books(&mut locked, &state_path, &books_path, &listing)?;
            }
            Ok(locked
                .families
                .iter()
                .map(ConnectionSummary::from)
                .collect())
        });
    }
    Ok(state.families.iter().map(ConnectionSummary::from).collect())
}

/// Permanently revokes one OAuth connection (`family_id`) and immediately removes its active
/// bearer digest from `<keys>/mcp-books.json`.
pub fn revoke_connection_in(keys_dir: &Path, family_id: &str) -> io::Result<ConnectionSummary> {
    let state_path = oauth_state_in(keys_dir);
    OAuthState::with_lock(&state_path, || {
        let mut state = OAuthState::load_or_empty(&state_path)?;
        let Some(fam) = state.families.iter_mut().find(|f| f.family_id == family_id) else {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                format!("OAuth connection {family_id:?} not found"),
            ));
        };
        let changed = fam.mark_revoked();
        let digest = fam.active_access_digest;
        let connection = fam.connection.clone();
        let summary = ConnectionSummary::from(&*fam);
        if changed {
            state.save_atomic(&state_path)?;
        }
        purge_digests_in_books(&mcp_books_in(keys_dir), &[digest])?;
        if let Some(id) = connection {
            let _ = bridge::change(keys_dir, json!({"End": {"connection": id}}));
        }
        Ok(summary)
    })
}

/// Updates the sliding `session_length` (and recomputes `expires_at` from `now`) for one active
/// OAuth connection. Refuses revoked connections. For vault-managed connections, verifies active
/// status via `mcp.oauth.list` and propagates the length update to `mcp.oauth.ledger` via
/// `mcp.oauth.update` before updating `<keys>/mcp-oauth-state.json`.
pub fn set_connection_length_in(
    keys_dir: &Path,
    family_id: &str,
    length: SessionLength,
    now: u64,
) -> io::Result<ConnectionSummary> {
    let state_path = oauth_state_in(keys_dir);
    let books_path = mcp_books_in(keys_dir);
    OAuthState::with_lock(&state_path, || {
        let mut state = OAuthState::load_or_empty(&state_path)?;
        let Some(idx) = state.families.iter().position(|f| f.family_id == family_id) else {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                format!("OAuth connection {family_id:?} not found"),
            ));
        };
        if state.families[idx].revoked {
            return Err(invalid_input(format!(
                "cannot change session length of revoked OAuth connection {family_id:?}"
            )));
        }
        let mut reconciled_dead = None;
        if let Some(conn_id) = state.families[idx].connection.clone() {
            let listing = bridge::list_connections(keys_dir)?;
            let Some(vault_conn) = listing.get(&conn_id).filter(|c| c.state.is_active()) else {
                reconcile_locked_state_and_books(&mut state, &state_path, &books_path, &listing)?;
                return Err(invalid_input(format!(
                    "cannot change session length of revoked OAuth connection {family_id:?}"
                )));
            };
            bridge::update_connection(keys_dir, &conn_id, &vault_conn.projects, length)?;
            let (_, dead_digests) = apply_vault_listing_to_state(&mut state, &listing);
            reconciled_dead = Some((listing, dead_digests));
        }
        let fam = &mut state.families[idx];
        fam.session_length = length;
        fam.expires_at = length.expires_at_from(now);
        let summary = ConnectionSummary::from(&*fam);
        state.save_atomic(&state_path)?;
        if let Some((listing, dead_digests)) = reconciled_dead {
            purge_dead_managed_in_books(&books_path, &dead_digests, &listing)?;
        }
        Ok(summary)
    })
}

/// Lists all dynamically registered OAuth clients under `keys_dir` as digest-free summaries.
pub fn list_clients_in(keys_dir: &Path) -> io::Result<Vec<ClientSummary>> {
    let clients = OAuthClients::load_or_empty(&oauth_clients_in(keys_dir))?;
    Ok(clients.clients.iter().map(ClientSummary::from).collect())
}

/// Removes an OAuth client registration (if present in `<keys>/mcp-oauth-clients.json`),
/// permanently revokes every token family bound to `client_id`, invalidates any pending auth
/// codes for `client_id`, and immediately removes all active bearer digests from `<keys>/mcp-books.json`.
pub fn remove_client_in(keys_dir: &Path, client_id: &str) -> io::Result<RemovedClientSummary> {
    let clients_path = oauth_clients_in(keys_dir);
    let state_path = oauth_state_in(keys_dir);
    let books_path = mcp_books_in(keys_dir);
    OAuthClients::with_lock(&clients_path, || {
        OAuthState::with_lock(&state_path, || {
            let mut clients = OAuthClients::load_or_empty(&clients_path)?;
            let removed_client = clients
                .clients
                .iter()
                .position(|c| c.client_id == client_id)
                .map(|idx| clients.clients.remove(idx));

            let mut state = OAuthState::load_or_empty(&state_path)?;
            let mut digests_to_revoke = Vec::new();
            let mut connections_to_end = Vec::new();
            let mut revoked_family_ids = Vec::new();
            let mut matched_any_family = false;
            let mut state_changed = false;

            for code in &mut state.auth_codes {
                if code.client_id == client_id && !code.used {
                    code.used = true;
                    state_changed = true;
                }
            }
            for fam in &mut state.families {
                if fam.client_id == client_id {
                    matched_any_family = true;
                    if fam.mark_revoked() {
                        state_changed = true;
                    }
                    revoked_family_ids.push(fam.family_id.clone());
                    digests_to_revoke.push(fam.active_access_digest);
                    if let Some(id) = &fam.connection {
                        connections_to_end.push(id.clone());
                    }
                }
            }

            if removed_client.is_none() && !matched_any_family {
                return Err(io::Error::new(
                    ErrorKind::NotFound,
                    format!("OAuth client {client_id:?} not found"),
                ));
            }
            if removed_client.is_some() {
                clients.save_atomic(&clients_path)?;
            }
            if state_changed {
                state.save_atomic(&state_path)?;
            }
            if !digests_to_revoke.is_empty() {
                purge_digests_in_books(&books_path, &digests_to_revoke)?;
            }
            for id in connections_to_end {
                let _ = bridge::change(keys_dir, json!({"End": {"connection": id}}));
            }
            Ok(RemovedClientSummary {
                client_id: client_id.to_string(),
                removed_registration: removed_client.is_some(),
                revoked_connections: revoked_family_ids.len(),
                revoked_family_ids,
            })
        })
    })
}

struct ResolvedClient {
    name: String,
    client_id: String,
    redirect_uris: Vec<String>,
    auth_method: TokenEndpointAuthMethod,
    secret_digest: Option<ClientSecretDigest>,
    is_dcr: bool,
}

struct AuthorizeParams {
    redirect_host: String,
    client: ResolvedClient,
    redirect_uri: String,
    code_challenge: String,
    resource: String,
    scope: String,
    state: Option<String>,
}

/// A waiting browser presents the same public fields that passed DCR/CIMD,
/// exact redirect, resource and S256 validation on GET. Pin their *values*,
/// not their field order. Never make a five-second remote CIMD fetch on a
/// one-second poll. The token endpoint still resolves the client afresh.
fn browser_binding(issuer: &str, ticket: &str, params: &BTreeMap<String, String>) -> String {
    let mut hash = blake3::Hasher::new_derive_key("oneiron mcp waiting browser v1");
    let bytes = json!([
        issuer,
        ticket,
        params.get("client_id"),
        params.get("redirect_uri"),
        params.get("resource"),
        params.get("scope"),
        params.get("response_type"),
        params.get("code_challenge_method"),
        params.get("code_challenge"),
        params.get("state")
    ]);
    hash.update(bytes.to_string().as_bytes());
    hash.finalize().to_hex().to_string()
}

/// Synchronous OAuth 2.1 request handler backed by fresh disk reads under `<keys>`.
pub struct OAuthService {
    config: OAuthConfig,
    cimd: Arc<dyn CimdFetcher>,
}

impl OAuthService {
    pub fn new(config: OAuthConfig) -> Self {
        Self::with_cimd_fetcher(config, Arc::new(RustlsCimdFetcher::default()))
    }

    pub fn with_cimd_fetcher(config: OAuthConfig, cimd: Arc<dyn CimdFetcher>) -> Self {
        Self { config, cimd }
    }

    pub fn config(&self) -> &OAuthConfig {
        &self.config
    }

    fn books_path(&self) -> PathBuf {
        mcp_books_in(&self.config.keys_dir)
    }

    fn seats_path(&self) -> PathBuf {
        oauth_seats_in(&self.config.keys_dir)
    }

    fn clients_path(&self) -> PathBuf {
        oauth_clients_in(&self.config.keys_dir)
    }

    fn state_path(&self) -> PathBuf {
        oauth_state_in(&self.config.keys_dir)
    }

    /// Mints a one-time Owner consent code for `subject` at Unix time `now`.
    pub fn mint_consent_code(
        &self,
        subject: &str,
        ttl_secs: u64,
        now: u64,
    ) -> io::Result<(Zeroizing<String>, u64)> {
        mint_consent_code_in(&self.config.keys_dir, subject, ttl_secs, now)
    }

    /// Handles one HTTP request against the pinned `public_issuer` at Unix time `now`.
    pub fn handle(&self, request: Request<'_>, now: u64) -> Response {
        if !self.verify_pinned_host(request.headers) {
            return error_json(400, "invalid_request", "missing or mismatched Host header");
        }
        let (path, query) = match request.target.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (request.target, None),
        };
        let scoped_meta = if self.config.public_issuer.path.is_empty() {
            None
        } else {
            Some(format!(
                "{WELL_KNOWN_OAUTH_AS}{}",
                self.config.public_issuer.path
            ))
        };
        let is_metadata = path == WELL_KNOWN_OAUTH_AS || scoped_meta.as_deref() == Some(path);
        if is_metadata {
            if query.is_some() {
                return error_json(404, "not_found", "metadata endpoint takes no query");
            }
            if request.method != "GET" {
                return method_not_allowed("GET");
            }
            return self.handle_metadata();
        }
        if path == self.config.public_issuer.route_path("/register") {
            if query.is_some() {
                return error_json(
                    400,
                    "invalid_request",
                    "registration endpoint takes no query",
                );
            }
            if request.method != "POST" {
                return method_not_allowed("POST");
            }
            return self.handle_register(request, now);
        }
        if path == self.config.public_issuer.route_path("/authorize") {
            return match request.method {
                "GET" => self.handle_authorize_get(query.unwrap_or("")),
                "POST" => self.handle_authorize_post(request, query, now),
                _ => method_not_allowed("GET, POST"),
            };
        }
        if path == self.config.public_issuer.route_path("/token") {
            if query.is_some() {
                return error_json(400, "invalid_request", "token endpoint takes no query");
            }
            if request.method != "POST" {
                return method_not_allowed("POST");
            }
            return self.handle_token(request, now);
        }
        if path == self.config.public_issuer.route_path("/revoke") {
            if query.is_some() {
                return error_json(400, "invalid_request", "revocation endpoint takes no query");
            }
            if request.method != "POST" {
                return method_not_allowed("POST");
            }
            return self.handle_revoke(request);
        }
        error_json(404, "not_found", "unknown OAuth endpoint")
    }

    /// Verifies there is EXACTLY one `Host:` header matching `public_issuer`'s exact authority.
    /// Deliberately ignores `X-Forwarded-Host`, `X-Forwarded-Proto`, and `Forwarded`.
    fn verify_pinned_host(&self, headers: &[(&str, &str)]) -> bool {
        let mut found: Option<&str> = None;
        for (name, val) in headers {
            if name.eq_ignore_ascii_case("host") {
                if found.is_some() {
                    return false;
                }
                found = Some(trim_ows(val));
            }
        }
        found.is_some_and(|raw| self.config.public_issuer.host_matches(raw))
    }

    fn load_books_scope_for_metadata(&self) -> Result<String, Response> {
        match Books::load(&self.books_path()) {
            Ok(books) => Ok(books.scope),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(DEFAULT_SCOPE.to_string()),
            Err(_) => Err(error_json(
                500,
                "server_error",
                "host mcp-books.json failed validation",
            )),
        }
    }

    fn load_books_context(&self) -> Result<(Books, String), Response> {
        let books = Books::load(&self.books_path()).map_err(|_| {
            error_json(
                500,
                "server_error",
                "host mcp-books.json is missing or invalid",
            )
        })?;
        if books.issuer != self.config.public_issuer.raw {
            return Err(error_json(
                500,
                "server_error",
                "host mcp-books.json issuer does not match public_issuer",
            ));
        }
        let resource = books
            .public_endpoint
            .clone()
            .or_else(|| self.config.configured_resource.clone())
            .ok_or_else(|| {
                error_json(
                    500,
                    "server_error",
                    "no canonical RFC 8707 resource is configured in mcp-books.json",
                )
            })?;
        Ok((books, resource))
    }

    fn handle_metadata(&self) -> Response {
        let scope = match self.load_books_scope_for_metadata() {
            Ok(s) => s,
            Err(resp) => return resp,
        };
        let issuer = &self.config.public_issuer;
        let doc = json!({
            "issuer": issuer.raw,
            "authorization_endpoint": issuer.endpoint("/authorize"),
            "token_endpoint": issuer.endpoint("/token"),
            "registration_endpoint": issuer.endpoint("/register"),
            "revocation_endpoint": issuer.endpoint("/revoke"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none", "client_secret_post"],
            "authorization_response_iss_parameter_supported": true,
            "client_id_metadata_document_supported": true,
            "scopes_supported": [scope],
        });
        json_response(200, doc.to_string())
    }

    fn handle_register(&self, request: Request<'_>, now: u64) -> Response {
        if !content_type_is(request.headers, "application/json") {
            return error_json(
                415,
                "invalid_client_metadata",
                "registration requires Content-Type: application/json",
            );
        }
        let Ok(value) = parse_json_unique(request.body) else {
            return error_json(
                400,
                "invalid_client_metadata",
                "registration JSON is invalid or contains duplicate keys",
            );
        };
        let Some(obj) = value.as_object() else {
            return error_json(
                400,
                "invalid_client_metadata",
                "registration body must be a JSON object",
            );
        };
        let Some(raw_uris) = obj.get("redirect_uris").and_then(Value::as_array) else {
            return error_json(
                400,
                "invalid_redirect_uri",
                "redirect_uris array is required",
            );
        };
        let mut redirect_uris = Vec::with_capacity(raw_uris.len());
        for item in raw_uris {
            let Some(uri) = item.as_str() else {
                return error_json(
                    400,
                    "invalid_redirect_uri",
                    "redirect_uris must contain only strings",
                );
            };
            redirect_uris.push(uri.to_string());
        }
        if let Err(why) =
            validate_client_redirect_uris(&redirect_uris, &self.config.allow_redirect_hosts)
        {
            return error_json(400, "invalid_redirect_uri", &why);
        }
        let auth_method = match obj.get("token_endpoint_auth_method") {
            None => TokenEndpointAuthMethod::None,
            Some(v) => match v.as_str() {
                Some("none") => TokenEndpointAuthMethod::None,
                Some("client_secret_post") => TokenEndpointAuthMethod::ClientSecretPost,
                _ => {
                    return error_json(
                        400,
                        "invalid_client_metadata",
                        "token_endpoint_auth_method must be \"none\" or \"client_secret_post\"",
                    );
                }
            },
        };
        if let Err(why) = validate_optional_string_subset(
            obj.get("grant_types"),
            &["authorization_code", "refresh_token"],
            "grant_types",
        ) {
            return error_json(400, "invalid_client_metadata", &why);
        }
        if let Err(why) =
            validate_optional_string_subset(obj.get("response_types"), &["code"], "response_types")
        {
            return error_json(400, "invalid_client_metadata", &why);
        }

        let clients_path = self.clients_path();
        let reg = OAuthClients::with_lock(&clients_path, || {
            let mut clients = OAuthClients::load_or_empty(&clients_path)?;
            if clients.clients.len() >= self.config.max_dcr_clients {
                clients.evict_expired_unused(now, self.config.unused_client_ttl_secs);
            }
            if clients.clients.len() >= self.config.max_dcr_clients {
                return Err(io::Error::new(
                    ErrorKind::WouldBlock,
                    "DCR client registry capacity reached",
                ));
            }
            let client_id = mint_random_id("dcr")?;
            let (raw_secret, secret_digest) = match auth_method {
                TokenEndpointAuthMethod::None => (None, None),
                TokenEndpointAuthMethod::ClientSecretPost => {
                    let secret = mint_opaque_token()?;
                    let digest = ClientSecretDigest::for_client(&client_id, &secret);
                    (Some(secret), Some(digest))
                }
            };
            let entry = RegisteredClient {
                name: obj
                    .get("client_name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                client_id: client_id.clone(),
                client_secret_digest: secret_digest,
                redirect_uris: redirect_uris.clone(),
                token_endpoint_auth_method: auth_method,
                created_at: now,
                last_used_at: now,
            };
            clients.clients.push(entry);
            clients.save_atomic(&clients_path)?;
            Ok((client_id, raw_secret))
        });

        let (client_id, raw_secret) = match reg {
            Ok(pair) => pair,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                return error_json(429, "invalid_client_metadata", &e.to_string());
            }
            Err(_) => {
                return error_json(500, "server_error", "failed to persist DCR client");
            }
        };

        let mut resp = Map::new();
        resp.insert("client_id".into(), Value::String(client_id));
        resp.insert(
            "redirect_uris".into(),
            Value::Array(redirect_uris.into_iter().map(Value::String).collect()),
        );
        resp.insert(
            "token_endpoint_auth_method".into(),
            Value::String(match auth_method {
                TokenEndpointAuthMethod::None => "none".into(),
                TokenEndpointAuthMethod::ClientSecretPost => "client_secret_post".into(),
            }),
        );
        resp.insert(
            "grant_types".into(),
            json!(["authorization_code", "refresh_token"]),
        );
        resp.insert("response_types".into(), json!(["code"]));
        resp.insert("client_id_issued_at".into(), Value::from(now));
        if let Some(secret) = raw_secret {
            resp.insert("client_secret".into(), Value::String(secret.to_string()));
            resp.insert("client_secret_expires_at".into(), Value::from(0u64));
            drop(secret);
        }
        json_response(201, Value::Object(resp).to_string())
    }

    fn resolve_client(&self, client_id: &str) -> Result<ResolvedClient, String> {
        if client_id.is_empty() {
            return Err("client_id is required".into());
        }
        if client_id.starts_with("https://") {
            let resolved = resolve_cimd_client(
                client_id,
                &self.config.allow_cimd_hosts,
                &self.config.allow_redirect_hosts,
                self.cimd.as_ref(),
            )?;
            return Ok(ResolvedClient {
                name: resolved.name,
                client_id: resolved.client_id,
                redirect_uris: resolved.redirect_uris,
                auth_method: resolved.token_endpoint_auth_method,
                secret_digest: None,
                is_dcr: false,
            });
        }
        let clients = OAuthClients::load_or_empty(&self.clients_path())
            .map_err(|_| "client registry could not be read".to_string())?;
        let client = clients
            .find(client_id)
            .ok_or_else(|| "unknown client_id".to_string())?;
        validate_client_redirect_uris(&client.redirect_uris, &self.config.allow_redirect_hosts)?;
        Ok(ResolvedClient {
            name: client.name.clone(),
            client_id: client.client_id.clone(),
            redirect_uris: client.redirect_uris.clone(),
            auth_method: client.token_endpoint_auth_method,
            secret_digest: client.client_secret_digest,
            is_dcr: true,
        })
    }

    fn touch_dcr_client(&self, client_id: &str, now: u64) {
        let clients_path = self.clients_path();
        let _ = OAuthClients::with_lock(&clients_path, || {
            let mut clients = OAuthClients::load_or_empty(&clients_path)?;
            if clients.touch_used(client_id, now) {
                clients.save_atomic(&clients_path)?;
            }
            Ok(())
        });
    }

    /// Validates `/authorize` parameters strictly. Invalid `client_id` or `redirect_uri` ALWAYS
    /// returns `400 Bad Request` directly without redirecting.
    fn validate_authorize_params(
        &self,
        params: &BTreeMap<String, String>,
    ) -> Result<AuthorizeParams, Response> {
        let (books, expected_resource) = self.load_books_context()?;
        // Step 1: validate client_id & redirect_uri BEFORE any redirect is possible. The match is
        // exact, except that a registered loopback `http://` URI admits any port (RFC 8252 §7.3).
        let Some(client_id) = params.get("client_id").filter(|s| !s.is_empty()) else {
            return Err(bad_authorize_html("missing client_id"));
        };
        let client = self
            .resolve_client(client_id)
            .map_err(|why| bad_authorize_html(&why))?;
        let Some(redirect_uri) = params.get("redirect_uri").filter(|s| !s.is_empty()) else {
            return Err(bad_authorize_html("missing redirect_uri"));
        };
        if !client
            .redirect_uris
            .iter()
            .any(|registered| redirect_uri_matches(registered, redirect_uri))
        {
            return Err(bad_authorize_html(
                "redirect_uri does not match registered client redirect_uris",
            ));
        }
        // Step 2: validate response_type, PKCE S256, RFC 8707 resource, scope, and optional state.
        if params.get("response_type").map(String::as_str) != Some("code") {
            return Err(bad_authorize_html("response_type must be \"code\""));
        }
        if params.get("code_challenge_method").map(String::as_str) != Some("S256") {
            return Err(bad_authorize_html("code_challenge_method must be \"S256\""));
        }
        let Some(code_challenge) = params.get("code_challenge") else {
            return Err(bad_authorize_html("missing code_challenge"));
        };
        if !validate_code_challenge(code_challenge) {
            return Err(bad_authorize_html(
                "code_challenge must be a 43-character unpadded base64url SHA-256 digest",
            ));
        }
        let Some(resource) = params.get("resource") else {
            return Err(bad_authorize_html("missing RFC 8707 resource parameter"));
        };
        if resource != &expected_resource {
            return Err(bad_authorize_html(
                "RFC 8707 resource does not match this server's canonical endpoint",
            ));
        }
        let Some(scope) = params.get("scope") else {
            return Err(bad_authorize_html("missing scope parameter"));
        };
        if scope != &books.scope {
            return Err(bad_authorize_html(
                "requested scope does not match the configured MCP scope",
            ));
        }
        let state = match params.get("state") {
            None => None,
            Some(s) => {
                if s.len() > MAX_STATE_BYTES || s.bytes().any(|b| b < 0x20 || b == 0x7f) {
                    return Err(bad_authorize_html("invalid state parameter"));
                }
                Some(s.clone())
            }
        };
        let redirect_host = redirect_uri
            .split_once("://")
            .and_then(|(_, tail)| tail.split(['/', '?']).next())
            .and_then(super::http::parse_authority)
            .ok_or_else(|| bad_authorize_html("invalid redirect host"))?
            .host;
        Ok(AuthorizeParams {
            redirect_host,
            client,
            redirect_uri: redirect_uri.clone(),
            code_challenge: code_challenge.clone(),
            resource: resource.clone(),
            scope: scope.clone(),
            state,
        })
    }

    fn handle_authorize_get(&self, query: &str) -> Response {
        let params = match parse_form_unique(query) {
            Ok(p) => p,
            Err(why) => return bad_authorize_html(why),
        };
        let auth = match self.validate_authorize_params(&params) {
            Ok(a) => a,
            Err(resp) => return resp,
        };
        let seats = match OAuthSeats::load_or_empty(&self.seats_path()) {
            Ok(s) => s,
            Err(_) => {
                return error_json(500, "server_error", "failed to load OAuth seat catalog");
            }
        };
        if !self.config.managed {
            let html = render_standalone_consent_page(&self.config.public_issuer, &auth, &seats);
            return standalone_html_response(200, html);
        }
        let Ok(nonce) = mint_opaque_token() else {
            return error_json(500, "server_error", "consent unavailable");
        };
        let pending = match self.begin(&auth, &seats, &params) {
            Ok(page) => page,
            Err(_) => {
                return error_json(503, "temporarily_unavailable", "vault consent unavailable");
            }
        };
        let html = render_consent_page(
            &self.config.public_issuer,
            &auth,
            &seats,
            Some(&pending),
            &nonce,
        );
        // Chrome also checks a POST's redirect against form-action. Allow only this
        // previously validated callback origin; subresources remain entirely local.
        let origin = auth
            .redirect_uri
            .split_once("://")
            .and_then(|(scheme, tail)| {
                let authority = super::http::parse_authority(tail.split(['/', '?']).next()?)?;
                Some(format!("{scheme}://{}", authority.canonical()))
            })
            .unwrap_or_default();
        managed_html_response(200, html, &nonce, &origin)
    }

    fn begin(
        &self,
        auth: &AuthorizeParams,
        seats: &OAuthSeats,
        params: &BTreeMap<String, String>,
    ) -> io::Result<Value> {
        let keys = &self.config.keys_dir;
        let ticket = mint_opaque_token()?;
        let registration = bridge::registration(keys, &auth.resource, seats)?;
        let mut page = bridge::change(
            keys,
            json!({"Begin":{
                "registration":registration, "ticket":browser_binding(&self.config.public_issuer.raw, &ticket, params),
                "client":auth.client.name, "client_id":auth.client.client_id,
                "redirect_uri":auth.redirect_uri, "redirect_host":auth.redirect_host, "scope":auth.scope
            }}),
        )?;
        // This is an unauthenticated browser. Keep private labels and stable ids in the app.
        if let Some(tiles) = page["projects"].as_array_mut() {
            for (index, tile) in tiles.iter_mut().enumerate() {
                if tile["locked"] == true {
                    tile["name"] = json!("Private project");
                    tile["id"] = json!(format!("locked-{index}"));
                }
            }
        }
        page["ticket"] = json!(ticket.as_str());
        Ok(page)
    }

    fn finish(
        &self,
        params: &BTreeMap<String, String>,
        decision: &str,
        now: u64,
    ) -> io::Result<Response> {
        let keys = &self.config.keys_dir;
        let issuer = self.config.public_issuer.raw.as_str();
        let ticket = browser_binding(
            issuer,
            params.get("ticket").ok_or_else(bridge::denied)?,
            params,
        );
        let client_id = params.get("client_id").ok_or_else(bridge::denied)?;
        let redirect = params.get("redirect_uri").ok_or_else(bridge::denied)?;
        super::http::validate_redirect_uri(redirect, &self.config.allow_redirect_hosts)
            .map_err(|_| bridge::denied())?;
        let echo = params.get("state").map(String::as_str);
        let poll = decision == "poll";
        if poll && bridge::status(keys, Some(&ticket))?["ready"] == false {
            return Ok(json_response(200, json!({"location":null}).to_string()));
        }
        let mut consent = match decision {
            "deny" | "poll" => Value::Null,
            "approve" => {
                let raw = params.get("consent_code").ok_or_else(bridge::denied)?;
                let hash = ring::digest::digest(&ring::digest::SHA256, raw.as_bytes());
                let digest: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
                let projects: Vec<_> = params
                    .keys()
                    .filter_map(|k| k.strip_prefix("project_"))
                    .collect();
                let chosen_length = params
                    .get("length")
                    .or_else(|| params.get("session_length"))
                    .map(String::as_str)
                    .unwrap_or("30d");
                json!({"subject":params.get("subject"), "projects":projects, "digest":digest,
                    "length":chosen_length})
            }
            _ => return Err(bridge::denied()),
        };
        let state_path = self.state_path();
        // Consume exactly once. Only the waiting browser knows the ticket. It cannot
        // swap the PKCE challenge, client, redirect, resource, scope or echoed state.
        let location = OAuthState::with_lock(&state_path, || {
            let mut state = OAuthState::load_or_empty(&state_path)?;
            // Existing CLI vouchers remain single-use, subject-bound and digest-only.
            // This signal is constructed here, never taken from an HTTP parameter.
            if decision == "approve" {
                let raw = params.get("consent_code").ok_or_else(bridge::denied)?;
                let digest = ConsentDigest::for_consent_code(raw);
                if let Some(local) = state
                    .consent_codes
                    .iter_mut()
                    .find(|c| c.consent_digest.ct_eq(&digest))
                {
                    if local.used
                        || local.expires_at <= now
                        || params.get("subject") != Some(&local.subject)
                    {
                        return Err(bridge::denied());
                    }
                    local.used = true;
                    state.save_atomic(&state_path)?;
                    consent["digest"] = Value::Null;
                }
            }
            let result = bridge::change(
                keys,
                json!({"Finish":{
                    "ticket":ticket,"consent":consent,"deny":decision == "deny"
                }}),
            )?;
            // The Gate returns a result only for a matching ticket digest, including on denial.
            // Nothing above can return a redirect on its own.
            let Some(connection) = result["connection"].as_str() else {
                return Ok(build_redirect_location(
                    redirect,
                    &[("error", "access_denied"), ("iss", issuer)],
                    echo,
                ));
            };
            let subject = result["seat"]["subject"]
                .as_str()
                .ok_or_else(bridge::denied)?;
            let (seat, _) = self
                .load_and_verify_seat(subject)
                .map_err(|_| bridge::denied())?;
            if bridge::seat(keys, &seat)? != result["seat"] {
                return Err(bridge::denied());
            }
            let session_length = result["length"]
                .as_str()
                .and_then(SessionLength::parse)
                .ok_or_else(bridge::denied)?;
            let raw = mint_opaque_token()?;
            state.auth_codes.push(AuthCodeRecord {
                code_digest: AuthCodeDigest::for_auth_code(&raw),
                client_id: client_id.clone(),
                redirect_uri: redirect.clone(),
                resource: params.get("resource").ok_or_else(bridge::denied)?.clone(),
                scope: params.get("scope").ok_or_else(bridge::denied)?.clone(),
                code_challenge: params
                    .get("code_challenge")
                    .ok_or_else(bridge::denied)?
                    .clone(),
                subject: subject.to_owned(),
                expires_at: now.saturating_add(AUTH_CODE_TTL_SECS),
                used: false,
                minted_family_id: None,
                session_length,
                connection: Some(connection.to_owned()),
            });
            state.save_atomic(&state_path)?;
            Ok(build_redirect_location(
                redirect,
                &[("code", raw.as_str()), ("iss", issuer)],
                echo,
            ))
        })?;
        if !client_id.starts_with("https://") {
            self.touch_dcr_client(client_id, now);
        }
        Ok(if poll {
            json_response(200, json!({"location":location}).to_string())
        } else {
            redirect_302(location)
        })
    }

    fn live_length(
        &self,
        connection: &str,
        seat: &OAuthSeat,
        event: &str,
    ) -> io::Result<SessionLength> {
        let keys = &self.config.keys_dir;
        let result = bridge::token(keys, connection, bridge::seat(keys, seat)?, event)?;
        result["length"]
            .as_str()
            .and_then(SessionLength::parse)
            .ok_or_else(bridge::denied)
    }

    fn end_connection_id(&self, id: &str) -> io::Result<()> {
        bridge::change(&self.config.keys_dir, json!({"End":{"connection":id}}))?;
        Ok(())
    }

    // A time boundary must cause a commit even with no browser left to poll it.
    pub(super) fn maintain(&self, last: &mut Option<Value>) -> io::Result<()> {
        let keys = &self.config.keys_dir;
        let (_, endpoint) = self.load_books_context().map_err(|_| bridge::denied())?;
        let seats = OAuthSeats::load_or_empty(&self.seats_path())?;
        let current = bridge::registration(keys, &endpoint, &seats)?;
        if last.as_ref() != Some(&current) {
            bridge::change(keys, json!({"Register":current}))?;
            *last = Some(current);
        }
        if bridge::status(keys, None)?["ready"] == true {
            bridge::change(keys, json!("Sweep"))?;
        }
        let _ = reconcile_managed_connections_in(keys);
        Ok(())
    }

    fn handle_authorize_post(
        &self,
        request: Request<'_>,
        query: Option<&str>,
        now: u64,
    ) -> Response {
        if !content_type_is(request.headers, "application/x-www-form-urlencoded") {
            return error_json(
                415,
                "invalid_request",
                "POST /authorize requires application/x-www-form-urlencoded",
            );
        }
        let mut params = match parse_form_unique(request.body) {
            Ok(p) => p,
            Err(why) => return bad_authorize_html(why),
        };
        if let Some(q) = query
            && !q.is_empty()
        {
            let q_params = match parse_form_unique(q) {
                Ok(p) => p,
                Err(why) => return bad_authorize_html(why),
            };
            for (k, v) in q_params {
                if params.insert(k, v).is_some() {
                    return bad_authorize_html("duplicate parameter across query and form body");
                }
            }
        }
        if self.config.managed || params.contains_key("ticket") {
            let Some(decision) = params.get("decision").map(String::as_str) else {
                return bad_authorize_html("missing Owner decision (approve or deny)");
            };
            return self.finish(&params, decision, now).unwrap_or_else(|_| {
                error_json(403, "access_denied", "invalid or ended consent request")
            });
        }
        let auth = match self.validate_authorize_params(&params) {
            Ok(a) => a,
            Err(resp) => return resp,
        };
        let session_length = match params
            .get("session_length")
            .or_else(|| params.get("length"))
        {
            None => SessionLength::default(),
            Some(raw) => match SessionLength::parse(raw) {
                Some(len) => len,
                None => {
                    return error_json(
                        400,
                        "invalid_request",
                        "invalid session_length: expected 7d, 30d, 90d, or until_revoked",
                    );
                }
            },
        };
        let Some(decision) = params.get("decision").map(String::as_str) else {
            return bad_authorize_html("missing Owner decision (approve or deny)");
        };
        if decision == "deny" {
            let loc = build_redirect_location(
                &auth.redirect_uri,
                &[
                    ("error", "access_denied"),
                    ("iss", &self.config.public_issuer.raw),
                ],
                auth.state.as_deref(),
            );
            return redirect_302(loc);
        }
        if decision != "approve" {
            return bad_authorize_html("decision must be \"approve\" or \"deny\"");
        }
        let Some(subject) = params.get("subject").filter(|s| !s.is_empty()) else {
            return bad_authorize_html("missing seat subject");
        };
        let Some(consent_code) = params.get("consent_code").filter(|s| !s.is_empty()) else {
            return bad_authorize_html("missing Owner consent_code");
        };

        // Re-verify seat registration and non-Owner key folder before consuming consent code.
        if let Err(why) = self.load_and_verify_seat(subject) {
            return error_json(403, "access_denied", &why);
        }

        let wanted_consent = ConsentDigest::for_consent_code(consent_code);
        let state_path = self.state_path();
        let issued = OAuthState::with_lock(&state_path, || {
            let mut state = OAuthState::load_or_empty(&state_path)?;
            let mut matched_idx: Option<usize> = None;
            for (i, record) in state.consent_codes.iter().enumerate() {
                if record.consent_digest.ct_eq(&wanted_consent) {
                    matched_idx = Some(i);
                }
            }
            let Some(idx) = matched_idx else {
                return Err(io::Error::new(
                    ErrorKind::PermissionDenied,
                    "invalid Owner consent code",
                ));
            };
            let record = &mut state.consent_codes[idx];
            if record.used || now >= record.expires_at || record.subject != *subject {
                return Err(io::Error::new(
                    ErrorKind::PermissionDenied,
                    "Owner consent code is expired, already used, or bound to another seat",
                ));
            }
            record.used = true;
            let raw_code = mint_opaque_token()?;
            let code_digest = AuthCodeDigest::for_auth_code(&raw_code);
            state.auth_codes.push(AuthCodeRecord {
                code_digest,
                client_id: auth.client.client_id.clone(),
                redirect_uri: auth.redirect_uri.clone(),
                resource: auth.resource.clone(),
                scope: auth.scope.clone(),
                code_challenge: auth.code_challenge.clone(),
                subject: subject.clone(),
                expires_at: now.saturating_add(AUTH_CODE_TTL_SECS),
                used: false,
                minted_family_id: None,
                session_length,
                connection: None,
            });
            state.save_atomic(&state_path)?;
            Ok(raw_code)
        });

        let raw_code = match issued {
            Ok(code) => code,
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                return error_json(403, "access_denied", &e.to_string());
            }
            Err(_) => {
                return error_json(500, "server_error", "failed to mint authorization code");
            }
        };

        if auth.client.is_dcr {
            self.touch_dcr_client(&auth.client.client_id, now);
        }
        let loc = build_redirect_location(
            &auth.redirect_uri,
            &[
                ("code", raw_code.as_str()),
                ("iss", &self.config.public_issuer.raw),
            ],
            auth.state.as_deref(),
        );
        drop(raw_code);
        redirect_302(loc)
    }

    fn load_and_verify_seat(&self, subject: &str) -> Result<(OAuthSeat, PathBuf), String> {
        let seats = OAuthSeats::load(&self.seats_path())
            .map_err(|_| "OAuth seat catalog could not be loaded".to_string())?;
        let seat = seats
            .get(subject)
            .ok_or_else(|| format!("OAuth seat {subject:?} is not registered"))?
            .clone();
        seat.validate().map_err(|e| e.to_string())?;
        let canonical = verify_seat_key_folder(&seat.key_folder, &self.config.keys_dir, true)
            .map_err(|e| e.to_string())?;
        Ok((seat, canonical))
    }

    fn authenticate_token_client(
        &self,
        params: &BTreeMap<String, String>,
    ) -> Result<ResolvedClient, Response> {
        let Some(client_id) = params.get("client_id").filter(|s| !s.is_empty()) else {
            return Err(error_json(401, "invalid_client", "missing client_id"));
        };
        let client = self
            .resolve_client(client_id)
            .map_err(|why| error_json(401, "invalid_client", &why))?;
        match client.auth_method {
            TokenEndpointAuthMethod::None => {
                if params.get("client_secret").is_some_and(|s| !s.is_empty()) {
                    return Err(error_json(
                        401,
                        "invalid_client",
                        "public client must not send client_secret",
                    ));
                }
            }
            TokenEndpointAuthMethod::ClientSecretPost => {
                let Some(secret) = params.get("client_secret").filter(|s| !s.is_empty()) else {
                    return Err(error_json(401, "invalid_client", "missing client_secret"));
                };
                let expected = client.secret_digest.ok_or_else(|| {
                    error_json(500, "server_error", "missing client_secret_digest")
                })?;
                let presented = ClientSecretDigest::for_client(&client.client_id, secret);
                if !expected.ct_eq(&presented) {
                    return Err(error_json(401, "invalid_client", "invalid client_secret"));
                }
            }
        }
        Ok(client)
    }

    fn handle_token(&self, request: Request<'_>, now: u64) -> Response {
        if !content_type_is(request.headers, "application/x-www-form-urlencoded") {
            return error_json(
                400,
                "invalid_request",
                "POST /token requires application/x-www-form-urlencoded",
            );
        }
        let params = match parse_form_unique(request.body) {
            Ok(p) => p,
            Err(why) => return error_json(400, "invalid_request", why),
        };
        let Some(grant_type) = params.get("grant_type").map(String::as_str) else {
            return error_json(400, "invalid_request", "missing grant_type");
        };
        let client = match self.authenticate_token_client(&params) {
            Ok(c) => c,
            Err(resp) => return resp,
        };
        let (books, expected_resource) = match self.load_books_context() {
            Ok(ctx) => ctx,
            Err(resp) => return resp,
        };
        match grant_type {
            "authorization_code" => {
                self.handle_token_auth_code(&params, &client, &books, &expected_resource, now)
            }
            "refresh_token" => {
                self.handle_token_refresh(&params, &client, &books, &expected_resource, now)
            }
            _ => error_json(400, "unsupported_grant_type", "unsupported grant_type"),
        }
    }

    fn handle_token_auth_code(
        &self,
        params: &BTreeMap<String, String>,
        client: &ResolvedClient,
        books: &Books,
        expected_resource: &str,
        now: u64,
    ) -> Response {
        let Some(code) = params.get("code").filter(|s| !s.is_empty()) else {
            return error_json(400, "invalid_request", "missing authorization code");
        };
        let Some(redirect_uri) = params.get("redirect_uri").filter(|s| !s.is_empty()) else {
            return error_json(400, "invalid_request", "missing redirect_uri");
        };
        let Some(resource) = params.get("resource").filter(|s| !s.is_empty()) else {
            return error_json(400, "invalid_target", "missing RFC 8707 resource");
        };
        if resource != expected_resource {
            return error_json(400, "invalid_target", "RFC 8707 resource mismatch");
        }
        let Some(code_verifier) = params.get("code_verifier").filter(|s| !s.is_empty()) else {
            return error_json(400, "invalid_grant", "missing PKCE code_verifier");
        };

        let wanted_code = AuthCodeDigest::for_auth_code(code);
        let state_path = self.state_path();
        let books_path = self.books_path();

        let result: io::Result<Result<Response, Response>> =
            OAuthState::with_lock(&state_path, || {
                let mut state = OAuthState::load_or_empty(&state_path)?;
                let mut matched_idx: Option<usize> = None;
                for (i, rec) in state.auth_codes.iter().enumerate() {
                    if rec.code_digest.ct_eq(&wanted_code) {
                        matched_idx = Some(i);
                    }
                }
                let Some(idx) = matched_idx else {
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "unknown authorization code",
                    )));
                };

                if state.auth_codes[idx].used {
                    // Replay of a used authorization code: revoke any family minted from it!
                    if let Some(fid) = state.auth_codes[idx].minted_family_id.clone() {
                        self.revoke_family_by_id(&mut state, &fid, &books_path)?;
                        state.save_atomic(&state_path)?;
                    }
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "authorization code has already been used",
                    )));
                }

                let rec = state.auth_codes[idx].clone();
                if now >= rec.expires_at {
                    state.auth_codes[idx].used = true;
                    state.save_atomic(&state_path)?;
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "authorization code has expired",
                    )));
                }
                // The code record holds the URI offered at /authorize (with its loopback port),
                // so /token stays an exact match against it.
                if rec.client_id != client.client_id
                    || rec.redirect_uri != *redirect_uri
                    || rec.resource != *resource
                    || rec.scope != books.scope
                    || !verify_pkce_s256(code_verifier, &rec.code_challenge)
                {
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "authorization code binding or PKCE S256 verification failed",
                    )));
                }

                // Mark code used atomically BEFORE issuing tokens.
                state.auth_codes[idx].used = true;
                let (seat, canonical_folder) = match self.load_and_verify_seat(&rec.subject) {
                    Ok(verified) => verified,
                    Err(why) => {
                        state.save_atomic(&state_path)?;
                        return Ok(Err(error_json(403, "access_denied", &why)));
                    }
                };

                let mut session_length = rec.session_length;
                if let Some(id) = &rec.connection {
                    let Ok(length) = self.live_length(id, &seat, "Exchange") else {
                        state.save_atomic(&state_path)?;
                        return Ok(Err(error_json(
                            400,
                            "invalid_grant",
                            "connection unavailable",
                        )));
                    };
                    session_length = length;
                }
                let reconcile_ctx = if self.config.managed
                    || rec.connection.is_some()
                    || state.families.iter().any(|f| f.connection.is_some())
                    || books.entries.iter().any(|e| e.connection.is_some())
                {
                    bridge::list_connections(&self.config.keys_dir)
                        .ok()
                        .map(|listing| {
                            let (_, dead_digests) =
                                apply_vault_listing_to_state(&mut state, &listing);
                            (listing, dead_digests)
                        })
                } else {
                    None
                };
                let access_token = mint_opaque_token()?;
                let refresh_token = mint_opaque_token()?;
                let family_id = mint_random_id("fam")?;
                let access_digest = BearerDigest::for_bearer(&books.issuer, &access_token);
                let refresh_digest = RefreshDigest::for_refresh_token(&refresh_token);
                let access_exp = now.saturating_add(self.config.access_ttl_secs);
                let refresh_exp = session_length.expires_at_from(now);

                state.auth_codes[idx].minted_family_id = Some(family_id.clone());
                state.families.push(RefreshFamily {
                    family_id: family_id.clone(),
                    client_id: client.client_id.clone(),
                    subject: seat.subject.clone(),
                    resource: rec.resource.clone(),
                    scope: rec.scope.clone(),
                    revoked: false,
                    active_access_digest: access_digest,
                    active_refresh_digest: refresh_digest,
                    grace_refresh: None,
                    retired_refresh_digests: Vec::new(),
                    session_length,
                    created_at: now,
                    last_used_at: now,
                    expires_at: refresh_exp,
                    connection: rec.connection.clone(),
                });
                state.save_atomic(&state_path)?;

                let entry = SeatEntry {
                    connection: rec.connection.clone(),
                    digest: access_digest,
                    issuer: books.issuer.clone(),
                    subject: seat.subject.clone(),
                    scope: rec.scope.clone(),
                    key_folder: canonical_folder,
                    place: seat.place.clone(),
                    revoked: false,
                    expires_at: Some(access_exp),
                    tools: seat.tools.clone(),
                    reply_budget: seat.reply_budget,
                    reply_view: seat.reply_view.clone(),
                };
                let books_update = Books::with_lock(&books_path, || {
                    let mut live_books = Books::load(&books_path)?;
                    if live_books.issuer != self.config.public_issuer.raw
                        || live_books.scope != rec.scope
                    {
                        return Err(invalid_input(
                            "books issuer or scope changed during issuance",
                        ));
                    }
                    if let Some((ref listing, ref dead_digests)) = reconcile_ctx {
                        live_books.entries.retain(|existing| {
                            !is_dead_managed_book_entry(existing, dead_digests, listing)
                        });
                    }
                    live_books.add_entry(entry, Some(&self.config.keys_dir))?;
                    live_books.save_atomic(&books_path)?;
                    Ok(())
                });
                if let Err(err) = books_update {
                    if let Some(fam) = state.families.iter_mut().find(|f| f.family_id == family_id)
                    {
                        fam.mark_revoked();
                    }
                    let _ = state.save_atomic(&state_path);
                    return Ok(Err(error_json(
                        403,
                        "access_denied",
                        &format!("failed to register token in books: {err}"),
                    )));
                }

                let resp = token_json_response(
                    &access_token,
                    &refresh_token,
                    self.config.access_ttl_secs,
                    &rec.scope,
                );
                drop(access_token);
                drop(refresh_token);
                Ok(Ok(resp))
            });

        match result {
            Ok(Ok(resp)) => {
                if client.is_dcr {
                    self.touch_dcr_client(&client.client_id, now);
                }
                resp
            }
            Ok(Err(err_resp)) => err_resp,
            Err(err) => {
                eprintln!("mcp-oauth: failed to issue tokens: {err}");
                error_json(500, "server_error", "failed to issue tokens")
            }
        }
    }

    fn handle_token_refresh(
        &self,
        params: &BTreeMap<String, String>,
        client: &ResolvedClient,
        books: &Books,
        expected_resource: &str,
        now: u64,
    ) -> Response {
        let Some(refresh_token) = params.get("refresh_token").filter(|s| !s.is_empty()) else {
            return error_json(400, "invalid_request", "missing refresh_token");
        };
        let wanted_refresh = RefreshDigest::for_refresh_token(refresh_token);
        let state_path = self.state_path();
        let books_path = self.books_path();

        let result: io::Result<Result<Response, Response>> =
            OAuthState::with_lock(&state_path, || {
                let mut state = OAuthState::load_or_empty(&state_path)?;
                // State validation makes the three kinds of digest disjoint. Scan all of
                // them, including retired digests, before deciding how to handle a match.
                enum RefreshUse {
                    Active,
                    Retry,
                    Replay,
                }
                let mut matched = None;
                for (i, fam) in state.families.iter().enumerate() {
                    if fam.active_refresh_digest.ct_eq(&wanted_refresh) {
                        matched = Some((i, RefreshUse::Active));
                    }
                    if let Some(slot) = fam.grace_refresh
                        && slot.digest.ct_eq(&wanted_refresh)
                    {
                        let usage = if now > slot.grace_until {
                            RefreshUse::Replay
                        } else {
                            RefreshUse::Retry
                        };
                        matched = Some((i, usage));
                    }
                    for retired in &fam.retired_refresh_digests {
                        if retired.ct_eq(&wanted_refresh) {
                            matched = Some((i, RefreshUse::Replay));
                        }
                    }
                }
                let Some((idx, usage)) = matched else {
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "unknown refresh token",
                    )));
                };
                let fam = &state.families[idx];
                if fam.revoked
                    || fam.client_id != client.client_id
                    || matches!(usage, RefreshUse::Replay)
                {
                    let digest = fam.active_access_digest;
                    let connection = fam.connection.clone();
                    if state.families[idx].mark_revoked() {
                        state.save_atomic(&state_path)?;
                    }
                    purge_digests_in_books(&books_path, &[digest])?;
                    if let Some(id) = connection {
                        let _ = self.end_connection_id(&id);
                    }
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "refresh token reuse detected; token family revoked",
                    )));
                }
                if fam.connection.is_none() && fam.expires_at.is_some_and(|exp| now >= exp) {
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "refresh token expired",
                    )));
                }
                if fam.resource != expected_resource
                    || params
                        .get("resource")
                        .is_some_and(|r| r != expected_resource)
                {
                    return Ok(Err(error_json(
                        400,
                        "invalid_target",
                        "refresh token resource does not match endpoint",
                    )));
                }
                if let Some(requested_scope) = params.get("scope")
                    && requested_scope != &fam.scope
                {
                    return Ok(Err(error_json(
                        400,
                        "invalid_scope",
                        "refresh token cannot widen or alter scope",
                    )));
                }

                let (seat, canonical_folder) = match self.load_and_verify_seat(&fam.subject) {
                    Ok(verified) => verified,
                    Err(why) => return Ok(Err(error_json(403, "access_denied", &why))),
                };

                let mut session_length = fam.session_length;
                if let Some(id) = fam.connection.clone() {
                    let Ok(length) = self.live_length(&id, &seat, "Refresh") else {
                        if let Ok(listing) = bridge::list_connections(&self.config.keys_dir)
                            && !listing.is_active(&id)
                        {
                            reconcile_locked_state_and_books(
                                &mut state,
                                &state_path,
                                &books_path,
                                &listing,
                            )?;
                        }
                        return Ok(Err(error_json(
                            400,
                            "invalid_grant",
                            "connection unavailable",
                        )));
                    };
                    session_length = length;
                }
                // Only a clean vault listing ends a connection. A sibling it shows ended is marked
                // revoked here and dropped from the books below, not carried along.
                let listing = if self.config.managed
                    || state.families[idx].connection.is_some()
                    || state.families.iter().any(|f| f.connection.is_some())
                    || books.entries.iter().any(|e| e.connection.is_some())
                {
                    bridge::list_connections(&self.config.keys_dir).ok()
                } else {
                    None
                };
                if let Some(listing) = &listing
                    && let Some(id) = &state.families[idx].connection
                    && !listing.is_active(id)
                {
                    reconcile_locked_state_and_books(
                        &mut state,
                        &state_path,
                        &books_path,
                        listing,
                    )?;
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "connection unavailable",
                    )));
                }
                let reconcile_ctx = listing.map(|listing| {
                    let (_, dead_digests) = apply_vault_listing_to_state(&mut state, &listing);
                    (listing, dead_digests)
                });
                let fam = &state.families[idx];
                let new_access = mint_opaque_token()?;
                let new_refresh = mint_opaque_token()?;
                let new_access_digest = BearerDigest::for_bearer(&books.issuer, &new_access);
                let new_refresh_digest = RefreshDigest::for_refresh_token(&new_refresh);
                let access_exp = now.saturating_add(self.config.access_ttl_secs);
                let old_access_digest = fam.active_access_digest;
                let old_refresh_digest = fam.active_refresh_digest;

                let new_entry = SeatEntry {
                    connection: fam.connection.clone(),
                    digest: new_access_digest,
                    issuer: books.issuer.clone(),
                    subject: seat.subject.clone(),
                    scope: fam.scope.clone(),
                    key_folder: canonical_folder,
                    place: seat.place.clone(),
                    revoked: false,
                    expires_at: Some(access_exp),
                    tools: seat.tools.clone(),
                    reply_budget: seat.reply_budget,
                    reply_view: seat.reply_view.clone(),
                };

                // Atomically verify the family's active access token is still present and NOT
                // externally revoked in `mcp-books.json` (e.g. via `oneiron mcp-books revoke`),
                // then revoke the old access token and add the rotated one inside one Books lock.
                let externally_revoked = Books::with_lock(&books_path, || {
                    let mut live_books = Books::load(&books_path)?;
                    if live_books.issuer != self.config.public_issuer.raw
                        || live_books.scope != fam.scope
                    {
                        return Err(invalid_input(
                            "books issuer or scope changed during refresh",
                        ));
                    }
                    let active_ok = live_books
                        .entries
                        .iter()
                        .find(|entry| entry.digest.ct_eq(&old_access_digest))
                        .is_some_and(|entry| !entry.revoked && entry.subject == fam.subject);
                    if !active_ok {
                        return Ok(true);
                    }
                    if let Some((listing, dead_digests)) = &reconcile_ctx {
                        live_books.entries.retain(|existing| {
                            existing.digest.ct_eq(&old_access_digest)
                                || !is_dead_managed_book_entry(existing, dead_digests, listing)
                        });
                    }
                    live_books.revoke_by_digest(&old_access_digest);
                    // The Owner may have edited the seat's projection since a sibling was minted.
                    live_books.sync_active_projection(
                        &new_entry.issuer,
                        &new_entry.subject,
                        &new_entry.scope,
                        &new_entry.key_folder,
                        &new_entry.place,
                        new_entry.tools.as_deref(),
                        new_entry.reply_budget,
                        new_entry.reply_view.as_deref(),
                    );
                    live_books.add_entry(new_entry, Some(&self.config.keys_dir))?;
                    live_books.save_atomic(&books_path)?;
                    Ok(false)
                })?;

                if externally_revoked {
                    let connection = state.families[idx].connection.clone();
                    state.families[idx].mark_revoked();
                    state.save_atomic(&state_path)?;
                    if let Some(id) = connection {
                        let _ = self.end_connection_id(&id);
                    }
                    return Ok(Err(error_json(
                        400,
                        "invalid_grant",
                        "token family was revoked",
                    )));
                }

                let live_fam = &mut state.families[idx];
                if let Some(previous) = live_fam.grace_refresh.take() {
                    live_fam.retired_refresh_digests.push(previous.digest);
                }
                if matches!(usage, RefreshUse::Retry) {
                    live_fam.retired_refresh_digests.push(old_refresh_digest);
                } else {
                    live_fam.grace_refresh = Some(RefreshGraceSlot {
                        digest: old_refresh_digest,
                        grace_until: now.saturating_add(REFRESH_GRACE_WINDOW_SECS),
                    });
                }
                live_fam.active_refresh_digest = new_refresh_digest;
                live_fam.active_access_digest = new_access_digest;
                live_fam.session_length = session_length;
                live_fam.last_used_at = now;
                live_fam.expires_at = live_fam.session_length.expires_at_from(now);
                state.save_atomic(&state_path)?;

                let resp = token_json_response(
                    &new_access,
                    &new_refresh,
                    self.config.access_ttl_secs,
                    &state.families[idx].scope,
                );
                drop(new_access);
                drop(new_refresh);
                Ok(Ok(resp))
            });

        match result {
            Ok(Ok(resp)) => {
                if client.is_dcr {
                    self.touch_dcr_client(&client.client_id, now);
                }
                resp
            }
            Ok(Err(err_resp)) => err_resp,
            Err(err) => {
                eprintln!("mcp-oauth: failed to rotate refresh token: {err}");
                error_json(500, "server_error", "failed to rotate refresh token")
            }
        }
    }

    fn handle_revoke(&self, request: Request<'_>) -> Response {
        if !content_type_is(request.headers, "application/x-www-form-urlencoded") {
            return error_json(
                400,
                "invalid_request",
                "POST /revoke requires application/x-www-form-urlencoded",
            );
        }
        let params = match parse_form_unique(request.body) {
            Ok(p) => p,
            Err(why) => return error_json(400, "invalid_request", why),
        };
        let Some(token) = params.get("token").filter(|s| !s.is_empty()) else {
            return error_json(400, "invalid_request", "missing token parameter");
        };
        // If client_id is supplied for a confidential client, enforce client_secret.
        let caller_client_id = if let Some(cid) = params.get("client_id").filter(|s| !s.is_empty())
        {
            match self.resolve_client(cid) {
                Ok(client) => {
                    if client.auth_method == TokenEndpointAuthMethod::ClientSecretPost {
                        let Some(secret) = params.get("client_secret").filter(|s| !s.is_empty())
                        else {
                            return error_json(401, "invalid_client", "missing client_secret");
                        };
                        let presented = ClientSecretDigest::for_client(&client.client_id, secret);
                        if !client
                            .secret_digest
                            .is_some_and(|expected| expected.ct_eq(&presented))
                        {
                            return error_json(401, "invalid_client", "invalid client_secret");
                        }
                    }
                    Some(client.client_id)
                }
                Err(_) => return error_json(401, "invalid_client", "unknown client_id"),
            }
        } else {
            None
        };

        let books_path = self.books_path();
        let issuer = Books::load(&books_path)
            .map(|b| b.issuer)
            .unwrap_or_else(|_| self.config.public_issuer.raw.clone());
        let access_digest = valid_bearer(token).then(|| BearerDigest::for_bearer(&issuer, token));
        let refresh_digest = RefreshDigest::for_refresh_token(token);

        let state_path = self.state_path();
        let revoke_res = OAuthState::with_lock(&state_path, || {
            let mut state = OAuthState::load_or_empty(&state_path)?;
            let mut digests_to_revoke = Vec::new();
            let mut connections_to_end = Vec::new();
            let mut state_changed = false;
            let mut family_matched_access = false;

            for fam in &mut state.families {
                let mut matches_refresh = fam.active_refresh_digest.ct_eq(&refresh_digest);
                if let Some(slot) = fam.grace_refresh
                    && slot.digest.ct_eq(&refresh_digest)
                {
                    matches_refresh = true;
                }
                for retired in &fam.retired_refresh_digests {
                    if retired.ct_eq(&refresh_digest) {
                        matches_refresh = true;
                    }
                }
                let matches_access = access_digest
                    .as_ref()
                    .is_some_and(|d| fam.active_access_digest.ct_eq(d));
                if matches_access {
                    family_matched_access = true;
                }
                let client_allowed = caller_client_id
                    .as_deref()
                    .is_none_or(|cid| fam.client_id == cid);
                if (matches_refresh || matches_access) && client_allowed {
                    if fam.mark_revoked() {
                        state_changed = true;
                    }
                    digests_to_revoke.push(fam.active_access_digest);
                    if let Some(id) = &fam.connection {
                        connections_to_end.push(id.clone());
                    }
                }
            }
            if state_changed {
                state.save_atomic(&state_path)?;
            }
            if let Some(d) = access_digest
                && (!family_matched_access || caller_client_id.is_none())
            {
                digests_to_revoke.push(d);
            }
            if !digests_to_revoke.is_empty() {
                revoke_digests_in_books(&books_path, &digests_to_revoke)?;
            }
            for id in connections_to_end {
                let _ = self.end_connection_id(&id);
            }
            Ok(())
        });

        match revoke_res {
            Ok(()) => empty_200(),
            Err(err) => {
                eprintln!("mcp-oauth: failed to process revocation: {err}");
                error_json(500, "server_error", "failed to process revocation")
            }
        }
    }

    fn revoke_family_by_id(
        &self,
        state: &mut OAuthState,
        family_id: &str,
        books_path: &Path,
    ) -> io::Result<()> {
        let mut to_revoke = Vec::new();
        let mut connections_to_end = Vec::new();
        for fam in &mut state.families {
            if fam.family_id == family_id {
                fam.mark_revoked();
                to_revoke.push(fam.active_access_digest);
                if let Some(id) = &fam.connection {
                    connections_to_end.push(id.clone());
                }
            }
        }
        if !to_revoke.is_empty() {
            revoke_digests_in_books(books_path, &to_revoke)?;
        }
        for id in connections_to_end {
            let _ = self.end_connection_id(&id);
        }
        Ok(())
    }
}

fn apply_vault_listing_to_state(
    state: &mut OAuthState,
    listing: &bridge::VaultListing,
) -> (bool, Vec<BearerDigest>) {
    let mut state_changed = false;
    let mut dead_digests = Vec::new();
    for fam in &mut state.families {
        if let Some(id) = &fam.connection
            && !listing.is_active(id)
        {
            if fam.mark_revoked() {
                state_changed = true;
            }
            dead_digests.push(fam.active_access_digest);
        }
    }
    (state_changed, dead_digests)
}

fn is_dead_managed_book_entry(
    entry: &SeatEntry,
    dead_digests: &[BearerDigest],
    listing: &bridge::VaultListing,
) -> bool {
    dead_digests.iter().any(|d| entry.digest.ct_eq(d))
        || entry
            .connection
            .as_deref()
            .is_some_and(|id| !listing.is_active(id))
}

fn purge_dead_managed_in_books(
    books_path: &Path,
    dead_digests: &[BearerDigest],
    listing: &bridge::VaultListing,
) -> io::Result<bool> {
    let mut purged = false;
    update_books(books_path, |books| {
        let before = books.entries.len();
        books
            .entries
            .retain(|entry| !is_dead_managed_book_entry(entry, dead_digests, listing));
        purged = books.entries.len() != before;
        purged
    })?;
    Ok(purged)
}

fn reconcile_locked_state_and_books(
    state: &mut OAuthState,
    state_path: &Path,
    books_path: &Path,
    listing: &bridge::VaultListing,
) -> io::Result<bool> {
    let (state_changed, dead_digests) = apply_vault_listing_to_state(state, listing);
    if state_changed {
        state.save_atomic(state_path)?;
    }
    let books_changed = purge_dead_managed_in_books(books_path, &dead_digests, listing)?;
    Ok(state_changed || books_changed)
}

fn purge_digests_in_books(books_path: &Path, digests: &[BearerDigest]) -> io::Result<()> {
    update_books(books_path, |books| {
        let before = books.entries.len();
        books.entries.retain(|e| !digests.contains(&e.digest));
        books.entries.len() != before
    })
}

fn revoke_digests_in_books(books_path: &Path, digests: &[BearerDigest]) -> io::Result<()> {
    update_books(books_path, |books| {
        let mut changed = false;
        for digest in digests {
            changed |= books.revoke_by_digest(digest);
        }
        changed
    })
}

fn update_books(books_path: &Path, update: impl FnOnce(&mut Books) -> bool) -> io::Result<()> {
    Books::with_lock(books_path, || {
        let mut books = match Books::load(books_path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if update(&mut books) {
            books.save_atomic(books_path)?;
        }
        Ok(())
    })
}

fn token_json_response(
    access_token: &Zeroizing<String>,
    refresh_token: &Zeroizing<String>,
    expires_in: u64,
    scope: &str,
) -> Response {
    let body = json!({
        "access_token": access_token.as_str(),
        "token_type": "Bearer",
        "expires_in": expires_in,
        "refresh_token": refresh_token.as_str(),
        "scope": scope,
    })
    .to_string();
    json_response(200, body)
}

fn build_redirect_location(
    redirect_uri: &str,
    params: &[(&str, &str)],
    state: Option<&str>,
) -> String {
    let mut loc = String::from(redirect_uri);
    let mut sep = if redirect_uri.contains('?') { '&' } else { '?' };
    for (k, v) in params {
        loc.push(sep);
        sep = '&';
        loc.push_str(k);
        loc.push('=');
        loc.push_str(&percent_encode(v));
    }
    if let Some(s) = state {
        loc.push(sep);
        loc.push_str("state=");
        loc.push_str(&percent_encode(s));
    }
    loc
}

/// Standalone consent-page stylesheet. A place JSON, an ID or a URI is one run with no break point,
/// and a browser makes a `<fieldset>` at least as wide as its longest run. So every box gives up
/// that minimum and its text may break anywhere: a long value wraps inside the card.
const STANDALONE_CONSENT_PAGE_CSS: &str = r#":root {
  color-scheme: light dark;
  --bg: #F6F2EB;
  --card: #FBF9F5;
  --ink: #1C1B19;
  --muted: #5A564F;
  --accent: #C26D4A;
  --border: #E2DBD0;
  --code-bg: #EFE9DF;
  --btn-ink: #FBF9F5;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #151311;
    --card: #1E1B18;
    --ink: #EFECE6;
    --muted: #A7A096;
    --accent: #D68562;
    --border: #302B26;
    --code-bg: #27231F;
    --btn-ink: #151311;
  }
}
* { box-sizing: border-box; }
body {
  margin: 0;
  min-height: 100vh;
  padding: 2rem 1rem;
  background: var(--bg);
  color: var(--ink);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
  line-height: 1.5;
  display: flex;
  justify-content: center;
  align-items: flex-start;
}
main {
  width: 100%;
  min-width: 0;
  max-width: 40rem;
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 1.75rem 1.75rem 2rem;
}
h1 {
  margin: 0 0 0.35rem;
  font-family: ui-serif, Georgia, Cambria, "Times New Roman", Times, serif;
  font-size: 1.5rem;
  font-weight: 600;
  letter-spacing: -0.01em;
}
.subtitle {
  margin: 0 0 1.25rem;
  color: var(--muted);
  font-size: 0.94rem;
}
dl.meta {
  margin: 0 0 1.35rem;
  padding: 0.9rem 1rem;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--bg);
}
dl.meta dt {
  font-size: 0.78rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
  margin-top: 0.65rem;
}
dl.meta dt:first-child { margin-top: 0; }
dl.meta dd {
  margin: 0.15rem 0 0;
  overflow-wrap: anywhere;
  word-break: break-all;
}
code {
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 0.88em;
  background: var(--code-bg);
  padding: 0.12rem 0.35rem;
  border-radius: 4px;
  overflow-wrap: anywhere;
  word-break: break-word;
  max-width: 100%;
}
fieldset {
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.9rem 1rem;
  margin: 0 0 1.25rem;
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
}
legend {
  padding: 0 0.4rem;
  font-size: 0.88rem;
  font-weight: 600;
  color: var(--muted);
}
.seat-option {
  display: block;
  padding: 0.7rem 0.8rem;
  border: 1px solid var(--border);
  border-radius: 8px;
  margin-bottom: 0.65rem;
  cursor: pointer;
}
.seat-option:last-child { margin-bottom: 0; }
.seat-header {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-weight: 600;
}
.seat-perms {
  margin: 0.45rem 0 0 1.45rem;
  font-size: 0.88rem;
  color: var(--muted);
}
.seat-perms div { margin-top: 0.2rem; }
.seat-option, .seat-perms, .seat-perms div {
  min-width: 0;
  max-width: 100%;
  overflow-wrap: anywhere;
}
.field {
  margin-bottom: 1.15rem;
}
.field label {
  display: block;
  font-size: 0.9rem;
  font-weight: 600;
  margin-bottom: 0.35rem;
}
.field .hint {
  display: block;
  font-size: 0.82rem;
  font-weight: 400;
  color: var(--muted);
  margin-bottom: 0.35rem;
}
input[type="password"], select {
  width: 100%;
  padding: 0.58rem 0.75rem;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--bg);
  color: var(--ink);
  font: inherit;
}
input[type="password"]:focus, select:focus {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.actions {
  display: flex;
  gap: 0.75rem;
  margin-top: 1.35rem;
}
button {
  flex: 1;
  padding: 0.68rem 1rem;
  border-radius: 8px;
  font: inherit;
  font-weight: 600;
  cursor: pointer;
}
.btn-allow {
  background: var(--accent);
  color: var(--btn-ink);
  border: 1px solid var(--accent);
}
.btn-deny {
  background: transparent;
  color: var(--ink);
  border: 1px solid var(--border);
}
.empty {
  margin: 0;
  color: var(--muted);
  font-size: 0.92rem;
}"#;

fn render_standalone_consent_page(
    issuer: &PublicIssuer,
    auth: &AuthorizeParams,
    seats: &OAuthSeats,
) -> String {
    let action = html_escape(&issuer.route_path("/authorize"));
    let client_id = html_escape(&auth.client.client_id);
    let redirect_uri = html_escape(&auth.redirect_uri);
    let resource = html_escape(&auth.resource);
    let scope = html_escape(&auth.scope);
    let challenge = html_escape(&auth.code_challenge);
    let state_input = match &auth.state {
        Some(s) => format!(
            r#"<input type="hidden" name="state" value="{}">"#,
            html_escape(s)
        ),
        None => String::new(),
    };
    let mut seat_options = String::new();
    for (i, seat) in seats.seats.values().enumerate() {
        let checked = if i == 0 { " checked" } else { "" };
        let subj = html_escape(&seat.subject);
        let place = html_escape(&seat.place);
        let tools = match &seat.tools {
            Some(list) => html_escape(&list.join(", ")),
            None => "(default granted tools)".to_string(),
        };
        let reply_budget = match seat.reply_budget {
            Some(bytes) => format!("{bytes} bytes"),
            None => "default".to_string(),
        };
        let reply_view = match &seat.reply_view {
            Some(view) => html_escape(view),
            None => "default".to_string(),
        };
        seat_options.push_str(&format!(
            concat!(
                r#"<label class="seat-option">"#,
                r#"<span class="seat-header"><input type="radio" name="subject" value="{subj}"{checked}> <strong>{subj}</strong></span>"#,
                r#"<div class="seat-perms">"#,
                r#"<div>Place: <code>{place}</code></div>"#,
                r#"<div>Tools: <code>{tools}</code></div>"#,
                r#"<div>Reply budget: <code>{reply_budget}</code> &middot; Reply view: <code>{reply_view}</code></div>"#,
                r#"</div></label>"#
            ),
            subj = subj,
            checked = checked,
            place = place,
            tools = tools,
            reply_budget = reply_budget,
            reply_view = reply_view,
        ));
    }
    if seat_options.is_empty() {
        seat_options.push_str(
            r#"<p class="empty">No OAuth seats are registered. Run <code>oneiron mcp-oauth seat add</code> first.</p>"#,
        );
    }
    format!(
        concat!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">",
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
            "<meta name=\"color-scheme\" content=\"light dark\">",
            "<title>Oneiron OAuth Owner Consent</title>",
            "<style>{css}</style></head><body><main>",
            "<h1>Authorize MCP Remote Client</h1>",
            "<p class=\"subtitle\">Review the client identity, seat permissions, and sliding session length before approving.</p>",
            "<dl class=\"meta\">",
            "<dt>Client ID</dt><dd><code>{client_id}</code></dd>",
            "<dt>Redirect URI</dt><dd><code>{redirect_uri}</code></dd>",
            "<dt>Resource (RFC 8707)</dt><dd><code>{resource}</code></dd>",
            "<dt>Scope</dt><dd><code>{scope}</code></dd>",
            "</dl>",
            "<form method=\"post\" action=\"{action}\">",
            "<input type=\"hidden\" name=\"response_type\" value=\"code\">",
            "<input type=\"hidden\" name=\"client_id\" value=\"{client_id}\">",
            "<input type=\"hidden\" name=\"redirect_uri\" value=\"{redirect_uri}\">",
            "<input type=\"hidden\" name=\"code_challenge\" value=\"{challenge}\">",
            "<input type=\"hidden\" name=\"code_challenge_method\" value=\"S256\">",
            "<input type=\"hidden\" name=\"resource\" value=\"{resource}\">",
            "<input type=\"hidden\" name=\"scope\" value=\"{scope}\">",
            "{state_input}",
            "<fieldset><legend>Seat Permission Summary</legend>{seat_options}</fieldset>",
            "<div class=\"field\">",
            "<label for=\"session_length\">Session Length</label>",
            "<span class=\"hint\">Slides forward on each refresh rotation; revoke anytime.</span>",
            "<select id=\"session_length\" name=\"session_length\">",
            "<option value=\"7d\">7 days (7d)</option>",
            "<option value=\"30d\" selected>30 days (30d, default)</option>",
            "<option value=\"90d\">90 days (90d)</option>",
            "<option value=\"until_revoked\">Until revoked (until_revoked)</option>",
            "</select></div>",
            "<div class=\"field\">",
            "<label for=\"consent_code\">One-time Owner consent code</label>",
            "<span class=\"hint\">Mint with <code>oneiron mcp-oauth consent-code</code>.</span>",
            "<input id=\"consent_code\" type=\"password\" name=\"consent_code\" autocomplete=\"off\">",
            "</div>",
            "<div class=\"actions\">",
            "<button type=\"submit\" class=\"btn-allow\" name=\"decision\" value=\"approve\">Allow</button>",
            "<button type=\"submit\" class=\"btn-deny\" name=\"decision\" value=\"deny\">Deny</button>",
            "</div>",
            "</form></main></body></html>"
        ),
        css = STANDALONE_CONSENT_PAGE_CSS,
        client_id = client_id,
        redirect_uri = redirect_uri,
        resource = resource,
        scope = scope,
        action = action,
        challenge = challenge,
        state_input = state_input,
        seat_options = seat_options,
    )
}

/// Managed consent-page stylesheet. Inline only: the page loads nothing from outside,
/// so the serif stack falls back to Georgia. Day is Tea paper, night is
/// Safelight via `prefers-color-scheme`. No rule draws a box edge anywhere;
/// the card lift is shadow only, controls are flattened with a zero width.
const CONSENT_PAGE_CSS: &str = r#"
:root{
color-scheme:light dark;
--paper:#fffef9;
--card:#FEFEFE;
--ink:#1e2433;
--ink-2:#383e49;
--quiet:#4E5862;
--rest:rgba(30,36,51,0.055);
--rest:color-mix(in srgb, #1e2433 5.5%, transparent);
--picked:rgba(30,36,51,0.13);
--picked:color-mix(in srgb, #1e2433 13%, transparent);
--approve-word:#fffef9;
--shadow:
  0 1px 2px rgba(30,36,51,0.05),
  0 3px 8px -2px rgba(30,36,51,0.06),
  0 12px 28px -12px rgba(30,36,51,0.10);
}
@media (prefers-color-scheme: dark){
:root{
--paper:#1B1815;
--card:#272421;
--ink:#E8E1D5;
--ink-2:#D6CEC1;
--quiet:#BAB3A4;
--rest:rgba(232,225,213,0.055);
--rest:color-mix(in srgb, #E8E1D5 5.5%, transparent);
--picked:rgba(232,225,213,0.13);
--picked:color-mix(in srgb, #E8E1D5 13%, transparent);
--approve-word:#131110;
--shadow:
  0 1px 2px rgba(0,0,0,0.22),
  0 3px 8px -2px rgba(0,0,0,0.26),
  0 12px 28px -12px rgba(0,0,0,0.40);
}
}
*{box-sizing:border-box}
html,body{
  margin:0;
  padding:0;
}
body{
  overflow-wrap:anywhere;
  background:var(--paper);
  color:var(--ink-2);
  font-family:"Source Serif 4",Georgia,serif;
  font-size:14px;
  line-height:1.45;
  padding:16px;
}
.card{
  background:var(--card);
  border-radius:12px;
  box-shadow:var(--shadow);
  margin:0 auto;
  max-width:480px;
  padding:16px;
}
.title{
  color:var(--ink);
  font-size:16.5px;
  font-weight:560;
  line-height:1.3;
  margin:0;
}
.host{margin:4px 0 0}
.quiet{
  color:var(--quiet);
  font-size:12.5px;
}
.group{margin-top:16px}
.group-title{
  color:var(--quiet);
  font-size:12.5px;
  font-weight:560;
  margin:0 0 8px;
}
.keys{
  display:flex;
  flex-wrap:wrap;
  gap:6px;
}
.key{
  align-items:center;
  background:var(--rest);
  border-radius:8px;
  color:var(--ink);
  cursor:pointer;
  display:inline-flex;
  height:32px;
  padding:0 12px;
  position:relative;
}
.key:has(input:checked){background:var(--picked)}
.key:has(input:focus-visible){background:var(--picked)}
.key input{
  height:1px;
  margin:0;
  opacity:0;
  position:absolute;
  width:1px;
}
.option{
  align-items:flex-start;
  background:transparent;
  border-radius:8px;
  cursor:pointer;
  display:flex;
  padding:8px 10px;
}
.option:hover{background:var(--rest)}
.option:has(input:checked){background:var(--rest)}
.option input{
  accent-color:var(--ink);
  margin:3px 8px 0 0;
}
.option.locked{
  cursor:not-allowed;
  opacity:0.65;
}
.option.locked:hover{background:transparent}
:focus-visible{
  outline:none;
  text-decoration:underline;
}
.option:has(input:focus-visible),.key:has(input:focus-visible){text-decoration:underline}
strong{
  color:var(--ink);
  font-weight:560;
}
code{
  font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;
  font-size:12.5px;
  word-break:break-all;
}
.field-label{display:block}
.code-input{
  background:var(--rest);
  border:0;
  border-radius:8px;
  color:var(--ink);
  font:inherit;
  font-size:14px;
  height:32px;
  margin-top:6px;
  outline:none;
  padding:0 10px;
  width:100%;
}
.code-input:focus{background:var(--picked)}
.actions{
  display:flex;
  gap:6px;
}
.btn{
  border:0;
  border-radius:8px;
  cursor:pointer;
  flex:1;
  font:inherit;
  font-size:14px;
  height:32px;
  padding:0 16px;
}
.btn.deny{
  background:var(--rest);
  color:var(--ink);
}
.btn.approve{
  background:var(--ink);
  color:var(--approve-word);
  font-weight:560;
}
@media (pointer:coarse){
.key,.btn,.code-input{height:44px}
}
.technical summary{cursor:pointer}
.technical dl{margin:8px 0 0}
.technical dl>div{
  display:flex;
  gap:8px;
  margin-top:6px;
}
.technical dt{
  color:var(--quiet);
  flex:0 0 110px;
  font-size:12.5px;
}
.technical dd{
  margin:0;
  min-width:0;
}
"#;

/// JSON-encodes `raw` as a JavaScript string literal for the inline poll
/// script, neutralising any `</` sequence that could close the script tag.
fn consent_js_string_literal(raw: &str) -> String {
    let encoded = serde_json::to_string(raw).unwrap_or_else(|_| "\"\"".to_string());
    encoded.replace("</", "<\\/")
}

/// Extracts the non-empty `ticket` string from a pending request, if present.
fn consent_ticket_value(pending: Option<&Value>) -> Option<String> {
    pending
        .and_then(|p| p.get("ticket"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Renders the four length keys. Values are the protocol tokens; `30d` is
/// picked, per contract, until the Owner presses another key.
fn consent_length_keys_html() -> String {
    const LENGTHS: [(&str, &str); 4] = [
        ("7d", "7 days"),
        ("30d", "30 days"),
        ("90d", "90 days"),
        ("until_revoked", "Until revoked"),
    ];
    let mut out = String::new();
    for (value, label) in LENGTHS {
        let checked = if value == "30d" { " checked" } else { "" };
        out.push_str(&format!(
            r#"<label class="key"><input type="radio" name="length" value="{value}"{checked}> <span>{label}</span></label>"#
        ));
    }
    out
}

/// Renders the resident radios. With a pending request the engine-supplied
/// residents are authoritative and the seat catalog is not consulted; without
/// one the seat-catalog list is rendered with subject, place and tools.
fn consent_resident_rows_html(seats: &OAuthSeats, pending: Option<&Value>) -> String {
    let mut out = String::new();
    match pending {
        Some(p) => {
            let mut first = true;
            if let Some(list) = p.get("residents").and_then(Value::as_array) {
                for resident in list {
                    let Some(subject) = resident
                        .get("subject")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let name = resident
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(subject);
                    let checked = if first { " checked" } else { "" };
                    first = false;
                    let subj = html_escape(subject);
                    let subject_note = if name != subject {
                        format!(r#" <span class="quiet">({subj})</span>"#)
                    } else {
                        String::new()
                    };
                    out.push_str(&format!(
                        r#"<label class="option"><input type="radio" name="subject" value="{subj}"{checked}> <span><strong>{}</strong>{subject_note}</span></label>"#,
                        html_escape(name)
                    ));
                }
            }
            if first {
                out.push_str(r#"<p class="quiet">No resident is available for this request.</p>"#);
            }
        }
        None => {
            let mut first = true;
            for seat in seats.seats.values() {
                let checked = if first { " checked" } else { "" };
                first = false;
                let subj = html_escape(&seat.subject);
                let place = html_escape(&seat.place);
                let tools = match &seat.tools {
                    Some(list) => html_escape(&list.join(", ")),
                    None => "(default granted tools)".to_string(),
                };
                out.push_str(&format!(
                    r#"<label class="option"><input type="radio" name="subject" value="{subj}"{checked}> <span><strong>{subj}</strong> <span class="quiet">place:</span> <code>{place}</code> <span class="quiet">tools:</span> <code>{tools}</code></span></label>"#
                ));
            }
            if first {
                out.push_str(
                    "<p>No OAuth seats are registered. Run <code>oneiron mcp-oauth seat add</code> first.</p>",
                );
            }
        }
    }
    out
}

/// Renders the projects section for a pending request, unlocked projects
/// first (opt in explicitly) and locked projects last behind a
/// lock: unchecked and disabled, so a browser submission can never offer
/// them.
fn consent_project_section_html(pending: Option<&Value>) -> String {
    let Some(p) = pending else {
        return String::new();
    };
    let mut unlocked = String::new();
    let mut locked = String::new();
    if let Some(list) = p.get("projects").and_then(Value::as_array) {
        for project in list {
            let Some(id) = project
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let name = project
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            let id_escaped = html_escape(id);
            let name_escaped = html_escape(name);
            if project
                .get("locked")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                locked.push_str(&format!(
                    r#"<label class="option locked"><input type="checkbox" name="project_{id_escaped}" value="{id_escaped}" disabled> <span>{name_escaped} <span class="quiet">&#128274; (locked)</span></span></label>"#
                ));
            } else {
                unlocked.push_str(&format!(
                    r#"<label class="option"><input type="checkbox" name="project_{id_escaped}" value="{id_escaped}"> <span>{name_escaped}</span></label>"#
                ));
            }
        }
    }
    let mut rows = unlocked;
    rows.push_str(&locked);
    if rows.is_empty() {
        rows.push_str(r#"<p class="quiet">No projects are offered for this request.</p>"#);
    }
    format!(r#"<section class="group"><h2 class="group-title">Projects</h2>{rows}</section>"#)
}

/// Renders the waiting-browser poll script. It POSTs same-origin to the
/// authorize route with `decision=poll` and every hidden input of the form
/// (protocol ids plus `ticket`, never the `consent_code` password field and
/// never an authorization code), then navigates when the server returns a
/// `location`.
fn consent_poll_script_html(nonce_escaped: &str, poll_url: &str) -> String {
    let mut out = String::new();
    out.push_str("<script nonce=\"");
    out.push_str(nonce_escaped);
    out.push_str("\">\n(function () {\n");
    out.push_str("var form = document.getElementById(\"consent-form\");\n");
    out.push_str("if (!form) { return; }\n");
    out.push_str("var pollUrl = ");
    out.push_str(&consent_js_string_literal(poll_url));
    out.push_str(";\nvar busy = false; var stopped = false;\nvar timer = null;\n");
    out.push_str(
        r#"function stopPolling() {
  stopped = true;
  if (timer !== null) {
    window.clearInterval(timer);
    timer = null;
  }
}
function poll() {
  if (stopped || busy) { return; }
  busy = true;
  var body = new URLSearchParams();
  form.querySelectorAll('input[type="hidden"]').forEach(function (input) {
    body.append(input.name, input.value);
  });
  body.set("decision", "poll");
  fetch(pollUrl, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: body.toString(),
    credentials: "same-origin",
    cache: "no-store"
  })
    .then(function (response) { return response.ok ? response.json() : null; })
    .then(function (data) {
      if (!stopped && data && typeof data.location === "string" && data.location !== "") {
        stopPolling();
        window.location.href = data.location;
      }
    })
    .catch(function () { return; })
    .finally(function () { busy = false; });
}
form.addEventListener("submit", stopPolling);
poll();
timer = window.setInterval(poll, 1000);
"#,
    );
    out.push_str("})();\n</script>");
    out
}

/// Renders the managed browser Owner-consent page with per-response CSP nonces
/// and optional 1,000 ms in-app Check-in poll script.
fn render_consent_page(
    issuer: &PublicIssuer,
    auth: &AuthorizeParams,
    seats: &OAuthSeats,
    pending: Option<&Value>,
    nonce: &str,
) -> String {
    let action_raw = issuer.route_path("/authorize");
    let action = html_escape(&action_raw);
    let nonce_escaped = html_escape(nonce);
    let client_name = if auth.client.name.trim().is_empty() {
        auth.client.client_id.as_str()
    } else {
        auth.client.name.as_str()
    };
    let redirect_host = if auth.redirect_host.trim().is_empty() {
        auth.redirect_uri.as_str()
    } else {
        auth.redirect_host.as_str()
    };
    let client_name_escaped = html_escape(client_name);
    let redirect_host_escaped = html_escape(redirect_host);
    let client_id = html_escape(&auth.client.client_id);
    let redirect_uri = html_escape(&auth.redirect_uri);
    let resource = html_escape(&auth.resource);
    let scope = html_escape(&auth.scope);
    let challenge = html_escape(&auth.code_challenge);
    let state_input = match &auth.state {
        Some(s) => format!(
            r#"<input type="hidden" name="state" value="{}">"#,
            html_escape(s)
        ),
        None => String::new(),
    };
    let state_row = match &auth.state {
        Some(s) => format!(
            "<div><dt>State</dt><dd><code>{}</code></dd></div>",
            html_escape(s)
        ),
        None => String::new(),
    };
    let ticket = consent_ticket_value(pending);
    let ticket_input = match &ticket {
        Some(t) => format!(
            r#"<input type="hidden" name="ticket" value="{}">"#,
            html_escape(t)
        ),
        None => String::new(),
    };
    let resident_rows = consent_resident_rows_html(seats, pending);
    let project_section = consent_project_section_html(pending);
    let length_keys = consent_length_keys_html();
    let poll_script = if ticket.is_some() {
        consent_poll_script_html(&nonce_escaped, &action_raw)
    } else {
        String::new()
    };
    let noscript_note = if ticket.is_some() {
        r#"<noscript><p class="quiet group">JavaScript is off. Approve or deny here, or enable JavaScript to continue from the app.</p></noscript>"#
    } else {
        ""
    };
    format!(
        concat!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">",
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
            "<title>Oneiron OAuth Owner Consent</title>",
            "<style nonce=\"{nonce_escaped}\">{css}</style></head><body>",
            "<main class=\"card\">",
            "<h1 class=\"title\">{client_name_escaped}</h1>",
            "<p class=\"quiet host\">{redirect_host_escaped}</p>",
            "<p class=\"quiet\">Check the host before approving. The app supplies its own name.</p>",
            "<form id=\"consent-form\" method=\"post\" action=\"{action}\">",
            "<input type=\"hidden\" name=\"response_type\" value=\"code\">",
            "<input type=\"hidden\" name=\"client_id\" value=\"{client_id}\">",
            "<input type=\"hidden\" name=\"redirect_uri\" value=\"{redirect_uri}\">",
            "<input type=\"hidden\" name=\"code_challenge\" value=\"{challenge}\">",
            "<input type=\"hidden\" name=\"code_challenge_method\" value=\"S256\">",
            "<input type=\"hidden\" name=\"resource\" value=\"{resource}\">",
            "<input type=\"hidden\" name=\"scope\" value=\"{scope}\">",
            "{state_input}{ticket_input}",
            "<section class=\"group\"><h2 class=\"group-title\">Resident</h2>{resident_rows}</section>",
            "{project_section}",
            "<section class=\"group\"><h2 class=\"group-title\">Length</h2>",
            "<div class=\"keys\">{length_keys}</div>",
            "<p class=\"quiet\">Refresh starts the length again.</p></section>",
            "<section class=\"group\">",
            "<label class=\"quiet field-label\" for=\"consent_code\">One-time Owner consent code from Connections</label>",
            "<input class=\"code-input\" type=\"password\" id=\"consent_code\" name=\"consent_code\" autocomplete=\"off\">",
            "</section>",
            "<div class=\"group actions\">",
            "<button class=\"btn deny\" type=\"submit\" name=\"decision\" value=\"deny\">Deny</button>",
            "<button class=\"btn approve\" type=\"submit\" name=\"decision\" value=\"approve\">Approve</button>",
            "</div>",
            "</form>",
            "{noscript_note}",
            "<details class=\"group technical\"><summary class=\"quiet\">Technical details</summary><dl>",
            "<div><dt>Client ID</dt><dd><code>{client_id}</code></dd></div>",
            "<div><dt>Redirect URI</dt><dd><code>{redirect_uri}</code></dd></div>",
            "<div><dt>Resource</dt><dd><code>{resource}</code></dd></div>",
            "<div><dt>Scope</dt><dd><code>{scope}</code></dd></div>",
            "<div><dt>Code challenge</dt><dd><code>{challenge}</code></dd></div>",
            "{state_row}",
            "</dl></details>",
            "</main>",
            "{poll_script}",
            "</body></html>"
        ),
        nonce_escaped = nonce_escaped,
        css = CONSENT_PAGE_CSS,
        client_name_escaped = client_name_escaped,
        redirect_host_escaped = redirect_host_escaped,
        action = action,
        client_id = client_id,
        redirect_uri = redirect_uri,
        challenge = challenge,
        resource = resource,
        scope = scope,
        state_input = state_input,
        ticket_input = ticket_input,
        resident_rows = resident_rows,
        project_section = project_section,
        length_keys = length_keys,
        noscript_note = noscript_note,
        state_row = state_row,
        poll_script = poll_script,
    )
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod consent_tests;

fn no_store_headers() -> Vec<(String, String)> {
    vec![
        ("Cache-Control".into(), "no-store".into()),
        ("Pragma".into(), "no-cache".into()),
    ]
}

fn json_response(status: u16, body: String) -> Response {
    let mut headers = no_store_headers();
    headers.push(("Content-Type".into(), "application/json".into()));
    Response {
        status,
        headers,
        body,
    }
}

fn error_json(status: u16, error: &str, description: &str) -> Response {
    json_response(
        status,
        json!({ "error": error, "error_description": description }).to_string(),
    )
}

fn standalone_html_response(status: u16, html: String) -> Response {
    let mut headers = no_store_headers();
    headers.push(("Content-Type".into(), "text/html; charset=utf-8".into()));
    headers.push(("X-Frame-Options".into(), "DENY".into()));
    headers.push((
        "Content-Security-Policy".into(),
        "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; form-action 'self'"
            .into(),
    ));
    Response {
        status,
        headers,
        body: html,
    }
}

fn managed_html_response(status: u16, html: String, nonce: &str, origin: &str) -> Response {
    let mut headers = no_store_headers();
    headers.push(("Content-Type".into(), "text/html; charset=utf-8".into()));
    headers.push(("X-Frame-Options".into(), "DENY".into()));
    headers.push(("Referrer-Policy".into(), "no-referrer".into()));
    headers.push((
        "Content-Security-Policy".into(),
        format!(
            "default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self' {origin}; connect-src 'self'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'"
        ),
    ));
    Response {
        status,
        headers,
        body: html,
    }
}

fn bad_authorize_html(reason: &str) -> Response {
    let escaped = html_escape(reason);
    standalone_html_response(
        400,
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>Invalid Authorization Request</title></head><body><h1>400 Bad Request</h1><p>{escaped}</p></body></html>"
        ),
    )
}

fn redirect_302(location: String) -> Response {
    let mut headers = no_store_headers();
    headers.push(("Location".into(), location));
    Response {
        status: 302,
        headers,
        body: String::new(),
    }
}

fn method_not_allowed(allow: &'static str) -> Response {
    let mut headers = no_store_headers();
    headers.push(("Allow".into(), allow.into()));
    headers.push(("Content-Type".into(), "application/json".into()));
    Response {
        status: 405,
        headers,
        body: json!({ "error": "method_not_allowed", "error_description": "method not allowed" })
            .to_string(),
    }
}

fn empty_200() -> Response {
    Response {
        status: 200,
        headers: no_store_headers(),
        body: String::new(),
    }
}

/// Strictly loopback-bound TCP HTTP/1.1 server for [`OAuthService`].
pub struct OAuthServer {
    listener: TcpListener,
    local_addr: SocketAddr,
    service: Arc<OAuthService>,
}

impl OAuthServer {
    /// Binds strictly to a loopback `SocketAddr` (`127.0.0.1:<port>` or `[::1]:<port>`).
    /// Refuses any non-loopback address BEFORE calling `TcpListener::bind`.
    pub fn bind(listen: SocketAddr, service: Arc<OAuthService>) -> io::Result<Self> {
        if !listen.ip().is_loopback() {
            return Err(invalid_input(format!(
                "OAuth server refuses non-loopback listen address {listen}: use 127.0.0.1:<port> or [::1]:<port>"
            )));
        }
        let listener = TcpListener::bind(listen)?;
        let local_addr = listener.local_addr()?;
        if !local_addr.ip().is_loopback() || local_addr.port() == 0 {
            return Err(invalid_input(format!(
                "bound OAuth listener address {local_addr} is not a valid loopback socket"
            )));
        }
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            local_addr,
            service,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Runs the accept loop until `stop` becomes true, enforcing loopback peer verification and
    /// bounded worker concurrency.
    pub fn serve(&self, stop: &AtomicBool) {
        let inflight = Arc::new(AtomicUsize::new(0));
        let mut workers: Vec<JoinHandle<()>> = Vec::new();

        let mut last = None;
        let mut due = std::time::Instant::now();
        while !stop.load(Ordering::Acquire) {
            if self.service.config.managed && std::time::Instant::now() >= due {
                if self.service.maintain(&mut last).is_err() {
                    last = None;
                }
                due = std::time::Instant::now() + Duration::from_secs(1);
            }
            workers.retain(|h| !h.is_finished());
            match self.listener.accept() {
                Ok((stream, peer)) => {
                    if !peer.ip().is_loopback()
                        || !stream.peer_addr().is_ok_and(|p| p.ip().is_loopback())
                    {
                        drop(stream);
                        continue;
                    }
                    if inflight.fetch_add(1, Ordering::AcqRel) >= MAX_INFLIGHT_CONNS {
                        inflight.fetch_sub(1, Ordering::AcqRel);
                        drop(stream);
                        continue;
                    }
                    let service = Arc::clone(&self.service);
                    let inflight_guard = Arc::clone(&inflight);
                    workers.push(thread::spawn(move || {
                        serve_one_stream(stream, &service);
                        inflight_guard.fetch_sub(1, Ordering::AcqRel);
                    }));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(ACCEPT_POLL);
                }
                Err(_) => {
                    thread::sleep(ACCEPT_POLL);
                }
            }
        }
        for handle in workers {
            let _ = handle.join();
        }
    }
}

fn serve_one_stream(mut stream: TcpStream, service: &OAuthService) {
    let _ = stream.set_nonblocking(false);
    let timeout = service.config.io_timeout;
    let response = match read_http_request(&mut stream, timeout) {
        Ok(WireRequest::Empty) => return,
        Ok(WireRequest::Reject(status, msg)) => error_json(status, "invalid_request", msg),
        Ok(WireRequest::Ready(owned)) => {
            let mut header_buf = Vec::with_capacity(owned.headers.len());
            let req = borrow_request(&owned, &mut header_buf);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            service.handle(req, now)
        }
        Err(_) => return,
    };
    let _ = write_http_response(&mut stream, response, timeout);
}

fn invalid_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, msg.into())
}
