use super::server::{
    list_clients_in, list_connections_in, remove_client_in, revoke_connection_in,
    set_connection_length_in,
};
use super::store::{REFRESH_GRACE_WINDOW_SECS, RefreshGraceSlot, SessionLength};
use super::*;
use crate::http::books::{BearerDigest, Books, DEFAULT_SCOPE};
use crate::http::{Request, Response};
use host_door_client::{OwnKey, mcp_books_in};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const PUBLIC_ISSUER: &str = "https://mcp.example.test/oauth";
const PUBLIC_HOST: &str = "mcp.example.test";
const PUBLIC_RESOURCE: &str = "https://mcp.example.test/mcp";
const REDIRECT_URI: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
const RFC7636_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const RFC7636_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

struct TestBox {
    root: proofs_host::Machine,
    keys_dir: PathBuf,
    seat_dir: PathBuf,
}

impl TestBox {
    fn new() -> Self {
        let root = proofs_host::Machine::new();
        let keys_dir = root.keys();
        let seat_dir = root.folder().join("seat-alice");
        OwnKey::make(&keys_dir).unwrap();
        OwnKey::make(&seat_dir).unwrap();

        let mut books = Books::new(
            PUBLIC_ISSUER.to_string(),
            DEFAULT_SCOPE.to_string(),
            Vec::new(),
        )
        .unwrap();
        books
            .set_public_endpoint(Some(PUBLIC_RESOURCE.to_string()))
            .unwrap();
        books.save_atomic(&mcp_books_in(&keys_dir)).unwrap();

        Self {
            root,
            keys_dir,
            seat_dir,
        }
    }

    fn edit_alice(&self, edit: impl FnOnce(&mut OAuthSeat)) {
        let path = oauth_seats_in(&self.keys_dir);
        let mut seats = OAuthSeats::load(&path).unwrap();
        edit(seats.seats.get_mut("alice").unwrap());
        seats.save_atomic(&path).unwrap();
    }

    fn register_alice(&self) {
        let seats_path = oauth_seats_in(&self.keys_dir);
        let mut seats = OAuthSeats::new();
        seats
            .add_seat(
                OAuthSeat {
                    subject: "alice".into(),
                    key_folder: self.seat_dir.clone(),
                    place: r#"{"world":"w1"}"#.into(),
                    tools: Some(vec!["notes.list".into(), "notes.create".into()]),
                    reply_budget: Some(16_000),
                    reply_view: Some("model".into()),
                },
                &self.keys_dir,
                true,
            )
            .unwrap();
        seats.save_atomic(&seats_path).unwrap();
    }

    fn service(&self, hosts: &[&str]) -> OAuthService {
        let hosts: Vec<_> = hosts.iter().map(|h| h.to_string()).collect();
        let cfg = OAuthConfig::new(
            self.keys_dir.clone(),
            PUBLIC_ISSUER,
            &hosts,
            &[],
            DEFAULT_ACCESS_TTL_SECS,
            DEFAULT_REFRESH_TTL_SECS,
        )
        .unwrap();
        OAuthService::new(cfg)
    }

    fn no_plaintext(&self, secrets: &[&str]) {
        for name in [
            "mcp-books.json",
            "mcp-oauth-seats.json",
            "mcp-oauth-clients.json",
            "mcp-oauth-state.json",
        ] {
            let p = self.keys_dir.join(name);
            if p.exists() {
                let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "{name} must have mode 0o600");
                let content = fs::read_to_string(p).unwrap();
                for secret in secrets {
                    assert!(!content.contains(secret), "raw secret in {name}");
                }
            }
        }
    }
}

#[derive(Default)]
struct MockCimdFetcher {
    docs: BTreeMap<String, String>,
    calls: AtomicUsize,
}

impl CimdFetcher for MockCimdFetcher {
    fn fetch(&self, url: &str) -> io::Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.docs
            .get(url)
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

fn fixture() -> (TestBox, OAuthService, String) {
    let bx = TestBox::new();
    bx.register_alice();
    let service = bx.service(&[]);
    let id = service.register(REDIRECT_URI, NOW);
    (bx, service, id)
}

const NOW: u64 = 1_800_000_000;
type Pairs<'a> = &'a [(&'a str, &'a str)];

fn form_encode(pairs: Pairs<'_>) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

impl Response {
    #[track_caller]
    fn expect_status(self, status: u16) -> Self {
        assert_eq!(self.status, status, "{}", self.body);
        self
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    #[track_caller]
    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("HTTP {} ({e}): {}", self.status, self.body))
    }

    #[track_caller]
    fn refused(self, status: u16, error: &str) {
        assert_eq!(self.expect_status(status).json()["error"], error);
    }

    #[track_caller]
    fn no_redirect(self) {
        assert_eq!(self.expect_status(400).header("Location"), None);
    }

    #[track_caller]
    fn consent(self) -> Self {
        let response = self.expect_status(200);
        for (name, value) in [
            ("Cache-Control", "no-store"),
            ("Pragma", "no-cache"),
            ("Content-Type", "text/html; charset=utf-8"),
            ("X-Frame-Options", "DENY"),
            ("Referrer-Policy", "no-referrer"),
        ] {
            assert_eq!(response.header(name), Some(value), "{name}");
        }
        response
    }

    #[track_caller]
    fn redirect(self, uri: &str, state: &str) -> BTreeMap<String, String> {
        let response = self.expect_status(302);
        location_params(response.header("Location").unwrap(), uri, Some(state))
    }

    #[track_caller]
    fn poll_redirect(self, state: &str) -> BTreeMap<String, String> {
        let response = self.expect_status(200).json();
        location_params(
            response["location"].as_str().unwrap(),
            REDIRECT_URI,
            Some(state),
        )
    }

    #[track_caller]
    fn tokens(self) -> (String, String) {
        let value = self.expect_status(200).json();
        assert_eq!(value["token_type"], "Bearer");
        assert_eq!(value["expires_in"], DEFAULT_ACCESS_TTL_SECS);
        (
            value["access_token"].as_str().unwrap().into(),
            value["refresh_token"].as_str().unwrap().into(),
        )
    }
}

impl OAuthService {
    fn send(
        &self,
        method: &str,
        target: &str,
        headers: Pairs<'_>,
        body: &str,
        at: u64,
    ) -> Response {
        self.handle(
            Request {
                method,
                target,
                headers,
                body,
            },
            at,
        )
    }

    fn register_json(&self, body: Value, at: u64) -> Response {
        self.send(
            "POST",
            "/oauth/register",
            &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
            &body.to_string(),
            at,
        )
    }

    fn registration(&self, uri: &str, auth: &str, at: u64) -> Response {
        let body = json!({"redirect_uris":[uri],"token_endpoint_auth_method":auth});
        self.register_json(body, at)
    }

    fn register(&self, uri: &str, at: u64) -> String {
        let app = self.registration(uri, "none", at).expect_status(201).json();
        app["client_id"].as_str().unwrap().into()
    }

    fn confidential(&self, at: u64) -> Value {
        self.registration(REDIRECT_URI, "client_secret_post", at)
            .expect_status(201)
            .json()
    }

