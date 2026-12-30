use super::*;
use crate::http::books::{Books, DEFAULT_SCOPE};
use crate::http::{Request, Response};
use host_door_client::{OwnKey, mcp_books_in};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const PUBLIC_ISSUER: &str = "https://mcp.example.test/oauth";
const PUBLIC_HOST: &str = "mcp.example.test";
const PUBLIC_RESOURCE: &str = "https://mcp.example.test/mcp";
const REDIRECT_URI: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
const RFC7636_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const RFC7636_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TestBox {
    root: PathBuf,
    keys_dir: PathBuf,
    seat_dir: PathBuf,
}

impl TestBox {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "host-mcp-oauth-{tag}-{}-{}",
            std::process::id(),
            TEST_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let keys_dir = root.join("keys");
        let seat_dir = root.join("seat-alice");
        fs::create_dir_all(&keys_dir).unwrap();
        fs::create_dir_all(&seat_dir).unwrap();
        let _ = OwnKey::make(&keys_dir).unwrap();
        let _ = OwnKey::make(&seat_dir).unwrap();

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

    fn register_alice(&self) {
        let seats_path = oauth_seats_in(&self.keys_dir);
        let mut seats = OAuthSeats::load_or_empty(&seats_path).unwrap();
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

    fn make_service(&self) -> OAuthService {
        let cfg = OAuthConfig::new(
            self.keys_dir.clone(),
            PUBLIC_ISSUER,
            &[],
            &[],
            DEFAULT_ACCESS_TTL_SECS,
            DEFAULT_REFRESH_TTL_SECS,
        )
        .unwrap();
        OAuthService::new(cfg)
    }

    fn disk_files_concat(&self) -> String {
        let mut out = String::new();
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
                out.push_str(&fs::read_to_string(&p).unwrap());
                out.push('\n');
            }
        }
        out
    }
}

impl Drop for TestBox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct MockCimdFetcher {
    docs: Mutex<BTreeMap<String, io::Result<String>>>,
    calls: AtomicUsize,
}

impl MockCimdFetcher {
    fn new() -> Self {
        Self {
            docs: Mutex::new(BTreeMap::new()),
            calls: AtomicUsize::new(0),
        }
    }

    fn insert(&self, url: &str, body: io::Result<String>) {
        self.docs.lock().unwrap().insert(url.to_string(), body);
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl CimdFetcher for MockCimdFetcher {
    fn fetch(&self, url: &str) -> io::Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let docs = self.docs.lock().unwrap();
        match docs.get(url) {
            Some(Ok(body)) => Ok(body.clone()),
            Some(Err(e)) => Err(io::Error::new(e.kind(), e.to_string())),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "mock 404")),
        }
    }
}

fn header_of<'a>(resp: &'a Response, name: &str) -> Option<&'a str> {
    resp.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn resp_json(resp: &Response) -> Value {
    serde_json::from_str(&resp.body)
        .unwrap_or_else(|e| panic!("non-JSON HTTP {} body ({e}): {}", resp.status, resp.body))
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn register_public_client(svc: &OAuthService, now: u64) -> String {
    let body = json!({
        "redirect_uris": [REDIRECT_URI],
        "token_endpoint_auth_method": "none",
    })
    .to_string();
    let resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/register",
            headers: &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
            body: &body,
        },
        now,
    );
    assert_eq!(resp.status, 201, "{}", resp.body);
    resp_json(&resp)["client_id"]
        .as_str()
        .expect("client_id")
        .to_string()
}

fn parse_redirect_query(location: &str) -> BTreeMap<String, String> {
    let (_, query) = location
        .split_once('?')
        .unwrap_or_else(|| panic!("redirect Location missing query: {location}"));
    parse_form_unique(query).expect("valid redirect query")
}

fn approve_and_exchange(
    svc: &OAuthService,
    client_id: &str,
    verifier: &str,
    state_val: &str,
    now: u64,
) -> (String, String, String, String) {
    let challenge = pkce_s256_challenge(verifier);
    let (consent_code, _) = svc.mint_consent_code("alice", 300, now).unwrap();
    let form = form_encode(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
        ("state", state_val),
        ("subject", "alice"),
        ("consent_code", &consent_code),
        ("decision", "approve"),
    ]);
    let auth_resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form,
        },
        now,
    );
    assert_eq!(auth_resp.status, 302, "{}", auth_resp.body);
    let loc = header_of(&auth_resp, "Location").expect("Location header");
    let q = parse_redirect_query(loc);
    assert_eq!(q.get("iss").map(String::as_str), Some(PUBLIC_ISSUER));
    assert_eq!(q.get("state").map(String::as_str), Some(state_val));
    let auth_code = q.get("code").expect("code in redirect").clone();

    let tok_form = form_encode(&[
        ("grant_type", "authorization_code"),
        ("code", &auth_code),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("resource", PUBLIC_RESOURCE),
        ("code_verifier", verifier),
    ]);
    let tok_resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &tok_form,
        },
        now + 1,
    );
    assert_eq!(tok_resp.status, 200, "{}", tok_resp.body);
    let tok_json = resp_json(&tok_resp);
    (
        consent_code.to_string(),
        auth_code,
        tok_json["access_token"].as_str().unwrap().to_string(),
        tok_json["refresh_token"].as_str().unwrap().to_string(),
    )
}

