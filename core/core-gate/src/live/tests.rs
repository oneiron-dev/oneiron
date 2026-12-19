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
            let mut preview = Preview::new(Arc::downgrade(&queue.0));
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

fn contains_slice(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|part| part == needle)
}

fn keep_in_keystore(keystore: &mut Keystore, bytes: &[u8]) {
    let id = Id::of(Purpose::new("test.live.extra"), &[bytes]);
    let binding = Binding {
        account: id,
        destination: Destination {
            host: "api.example".into(),
            subdomains: false,
        },
        purpose: Name::new("example.read"),
    };
    put(
        keystore,
        SecretValue::new(bytes.to_vec()),
        PutAsk {
            place: Place::whole_world(id),
            bindings: vec![binding],
            placement: Placement::BearerHeader,
            paid: false,
            by: PutBy::Owner(id),
            now: Moment(2),
        },
    )
    .unwrap();
}

#[test]
fn overlapping_secrets_split_across_non_final_chunks_do_not_leak_surrounding_bytes() {
    const SHORT: &[u8] = b"token-alpha-0001";
    const LONG: &[u8] = b"prefix-token-alpha-0001-suffix";
    for renewed in [false, true] {
        let (mut gate, placed) = secrets();
        if renewed {
            gate.renewed.keep(
                (Id::of(Purpose::new("test.live.renewed"), &[b"short"]), 1),
                SHORT,
                None,
            );
            gate.renewed.keep(
                (Id::of(Purpose::new("test.live.renewed"), &[b"long"]), 1),
                LONG,
                None,
            );
        } else {
            keep_in_keystore(&mut gate.keystore, SHORT);
            keep_in_keystore(&mut gate.keystore, LONG);
        }
        let checks = Checks {
            gate: &gate,
            placed: Some(&placed),
            access: &|| true,
        };
        let mut wire = Wire::default();
        let early = wire
            .feed(checks.prefix(), b"Hi!prefix-token-alpha-0001", false)
            .unwrap()
            .to_vec();
        assert_eq!(early, b"Hi!");
        let next = wire
            .feed(checks.prefix(), b"-suffix!", false)
            .unwrap()
            .to_vec();
        let last = wire.feed(checks.prefix(), b"", true).unwrap().to_vec();
        let shown = [early.as_slice(), &next, &last].concat();
        assert!(shown.starts_with(b"Hi!"));
        assert!(shown.ends_with(b"!"));
        assert!(!contains_slice(&shown, b"prefix-"));
        assert!(!contains_slice(&shown, b"-suffix"));
        assert!(!contains_slice(&shown, SHORT));
        assert!(!contains_slice(&shown, LONG));

        let mut non_matching = Wire::default();
        let early = non_matching
            .feed(checks.prefix(), b"Hi!prefix-token-alpha-0001", false)
            .unwrap()
            .to_vec();
        assert_eq!(early, b"Hi!");
        let next = non_matching
            .feed(checks.prefix(), b"-other!", false)
            .unwrap()
            .to_vec();
        let last = non_matching
            .feed(checks.prefix(), b"", true)
            .unwrap()
            .to_vec();
        let shown = [early.as_slice(), &next, &last].concat();
        assert!(shown.starts_with(b"Hi!prefix-"));
        assert!(shown.ends_with(b"-other!"));
        assert!(!contains_slice(&shown, SHORT));
    }
}

struct Script(VecDeque<Vec<Event>>);
impl Job for Script {
    fn drain(&mut self) -> Vec<Event> {
        self.0.pop_front().expect("job drained after end")
    }
}

