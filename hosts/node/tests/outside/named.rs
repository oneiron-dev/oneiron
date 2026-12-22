//! The doors of what brings a real provider into reach (`src/outside/http.rs`), each through `Host::open`, `call`
//! and `tick`: an answer in the transfer coding "chunked", and a destination whose name is resolved when a request
//! leaves. The resolver is the fixed one a test hands in: nobody outside the process is asked for a name, and
//! every address is on this machine's loopback.

use super::ends::answer;
use super::looked_up_by_the_pack::{ASKED_AS, FOUND, SENT_AS, host_with_pack, methods_and_paths, seen_as};
use super::pack_port::{POST_WITH_LOOK_UP, pack_call};
use super::tls::why_the_one_send_failed;
use super::*;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const FAILED: Name = core_gate::effect::words::SEND_FAILED;
const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const CHUNKED: &str = "Transfer-Encoding: chunked\r\n";

/// An opening whose one destination says that its name is resolved when a request leaves, for the service's
/// port; the name has `addresses`, handed in. The row says `over_tls`, or the long word, or neither.
fn resolving(m: &Machine, service: &Service, over_tls: bool, in_the_clear: bool, addresses: Vec<IpAddr>, roots: Vec<Vec<u8>>) -> Opening {
    let reached = Reached { address: Address::ResolvedAtPort(service.address().port()), look_up: None, over_tls, leaves_in_the_clear_beyond_this_machine: in_the_clear };
    let resolver = Resolver::Fixed([(MAIL.to_string(), addresses)].into());
    Opening { network: Network { leads_to: [(MAIL.to_string(), reached)].into(), deadline: ANSWERED, largest_answer: LARGEST_ANSWER, more_trusted_roots: roots, resolver }, ..m.opening() }
}

fn recorded(report: &TickReport) -> bool {
    report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none())
}

fn failed(report: &TickReport) -> bool {
    report.receipts.iter().any(|r| r.word == Some(FAILED))
}

/// The door "a chunked answer over TLS is heard once with its whole body", for a destination whose name is
/// resolved when the request leaves. The name has two addresses: nothing listens at the first (this machine's
/// loopback in the other address family, where the stand-in does not listen), and the request goes to the second. The service shows a certificate for the NAME; its answer comes in two chunks with an
/// extension and a trailer. The request is heard once, the intent keeps the joined body, and after a close, a
/// reopen and two ticks the service has still heard one request.
#[test]
fn a_chunked_answer_over_tls_for_a_resolved_name_is_heard_once_and_kept_whole() {
    let authority = Authority::new();
    let route = Route::new("POST", "/send", |_| Answer::as_written(answer(CHUNKED, b"3\r\nque\r\n3;made-up=1\r\nued\r\n0\r\nX-Made-Up: one\r\n\r\n")));
    let (m, service) = (Machine::new(), Service::start_over_tls(vec![route], authority.certificate_for(MAIL)));
    let opening = || resolving(&m, &service, true, false, vec![IpAddr::V6(Ipv6Addr::LOCALHOST), HERE], vec![authority.root()]);
    let mut host = open(opening());
    keep_what_was_sent(&mut host);
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert!(recorded(&report), "the answer is recorded: {:?}", report.receipts);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "heard once");
    assert_eq!((seen[0].path.as_str(), seen[0].header("host")), ("/send", Some(MAIL)));
    host.close();
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 200, body: b"queued".to_vec(), ..Default::default() })], "the chunks, joined");
    let mut host = open(opening());
    tick(&m, &mut host, 4_000);
    tick(&m, &mut host, 5_000);
    assert_eq!(service.seen().len(), 1, "still one request after a reopen");
}

/// The door "the certificate is checked against the NAME, never the address": the far side at the address the
/// name resolves to shows a certificate of the trusted authority that is good for that ADDRESS and not for the
/// name. The send fails with the certificate's word, and the service read no request.
#[test]
fn a_resolved_names_certificate_is_checked_against_the_name_and_never_against_its_address() {
    let authority = Authority::new();
    let (m, service) = (Machine::new(), Service::start_over_tls(sends(), authority.certificate_for("127.0.0.1")));
    let mut host = open(resolving(&m, &service, true, false, vec![HERE], vec![authority.root()]));
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert!(failed(&report), "{:?}", report.receipts);
    host.close();
    let why = why_the_one_send_failed(&m);
    assert!(why.starts_with(CERTIFICATE_REFUSED) && why.contains("not for the destination's name"), "{why}");
    assert!(service.seen().is_empty(), "the service read no request");
}