    fn page(&self, fields: Pairs<'_>, at: u64) -> Response {
        self.send(
            "GET",
            &format!("/oauth/authorize?{}", form_encode(fields)),
            &[("Host", PUBLIC_HOST)],
            "",
            at,
        )
    }

    fn post(&self, target: &str, fields: Pairs<'_>, at: u64) -> Response {
        self.send(
            "POST",
            target,
            &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            &form_encode(fields),
            at,
        )
    }

    fn app<'a>(&'a self, id: &'a str) -> App<'a> {
        App {
            svc: self,
            id,
            redirect: REDIRECT_URI,
            secret: None,
        }
    }
}

#[derive(Clone, Copy)]
struct App<'a> {
    svc: &'a OAuthService,
    id: &'a str,
    redirect: &'a str,
    secret: Option<&'a str>,
}

struct Grant {
    consent: zeroize::Zeroizing<String>,
    verifier: String,
    code: String,
    access: String,
    refresh: String,
}

impl Grant {
    fn secrets(&self) -> [&str; 5] {
        [
            &self.consent,
            &self.code,
            &self.verifier,
            &self.access,
            &self.refresh,
        ]
    }
}

impl<'client> App<'client> {
    fn returning_to(mut self, uri: &'client str) -> Self {
        self.redirect = uri;
        self
    }

    fn fields<'a>(&'a self, challenge: &'a str) -> Vec<(&'a str, &'a str)> {
        vec![
            ("response_type", "code"),
            ("client_id", self.id),
            ("redirect_uri", self.redirect),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("resource", PUBLIC_RESOURCE),
            ("scope", DEFAULT_SCOPE),
        ]
    }

    fn page(&self, extra: Pairs<'_>, at: u64) -> Response {
        let mut fields = self.fields(RFC7636_CHALLENGE);
        fields.extend_from_slice(extra);
        self.svc.page(&fields, at)
    }

    fn approve(&self, consent: &str, challenge: &str, extra: Pairs<'_>, at: u64) -> Response {
        let mut fields = self.fields(challenge);
        fields.extend_from_slice(extra);
        fields.extend([
            ("subject", "alice"),
            ("consent_code", consent),
            ("decision", "approve"),
        ]);
        self.svc.post("/oauth/authorize", &fields, at)
    }

    fn token(&self, code: &str, verifier: &str, at: u64) -> Response {
        let mut fields = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", self.id),
            ("redirect_uri", self.redirect),
            ("resource", PUBLIC_RESOURCE),
            ("code_verifier", verifier),
        ];
        if let Some(secret) = self.secret {
            fields.push(("client_secret", secret));
        }
        self.svc.post("/oauth/token", &fields, at)
    }

    fn approved_code(&self, state: &str, at: u64) -> String {
        let (consent, _) = self.svc.mint_consent_code("alice", 300, at).unwrap();
        self.approve(&consent, RFC7636_CHALLENGE, &[("state", state)], at)
            .redirect(self.redirect, state)
            .remove("code")
            .unwrap()
    }

    fn grant(&self, state: &str, lengths: Pairs<'_>, at: u64) -> Grant {
        let verifier = format!("{RFC7636_VERIFIER}-{state}");
        let (consent, _) = self.svc.mint_consent_code("alice", 300, at).unwrap();
        let mut extra = vec![("state", state)];
        extra.extend_from_slice(lengths);
        let code = self
            .approve(&consent, &pkce_s256_challenge(&verifier), &extra, at)
            .redirect(self.redirect, state)
            .remove("code")
            .unwrap();
        let (access, refresh) = self.token(&code, &verifier, at + 1).tokens();
        Grant {
            consent,
            verifier,
            code,
            access,
            refresh,
        }
    }

    fn refresh(&self, token: &str, at: u64) -> Response {
        self.refresh_with(token, PUBLIC_RESOURCE, None, at)
    }

    fn refresh_with(&self, token: &str, resource: &str, scope: Option<&str>, at: u64) -> Response {
        let mut fields = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", token),
            ("client_id", self.id),
            ("resource", resource),
        ];
        if let Some(scope) = scope {
            fields.push(("scope", scope));
        }
        if let Some(secret) = self.secret {
            fields.push(("client_secret", secret));
        }
        self.svc.post("/oauth/token", &fields, at)
    }
}

#[derive(Debug, PartialEq)]
enum Access {
    Active,
    Revoked,
    Purged,
}

impl TestBox {
    fn books(&self) -> Books {
        Books::load(&mcp_books_in(&self.keys_dir)).unwrap()
    }

    fn edit_books(&self, edit: impl FnOnce(&mut Books)) {
        let path = mcp_books_in(&self.keys_dir);
        Books::with_lock(&path, || {
            let mut books = Books::load(&path)?;
            edit(&mut books);
            books.save_atomic(&path)
        })
        .unwrap();
    }

    #[track_caller]
    fn access(&self, token: &str, expected: Access) {
        let state = match self
            .books()
            .lookup_token(PUBLIC_ISSUER, token, PUBLIC_RESOURCE)
        {
            None => Access::Purged,
            Some(entry) if entry.revoked => Access::Revoked,
            Some(_) => Access::Active,
        };
        assert_eq!(state, expected);
    }

    fn state(&self) -> OAuthState {
        OAuthState::load_or_empty(&oauth_state_in(&self.keys_dir)).unwrap()
    }

    fn family(&self, refresh: &str) -> RefreshFamily {
        let wanted = RefreshDigest::for_refresh_token(refresh);
        self.state()
            .families
            .into_iter()
            .find(|f| f.active_refresh_digest.ct_eq(&wanted))
            .expect("active family")
    }
}