#[test]
fn pkce_s256_rfc7636_appendix_b_and_rejections() {
    // Exact RFC 7636 Appendix B test vector.
    assert_eq!(pkce_s256_challenge(RFC7636_VERIFIER), RFC7636_CHALLENGE);
    assert!(verify_pkce_s256(RFC7636_VERIFIER, RFC7636_CHALLENGE));
    assert!(validate_code_verifier(&"a".repeat(43)));
    assert!(validate_code_verifier(&format!(
        "{}ab",
        "Z9._~-".repeat(21)
    ))); // 128 chars

    // Wrong verifier, length < 43, length > 128, and non-unreserved chars are refused.
    assert!(!verify_pkce_s256(
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl",
        RFC7636_CHALLENGE
    ));
    assert!(!validate_code_verifier(&"a".repeat(42)));
    assert!(!validate_code_verifier(&"a".repeat(129)));
    assert!(!verify_pkce_s256(
        &"a".repeat(42),
        &pkce_s256_challenge(&"a".repeat(42))
    ));
    assert!(!verify_pkce_s256(
        &"a".repeat(129),
        &pkce_s256_challenge(&"a".repeat(129))
    ));
    for bad_char in [' ', '+', '/', '=', '@', '!', '\n'] {
        let bad = format!("{}{bad_char}", "a".repeat(42));
        assert!(!validate_code_verifier(&bad), "must reject {bad_char:?}");
        assert!(!verify_pkce_s256(&bad, &pkce_s256_challenge(&bad)));
    }
    assert!(!validate_code_challenge("too-short"));
    assert!(!validate_code_challenge(&format!("{RFC7636_CHALLENGE}=")));

    // End-to-end check on /authorize and /token: `plain` rejected, RFC 7636 vector succeeds, wrong verifier rejected.
    let bx = TestBox::new("pkce");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_000_000;
    let client_id = register_public_client(&svc, now);

    // `code_challenge_method=plain` rejected at /authorize.
    let plain_query = form_encode(&[
        ("response_type", "code"),
        ("client_id", &client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", RFC7636_VERIFIER),
        ("code_challenge_method", "plain"),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
    ]);
    let plain_resp = svc.handle(
        Request {
            method: "GET",
            target: &format!("/oauth/authorize?{plain_query}"),
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    );
    assert_eq!(plain_resp.status, 400);
    assert!(header_of(&plain_resp, "Location").is_none());

    // Mint an auth code with the RFC 7636 Appendix B challenge.
    let (consent_code, _) = svc.mint_consent_code("alice", 300, now).unwrap();
    let approve_body = form_encode(&[
        ("response_type", "code"),
        ("client_id", &client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", RFC7636_CHALLENGE),
        ("code_challenge_method", "S256"),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
        ("subject", "alice"),
        ("consent_code", &consent_code),
        ("decision", "approve"),
    ]);
    let approved = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &approve_body,
        },
        now,
    );
    assert_eq!(approved.status, 302);
    let auth_code = parse_redirect_query(header_of(&approved, "Location").unwrap())
        .remove("code")
        .unwrap();

    // Wrong verifier rejected at /token.
    let wrong_tok = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "authorization_code"),
                ("code", &auth_code),
                ("client_id", &client_id),
                ("redirect_uri", REDIRECT_URI),
                ("resource", PUBLIC_RESOURCE),
                ("code_verifier", &"x".repeat(43)),
            ]),
        },
        now + 1,
    );
    assert_eq!(wrong_tok.status, 400);
    assert_eq!(resp_json(&wrong_tok)["error"], json!("invalid_grant"));

    // Exact RFC 7636 Appendix B verifier succeeds.
    let ok_tok = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "authorization_code"),
                ("code", &auth_code),
                ("client_id", &client_id),
                ("redirect_uri", REDIRECT_URI),
                ("resource", PUBLIC_RESOURCE),
                ("code_verifier", RFC7636_VERIFIER),
            ]),
        },
        now + 2,
    );
    assert_eq!(ok_tok.status, 200, "{}", ok_tok.body);
    assert_eq!(resp_json(&ok_tok)["token_type"], json!("Bearer"));
}

#[test]
fn rfc8414_metadata_path_scoped_and_root_alias_and_host_pinning() {
    let bx = TestBox::new("rfc8414");
    let svc = bx.make_service();
    let now = 1_800_000_000;

    // Public issuer validation rejects non-https, trailing slash, /.well-known overlap, etc.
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

    // Both path-scoped RFC 8414 §3.1 and root alias return exact issuer metadata.
    let scoped = svc.handle(
        Request {
            method: "GET",
            target: "/.well-known/oauth-authorization-server/oauth",
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    );
    assert_eq!(scoped.status, 200, "{}", scoped.body);
    assert_eq!(header_of(&scoped, "Cache-Control"), Some("no-store"));
    assert_eq!(header_of(&scoped, "Pragma"), Some("no-cache"));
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
    assert_eq!(resp_json(&scoped), expected);

    let root_alias = svc.handle(
        Request {
            method: "GET",
            target: "/.well-known/oauth-authorization-server",
            headers: &[("Host", "MCP.EXAMPLE.TEST")],
            body: "",
        },
        now,
    );
    assert_eq!(root_alias.status, 200);
    assert_eq!(resp_json(&root_alias), expected);

    // X-Forwarded-Host alongside valid Host is completely ignored (never poisons metadata).
    let with_xfh = svc.handle(
        Request {
            method: "GET",
            target: "/.well-known/oauth-authorization-server/oauth",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("X-Forwarded-Host", "evil.attacker.test"),
                ("X-Forwarded-Proto", "http"),
                ("Forwarded", "host=evil.attacker.test;proto=http"),
            ],
            body: "",
        },
        now,
    );
    assert_eq!(with_xfh.status, 200);
    assert_eq!(resp_json(&with_xfh), expected);

    // Spoofed Host / X-Forwarded-Host with loopback Host / explicit :443 / missing / duplicate Host -> 400.
    let bad_header_sets: Vec<Vec<(&str, &str)>> = vec![
        vec![("Host", "evil.example.test")],
        vec![("Host", "mcp.example.test:443")],
        vec![
            ("Host", "127.0.0.1:8080"),
            ("X-Forwarded-Host", PUBLIC_HOST),
            ("X-Forwarded-Proto", "https"),
            ("Forwarded", "host=mcp.example.test;proto=https"),
        ],
        vec![],
        vec![("Host", PUBLIC_HOST), ("Host", PUBLIC_HOST)],
    ];
    for headers in bad_header_sets {
        let resp = svc.handle(
            Request {
                method: "GET",
                target: "/.well-known/oauth-authorization-server/oauth",
                headers: &headers,
                body: "",
            },
            now,
        );
        assert_eq!(resp.status, 400, "bad headers {headers:?} must return 400");
    }

    // Non-GET on both metadata paths returns 405 with Allow: GET.
    for target in [
        "/.well-known/oauth-authorization-server/oauth",
        "/.well-known/oauth-authorization-server",
    ] {
        for method in ["POST", "PUT", "DELETE", "HEAD"] {
            let resp = svc.handle(
                Request {
                    method,
                    target,
                    headers: &[("Host", PUBLIC_HOST)],
                    body: "",
                },
                now,
            );
            assert_eq!(resp.status, 405, "{method} {target}");
            assert_eq!(header_of(&resp, "Allow"), Some("GET"));
        }
    }
}

