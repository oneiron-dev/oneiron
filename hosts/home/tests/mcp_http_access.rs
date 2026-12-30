//! The HTTP boundary of the MCP server before a real vault: a bearer resolves, at every request, to the one keyed
//! seat of its issuer, subject and scope, and the Gate judges that seat's calls. (Each header and token fault alone
//! is proved in host-mcp.)
use host_mcp::http::{Access, Request, Resource, Seat, Token, handle};
use host_mcp::{Replies, Server};
use host_node::forms::Forms;
use proofs_host::mcp::{page, revision};
use proofs_host::program::{Home, note, with, world};
use serde_json::{Value, json};

const ISSUER: &str = "https://issuer.example.test";
const HOST: &str = "mcp.example.test";
const NOW: u64 = 1_760_000_000;

/// The host's own books: a bearer is `<subject>-<scope>`, and each lookup is counted.
struct Books {
    seats: Vec<Seat>,
    revoked: Vec<String>,
    asked: usize,
}

impl Access for Books {
    fn lookup(&mut self, issuer: &str, bearer: &str) -> Option<Token> {
        self.asked += 1;
        let (subject, scope) = bearer.split_once('-')?;
        Some(Token {
            issuer: issuer.to_string(),
            subject: subject.to_string(),
            audience: format!("https://{HOST}/mcp"),
            scopes: vec![scope.to_string()],
            expires_at: NOW + 600,
            active: true,
            revoked: self.revoked.iter().any(|gone| gone == bearer),
        })
    }

    fn seat(&mut self, issuer: &str, subject: &str, scope: &str) -> Option<&Seat> {
        assert_eq!(issuer, ISSUER);
        self.seats
            .iter()
            .find(|seat| seat.subject == subject && seat.scope == scope)
    }
}

