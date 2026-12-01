//! The broker's strip seen from the base host: a far side that says the login back, in the answer of a send and in
//! the answer of a look-up.

use super::*;

/// A route of a far side that says the login it was handed back in its body.
fn says_it_back(method: &str, path: &str) -> Route {
    Route::new(method, path, |seen| Answer::new(200, format!("taken from {}", seen.header("authorization").unwrap_or("nobody"))))
}

/// The promise "no answer keeps a login", through the base host: a far side says the login back, once in the
/// answer of the send and once in the answer of a look-up (the send's own answer came too late); each time the
/// intent of a vault that keeps what was sent keeps an answer that reads in the pack contract's form, with the rest
/// of the body, and neither it nor any row of the vault holds a byte of the login.
#[test]
fn a_far_side_that_says_the_login_back_leaves_an_answer_in_the_contracts_form_with_no_byte_of_the_login() {
    for looked_up in [false, true] {
        let (m, service) = (Machine::new(), Service::start(vec![says_it_back("POST", "/send"), says_it_back("GET", "/sent/*")]));
        if looked_up {
            service.set_for_next(Mode::AnswerTooLate);
        }
        let deadline = if looked_up { Duration::from_secs(2) } else { ANSWERED };
        let mut host = open(reaching(&m, &service, Some("/sent/"), deadline));
        keep_what_was_sent(&mut host);
        keep_and_use(&mut host);
        let report = tick(&m, &mut host, 3_000);
        assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{:?}", report.receipts);
        let seen = service.seen();
        assert_eq!(seen.iter().map(|s| s.method.as_str()).collect::<Vec<_>>(), if looked_up { vec!["POST", "GET"] } else { vec!["POST"] });
        assert!(seen.iter().all(|s| s.header("authorization").is_some_and(|said| holds(said.as_bytes(), ACCESS))), "the far side was handed the login each time");
        host.close();
        let kept = kept_answers(&m);
        let [Some(answer)] = kept.as_slice() else { panic!("one answer in the contract's form: {kept:?}") };
        assert_eq!(answer.status, 200);
        assert!(answer.body.starts_with(b"taken from ") && !holds(&answer.body, ACCESS), "the body is kept and the login is cut out of it: {:?}", String::from_utf8_lossy(&answer.body));
        assert!(!m.a_stored_row_holds(ACCESS), "a row holds the login");
    }
}
