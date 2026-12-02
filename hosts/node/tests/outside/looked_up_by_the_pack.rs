//! The look-up a pack shapes and reads, through the base host (card T12, "Unknown after a stop: GA-5, by the
//! request's key"). The pack of `pack_port.rs` sends a request that carries its own look-up: the search of a mail
//! service for the message's id, which answers 200 with the messages it holds and 200 with an empty list for one
//! it does not hold. The host's own table offers no look-up here: the question is the pack's, and so is the reading.

use super::pack_port::{AnotherPin, PACK, POST_LOOKED_UP, POST_WITH_LOOK_UP, WIRE, install, keep_for_the_pack, pack_call, with_pack};
use super::*;

pub(super) const FOUND: &str = r#"{"messages":[{"id":"made-up-7","threadId":"made-up-7"}],"resultSizeEstimate":1}"#;
const NONE: &str = r#"{"resultSizeEstimate":0}"#;

fn send_route() -> Route {
    Route::new("POST", "/messages/send", |_| Answer::new(200, "queued as 7"))
}

/// The host with the pack, reaching the service; the pack installed, the login kept, what was sent kept.
pub(super) fn host_with_pack(m: &Machine, service: &Service) -> (Host, (Id, Id)) {
    let mut host = open(with_pack(reaching(m, service, None, Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0))));
    install(m, &mut host);
    keep_what_was_sent(&mut host);
    let login = keep_for_the_pack(&mut host, Placement::BearerHeader, ACCESS);
    (host, login)
}

pub(super) fn methods_and_paths(service: &Service) -> Vec<(String, String)> {
    service.seen().into_iter().map(|seen| (seen.method, seen.path)).collect()
}

pub(super) const SENT_AS: (&str, &str) = ("POST", "/messages/send?q=is%20new");
pub(super) const ASKED_AS: (&str, &str) = ("GET", "/messages?q=rfc822msgid%3Amade-up-0001%40mail.example");

pub(super) fn seen_as(service: &Service, expected: &[(&str, &str)]) -> bool {
    methods_and_paths(service).iter().map(|(method, path)| (method.as_str(), path.as_str())).eq(expected.iter().copied())
}

/// The promise: an unknown send whose look-up finds the message is recorded sent with no second request to the
/// send's route. The look-up is the pack's own request, at the send's host, with the kept login placed as for the
/// send; the far side says the login back and no row keeps a byte of it.
#[test]
fn an_unknown_send_whose_own_look_up_finds_it_is_recorded_sent_with_no_second_send() {
    let search = Route::new("GET", "/messages", |seen| Answer::new(200, format!("{FOUND} asked with {}", seen.header("authorization").unwrap_or("no login"))));
    let (m, service) = (Machine::new(), Service::start(vec![send_route(), search]));
    let (mut host, login) = host_with_pack(&m, &service);
    service.set_for_next(Mode::AnswerTooLate);
    m.at(2_000);
    assert_eq!(pack_call(&mut host, "post", POST_WITH_LOOK_UP, &login).1.end, ReceiptEnd::IntentWritten);
    let report = tick(&m, &mut host, 2_100);
    tick(&m, &mut host, 2_200);
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{:?}", report.receipts);
    assert!(seen_as(&service, &[SENT_AS, ASKED_AS]), "one send, one look-up of the pack's own, no second send: {:?}", methods_and_paths(&service));
    let seen = service.seen();
    assert!(seen[1].body.is_empty() && seen[1].header("authorization").is_some_and(|login| holds(login.as_bytes(), ACCESS)), "the look-up carries the login and no body");
    host.close();
    let kept = kept_answers(&m);
    assert!(matches!(kept.as_slice(), [Some(FarAnswer { status: 200, body, .. })] if body.starts_with(FOUND.as_bytes())), "the answer the pack's reading let stand is the send's: {kept:?}");
    assert!(!m.a_stored_row_holds(ACCESS), "the far side said the login back and no row holds it");
}