/// One request to the resource that asks for `scope`: its status and body.
fn send(
    books: &mut Books,
    scope: &str,
    bearer: Option<&str>,
    method: &str,
    params: Value,
) -> (u16, Value) {
    let resource = Resource {
        endpoint: format!("https://{HOST}/mcp"),
        metadata_url: format!("https://{HOST}/.well-known/oauth-protected-resource"),
        issuer: ISSUER.to_string(),
        scope: scope.to_string(),
        origins: vec![],
    };
    let params = with(&params, json!({"_meta": revision(json!({}))}));
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let bearer_line = bearer.map(|bearer| format!("Bearer {bearer}"));
    let mut headers = vec![
        ("Host", HOST),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    headers.extend(bearer_line.as_deref().map(|line| ("Authorization", line)));
    let request = Request {
        method: "POST",
        target: "/mcp",
        headers: &headers,
        body: &body,
    };
    let response = handle(&resource, request, NOW, books);
    if let Some(bearer) = bearer {
        assert!(!format!("{:?}{}", response.headers, response.body).contains(bearer));
    }
    (
        response.status,
        serde_json::from_str(&response.body).unwrap(),
    )
}

fn call(tool: &str, arguments: Value) -> Value {
    json!({"name": tool, "arguments": arguments})
}

/// Who shows no bearer learns what the server is, and nothing asks for a seat.
#[test]
fn anonymous_has_no_seat() {
    let mut books = Books {
        seats: vec![],
        revoked: vec![],
        asked: 0,
    };
    let (status, found) = send(&mut books, "read", None, "server/discover", json!({}));
    assert_eq!(
        (status, &found["result"]["resultType"]),
        (200, &json!("complete"))
    );
    for method in ["tools/list", "events/list"] {
        assert_eq!(send(&mut books, "read", None, method, json!({})).0, 401);
    }
    assert_eq!(books.asked, 0);
}

#[test]
fn bearer_resolves_only_its_current_scope() {
    let home = Home::with(&["notes"]);
    let elsewhere = world();
    let nowhere = world();
    let cedar = home.note("observation", "Cedar", &"cedar ".repeat(400), &[]);
    let mut books = Books {
        seats: vec![],
        revoked: vec![],
        asked: 0,
    };
    for (name, scope, powers) in [
        ("alice", "read", &["memory.read"][..]),
        ("bob", "write", &["memory.read", "notes.create"]),
    ] {
        let seat = home.seat(name);
        home.give(seat.holder(), powers);
        home.give_at(&elsewhere, seat.holder(), powers, json!("Ordinary"));
        let server = Server {
            door: home.seats.clone(),
            key: Some(seat.key()),
            folder: Some(seat.folder.clone()),
            place: Some(home.place.to_string()),
            forms: Forms::walked(&[]),
        };
        std::fs::write(seat.folder.join("start-map"), "a local map").unwrap();
        books.seats.push(Seat {
            issuer: ISSUER.into(),
            subject: name.into(),
            scope: scope.into(),
            server,
            replies: Replies::new(900),
        });
    }
    let (alice, bob) = (Some("alice-read"), Some("bob-write"));
    let fresh = |by: &str| {
        let words = with(
            &note("observation", by, "A note of more than a word", &[]),
            json!({"source": "Observed"}),
        );
        call("notes_create", json!({ "args": words }))
    };

    // Each acts by its own Grant alone, whatever the body says of a key, and only within the seat's bound place
    // (a contained sub-place where its key holds a Grant is admitted; another world is never admitted).
    let mut as_bob = fresh("alice");
    as_bob["arguments"]["as"] = json!({"key": home.file("bob")});
    let (status, refused) = send(&mut books, "read", alice, "tools/call", as_bob);
    assert_eq!(status, 200);
    assert!(
        refused.to_string().contains("grant.missing_power"),
        "{refused}"
    );
    let (_, made) = send(&mut books, "write", bob, "tools/call", fresh("bob"));
    assert_eq!(made["result"]["isError"], false, "{made}");
    let mut away = fresh("bob");
    // C-1 bound-place containment: another world (e.g. Owner Home / Other World) is NEVER admitted, even when the
    // seat's key holds a Grant there, and yields 403 (eliminating the cross-world grant-existence oracle, H-5).
    away["arguments"]["place"] = elsewhere.clone();
    assert_eq!(send(&mut books, "write", bob, "tools/call", away).0, 403);
    let mut alice_away = fresh("alice");
    alice_away["arguments"]["place"] = elsewhere;
    assert_eq!(
        send(&mut books, "read", alice, "tools/call", alice_away).0,
        403
    );
    // Narrowing inside the seat's bound place is admitted when the key holds a Grant there, and cached within TTL.
    let mut inside = home.place.clone();
    inside["facet"] = json!({"One": nowhere["world"].clone()});
    let mut sub_call = fresh("bob");
    sub_call["arguments"]["place"] = inside;
    let (status, made_sub) = send(&mut books, "write", bob, "tools/call", sub_call.clone());
    assert_eq!(status, 200, "{made_sub}");
    assert_eq!(made_sub["result"]["isError"], false, "{made_sub}");
    let (status, again) = send(&mut books, "write", bob, "tools/call", sub_call);
    assert_eq!(
        (status, &again["result"]["isError"]),
        (200, &json!(false)),
        "{again}"
    );
    // Malformed place objects (unknown extra keys) and ungranted places are denied 403 before touching the Gate.
    let mut malformed = home.place.clone();
    malformed["extra"] = json!(true);
    let mut bad_place = fresh("bob");
    bad_place["arguments"]["place"] = malformed;
    assert_eq!(
        send(&mut books, "write", bob, "tools/call", bad_place).0,
        403
    );
    let mut nothing_there = fresh("bob");
    nothing_there["arguments"]["place"] = nowhere.clone();
    assert_eq!(
        send(&mut books, "write", bob, "tools/call", nothing_there).0,
        403
    );
    let nothing_read = call("notes_list", json!({"args": {}, "place": nowhere}));
    assert_eq!(
        send(&mut books, "read", alice, "tools/call", nothing_read).0,
        403
    );
    assert_eq!(
        send(
            &mut books,
            "read",
            alice,
            "tools/call",
            call("start_map", json!({}))
        )
        .0,
        403
    );
    assert_eq!(
        send(&mut books, "read", bob, "tools/list", json!({})).0,
        403,
        "another scope"
    );

    // A long reply goes on for its reader, for nobody else, and no longer once the token is revoked.
    let read = json!({"document": {"entity": cedar["note"]}});
    let read = call("memory_read_document_at", json!({ "args": read }));
    let (_, long) = send(&mut books, "read", alice, "tools/call", read);
    let more = |cursor: Option<String>| call("reply_more", json!({"cursor": cursor.unwrap()}));
    let (cursor, _) = page(&long["result"]);
    let (_, stolen) = send(&mut books, "write", bob, "tools/call", more(cursor.clone()));
    assert_eq!(stolen["result"]["isError"], true);
    let (_, next) = send(
        &mut books,
        "read",
        alice,
        "tools/call",
        more(cursor.clone()),
    );
    assert_eq!(next["result"]["isError"], false);
    books.revoked.push("alice-read".into());
    assert_eq!(
        send(&mut books, "read", alice, "tools/call", more(cursor)).0,
        401
    );
}
