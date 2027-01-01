//! Issuer-qualified seats for the loopback HTTP tests.
use host_mcp::http::{Access, Resource, Seat, Token};
use host_mcp::{Replies, Server};
use proofs_host::program::{note, with};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub(super) const ISSUER: &str = "https://issuer.example.test";
pub(super) const NOW: u64 = 1_765_000_000;

pub(super) type Seats = BTreeMap<(String, String, String), Seat>;

pub(super) fn seat_note_args(title: &str, text: &str) -> Value {
    with(
        &note("observation", title, text, &[]),
        json!({"source": "Observed"}),
    )
}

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
}