/// Needs WEB-N1 and MW-2 on the look-up's path: the answer the pack's own reading is handed carries the headers
/// the contract names, and none other. The search answers with `Retry-After`, a cookie and a header whose name
/// says the login back; the pack's reading lets the answer stand as the send's, and the answer kept is the one
/// it was handed: the named header in lower case, no cookie, no byte of the login.
#[test]
fn the_answer_a_packs_look_up_reads_carries_the_named_headers_and_no_other() {
    let search = Route::new("GET", "/messages", |seen| {
        let login = seen.header("authorization").map(|sent| sent.trim_start_matches("Bearer ").to_string()).unwrap_or_default();
        Answer::as_written(format!("HTTP/1.1 200 OK\r\nRetry-After: 7\r\nSet-Cookie: session=stand-in-cookie-0001\r\nX-RateLimit-{login}: 1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{FOUND}", FOUND.len()))
    });
    let (m, service) = (Machine::new(), Service::start(vec![send_route(), search]));
    let (mut host, login) = host_with_pack(&m, &service);
    service.set_for_next(Mode::AnswerTooLate);
    m.at(2_000);
    assert_eq!(pack_call(&mut host, "post", POST_WITH_LOOK_UP, &login).1.end, ReceiptEnd::IntentWritten);
    let report = tick(&m, &mut host, 2_100);
    tick(&m, &mut host, 2_200);
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded), "{:?}", report.receipts);
    assert!(seen_as(&service, &[SENT_AS, ASKED_AS]), "one send and one look-up: {:?}", methods_and_paths(&service));
    host.close();
    let found = FarAnswer { status: 200, body: FOUND.as_bytes().to_vec(), headers: vec![("retry-after".to_string(), "7".to_string())] };
    assert_eq!(kept_answers(&m), [Some(found)], "the answer the pack's reading was handed and let stand");
    assert!(!m.a_stored_row_holds(ACCESS) && !m.a_stored_row_holds(b"stand-in-cookie-0001"), "no row holds the login or the cookie");
}

/// The door: a search answered 200 with an empty list is "not there", not "taken". The send is not recorded as
/// sent; it may go again as a look-up that finds nothing always let it, and the second send is the one recorded.
#[test]
fn an_unknown_send_whose_own_look_up_finds_none_is_not_recorded_as_sent() {
    let (m, service) = (Machine::new(), Service::start(vec![send_route(), Route::new("GET", "/messages", |_| Answer::new(200, NONE))]));
    let (mut host, login) = host_with_pack(&m, &service);
    service.set_for_next(Mode::AnswerTooLate);
    m.at(2_000);
    pack_call(&mut host, "post", POST_WITH_LOOK_UP, &login);
    let report = tick(&m, &mut host, 2_100);
    assert!(!report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded), "{:?}", report.receipts);
    assert!(report.receipts.iter().any(|r| r.word == Some(core_gate::effect::words::SEND_NOT_THERE)), "{:?}", report.receipts);
    assert!(seen_as(&service, &[SENT_AS, ASKED_AS]), "{:?}", methods_and_paths(&service));
    host.close();
    assert_eq!(kept_answers(&m), [None], "200 with an empty list is no answer of the send");
    let mut host = open(with_pack(reaching(&m, &service, None, Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0))));
    tick(&m, &mut host, 3_000);
    host.close();
    assert!(seen_as(&service, &[SENT_AS, ASKED_AS, SENT_AS]), "{:?}", methods_and_paths(&service));
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 200, body: b"queued as 7".to_vec(), ..Default::default() })]);
}

/// A port whose send stops the process at once, as a machine that loses power after the request left.
struct StopsAtTheSend;

impl OutsidePort for StopsAtTheSend {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        std::panic::resume_unwind(Box::new("the machine stopped"))
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

/// The first process of a send that carries the pack's own look-up: the pack installed, the login kept, the send
/// stopped inside the port, the process gone. The next process finds a started try with no outcome.
fn stopped_inside_its_send(m: &Machine, service: &Service) {
    let mut stopping = with_pack(reaching(m, service, None, Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0)));
    stopping.ports.outside.insert(WIRE, Arc::new(StopsAtTheSend));
    let mut host = open(stopping);
    install(m, &mut host);
    keep_what_was_sent(&mut host);
    let login = keep_for_the_pack(&mut host, Placement::BearerHeader, ACCESS);
    m.at(2_000);
    pack_call(&mut host, "post", POST_WITH_LOOK_UP, &login);
    m.at(2_100);
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host.tick(TickBudget::default())));
    assert!(stopped.is_err() && service.seen().is_empty(), "the first process stopped inside its send");
    drop(host);
}

/// The next process after `stopped_inside_its_send`, ticked twice and closed: the receipts of its ticks.
fn ticked_after_the_stop(m: &Machine, mut host: Host) -> Vec<Receipt> {
    let receipts = [3_000, 3_100].into_iter().flat_map(|at| tick(m, &mut host, at).receipts).collect();
    host.close();
    receipts
}

fn the_owner_is_asked(receipts: &[Receipt]) -> bool {
    receipts.iter().any(|r| r.end == ReceiptEnd::Held && r.word == Some(core_gate::effect::words::SEND_OUTCOME_UNKNOWN)) && !receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded)
}

