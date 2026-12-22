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
