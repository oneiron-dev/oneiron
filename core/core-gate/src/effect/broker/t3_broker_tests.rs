use super::{test_login::*, *};
use crate::call::tests::at;
use crate::effect::rows::intents_of_act;
use crate::effect::tests::streams::{
    Bench, CODEC, HOST, HTTP, PLACED_ONLY, SERVERS, Stream, URL, response,
};
use crate::host::named::{End, Event};
use core_base::fingerprint::Purpose;
use core_pack_api::outside::duplex::{Fallback, Frame as DuplexFrame, Session};
use core_pack_api::outside::named::{Finished, Frame as NamedFrame, Outcome, Reported};
use core_secret::broker::{Destination, Placement, STRIPPED, percent_encoded, place_renewed};
use core_setting::Value;
use core_vault::log::log_place;
use std::collections::BTreeMap;

const LOGIN: &str = "sk-t3named+0123/4567=89ab:cdefABCDEF";
const RENEWED: &str = "oauth-t3-short-lived-token-987654";

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.broker.t3_named_stream"),
        &[label.as_bytes()],
    )
}

fn held(b: &mut Bench, name: &str) -> IntentRow {
    let req = b.held(HTTP, &(name, None::<u64>));
    let mut rows = intents_of_act(&b.gate.store.snapshot(), &req.call).unwrap();
    assert_eq!(rows.len(), 1);
    rows.pop().unwrap()
}

// Force each piece to cross a separate drain, even when a match spans many pieces.
fn read(b: &Bench, row: &IntentRow, body: &[u8], size: usize, end: End) -> Vec<u8> {
    let g = &b.gate;
    let view = g.store.snapshot();
    let checked = named::check_named(g, &view, row).unwrap();
    let mut headers = vec![("content-type".into(), "text/event-stream".into())];
    if end == End::Answered {
        headers.push(("location".into(), format!("https://{HOST}/r?k={LOGIN}")));
    }
    let stream = Stream::default();
    stream.push(vec![Event::Head {
        status: 200,
        headers,
    }]);
    for chunk in body.chunks(size) {
        stream.push(vec![Event::Chunk(chunk.to_vec())]);
    }
    stream.push(vec![Event::End(End::Answered)]);
    *b.port.next.lock().unwrap() = stream;
    let mut started = named::start_checked(g, &view, row, &checked, b.port.as_ref()).unwrap();
    let mut out = Vec::new();
    for _ in 0..(2 + body.chunks(size).len()) {
        for event in started.drain(g) {
            match event {
                Event::Head { headers, .. } => {
                    assert!(
                        headers
                            .iter()
                            .all(|(_, h)| !h.contains(LOGIN) && !h.contains(RENEWED))
                    );
                }
                Event::Chunk(data) => out.extend(data),
                Event::End(actual) => {
                    assert_eq!(actual, end);
                    assert_eq!(started.had_error(), end == End::Unknown);
                    return out;
                }
            }
        }
    }
    panic!("stream failed to end")
}

fn reader_cannot_return_placed_only(b: &mut Bench, row: &IntentRow, bind: Binding) {
    let placement = Placement::BearerRenewed {
        issuer: Destination {
            host: "issuer.example".into(),
            subdomains: false,
        },
        path: "/token".into(),
    };
    let record = put(
        &mut b.gate,
        log_place(),
        bind.clone(),
        "refresh-only-value-0001",
        placement,
        b.clock,
    );
    let request = BrokerRequest {
        host: HOST.into(),
        method: "POST".into(),
        path: "/v1/chat".into(),
    };
    let ask = UseAsk {
        granted: Some(bind),
        request,
        hold: None,
    };
    let admitted = admit_use(&record, ask, &RequestTable::default()).unwrap();
    let placed =
        place_renewed(&b.gate.keystore, &record, admitted, PLACED_ONLY.as_bytes()).unwrap();

    // The reader reconstructs the token even though this stream never sends it.
    let mut frame = NamedFrame::read(&row.request).unwrap();
    frame.quote.model = "leak-placed-only".into();
    let job = Stream::default();
    job.push(response(b"trigger"));
    let mut stream = crate::live::start(&b.gate, row.key, &frame, Box::new(job), None).unwrap();
    let outcome = crate::live::pump_with_placed(&b.gate, &mut stream, Some(&placed), &|| true);
    assert_eq!(outcome, Some(Outcome::Unknown));
}