#[test]
fn dcr_and_cimd_allowlist_and_owner_folder_symlink_refusal() {
    let bx = TestBox::new("dcr-cimd-owner");
    let now = 1_800_000_000;

    // 1. Owner key folder AND symlink alias to Owner key folder refused at seat registration.
    let owner_symlink = bx.root.join("owner-symlink");
    symlink(&bx.keys_dir, &owner_symlink).unwrap();
    let mut seats = OAuthSeats::new();
    assert!(
        seats
            .add_seat(
                OAuthSeat {
                    subject: "owner-direct".into(),
                    key_folder: bx.keys_dir.clone(),
                    place: r#"{"world":"w1"}"#.into(),
                    tools: None,
                    reply_budget: None,
                    reply_view: None,
                },
                &bx.keys_dir,
                true,
            )
            .is_err(),
        "Owner keys directory must be refused at seat registration"
    );
    assert!(
        seats
            .add_seat(
                OAuthSeat {
                    subject: "owner-link".into(),
                    key_folder: owner_symlink.clone(),
                    place: r#"{"world":"w1"}"#.into(),
                    tools: None,
                    reply_budget: None,
                    reply_view: None,
                },
                &bx.keys_dir,
                true,
            )
            .is_err(),
        "Symlink alias to Owner keys directory must be refused at seat registration"
    );

    // 2. DCR allowlist, client_secret_post digest storage, and client cap + unused eviction.
    let mock_cimd = Arc::new(MockCimdFetcher::new());
    let cfg = OAuthConfig::new(
        bx.keys_dir.clone(),
        PUBLIC_ISSUER,
        &["connector.example.test".to_string()],
        &["cimd.example.test".to_string()],
        DEFAULT_ACCESS_TTL_SECS,
        DEFAULT_REFRESH_TTL_SECS,
    )
    .unwrap()
    .with_dcr_limits(2, 600)
    .unwrap();
    let svc = OAuthService::with_cimd_fetcher(cfg, Arc::clone(&mock_cimd) as Arc<dyn CimdFetcher>);

    for bad_uri in [
        "http://chatgpt.com/cb",
        "https://evil.example.test/cb",
        "https://user@chatgpt.com/cb",
        "https://chatgpt.com/cb#frag",
        "https://*.chatgpt.com/cb",
        "https://sub.chatgpt.com/cb",
    ] {
        let resp = svc.handle(
            Request {
                method: "POST",
                target: "/oauth/register",
                headers: &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
                body: &json!({ "redirect_uris": [bad_uri] }).to_string(),
            },
            now,
        );
        assert_eq!(resp.status, 400, "DCR must refuse redirect_uri {bad_uri}");
    }

    // Register client 1 (client_secret_post) and client 2 (none) to hit cap=2.
    let reg1 = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/register",
            headers: &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
            body: &json!({
                "redirect_uris": [REDIRECT_URI],
                "token_endpoint_auth_method": "client_secret_post",
            })
            .to_string(),
        },
        now,
    );
    assert_eq!(reg1.status, 201, "{}", reg1.body);
    let reg1_json = resp_json(&reg1);
    let client1_id = reg1_json["client_id"].as_str().unwrap().to_string();
    let secret1 = reg1_json["client_secret"].as_str().unwrap().to_string();
    let clients_disk = fs::read_to_string(oauth_clients_in(&bx.keys_dir)).unwrap();
    assert!(
        !clients_disk.contains(&secret1),
        "plaintext client_secret must never appear in mcp-oauth-clients.json"
    );

    // Verify client_secret_post is enforced on /token (missing or wrong secret -> 401 invalid_client).
    for extra in [vec![], vec![("client_secret", "wrong-secret")]] {
        let mut pairs = vec![
            ("grant_type", "authorization_code"),
            ("code", "dummy-code"),
            ("client_id", client1_id.as_str()),
            ("redirect_uri", REDIRECT_URI),
            ("resource", PUBLIC_RESOURCE),
            ("code_verifier", RFC7636_VERIFIER),
        ];
        pairs.extend(extra);
        let bad_auth = svc.handle(
            Request {
                method: "POST",
                target: "/oauth/token",
                headers: &[
                    ("Host", PUBLIC_HOST),
                    ("Content-Type", "application/x-www-form-urlencoded"),
                ],
                body: &form_encode(&pairs),
            },
            now,
        );
        assert_eq!(bad_auth.status, 401, "{}", bad_auth.body);
        assert_eq!(resp_json(&bad_auth)["error"], json!("invalid_client"));
    }

    let reg2 = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/register",
            headers: &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
            body: &json!({
                "redirect_uris": ["https://connector.example.test/cb"],
                "token_endpoint_auth_method": "none",
            })
            .to_string(),
        },
        now,
    );
    assert_eq!(reg2.status, 201);

    // 3rd client at same time rejected (429 cap reached).
    let reg3 = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/register",
            headers: &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
            body: &json!({ "redirect_uris": ["https://platform.openai.com/cb"] }).to_string(),
        },
        now + 10,
    );
    assert_eq!(reg3.status, 429);

    // After unused TTL (600s), expired unused clients are evicted and registration succeeds.
    let reg3_after = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/register",
            headers: &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
            body: &json!({ "redirect_uris": ["https://platform.openai.com/cb"] }).to_string(),
        },
        now + 601,
    );
    assert_eq!(reg3_after.status, 201);

    // 3. CIMD: unallowlisted host fails closed BEFORE fetching (zero SSRF).
    bx.register_alice();
    let ssrf_q = form_encode(&[
        ("response_type", "code"),
        ("client_id", "https://ssrf.internal.test/client.json"),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", RFC7636_CHALLENGE),
        ("code_challenge_method", "S256"),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
    ]);
    let ssrf_resp = svc.handle(
        Request {
            method: "GET",
            target: &format!("/oauth/authorize?{ssrf_q}"),
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    );
    assert_eq!(ssrf_resp.status, 400);
    assert_eq!(
        mock_cimd.call_count(),
        0,
        "unallowlisted CIMD host must never trigger fetch"
    );

    // CIMD with mismatched doc["client_id"] or >32 KiB body rejected.
    let bad_cimd_id = "https://cimd.example.test/bad-mismatch.json";
    mock_cimd.insert(
        bad_cimd_id,
        Ok(json!({
            "client_id": "https://cimd.example.test/other.json",
            "redirect_uris": [REDIRECT_URI],
        })
        .to_string()),
    );
    let bad_cimd_resp = svc.handle(
        Request {
            method: "GET",
            target: &format!(
                "/oauth/authorize?{}",
                form_encode(&[
                    ("response_type", "code"),
                    ("client_id", bad_cimd_id),
                    ("redirect_uri", REDIRECT_URI),
                    ("code_challenge", RFC7636_CHALLENGE),
                    ("code_challenge_method", "S256"),
                    ("resource", PUBLIC_RESOURCE),
                    ("scope", DEFAULT_SCOPE),
                ])
            ),
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    );
    assert_eq!(bad_cimd_resp.status, 400);

    let big_cimd_id = "https://cimd.example.test/too-big.json";
    mock_cimd.insert(big_cimd_id, Ok(" ".repeat(MAX_CIMD_BODY_BYTES + 1)));
    let big_cimd_resp = svc.handle(
        Request {
            method: "GET",
            target: &format!(
                "/oauth/authorize?{}",
                form_encode(&[
                    ("response_type", "code"),
                    ("client_id", big_cimd_id),
                    ("redirect_uri", REDIRECT_URI),
                    ("code_challenge", RFC7636_CHALLENGE),
                    ("code_challenge_method", "S256"),
                    ("resource", PUBLIC_RESOURCE),
                    ("scope", DEFAULT_SCOPE),
                ])
            ),
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    );
    assert_eq!(big_cimd_resp.status, 400);

    // Valid allowlisted CIMD client completes authorize + token flow.
    let good_cimd_id = "https://cimd.example.test/oauth/client.json";
    mock_cimd.insert(
        good_cimd_id,
        Ok(json!({
            "client_id": good_cimd_id,
            "redirect_uris": ["https://connector.example.test/cb"],
            "token_endpoint_auth_method": "none",
        })
        .to_string()),
    );
    let (consent_cimd, _) = svc.mint_consent_code("alice", 300, now).unwrap();
    let cimd_auth = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("response_type", "code"),
                ("client_id", good_cimd_id),
                ("redirect_uri", "https://connector.example.test/cb"),
                ("code_challenge", RFC7636_CHALLENGE),
                ("code_challenge_method", "S256"),
                ("resource", PUBLIC_RESOURCE),
                ("scope", DEFAULT_SCOPE),
                ("state", "cimd-st"),
                ("subject", "alice"),
                ("consent_code", &consent_cimd),
                ("decision", "approve"),
            ]),
        },
        now,
    );
    assert_eq!(cimd_auth.status, 302, "{}", cimd_auth.body);
    let cimd_code = parse_redirect_query(header_of(&cimd_auth, "Location").unwrap())
        .remove("code")
        .unwrap();

    // 4. Post-registration symlink swap attack: replace seat_dir with symlink -> keys_dir BEFORE token issuance!
    fs::remove_dir_all(&bx.seat_dir).unwrap();
    symlink(&bx.keys_dir, &bx.seat_dir).unwrap();

    // Token issuance for the already-minted auth code MUST refuse the swapped Owner folder symlink!
    let swapped_tok = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "authorization_code"),
                ("code", &cimd_code),
                ("client_id", good_cimd_id),
                ("redirect_uri", "https://connector.example.test/cb"),
                ("resource", PUBLIC_RESOURCE),
                ("code_verifier", RFC7636_VERIFIER),
            ]),
        },
        now + 1,
    );
    assert_eq!(
        swapped_tok.status, 403,
        "post-registration symlink swap to Owner keys dir must be refused at /token"
    );

    // And new /authorize approval against the swapped seat folder MUST also be refused!
    let swapped_auth = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("response_type", "code"),
                ("client_id", good_cimd_id),
                ("redirect_uri", "https://connector.example.test/cb"),
                ("code_challenge", RFC7636_CHALLENGE),
                ("code_challenge_method", "S256"),
                ("resource", PUBLIC_RESOURCE),
                ("scope", DEFAULT_SCOPE),
                ("subject", "alice"),
                ("consent_code", "unused"),
                ("decision", "approve"),
            ]),
        },
        now + 2,
    );
    assert_eq!(
        swapped_auth.status, 403,
        "post-registration symlink swap to Owner keys dir must be refused at /authorize"
    );
}