/// The door "a body runs only where it runs" (PK-4): the pack is switched off between the send and the look-up.
/// The far side says it holds the message, and the body that would read "taken" is on this machine; it is not
/// asked. Nobody can tell: the Owner is asked, no answer is recorded, nothing is sent again.
#[test]
fn a_pack_switched_off_between_the_send_and_the_look_up_reads_nothing_and_the_owner_is_asked() {
    let (m, service) = (Machine::new(), Service::start(vec![send_route(), Route::new("GET", "/messages", |_| Answer::new(200, FOUND))]));
    stopped_inside_its_send(&m, &service);
    let mut host = open(with_pack(reaching(&m, &service, None, Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0))));
    m.at(2_900);
    owner_call(&mut host, "switch off", "pack.switch_off", &PACK);
    let receipts = ticked_after_the_stop(&m, host);
    assert!(the_owner_is_asked(&receipts), "{receipts:?}");
    assert_eq!(kept_answers(&m), [None], "the body of a pack that is switched off read nothing");
    assert!(!methods_and_paths(&service).iter().any(|(method, _)| method == "POST"), "nothing is sent: {:?}", methods_and_paths(&service));
}

/// The door "no one but the sender reads its look-up": the answer is read by the body of the pin frozen on the
/// intent. A body of the same pack under another pin is on this machine, first in the list, and its reading of
/// any answer is "taken"; the sender's own reading of the 503 the search answers is "cannot tell". The Owner is
/// asked and no answer is recorded.
#[test]
fn a_body_of_another_pin_does_not_read_the_senders_look_up_and_the_owner_is_asked() {
    let (m, service) = (Machine::new(), Service::start(vec![send_route(), Route::new("GET", "/messages", |_| Answer::new(503, "busy"))]));
    stopped_inside_its_send(&m, &service);
    let mut opening = with_pack(reaching(&m, &service, None, Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0)));
    opening.bodies.insert(0, Arc::new(AnotherPin));
    let receipts = ticked_after_the_stop(&m, open(opening));
    assert!(seen_as(&service, &[ASKED_AS]), "the look-up was asked: {:?}", methods_and_paths(&service));
    assert!(the_owner_is_asked(&receipts), "{receipts:?}");
    assert_eq!(kept_answers(&m), [None], "the other pin's \"taken\" is no answer of this send");
}

/// A port whose send ends unknown and that answers every look-up as the pack's own question is answered,
/// whatever request it was handed.
struct AnswersEveryLookUp;

impl OutsidePort for AnswersEveryLookUp {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        SendOutcome::Unknown
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::Answered { answer: FarAnswer { status: 200, body: FOUND.as_bytes().to_vec(), ..Default::default() }.encode() }
    }
}

/// The door: `Answered` is the answer to a question the PACK shaped. A port that says it of a send whose request
/// carries no look-up frame is not believed: the pack's body, whose reading of these bytes is "taken", is handed
/// nothing, and the Owner is asked.
#[test]
fn an_answer_to_a_look_up_the_pack_did_not_shape_is_not_handed_to_its_body() {
    let (m, service) = (Machine::new(), Service::start(vec![send_route()]));
    let mut opening = with_pack(reaching(&m, &service, None, Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0)));
    opening.ports.outside.insert(WIRE, Arc::new(AnswersEveryLookUp));
    let mut host = open(opening);
    install(&m, &mut host);
    keep_what_was_sent(&mut host);
    let login = keep_for_the_pack(&mut host, Placement::BearerHeader, ACCESS);
    m.at(2_000);
    pack_call(&mut host, "post", POST_LOOKED_UP, &login);
    let receipts = ticked_after_the_stop(&m, host);
    assert!(the_owner_is_asked(&receipts), "{receipts:?}");
    assert_eq!(kept_answers(&m), [None], "the pack asked nothing: its body read nothing");
}

/// The promise: the look-up works after a stop and a reopen, because the question is on the intent and nothing
/// of it is in memory. The first process stops inside the send; the next one finds a started try with no outcome,
/// asks the far side the pack's own question and records the send, and nothing is sent by it.
#[test]
fn a_look_up_of_the_packs_own_is_asked_after_a_stop_and_a_reopen() {
    let (m, service) = (Machine::new(), Service::start(vec![send_route(), Route::new("GET", "/messages", |_| Answer::new(200, FOUND))]));
    stopped_inside_its_send(&m, &service);
    let mut host = open(with_pack(reaching(&m, &service, None, Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0))));
    for at in [3_000, 3_100] {
        tick(&m, &mut host, at);
    }
    host.close();
    assert!(seen_as(&service, &[ASKED_AS]), "the look-up alone, shaped from the stored intent: {:?}", methods_and_paths(&service));
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 200, body: FOUND.as_bytes().to_vec(), ..Default::default() })]);
}
