//! Secret filtering must cover both the bytes fed to a reader and what it decodes.
use super::*;
use crate::Ports;
use crate::open::{OpenArgs, Start, StoreAt};
use core_base::Purpose;
use core_base::register::Name;
use core_pack_api::outside::named::Finished;
use core_rows::scope::{Moment, Place};
use core_secret::broker::{
    Binding, Destination, OutsideRequest, Placement, RequestTable, UseAsk, admit_use, place_renewed,
};
use core_secret::custody::{PutAsk, PutBy, put};
use core_secret::{Keystore, SecretValue};

const KEPT: &[u8] = b"stand-in-stable-00123";
const RENEWED: &[u8] = b"temporary-example-3456";
const OTHER: &[u8] = b"vault-only-678900";

fn secrets() -> (Gate, PlacedRequest) {
    let id = Id::of(Purpose::new("test.live"), &[b"example"]);
    let dest = |host: &str| Destination {
        host: host.into(),
        subdomains: false,
    };
    let binding = Binding {
        account: id,
        destination: dest("api.example"),
        purpose: Name::new("example.read"),
    };
    let mut keystore = Keystore::in_memory();
    let mut keep = |bytes: &[u8], placement| {
        put(
            &mut keystore,
            SecretValue::new(bytes.to_vec()),
            PutAsk {
                place: Place::whole_world(id),
                bindings: vec![binding.clone()],
                placement,
                paid: false,
                by: PutBy::Owner(id),
                now: Moment(1),
            },
        )
        .unwrap()
        .record
    };
    keep(OTHER, Placement::BearerHeader);
    let login = keep(
        KEPT,
        Placement::BearerRenewed {
            issuer: dest("auth.example"),
            path: "/token".into(),
        },
    );
    let ask = UseAsk {
        granted: Some(binding),
        request: OutsideRequest {
            host: "api.example".into(),
            method: "GET".into(),
            path: "/text".into(),
        },
        hold: None,
    };
    let use_it = admit_use(&login, ask, &RequestTable::default()).unwrap();
    let placed = place_renewed(&keystore, &login, use_it, RENEWED).unwrap();
    let gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore,
        compiled: vec![],
        bodies: vec![],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Kite".into(),
        times: Times {
            recording: Moment(10),
            authority: Moment(10),
        },
    })
    .unwrap();
    (gate, placed)
}

#[test]
fn wire_releases_before_end_but_never_a_joined_value_or_a_sensitive_header() {
    let (gate, placed) = secrets();
    let checks = Checks {
        gate: &gate,
        placed: Some(&placed),
        access: &|| true,
    };
    for secret in [KEPT, RENEWED, OTHER] {
        let headers = checks.headers(&[
            ("sEt-CooKie".into(), "private".into()),
            ("Content-Type".into(), "text/plain".into()),
            (
                "location".into(),
                String::from_utf8(secret.to_vec()).unwrap(),
            ),
        ]);
        assert_eq!(headers, [("content-type".into(), "text/plain".into())]);
        for edge in 1..secret.len() {
            let mut wire = Wire::default();
            let early = wire
                .feed(
                    checks.prefix(),
                    &[&b"Hi!"[..], &secret[..edge]].concat(),
                    false,
                )
                .unwrap();
            assert_eq!(early, b"Hi!");
            let next = wire
                .feed(checks.prefix(), &secret[edge..], false)
                .unwrap()
                .to_vec();
            let last = wire.feed(checks.prefix(), b"", true).unwrap();
            let shown = [next.as_slice(), last].concat();
            assert!(!shown.windows(secret.len()).any(|part| part == secret));
        }
    }
}

#[test]
fn encoded_events_and_decoded_content_have_separate_safe_boundaries() {
    let (gate, placed) = secrets();
    let checks = Checks {
        gate: &gate,
        placed: Some(&placed),
        access: &|| true,
    };
    for secret in [KEPT, RENEWED, OTHER] {
        for encoded in [true, false] {
            let queue = Receiver(Arc::default());
            let mut preview = Preview {
                inbox: Arc::downgrade(&queue.0),
                ..Preview::default()
            };
            let piece = |bytes: &[u8]| {
                if encoded {
                    Piece {
                        event: bytes.to_vec(),
                        content: "ok!".into(),
                    }
                } else {
                    Piece {
                        event: b"opaque!".to_vec(),
                        content: String::from_utf8(bytes.to_vec()).unwrap(),
                    }
                }
            };
            preview
                .publish(&checks, vec![piece(&secret[..8])], false)
                .unwrap();
            assert!(queue.drain().is_empty());
            assert!(
                preview
                    .publish(&checks, vec![piece(&secret[8..])], true)
                    .is_err()
            );
            assert!(queue.drain().is_empty());
        }
    }
}

struct Final(Vec<u8>);
impl Reader for Final {
    fn head(&mut self, _: u16, _: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        Ok(vec![])
    }
    fn body(&mut self, _: &[u8]) -> Result<Vec<Piece>, Refusal> {
        panic!("no body")
    }
    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        Ok((
            vec![],
            Finished {
                answer: self.0,
                ..Finished::default()
            },
        ))
    }
}

#[test]
fn a_reader_cannot_reintroduce_a_secret_in_the_finished_answer() {
    let (gate, placed) = secrets();
    let checks = Checks {
        gate: &gate,
        placed: Some(&placed),
        access: &|| true,
    };
    for secret in [KEPT, RENEWED, OTHER] {
        let mut reply = Reply {
            reader: Some(Box::new(Final(secret.to_vec()))),
            headed: true,
            wire: Wire::default(),
            preview: Preview::default(),
        };
        assert!(reply.accept(&checks, Event::End(End::Answered)).is_err());
    }
}