#[test]
fn pkce_s256_rfc7636_appendix_b_and_rejections() {
    assert_eq!(pkce_s256_challenge(RFC7636_VERIFIER), RFC7636_CHALLENGE);
    assert!(verify_pkce_s256(RFC7636_VERIFIER, RFC7636_CHALLENGE));
    assert!(!verify_pkce_s256(
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl",
        RFC7636_CHALLENGE
    ));
    for length in 0..=130 {
        let verifier = "a".repeat(length);
        let valid = (43..=128).contains(&length);
        assert_eq!(validate_code_verifier(&verifier), valid, "{length}");
        assert_eq!(
            verify_pkce_s256(&verifier, &pkce_s256_challenge(&verifier)),
            valid,
            "{length}"
        );
    }
    assert!(validate_code_verifier(&format!(
        "{}ab",
        "Z9._~-".repeat(21)
    )));
    for c in [' ', '+', '/', '=', '@', '!', '\n'] {
        let bad = format!("{}{c}", "a".repeat(42));
        assert!(!validate_code_verifier(&bad), "{c:?}");
        assert!(!verify_pkce_s256(&bad, &pkce_s256_challenge(&bad)));
    }
    assert!(!validate_code_challenge("too-short"));
    assert!(!validate_code_challenge(&format!("{RFC7636_CHALLENGE}=")));

    let (_bx, svc, id) = fixture();
    let app = svc.app(&id);
    let mut fields = app.fields(RFC7636_VERIFIER);
    fields.retain(|(key, _)| *key != "code_challenge_method");
    fields.push(("code_challenge_method", "plain"));
    svc.page(&fields, NOW).no_redirect();
    let (consent, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();
    let approved = app
        .approve(&consent, RFC7636_CHALLENGE, &[], NOW)
        .expect_status(302);
    let code = location_params(approved.header("Location").unwrap(), REDIRECT_URI, None)
        .remove("code")
        .unwrap();
    app.token(&code, &"x".repeat(43), NOW + 1)
        .refused(400, "invalid_grant");
    app.token(&code, RFC7636_VERIFIER, NOW + 2).tokens();
}

fn location_params(location: &str, uri: &str, state: Option<&str>) -> BTreeMap<String, String> {
    let (target, query) = location.split_once('?').unwrap();
    let fields = parse_form_unique(query).unwrap();
    assert_eq!(target, uri);
    assert_eq!(fields["iss"], PUBLIC_ISSUER);
    assert_eq!(fields.get("state").map(String::as_str), state);
    fields
}

#[test]
fn rfc8414_metadata_path_scoped_and_root_alias_and_host_pinning() {
    let bx = TestBox::new();
    let svc = bx.service(&[]);

    for bad in [
        "http://mcp.example.test/oauth",
        "https://mcp.example.test/oauth/",
        "https://mcp.example.test/.well-known/oauth",
        "https://user@mcp.example.test/oauth",
        "https://mcp.example.test/oauth?x=1",
        "https://mcp.example.test/oauth#frag",
    ] {
        assert!(PublicIssuer::parse(bad).is_err(), "must reject {bad}");
    }
    let expected = json!({
        "issuer": PUBLIC_ISSUER,
        "authorization_endpoint": "https://mcp.example.test/oauth/authorize",
        "token_endpoint": "https://mcp.example.test/oauth/token",
        "registration_endpoint": "https://mcp.example.test/oauth/register",
        "revocation_endpoint": "https://mcp.example.test/oauth/revoke",
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none", "client_secret_post"],
        "authorization_response_iss_parameter_supported": true,
        "client_id_metadata_document_supported": true,
        "scopes_supported": [DEFAULT_SCOPE],
    });
    let scoped = "/.well-known/oauth-authorization-server/oauth";
    let root = "/.well-known/oauth-authorization-server";
    let valid = &[("Host", PUBLIC_HOST)];
    let forwarded = [
        ("Host", PUBLIC_HOST),
        ("X-Forwarded-Host", "evil.attacker.test"),
        ("X-Forwarded-Proto", "http"),
        ("Forwarded", "host=evil.attacker.test;proto=http"),
    ];
    for (path, headers) in [
        (scoped, valid.as_slice()),
        (root, &[("Host", "MCP.EXAMPLE.TEST")][..]),
        (scoped, &forwarded),
    ] {
        let response = svc.send("GET", path, headers, "", NOW).expect_status(200);
        assert_eq!(response.header("Cache-Control"), Some("no-store"));
        assert_eq!(response.header("Pragma"), Some("no-cache"));
        assert_eq!(response.json(), expected);
    }
    let invalid: &[Pairs<'_>] = &[
        &[("Host", "evil.example.test")],
        &[("Host", "mcp.example.test:443")],
        &[
            ("Host", "127.0.0.1:8080"),
            ("X-Forwarded-Host", PUBLIC_HOST),
            ("X-Forwarded-Proto", "https"),
            ("Forwarded", "host=mcp.example.test;proto=https"),
        ],
        &[],
        &[("Host", PUBLIC_HOST), ("Host", PUBLIC_HOST)],
    ];
    for path in [root, scoped] {
        for headers in invalid {
            svc.send("GET", path, headers, "", NOW).expect_status(400);
        }
        for method in ["POST", "PUT", "DELETE", "HEAD"] {
            let response = svc.send(method, path, valid, "", NOW).expect_status(405);
            assert_eq!(response.header("Allow"), Some("GET"));
        }
    }
}

#[test]
fn dcr_and_cimd_allowlist_and_owner_folder_symlink_refusal() {
    let bx = TestBox::new();
    let alias = bx.root.folder().join("owner-symlink");
    symlink(&bx.keys_dir, &alias).unwrap();
    for key_folder in [bx.keys_dir.clone(), alias] {
        let seat = OAuthSeat {
            subject: "owner".into(),
            key_folder,
            place: r#"{"world":"w1"}"#.into(),
            tools: None,
            reply_budget: None,
            reply_view: None,
        };
        assert!(
            OAuthSeats::new()
                .add_seat(seat, &bx.keys_dir, true)
                .is_err()
        );
    }

    let callback = "https://connector.example.test/cb";
    let client = "https://cimd.example.test/oauth/client.json";
    let mismatch = "https://cimd.example.test/bad-mismatch.json";
    let oversized = "https://cimd.example.test/too-big.json";
    let doc =
        json!({"client_id":client,"redirect_uris":[callback],"token_endpoint_auth_method":"none"});
    let wrong =
        json!({"client_id":"https://cimd.example.test/other.json","redirect_uris":[REDIRECT_URI]});
    let mock = Arc::new(MockCimdFetcher {
        docs: BTreeMap::from([
            (client.into(), doc.to_string()),
            (mismatch.into(), wrong.to_string()),
            (oversized.into(), " ".repeat(MAX_CIMD_BODY_BYTES + 1)),
        ]),
        ..Default::default()
    });
    let cfg = OAuthConfig::new(
        bx.keys_dir.clone(),
        PUBLIC_ISSUER,
        &["connector.example.test".into()],
        &["cimd.example.test".into()],
        DEFAULT_ACCESS_TTL_SECS,
        DEFAULT_REFRESH_TTL_SECS,
    )
    .unwrap()
    .with_dcr_limits(2, 600)
    .unwrap();
    let svc = OAuthService::with_cimd_fetcher(cfg, mock.clone());
    for uri in [
        "http://chatgpt.com/cb",
        "https://evil.example.test/cb",
        "https://user@chatgpt.com/cb",
        "https://chatgpt.com/cb#frag",
        "https://*.chatgpt.com/cb",
        "https://sub.chatgpt.com/cb",
    ] {
        svc.register_json(json!({"redirect_uris":[uri]}), NOW)
            .expect_status(400);
    }
    let registered = svc.confidential(NOW);
    let id = registered["client_id"].as_str().unwrap();
    bx.no_plaintext(&[registered["client_secret"].as_str().unwrap()]);
    for secret in [None, Some("wrong-secret")] {
        App {
            secret,
            ..svc.app(id)
        }
        .token("dummy-code", RFC7636_VERIFIER, NOW)
        .refused(401, "invalid_client");
    }
    svc.register(callback, NOW);
    for (age, status) in [(10, 429), (601, 201)] {
        svc.register_json(
            json!({"redirect_uris":["https://platform.openai.com/cb"]}),
            NOW + age,
        )
        .expect_status(status);
    }

    bx.register_alice();
    svc.app("https://ssrf.internal.test/client.json")
        .page(&[], NOW)
        .no_redirect();
    assert_eq!(mock.calls.load(Ordering::SeqCst), 0);
    for id in [mismatch, oversized] {
        svc.app(id).page(&[], NOW).no_redirect();
    }
    let app = svc.app(client).returning_to(callback);
    let code = app.approved_code("cimd-st", NOW);
    fs::remove_dir_all(&bx.seat_dir).unwrap();
    symlink(&bx.keys_dir, &bx.seat_dir).unwrap();
    app.token(&code, RFC7636_VERIFIER, NOW + 1)
        .expect_status(403);
    app.approve("unused", RFC7636_CHALLENGE, &[], NOW + 2)
        .expect_status(403);
}

#[test]
fn authorize_iss9207_resource8707_consent_and_single_use_code() {
    let (bx, svc, id) = fixture();
    let app = svc.app(&id);
    svc.app("dcr_does_not_exist").page(&[], NOW).no_redirect();
    app.returning_to("https://chatgpt.com/different_path")
        .page(&[], NOW)
        .no_redirect();
    for resources in [
        vec![],
        vec!["https://other.example.test/mcp"],
        vec![PUBLIC_RESOURCE, PUBLIC_RESOURCE],
    ] {
        let mut fields = app.fields(RFC7636_CHALLENGE);
        fields.retain(|(key, _)| *key != "resource");
        fields.extend(resources.iter().map(|uri| ("resource", *uri)));
        svc.page(&fields, NOW).no_redirect();
    }
    let page = app.page(&[("state", "st-get")], NOW).consent();
    assert!(page.body.contains("alice") && page.body.contains(PUBLIC_RESOURCE));

    let mut denied = app.fields(RFC7636_CHALLENGE);
    denied.extend([("state", "st-deny"), ("decision", "deny")]);
    let query = svc
        .post("/oauth/authorize", &denied, NOW)
        .redirect(REDIRECT_URI, "st-deny");
    assert_eq!(query["error"], "access_denied");

    let (expired, _) = svc.mint_consent_code("alice", 10, NOW).unwrap();
    app.approve(&expired, RFC7636_CHALLENGE, &[], NOW + 10)
        .expect_status(403);
    let (consent, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();
    let approve = |at| app.approve(&consent, RFC7636_CHALLENGE, &[("state", "st-ok")], at);
    let code = approve(NOW)
        .redirect(REDIRECT_URI, "st-ok")
        .remove("code")
        .unwrap();
    approve(NOW + 1).expect_status(403);
    app.token(&code, RFC7636_VERIFIER, NOW + AUTH_CODE_TTL_SECS)
        .refused(400, "invalid_grant");

    let fresh = app.grant("st-2", &[], NOW + 100);
    bx.access(&fresh.access, Access::Active);
    app.token(&fresh.code, &fresh.verifier, NOW + 105)
        .refused(400, "invalid_grant");
    bx.access(&fresh.access, Access::Revoked);
}

#[test]
fn refresh_rejected_after_external_books_revocation_or_entry_removal() {
    let (bx, svc, id) = fixture();
    let app = svc.app(&id);
    let [a, b, c] = [("state-ext-a", 1), ("state-ext-b", 3), ("state-ext-c", 5)]
        .map(|(state, n)| app.grant(state, &[], NOW + n));
    let expired = NOW + DEFAULT_ACCESS_TTL_SECS + 60;
    let (access_c, refresh_c) = app.refresh(&c.refresh, expired).tokens();
    let denied = |refresh: &str, n| {
        let before = bx.books().entries.len();
        app.refresh(refresh, expired + n)
            .refused(400, "invalid_grant");
        assert_eq!(bx.books().entries.len(), before);
    };
    let digest = BearerDigest::for_bearer(PUBLIC_ISSUER, &b.access);
    bx.edit_books(|books| assert!(books.revoke_by_digest(&digest)));
    denied(&b.refresh, 1);
    assert!(
        bx.state()
            .families
            .iter()
            .any(|f| f.active_access_digest.ct_eq(&digest) && f.revoked)
    );
    app.refresh(&b.refresh, expired + 2)
        .refused(400, "invalid_grant");

    bx.edit_books(|books| assert!(!books.revoke_by_subject(None, "alice", None).is_empty()));
    denied(&a.refresh, 3);
    assert!(bx.books().entries.iter().all(|e| e.revoked));
    let digest = BearerDigest::for_bearer(PUBLIC_ISSUER, &access_c);
    bx.edit_books(|books| books.entries.retain(|e| !e.digest.ct_eq(&digest)));
    denied(&refresh_c, 4);
}

#[test]
fn loopback_bind_and_wire_framing_cl_te_refusal() {
    let bx = TestBox::new();
    let svc = Arc::new(bx.service(&[]));

    assert!(OAuthServer::bind("0.0.0.0:0".parse().unwrap(), svc.clone()).is_err());
    let server = OAuthServer::bind("127.0.0.1:0".parse().unwrap(), svc).unwrap();
    let addr = server.local_addr();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = stop.clone();
    let handle = thread::spawn(move || server.serve(&stop_bg));
    let limit = Duration::from_secs(5);
    for (request, headers, status) in [
        (
            "POST /oauth/token",
            "Content-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0",
            400,
        ),
        (
            "POST /oauth/register",
            "Content-Type: application/json\r\nContent-Length: 65537",
            413,
        ),
        ("GET /.well-known/oauth-authorization-server/oauth", "", 200),
    ] {
        let mut client = TcpStream::connect_timeout(&addr, limit).unwrap();
        client.set_read_timeout(Some(limit)).unwrap();
        client.set_write_timeout(Some(limit)).unwrap();
        let headers = if headers.is_empty() {
            String::new()
        } else {
            format!("{headers}\r\n")
        };
        write!(
            client,
            "{request} HTTP/1.1\r\nHost: {PUBLIC_HOST}\r\n{headers}\r\n"
        )
        .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status} ")),
            "{response}"
        );
        if status == 200 {
            assert!(response.contains(PUBLIC_ISSUER));
        }
    }
    stop.store(true, Ordering::Release);
    handle.join().unwrap();
}