#[test]
fn authorize_iss9207_resource8707_consent_and_single_use_code() {
    let bx = TestBox::new("authorize");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_000_000;
    let client_id = register_public_client(&svc, now);

    // Invalid client_id or unregistered redirect_uri returns 400 WITHOUT redirecting.
    for (cid, ruri) in [
        ("dcr_does_not_exist", REDIRECT_URI),
        (client_id.as_str(), "https://chatgpt.com/different_path"),
    ] {
        let resp = svc.handle(
            Request {
                method: "GET",
                target: &format!(
                    "/oauth/authorize?{}",
                    form_encode(&[
                        ("response_type", "code"),
                        ("client_id", cid),
                        ("redirect_uri", ruri),
                        ("code_challenge", RFC7636_CHALLENGE),
                        ("code_challenge_method", "S256"),
                        ("resource", PUBLIC_RESOURCE),
                        ("scope", DEFAULT_SCOPE),
                    ])
                ),
                headers: &[("Host", PUBLIC_HOST)],
                body: "",
            },
            now,
        );
        assert_eq!(resp.status, 400, "cid={cid} ruri={ruri}");
        assert!(
            header_of(&resp, "Location").is_none(),
            "must NEVER redirect on invalid client_id or redirect_uri"
        );
    }

    // Missing, mismatched, and duplicate RFC 8707 `resource` refused (400).
    let missing_res = form_encode(&[
        ("response_type", "code"),
        ("client_id", &client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", RFC7636_CHALLENGE),
        ("code_challenge_method", "S256"),
        ("scope", DEFAULT_SCOPE),
    ]);
    let wrong_res = form_encode(&[
        ("response_type", "code"),
        ("client_id", &client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", RFC7636_CHALLENGE),
        ("code_challenge_method", "S256"),
        ("resource", "https://other.example.test/mcp"),
        ("scope", DEFAULT_SCOPE),
    ]);
    let dup_res = format!(
        "{}&resource={}",
        form_encode(&[
            ("response_type", "code"),
            ("client_id", &client_id),
            ("redirect_uri", REDIRECT_URI),
            ("code_challenge", RFC7636_CHALLENGE),
            ("code_challenge_method", "S256"),
            ("resource", PUBLIC_RESOURCE),
            ("scope", DEFAULT_SCOPE),
        ]),
        percent_encode(PUBLIC_RESOURCE)
    );
    for q in [missing_res, wrong_res, dup_res] {
        let resp = svc.handle(
            Request {
                method: "GET",
                target: &format!("/oauth/authorize?{q}"),
                headers: &[("Host", PUBLIC_HOST)],
                body: "",
            },
            now,
        );
        assert_eq!(resp.status, 400);
        assert!(header_of(&resp, "Location").is_none());
    }

    // GET /authorize renders consent page with seat choice and no-store headers.
    let get_ok = svc.handle(
        Request {
            method: "GET",
            target: &format!(
                "/oauth/authorize?{}",
                form_encode(&[
                    ("response_type", "code"),
                    ("client_id", &client_id),
                    ("redirect_uri", REDIRECT_URI),
                    ("code_challenge", RFC7636_CHALLENGE),
                    ("code_challenge_method", "S256"),
                    ("resource", PUBLIC_RESOURCE),
                    ("scope", DEFAULT_SCOPE),
                    ("state", "st-get"),
                ])
            ),
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    );
    assert_eq!(get_ok.status, 200);
    assert_eq!(header_of(&get_ok, "Cache-Control"), Some("no-store"));
    assert_eq!(header_of(&get_ok, "X-Frame-Options"), Some("DENY"));
    assert!(get_ok.body.contains("alice"));
    assert!(get_ok.body.contains(PUBLIC_RESOURCE));

    // Denial redirect emits error=access_denied, iss (RFC 9207), and state.
    let deny = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("response_type", "code"),
                ("client_id", &client_id),
                ("redirect_uri", REDIRECT_URI),
                ("code_challenge", RFC7636_CHALLENGE),
                ("code_challenge_method", "S256"),
                ("resource", PUBLIC_RESOURCE),
                ("scope", DEFAULT_SCOPE),
                ("state", "st-deny"),
                ("decision", "deny"),
            ]),
        },
        now,
    );
    assert_eq!(deny.status, 302);
    let deny_q = parse_redirect_query(header_of(&deny, "Location").unwrap());
    assert_eq!(
        deny_q.get("error").map(String::as_str),
        Some("access_denied")
    );
    assert_eq!(deny_q.get("iss").map(String::as_str), Some(PUBLIC_ISSUER));
    assert_eq!(deny_q.get("state").map(String::as_str), Some("st-deny"));

    // Expired consent code refused.
    let (exp_consent, _) = svc.mint_consent_code("alice", 10, now).unwrap();
    let exp_resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("response_type", "code"),
                ("client_id", &client_id),
                ("redirect_uri", REDIRECT_URI),
                ("code_challenge", RFC7636_CHALLENGE),
                ("code_challenge_method", "S256"),
                ("resource", PUBLIC_RESOURCE),
                ("scope", DEFAULT_SCOPE),
                ("subject", "alice"),
                ("consent_code", &exp_consent),
                ("decision", "approve"),
            ]),
        },
        now + 10,
    );
    assert_eq!(exp_resp.status, 403);

    // Valid approval succeeds with iss + state + code; reusing consent code is refused.
    let (consent_once, _) = svc.mint_consent_code("alice", 300, now).unwrap();
    let approve_body = form_encode(&[
        ("response_type", "code"),
        ("client_id", &client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", RFC7636_CHALLENGE),
        ("code_challenge_method", "S256"),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
        ("state", "st-ok"),
        ("subject", "alice"),
        ("consent_code", &consent_once),
        ("decision", "approve"),
    ]);
    let ok1 = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &approve_body,
        },
        now,
    );
    assert_eq!(ok1.status, 302);
    let ok1_q = parse_redirect_query(header_of(&ok1, "Location").unwrap());
    assert_eq!(ok1_q.get("iss").map(String::as_str), Some(PUBLIC_ISSUER));
    assert_eq!(ok1_q.get("state").map(String::as_str), Some("st-ok"));
    let code1 = ok1_q.get("code").unwrap().clone();

    let reused_consent = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &approve_body,
        },
        now + 1,
    );
    assert_eq!(reused_consent.status, 403);

    // Expired auth code (60s TTL) refused.
    let exp_tok = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "authorization_code"),
                ("code", &code1),
                ("client_id", &client_id),
                ("redirect_uri", REDIRECT_URI),
                ("resource", PUBLIC_RESOURCE),
                ("code_verifier", RFC7636_VERIFIER),
            ]),
        },
        now + AUTH_CODE_TTL_SECS,
    );
    assert_eq!(exp_tok.status, 400);
    assert_eq!(resp_json(&exp_tok)["error"], json!("invalid_grant"));

    // Fresh grant succeeds once; replaying the used auth code fails 400 invalid_grant AND revokes the minted family!
    let (_, auth_code2, access2, _) =
        approve_and_exchange(&svc, &client_id, RFC7636_VERIFIER, "st-2", now + 100);
    let books_before = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    let tok_before = books_before
        .lookup_token(PUBLIC_ISSUER, &access2, PUBLIC_RESOURCE)
        .unwrap();
    assert!(!tok_before.revoked);

    let replay = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "authorization_code"),
                ("code", &auth_code2),
                ("client_id", &client_id),
                ("redirect_uri", REDIRECT_URI),
                ("resource", PUBLIC_RESOURCE),
                ("code_verifier", RFC7636_VERIFIER),
            ]),
        },
        now + 105,
    );
    assert_eq!(replay.status, 400);
    assert_eq!(resp_json(&replay)["error"], json!("invalid_grant"));
    let books_after = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        books_after
            .lookup_token(PUBLIC_ISSUER, &access2, PUBLIC_RESOURCE)
            .unwrap()
            .revoked,
        "replaying a used authorization code must revoke the family it minted"
    );
}

