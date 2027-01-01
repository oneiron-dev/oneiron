//! Owner consent, OAuth session lifetime and projected tools on the live MCP HTTP door.

use crate::mcp_wire::{HttpReply, current_msg, free_loopback_addr, post, raw_http};
use host_mcp::oauth::{parse_form_unique, percent_encode, pkce_s256_challenge};
use proofs_host::program::{Home, Staying, note, program, said, with};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Output};

const PUBLIC_HOST: &str = "mcp.example.test";
const PUBLIC_ENDPOINT: &str = "https://mcp.example.test/mcp";
const PUBLIC_ISSUER: &str = "https://mcp.example.test/oauth";
const REDIRECT_URI: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
const SCOPE_MCP: &str = "mcp";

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

fn browser_ticket(html: &str) -> &str {
    html.split("name=\"ticket\" value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
}

fn post_form(addr: SocketAddr, path: &str, body: &str) -> HttpReply {
    raw_http(
        addr,
        "POST",
        path,
        &[
            ("Host", PUBLIC_HOST),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        body,
    )
    .unwrap()
}

fn get(addr: SocketAddr, path: &str) -> HttpReply {
    let reply = raw_http(addr, "GET", path, &[("Host", PUBLIC_HOST)], "").unwrap();
    reply.check(200);
    reply
}

enum Approval {
    ConsentCode,
    CheckIn,
}

struct Client<'a> {
    home: &'a Home,
    addr: SocketAddr,
    id: String,
    project: &'a Value,
    secrets: Vec<String>,
}

impl Client<'_> {
    fn authorize(&self, verifier: &str, state: &str) -> (String, HttpReply) {
        let query = form_encode(&[
            ("response_type", "code"),
            ("client_id", &self.id),
            ("redirect_uri", REDIRECT_URI),
            ("code_challenge", &pkce_s256_challenge(verifier)),
            ("code_challenge_method", "S256"),
            ("resource", PUBLIC_ENDPOINT),
            ("scope", SCOPE_MCP),
            ("state", state),
        ]);
        let reply = get(self.addr, &format!("/oauth/authorize?{query}"));
        (query, reply)
    }

    fn mint(&mut self, verifier: &str, state: &str, approval: Approval) -> (String, String, Value) {
        let (query, page) = self.authorize(verifier, state);
        let ticket = browser_ticket(&page.body);
        self.secrets.push(ticket.to_owned());
        let list = self.home.owner("mcp.oauth.list", Value::Null);
        let requests = list["requests"].as_array().unwrap();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert!(request["ask"].is_string());
        assert_eq!(request["client_id"], self.id);
        let selection =
            json!({"person":request["residents"][0], "projects":[self.project], "length":"30d"});
        let base = format!("{query}&ticket={ticket}");
        let location = match approval {
            Approval::ConsentCode => {
                let issued = self.home.owner("mcp.oauth.consent_code", selection);
                let code = issued["code"].as_str().unwrap();
                self.secrets.push(code.to_owned());
                let project = self.project.as_str().unwrap();
                let form = format!(
                    "{base}&decision=approve&subject=alice&length=30d&consent_code={code}&project_{project}={project}"
                );
                let reply = post_form(self.addr, "/oauth/authorize", &form);
                reply.check(302);
                reply.header("Location").unwrap().to_owned()
            }
            Approval::CheckIn => {
                let approval = with(&selection, json!({"request":request["request"]}));
                let result = self.home.owner("mcp.oauth.approve", approval);
                assert!(result["connection"].is_string());
                let form = format!("{base}&decision=poll");
                post_form(self.addr, "/oauth/authorize", &form).ok()["location"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            }
        };
        let list = self.home.owner("mcp.oauth.list", Value::Null);
        assert_eq!(list["requests"], json!([]));
        let connection =
            list["connections"].as_array().unwrap().last().unwrap()["connection"].clone();
        let query = parse_redirect_query(&location);
        assert_eq!(query["iss"], PUBLIC_ISSUER);
        assert_eq!(query["state"], state);
        let code = &query["code"];
        self.secrets.push(code.to_owned());
        let exchange = form_encode(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", &self.id),
            ("redirect_uri", REDIRECT_URI),
            ("resource", PUBLIC_ENDPOINT),
            ("code_verifier", verifier),
        ]);
        let tokens = post_form(self.addr, "/oauth/token", &exchange).ok();
        assert_eq!(tokens["token_type"], "Bearer");
        assert_eq!(tokens["scope"], SCOPE_MCP);
        let (access, refresh) = self.record(tokens);
        (access, refresh, connection)
    }

    fn record(&mut self, tokens: Value) -> (String, String) {
        let access = tokens["access_token"].as_str().unwrap().to_owned();
        let refresh = tokens["refresh_token"].as_str().unwrap().to_owned();
        self.secrets.extend([access.clone(), refresh.clone()]);
        (access, refresh)
    }

    fn refresh(&self, token: &str) -> HttpReply {
        let form = form_encode(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", token),
            ("client_id", &self.id),
            ("resource", PUBLIC_ENDPOINT),
        ]);
        post_form(self.addr, "/oauth/token", &form)
    }

    fn renewed(&mut self, token: &str) -> (String, String) {
        self.record(self.refresh(token).ok())
    }

    fn no_secrets(&self, text: &str) {
        for secret in &self.secrets {
            assert!(!text.contains(secret.as_str()), "leaked raw token or code");
        }
    }
}