const LOOPBACK_REDIRECT_URI: &str = "http://127.0.0.1:54321/callback";

#[test]
fn rfc8252_loopback_redirect_shape_allowlist_and_port_match() {
    let hosts = ["127.0.0.1", "localhost", "[::1]"];
    for host in hosts {
        assert_eq!(validate_allowlist_host(host).unwrap(), host);
    }
    for bad in [
        "::1",
        "[::2]",
        "[0:0:0:0:0:0:0:1]",
        "[::1]:8080",
        "127.0.0.1:8080",
        "[::ffff:127.0.0.1]",
        " [::1]",
    ] {
        assert!(validate_allowlist_host(bad).is_err(), "{bad:?}");
    }
    let loopbacks: Vec<_> = hosts
        .into_iter()
        .chain(["127.0.0.1.evil.com", "evil"])
        .map(str::to_owned)
        .collect();
    for ok in [
        "http://127.0.0.1:54321/callback",
        "http://127.0.0.1/callback",
        "http://localhost:8080/cb?x=1",
        "http://[::1]:7777/callback",
    ] {
        validate_redirect_uri(ok, &loopbacks).unwrap_or_else(|e| panic!("{ok}: {e}"));
    }
    for bad in [
        "http://127.0.0.1.evil.com/cb",
        "http://localhost@evil/cb",
        "http://127.0.0.1@evil/cb",
        "http://localhost:80@evil/cb",
        "http://evil/cb",
        "http://chatgpt.com/cb",
        "http://[0:0:0:0:0:0:0:1]:80/cb",
        "http://127.0.0.1:0/cb",
        "http://127.0.0.1:54321/cb#frag",
        "http://127.0.0.1:54321/a/../cb",
        "http://127.0.0.1:54321//cb",
        "ftp://127.0.0.1/cb",
    ] {
        assert!(validate_redirect_uri(bad, &loopbacks).is_err(), "{bad}");
    }
    assert!(validate_redirect_uri("http://127.0.0.1:1/cb", &["localhost".into()]).is_err());
    assert!(validate_redirect_uri("http://[::1]:1/cb", &["127.0.0.1".into()]).is_err());
    validate_redirect_uri("https://localhost:8443/cb", &loopbacks).unwrap();
    validate_redirect_uri(REDIRECT_URI, &["chatgpt.com".into()]).unwrap();

    assert!(!redirect_uri_matches(
        "https://localhost:8443/cb",
        "https://localhost:9443/cb"
    ));
    assert!(!redirect_uri_matches(
        REDIRECT_URI,
        "https://chatgpt.com:444/connector_platform_oauth_redirect"
    ));
}