#[derive(Default)]
struct Echo(Vec<u8>);
impl Reader for Echo {
    fn head(&mut self, _: u16, _: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        Ok(vec![])
    }
    fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal> {
        self.0.extend_from_slice(chunk);
        Ok(vec![Piece {
            event: chunk.to_vec(),
            content: String::from_utf8(chunk.to_vec()).unwrap(),
        }])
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

fn stream_for(gate: &Gate, events: Vec<Vec<Event>>) -> (Stream, Receiver) {
    let receiver = Receiver(Arc::default());
    let stream = Stream(Some(Active {
        boot: gate.boot,
        sources: vec![],
        job: Box::new(Script(VecDeque::from(events))),
        placed: None,
        reply: Reply {
            reader: Some(Box::new(Echo::default())),
            headed: false,
            wire: Wire::default(),
            preview: Preview::new(Arc::downgrade(&receiver.0)),
        },
    }));
    (stream, receiver)
}

#[test]
fn new_secret_matching_trailing_byte_before_end_still_finishes_cleanly() {
    for renewed in [false, true] {
        let (mut gate, _) = secrets();
        let head = Event::Head {
            status: 200,
            headers: vec![],
        };
        let (mut stream, receiver) = stream_for(
            &gate,
            vec![
                vec![head.clone(), Event::Chunk(b"data: done".to_vec())],
                vec![Event::End(End::Answered)],
            ],
        );
        assert_eq!(pump(&gate, &mut stream, &|| true), None);
        assert_eq!(receiver.drain(), vec![b"data: done".to_vec()]);
        if renewed {
            gate.renewed.keep(
                (Id::of(Purpose::new("test.live.jwt"), &[b"jwt"]), 1),
                b"eyJ-new-secret",
                None,
            );
        } else {
            keep_in_keystore(&mut gate.keystore, b"eyJ-new-secret");
        }
        let outcome = pump(&gate, &mut stream, &|| true);
        assert!(
            matches!(outcome, Some(Outcome::Finished(ref done)) if done.answer == b"data: done"),
            "expected clean finish, got {outcome:?}"
        );
        assert_eq!(pump(&gate, &mut stream, &|| true), None);
    }

    let (mut gate, _) = secrets();
    let head = Event::Head {
        status: 200,
        headers: vec![],
    };
    let (mut benign, receiver) = stream_for(
        &gate,
        vec![
            vec![head.clone(), Event::Chunk(b"data: done".to_vec())],
            vec![Event::Chunk(b"y".to_vec())],
            vec![Event::Chunk(b"es".to_vec()), Event::End(End::Answered)],
        ],
    );
    assert_eq!(pump(&gate, &mut benign, &|| true), None);
    assert_eq!(receiver.drain(), vec![b"data: done".to_vec()]);
    keep_in_keystore(&mut gate.keystore, b"eyJ-new-secret");
    assert_eq!(pump(&gate, &mut benign, &|| true), None);
    assert!(receiver.drain().is_empty());
    let outcome = pump(&gate, &mut benign, &|| true);
    assert!(
        matches!(outcome, Some(Outcome::Finished(ref done)) if done.answer == b"data: doneyes"),
        "expected clean finish after benign continuation, got {outcome:?}"
    );
    assert_eq!(receiver.drain(), vec![b"yes".to_vec()]);

    let (mut gate, _) = secrets();
    let (mut leak, receiver) = stream_for(
        &gate,
        vec![
            vec![head, Event::Chunk(b"data: done".to_vec())],
            vec![Event::Chunk(b"yJ-new-secret!".to_vec())],
        ],
    );
    assert_eq!(pump(&gate, &mut leak, &|| true), None);
    assert_eq!(receiver.drain(), vec![b"data: done".to_vec()]);
    keep_in_keystore(&mut gate.keystore, b"eyJ-new-secret");
    assert_eq!(pump(&gate, &mut leak, &|| true), Some(Outcome::Unknown));
    assert!(receiver.drain().is_empty());
}

#[test]
fn wire_continues_cleanly_after_redacting_an_earlier_chunk() {
    let (gate, placed) = secrets();
    let checks = Checks {
        gate: &gate,
        placed: Some(&placed),
        access: &|| true,
    };
    let mut wire = Wire::default();
    let first = wire
        .feed(checks.prefix(), &[b"A:", OTHER, b":B"].concat(), false)
        .unwrap()
        .to_vec();
    assert!(first.starts_with(b"A:"));
    assert!(first.ends_with(b":B"));
    assert!(!contains_slice(&first, OTHER));
    assert_eq!(wire.feed(checks.prefix(), b"C", false).unwrap(), b"C");
    assert_eq!(wire.feed(checks.prefix(), b"", true).unwrap(), b"");
}
