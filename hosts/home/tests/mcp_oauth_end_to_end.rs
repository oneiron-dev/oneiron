//! Live end-to-end proof for `mcp-http-owner-oauth-as-for-remote-connectors`:
//! drives the full OAuth 2.1 Authorization Server (`oneiron mcp-oauth`) together with a live
//! `oneiron run --seats` loopback MCP HTTP door (`public_endpoint` + path-scoped RFC 9728 PRM +
//! per-seat `--tools` projection).

use host_mcp::oauth::{parse_form_unique, percent_encode, pkce_s256_challenge};
use host_node::door;
use proofs_host::program::{Home, note, program, with};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

const REVISION: &str = "2026-07-28";
const PUBLIC_HOST: &str = "mcp.example.test";
const PUBLIC_ENDPOINT: &str = "https://mcp.example.test/mcp";
const PUBLIC_ISSUER: &str = "https://mcp.example.test/oauth";
const REDIRECT_URI: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
const SCOPE_MCP: &str = "mcp";
const IO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug)]
struct HttpReply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl HttpReply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| {
            panic!("HTTP {} body is not JSON ({e}): {}", self.status, self.body)
        })
    }
}

struct RunningOAuthServer {
    addr: SocketAddr,
    child: Child,
}

impl RunningOAuthServer {
    fn start(home: &Home) -> Self {
        let keys = home.machine.keys();
        let mut child = Command::new(program())
            .args([
                "mcp-oauth",
                "serve",
                "--listen",
                "127.0.0.1:0",
                "--public-issuer",
                PUBLIC_ISSUER,
                "--keys",
                keys.to_str().expect("keys utf8"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn oneiron mcp-oauth serve");

        let stdout = child.stdout.take().expect("oauth serve stdout");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .expect("read oauth serve readiness line");
        let ready: Value = serde_json::from_str(line.trim())
            .unwrap_or_else(|e| panic!("oauth serve readiness line was not JSON ({e}): {line:?}"));
        let addr: SocketAddr = ready["listen"]
            .as_str()
            .expect("listen addr in readiness JSON")
            .parse()
            .expect("parse listen SocketAddr");
        assert!(addr.ip().is_loopback());
        Self { addr, child }
    }
}

impl Drop for RunningOAuthServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_loopback_addr() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral loopback");
    let addr = listener.local_addr().expect("ephemeral local addr");
    drop(listener);
    addr
}

fn raw_http(
    addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> io::Result<HttpReply> {
    let mut stream = TcpStream::connect_timeout(&addr, IO_TIMEOUT)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut wire = format!("{method} {target} HTTP/1.1\r\n");
    for (k, v) in headers {
        wire.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty()
        && !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-length"))
    {
        wire.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    wire.push_str("Connection: close\r\n\r\n");
    wire.push_str(body);
    stream.write_all(wire.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("bad HTTP status: {status_line:?}"),
            )
        })?;
    let mut resp_headers = Vec::new();
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some((k, v)) = trimmed.split_once(':') {
            let name = k.trim().to_string();
            let val = v.trim().to_string();
            if name.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().ok();
            }
            resp_headers.push((name, val));
        }
    }
    let resp_body = match content_length {
        Some(len) => {
            let mut buf = vec![0u8; len];
            reader.read_exact(&mut buf)?;
            String::from_utf8(buf)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?
        }
        None => {
            let mut buf = String::new();
            reader.read_to_string(&mut buf)?;
            buf
        }
    };
    Ok(HttpReply {
        status,
        headers: resp_headers,
        body: resp_body,
    })
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn parse_redirect_query(location: &str) -> BTreeMap<String, String> {
    let (_, query) = location
        .split_once('?')
        .unwrap_or_else(|| panic!("redirect Location missing query: {location}"));
    parse_form_unique(query).expect("parse redirect query")
}

fn run_oneiron(home: &Home, args: &[&str]) -> Output {
    Command::new(program())
        .args(args)
        .env(door::DOOR_VAR, &home.door)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run oneiron command")
}

fn run_oneiron_json(home: &Home, args: &[&str]) -> Value {
    let out = run_oneiron(home, args);
    assert!(
        out.status.success(),
        "oneiron {args:?} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "oneiron {args:?} non-JSON stdout ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

fn current_msg(id: i64, method: &str, mut params: Value) -> String {
    params.as_object_mut().unwrap().insert(
        "_meta".into(),
        json!({
            "io.modelcontextprotocol/protocolVersion": REVISION,
            "io.modelcontextprotocol/clientCapabilities": {},
        }),
    );
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn post_mcp(door_addr: SocketAddr, bearer: &str, body: &str) -> HttpReply {
    let auth = format!("Bearer {bearer}");
    let reply = raw_http(
        door_addr,
        "POST",
        "/mcp",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Authorization", &auth),
        ],
        body,
    )
    .expect("POST /mcp");
    assert!(
        !format!("{:?}{}", reply.headers, reply.body).contains(bearer),
        "MCP HTTP response must never reflect raw bearer"
    );
    reply
}

fn browser_ticket(html: &str) -> &str {
    html.split("name=\"ticket\" value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
}

#[allow(clippy::too_many_arguments)]
fn mint_grant(
    home: &Home,
    oauth_addr: SocketAddr,
    client_id: &str,
    verifier: &str,
    state_val: &str,
    project: &Value,
    secrets: &mut Vec<String>,
    via_code: bool,
) -> (String, String, Value) {
    let challenge = pkce_s256_challenge(verifier);
    let query = form_encode(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("resource", PUBLIC_ENDPOINT),
        ("scope", SCOPE_MCP),
        ("state", state_val),
    ]);
    let page = raw_http(
        oauth_addr,
        "GET",
        &format!("/oauth/authorize?{query}"),
        &[("Host", PUBLIC_HOST)],
        "",
    )
    .unwrap();
    assert_eq!(page.status, 200, "{}", page.body);
    let ticket = browser_ticket(&page.body);
    secrets.push(ticket.to_string());
    let list = home.owner("mcp.oauth.list", Value::Null);
    let requests = list["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0]["ask"].is_string());
    assert_eq!(requests[0]["client_id"], client_id);
    let selection =
        json!({"person":requests[0]["residents"][0],"projects":[project],"length":"30d"});
    let mut form = format!("{query}&ticket={ticket}");
    if via_code {
        let issued = home.owner("mcp.oauth.consent_code", selection);
        let code = issued["code"].as_str().unwrap();
        secrets.push(code.to_owned());
        form.push_str(&format!(
            "&decision=approve&subject=alice&length=30d&consent_code={code}&project_{0}={0}",
            project.as_str().unwrap()
        ));
    } else {
        let approval = with(&selection, json!({"request":requests[0]["request"]}));
        let result = home.owner("mcp.oauth.approve", approval);
        assert!(result["connection"].is_string());
        form.push_str("&decision=poll");
    }
    let auth_reply = raw_http(
        oauth_addr,
        "POST",
        "/oauth/authorize",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form,
    )
    .unwrap();
    let loc = if via_code {
        assert_eq!(auth_reply.status, 302, "{}", auth_reply.body);
        auth_reply.header("Location").unwrap().to_string()
    } else {
        assert_eq!(auth_reply.status, 200, "{}", auth_reply.body);
        auth_reply.json()["location"].as_str().unwrap().to_string()
    };
    let list = home.owner("mcp.oauth.list", Value::Null);
    assert_eq!(list["requests"], json!([]));
    let connection = list["connections"].as_array().unwrap().last().unwrap()["connection"].clone();
    let q = parse_redirect_query(&loc);
    assert_eq!(q.get("iss").map(String::as_str), Some(PUBLIC_ISSUER));
    assert_eq!(q.get("state").map(String::as_str), Some(state_val));
    let auth_code = q.get("code").expect("code").clone();
    secrets.push(auth_code.clone());

    let tok_form = form_encode(&[
        ("grant_type", "authorization_code"),
        ("code", &auth_code),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("resource", PUBLIC_ENDPOINT),
        ("code_verifier", verifier),
    ]);
    let tok_reply = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &tok_form,
    )
    .expect("POST /oauth/token");
    assert_eq!(tok_reply.status, 200, "{}", tok_reply.body);
    let tok_json = tok_reply.json();
    assert_eq!(tok_json["token_type"], json!("Bearer"));
    assert_eq!(tok_json["scope"], json!(SCOPE_MCP));
    let access = tok_json["access_token"].as_str().unwrap().to_string();
    let refresh = tok_json["refresh_token"].as_str().unwrap().to_string();
    secrets.push(access.clone());
    secrets.push(refresh.clone());
    (access, refresh, connection)
}

#[test]
fn oauth_end_to_end_with_live_mcp_http_door() {
    let home = Home::with(&["notes"]);
    home.never_ask();

    let keys_dir = home.machine.keys();
    let keys_str = keys_dir.to_str().expect("keys path utf8").to_string();
    let place = home.start_project("shared notes");
    let project = &place["project"]["One"];
    assert!(project.is_string());
    let place_json = place.to_string();

    // Enroll seat alice and grant memory.read + notes.list + notes.create.
    let alice = home.seat("alice");
    let _base_grant = home.give_at(
        &place,
        alice.holder(),
        &["memory.read", "notes.list"],
        json!("Ordinary"),
    );
    let create_grant = home.give_at(&place, alice.holder(), &["notes.create"], json!("Ordinary"));

    // Configure host-kept books with issuer = PUBLIC_ISSUER and public_endpoint = PUBLIC_ENDPOINT.
    run_oneiron_json(
        &home,
        &["mcp-books", "issuer", PUBLIC_ISSUER, "--scope", SCOPE_MCP],
    );
    run_oneiron_json(&home, &["mcp-books", "public-endpoint", PUBLIC_ENDPOINT]);

    // Bind live loopback MCP HTTP door.
    let door_addr = free_loopback_addr();
    home.set_machine(
        "machine.mcp_http_listen",
        json!({"Text": door_addr.to_string()}),
    );
    assert_eq!(
        home.ask("status", json!({}))["result"]["mcp_http_door"],
        json!(door_addr.to_string())
    );

    // Non-loopback --listen on mcp-oauth serve is refused with non-zero exit.
    let bad_serve = run_oneiron(
        &home,
        &[
            "mcp-oauth",
            "serve",
            "--listen",
            "0.0.0.0:18080",
            "--public-issuer",
            PUBLIC_ISSUER,
            "--keys",
            &keys_str,
        ],
    );
    assert!(
        !bad_serve.status.success(),
        "mcp-oauth serve must reject non-loopback --listen"
    );

    // Owner key folder AND symlink alias to Owner key folder are refused by mcp-oauth seat add.
    let owner_add = run_oneiron(
        &home,
        &[
            "mcp-oauth",
            "seat",
            "add",
            "--subject",
            "owner-attempt",
            "--as",
            &keys_str,
            "--place",
            &place_json,
            "--keys",
            &keys_str,
        ],
    );
    assert!(
        !owner_add.status.success(),
        "mcp-oauth seat add must reject Owner key folder"
    );
    let owner_alias = home.machine.folder().join("owner-keys-symlink");
    symlink(&keys_dir, &owner_alias).expect("create symlink to owner keys");
    let alias_add = run_oneiron(
        &home,
        &[
            "mcp-oauth",
            "seat",
            "add",
            "--subject",
            "owner-alias",
            "--as",
            owner_alias.to_str().unwrap(),
            "--place",
            &place_json,
            "--keys",
            &keys_str,
        ],
    );
    assert!(
        !alias_add.status.success(),
        "mcp-oauth seat add must reject symlink alias to Owner key folder"
    );

    // Register enrolled seat alice with per-seat tools projection.
    let seat_added = run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "seat",
            "add",
            "--subject",
            "alice",
            "--as",
            alice.folder.to_str().unwrap(),
            "--place",
            &place_json,
            "--tools",
            "notes.create,notes.list",
            "--keys",
            &keys_str,
        ],
    );
    assert_eq!(seat_added["subject"], json!("alice"));
    assert_eq!(seat_added["tools"], json!(["notes.create", "notes.list"]));

    let seat_list = run_oneiron_json(&home, &["mcp-oauth", "seat", "list", "--keys", &keys_str]);
    assert!(seat_list["seats"]["alice"].is_object());

    // Start live loopback OAuth server.
    let oauth_srv = RunningOAuthServer::start(&home);
    let oauth_addr = oauth_srv.addr;

    // 1. Discover RFC 9728 Protected Resource Metadata from live MCP HTTP door.
    let prm = raw_http(
        door_addr,
        "GET",
        "/.well-known/oauth-protected-resource/mcp",
        &[("Host", PUBLIC_HOST)],
        "",
    )
    .expect("GET PRM");
    assert_eq!(prm.status, 200, "{}", prm.body);
    let prm_json = prm.json();
    assert_eq!(prm_json["resource"], json!(PUBLIC_ENDPOINT));
    assert_eq!(prm_json["authorization_servers"], json!([PUBLIC_ISSUER]));

    // 2. Discover RFC 8414 Authorization Server Metadata from live OAuth server.
    let as_meta = raw_http(
        oauth_addr,
        "GET",
        "/.well-known/oauth-authorization-server/oauth",
        &[("Host", PUBLIC_HOST)],
        "",
    )
    .expect("GET AS metadata");
    assert_eq!(as_meta.status, 200, "{}", as_meta.body);
    let as_json = as_meta.json();
    assert_eq!(as_json["issuer"], json!(PUBLIC_ISSUER));
    assert_eq!(as_json["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(
        as_json["authorization_response_iss_parameter_supported"],
        json!(true)
    );
    assert_eq!(
        as_json["client_id_metadata_document_supported"],
        json!(true)
    );

    // 3. Dynamic Client Registration (RFC 7591).
    let dcr_body = json!({
        "redirect_uris": [REDIRECT_URI],
        "token_endpoint_auth_method": "none",
    })
    .to_string();
    let dcr = raw_http(
        oauth_addr,
        "POST",
        "/oauth/register",
        &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
        &dcr_body,
    )
    .expect("POST /oauth/register");
    assert_eq!(dcr.status, 201, "{}", dcr.body);
    let client_id = dcr.json()["client_id"]
        .as_str()
        .expect("client_id")
        .to_string();

    // Verify GET /oauth/authorize renders HTML consent page.
    let verifier_1 = "e2e-verifier-one-with-plenty-of-unreserved-chars-0123456789";
    let challenge_1 = pkce_s256_challenge(verifier_1);
    let get_auth = raw_http(
        oauth_addr,
        "GET",
        &format!(
            "/oauth/authorize?{}",
            form_encode(&[
                ("response_type", "code"),
                ("client_id", &client_id),
                ("redirect_uri", REDIRECT_URI),
                ("code_challenge", &challenge_1),
                ("code_challenge_method", "S256"),
                ("resource", PUBLIC_ENDPOINT),
                ("scope", SCOPE_MCP),
                ("state", "e2e-get"),
            ])
        ),
        &[("Host", PUBLIC_HOST)],
        "",
    )
    .expect("GET /oauth/authorize");
    assert_eq!(get_auth.status, 200, "{}", get_auth.body);
    assert!(get_auth.body.contains("alice"));
    assert!(get_auth.body.contains("#fffef9"));
    assert!(
        get_auth
            .body
            .contains("@media (prefers-color-scheme: dark)")
    );
    assert!(get_auth.body.contains("#1B1815"));
    assert!(!get_auth.body.contains("solid"));
    assert!(get_auth.body.contains(r#"name="length""#));
    assert!(get_auth.body.contains(r#"value="30d" checked"#));
    assert!(get_auth.body.contains(r#"value="until_revoked""#));
    assert!(get_auth.body.contains(r#"<style nonce=""#));
    assert!(get_auth.body.contains(r#"<script nonce=""#));
    assert!(get_auth.body.contains(">Approve</button>"));
    assert!(get_auth.body.contains(">Deny</button>"));
    assert_eq!(get_auth.header("Referrer-Policy"), Some("no-referrer"));
    assert!(
        get_auth.header("Content-Security-Policy").is_some_and(|c| {
            c.contains("script-src 'nonce-")
                && c.contains("style-src 'nonce-")
                && c.contains("form-action 'self' https://chatgpt.com")
        }),
        "expected managed nonce CSP: {:?}",
        get_auth.headers
    );

    let verbs = home.owner("pack.list_verbs", Value::Null);
    let public: Vec<_> = verbs
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["name"].as_str().unwrap().starts_with("mcp.oauth."))
        .collect();
    assert_eq!(public.len(), 7);
    for verb in public {
        assert_eq!(verb["writes"], verb["name"] != "mcp.oauth.list");
    }
    let listed = home.owner("mcp.oauth.list", Value::Null);
    let first = &listed["requests"][0];
    assert_eq!(first["residents"], json!([alice.id]));
    assert_eq!(listed["endpoint"], PUBLIC_ENDPOINT);
    assert!(
        home.owner("mcp.oauth.deny", json!({"request":first["request"]}))
            .is_null()
    );
    let denied = raw_http(
        oauth_addr,
        "POST",
        "/oauth/authorize",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("response_type", "code"),
            ("client_id", &client_id),
            ("redirect_uri", REDIRECT_URI),
            ("code_challenge", &challenge_1),
            ("code_challenge_method", "S256"),
            ("resource", PUBLIC_ENDPOINT),
            ("scope", SCOPE_MCP),
            ("state", "e2e-get"),
            ("decision", "poll"),
            ("ticket", browser_ticket(&get_auth.body)),
        ]),
    )
    .unwrap();
    assert_eq!(denied.status, 200, "{}", denied.body);
    let denial = parse_redirect_query(denied.json()["location"].as_str().unwrap());
    assert_eq!(denial["error"], "access_denied");
    assert_eq!(denial["state"], "e2e-get");

    // 4. Use a project-bound, single-use consent code.
    let mut secrets = Vec::new();
    let (access_1, refresh_1, connection_1) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        verifier_1,
        "e2e-state-1",
        project,
        &mut secrets,
        true,
    );

    // 5. Authenticated POST /mcp: tools/list returns ONLY granted notes_create/notes_list (+ reply_more).
    let list_reply = post_mcp(
        door_addr,
        &access_1,
        &current_msg(1, "tools/list", json!({})),
    );
    assert_eq!(list_reply.status, 200, "{}", list_reply.body);
    let list_json = list_reply.json();
    let tool_names: BTreeSet<&str> = list_json["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(
        tool_names,
        BTreeSet::from(["notes_create", "notes_list", "reply_more"]),
        "tools/list must expose only granted projected tools: {}",
        list_reply.body
    );

    // Authenticated POST /mcp: notes_create writes a note as seat alice.
    let create_args = with(
        &note(
            "observation",
            "OAuthRemoteNote",
            "Written via OAuth 2.1 remote connector",
            &[],
        ),
        json!({"source": "Observed"}),
    );
    let create_reply = post_mcp(
        door_addr,
        &access_1,
        &current_msg(
            2,
            "tools/call",
            json!({"name": "notes_create", "arguments": {"args": create_args, "view": "whole"}}),
        ),
    );
    assert_eq!(create_reply.status, 200, "{}", create_reply.body);
    assert_eq!(create_reply.json()["result"]["isError"], json!(false));

    let notes_list = post_mcp(
        door_addr,
        &access_1,
        &current_msg(
            3,
            "tools/call",
            json!({"name": "notes_list", "arguments": {"args": {}, "view": "whole"}}),
        ),
    );
    assert_eq!(notes_list.status, 200, "{}", notes_list.body);
    assert!(
        notes_list.body.contains("OAuthRemoteNote"),
        "expected note written by alice: {}",
        notes_list.body
    );

    // 6. Rotate via POST /oauth/token (grant_type=refresh_token).
    let rot = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_1),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token refresh");
    assert_eq!(rot.status, 200, "{}", rot.body);
    let rot_json = rot.json();
    let access_2 = rot_json["access_token"].as_str().unwrap().to_string();
    let refresh_2 = rot_json["refresh_token"].as_str().unwrap().to_string();
    secrets.push(access_2.clone());
    secrets.push(refresh_2.clone());

    // Old access_1 immediately returns 401 invalid_token; new access_2 succeeds 200.
    let stale_1 = post_mcp(
        door_addr,
        &access_1,
        &current_msg(4, "tools/list", json!({})),
    );
    assert_eq!(stale_1.status, 401, "{}", stale_1.body);
    assert!(
        stale_1
            .header("WWW-Authenticate")
            .is_some_and(|w| w.contains("invalid_token")),
        "expected invalid_token challenge: {:?}",
        stale_1.headers
    );
    let fresh_2 = post_mcp(
        door_addr,
        &access_2,
        &current_msg(5, "tools/list", json!({})),
    );
    assert_eq!(fresh_2.status, 200, "{}", fresh_2.body);

    // 7a. Within the 60s single-retry grace window, ONE retry of refresh_1 (same client_id)
    //     returns 200 with fresh (access_2b, refresh_2b), retiring refresh_1 out of the grace slot
    //     and replacing access_2 in mcp-books.json.
    let grace_retry = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_1),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token grace retry");
    assert_eq!(grace_retry.status, 200, "{}", grace_retry.body);
    let grace_json = grace_retry.json();
    let access_2b = grace_json["access_token"].as_str().unwrap().to_string();
    let refresh_2b = grace_json["refresh_token"].as_str().unwrap().to_string();
    assert!(access_2b != access_2 && access_2b != access_1);
    assert!(refresh_2b != refresh_2 && refresh_2b != refresh_1);
    secrets.push(access_2b.clone());
    secrets.push(refresh_2b.clone());

    let superseded_2 = post_mcp(
        door_addr,
        &access_2,
        &current_msg(6, "tools/list", json!({})),
    );
    assert_eq!(superseded_2.status, 401, "{}", superseded_2.body);
    assert!(
        superseded_2
            .header("WWW-Authenticate")
            .is_some_and(|w| w.contains("invalid_token")),
        "expected invalid_token for superseded access_2 after grace retry: {:?}",
        superseded_2.headers
    );
    let fresh_2b = post_mcp(
        door_addr,
        &access_2b,
        &current_msg(60, "tools/list", json!({})),
    );
    assert_eq!(fresh_2b.status, 200, "{}", fresh_2b.body);

    // Live mcp.oauth.update keeps the active connection working with updated length.
    assert!(
        home.owner(
            "mcp.oauth.update",
            json!({"connection":connection_1, "projects":[project], "length":"90d"})
        )
        .is_null()
    );
    assert_eq!(
        post_mcp(
            door_addr,
            &access_2b,
            &current_msg(600, "tools/list", json!({})),
        )
        .status,
        200
    );

    // 7b. A SECOND replay of refresh_1 (now strictly retired!) immediately returns 400 invalid_grant
    //     AND revokes the entire token family so access_2b immediately returns 401 invalid_token!
    let replay = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_1),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token retired replay");
    assert_eq!(replay.status, 400, "{}", replay.body);
    assert_eq!(replay.json()["error"], json!("invalid_grant"));

    let revoked_2b = post_mcp(
        door_addr,
        &access_2b,
        &current_msg(61, "tools/list", json!({})),
    );
    assert_eq!(revoked_2b.status, 401, "{}", revoked_2b.body);
    assert!(
        revoked_2b
            .header("WWW-Authenticate")
            .is_some_and(|w| w.contains("invalid_token")),
        "expected invalid_token after family revocation: {:?}",
        revoked_2b.headers
    );

    // 8. Mint fresh grant 2 via in-app Check-in approve + poll, verify 200 on POST /mcp, call POST /oauth/revoke -> immediate 401 invalid_token!
    let (access_3, _refresh_3, _connection_3) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        "e2e-verifier-three-with-plenty-of-unreserved-chars-01234567",
        "e2e-state-3",
        project,
        &mut secrets,
        false,
    );
    let ok_3 = post_mcp(
        door_addr,
        &access_3,
        &current_msg(7, "tools/list", json!({})),
    );
    assert_eq!(ok_3.status, 200, "{}", ok_3.body);

    let rev = raw_http(
        oauth_addr,
        "POST",
        "/oauth/revoke",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[("token", &access_3)]),
    )
    .expect("POST /oauth/revoke");
    assert_eq!(rev.status, 200, "{}", rev.body);

    let after_rev = post_mcp(
        door_addr,
        &access_3,
        &current_msg(8, "tools/list", json!({})),
    );
    assert_eq!(after_rev.status, 401, "{}", after_rev.body);
    assert!(
        after_rev
            .header("WWW-Authenticate")
            .is_some_and(|w| w.contains("invalid_token"))
    );

    // 8b. Verify live mcp.oauth.revoke and mcp.oauth.rotate enforce immediately on HTTP /mcp and /oauth/token.
    let tools = current_msg(55, "tools/list", json!({}));
    let (rev_access, rev_refresh, rev_id) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        "e2e-verifier-revoke-with-plenty-of-unreserved-chars-012345",
        "vault-revoke",
        project,
        &mut secrets,
        false,
    );
    assert_eq!(post_mcp(door_addr, &rev_access, &tools).status, 200);
    assert!(
        home.owner("mcp.oauth.revoke", json!({"connection":rev_id}))
            .is_null()
    );
    assert_eq!(post_mcp(door_addr, &rev_access, &tools).status, 401);
    let rev_refresh_resp = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &rev_refresh),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token after mcp.oauth.revoke");
    assert_eq!(rev_refresh_resp.status, 400, "{}", rev_refresh_resp.body);

    let (old_access, old_refresh, old_id) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        verifier_1,
        "sign-out",
        project,
        &mut secrets,
        false,
    );
    assert_eq!(post_mcp(door_addr, &old_access, &tools).status, 200);
    assert!(
        home.owner("mcp.oauth.rotate", json!({"connection":old_id}))
            .is_null()
    );
    let after = home.owner("mcp.oauth.list", Value::Null);
    let row = after["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["connection"] == old_id)
        .unwrap();
    assert_eq!(row["state"], "signed_out");
    assert_eq!(row["projects"], json!([project]));
    assert_eq!(row["length"], "30d");
    assert_eq!(post_mcp(door_addr, &old_access, &tools).status, 401);
    let old_refresh_resp = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &old_refresh),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token after mcp.oauth.rotate");
    assert_eq!(old_refresh_resp.status, 400, "{}", old_refresh_resp.body);

    // 9. Fresh sign-in must not re-enable the signed-out family; verify live grant.take_back + mcp-books revoke.
    let (access_4, refresh_4, connection_4) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        "e2e-verifier-four-with-plenty-of-unreserved-chars-012345678",
        "e2e-state-4",
        project,
        &mut secrets,
        false,
    );
    assert_ne!(old_id, connection_4);
    assert_eq!(post_mcp(door_addr, &old_access, &tools).status, 401);
    home.take_back(&create_grant);
    let denied_create = post_mcp(
        door_addr,
        &access_4,
        &current_msg(
            9,
            "tools/call",
            json!({"name": "notes_create", "arguments": {"args": create_args, "view": "whole"}}),
        ),
    );
    assert_eq!(denied_create.status, 200, "{}", denied_create.body);
    assert_eq!(denied_create.json()["result"]["isError"], json!(true));
    assert!(
        denied_create.body.contains("grant.missing_power"),
        "grant.take_back must take effect immediately: {}",
        denied_create.body
    );

