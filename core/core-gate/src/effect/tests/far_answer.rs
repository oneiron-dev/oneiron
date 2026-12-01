//! The far side's answer in the pack contract's form (`core_pack_api::FarAnswer`), for an effect outside: its
//! status says whether the far side took the request.

use super::*;
use core_pack_api::FarAnswer;

fn answered(status: u16) -> SendOutcome {
    SendOutcome::Sent { answer: FarAnswer { status, body: b"the far side's words".to_vec() }.encode() }
}

/// The promise: an effect is recorded as sent only when the far side took it. A status of the 2xx class is sent,
/// with the answer kept in the contract's form; a 4xx is failed, and the hold goes back; with any other nobody can
/// tell, so the send is looked up and not sent again (GA-5: "it doesn't really make sense to just retry").
#[test]
fn t12_the_far_sides_status_says_whether_an_effect_was_taken() {
    let outcome_at = |status: u16| {
        let script = Script::new().on_send(vec![answered(status)]).on_look_up(vec![LookUp::CannotTell]);
        let mut g = gate(&script);
        let hold = hold_for(&mut g, "act");
        journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
        tick(&mut g, 1_000);
        (intent(&g, key("act", 0)), hold_state(&g, &hold), script.sends(), script.look_ups())
    };
    let (taken, hold, sends, look_ups) = outcome_at(200);
    let Some(IntentOutcome::Sent { answer }) = taken.outcome else { panic!("a 2xx is sent: {:?}", taken.outcome) };
    assert_eq!(FarAnswer::read(&answer).map(|far| far.status), Some(200), "the answer is kept in the contract's form");
    assert_eq!((hold, sends, look_ups), (HoldState::Spent, 1, 0));

    let (refused, hold, sends, look_ups) = outcome_at(403);
    assert!(matches!(&refused.outcome, Some(IntentOutcome::Failed { word, before_send: false, why }) if *word == words::SEND_FAILED && why.contains("403")), "{:?}", refused.outcome);
    assert_eq!((hold, sends, look_ups), (HoldState::GivenBack, 1, 0));

    let (unsure, hold, sends, look_ups) = outcome_at(503);
    assert_eq!((unsure.outcome, unsure.state), (None, IntentState::Unknown), "nobody can tell: no outcome yet");
    assert_eq!((hold, sends, look_ups), (HoldState::Held, 1, 1), "looked up once, not sent again, the hold stays");
}

/// The pack contract's request (the mail design, gap mail-3): the query and the request's own headers a body puts in
/// its frame reach the port in the wire request, beside the host, the method, the path and the body.
#[test]
fn mail_3_the_query_and_the_requests_own_headers_reach_the_port() {
    let script = Script::new();
    let mut g = gate(&script);
    let frame = RequestFrame {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/send".into(),
        query: vec![("uploadType".into(), "media".into())],
        headers: vec![("content-type".into(), "message/rfc822".into())],
        body: b"hello".to_vec(),
        login: None,
    };
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[OutsideRequest::new(SMTP, frame.encode())], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    let wire = script.last_wire();
    assert_eq!((wire.destination, wire.method, wire.path, wire.payload), (frame.host, frame.method, frame.path, frame.body));
    assert_eq!((wire.query, wire.headers, wire.header), (frame.query, frame.headers, None), "and no login was placed, for none was named");
}

/// The broker strips the login from the BODY of an answer in the contract's form and frames the answer again: the
/// answer kept with the outcome of an effect still reads as that form, with its status, and no row holds the login.
#[test]
fn mail_3_a_framed_answer_that_says_the_login_back_is_stripped_in_its_body_and_still_reads() {
    let said_back = FarAnswer { status: 200, body: [b"you sent Bearer ".as_slice(), FAKE_KEY.as_bytes(), b" and it was taken"].concat() }.encode();
    let script = Script::new().on_send(vec![SendOutcome::Sent { answer: said_back }]);
    let mut g = gate(&script);
    let secret = kept_secret(&mut g);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request_with_secret(secret, "account")], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    let Some(IntentOutcome::Sent { answer }) = intent(&g, key("act", 0)).outcome else { panic!("sent") };
    let far = FarAnswer::read(&answer).expect("the stripped answer is still the contract's form");
    assert_eq!(far.status, 200);
    assert!(far.body.starts_with(b"you sent Bearer ") && far.body.ends_with(b" and it was taken"), "the rest of the body is whole");
    for (k, r) in g.store.snapshot().raw_rows() {
        assert!(!contains(&r.body, FAKE_KEY.as_bytes()), "no row holds the login: {}", k.table);
    }
}
