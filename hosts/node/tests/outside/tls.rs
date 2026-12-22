//! The doors of TLS in the base host's outside port (`src/outside/http.rs`), each through `Host::open`, `call` and
//! `tick` against the stand-in service on this machine's loopback, which shows a certificate of a throw-away
//! authority made by the test. No key and no certificate is a file; the login is made up.

use super::*;

const FAILED: Name = core_gate::effect::words::SEND_FAILED;

/// An opening whose network leads the one name to `service` over TLS and trusts `roots` beside the roots built in.
fn reaching_over_tls(m: &Machine, service: &Service, roots: Vec<Vec<u8>>, deadline: Duration) -> Opening {
    let reached = Reached { address: service.address().into(), look_up: None, over_tls: true, leaves_in_the_clear_beyond_this_machine: false };
    Opening { network: Network { leads_to: [(MAIL.to_string(), reached)].into(), deadline, largest_answer: LARGEST_ANSWER, more_trusted_roots: roots, ..Network::reaching_nothing() }, ..m.opening() }
}

/// One more use of a login the Owner keeps, under a call id of its own.
fn use_kept(host: &mut Host, name: &str, secret: SecretId) {
    let request = OutsideRequest { host: MAIL.into(), method: "POST".into(), path: "/send".into() };
    let (_, receipt) = owner_call(host, name, "secret.use", &UseArgs { secret, binding: binding(), request });
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten, "the request leaves as an intent");
}

/// Why the one send of the closed vault failed, as its intent keeps it.
pub(super) fn why_the_one_send_failed(m: &Machine) -> String {
    match intents(m).as_slice() {
        [IntentRow { outcome: Some(IntentOutcome::Failed { why, .. }), .. }] => why.clone(),
        other => panic!("one intent, failed: {:?}", other.iter().map(|intent| &intent.outcome).collect::<Vec<_>>()),
    }
}

/// No part of the request and no byte of the login stands readable in what a client wrote to a far side it made
/// no session with. This reads the bytes as they came off the socket: it finds a request written in the clear,
/// and cannot find one written inside records of a session. That nothing of the request was handed to a session
/// that was not made is the port's own order (the request is written after the handshake ended well) and is
/// proved by the far side: it read no request, and no second connection came.
fn holds_nothing_of_the_request(heard: &[u8]) -> bool {
    ![ACCESS, b"Bearer", b"POST", b"/send", ACT_HEADER.as_bytes()].into_iter().any(|part| holds(heard, part))
}

/// One use of the kept login towards a service over TLS that shows `shows`, by a host that trusts `trusted`
/// beside the roots built in. The send ends as failed with the certificate's own word and the reason `what`; the
/// service read no request; what the host wrote to it before it ended the handshake shows no part of the request
/// and no byte of the login in the clear; a second tick connects nowhere (nothing is tried again, in the clear or
/// otherwise).
fn the_certificate_is_refused_and_no_byte_of_the_request_leaves(what: &str, shows: Certified, trusted: Vec<Vec<u8>>) {
    let (m, service) = (Machine::new(), Service::start_over_tls(sends(), shows));
    let mut host = open(reaching_over_tls(&m, &service, trusted, ANSWERED));
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert!(report.receipts.iter().any(|r| r.word == Some(FAILED)), "{what}: {:?}", report.receipts);
    tick(&m, &mut host, 4_000);
    host.close();
    let why = why_the_one_send_failed(&m);
    assert!(why.starts_with(CERTIFICATE_REFUSED) && why.contains(what), "{what}: {why}");
    assert!(service.seen().is_empty(), "{what}: the service read no request");
    let heard = service.heard_without_a_session();
    assert_eq!(heard.len(), 1, "{what}: one connection, and no second one at the next tick");
    assert!(!heard[0].is_empty() && holds_nothing_of_the_request(&heard[0]), "{what}: the host wrote its hello and nothing of the request in the clear");
    assert!(!m.a_stored_row_holds(ACCESS), "{what}: a row holds the login");
}