#[test]
fn rfc8252_loopback_dcr_reload_authorize_any_port_and_exact_token() {
    let bx = TestBox::new();
    bx.register_alice();
    let plain = bx.service(&["127.0.0.1.evil.com", "evil"]);
    for uri in [
        LOOPBACK_REDIRECT_URI,
        "http://localhost:5555/callback",
        "http://[::1]:5555/callback",
        "http://chatgpt.com/callback",
        "http://127.0.0.1.evil.com/callback",
        "http://localhost@evil/callback",
    ] {
        plain
            .registration(uri, "none", NOW)
            .refused(400, "invalid_redirect_uri");
    }
    let path = oauth_clients_in(&bx.keys_dir);
    assert!(!path.exists());
    let hosts = ["127.0.0.1", "[::1]"];
    let svc = bx.service(&hosts);
    for uri in [
        "http://localhost:5555/callback",
        "http://chatgpt.com/callback",
    ] {
        svc.registration(uri, "none", NOW).expect_status(400);
    }
    let v6 = "http://[::1]:7777/callback";
    let id4 = svc.register(LOOPBACK_REDIRECT_URI, NOW);
    let id6 = svc.register(v6, NOW);
    let reloaded = OAuthClients::load(&path).unwrap();
    for (id, uri) in [(&id4, LOOPBACK_REDIRECT_URI), (&id6, v6)] {
        assert_eq!(reloaded.find(id).unwrap().redirect_uris, [uri]);
    }

    let svc = bx.service(&hosts);
    let offered4 = "http://127.0.0.1:60001/callback";
    let offered6 = "http://[::1]:43210/callback";
    let v4 = svc.app(&id4);
    for (id, registered, redirect) in [
        (&id4, LOOPBACK_REDIRECT_URI, LOOPBACK_REDIRECT_URI),
        (&id4, LOOPBACK_REDIRECT_URI, offered4),
        (&id4, LOOPBACK_REDIRECT_URI, "http://127.0.0.1/callback"),
        (&id6, v6, offered6),
    ] {
        assert!(redirect_uri_matches(registered, redirect));
        svc.app(id).returning_to(redirect).page(&[], NOW).consent();
    }
    assert!(redirect_uri_matches(
        "http://127.0.0.1/callback",
        "http://127.0.0.1:9/callback"
    ));
    assert!(redirect_uri_matches(
        "http://[::1]:1/callback?a=b",
        "http://[::1]:2/callback?a=b"
    ));
    for redirect in [
        "http://localhost:54321/callback",
        "http://[::1]:54321/callback",
        "https://127.0.0.1:54321/callback",
        "http://127.0.0.1:54321/other",
        "http://127.0.0.1:54321/callback?extra=1",
        "http://127.0.0.1:54321/callback?x=1",
        "http://127.0.0.1:54321/callback/",
        "http://127.0.0.1:54321/callback#f",
        "http://127.0.0.1.evil.com:54321/callback",
        "http://127.0.0.1@evil:54321/callback",
    ] {
        assert!(
            !redirect_uri_matches(LOOPBACK_REDIRECT_URI, redirect),
            "{redirect}"
        );
        v4.returning_to(redirect).page(&[], NOW).no_redirect();
    }
    for (id, redirect, at) in [(&id4, offered4, NOW), (&id6, offered6, NOW + 2)] {
        let app = svc.app(id).returning_to(redirect);
        let code = app.approved_code("st-loopback", at);
        if id == &id4 {
            for redirect in [
                LOOPBACK_REDIRECT_URI,
                "http://127.0.0.1:60002/callback",
                "http://127.0.0.1/callback",
            ] {
                app.returning_to(redirect)
                    .token(&code, RFC7636_VERIFIER, at + 1)
                    .refused(400, "invalid_grant");
            }
        }
        app.token(&code, RFC7636_VERIFIER, at + 1).tokens();
    }
    let narrowed = bx.service(&["[::1]"]);
    narrowed
        .app(&id4)
        .returning_to(LOOPBACK_REDIRECT_URI)
        .page(&[], NOW + 4)
        .expect_status(400);
}

#[test]
fn stored_clients_file_holds_redirect_uris_to_the_shared_shape() {
    let (bx, _svc, _id) = fixture();
    let path = oauth_clients_in(&bx.keys_dir);
    let mut stored = OAuthClients::load(&path).unwrap();
    for ok in [
        REDIRECT_URI,
        LOOPBACK_REDIRECT_URI,
        "http://localhost/callback",
        "http://[::1]:1/callback",
    ] {
        stored.clients[0].redirect_uris[0] = ok.into();
        stored.save_atomic(&path).unwrap();
        assert_eq!(
            OAuthClients::load(&path).unwrap().clients[0].redirect_uris,
            [ok]
        );
    }
    for bad in [
        "http://evil.example.test/cb",
        "http://127.0.0.1.evil.com/cb",
        "http://localhost@evil/cb",
        "https://chatgpt.com/cb#frag",
        "javascript:alert(1)",
    ] {
        stored.clients[0].redirect_uris[0] = bad.into();
        assert!(stored.validate().is_err(), "{bad}");
    }
}

