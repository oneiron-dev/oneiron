//! The door of a declared look-up, through the base host (card T12: a port is asked what became of an unknown send
//! only when the request's operation declares a look-up). The pack of `pack_port.rs` sends through an operation
//! that declares one and through an operation that declares none; each time the far side does the work and its
//! answer comes too late, and the far side offers a look-up by the act's id.

use super::pack_port::{POST, POST_LOOKED_UP, install, keep_for_the_pack, pack_call, with_pack};
use super::*;

/// One send of the pack through `verb` whose answer comes too late: the receipts of the tick that sent it, and
/// the methods the service saw after one more tick.
fn sent_and_answered_too_late(verb: Name) -> (Vec<Receipt>, Vec<String>) {
    let routes = vec![Route::new("POST", "/messages/send", |_| Answer::new(202, "queued as 7")), Route::new("GET", "/sent/*", |_| Answer::new(200, "queued as 7"))];
    let (m, service) = (Machine::new(), Service::start(routes));
    // One deadline bounds the send, which is meant to run out, and the look-up, which is answered.
    let opening = with_pack(reaching(&m, &service, Some("/sent/"), Duration::from_secs(2)), &Arc::new(AtomicUsize::new(0)));
    let mut host = open(opening);
    install(&m, &mut host);
    let login = keep_for_the_pack(&mut host, Placement::BearerHeader, ACCESS);
    service.set_for_next(Mode::AnswerTooLate);
    m.at(2_000);
    let (_, receipt) = pack_call(&mut host, "post", verb, &login);
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten);
    let report = tick(&m, &mut host, 2_100);
    tick(&m, &mut host, 2_200);
    (report.receipts, service.seen().iter().map(|seen| seen.method.clone()).collect())
}

/// An operation that declares a look-up: the port asks the far side for the act's id, with no second send, and
/// the send is recorded as sent.
#[test]
fn a_packs_unknown_send_is_looked_up_when_its_operation_declares_a_look_up() {
    let (receipts, seen) = sent_and_answered_too_late(POST_LOOKED_UP);
    assert_eq!(seen, ["POST", "GET"], "one send, one look-up");
    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{receipts:?}");
}

/// An operation that declares none: the far side is not asked, though this host could ask it; nothing is sent
/// again, the outcome stays unknown and the Owner is asked.
#[test]
fn a_packs_unknown_send_is_not_looked_up_when_its_operation_declares_none() {
    let (receipts, seen) = sent_and_answered_too_late(POST);
    assert_eq!(seen, ["POST"], "no look-up, no second send");
    let unknown = core_gate::effect::words::SEND_OUTCOME_UNKNOWN;
    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::Held && r.word == Some(unknown.clone())), "{receipts:?}");
}