#[test]
fn refresh_rotation_reuse_family_revocation_and_isolation() {
    let bx = TestBox::new("refresh");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_800_000_000;
    let client_id = register_public_client(&svc, now);

    // Mint two independent token families A and B.
    let (consent_a, code_a, access_a1, refresh_a1) =
        approve_and_exchange(&svc, &client_id, RFC7636_VERIFIER, "st-a", now);
    let (consent_b, code_b, access_b1, refresh_b1) = approve_and_exchange(
        &svc,
        &client_id,
        "second-valid-pkce-verifier-with-more-than-43-chars-0123",
        "st-b",
        now + 2,
    );

    // Rotate Family A: r_a1 -> (a_a2, r_a2). Old a_a1 immediately revoked in Books; a_a2 active.
    let rot_a = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh_a1),
                ("client_id", &client_id),
                ("resource", PUBLIC_RESOURCE),
            ]),
        },
        now + 10,
    );
    assert_eq!(rot_a.status, 200, "{}", rot_a.body);
    let rot_a_json = resp_json(&rot_a);
    let access_a2 = rot_a_json["access_token"].as_str().unwrap().to_string();
    let refresh_a2 = rot_a_json["refresh_token"].as_str().unwrap().to_string();

    let books_rot = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        books_rot
            .lookup_token(PUBLIC_ISSUER, &access_a1, PUBLIC_RESOURCE)
            .unwrap()
            .revoked,
        "rotated old access token must be revoked in Books"
    );
    assert!(
        !books_rot
            .lookup_token(PUBLIC_ISSUER, &access_a2, PUBLIC_RESOURCE)
            .unwrap()
            .revoked,
        "newly rotated access token must be active in Books"
    );

    // Unknown refresh token returns 400 invalid_grant WITHOUT revoking Family A or Family B.
    let unknown_ref = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", "completely-unknown-refresh-token-value"),
                ("client_id", &client_id),
                ("resource", PUBLIC_RESOURCE),
            ]),
        },
        now + 15,
    );
    assert_eq!(unknown_ref.status, 400);
    assert_eq!(resp_json(&unknown_ref)["error"], json!("invalid_grant"));
    let books_after_unknown = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        !books_after_unknown
            .lookup_token(PUBLIC_ISSUER, &access_a2, PUBLIC_RESOURCE)
            .unwrap()
            .revoked
    );
    assert!(
        !books_after_unknown
            .lookup_token(PUBLIC_ISSUER, &access_b1, PUBLIC_RESOURCE)
            .unwrap()
            .revoked
    );

    // Widening scope or changing resource on refresh is refused.
    let bad_scope = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh_a2),
                ("client_id", &client_id),
                ("resource", PUBLIC_RESOURCE),
                ("scope", "mcp admin"),
            ]),
        },
        now + 16,
    );
    assert_eq!(bad_scope.status, 400);
    assert_eq!(resp_json(&bad_scope)["error"], json!("invalid_scope"));

    // REUSE DETECTION: replaying retired refresh_a1 revokes entire Family A in Books + state,
    // while leaving sibling Family B completely active!
    let reuse = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh_a1),
                ("client_id", &client_id),
                ("resource", PUBLIC_RESOURCE),
            ]),
        },
        now + 20,
    );
    assert_eq!(reuse.status, 400);
    assert_eq!(resp_json(&reuse)["error"], json!("invalid_grant"));

    let books_after_reuse = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        books_after_reuse
            .lookup_token(PUBLIC_ISSUER, &access_a2, PUBLIC_RESOURCE)
            .unwrap()
            .revoked,
        "retired refresh reuse must immediately revoke Family A active access token in Books"
    );
    assert!(
        !books_after_reuse
            .lookup_token(PUBLIC_ISSUER, &access_b1, PUBLIC_RESOURCE)
            .unwrap()
            .revoked,
        "sibling Family B access token must stay active"
    );

    // Family A's latest refresh_a2 is also revoked now.
    let dead_a2 = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh_a2),
                ("client_id", &client_id),
                ("resource", PUBLIC_RESOURCE),
            ]),
        },
        now + 21,
    );
    assert_eq!(dead_a2.status, 400);
    assert_eq!(resp_json(&dead_a2)["error"], json!("invalid_grant"));

    // Sibling Family B can still rotate cleanly.
    let rot_b = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh_b1),
                ("client_id", &client_id),
                ("resource", PUBLIC_RESOURCE),
            ]),
        },
        now + 22,
    );
    assert_eq!(rot_b.status, 200, "{}", rot_b.body);
    let rot_b_json = resp_json(&rot_b);
    let access_b2 = rot_b_json["access_token"].as_str().unwrap().to_string();
    let refresh_b2 = rot_b_json["refresh_token"].as_str().unwrap().to_string();

    // RFC 7009 /oauth/revoke revokes immediately and returns 200 even for unknown tokens.
    let rev_unknown = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/revoke",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[("token", "unknown-token-no-oracle")]),
        },
        now + 25,
    );
    assert_eq!(rev_unknown.status, 200);

    let rev_b = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/revoke",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[("token", &access_b2)]),
        },
        now + 26,
    );
    assert_eq!(rev_b.status, 200);
    let books_final = Books::load(&mcp_books_in(&bx.keys_dir)).unwrap();
    assert!(
        books_final
            .lookup_token(PUBLIC_ISSUER, &access_b2, PUBLIC_RESOURCE)
            .unwrap()
            .revoked
    );

    // Zero raw tokens/codes anywhere on disk (and every file is mode 0o600).
    let on_disk = bx.disk_files_concat();
    for secret in [
        consent_a.as_str(),
        consent_b.as_str(),
        code_a.as_str(),
        code_b.as_str(),
        access_a1.as_str(),
        access_a2.as_str(),
        refresh_a1.as_str(),
        refresh_a2.as_str(),
        access_b1.as_str(),
        access_b2.as_str(),
        refresh_b1.as_str(),
        refresh_b2.as_str(),
    ] {
        assert!(
            !on_disk.contains(secret),
            "raw secret must NEVER appear in any host-kept JSON file on disk"
        );
    }
}