fn check_requests(g: &Gate, plain: &IntentRow) {
    let blocked = |bytes: Vec<u8>, why| {
        assert_eq!(
            clean_request(g, &bytes).expect_err(why).word,
            words::REQUEST_CARRIES_LOGIN,
            "{why}"
        );
    };
    let (r1, r2) = RENEWED.split_at(RENEWED.len() / 2);
    let (l1, l2) = LOGIN.split_at(LOGIN.len() / 2);
    let base = RequestFrame {
        host: HOST.into(),
        method: "POST".into(),
        path: "/p".into(),
        ..RequestFrame::default()
    };
    let body = |text: &str| RequestFrame {
        body: text.as_bytes().to_vec(),
        ..base.clone()
    };
    let method = |value: &str| RequestFrame {
        method: value.into(),
        ..base.clone()
    };
    let header = |name: &str, value: &str| RequestFrame {
        headers: vec![(name.into(), value.into())],
        ..body("ok")
    };
    for (why, frame) in [
        ("renewed in body", body(RENEWED)),
        ("renewed in method", method(RENEWED)),
        ("kept in method", method(LOGIN)),
        (
            "proxy authorization",
            header("Proxy-Authorization", "Basic abc"),
        ),
        ("non-token header", header("bad header", "val")),
        ("CRLF in header", header("x-note", "ok\r\nX-Evil: 1")),
        (
            "split across path and body",
            RequestFrame {
                path: format!("/{l1}"),
                ..body(l2)
            },
        ),
        (
            "split across header values",
            RequestFrame {
                headers: vec![("x-a".into(), r1.into()), ("x-b".into(), r2.into())],
                ..body("ok")
            },
        ),
    ] {
        blocked(frame.encode(), why);
    }
    let mut good = header("content-type", "application/json");
    good.body = b"hello".to_vec();
    good.query.push(("k".into(), "v".into()));
    clean_request(g, &good.encode()).unwrap();

    let named = NamedFrame::read(&plain.request).unwrap();
    clean_request(g, &named.encode()).unwrap();
    let mut f = named.clone();
    f.quote.model = RENEWED.into();
    blocked(f.encode(), "renewed in model");
    f.quote.model = r1.into();
    f.request.body = r2.as_bytes().to_vec();
    blocked(f.encode(), "split across model and body");
    for (key, value) in [("Proxy-Authorization", "Basic x"), ("x-test", "a\r\nb")] {
        let mut f = named.clone();
        f.request.headers.push((key.into(), value.into()));
        blocked(f.encode(), key);
    }
    let mut f = named;
    f.request.body = l2.as_bytes().to_vec();
    let session = Session {
        codec: CODEC,
        predecessor: None,
        fallback: Fallback::None,
        max_steps: 4,
        max_message_bytes: 4096,
        state: l1.as_bytes().to_vec(),
    };
    blocked(
        DuplexFrame::new(f, session).unwrap().encode().unwrap(),
        "split across session and body",
    );
}

#[test]
fn named_stream_release_prefix_and_clean_request_block_split_and_renewed_secrets() {
    let mut b = Bench::new(0);
    let account = id("account");
    let bind = binding(HOST, account, HTTP);
    let login = keep(&mut b.gate, log_place(), bind.clone(), LOGIN, b.clock);
    b.clock += 10;
    b.gate
        .renewed
        .keep((id("oauth-login"), 1), RENEWED.as_bytes(), None);
    let plain_entry = BTreeMap::from([
        ("url".into(), Value::Text(URL.into())),
        ("transport".into(), Value::Text("sse".into())),
    ]);
    let mut authed_entry = plain_entry.clone();
    authed_entry.insert("login".into(), Value::Text(login.id.0.to_hex()));
    authed_entry.insert("account".into(), Value::Text(account.to_hex()));
    b.set_vault(
        SERVERS,
        Value::Map(BTreeMap::from([
            ("plain".into(), Value::Map(plain_entry)),
            ("authed".into(), Value::Map(authed_entry)),
        ])),
    );
    let authed = held(&mut b, "authed");
    let plain = held(&mut b, "plain");

    let payload = format!("data: first={LOGIN} second={RENEWED} done\n");
    let body = read(&b, &authed, payload.as_bytes(), 5, End::Answered);
    assert!(body.starts_with(b"data: first="));
    assert!(body.windows(STRIPPED.len()).any(|w| w == STRIPPED));
    for value in [LOGIN, RENEWED] {
        assert!(!body.windows(value.len()).any(|w| w == value.as_bytes()));
    }

    let encoded: String = LOGIN
        .as_bytes()
        .iter()
        .map(|b| format!("%{b:02x}"))
        .collect();
    let payload = format!("ok {encoded} end");
    let body = read(&b, &plain, payload.as_bytes(), 4, End::Unknown);
    assert!(!body.windows(encoded.len()).any(|w| w == encoded.as_bytes()));

    reader_cannot_return_placed_only(&mut b, &authed, bind);
    let upper = percent_encoded(LOGIN.as_bytes(), b"0123456789ABCDEF");
    assert_ne!(upper, LOGIN.as_bytes());
    assert!(upper.contains(&b'%'));
    let answer = [b"recovered ".as_slice(), LOGIN.as_bytes(), b" ", &upper].concat();
    *b.port.recovered.lock().unwrap() = Some(Finished {
        answer,
        reported: Reported::default(),
    });
    b.clock += 10;
    let recovered = b.gate.recover_named(&authed, at(b.clock)).unwrap();
    assert_eq!(
        recovered.answer,
        [b"recovered ".as_slice(), STRIPPED, b" ", STRIPPED].concat()
    );

    b.clock += 10;
    revoke(&mut b.gate, &login, b.clock);
    *b.port.recovered.lock().unwrap() = Some(Finished {
        answer: b"benign recovered answer".to_vec(),
        reported: Reported::default(),
    });
    assert!(b.gate.recover_named(&authed, at(b.clock + 10)).is_none());
    check_requests(&b.gate, &plain);
}