    run_oneiron_json(&home, &["mcp-books", "revoke", "--subject", "alice"]);
    let after_books_revoke = post_mcp(
        door_addr,
        &access_4,
        &current_msg(10, "tools/list", json!({})),
    );
    assert_eq!(
        after_books_revoke.status, 401,
        "{}",
        after_books_revoke.body
    );
    assert!(
        after_books_revoke
            .header("WWW-Authenticate")
            .is_some_and(|w| w.contains("invalid_token"))
    );

    let refresh_after_books_revoke = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_4),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token after mcp-books revoke");
    assert_eq!(
        refresh_after_books_revoke.status, 400,
        "refresh must be refused after oneiron mcp-books revoke: {}",
        refresh_after_books_revoke.body
    );
    assert_eq!(
        refresh_after_books_revoke.json()["error"],
        json!("invalid_grant")
    );

    // 9b. Exercise connection & client management CLI subcommands live against the MCP HTTP door.
    let (access_5, refresh_5, connection_5) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        "e2e-verifier-five-with-plenty-of-unreserved-chars-012345678",
        "e2e-state-5",
        project,
        &mut secrets,
        false,
    );
    let ok_5 = post_mcp(
        door_addr,
        &access_5,
        &current_msg(11, "tools/list", json!({})),
    );
    assert_eq!(ok_5.status, 200, "{}", ok_5.body);

    let conn_list = run_oneiron_json(
        &home,
        &["mcp-oauth", "connection", "list", "--keys", &keys_str],
    );
    let conn_list_str = conn_list.to_string();
    for secret in &secrets {
        assert!(
            !conn_list_str.contains(secret.as_str()),
            "connection list JSON must never leak raw secrets"
        );
    }
    let conns = conn_list["connections"]
        .as_array()
        .expect("connections array");
    assert!(
        conns.len() >= 6,
        "expected all prior revoked/signed-out connections plus family 5: {conn_list}"
    );
    let active_conns: Vec<&Value> = conns
        .iter()
        .filter(|c| c["revoked"] == json!(false))
        .collect();
    assert_eq!(
        active_conns.len(),
        1,
        "every earlier vault-revoked/rotated connection must show revoked: true: {conn_list}"
    );
    let active_fam_5 = active_conns[0]["family_id"]
        .as_str()
        .expect("family_id")
        .to_string();
    for dead in conns.iter().filter(|c| c["revoked"] == json!(true)) {
        let dead_fam_id = dead["family_id"].as_str().expect("dead family_id");
        let set_len_dead = run_oneiron(
            &home,
            &[
                "mcp-oauth",
                "connection",
                "set-length",
                "--id",
                dead_fam_id,
                "--length",
                "7d",
                "--keys",
                &keys_str,
            ],
        );
        assert!(
            !set_len_dead.status.success(),
            "connection set-length must refuse revoked/signed-out family {dead_fam_id}"
        );
    }

    // set-length -> 7d updates mcp.oauth.ledger and persists across refresh instead of reverting.
    let updated_5_7d = run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "connection",
            "set-length",
            "--id",
            &active_fam_5,
            "--length",
            "7d",
            "--keys",
            &keys_str,
        ],
    );
    assert_eq!(updated_5_7d["session_length"], json!("7d"));
    assert!(updated_5_7d["expires_at"].is_u64());
    let vault_after_7d = home.owner("mcp.oauth.list", Value::Null);
    let row_5_7d = vault_after_7d["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["connection"] == connection_5)
        .expect("connection_5 in mcp.oauth.list after 7d update");
    assert_eq!(row_5_7d["length"], json!("7d"));
    assert_eq!(row_5_7d["projects"], json!([project]));

    let refresh_5_7d = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_5),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token refresh after set-length 7d");
    assert_eq!(refresh_5_7d.status, 200, "{}", refresh_5_7d.body);
    let refresh_5_7d_json = refresh_5_7d.json();
    let access_5b = refresh_5_7d_json["access_token"]
        .as_str()
        .unwrap()
        .to_string();
    let refresh_5b = refresh_5_7d_json["refresh_token"]
        .as_str()
        .unwrap()
        .to_string();
    secrets.push(access_5b);
    secrets.push(refresh_5b.clone());

    let listed_after_7d_refresh = run_oneiron_json(
        &home,
        &["mcp-oauth", "connection", "list", "--keys", &keys_str],
    );
    let fam_5_after_7d = listed_after_7d_refresh["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["family_id"] == json!(active_fam_5))
        .expect("family 5 after 7d refresh");
    assert_eq!(
        fam_5_after_7d["session_length"],
        json!("7d"),
        "refresh must preserve 7d length updated via CLI set-length"
    );

    // set-length -> until_revoked updates mcp.oauth.ledger and persists across refresh.
    let updated_5 = run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "connection",
            "set-length",
            "--id",
            &active_fam_5,
            "--length",
            "until_revoked",
            "--keys",
            &keys_str,
        ],
    );
    assert_eq!(updated_5["session_length"], json!("until_revoked"));
    assert!(updated_5["expires_at"].is_null());
    let vault_after_inf = home.owner("mcp.oauth.list", Value::Null);
    let row_5_inf = vault_after_inf["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["connection"] == connection_5)
        .expect("connection_5 in mcp.oauth.list after until_revoked update");
    assert_eq!(row_5_inf["length"], json!("until_revoked"));
    assert!(row_5_inf["expires_at"].is_null());
    assert_eq!(row_5_inf["projects"], json!([project]));

    let refresh_5_inf = raw_http(
        oauth_addr,
        "POST",
        "/oauth/token",
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_5b),
            ("client_id", &client_id),
            ("resource", PUBLIC_ENDPOINT),
        ]),
    )
    .expect("POST /oauth/token refresh after set-length until_revoked");
    assert_eq!(refresh_5_inf.status, 200, "{}", refresh_5_inf.body);
    let refresh_5_inf_json = refresh_5_inf.json();
    let access_5c = refresh_5_inf_json["access_token"]
        .as_str()
        .unwrap()
        .to_string();
    let refresh_5c = refresh_5_inf_json["refresh_token"]
        .as_str()
        .unwrap()
        .to_string();
    secrets.push(access_5c.clone());
    secrets.push(refresh_5c);

    let listed_after_inf_refresh = run_oneiron_json(
        &home,
        &["mcp-oauth", "connection", "list", "--keys", &keys_str],
    );
    let fam_5_after_inf = listed_after_inf_refresh["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["family_id"] == json!(active_fam_5))
        .expect("family 5 after until_revoked refresh");
    assert_eq!(
        fam_5_after_inf["session_length"],
        json!("until_revoked"),
        "refresh must preserve until_revoked length updated via CLI set-length"
    );
    assert!(fam_5_after_inf["expires_at"].is_null());

    let revoked_5 = run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "connection",
            "revoke",
            "--id",
            &active_fam_5,
            "--keys",
            &keys_str,
        ],
    );
    assert_eq!(revoked_5["revoked"], json!(true));
    let after_cli_revoke = post_mcp(
        door_addr,
        &access_5c,
        &current_msg(12, "tools/list", json!({})),
    );
    assert_eq!(after_cli_revoke.status, 401, "{}", after_cli_revoke.body);
    assert!(
        after_cli_revoke
            .header("WWW-Authenticate")
            .is_some_and(|w| w.contains("invalid_token"))
    );
    let set_len_revoked = run_oneiron(
        &home,
        &[
            "mcp-oauth",
            "connection",
            "set-length",
            "--id",
            &active_fam_5,
            "--length",
            "7d",
            "--keys",
            &keys_str,
        ],
    );
    assert!(
        !set_len_revoked.status.success(),
        "connection set-length must refuse revoked connection"
    );

    // 9c. Vault mcp.oauth.revoke -> immediate set-length refusal + clean re-authorization after
    //     updating the seat's projection settings (--tools / --reply-budget / --reply-view).
    let (access_6, _refresh_6, connection_6) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        "e2e-verifier-six-with-plenty-of-unreserved-chars-0123456789",
        "e2e-state-6",
        project,
        &mut secrets,
        false,
    );
    let ok_6 = post_mcp(
        door_addr,
        &access_6,
        &current_msg(13, "tools/list", json!({})),
    );
    assert_eq!(ok_6.status, 200, "{}", ok_6.body);
    let list_before_vault_rev = run_oneiron_json(
        &home,
        &["mcp-oauth", "connection", "list", "--keys", &keys_str],
    );
    let active_6: Vec<&Value> = list_before_vault_rev["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["revoked"] == json!(false))
        .collect();
    assert_eq!(active_6.len(), 1, "{list_before_vault_rev}");
    let fam_6_id = active_6[0]["family_id"].as_str().unwrap().to_string();

    assert!(
        home.owner("mcp.oauth.revoke", json!({"connection": connection_6}))
            .is_null()
    );
    let set_len_vault_revoked = run_oneiron(
        &home,
        &[
            "mcp-oauth",
            "connection",
            "set-length",
            "--id",
            &fam_6_id,
            "--length",
            "7d",
            "--keys",
            &keys_str,
        ],
    );
    assert!(
        !set_len_vault_revoked.status.success(),
        "connection set-length must refuse vault-revoked connection {fam_6_id}"
    );

    run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "seat",
            "remove",
            "--subject",
            "alice",
            "--keys",
            &keys_str,
        ],
    );
    let reconfigured = run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "seat",
            "add",
            "--subject",
            "alice",
            "--as",
            alice.folder.to_str().unwrap(),
            "--place",
            &place_json,
            "--tools",
            "notes.list",
            "--reply-budget",
            "8000",
            "--reply-view",
            "model",
            "--keys",
            &keys_str,
        ],
    );
    assert_eq!(reconfigured["tools"], json!(["notes.list"]));
    assert_eq!(reconfigured["reply_budget"], json!(8000));
    assert_eq!(reconfigured["reply_view"], json!("model"));

    // Mint grant 7 with updated projection: must succeed 200 (never HTTP 403 Books::validate conflict)!
    let (access_7, _refresh_7, _connection_7) = mint_grant(
        &home,
        oauth_addr,
        &client_id,
        "e2e-verifier-seven-with-plenty-of-unreserved-chars-01234567",
        "e2e-state-7",
        project,
        &mut secrets,
        false,
    );
    let ok_7 = post_mcp(
        door_addr,
        &access_7,
        &current_msg(130, "tools/list", json!({})),
    );
    assert_eq!(ok_7.status, 200, "{}", ok_7.body);
    let ok_7_json = ok_7.json();
    let ok_7_tools: BTreeSet<&str> = ok_7_json["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(
        ok_7_tools,
        BTreeSet::from(["notes_list", "reply_more"]),
        "re-authorized grant must reflect updated seat projection: {}",
        ok_7.body
    );

    let client_list =
        run_oneiron_json(&home, &["mcp-oauth", "client", "list", "--keys", &keys_str]);
    let client_list_str = client_list.to_string();
    for secret in &secrets {
        assert!(
            !client_list_str.contains(secret.as_str()),
            "client list JSON must never leak raw secrets"
        );
    }
    assert!(
        client_list["clients"]
            .as_array()
            .expect("clients array")
            .iter()
            .any(|c| c["client_id"] == json!(client_id))
    );

    let client_rm = run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "client",
            "remove",
            "--client-id",
            &client_id,
            "--keys",
            &keys_str,
        ],
    );
    assert_eq!(client_rm["client_id"], json!(client_id));
    assert_eq!(client_rm["removed_registration"], json!(true));
    assert!(client_rm["revoked_connections"].as_u64().unwrap() >= 1);

    let after_client_rm = post_mcp(
        door_addr,
        &access_7,
        &current_msg(14, "tools/list", json!({})),
    );
    assert_eq!(after_client_rm.status, 401, "{}", after_client_rm.body);
    assert!(
        after_client_rm
            .header("WWW-Authenticate")
            .is_some_and(|w| w.contains("invalid_token"))
    );
    let empty_clients =
        run_oneiron_json(&home, &["mcp-oauth", "client", "list", "--keys", &keys_str]);
    assert_eq!(empty_clients["clients"], json!([]));

    // 10. Scan <keys>/mcp-books.json and all <keys>/mcp-oauth-*.json on disk: zero raw secrets & mode 0o600.
    let mut scanned = 0usize;
    for entry in fs::read_dir(&keys_dir).expect("read keys dir") {
        let entry = entry.expect("dir entry");
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str == "mcp-books.json"
            || (name_str.starts_with("mcp-oauth-") && name_str.ends_with(".json"))
        {
            scanned += 1;
            let path = entry.path();
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{name_str} must have mode 0o600");
            let content = fs::read_to_string(&path).expect("read host-kept JSON");
            for secret in &secrets {
                assert!(
                    !content.contains(secret.as_str()),
                    "raw token/code leaked into {name_str}"
                );
            }
        }
    }
    assert_eq!(
        scanned, 4,
        "expected mcp-books.json + 3 mcp-oauth-*.json files on disk"
    );

    // Remove seat via CLI and verify seat list is now empty.
    let removed = run_oneiron_json(
        &home,
        &[
            "mcp-oauth",
            "seat",
            "remove",
            "--subject",
            "alice",
            "--keys",
            &keys_str,
        ],
    );
    assert_eq!(removed["removed"], json!("alice"));
    let empty_list = run_oneiron_json(&home, &["mcp-oauth", "seat", "list", "--keys", &keys_str]);
    assert_eq!(empty_list["seats"], json!({}));
}