#[test]
fn refresh_rejected_after_external_books_revocation_or_entry_removal() {
    let bx = TestBox::new("refresh-ext-rev");
    bx.register_alice();
    let svc = bx.make_service();
    let now = 1_750_000_000u64;
    let client_id = register_public_client(&svc, now);

    let post_refresh = |token: &str, ts: u64| {
        svc.handle(
            Request {
                method: "POST",
                target: "/oauth/token",
                headers: &[
                    ("Host", PUBLIC_HOST),
                    ("Content-Type", "application/x-www-form-urlencoded"),
                ],
                body: &form_encode(&[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", token),
                    ("client_id", &client_id),
                    ("resource", PUBLIC_RESOURCE),
                ]),
            },
            ts,
        )
    };

    // Mint three independent families for alice: A, B, and C.
    let (_, _, access_a, refresh_a) = approve_and_exchange(
        &svc,
        &client_id,
        "verifier-ext-a-with-plenty-of-unreserved-chars-01234567890",
        "state-ext-a",
        now + 1,
    );
    let (_, _, access_b, refresh_b) = approve_and_exchange(
        &svc,
        &client_id,
        "verifier-ext-b-with-plenty-of-unreserved-chars-01234567890",
        "state-ext-b",
        now + 3,
    );
    let (_, _, access_c, refresh_c) = approve_and_exchange(
        &svc,
        &client_id,
        "verifier-ext-c-with-plenty-of-unreserved-chars-01234567890",
        "state-ext-c",
        now + 5,
    );

    // 1. Natural access-token expiry (entry.revoked == false, past access TTL but within refresh TTL)
    //    MUST still rotate cleanly.
    let after_access_expiry = now + DEFAULT_ACCESS_TTL_SECS + 60;
    let rot_c = post_refresh(&refresh_c, after_access_expiry);
    assert_eq!(rot_c.status, 200, "{}", rot_c.body);
    let rot_c_json = resp_json(&rot_c);
    let access_c2 = rot_c_json["access_token"].as_str().unwrap().to_string();
    let refresh_c2 = rot_c_json["refresh_token"].as_str().unwrap().to_string();
    let _ = access_c;

    // 2. External revoke by digest (simulating `oneiron mcp-books revoke --digest ...`)
    //    on Family B blocks Family B's refresh permanently without affecting Family A or C.
    let books_path = mcp_books_in(&bx.keys_dir);
    let digest_b = crate::http::books::BearerDigest::for_bearer(PUBLIC_ISSUER, &access_b);
    Books::with_lock(&books_path, || {
        let mut books = Books::load(&books_path)?;
        assert!(books.revoke_by_digest(&digest_b));
        books.save_atomic(&books_path)?;
        Ok(())
    })
    .unwrap();
    let count_before_b = Books::load(&books_path).unwrap().entries.len();

    let rej_b1 = post_refresh(&refresh_b, after_access_expiry + 1);
    assert_eq!(rej_b1.status, 400, "{}", rej_b1.body);
    assert_eq!(resp_json(&rej_b1)["error"], json!("invalid_grant"));
    assert_eq!(
        Books::load(&books_path).unwrap().entries.len(),
        count_before_b,
        "rejected refresh must not add a new SeatEntry to mcp-books.json"
    );
    let state_after_b = OAuthState::load_or_empty(&oauth_state_in(&bx.keys_dir)).unwrap();
    assert!(
        state_after_b
            .families
            .iter()
            .any(|f| f.active_access_digest.ct_eq(&digest_b) && f.revoked),
        "externally revoked family must be permanently marked revoked in mcp-oauth-state.json"
    );
    let rej_b2 = post_refresh(&refresh_b, after_access_expiry + 2);
    assert_eq!(rej_b2.status, 400, "{}", rej_b2.body);
    assert_eq!(resp_json(&rej_b2)["error"], json!("invalid_grant"));

    // 3. External revoke by subject (simulating `oneiron mcp-books revoke --subject alice`)
    //    blocks Family A's refresh and leaves zero unrevoked entries for alice.
    Books::with_lock(&books_path, || {
        let mut books = Books::load(&books_path)?;
        assert!(!books.revoke_by_subject(None, "alice", None).is_empty());
        books.save_atomic(&books_path)?;
        Ok(())
    })
    .unwrap();
    let count_before_a = Books::load(&books_path).unwrap().entries.len();
    let rej_a = post_refresh(&refresh_a, after_access_expiry + 3);
    assert_eq!(rej_a.status, 400, "{}", rej_a.body);
    assert_eq!(resp_json(&rej_a)["error"], json!("invalid_grant"));
    let books_after_a = Books::load(&books_path).unwrap();
    assert_eq!(books_after_a.entries.len(), count_before_a);
    assert!(
        books_after_a.entries.iter().all(|e| e.revoked),
        "no unrevoked entry may be minted after subject revocation"
    );
    let _ = access_a;

    // 4. Absent active access entry in mcp-books.json also fails closed on refresh.
    let digest_c2 = crate::http::books::BearerDigest::for_bearer(PUBLIC_ISSUER, &access_c2);
    Books::with_lock(&books_path, || {
        let mut books = Books::load(&books_path)?;
        books.entries.retain(|e| !e.digest.ct_eq(&digest_c2));
        books.save_atomic(&books_path)?;
        Ok(())
    })
    .unwrap();
    let count_before_c = Books::load(&books_path).unwrap().entries.len();
    let rej_c = post_refresh(&refresh_c2, after_access_expiry + 4);
    assert_eq!(rej_c.status, 400, "{}", rej_c.body);
    assert_eq!(resp_json(&rej_c)["error"], json!("invalid_grant"));
    assert_eq!(
        Books::load(&books_path).unwrap().entries.len(),
        count_before_c,
        "refresh with absent active access entry must fail closed without minting"
    );
}

