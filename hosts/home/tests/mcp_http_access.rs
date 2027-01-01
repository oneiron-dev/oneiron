//! Exercise access with the same issuer-qualified seats in process and over TCP.
use crate::mcp_wire::current_msg;
use host_mcp::http::{Access, Request, Resource, Seat, Token, handle};
use host_mcp::{Replies, Server};
use host_node::forms::Forms;
use proofs_host::mcp::page;
use proofs_host::program::{Home, note, with, world};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub(super) const ISSUER: &str = "https://issuer.example.test";
pub(super) const NOW: u64 = 1_765_000_000;
const HOST: &str = "mcp.example.test";

pub(super) type Seats = BTreeMap<(String, String, String), Seat>;

#[derive(Default)]
pub(super) struct Books {
    tokens: BTreeMap<(String, String), Token>,
    lookups: usize,
    seat_calls: usize,
}

impl Books {
    pub(super) fn clear_counts(&mut self) {
        self.lookups = 0;
        self.seat_calls = 0;
    }

    pub(super) fn no_admission(&self) {
        assert_eq!((self.lookups, self.seat_calls), (0, 0));
    }

    pub(super) fn revoke(&mut self, bearer: &str, revoked: bool) {
        self.tokens
            .get_mut(&(ISSUER.into(), bearer.into()))
            .unwrap()
            .revoked = revoked;
    }
}

#[derive(Default)]
pub(super) struct Registry {
    pub(super) seats: Seats,
    pub(super) books: Arc<Mutex<Books>>,
}

impl Access for Registry {
    fn lookup(&mut self, issuer: &str, bearer: &str) -> Option<Token> {
        let mut books = self.books.lock().unwrap();
        books.lookups += 1;
        books.tokens.get(&(issuer.into(), bearer.into())).cloned()
    }
    fn seat(&mut self, issuer: &str, subject: &str, scope: &str) -> Option<&Seat> {
        self.books.lock().unwrap().seat_calls += 1;
        self.seats
            .get(&(issuer.into(), subject.into(), scope.into()))
    }
}

impl Registry {
    pub(super) fn issue(
        &mut self,
        resource: &Resource,
        subject: &str,
        bearer: &str,
        server: Server,
        replies: Replies,
    ) {
        let issuer = &resource.issuer;
        let scope = &resource.scope;
        let seat = Seat {
            issuer: issuer.clone(),
            subject: subject.into(),
            scope: scope.clone(),
            server,
            replies,
        };
        self.seats
            .insert((issuer.clone(), subject.into(), scope.clone()), seat);
        let token = Token {
            issuer: issuer.clone(),
            subject: subject.into(),
            audience: resource.endpoint.clone(),
            scopes: vec![scope.clone()],
            expires_at: NOW + 600,
            active: true,
            revoked: false,
        };
        self.books
            .lock()
            .unwrap()
            .tokens
            .insert((issuer.clone(), bearer.into()), token);
    }

    #[track_caller]
    fn send(
        &mut self,
        scope: &str,
        bearer: Option<&str>,
        method: &str,
        params: Value,
        status: u16,
    ) -> Value {
        let body = current_msg(1, method, params);
        let auth = bearer.map(|token| format!("Bearer {token}"));
        let mut headers = vec![
            ("Host", HOST),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
        ];
        headers.extend(auth.as_deref().map(|line| ("Authorization", line)));
        let request = Request {
            method: "POST",
            target: "/mcp",
            headers: &headers,
            body: &body,
        };
        let reply = handle(&resource(scope), request, NOW, self);
        assert_eq!(reply.status, status, "{}", reply.body);
        if let Some(token) = bearer {
            assert!(!format!("{:?}{}", reply.headers, reply.body).contains(token));
        }
        serde_json::from_str(&reply.body).unwrap()
    }
}

fn resource(scope: &str) -> Resource {
    Resource {
        endpoint: format!("https://{HOST}/mcp"),
        metadata_url: format!("https://{HOST}/.well-known/oauth-protected-resource"),
        origins: vec![],
        issuer: ISSUER.into(),
        scope: scope.into(),
    }
}

#[test]
fn anonymous_has_no_seat() {
    let mut registry = Registry::default();
    let found = registry.send("read", None, "server/discover", json!({}), 200);
    assert_eq!(found["result"]["resultType"], "complete");
    for method in ["tools/list", "events/list"] {
        registry.send("read", None, method, json!({}), 401);
    }
    registry.books.lock().unwrap().no_admission();
}

#[test]
fn bearer_resolves_only_its_current_scope() {
    let home = Home::with(&["notes"]);
    let elsewhere = world();
    let nowhere = world();
    let cedar = home.note("observation", "Cedar", &"cedar ".repeat(400), &[]);
    let mut registry = Registry::default();
    let alice = ("read", "alice-read");
    let bob = ("write", "bob-write");
    for (name, (scope, bearer), powers) in [
        ("alice", alice, &["memory.read"][..]),
        ("bob", bob, &["memory.read", "notes.create"]),
    ] {
        let seat = home.seat(name);
        home.give(seat.holder(), powers);
        home.give_at(&elsewhere, seat.holder(), powers, json!("Ordinary"));
        std::fs::write(seat.folder.join("start-map"), "a local map").unwrap();
        let server = Server {
            door: home.seats.clone(),
            key: Some(seat.key()),
            folder: Some(seat.folder),
            place: Some(home.place.to_string()),
            forms: Forms::walked(&[]),
        };
        registry.issue(&resource(scope), name, bearer, server, Replies::new(900));
    }
    registry.send("read", Some(bob.1), "tools/list", json!({}), 403);
    let books = registry.books.clone();
    let mut call = |(scope, bearer), name: &str, arguments: Value, status| {
        let params = json!({"name":name,"arguments":arguments});
        registry.send(scope, Some(bearer), "tools/call", params, status)["result"].take()
    };
    let fresh = |name| {
        let note = note("observation", name, "A note of more than a word", &[]);
        json!({"args":with(&note,json!({"source":"Observed"}))})
    };
    let create = "notes_create";
    let as_bob = with(&fresh("alice"), json!({"as":{"key":home.file("bob")}}));
    let refused = call(alice, create, as_bob, 200);
    assert!(
        refused.to_string().contains("grant.missing_power"),
        "{refused}"
    );
    assert_eq!(call(bob, create, fresh("bob"), 200)["isError"], false);

    // Another world is outside the binding even when both keys have a grant there.
    let at = |name, place: &Value| with(&fresh(name), json!({"place":place}));
    let malformed = with(&home.place, json!({"extra":true}));
    for place in [&elsewhere, &malformed, &nowhere] {
        call(bob, create, at("bob", place), 403);
    }
    call(alice, create, at("alice", &elsewhere), 403);
    call(alice, "notes_list", json!({"args":{},"place":nowhere}), 403);
    call(alice, "start_map", json!({}), 403);
    let inside = with(&home.place, json!({"facet":{"One":nowhere["world"]}}));
    for _ in 0..2 {
        assert_eq!(call(bob, create, at("bob", &inside), 200)["isError"], false);
    }

    let args = json!({"args":{"document":{"entity":cedar["note"]}}});
    let long = call(alice, "memory_read_document_at", args, 200);
    let more = json!({"cursor":page(&long).0.unwrap()});
    assert_eq!(call(bob, "reply_more", more.clone(), 200)["isError"], true);
    let next = call(alice, "reply_more", more, 200);
    assert_eq!(next["isError"], false);
    let live = json!({"cursor":page(&next).0.unwrap()});
    books.lock().unwrap().revoke(alice.1, true);
    call(alice, "reply_more", live, 401);
}
