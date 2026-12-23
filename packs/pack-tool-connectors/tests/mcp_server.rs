//! A server of the pin `2026-07-28` is called only through the registration that verified it; one of `2025-06-18` is
//! sent the same bytes as ever; and what a server says of its failure reaches nobody.

#[path = "tools/harness.rs"]
mod harness;
#[path = "tools/mcp_service.rs"]
mod mcp_service;

use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use harness::*;
use mcp_service::*;
use pack_tool_connectors::forms::mcp::McpStatus;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{body, declaration, verbs, words};
use proofs_host::{Route, Service, Steered, Steps};
use serde_json::json;

const PURPOSES: [Name; 3] = [verbs::REGISTER, verbs::REFRESH, verbs::CALL_READ];
const STATUS: Name = Name::new("tools.mcp.status");

/// A row of a server of this pin with no verified registration beside it, as an earlier build left one: every act that
/// would use it is refused, and nothing leaves.
#[test]
fn unverified_legacy_july_row_never_grandfathered_and_makes_zero_requests() {
    let mcp = Mcp::start();
    let steps = Steps::default();
    let slate = pack_grant_slate::declaration();
    let build = Build::default()
        .with_pack(slate.clone(), pack_grant_slate::body())
        .with_pack(declaration(), Steered::new(body(), steps.clone()))
        .reaching(HOST, &mcp.service);
    let mut vault = Vault::open(build);
    vault.install(&slate);
    vault.install(&declaration());
    let args = registration(&mut vault, PIN, &PURPOSES);
    let registered = admitted(&mut vault, &args);
    attest(&mut vault, &registered);
    let server = registered.server;
    let fetch = tool(&mut vault, server, "fetch_note");

    steps.next(verbs::DISABLE, move |call| {
        let kind = Name::new("tools.mcp.server");
        let rows = call.view.scan(&kind, &server.to_stored());
        let gone = rows.into_iter().fold(Batch::new(), |batch, (key, row)| {
            let key = RowKey::new(kind.clone(), key);
            batch
                .expect(key.clone(), Expected::Version(row.version()))
                .delete(key)
        });
        Ok(core_pack_api::Answer {
            batch: gone,
            ..Default::default()
        })
    });
    done(
        vault.owner_answer(verbs::DISABLE, &ServerRef { server }, home()),
        &verbs::DISABLE,
    );
    let before = mcp.service.seen().len();
    let refresh = RefreshArgs {
        server,
        document: Vec::new(),
    };
    let attested = AttestArgs {
        server,
        declaration_hash: registered.declaration_hash,
    };
    let call = call_args(server, &fetch, false);
    for answer in [
        vault.owner_answer(verbs::CALL_READ, &call, home()),
        vault.owner_answer(verbs::REFRESH, &refresh, home()),
        vault.owner_answer(verbs::ATTEST, &attested, home()),
    ] {
        assert_eq!(
            refused(answer).word.as_str(),
            "tools.mcp.registration_required"
        );
    }
    let status: McpStatus = vault.owner(STATUS, &ServerRef { server }, home());
    assert!(!status.verified && !status.held);
    assert_eq!(mcp.service.seen().len(), before);
}

