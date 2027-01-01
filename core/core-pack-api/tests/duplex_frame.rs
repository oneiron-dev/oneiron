use core_pack_api::decls::secret::Destination;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::outside::duplex::{
    CleanEvent, Fallback, Frame, MAX_MESSAGE_BYTES, MAX_STATE_BYTES, MAX_STEPS, Message,
    Outcome, Session, StepInput, words,
};
use core_pack_api::outside::named::{self, Quote, Transport};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, LoginUse, HookPoint, Pin, RequestFrame,
};
use core_rows::{form, store::View};
use std::collections::BTreeSet;

const TAG: &[u8] = b"\0duplex-frame.1\0";

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.duplex_frame"), &[tag.as_bytes()])
}

fn frame() -> Frame {
    let named = named::Frame {
        key: Name::new("wire.servers"),
        name: "standin".into(),
        digest: id("endpoint"),
        transport: Transport::Sse,
        request: RequestFrame {
            host: "standin.example:9443".into(),
            method: "POST".into(),
            path: "/api/exchange".into(),
            body: b"logical-body".to_vec(),
            ..RequestFrame::default()
        },
        quote: Quote { model: "standin-v1".into(), context_tokens: 12, max_output_tokens: 34 },
    };
    let session = Session {
        codec: Name::new("wire.standin"),
        predecessor: Some(id("prev-act")),
        fallback: Fallback::Http,
        max_steps: 8,
        max_message_bytes: 64 * 1024,
        state: b"seed-state".to_vec(),
    };
    Frame::new(named, session).unwrap()
}

