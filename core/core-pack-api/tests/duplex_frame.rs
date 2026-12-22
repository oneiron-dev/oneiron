use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::setting::Value;
use core_pack_api::outside::duplex::{
    self, CleanEvent, Fallback, Frame, MAX_MESSAGE_BYTES, MAX_STATE_BYTES, MAX_STEPS, Message,
    Outcome, Session, StepInput, words,
};
use core_pack_api::outside::named::{self, Endpoint, Quote, Transport};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, InnerCall, Pin, PortAnswer, PortCall, RequestFrame, Version,
};
use core_rows::memory::MemoryCalls;
use core_rows::store::{BlobHash, ByteRange, RowKey, View};
use std::collections::BTreeMap;

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.duplex_frame"), &[tag.as_bytes()])
}

fn sample_named_frame() -> named::Frame {
    let entry = Value::Map(BTreeMap::from([
        (
            "url".into(),
            Value::Text("https://standin.example:9443/api".into()),
        ),
        ("transport".into(), Value::Text("sse".into())),
    ]));
    let ep = Endpoint::parse(&entry).expect("valid endpoint");
    named::Frame {
        key: Name::new("wire.servers"),
        name: "standin".into(),
        digest: ep.digest,
        transport: Transport::Sse,
        request: RequestFrame {
            host: ep.host.clone(),
            method: "POST".into(),
            path: ep.path("/exchange").expect("valid path"),
            body: b"logical-body".to_vec(),
            ..RequestFrame::default()
        },
        quote: Quote {
            model: "standin-v1".into(),
            context_tokens: 12,
            max_output_tokens: 34,
        },
    }
}

fn sample_session() -> Session {
    Session {
        codec: Name::new("wire.standin"),
        predecessor: Some(id("prev-act")),
        fallback: Fallback::Http,
        max_steps: 8,
        max_message_bytes: 64 * 1024,
        state: b"seed-state".to_vec(),
    }
}

#[test]
fn round_trip_and_strict_separation_from_ordinary_and_named_frames() {
    let named = sample_named_frame();
    let named_bytes_before = named.encode();
    let req_bytes_before = named.request.encode();

    let duplex = Frame::new(named.clone(), sample_session()).expect("valid duplex frame");
    let duplex_bytes = duplex.encode().expect("encodes");

    // Ordinary and no-session byte forms are completely unchanged.
    assert_eq!(named.encode(), named_bytes_before);
    assert_eq!(named.request.encode(), req_bytes_before);

    // Strict round-trip.
    assert_eq!(Frame::read(&duplex_bytes), Ok(duplex.clone()));
    assert!(Frame::has_tag(&duplex_bytes));
    assert!(!Frame::has_tag(&named_bytes_before));
    assert!(!Frame::has_tag(&req_bytes_before));

    // Zero cross-decoding in any direction.
    assert_eq!(RequestFrame::read(&duplex_bytes), None);
    assert_eq!(
        named::Frame::read(&duplex_bytes).unwrap_err().word,
        named::words::FRAME
    );
    assert_eq!(
        Frame::read(&named_bytes_before).unwrap_err().word,
        words::DESCRIPTOR
    );
    assert_eq!(
        Frame::read(&req_bytes_before).unwrap_err().word,
        words::DESCRIPTOR
    );
}

#[test]
fn rejects_malformed_session_descriptors_without_echoing_bytes() {
    let named = sample_named_frame();
    let secret = "secret-marker-xyz-999";

    assert!(Name::parse("").is_err());
    assert!(Name::parse("BAD/CODEC").is_err());

    let bad_cases = [
        Session {
            max_steps: 0,
            ..sample_session()
        },
        Session {
            max_steps: MAX_STEPS + 1,
            ..sample_session()
        },
        Session {
            max_message_bytes: 0,
            ..sample_session()
        },
        Session {
            max_message_bytes: MAX_MESSAGE_BYTES + 1,
            ..sample_session()
        },
        Session {
            state: vec![b'x'; MAX_STATE_BYTES + 1],
            ..sample_session()
        },
    ];

    for bad in bad_cases {
        let err = bad.validate().expect_err("must reject invalid session");
        assert_eq!(err.word, words::DESCRIPTOR);
        let frame = Frame {
            named: named.clone(),
            session: bad,
        };
        assert_eq!(frame.encode().unwrap_err().word, words::DESCRIPTOR);
    }

    // Corrupted tagged bytes must be rejected and never repeat input bytes.
    let valid = Frame::new(named, sample_session())
        .unwrap()
        .encode()
        .unwrap();
    let mut truncated = valid.clone();
    truncated.pop();
    let mut extended = valid.clone();
    extended.extend_from_slice(secret.as_bytes());
    let mut junk = b"\0duplex-frame.1\0".to_vec();
    junk.extend_from_slice(secret.as_bytes());

    for corrupt in [truncated, extended, junk] {
        assert!(Frame::has_tag(&corrupt));
        let err = Frame::read(&corrupt).expect_err("corrupt frame must be refused");
        assert_eq!(err.word, words::DESCRIPTOR);
        assert!(!err.why.contains(secret), "refusal echoed input: {err:?}");
    }
}

#[test]
fn unmodified_body_and_core_calls_default_closed() {
    struct UnmodifiedBody;
    impl CompiledBody for UnmodifiedBody {
        fn pin(&self) -> Pin {
            Declaration::new(Name::new("oldpack"), Version::new(1, 0, 0)).pin()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let frame = Frame::new(sample_named_frame(), sample_session()).unwrap();
    let err = UnmodifiedBody
        .session_step(StepInput {
            frame: &frame,
            step: 0,
            state: &[],
            event: CleanEvent::Opened {
                reused: false,
                cursor: None,
            },
        })
        .expect_err("default session_step must refuse");
    assert_eq!(err.word, words::UNSUPPORTED);

    struct DummyCalls;
    impl CoreCalls for DummyCalls {
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("not used")
        }
        fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
            unreachable!("not used")
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            unreachable!("not used")
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!("not used")
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!("not used")
        }
    }

    assert_eq!(DummyCalls.named_outcome(), None);
    assert_eq!(DummyCalls.duplex_outcome(), None);

    // Ensure all five Outcome variants and Message variants encode/decode cleanly.
    let outcomes = [
        Outcome::Terminal(named::Finished {
            answer: b"done".to_vec(),
            reported: named::Reported::default(),
        }),
        Outcome::Unavailable {
            word: words::UNAVAILABLE,
        },
        Outcome::CutAfterSend {
            word: words::CUT_AFTER_SEND,
        },
        Outcome::Cancelled {
            word: words::CANCELLED,
        },
        Outcome::Unknown,
    ];
    for outcome in outcomes {
        let encoded = core_rows::form::encode(&outcome).expect("outcome encodes");
        let back: Outcome = core_rows::form::decode(&encoded).expect("outcome decodes");
        assert_eq!(back, outcome);
    }

    let msg_t = Message::Text("hello".into());
    let msg_b = Message::Binary(vec![1, 2, 3]);
    assert_eq!(msg_t.as_bytes(), b"hello");
    assert_eq!(msg_b.len(), 3);
    let _ = duplex::words::ALL;
}