/// The bodies, headers and answers of the older pin, to the byte: two pages of a list and one call.
#[test]
fn legacy_2025_06_18_wire_bytes_headers_and_return_path_are_byte_identical() {
    let service = Service::start(vec![Route::new("POST", "/api", |seen| {
        let request = rpc(seen);
        let tool = json!({"name": "fetch", "description": "Reads one note.", "annotations": {"readOnlyHint": true},
            "inputSchema": {"type": "object", "properties": {"team": {"type": "string", "x-mcp-header": "X-Team"},
                "q": {"type": "string"}}}});
        json_answer(&result(
            &request,
            match request["method"].as_str() {
                Some("tools/call") => {
                    json!({"content": [{"type": "text", "text": "a note"}], "structuredContent": {"n": 1}})
                }
                _ if request["params"]["cursor"] == "p2" => json!({"tools": []}),
                _ => json!({"tools": [tool], "nextCursor": "p2"}),
            },
        ))
    })]);
    let mut vault = open(&service);
    let args = registration(&mut vault, "2025-06-18", &PURPOSES);
    let registered = admitted(&mut vault, &args);
    attest(&mut vault, &registered);
    let fetch = tool(&mut vault, registered.server, "fetch");
    let call = CallArgs {
        arguments: r#"{"team":"alpha","q":"hi"}"#.into(),
        ..call_args(registered.server, &fetch, false)
    };
    let reply: CallReply = vault.owner(verbs::CALL_READ, &call, home());
    assert!(reply.content.contains("a note") && !reply.is_error);
    assert_eq!(reply.structured_content.as_deref(), Some(r#"{"n":1}"#));

    let seen = service.seen();
    let bodies: Vec<_> = seen
        .iter()
        .map(|seen| std::str::from_utf8(&seen.body).unwrap())
        .collect();
    assert_eq!(
        bodies,
        [
            r#"{"id":1,"jsonrpc":"2.0","method":"tools/list","params":{}}"#,
            r#"{"id":2,"jsonrpc":"2.0","method":"tools/list","params":{"cursor":"p2"}}"#,
            r#"{"id":1,"jsonrpc":"2.0","method":"tools/call","params":{"arguments":{"q":"hi"},"name":"fetch"}}"#,
        ]
    );
    let names: Vec<_> = seen[2]
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let head = [
        "Host",
        "Content-Length",
        "Connection",
        "Idempotency-Key",
        "content-type",
        "accept",
    ];
    let own = ["mcp-protocol-version", "x-team", "authorization"];
    assert_eq!(names, [&head[..], &own].concat());
    for (name, value) in [
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", "2025-06-18"),
        ("x-team", "alpha"),
        ("authorization", "Bearer stand-in-token-0001"),
    ] {
        assert_eq!(seen[2].header(name), Some(value));
    }
}

/// The Owner's `list_pages` binds a server of the older pin too: the page past it is not asked for.
#[test]
fn a_listing_of_the_older_pin_is_refused_past_the_pages_its_owner_allows() {
    let service = Service::start(vec![Route::new("POST", "/api", |seen| {
        let page = json!({"tools": [], "nextCursor": "p2"});
        json_answer(&result(&rpc(seen), page))
    })]);
    let mut vault = open(&service);
    let args = registration(&mut vault, "2025-06-18", &PURPOSES);
    let one_page = Value::Map([("list_pages".to_owned(), Value::Int(1))].into());
    set_key(&mut vault, Name::new("tools.mcp.bounds"), one_page);
    let refusal = refused(vault.owner_answer(verbs::REGISTER, &args, home()));
    assert_eq!(refusal.word, words::LISTING_REFUSED);
    assert!(refusal.why.contains("tools.mcp.bounds"), "{refusal}");
    assert_eq!(service.seen().len(), 1);
}

/// A failure the server words itself is told as an unreadable reply, without its words, and is no drift of its pin.
#[test]
fn remote_failure_text_never_leaks_and_never_drifts() {
    let mcp = Mcp::start();
    let mut vault = open(&mcp.service);
    let server = mcp_in_force(&mut vault, &PURPOSES);
    let fetch = tool(&mut vault, server, "fetch_note");
    let errors = [-32600, -32601, -32602, -32603].map(Some);
    for code in errors.into_iter().chain([None]) {
        mcp.next(move |request| match code {
            Some(code) => json_answer(&json!({"jsonrpc": "2.0", "id": request["id"],
                "error": {"code": code, "message": "MARKER"}})),
            None => answer(500, "text/plain", "MARKER"),
        });
        let call = CallArgs {
            arguments: "{}".into(),
            ..call_args(server, &fetch, false)
        };
        let refusal = refused(vault.owner_answer(verbs::CALL_READ, &call, home()));
        assert_eq!(refusal.word, words::REPLY_UNREADABLE);
        assert!(!refusal.why.contains("MARKER"));
        let status: McpStatus = vault.owner(STATUS, &ServerRef { server }, home());
        assert!(status.verified && !status.held);
    }
}
