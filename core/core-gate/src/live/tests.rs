//! Secret filtering must cover both the bytes fed to a reader and what it decodes.
use super::*;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::walk::bench::at;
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

fn destination(host: &str) -> Destination {
    Destination {
        host: host.into(),
        subdomains: false,
    }
}

fn store(
    keystore: &mut Keystore,
    bytes: &[u8],
    binding: Binding,
    placement: Placement,
    now: u64,
) -> core_secret::CustodyRecord {
    let id = binding.account;
    let ask = PutAsk {
        place: Place::whole_world(id),
        bindings: vec![binding],
        placement,
        paid: false,
        by: PutBy::Owner(id),
        now: Moment(now),
    };
    put(keystore, SecretValue::new(bytes.to_vec()), ask)
        .unwrap()
        .record
}

fn binding(account: Id) -> Binding {
    Binding {
        account,
        destination: destination("api.example"),
        purpose: Name::new("example.read"),
    }
}

fn secrets() -> (Gate, PlacedRequest) {
    let binding = binding(Id::of(Purpose::new("test.live"), &[b"example"]));
    let mut keys = Keystore::in_memory();
    store(
        &mut keys,
        OTHER,
        binding.clone(),
        Placement::BearerHeader,
        1,
    );
    let renewal = Placement::BearerRenewed {
        issuer: destination("auth.example"),
        path: "/token".into(),
    };
    let login = store(&mut keys, KEPT, binding.clone(), renewal, 1);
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
    let placed = place_renewed(&keys, &login, use_it, RENEWED).unwrap();
    let gate = OpenArgs::new(StoreAt::InMemory, keys, at(10))
        .start(Start::OwnersKey)
        .first_person("Kite")
        .open()
        .unwrap();
    (gate, placed)
}

fn keep(gate: &mut Gate, renewed: bool, bytes: &[u8]) {
    let id = Id::of(Purpose::new("test.live.extra"), &[bytes]);
    if renewed {
        gate.renewed.keep((id, 1), bytes, None);
    } else {
        store(
            &mut gate.keystore,
            bytes,
            binding(id),
            Placement::BearerHeader,
            2,
        );
    }
}

#[test]
fn overlapping_secrets_split_across_non_final_chunks_do_not_leak_surrounding_bytes() {
    const SHORT: &[u8] = b"token-alpha-0001";
    const LONG: &[u8] = b"prefix-token-alpha-0001-suffix";
    for renewed in [false, true] {
        let (mut gate, placed) = secrets();
        for bytes in [SHORT, LONG] {
            keep(&mut gate, renewed, bytes);
        }
        let checks = Checks {
            gate: &gate,
            placed: Some(&placed),
            access: &|| true,
        };
        let shown = |suffix: &[u8]| {
            let mut wire = Wire::default();
            let mut out = wire
                .feed(checks.prefix(), b"Hi!prefix-token-alpha-0001", false)
                .unwrap()
                .to_vec();
            assert_eq!(out, b"Hi!");
            out.extend_from_slice(wire.feed(checks.prefix(), suffix, false).unwrap());
            out.extend_from_slice(wire.feed(checks.prefix(), b"", true).unwrap());
            assert!(!out.windows(SHORT.len()).any(|w| w == SHORT));
            out
        };
        let full = shown(b"-suffix!");
        assert!(full.starts_with(b"Hi!") && full.ends_with(b"!"));
        for part in [b"prefix-".as_slice(), b"-suffix", LONG] {
            assert!(!full.windows(part.len()).any(|w| w == part));
        }
        let other = shown(b"-other!");
        assert!(other.starts_with(b"Hi!prefix-") && other.ends_with(b"-other!"));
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
    let begin = |renewed: bool, tail: Vec<Vec<Event>>| {
        let (mut gate, _) = secrets();
        let mut events = vec![vec![
            Event::Head {
                status: 200,
                headers: vec![],
            },
            Event::Chunk(b"data: done".to_vec()),
        ]];
        events.extend(tail);
        let (mut stream, receiver) = stream_for(&gate, events);
        assert_eq!(pump(&gate, &mut stream, &|| true), None);
        assert_eq!(receiver.drain(), [b"data: done".to_vec()]);
        keep(&mut gate, renewed, b"eyJ-new-secret");
        (gate, stream, receiver)
    };
    let finish = |gate: &Gate, stream: &mut Stream, expected: &[u8]| {
        let outcome = pump(gate, stream, &|| true);
        assert!(
            matches!(outcome,Some(Outcome::Finished(ref done)) if done.answer==expected),
            "{outcome:?}"
        );
        assert_eq!(pump(gate, stream, &|| true), None);
    };
    for renewed in [false, true] {
        let (gate, mut stream, _receiver) = begin(renewed, vec![vec![Event::End(End::Answered)]]);
        finish(&gate, &mut stream, b"data: done");

        let benign = vec![
            vec![Event::Chunk(b"y".to_vec())],
            vec![Event::Chunk(b"es".to_vec()), Event::End(End::Answered)],
        ];
        let (gate, mut stream, receiver) = begin(renewed, benign);
        assert_eq!(pump(&gate, &mut stream, &|| true), None);
        assert!(receiver.drain().is_empty());
        finish(&gate, &mut stream, b"data: doneyes");
        assert_eq!(receiver.drain(), [b"yes".to_vec()]);

        let leak = vec![vec![Event::Chunk(b"yJ-new-secret!".to_vec())]];
        let (gate, mut stream, receiver) = begin(renewed, leak);
        assert_eq!(pump(&gate, &mut stream, &|| true), Some(Outcome::Unknown));
        assert!(receiver.drain().is_empty());
    }
}
