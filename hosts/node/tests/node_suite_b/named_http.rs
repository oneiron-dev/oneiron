//! A named send through the base host's HTTP port, to a far side on this machine's loopback.

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, WireRequest};
use core_gate::host::named::{End, Event};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::Endpoint;
use host_node::outside::{CERTIFICATE_REFUSED, HttpPort, Network, Resolver};
use proofs_host::program::wait_for;
use proofs_host::{Authority, Service, holds};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

const MAIL: &str = "mail.example";
const TARGET: &str = "/infer/v1/chat/completions";
/// The login the broker placed, made up.
const LOGIN: &str = "Bearer stand-in-access-0001";

/// Everything the job of a send to `origin` tells, from a host whose largest answer is `largest_answer` bytes.
fn told(origin: &str, more_trusted_roots: Vec<Vec<u8>>, largest_answer: usize) -> Vec<Event> {
    let entry = [
        ("url", format!("{origin}/infer/v1")),
        ("transport", "sse".into()),
    ];
    let entry = entry.map(|(key, text)| (key.to_string(), Value::Text(text)));
    let endpoint = Endpoint::parse(&Value::Map(entry.into())).unwrap();
    let port = HttpPort::new(Network {
        deadline: Duration::from_secs(20),
        largest_answer,
        more_trusted_roots,
        resolver: Resolver::Fixed([(MAIL.into(), vec![Ipv4Addr::LOCALHOST.into()])].into()),
        ..Network::reaching_nothing()
    });
    let act = Id::of(Purpose::new("test.host.named_http"), &[b"the act"]);
    let request = WireRequest {
        act,
        number: 0,
        destination: endpoint.host.clone(),
        method: "POST".into(),
        path: endpoint.path("/chat/completions").unwrap(),
        query: Vec::new(),
        headers: Default::default(),
        header: Some(("authorization".into(), LOGIN.into())),
        payload: b"payload".to_vec(),
        is_look_up: false,
        within_ms: None,
    };
    let wire = postcard::to_allocvec(&request).unwrap();
    let mut job = port.start_named(&endpoint, act, &wire).unwrap();
    let mut told = Vec::new();
    wait_for("the end", || {
        told.extend(job.drain());
        matches!(told.last(), Some(Event::End(_))).then_some(())
    });
    assert!(job.drain().is_empty());
    told
}

/// A service whose certificate is for another name, and one whose authority this host was not handed, are refused inside
/// the handshake: no byte of the request is written.
#[test]
fn a_wrong_tls_name_or_a_missing_trust_root_ends_the_send_before_any_byte() {
    let authority = Authority::new();
    for (name, roots, said) in [
        (
            "other.example",
            vec![authority.root()],
            "not for the destination's name",
        ),
        (MAIL, Vec::new(), "no authority this host"),
    ] {
        let service = Service::start_over_tls(Vec::new(), authority.certificate_for(name));
        let origin = format!("https://{MAIL}:{}", service.address().port());
        let told = told(&origin, roots, 1 << 16);
        let [Event::End(End::BeforeBytes { why })] = &told[..] else {
            panic!("{told:?}")
        };
        assert!(
            why.starts_with(CERTIFICATE_REFUSED) && why.contains(said),
            "{why}"
        );
        let written = service.heard_without_a_session().concat();
        assert!(!written.is_empty() && service.seen().is_empty());
        assert!(!holds(&written, TARGET.as_bytes()) && !holds(&written, LOGIN.as_bytes()));
    }
}

/// An answer of exactly the largest answer's bytes ends whole, however its body is framed; one byte more ends unknown.
#[test]
fn an_answer_of_exactly_the_largest_answer_is_whole_and_one_byte_more_is_unknown() {
    let body = "x".repeat(100);
    for framing in [
        format!("Content-Length: 100\r\n\r\n{body}"),
        format!("Transfer-Encoding: chunked\r\n\r\n64\r\n{body}\r\n0\r\n\r\n"),
        format!("\r\n{body}"),
    ] {
        let answer = format!("HTTP/1.1 200 OK\r\n{framing}");
        for (largest, end) in [
            (answer.len(), End::Answered),
            (answer.len() - 1, End::Unknown),
        ] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let answer = answer.clone();
            let far = std::thread::spawn(move || {
                let mut connection = listener.accept().unwrap().0;
                let (mut heard, mut some) = (Vec::new(), [0; 1024]);
                while !heard.ends_with(b"payload") {
                    match connection.read(&mut some) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => heard.extend_from_slice(&some[..n]),
                    }
                }
                if heard.ends_with(b"payload") {
                    let _ = connection.write_all(answer.as_bytes());
                }
                heard
            });
            assert_eq!(
                told(&origin, Vec::new(), largest).last(),
                Some(&Event::End(end)),
                "{framing}"
            );
            assert!(holds(&far.join().unwrap(), LOGIN.as_bytes()));
        }
    }
}
