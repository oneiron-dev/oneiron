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

/// The promise "a far side never stops the host": an answer whose head names a length the host cannot hold (the
/// largest number a machine counts to, a number above it, a length above the largest answer handed in at open)
/// ends the send as "outcome unknown", and the tick returns.
#[test]
fn a_length_the_host_cannot_hold_ends_the_send_as_outcome_unknown_and_the_host_goes_on() {
    ends_unknown("the largest number", answer("Content-Length: 18446744073709551615\r\n", b"queued"));
    ends_unknown("above every number", answer("Content-Length: 99999999999999999999999999\r\n", b"queued"));
    ends_unknown("above the largest answer", answer(&format!("Content-Length: {LARGEST_ANSWER}\r\n"), b"queued"));
}

/// The four other ends of the port's file: an answer above the largest answer, an answer in a transfer coding the
/// host does not decode (every one but "chunked" alone) and a body cut short are "outcome unknown" (bytes left, no
/// whole answer came back); an answer that names no length ends where the far side closes and is kept whole.
#[test]
fn an_answer_too_large_in_a_transfer_coding_or_cut_short_is_unknown_and_one_with_no_length_ends_at_close() {
    ends_unknown("above the largest answer", answer("", &vec![b'a'; LARGEST_ANSWER]));
    ends_unknown("a transfer coding this host does not decode", answer("Transfer-Encoding: gzip, chunked\r\n", b"6\r\nqueued\r\n0\r\n\r\n"));
    ends_unknown("a body cut short", answer("Content-Length: 10\r\n", b"queued"));
    let (receipts, kept) = ends_as(answer("", b"queued"));
    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{receipts:?}");
    assert_eq!(kept, [Some(FarAnswer { status: 200, body: b"queued".to_vec(), ..Default::default() })]);
}

/// The promise "a coded answer is not read": an answer whose head names a content coding is "outcome unknown", as
/// one in a transfer coding is (a login said back inside a coding would pass the broker's strip unseen); the
/// coding "identity" is no coding, and its answer is kept whole.
#[test]
fn an_answer_in_a_content_coding_is_unknown_and_identity_is_kept_whole() {
    ends_unknown("a content coding", answer("Content-Encoding: gzip\r\nContent-Length: 6\r\n", b"queued"));
    ends_unknown("two codings, in other letters", answer("content-encoding: identity, br\r\nContent-Length: 6\r\n", b"queued"));
    let (receipts, kept) = ends_as(answer("Content-Encoding: identity\r\nContent-Length: 6\r\n", b"queued"));
    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{receipts:?}");
    assert_eq!(kept, [Some(FarAnswer { status: 200, body: b"queued".to_vec(), ..Default::default() })]);
}

/// The door of HTTP's answers with no body, through the host: an answer 204 whose head names a length is whole at
/// the end of its head and is kept with an empty body, where the host waited for a body and said "unknown"; an
/// interim answer before the answer is passed over.
#[test]
fn an_answer_with_no_body_by_the_rules_of_http_is_kept_whole_and_an_interim_answer_is_passed_over() {
    let (receipts, kept) = ends_as(b"HTTP/1.1 204 -\r\nContent-Length: 10\r\n\r\n".to_vec());
    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{receipts:?}");
    assert_eq!(kept, [Some(FarAnswer { status: 204, body: Vec::new(), ..Default::default() })]);
    let (receipts, kept) = ends_as([b"HTTP/1.1 100 Continue\r\n\r\n".as_slice(), &answer("Content-Length: 6\r\n", b"queued")].concat());
    assert!(receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{receipts:?}");
    assert_eq!(kept, [Some(FarAnswer { status: 200, body: b"queued".to_vec(), ..Default::default() })]);
}