fn command_json(output: Output) -> Value {
    serde_json::from_str(&said(output)).unwrap()
}

fn only_active_family(list: &Value) -> &str {
    let mut live = list["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["revoked"] == false);
    let row = live.next().expect("one active connection");
    assert!(live.next().is_none(), "multiple active connections");
    row["family_id"].as_str().unwrap()
}

#[test]
fn oauth_end_to_end_with_live_mcp_http_door() {
    use Approval::{CheckIn, ConsentCode};

    let home = Home::with(&["notes"]);
    home.never_ask();
    let keys_dir = home.machine.keys();
    let place = home.start_project("shared notes");
    let project = &place["project"]["One"];
    assert!(project.is_string());
    let place_json = place.to_string();
    let alice = home.seat("alice");
    home.give_at(
        &place,
        alice.holder(),
        &["memory.read", "notes.list"],
        json!("Ordinary"),
    );
    let create_grant = home.give_at(&place, alice.holder(), &["notes.create"], json!("Ordinary"));

    command_json(home.run(["mcp-books", "issuer", PUBLIC_ISSUER, "--scope", SCOPE_MCP]));
    command_json(home.run(["mcp-books", "public-endpoint", PUBLIC_ENDPOINT]));
    let door_addr = free_loopback_addr();
    home.set_machine(
        "machine.mcp_http_listen",
        json!({"Text": door_addr.to_string()}),
    );
    assert_eq!(
        home.ask("status", json!({}))["result"]["mcp_http_door"],
        door_addr.to_string()
    );

    let oauth = |args: &[&str]| {
        home.program()
            .arg("mcp-oauth")
            .args(args)
            .arg("--keys")
            .arg(&keys_dir)
            .output()
            .unwrap()
    };
    let cli = |args: &[&str]| command_json(oauth(args));
    let bad_serve = oauth(&[
        "serve",
        "--listen",
        "0.0.0.0:18080",
        "--public-issuer",
        PUBLIC_ISSUER,
    ]);
    assert!(!bad_serve.status.success());

    let add = |subject: &str, dir: &Path, more: &[&str]| {
        let mut args = vec![
            "seat",
            "add",
            "--subject",
            subject,
            "--as",
            dir.to_str().unwrap(),
            "--place",
            place_json.as_str(),
        ];
        args.extend_from_slice(more);
        oauth(&args)
    };
    let owner_alias = home.machine.folder().join("owner-keys-symlink");
    symlink(&keys_dir, &owner_alias).unwrap();
    for (subject, path) in [("owner-attempt", &keys_dir), ("owner-alias", &owner_alias)] {
        assert!(!add(subject, path, &[]).status.success(), "{subject}");
    }
    let seat_added = command_json(add(
        "alice",
        &alice.folder,
        &["--tools", "notes.create,notes.list"],
    ));
    assert_eq!(seat_added["subject"], "alice");
    assert_eq!(seat_added["tools"], json!(["notes.create", "notes.list"]));
    assert!(cli(&["seat", "list"])["seats"]["alice"].is_object());

    let mut server = Staying::started(
        Command::new(program())
            .args([
                "mcp-oauth",
                "serve",
                "--listen",
                "127.0.0.1:0",
                "--public-issuer",
                PUBLIC_ISSUER,
                "--keys",
            ])
            .arg(&keys_dir),
    );
    server.let_go();
    let addr: SocketAddr = server.hear()["listen"].as_str().unwrap().parse().unwrap();
    assert!(addr.ip().is_loopback());

    let prm = get(door_addr, "/.well-known/oauth-protected-resource/mcp").json();
    assert_eq!(prm["resource"], PUBLIC_ENDPOINT);
    assert_eq!(prm["authorization_servers"], json!([PUBLIC_ISSUER]));
    let meta = get(addr, "/.well-known/oauth-authorization-server/oauth").json();
    assert_eq!(meta["issuer"], PUBLIC_ISSUER);
    assert_eq!(meta["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(meta["authorization_response_iss_parameter_supported"], true);
    assert_eq!(meta["client_id_metadata_document_supported"], true);

    let registration = json!({"redirect_uris":[REDIRECT_URI],"token_endpoint_auth_method":"none"});
    let dcr = raw_http(
        addr,
        "POST",
        "/oauth/register",
        &[("Host", PUBLIC_HOST), ("Content-Type", "application/json")],
        &registration.to_string(),
    )
    .unwrap();
    dcr.check(201);
    let mut client = Client {
        home: &home,
        addr,
        project,
        id: dcr.json()["client_id"].as_str().unwrap().to_owned(),
        secrets: vec![],
    };

    let verifier = "e2e-verifier-one-with-plenty-of-unreserved-chars-0123456789";
    let (query, get_auth) = client.authorize(verifier, "e2e-get");
    for marker in [
        "alice",
        "#fffef9",
        "@media (prefers-color-scheme: dark)",
        "#1B1815",
        r#"name="length""#,
        r#"value="30d" checked"#,
        r#"value="until_revoked""#,
        r#"<style nonce=""#,
        r#"<script nonce=""#,
        ">Approve</button>",
        ">Deny</button>",
    ] {
        assert!(get_auth.body.contains(marker), "missing {marker}");
    }
    assert!(!get_auth.body.contains("solid"));
    assert_eq!(get_auth.header("Referrer-Policy"), Some("no-referrer"));
    let csp = get_auth.header("Content-Security-Policy").unwrap();
    for directive in [
        "script-src 'nonce-",
        "style-src 'nonce-",
        "form-action 'self' https://chatgpt.com",
    ] {
        assert!(csp.contains(directive), "{directive} missing in {csp}");
    }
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
    let poll = form_encode(&[
        ("decision", "poll"),
        ("ticket", browser_ticket(&get_auth.body)),
    ]);
    let denied = post_form(addr, "/oauth/authorize", &format!("{query}&{poll}")).ok();
    let denial = parse_redirect_query(denied["location"].as_str().unwrap());
    assert_eq!(denial["error"], "access_denied");
    assert_eq!(denial["state"], "e2e-get");

    let post_mcp = |token: &str, body: &str| post(door_addr, PUBLIC_HOST, Some(token), &[], body);
    let list = |token: &str, id| post_mcp(token, &current_msg(id, "tools/list", json!({})));
    let projection = |token: &str, id, expected: &[&str]| {
        let body = list(token, id).ok();
        let tools = body["result"]["tools"].as_array().unwrap();
        let names: BTreeSet<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, expected.iter().copied().collect());
    };
    let invalid = |token: &str, id| {
        let reply = list(token, id);
        reply.check(401);
        assert!(
            reply
                .header("WWW-Authenticate")
                .unwrap()
                .contains("invalid_token")
        );
    };
    let call = |token: &str, id, name: &str, args: &Value| {
        let params = json!({"name":name, "arguments":{"args":args,"view":"whole"}});
        let reply = post_mcp(token, &current_msg(id, "tools/call", params));
        reply.check(200);
        reply
    };
    let (access, refresh, connection) = client.mint(verifier, "e2e-state-1", ConsentCode);
    projection(&access, 1, &["notes_create", "notes_list", "reply_more"]);
    let create_args = with(
        &note(
            "observation",
            "OAuthRemoteNote",
            "Written via OAuth 2.1 remote connector",
            &[],
        ),
        json!({"source":"Observed"}),
    );
    let created = call(&access, 2, "notes_create", &create_args);
    assert_eq!(created.json()["result"]["isError"], false);
    assert!(
        call(&access, 3, "notes_list", &json!({}))
            .body
            .contains("OAuthRemoteNote")
    );

    let (next, renewed) = client.renewed(&refresh);
    invalid(&access, 4);
    list(&next, 5).check(200);

    // One retry is allowed within the grace window. It supersedes the first rotation.
    let (retry, rotated) = client.renewed(&refresh);
    assert!(retry != next && retry != access);
    assert!(rotated != renewed && rotated != refresh);
    invalid(&next, 6);
    list(&retry, 60).check(200);
    let update = json!({"connection":connection,"projects":[project],"length":"90d"});
    assert!(home.owner("mcp.oauth.update", update).is_null());
    list(&retry, 600).check(200);
    let replay = client.refresh(&refresh);
    replay.check(400);
    assert_eq!(replay.json()["error"], "invalid_grant");
    invalid(&retry, 61);

    let (access, _, _) = client.mint(
        "e2e-verifier-three-with-plenty-of-unreserved-chars-01234567",
        "e2e-state-3",
        CheckIn,
    );
    list(&access, 7).check(200);
    post_form(addr, "/oauth/revoke", &form_encode(&[("token", &access)])).check(200);
    invalid(&access, 8);

    let (access, refresh, connection) = client.mint(
        "e2e-verifier-revoke-with-plenty-of-unreserved-chars-012345",
        "vault-revoke",
        CheckIn,
    );
    list(&access, 55).check(200);
    assert!(
        home.owner("mcp.oauth.revoke", json!({"connection":connection}))
            .is_null()
    );
    invalid(&access, 55);
    client.refresh(&refresh).check(400);

    let (signed_out, refresh, old_id) = client.mint(verifier, "sign-out", CheckIn);
    list(&signed_out, 55).check(200);
    assert!(
        home.owner("mcp.oauth.rotate", json!({"connection":old_id}))
            .is_null()
    );
    let vault_row = |id: &Value| {
        let after = home.owner("mcp.oauth.list", Value::Null);
        let row = after["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["connection"] == *id)
            .unwrap();
        assert_eq!(row["projects"], json!([project]));
        row.clone()
    };
    let row = vault_row(&old_id);
    assert_eq!(row["state"], "signed_out");
    assert_eq!(row["length"], "30d");
    invalid(&signed_out, 55);
    client.refresh(&refresh).check(400);

    let (access, refresh, new_id) = client.mint(
        "e2e-verifier-four-with-plenty-of-unreserved-chars-012345678",
        "e2e-state-4",
        CheckIn,
    );
    assert_ne!(old_id, new_id);
    invalid(&signed_out, 55);
    home.take_back(&create_grant);
    let denied = call(&access, 9, "notes_create", &create_args);
    assert_eq!(denied.json()["result"]["isError"], true);
    assert!(denied.body.contains("grant.missing_power"));
    command_json(home.run(["mcp-books", "revoke", "--subject", "alice"]));
    invalid(&access, 10);
    let after = client.refresh(&refresh);
    after.check(400);
    assert_eq!(after.json()["error"], "invalid_grant");

    let (mut access, mut refresh, connection) = client.mint(
        "e2e-verifier-five-with-plenty-of-unreserved-chars-012345678",
        "e2e-state-5",
        CheckIn,
    );
    list(&access, 11).check(200);
    let connections = || cli(&["connection", "list"]);
    let set_length = |id: &str, length: &str| {
        oauth(&["connection", "set-length", "--id", id, "--length", length])
    };
    let listed = connections();
    client.no_secrets(&listed.to_string());
    let family = only_active_family(&listed);
    let rows = listed["connections"].as_array().unwrap();
    assert!(rows.len() >= 6);
    for dead in rows.iter().filter(|r| r["revoked"] == true) {
        assert!(
            !set_length(dead["family_id"].as_str().unwrap(), "7d")
                .status
                .success()
        );
    }

    // Both the vault and the CLI must retain each change across the next refresh.
    for length in ["7d", "until_revoked"] {
        let updated = command_json(set_length(family, length));
        assert_eq!(updated["session_length"], length);
        let row = vault_row(&connection);
        assert_eq!(row["length"], length);
        (access, refresh) = client.renewed(&refresh);
        let refreshed = connections();
        let after = refreshed["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["family_id"] == family)
            .unwrap();
        assert_eq!(after["session_length"], length);
        if length == "7d" {
            assert!(updated["expires_at"].is_u64());
        } else {
            for source in [&updated, &row, after] {
                assert!(source["expires_at"].is_null());
            }
        }
    }
    assert_eq!(
        cli(&["connection", "revoke", "--id", family])["revoked"],
        true
    );
    invalid(&access, 12);
    assert!(!set_length(family, "7d").status.success());

    let (access, _, connection) = client.mint(
        "e2e-verifier-six-with-plenty-of-unreserved-chars-0123456789",
        "e2e-state-6",
        CheckIn,
    );
    list(&access, 13).check(200);
    let listed = connections();
    let family = only_active_family(&listed);
    assert!(
        home.owner("mcp.oauth.revoke", json!({"connection":connection}))
            .is_null()
    );
    assert!(!set_length(family, "7d").status.success());

    let remove_seat = || cli(&["seat", "remove", "--subject", "alice"]);
    remove_seat();
    let options = [
        "--tools",
        "notes.list",
        "--reply-budget",
        "8000",
        "--reply-view",
        "model",
    ];
    let changed = command_json(add("alice", &alice.folder, &options));
    assert_eq!(changed["tools"], json!(["notes.list"]));
    assert_eq!(changed["reply_budget"], 8000);
    assert_eq!(changed["reply_view"], "model");

    let (access, _, _) = client.mint(
        "e2e-verifier-seven-with-plenty-of-unreserved-chars-01234567",
        "e2e-state-7",
        CheckIn,
    );
    projection(&access, 130, &["notes_list", "reply_more"]);
    let clients = cli(&["client", "list"]);
    client.no_secrets(&clients.to_string());
    assert!(
        clients["clients"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["client_id"] == client.id)
    );
    let removed = cli(&["client", "remove", "--client-id", &client.id]);
    assert_eq!(removed["client_id"], client.id);
    assert_eq!(removed["removed_registration"], true);
    assert!(removed["revoked_connections"].as_u64().unwrap() >= 1);
    invalid(&access, 14);
    assert_eq!(cli(&["client", "list"])["clients"], json!([]));

    let mut scanned = 0;
    for entry in fs::read_dir(&keys_dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if name == "mcp-books.json" || (name.starts_with("mcp-oauth-") && name.ends_with(".json")) {
            scanned += 1;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{name}");
            client.no_secrets(&fs::read_to_string(&path).unwrap());
        }
    }
    assert_eq!(scanned, 4, "books and three OAuth files");
    assert_eq!(remove_seat()["removed"], "alice");
    assert_eq!(cli(&["seat", "list"])["seats"], json!({}));
}