#[test]
fn loopback_bind_and_wire_framing_cl_te_refusal() {
    let bx = TestBox::new("wire");
    let svc = Arc::new(bx.make_service());

    // Non-loopback bind is strictly refused before calling TcpListener::bind.
    let non_lo: SocketAddr = "0.0.0.0:0".parse().unwrap();
    assert!(OAuthServer::bind(non_lo, Arc::clone(&svc)).is_err());

    let server = OAuthServer::bind("127.0.0.1:0".parse().unwrap(), svc).unwrap();
    let addr = server.local_addr();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let handle = thread::spawn(move || server.serve(&stop_bg));

    let send_raw = |wire: &[u8]| -> String {
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(wire).unwrap();
        s.flush().unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    };

    // Content-Length + Transfer-Encoding -> 400 Bad Request.
    let cl_te = send_raw(
        b"POST /oauth/token HTTP/1.1\r\nHost: mcp.example.test\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    );
    assert!(cl_te.starts_with("HTTP/1.1 400 "), "{cl_te}");

    // Body > 64 KiB -> 413 Payload Too Large.
    let too_big = send_raw(
        b"POST /oauth/register HTTP/1.1\r\nHost: mcp.example.test\r\nContent-Type: application/json\r\nContent-Length: 65537\r\n\r\n",
    );
    assert!(too_big.starts_with("HTTP/1.1 413 "), "{too_big}");

    // Valid metadata GET over live loopback TCP succeeds 200.
    let ok = send_raw(
        b"GET /.well-known/oauth-authorization-server/oauth HTTP/1.1\r\nHost: mcp.example.test\r\n\r\n",
    );
    assert!(ok.starts_with("HTTP/1.1 200 "), "{ok}");
    assert!(ok.contains(PUBLIC_ISSUER));

    stop.store(true, Ordering::Release);
    handle.join().unwrap();
}

const LOOPBACK_REDIRECT_URI: &str = "http://127.0.0.1:54321/callback";

fn loopback_service(bx: &TestBox, extra_redirect_hosts: &[&str]) -> OAuthService {
    let hosts: Vec<String> = extra_redirect_hosts.iter().map(|h| h.to_string()).collect();
    let cfg = OAuthConfig::new(
        bx.keys_dir.clone(),
        PUBLIC_ISSUER,
        &hosts,
        &[],
        DEFAULT_ACCESS_TTL_SECS,
        DEFAULT_REFRESH_TTL_SECS,
    )
    .unwrap();
    OAuthService::new(cfg)
}

fn register_with_redirects(svc: &OAuthService, uris: &[&str], now: u64) -> Response {
    let body = json!({ "redirect_uris": uris, "token_endpoint_auth_method": "none" }).to_string();
    svc.handle(
        Request {
            method: "POST",
            target: "/oauth/register",
            headers: &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
            body: &body,
        },
        now,
    )
}

fn authorize_get(svc: &OAuthService, client_id: &str, redirect_uri: &str, now: u64) -> Response {
    svc.handle(
        Request {
            method: "GET",
            target: &format!(
                "/oauth/authorize?{}",
                form_encode(&[
                    ("response_type", "code"),
                    ("client_id", client_id),
                    ("redirect_uri", redirect_uri),
                    ("code_challenge", RFC7636_CHALLENGE),
                    ("code_challenge_method", "S256"),
                    ("resource", PUBLIC_RESOURCE),
                    ("scope", DEFAULT_SCOPE),
                ])
            ),
            headers: &[("Host", PUBLIC_HOST)],
            body: "",
        },
        now,
    )
}

/// Approves at `/authorize` with `redirect_uri` and returns the 302 Location.
fn authorize_approve(svc: &OAuthService, client_id: &str, redirect_uri: &str, now: u64) -> String {
    let (consent_code, _) = svc.mint_consent_code("alice", 300, now).unwrap();
    let form = form_encode(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("code_challenge", RFC7636_CHALLENGE),
        ("code_challenge_method", "S256"),
        ("resource", PUBLIC_RESOURCE),
        ("scope", DEFAULT_SCOPE),
        ("state", "st-loopback"),
        ("subject", "alice"),
        ("consent_code", &consent_code),
        ("decision", "approve"),
    ]);
    let resp = svc.handle(
        Request {
            method: "POST",
            target: "/oauth/authorize",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form,
        },
        now,
    );
    assert_eq!(resp.status, 302, "{}", resp.body);
    header_of(&resp, "Location")
        .expect("Location header")
        .to_string()
}

fn token_exchange(
    svc: &OAuthService,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    now: u64,
) -> Response {
    svc.handle(
        Request {
            method: "POST",
            target: "/oauth/token",
            headers: &[
                ("Host", PUBLIC_HOST),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            body: &form_encode(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", client_id),
                ("redirect_uri", redirect_uri),
                ("resource", PUBLIC_RESOURCE),
                ("code_verifier", RFC7636_VERIFIER),
            ]),
        },
        now,
    )
}