fn consent_style(html: &str) -> (&str, &str) {
    let (_, style) = html.split_once(r#"<style nonce=""#).expect("nonced style");
    let (nonce, after) = style.split_once(r#"">"#).unwrap();
    let (css, _) = after.split_once("</style>").expect("closing </style>");
    for token in [
        "5.5%",
        "13%",
        r#""Source Serif 4",Georgia,serif"#,
        "font-size:16.5px",
        "font-weight:560",
        "font-size:14px",
        "font-size:12.5px",
        "border-radius:12px",
        "border-radius:8px",
        "height:32px",
        "@media (pointer:coarse)",
        "height:44px",
        "gap:6px",
        "margin-top:16px",
        "padding:16px",
        "0 1px 2px rgba(30,36,51,0.05)",
        "0 3px 8px -2px rgba(30,36,51,0.06)",
        "0 12px 28px -12px rgba(30,36,51,0.10)",
        "0 1px 2px rgba(0,0,0,0.22)",
        "0 3px 8px -2px rgba(0,0,0,0.26)",
        "0 12px 28px -12px rgba(0,0,0,0.40)",
        "#fffef9",
        "#FEFEFE",
        "#1e2433",
        "#383e49",
        "#4E5862",
        "#1B1815",
        "#272421",
        "#E8E1D5",
        "#D6CEC1",
        "#BAB3A4",
        "#131110",
        "@media (prefers-color-scheme: dark)",
    ] {
        assert!(css.contains(token), "{token}");
    }
    for outside in [
        "solid",
        "<link",
        "@import",
        "url(http",
        r#"src="http"#,
        r#"href="http"#,
    ] {
        assert!(!html.contains(outside), "{outside}");
    }
    (nonce, css)
}

fn assert_lengths(html: &str) {
    assert_eq!(html.matches(r#"name="length""#).count(), 4);
    for length in ["7d", "30d", "90d", "until_revoked"] {
        let checked = if length == "30d" { " checked" } else { "" };
        assert!(html.contains(&format!(
            r#"type="radio" name="length" value="{length}"{checked}>"#
        )));
    }
}

fn standalone_style(html: &str) -> (&str, &str) {
    let (nonce, css) = consent_style(html);
    assert!(!nonce.is_empty());
    assert_eq!(html.matches(&format!(r#"nonce="{nonce}""#)).count(), 1);
    let lower = html.to_ascii_lowercase();
    for outside in [
        "<script",
        "<link",
        "<img",
        "src=",
        "href=",
        r#"name="ticket""#,
        r#"name="project_"#,
    ] {
        assert!(!lower.contains(outside), "{outside}");
    }
    for outside in ["@import", "url(", "http://", "https://"] {
        assert!(!css.contains(outside), "{outside}");
    }
    (nonce, css)
}

#[test]
fn oauth_consent_page_renders_tea_paper_safelight_and_session_lengths() {
    let (_bx, svc, id) = fixture();
    let app = svc.app(&id);
    let state = r#"<script>alert("xss")</script>&'test'"#;
    let get = || app.page(&[("state", state)], NOW).consent();
    let response = get();
    let html = &response.body;
    let (nonce, _) = standalone_style(html);
    assert_ne!(nonce, consent_style(&get().body).0);
    let csp = response.header("Content-Security-Policy").unwrap();
    assert_eq!(
        csp,
        format!(
            "default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'; style-src 'nonce-{nonce}'"
        )
    );
    for expected in [
        "&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt;&amp;&#x27;test&#x27;",
        &id,
        REDIRECT_URI,
        PUBLIC_RESOURCE,
        DEFAULT_SCOPE,
        "alice",
        "World: w1",
        "notes.list, notes.create",
        "16000 bytes",
        "model",
        r#"name="consent_code""#,
        r#"name="decision" value="approve""#,
        ">Approve</button>",
        r#"name="decision" value="deny""#,
        ">Deny</button>",
        r#"name="subject" value="alice" checked"#,
        "One-time Owner consent code</label>",
        "Mint with oneiron mcp-oauth consent-code",
    ] {
        assert!(html.contains(expected), "{expected}");
    }
    assert!(!html.contains("{&quot;"));
    assert_lengths(html);
    let mut fields = app.fields(RFC7636_CHALLENGE);
    fields.extend([("state", state), ("length", "30d"), ("decision", "approve")]);
    let missing = svc
        .post("/oauth/authorize", &fields, NOW)
        .expect_status(400);
    assert!(missing.body.contains("missing seat subject"));
    assert_eq!(
        missing.header("Content-Security-Policy"),
        Some("default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'")
    );

    let (consent, _) = svc.mint_consent_code("alice", 300, NOW).unwrap();
    for (decision, length) in [
        ("approve", "1y"),
        ("approve", "14d"),
        ("approve", "forever"),
        ("approve", ""),
        ("deny", "1y"),
    ] {
        let mut fields = app.fields(RFC7636_CHALLENGE);
        fields.extend([
            ("subject", "alice"),
            ("consent_code", consent.as_str()),
            ("session_length", length),
            ("decision", decision),
        ]);
        let bad = svc.post("/oauth/authorize", &fields, NOW + 1);
        assert_eq!(bad.header("Location"), None);
        bad.refused(400, "invalid_request");
    }
    app.approve(
        &consent,
        RFC7636_CHALLENGE,
        &[("session_length", "7d")],
        NOW + 2,
    )
    .expect_status(302);
}

#[test]
fn standalone_consent_page_css_prevents_long_place_json_overflow() {
    let (bx, svc, id) = fixture();
    let place = json!({
        "person": "Any",
        "project": { "One": "0123456789abcdef".repeat(4) },
        "domain": "Any",
        "device": "Any",
    })
    .to_string();
    let tools: Vec<String> = (0..12)
        .map(|n| format!("notes.{}{n}", "long_verb_".repeat(8)))
        .collect();
    bx.edit_alice(|seat| {
        seat.place = place.clone();
        seat.tools = Some(tools.clone());
        seat.reply_budget = None;
        seat.reply_view = None;
    });
    let resource = format!("{PUBLIC_RESOURCE}/{}", "long-segment".repeat(20));
    bx.edit_books(|books| books.set_public_endpoint(Some(resource.clone())).unwrap());
    let app = svc.app(&id);
    let mut fields = app.fields(RFC7636_CHALLENGE);
    fields.retain(|(key, _)| *key != "resource");
    fields.push(("resource", &resource));
    let resp = svc.page(&fields, NOW).consent();
    let html = &resp.body;
    assert!(html.contains(r#"<main class="card">"#));
    assert!(html.contains("Project: 01234567…cdef"));
    assert!(!html.contains("{&quot;"));
    assert!(!html.contains(&place));
    assert!(!html.contains(&"0123456789abcdef".repeat(4)));
    assert!(html.contains("Tools (12)"));
    assert!(html.contains(&format!("<code>{}</code>", tools.join(", "))));
    assert!(html.contains(&format!("<dd><code>{resource}</code></dd>")));
    let (_, css) = standalone_style(html);
    let declared = |selector: &str| -> String {
        css.split('}')
            .filter_map(|rule| rule.rsplit_once('{'))
            .filter(|(selectors, _)| selectors.split(',').any(|one| one.trim() == selector))
            .map(|(_, declarations)| declarations)
            .collect()
    };
    let shrinks_and_wraps = "min-width:0; max-width:100%; overflow-wrap:anywhere;";
    for (selector, wanted) in [
        (
            ".card",
            "min-width:0; max-width:480px; box-shadow:var(--shadow);",
        ),
        (".option", shrinks_and_wraps),
        (".option>span", shrinks_and_wraps),
        (".technical dd", shrinks_and_wraps),
        ("code", shrinks_and_wraps),
    ] {
        let rules = declared(selector);
        for declaration in wanted.split_inclusive(';').map(str::trim) {
            assert!(
                rules.contains(declaration),
                "`{selector}` needs `{declaration}`, has: {rules}"
            );
        }
    }
}

#[test]
fn standalone_consent_only_selects_an_unambiguous_primary_seat() {
    let (bx, svc, id) = fixture();
    let path = oauth_seats_in(&bx.keys_dir);
    let render = |others: &[&str]| {
        let mut seats = OAuthSeats::load(&path).unwrap();
        seats.seats.retain(|key, _| key == "alice");
        for subject in others {
            let mut seat = seats.get("alice").unwrap().clone();
            seat.subject = (*subject).into();
            seats.add_seat(seat, &bx.keys_dir, true).unwrap();
        }
        seats.save_atomic(&path).unwrap();
        svc.app(&id).page(&[], NOW).consent().body
    };
    for other in ["bob", "bob-work", "alice-admin"] {
        let html = render(&[other, "alice-research"]);
        let residents = html
            .split_once(">Resident</h2>")
            .unwrap()
            .1
            .split_once("</section>")
            .unwrap()
            .0;
        let (main, extras) = residents
            .split_once(r#"<details class="extra-seats">"#)
            .unwrap();
        assert!(
            main.starts_with(r#"<p class="quiet">Choose the resident this app may act as.</p>"#)
        );
        assert_eq!(residents.matches(r#"name="subject""#).count(), 3);
        assert!(!residents.contains("checked"));
        for subject in ["alice", other] {
            assert!(main.contains(&format!(r#"name="subject" value="{subject}" required>"#)));
        }
        assert!(extras.contains(r#"name="subject" value="alice-research" required>"#));
        assert!(extras.contains("Extra seat of alice · optional"));
        assert!(html.contains(r#"value="deny" formnovalidate>Deny</button>"#));
    }
    for suffix in ["-research", "_Review", "-BUILD", "_test", "-work"] {
        let extra = format!("alice{suffix}");
        let html = render(&[&extra]);
        let (main, extras) = html.split_once(r#"<details class="extra-seats">"#).unwrap();
        let extras = extras.split_once("</details>").unwrap().0;
        assert!(main.contains(r#"name="subject" value="alice" checked>"#));
        assert!(extras.starts_with(r#"<summary class="quiet">Extra seats (1)</summary>"#));
        assert!(extras.contains(&format!(r#"name="subject" value="{extra}""#)));
        assert!(!extras.contains("checked"));
    }
    for (place, label) in [
        (
            json!({"world":"αβγδεζηθ0123456789","rank":[null,false,1,"Any"," x "]}),
            "World: αβγδεζηθ…6789 · Rank: false, 1, x",
        ),
        (
            json!({"person":"Any","project":"Any","domain":"Any","device":"Any"}),
            "All places",
        ),
        (
            json!({
                "zone":"z","domain":"notes","project":{"Named":"A long project name"},
                "world":"w","area":"a","device":"phone","person":"alice","empty":"","unknown":null,
            }),
            "World: w · Project: A long project name · Person: alice · Domain: notes · Device: phone · Area: a · Zone: z",
        ),
    ] {
        bx.edit_alice(|seat| seat.place = place.to_string());
        assert!(render(&[]).contains(label));
    }
}

const DAY: u64 = 86_400;

#[test]
fn oauth_sliding_session_length_extends_on_refresh_and_supports_until_revoked() {
    use SessionLength::*;
    assert_eq!(DEFAULT_ACCESS_TTL_SECS, DAY);
    assert_eq!(DEFAULT_REFRESH_TTL_SECS, 30 * DAY);
    for (key, length, expected, days) in [
        (None, "default", Days30, 30),
        (Some("length"), "7d", Days7, 7),
        (Some("length"), "30d", Days30, 30),
        (Some("length"), "90d", Days90, 90),
        (Some("length"), "until_revoked", UntilRevoked, 0),
        (Some("session_length"), "7d", Days7, 7),
        (Some("session_length"), "30d", Days30, 30),
        (Some("session_length"), "90d", Days90, 90),
        (Some("session_length"), "until_revoked", UntilRevoked, 0),
    ] {
        let (bx, svc, id) = fixture();
        let app = svc.app(&id);
        let option = key.map(|key| (key, length));
        let grant = app.grant("slide", option.as_slice(), NOW);
        let issued = NOW + 1;
        let initial = bx.family(&grant.refresh);
        assert_eq!(initial.connection, None);
        let check = |refresh: &str, at| {
            let family = bx.family(refresh);
            let connections = list_connections_in(&bx.keys_dir).unwrap();
            assert_eq!(connections.len(), 1);
            let info = &connections[0];
            let expiry = (days != 0).then_some(at + days * DAY);
            assert_eq!(info.family_id, initial.family_id);
            assert_eq!(info.created_at, issued);
            assert_eq!(info.last_used_at, at);
            assert_eq!(info.session_length, expected);
            assert_eq!(info.expires_at, expiry);
            assert_eq!(family.family_id, info.family_id);
            assert_eq!(family.session_length, expected);
            assert_eq!(family.expires_at, expiry);
        };
        check(&grant.refresh, issued);
        let mut token = grant.refresh;
        let mut access = grant.access;
        let mut at = issued;
        let rotations = match days {
            0 => vec![400 * DAY, 3650 * DAY],
            7 => vec![6 * DAY, 7 * DAY + 120, 12 * DAY],
            30 => vec![10 * DAY - 1, 29 * DAY, 30 * DAY + 120],
            _ => vec![80 * DAY, 89 * DAY, 90 * DAY + 120],
        };
        for elapsed in rotations {
            at = issued + elapsed;
            (access, token) = app.refresh(&token, at).tokens();
            check(&token, at);
        }
        if days == 0 {
            svc.post("/oauth/revoke", &[("token", &token)], at + DAY)
                .expect_status(200);
            bx.access(&access, Access::Revoked);
            app.refresh(&token, at + 2 * DAY)
                .refused(400, "invalid_grant");
        } else if days == 90 && key == Some("session_length") {
            let changed =
                set_connection_length_in(&bx.keys_dir, &initial.family_id, UntilRevoked, at + 10)
                    .unwrap();
            assert_eq!(changed.session_length, UntilRevoked);
            assert_eq!(changed.expires_at, None);
        } else {
            app.refresh(&token, at + days * DAY)
                .refused(400, "invalid_grant");
        }
    }
}

#[test]
fn oauth_refresh_grace_window_allows_within_60s_and_revokes_after_60s_or_replay() {
    assert_eq!(REFRESH_GRACE_WINDOW_SECS, 60);
    let (bx, svc, id) = fixture();
    let app = svc.app(&id);
    let other = svc.register(REDIRECT_URI, NOW + 1);
    let control = app.grant("control", &[("session_length", "30d")], NOW + 2);

    for (i, delay) in [0, 1, 10, 59, 60, 61, 62].into_iter().enumerate() {
        let at = NOW + 20 + (i as u64) * 100;
        let explicit = [("session_length", "30d")];
        let config = if i % 2 == 0 { &[][..] } else { &explicit };
        let first = app.grant("grace", config, at - 10);
        let (a2, r2) = app.refresh(&first.refresh, at).tokens();
        bx.access(&first.access, Access::Revoked);
        bx.access(&a2, Access::Active);
        let family = bx.family(&r2);
        assert_eq!(
            family.grace_refresh,
            Some(RefreshGraceSlot {
                digest: RefreshDigest::for_refresh_token(&first.refresh),
                grace_until: at + 60,
            })
        );

        if delay == 10 {
            app.refresh("completely-unknown-refresh-token-value", at + 5)
                .refused(400, "invalid_grant");
            app.refresh_with(&r2, PUBLIC_RESOURCE, Some("mcp admin"), at + 6)
                .refused(400, "invalid_scope");
            bx.access(&a2, Access::Active);
            bx.access(&control.access, Access::Active);
        }
        let mut retry = at + delay;
        let mut late = app.refresh(&first.refresh, retry);
        let (active, refresh) = if delay <= 60 {
            let (access, token) = late.tokens();
            assert_ne!(a2, access);
            assert_ne!(r2, token);
            bx.access(&a2, Access::Revoked);
            bx.access(&access, Access::Active);
            let updated = bx.family(&token);
            assert_eq!(updated.family_id, family.family_id);
            assert_eq!(updated.last_used_at, retry);
            assert_eq!(updated.expires_at, Some(retry + 30 * DAY));
            assert!(!updated.revoked);
            assert_eq!(updated.grace_refresh, None);
            for retired in [&first.refresh, &r2] {
                assert!(
                    updated
                        .retired_refresh_digests
                        .contains(&RefreshDigest::for_refresh_token(retired))
                );
            }
            retry += 1;
            late = app.refresh(&first.refresh, retry);
            (access, token)
        } else {
            (a2.clone(), r2.clone())
        };
        late.refused(400, "invalid_grant");
        bx.access(&active, Access::Purged);
        assert!(
            list_connections_in(&bx.keys_dir)
                .unwrap()
                .iter()
                .any(|c| c.family_id == family.family_id && c.revoked)
        );
        app.refresh(&refresh, retry).refused(400, "invalid_grant");
        for token in [&refresh, &r2] {
            app.refresh(token, retry + 1).refused(400, "invalid_grant");
        }
        assert!(bx.family(&refresh).revoked);
        bx.access(&control.access, Access::Active);
        bx.no_plaintext(&first.secrets());
        bx.no_plaintext(&[&a2, &r2, &active, &refresh]);
    }

    let at = NOW + 700;
    let old = app.grant("old", &[("session_length", "30d")], at);
    let (_, second) = app.refresh(&old.refresh, at + 10).tokens();
    let (access, third) = app.refresh(&second, at + 15).tokens();
    app.refresh(&old.refresh, at + 20)
        .refused(400, "invalid_grant");
    bx.access(&access, Access::Purged);
    app.refresh(&third, at + 21).refused(400, "invalid_grant");

    let victim = app.grant("cross-client", &[("session_length", "30d")], at + 100);
    let (current, token) = app.refresh(&victim.refresh, at + 110).tokens();
    svc.app(&other)
        .refresh(&victim.refresh, at + 115)
        .refused(400, "invalid_grant");
    bx.access(&current, Access::Purged);
    app.refresh(&token, at + 116).refused(400, "invalid_grant");
    let active = app.grant("cross-client-active", &[], at + 200);
    svc.app(&other)
        .refresh_with(
            &active.refresh,
            "https://other.example.test/mcp",
            None,
            at + 205,
        )
        .refused(400, "invalid_grant");
    bx.access(&active.access, Access::Purged);
    bx.access(&control.access, Access::Active);
    let (survivor, token_b) = app.refresh(&control.refresh, at + 206).tokens();
    for token in ["unknown-token-no-oracle", survivor.as_str()] {
        svc.post("/oauth/revoke", &[("token", token)], at + 207)
            .expect_status(200);
    }
    bx.access(&survivor, Access::Revoked);
    for grant in [&control, &old, &victim, &active] {
        bx.no_plaintext(&grant.secrets());
    }
    bx.no_plaintext(&[
        &survivor, &token_b, &second, &access, &third, &current, &token,
    ]);
}

#[test]
fn oauth_revoke_connection_and_remove_client_purge_books_immediately() {
    let (bx, svc, public) = fixture();
    let conf = svc.confidential(NOW + 1);
    let id = conf["client_id"].as_str().unwrap();
    let secret = conf["client_secret"].as_str().unwrap();
    let app = App {
        secret: Some(secret),
        ..svc.app(id)
    };
    let c1 = app.grant("first", &[("session_length", "30d")], NOW + 10);
    let c2 = app.grant("second", &[("session_length", "90d")], NOW + 20);
    let p = svc
        .app(&public)
        .grant("public", &[("session_length", "7d")], NOW + 30);

    let keys = &bx.keys_dir;
    let conns = list_connections_in(keys).unwrap();
    let clients = list_clients_in(keys).unwrap();
    assert_eq!(conns.len(), 3);
    assert_eq!(clients.len(), 2);
    let secrets: Vec<_> = [&c1, &c2, &p]
        .into_iter()
        .flat_map(Grant::secrets)
        .chain([secret])
        .collect();
    let digests = [
        ClientSecretDigest::for_client(id, secret).to_hex(),
        BearerDigest::for_bearer(PUBLIC_ISSUER, &c1.access).to_hex(),
        RefreshDigest::for_refresh_token(&c1.refresh).to_hex(),
    ];
    for list in [
        serde_json::to_string(&conns).unwrap(),
        serde_json::to_string(&clients).unwrap(),
    ] {
        for forbidden in secrets
            .iter()
            .copied()
            .chain(digests.iter().map(String::as_str))
        {
            assert!(!list.contains(forbidden), "secret or digest in listing");
        }
    }
    for (client, confidential) in [(id, true), (public.as_str(), false)] {
        let info = clients.iter().find(|c| c.client_id == client).unwrap();
        assert_eq!(info.has_client_secret, confidential);
    }
    let public_connection = conns.iter().find(|c| c.client_id == public).unwrap();
    let family = &public_connection.family_id;
    assert!(revoke_connection_in(keys, family).unwrap().revoked);
    bx.access(&p.access, Access::Purged);
    for grant in [&c1, &c2] {
        bx.access(&grant.access, Access::Active);
    }
    assert!(set_connection_length_in(keys, family, SessionLength::Days90, NOW + 40).is_err());
    svc.app(&public)
        .refresh(&p.refresh, NOW + 40)
        .expect_status(400);
    let removed = remove_client_in(keys, id).unwrap();
    assert_eq!(removed.client_id, id);
    assert!(removed.removed_registration);
    assert_eq!(removed.revoked_connections, 2);
    assert_eq!(removed.revoked_family_ids.len(), 2);
    let remaining = list_clients_in(keys).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].client_id, public);
    for grant in [&c1, &c2] {
        bx.access(&grant.access, Access::Purged);
        app.refresh(&grant.refresh, NOW + 50).expect_status(401);
    }
    assert!(list_connections_in(keys).unwrap().iter().all(|c| c.revoked));
    for err in [
        revoke_connection_in(keys, "fam_missing").unwrap_err(),
        remove_client_in(keys, "dcr_missing").unwrap_err(),
    ] {
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
    bx.no_plaintext(&secrets);
}

// Keep the oauth::lifecycle_tests suite filterable while it shares these fixtures.
#[path = "."]
mod oauth {
    use super::*;
    mod lifecycle_tests;
}
