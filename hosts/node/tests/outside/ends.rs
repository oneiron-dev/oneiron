//! How a send ends when the far side does not answer one whole answer the host can hold: every end the port's file
//! promises (`src/outside/http.rs`), against a route whose bytes the service writes as they are.

use super::*;

const UNKNOWN: Name = core_gate::effect::words::SEND_OUTCOME_UNKNOWN;

pub(super) fn answer(lines: &str, body: &[u8]) -> Vec<u8> {
    [format!("HTTP/1.1 200 -\r\n{lines}\r\n").as_bytes(), body].concat()
}

/// One use of the kept login against a far side that writes `written` and closes, in a vault that keeps what was
/// sent: the receipts of the tick that sent it, and what the intent keeps as the answer.
fn ends_as(written: Vec<u8>) -> (Vec<Receipt>, Vec<Option<FarAnswer>>) {
    let route = Route::new("POST", "/send", move |_| Answer::as_written(written.clone()));
    let (m, service) = (Machine::new(), Service::start(vec![route]));
    let mut host = open(reaching(&m, &service, None, ANSWERED));
    keep_what_was_sent(&mut host);
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert_eq!(service.seen().len(), 1, "the request left once");
    host.close();
    (report.receipts, kept_answers(&m))
}

fn ends_unknown(what: &str, written: Vec<u8>) {
    let (receipts, kept) = ends_as(written);
    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::Held && r.word == Some(UNKNOWN)), "{what}: {receipts:?}");
    assert_eq!(kept, [None], "{what}: no answer is kept");
}