#[test]
fn rfc8252_loopback_redirect_shape_allowlist_and_port_match() {
    // `[::1]` is the one new allowlist form; every other colon or bracket form stays refused.
    assert_eq!(validate_allowlist_host("[::1]").unwrap(), "[::1]");
    for bad in [
        "::1",
        "[::2]",
        "[0:0:0:0:0:0:0:1]",
        "[::1]:8080",
        "127.0.0.1:8080",
        "[::ffff:127.0.0.1]",
        " [::1]",
    ] {
        assert!(
            validate_allowlist_host(bad).is_err(),
            "allowlist must refuse {bad:?}"
        );
    }
    assert_eq!(validate_allowlist_host("127.0.0.1").unwrap(), "127.0.0.1");
    assert_eq!(validate_allowlist_host("localhost").unwrap(), "localhost");

    let all = |hosts: &[&str]| hosts.iter().map(|h| h.to_string()).collect::<Vec<_>>();
    let loopbacks = all(&[
        "127.0.0.1",
        "localhost",
        "[::1]",
        "127.0.0.1.evil.com",
        "evil",
    ]);

    // http:// only on an allowlisted loopback literal.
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
        assert!(
            validate_redirect_uri(bad, &loopbacks).is_err(),
            "redirect_uri {bad} must be refused"
        );
    }
    // A loopback literal that is not allowlisted is refused.
    assert!(validate_redirect_uri("http://127.0.0.1:1/cb", &all(&["localhost"])).is_err());
    assert!(validate_redirect_uri("http://[::1]:1/cb", &all(&["127.0.0.1"])).is_err());
    // https rules are unchanged: any valid allowlisted host, port kept exact at match time.
    validate_redirect_uri("https://localhost:8443/cb", &loopbacks).unwrap();
    validate_redirect_uri(REDIRECT_URI, &all(&["chatgpt.com"])).unwrap();

    // /authorize match: a loopback http:// registration admits any port, same host and path+query.
    let reg = "http://127.0.0.1:54321/callback";
    assert!(redirect_uri_matches(reg, reg));
    assert!(redirect_uri_matches(reg, "http://127.0.0.1:60001/callback"));
    assert!(redirect_uri_matches(reg, "http://127.0.0.1/callback"));
    assert!(redirect_uri_matches(
        "http://127.0.0.1/callback",
        "http://127.0.0.1:9/callback"
    ));
    assert!(redirect_uri_matches(
        "http://[::1]:1/callback?a=b",
        "http://[::1]:2/callback?a=b"
    ));
    for bad in [
        "http://localhost:54321/callback",
        "http://[::1]:54321/callback",
        "https://127.0.0.1:54321/callback",
        "http://127.0.0.1:54321/other",
        "http://127.0.0.1:54321/callback/",
        "http://127.0.0.1:54321/callback?x=1",
        "http://127.0.0.1.evil.com:54321/callback",
        "http://127.0.0.1@evil:54321/callback",
        "http://127.0.0.1:54321/callback#f",
    ] {
        assert!(
            !redirect_uri_matches(reg, bad),
            "{bad} must not match {reg}"
        );
    }
    // https registrations stay an exact match (no port freedom).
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
    let bx = TestBox::new("loopback-dcr");
    bx.register_alice();
    let now = 1_800_000_000;

    // Without the loopback literals allowlisted, DCR refuses them (and http on a non-loopback
    // host is refused even when that host is allowlisted).
    let plain = loopback_service(&bx, &["127.0.0.1.evil.com", "evil"]);
    for bad in [
        LOOPBACK_REDIRECT_URI,
        "http://localhost:5555/callback",
        "http://[::1]:5555/callback",
        "http://chatgpt.com/callback",
        "http://127.0.0.1.evil.com/callback",
        "http://localhost@evil/callback",
    ] {
        let resp = register_with_redirects(&plain, &[bad], now);
        assert_eq!(resp.status, 400, "DCR must refuse {bad}: {}", resp.body);
        assert_eq!(resp_json(&resp)["error"], json!("invalid_redirect_uri"));
    }
    assert!(
        !oauth_clients_in(&bx.keys_dir).exists(),
        "a refused registration must not write the clients file"
    );

    // With 127.0.0.1 and [::1] allowlisted: DCR accepts, the file is written and reloads.
    let svc = loopback_service(&bx, &["127.0.0.1", "[::1]"]);
    let resp = register_with_redirects(&svc, &["http://localhost:5555/callback"], now);
    assert_eq!(
        resp.status, 400,
        "localhost is not allowlisted here: {}",
        resp.body
    );
    let resp = register_with_redirects(&svc, &["http://chatgpt.com/callback"], now);
    assert_eq!(
        resp.status, 400,
        "http on a non-loopback host: {}",
        resp.body
    );

    let resp = register_with_redirects(&svc, &[LOOPBACK_REDIRECT_URI], now);
    assert_eq!(resp.status, 201, "{}", resp.body);
    let v4_client = resp_json(&resp)["client_id"].as_str().unwrap().to_string();
    let resp = register_with_redirects(&svc, &["http://[::1]:7777/callback"], now);
    assert_eq!(resp.status, 201, "{}", resp.body);
    let v6_client = resp_json(&resp)["client_id"].as_str().unwrap().to_string();

    let reloaded = OAuthClients::load(&oauth_clients_in(&bx.keys_dir))
        .expect("the clients file holding loopback redirect URIs reloads");
    assert_eq!(
        reloaded.find(&v4_client).unwrap().redirect_uris,
        vec![LOOPBACK_REDIRECT_URI.to_string()]
    );
    assert_eq!(
        reloaded.find(&v6_client).unwrap().redirect_uris,
        vec!["http://[::1]:7777/callback".to_string()]
    );
    // A fresh service (as after a restart) reads the same file and resolves the client.
    let svc = loopback_service(&bx, &["127.0.0.1", "[::1]"]);

    // /authorize: the same host and path on another port is accepted (RFC 8252 §7.3).
    for (cid, offered) in [
        (v4_client.as_str(), LOOPBACK_REDIRECT_URI),
        (v4_client.as_str(), "http://127.0.0.1:60001/callback"),
        (v4_client.as_str(), "http://127.0.0.1/callback"),
        (v6_client.as_str(), "http://[::1]:43210/callback"),
    ] {
        let resp = authorize_get(&svc, cid, offered, now);
        assert_eq!(resp.status, 200, "{offered}: {}", resp.body);
    }
    // Another host, scheme, path or query is refused without a redirect.
    for offered in [
        "http://localhost:54321/callback",
        "http://[::1]:54321/callback",
        "https://127.0.0.1:54321/callback",
        "http://127.0.0.1:54321/other",
        "http://127.0.0.1:54321/callback?extra=1",
        "http://127.0.0.1.evil.com:54321/callback",
        "http://127.0.0.1@evil:54321/callback",
    ] {
        let resp = authorize_get(&svc, &v4_client, offered, now);
        assert_eq!(resp.status, 400, "{offered} must be refused");
        assert!(
            header_of(&resp, "Location").is_none(),
            "{offered}: no redirect"
        );
    }

    // Approve on an ephemeral port: the code goes to that port; /token wants that exact URI.
    let offered = "http://127.0.0.1:60001/callback";
    let loc = authorize_approve(&svc, &v4_client, offered, now);
    assert!(
        loc.starts_with("http://127.0.0.1:60001/callback?"),
        "the code goes to the offered port: {loc}"
    );
    let code = parse_redirect_query(&loc).get("code").unwrap().clone();
    for other in [
        LOOPBACK_REDIRECT_URI,
        "http://127.0.0.1:60002/callback",
        "http://127.0.0.1/callback",
    ] {
        let resp = token_exchange(&svc, &v4_client, &code, other, now + 1);
        assert_eq!(resp.status, 400, "token with {other}: {}", resp.body);
        assert_eq!(resp_json(&resp)["error"], json!("invalid_grant"));
    }
    let resp = token_exchange(&svc, &v4_client, &code, offered, now + 1);
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert!(resp_json(&resp)["access_token"].as_str().is_some());

    // [::1] allowlisted works end to end too.
    let offered6 = "http://[::1]:43210/callback";
    let loc = authorize_approve(&svc, &v6_client, offered6, now + 2);
    assert!(loc.starts_with("http://[::1]:43210/callback?"), "{loc}");
    let code6 = parse_redirect_query(&loc).get("code").unwrap().clone();
    let resp = token_exchange(&svc, &v6_client, &code6, offered6, now + 3);
    assert_eq!(resp.status, 200, "{}", resp.body);

    // If the Owner drops the loopback host from the allowlist, the stored client no longer resolves.
    let narrowed = loopback_service(&bx, &["[::1]"]);
    let resp = authorize_get(&narrowed, &v4_client, LOOPBACK_REDIRECT_URI, now + 4);
    assert_eq!(resp.status, 400, "{}", resp.body);
}

#[test]
fn stored_clients_file_holds_redirect_uris_to_the_shared_shape() {
    let bx = TestBox::new("loopback-store");
    let path = oauth_clients_in(&bx.keys_dir);
    let client = |uri: &str| RegisteredClient {
        client_id: "dcr_stored".into(),
        client_secret_digest: None,
        redirect_uris: vec![uri.to_string()],
        token_endpoint_auth_method: TokenEndpointAuthMethod::None,
        created_at: 1,
        last_used_at: 1,
    };
    for ok in [
        REDIRECT_URI,
        LOOPBACK_REDIRECT_URI,
        "http://localhost/callback",
        "http://[::1]:1/callback",
    ] {
        let mut clients = OAuthClients::new();
        clients.clients.push(client(ok));
        clients
            .save_atomic(&path)
            .unwrap_or_else(|e| panic!("{ok}: {e}"));
        OAuthClients::load(&path).unwrap_or_else(|e| panic!("{ok}: {e}"));
    }
    for bad in [
        "http://evil.example.test/cb",
        "http://127.0.0.1.evil.com/cb",
        "http://localhost@evil/cb",
        "https://chatgpt.com/cb#frag",
        "javascript:alert(1)",
    ] {
        let mut clients = OAuthClients::new();
        clients.clients.push(client(bad));
        assert!(clients.validate().is_err(), "stored {bad} must be refused");
    }
}