#[test]
fn a_request_with_a_kept_login_and_its_answer_have_distinct_forms() {
    let mut request = frame().named.request;
    request.query.push(("alt".into(), "json".into()));
    request.headers.push(("content-type".into(), "message/rfc822".into()));
    request.login = Some(LoginUse {
        login: id("login"),
        account: id("account"),
        destination: Destination { host: request.host.clone(), subdomains: false },
    });
    let answer = FarAnswer { status: 200, body: br#"{"id":"m1"}"#.to_vec(), headers: vec![] };
    assert_eq!(RequestFrame::read(&request.encode()).unwrap(), request);
    assert_eq!(FarAnswer::read(&answer.encode()).unwrap(), answer);
    assert_eq!(RequestFrame::read(&answer.encode()), None);
    assert_eq!(FarAnswer::read(&request.encode()), None);
    for bytes in [&b""[..], b"hello", b"250 ok", &[1, 0, 0]] {
        assert_eq!((RequestFrame::read(bytes), FarAnswer::read(bytes)), (None, None));
    }
}

#[test]
fn answers_keep_legacy_bytes_and_only_hand_bounded_public_headers_to_the_body() {
    let legacy = b"\x01\x82\xa4body\xc4\x09slow down\xa6status\xcd\x01\xad";
    let mut answer = FarAnswer { status: 429, body: b"slow down".to_vec(), headers: vec![] };
    assert_eq!(answer.encode().as_slice(), legacy);
    assert_eq!(FarAnswer::read(legacy).unwrap(), answer);
    let long = "x".repeat(FarAnswer::HEADER_VALUE_AT_MOST + 1);
    answer.headers = FarAnswer::handed([
        (" Retry-After", " 30 "),
        ("Set-Cookie", "session=stand-in-token-0001"),
        ("WWW-Authenticate", "Bearer"),
        ("Authorization", "Bearer stand-in-token-0001"),
        ("Location", &long),
        ("X-RateLimit-Reset", "1700000000"),
        ("anthropic-ratelimit-requests-reset", "soon"),
        ("Content-Type", "text/html; charset=utf-8"),
        ("Server", "made-up"),
    ]);
    let expected = [
        ("retry-after", "30"),
        ("x-ratelimit-reset", "1700000000"),
        ("anthropic-ratelimit-requests-reset", "soon"),
        ("content-type", "text/html; charset=utf-8"),
    ];
    assert_eq!(answer.headers, expected.map(|(k, v)| (k.to_owned(), v.to_owned())));
    assert_eq!(FarAnswer::read(&answer.encode()).unwrap(), answer);
    assert_eq!(answer.header("retry-after"), Some("30"));
    assert_eq!(answer.header("set-cookie"), None);
    assert_eq!(answer.header("location"), None);
    assert!(FarAnswer::names_a_handed_header(" Retry-After"));
    assert!(FarAnswer::names_a_handed_header("X-Rate-Limit-Reset"));
    assert!(!FarAnswer::names_a_handed_header("Set-Cookie"));
    let sent = (0..FarAnswer::HEADERS_AT_MOST + 5).map(|i| format!("x-ratelimit-{i}"));
    let names: Vec<_> = sent.collect();
    let handed = FarAnswer::handed(names.iter().map(|name| (name.as_str(), "1")));
    assert_eq!(handed.len(), FarAnswer::HEADERS_AT_MOST);
}

#[test]
fn ordinary_named_and_duplex_frames_never_cross_decode() {
    let duplex = frame();
    let plain = duplex.named.request.encode();
    let named = duplex.named.encode();
    let bytes = duplex.encode().unwrap();
    assert_eq!(RequestFrame::read(&plain).unwrap(), duplex.named.request);
    assert_eq!(named::Frame::read(&named).unwrap(), duplex.named);
    assert_eq!(Frame::read(&bytes).unwrap(), duplex);
    assert!(bytes.starts_with(TAG) && Frame::has_tag(&bytes));
    for other in [&plain, &named] {
        assert!(!Frame::has_tag(other));
        assert_eq!(Frame::read(other).unwrap_err().word, words::DESCRIPTOR);
    }
    for other in [&plain, &bytes] {
        assert_eq!(named::Frame::read(other).unwrap_err().word, named::words::FRAME);
    }
    for other in [&named, &bytes] {
        assert_eq!(RequestFrame::read(other), None);
    }
}

#[test]
fn invalid_session_limits_are_rejected_even_in_otherwise_canonical_bytes() {
    let Frame { named, session } = frame();
    for bad in [
        Session { max_steps: 0, ..session.clone() },
        Session { max_steps: MAX_STEPS + 1, ..session.clone() },
        Session { max_message_bytes: 0, ..session.clone() },
        Session { max_message_bytes: MAX_MESSAGE_BYTES + 1, ..session.clone() },
        Session { state: vec![b'x'; MAX_STATE_BYTES + 1], ..session.clone() },
    ] {
        assert_eq!(bad.validate().unwrap_err().word, words::DESCRIPTOR);
        let frame = Frame { named: named.clone(), session: bad };
        assert_eq!(frame.encode().unwrap_err().word, words::DESCRIPTOR);
        let forged = [TAG, &form::encode(&frame).unwrap()].concat();
        assert_eq!(Frame::read(&forged).unwrap_err().word, words::DESCRIPTOR);
    }
    let full = Session {
        max_steps: MAX_STEPS,
        max_message_bytes: MAX_MESSAGE_BYTES,
        state: vec![0; MAX_STATE_BYTES],
        ..session
    };
    assert!(Frame::new(named, full).is_ok());
}

#[test]
fn corrupt_tagged_bytes_never_echo_the_input() {
    let secret = "secret-marker-xyz-999";
    let refuse = |bytes: &[u8]| {
        assert!(Frame::has_tag(bytes));
        let err = Frame::read(bytes).unwrap_err();
        assert_eq!(err.word, words::DESCRIPTOR);
        assert!(!err.why.contains(secret));
        assert!(!format!("{err:?} {err}").contains(secret));
    };
    let bytes = frame().encode().unwrap();
    for i in TAG.len()..bytes.len() {
        refuse(&bytes[..i]);
    }
    for prefix in [TAG, &bytes] {
        refuse(&[prefix, secret.as_bytes()].concat());
    }
    let codec = b"wire.standin";
    let at = bytes.windows(codec.len()).position(|w| w == codec).unwrap();
    let mut malformed = bytes;
    malformed[at] = b'/';
    refuse(&malformed);
}

#[test]
fn a_body_without_a_duplex_codec_refuses_session_steps() {
    struct Old;
    impl CompiledBody for Old {
        fn pin(&self) -> Pin {
            unreachable!()
        }
        fn call(
            &self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            unreachable!()
        }
        fn hook(
            &self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            unreachable!()
        }
    }
    let input = StepInput {
        frame: &frame(),
        step: 0,
        state: &[],
        event: CleanEvent::Opened { reused: false, cursor: None },
    };
    assert_eq!(Old.session_step(input).unwrap_err().word, words::UNSUPPORTED);
}

#[test]
fn outcomes_have_distinct_encodings() {
    let mut seen = BTreeSet::new();
    for outcome in [
        Outcome::Terminal(named::Finished { answer: b"done".to_vec(), reported: Default::default() }),
        Outcome::Unavailable { word: words::UNAVAILABLE },
        Outcome::CutAfterSend { word: words::CUT_AFTER_SEND },
        Outcome::Cancelled { word: words::CANCELLED },
        Outcome::Unknown,
    ] {
        let bytes = form::encode(&outcome).unwrap();
        assert_eq!(form::decode::<Outcome>(&bytes).unwrap(), outcome);
        assert!(seen.insert(bytes));
    }
    assert_eq!(Message::Text("hello".into()).as_bytes(), b"hello");
    assert_eq!(Message::Binary(vec![1, 2, 3]).len(), 3);
}
