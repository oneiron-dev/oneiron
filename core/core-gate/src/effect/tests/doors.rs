//! The doors a request passes before it leaves or is journalled (card T12, "What a port call answers" and "The
//! bound envelope"; DESIGN.md 3.16): a read outside is a request its pack sorts as a read; a send to people has its
//! envelope; a request carries no login of its own; an answer that is not text is screened for known values.

use super::*;
use core_pack_api::{PortCall};

fn frame_of(method: &str, path: &str, headers: Vec<(String, String)>, body: &[u8]) -> Vec<u8> {
    RequestFrame { host: "smtp.example".into(), method: method.into(), path: path.into(), headers, body: body.to_vec(), ..RequestFrame::default() }.encode()
}

fn read(g: &mut Gate, call: &str, request: &[u8]) -> Result<Vec<u8>, Refusal> {
    let operation = PortCall::new(SMTP, Name::new("mail.smtp.status"));
    read_outside(g, &header(call, MAIL_SEND, Origin::Host), None, &operation, 0, request, false, times(100))
}

/// Need BROWSER-N6, the run-again guard of a marked read: it is known by its port, operation and request, not by its
/// number in the run. Run again, a body that makes one read more before the marked one finds it left and it does not
/// leave a second time; a marked read of another request that never left leaves, at the number the first one had.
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

/// A later try that the door refuses, after a try that was sent and that nobody could tell the end of, is not
/// recorded as "nothing left": the pack's table loses the row of its send between the two tries of a verb that is
/// sent again by its declaration. The intent is closed as not confirmed, its hold stays held (LN-5), and nothing
/// is sent a second time.
#[test]
fn a_later_try_refused_at_the_door_after_a_send_nobody_could_tell_is_closed_as_not_confirmed() {
    let script = Script::new().on_send(vec![SendOutcome::Unknown]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    journal_act(&mut g, &header("act", MAIL_SEND_IDEMPOTENT, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    assert_eq!((script.sends(), intent(&g, key("act", 0)).state), (1, IntentState::IntentWritten), "sent once, its end unknown: it may be sent again");
    g.tables = Arc::new(tables_declaring(false));
    let report = tick(&mut g, 2_000);
    assert!(report.refused.iter().any(|r| r.word == words::REQUEST_NOT_DECLARED), "the refusal is reported: {:?}", report.refused);
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::NotConfirmed), "a try did leave: nobody can tell");
    assert_eq!(hold_state(&g, &hold), HoldState::Held, "LN-5: not confirmed is never given back");
    assert_eq!(script.sends(), 1, "and nothing is sent again");
}

/// A login reaches a request by its handle, placed by the broker. A request whose own headers name the header a
/// login is placed in, or whose bytes hold a value the keystore knows (in its body, in a header, or as bytes that
/// are no frame), is refused at the door a body hands it in; one that carries none passes. A request journalled
/// past that door whose headers name the header of its own login fails before it is sent.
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[named], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    assert_eq!(script.sends(), 0, "it is not sent");
    assert!(matches!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Failed { ref word, before_send: true, .. }) if *word == words::REQUEST_CARRIES_LOGIN), "{:?}", intent(&g, key("act", 0)).outcome);
}

/// The intent is kept in the stored form, read by the one strict reader: its bytes name every field, so a field
/// added with a default is left out when it says nothing and a row written before it reads on. An intent of the
/// Gate's own (no operation, no envelope, no declared look-up) does not name the three fields card T12 added, and
/// reads back whole; one that names them reads back whole too.
#[test]
fn t12_an_intent_is_a_stored_form_and_a_field_that_says_nothing_is_not_in_its_bytes() {
    let script = Script::new();
    let mut g = gate(&script);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
    let named = OutsideRequest { look_up: Some(true), operation: Some(Name::new("mail.smtp.send")), ..request(b"hello") };
    journal_act(&mut g, &header("named", MAIL_SEND, Origin::Host), &[named], None, &JournalFacts::default(), 110);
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

/// Guards an unframed port answer being recorded as a delivered send.
#[test]
fn an_unframed_port_answer_is_unknown_not_sent() {
    let unframed = || b"ok".to_vec();
    let script = Script::new()
        .on_send(vec![SendOutcome::Sent { answer: unframed() }])
        .on_look_up(vec![LookUp::Sent { answer: unframed() }]);
    let mut g = gate(&script);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    let row = intent(&g, key("act", 0));
    assert!(row.outcome.is_none(), "not recorded as sent: {:?}", row.outcome);
    assert_eq!((script.sends(), script.look_ups()), (1, 1), "unknown: looked up, not sent again");
    assert!(row.ask.is_some(), "the look-up's bytes are no form either: the Owner is asked");
}

// Guards against a kept value echoed between non-text bytes being stored raw.
#[test]
fn a_known_value_in_an_answer_that_is_not_text_is_masked_before_the_answer_is_kept() {
    let body = [&[0xff, 0xfe, 0x00][..], FAKE_KEY.as_bytes(), &[0xff, 0x80][..]].concat();
    let script = Script::new().on_send(vec![SendOutcome::Sent { answer: core_pack_api::FarAnswer { status: 200, body, ..Default::default() }.encode() }]);
    let mut g = gate(&script);
    keep_what_was_sent(&mut g);
    kept_secret(&mut g);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    let Some(IntentOutcome::Sent { answer }) = intent(&g, key("act", 0)).outcome else { panic!("sent") };
    let far = core_pack_api::FarAnswer::read(&answer).expect("the screened answer is still the contract's form");
    assert!(far.body.starts_with(&[0xff, 0xfe, 0x00]) && far.body.ends_with(&[0xff, 0x80]), "the bytes that are no text stay: {:?}", far.body);
    for (k, r) in g.store.snapshot().raw_rows() {
        assert!(!contains(&r.body, FAKE_KEY.as_bytes()), "no row holds the known value: {}", k.table);
    }
}
