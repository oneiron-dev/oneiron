//! Minimal, hardened, strictly loopback-bound OAuth 2.1 Authorization Server for remote HTTPS
//! MCP connectors (`mcp-http-owner-oauth-as-for-remote-connectors`):
//! - RFC 8414 Authorization Server Metadata (path-scoped + root alias)
//! - RFC 7591 Dynamic Client Registration (DCR) + Client ID Metadata Documents (CIMD over `rustls`)
//! - RFC 8252 §7.3 loopback `http://` redirect URIs for native clients (allowlisted loopback literal
//!   hosts only; any port at `/authorize`, exact at `/token`)
//! - PKCE `S256` mandatory (RFC 7636)
//! - RFC 8707 single exact `resource` binding + RFC 9207 `iss` parameter on authorization redirects
//! - Explicit Owner consent via one-time digest-stored consent codes
//! - Rotating refresh tokens with retired-token reuse detection and family revocation
//! - RFC 7009 token revocation integrated atomically with `<keys>/mcp-books.json`
//!
//! Zero raw consent codes, authorization codes, access tokens, refresh tokens, or client secrets
//! are ever stored on disk, and zero Owner key folders (including symlink aliases) may be bound.

pub(crate) mod bridge;
pub mod cimd;
pub mod http;
pub mod pkce;
pub mod server;
pub mod store;

#[cfg(test)]
mod tests;

pub use cimd::{CimdFetcher, DEFAULT_CIMD_TIMEOUT, MAX_CIMD_BODY_BYTES, RustlsCimdFetcher};
pub use http::{
    Authority, DEFAULT_OAUTH_IO_TIMEOUT, IPV6_LOOPBACK_LITERAL, LOOPBACK_REDIRECT_HOSTS,
    MAX_OAUTH_BODY_BYTES, MAX_OAUTH_HEADER_BYTES, ParsedRedirectUri, PublicIssuer, RedirectScheme,
    is_loopback_redirect_host, parse_form_unique, parse_redirect_uri, percent_encode,
    redirect_uri_matches, validate_allowlist_host, validate_redirect_uri,
};
pub use pkce::{
    pkce_s256_challenge, validate_code_challenge, validate_code_verifier, verify_pkce_s256,
};
pub use server::{
    AUTH_CODE_TTL_SECS, DEFAULT_ACCESS_TTL_SECS, DEFAULT_CONSENT_CODE_TTL_SECS,
    DEFAULT_REDIRECT_HOSTS, DEFAULT_REFRESH_TTL_SECS, OAuthConfig, OAuthServer, OAuthService,
    WELL_KNOWN_OAUTH_AS, mint_consent_code_in,
};
pub use store::{
    AuthCodeDigest, AuthCodeRecord, ClientSecretDigest, ConsentCodeRecord, ConsentDigest,
    DEFAULT_UNUSED_DCR_CLIENT_TTL_SECS, MAX_DCR_CLIENTS, OAUTH_STORE_VERSION, OAuthClients,
    OAuthSeat, OAuthSeats, OAuthState, RefreshDigest, RefreshFamily, RegisteredClient,
    TokenEndpointAuthMethod, oauth_clients_in, oauth_seats_in, oauth_state_in,
    verify_seat_key_folder,
};
