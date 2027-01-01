use super::*;
use core_pack_api::PortCall;

fn frame_of(method: &str, path: &str, headers: Vec<(String, String)>, body: &[u8]) -> Vec<u8> {
    RequestFrame { host: "smtp.example".into(), method: method.into(), path: path.into(), headers, body: body.to_vec(), ..RequestFrame::default() }.encode()
}

// BROWSER-N6 identifies a read across retries by its port, operation and request.
#[test]
fn a_marked_read_leaves_once_for_its_act_whatever_its_number_in_a_run_again() {
    let script = Script::new();
    let mut g = gate(&script);
    let operation = PortCall::new(SMTP, Name::new("mail.smtp.status"));
    let read_marked = |g: &mut Gate, number: u16, body: &[u8]| {
        read_outside(g, &header("act", MAIL_SEND, Origin::Host), None, &operation, number, &frame_of("GET", "/status", Vec::new(), body), true, times(100))
    };
    read_marked(&mut g, 0, b"").expect("the marked read leaves once");
    let again = read_marked(&mut g, 1, b"").expect_err("run again with one read more before it");
    assert_eq!((again.word, script.sends()), (words::SEND_NOT_CONFIRMED, 1), "not sent a second time");
    read_marked(&mut g, 0, b"another request").expect("a marked read that never left leaves, at the first one's number");
    assert_eq!(script.sends(), 2);
    // Its number was taken by the first read: it is recorded all the same, so a third run does not send it again.
    let third = read_marked(&mut g, 0, b"another request").expect_err("run again a third time");
    assert_eq!((third.word, script.sends()), (words::SEND_NOT_CONFIRMED, 2), "the second marked read left once");
}

#[test]
fn a_later_try_refused_at_the_door_after_a_send_nobody_could_tell_is_closed_as_not_confirmed() {
    let script = Script::new().on_send(vec![SendOutcome::Unknown]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    let h = header("act", MAIL_SEND_IDEMPOTENT, Origin::Host);
    journal_act(&mut g, &h, &[request(b"hello")], Some(hold), 100);
    tick(&mut g, 1_000);
    assert_eq!((script.sends(), intent(&g, key("act", 0)).state), (1, IntentState::IntentWritten), "sent once, its end unknown: it may be sent again");
    g.tables = Arc::new(tables_for(mail::declaration(false)));
    let report = tick(&mut g, 2_000);
    assert!(report.refused.iter().any(|r| r.word == words::REQUEST_NOT_DECLARED), "the refusal is reported: {:?}", report.refused);
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::NotConfirmed), "a try did leave: nobody can tell");
    assert_eq!(hold_state(&g, &hold), HoldState::Held, "LN-5: not confirmed is never given back");
    assert_eq!(script.sends(), 1, "and nothing is sent again");
}

#[test]
fn mail_3_a_request_that_carries_a_login_of_its_own_is_refused_before_it_is_journalled_or_sent() {
    let script = Script::new();
    let mut g = gate(&script);
    let secret = kept_secret(&mut g);
    let cases = [
        ("the login's header", frame_of("POST", "/send", vec![("Authorization".into(), "Bearer anything".into())], b"hello")),
        ("a known value in the body", frame_of("POST", "/send", Vec::new(), &[b"key=".as_slice(), FAKE_KEY.as_bytes()].concat())),
        ("a known value in a header", frame_of("POST", "/send", vec![("x-api-key".into(), FAKE_KEY.into())], b"hello")),
        ("a known value in bytes that are no frame", [&[0xff][..], FAKE_KEY.as_bytes()].concat()),
    ];
    for (what, request) in cases {
        assert_eq!(clean_request(&g, &request).expect_err(what).word, words::REQUEST_CARRIES_LOGIN, "{what}");
    }
    clean_request(&g, &frame_of("POST", "/send", vec![("content-type".into(), "text/plain".into())], b"hello")).expect("a request with no login of its own passes");

    let mut named = request_with_secret(secret, "account");
    let mut frame = RequestFrame::read(&named.request).expect("the bench's request is a frame");
    frame.headers = vec![("AUTHORIZATION".into(), "Bearer of the pack's own".into())];
    named.request = frame.encode();
    queue(&mut g, "act", named, None, 100);
    tick(&mut g, 1_000);
    assert_eq!(script.sends(), 0, "it is not sent");
    failed_before_send(&g, key("act", 0), words::REQUEST_CARRIES_LOGIN);
}

// T12 added optional fields. Older intents must still round-trip byte for byte.
#[test]
fn t12_an_intent_is_a_stored_form_and_a_field_that_says_nothing_is_not_in_its_bytes() {
    let script = Script::new();
    let mut g = gate(&script);
    queue(&mut g, "act", request(b"hello"), None, 100);
    let named = OutsideRequest { look_up: Some(true), operation: Some(Name::new("mail.smtp.send")), ..request(b"hello") };
    queue(&mut g, "named", named, None, 110);
    let view = g.store.snapshot();
    let plain = view.get(&key("act", 0).row_key()).expect("the intent is stored");
    assert_eq!(plain.body.first(), Some(&core_rows::form::FORM_V1), "the stored form, version 1");
    for field in [&b"look_up"[..], b"operation"] {
        assert!(!contains(&plain.body, field), "a field that says nothing is not in the bytes");
    }
    let row = plain.read_in_form::<IntentRow>().expect("it reads without the fields it does not name");
    assert_eq!((row.look_up, row.operation.clone(), row.bound.clone()), (None, None, None));
    assert_eq!(core_rows::form::encode(&row).expect("it has a stored form"), plain.body, "and is written again unchanged");
    let with = view.get(&key("named", 0).row_key()).expect("the intent is stored");
    assert!(contains(&with.body, b"look_up") && contains(&with.body, b"operation"));
    assert_eq!(with.read_in_form::<IntentRow>().expect("it reads").look_up, Some(true));
}

#[test]
fn an_unframed_port_answer_is_unknown_not_sent() {
    let unframed = || b"ok".to_vec();
    let script = Script::new()
        .on_send(vec![SendOutcome::Sent { answer: unframed() }])
        .on_look_up(vec![LookUp::Sent { answer: unframed() }]);
    let mut g = gate(&script);
    queue(&mut g, "act", request(b"hello"), None, 100);
    tick(&mut g, 1_000);
    let row = intent(&g, key("act", 0));
    assert!(row.outcome.is_none(), "not recorded as sent: {:?}", row.outcome);
    assert_eq!((script.sends(), script.look_ups()), (1, 1), "unknown: looked up, not sent again");
    assert!(row.ask.is_some(), "the look-up's bytes are no form either: the Owner is asked");
}

#[test]
fn a_known_value_in_an_answer_that_is_not_text_is_masked_before_the_answer_is_kept() {
    let body = [&[0xff, 0xfe, 0x00][..], FAKE_KEY.as_bytes(), &[0xff, 0x80][..]].concat();
    let far = kept_far_answer(&body, |_| request(b"hello"));
    assert!(far.body.starts_with(&[0xff, 0xfe, 0x00]) && far.body.ends_with(&[0xff, 0x80]), "the bytes that are no text stay: {:?}", far.body);
}