/// The door "a failed check is a failed send": a certificate signed by an authority this host was not handed (one
/// that bears the very name of the authority the host trusts, and one where the host was handed no root at all), a
/// certificate for another name than the destination's, and a certificate out of its time are each refused for
/// that reason, with the authority handed in as a root in the last two.
#[test]
fn a_certificate_of_an_unknown_authority_for_another_name_or_out_of_its_time_fails_the_send_and_no_byte_of_the_request_leaves() {
    let (authority, unknown) = (Authority::new(), Authority::new());
    the_certificate_is_refused_and_no_byte_of_the_request_leaves("no authority this host trusts", unknown.certificate_for(MAIL), vec![authority.root()]);
    the_certificate_is_refused_and_no_byte_of_the_request_leaves("no authority this host trusts", authority.certificate_for(MAIL), Vec::new());
    the_certificate_is_refused_and_no_byte_of_the_request_leaves("not for the destination's name", authority.certificate_for("other.example"), vec![authority.root()]);
    the_certificate_is_refused_and_no_byte_of_the_request_leaves("out of its time", authority.expired_certificate_for(MAIL), vec![authority.root()]);
}

/// The door "by default a login placed in a header leaves over TLS or for this machine, and a row that says
/// `over_tls` is never sent in the clear". Over TLS it arrives (the first test of this file) and in the clear it
/// arrives at this machine's loopback (the first test of `mod.rs`); a row that carries the long word and does not
/// say `over_tls` leaves in the clear beyond this machine, as its opener said (the port's own test of the
/// verdict). Here the default and the precedence: a row that leads beyond this machine and says neither `over_tls` nor the long word fails
/// the send before any connect, and the why names both fields (the address is of the documentation range, and a
/// connect to it would end in another why); a row that says `over_tls` towards a far side that speaks no TLS
/// fails the send when the deadline runs out inside the handshake, and that far side reads no request: nothing
/// is sent in the clear in its place, with the long word beside `over_tls` or without it.
#[test]
fn by_default_a_login_leaves_over_tls_or_for_this_machine_and_over_tls_wins_over_the_long_word() {
    let m = Machine::new();
    let beyond = Reached { address: "192.0.2.1:443".parse::<std::net::SocketAddr>().expect("an address").into(), look_up: None, over_tls: false, leaves_in_the_clear_beyond_this_machine: false };
    let network = Network { leads_to: [(MAIL.to_string(), beyond)].into(), deadline: ANSWERED, largest_answer: LARGEST_ANSWER, ..Network::reaching_nothing() };
    let mut host = open(Opening { network, ..m.opening() });
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert!(report.receipts.iter().any(|r| r.word == Some(FAILED)), "{:?}", report.receipts);
    host.close();
    let why = why_the_one_send_failed(&m);
    assert!(why.contains("`over_tls`") && why.contains("`leaves_in_the_clear_beyond_this_machine`"), "{why}");

    // The long word beside `over_tls` changes nothing: it does not turn the session off.
    for and_the_long_word in [false, true] {
        let (m, in_the_clear) = (Machine::new(), Service::start(sends()));
        let mut opening = reaching_over_tls(&m, &in_the_clear, Vec::new(), Duration::from_millis(300));
        opening.network.leads_to.values_mut().for_each(|reached| reached.leaves_in_the_clear_beyond_this_machine = and_the_long_word);
        let mut host = open(opening);
        keep_and_use(&mut host);
        let report = tick(&m, &mut host, 3_000);
        assert!(report.receipts.iter().any(|r| r.word == Some(FAILED)), "{:?}", report.receipts);
        tick(&m, &mut host, 4_000);
        host.close();
        let why = why_the_one_send_failed(&m);
        assert!(why.starts_with(NO_TLS_SESSION), "{why}");
        assert!(in_the_clear.seen().is_empty(), "the far side that speaks no TLS read no request");
    }
}

/// One use of the kept login against a far side over TLS that writes `written` and closes its session, in a vault
/// that keeps what was sent: the receipts of the tick that sent it, and what the intent keeps as the answer.
fn ends_over_tls_as(written: Vec<u8>) -> (Vec<Receipt>, Vec<Option<FarAnswer>>) {
    let authority = Authority::new();
    let route = Route::new("POST", "/send", move |_| Answer::as_written(written.clone()));
    let (m, service) = (Machine::new(), Service::start_over_tls(vec![route], authority.certificate_for(MAIL)));
    let mut host = open(reaching_over_tls(&m, &service, vec![authority.root()], ANSWERED));
    keep_what_was_sent(&mut host);
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert_eq!(service.seen().len(), 1, "the request left once");
    host.close();
    (report.receipts, kept_answers(&m))
}
