//! The doors a request passes before it leaves or is journalled (card T12, "What a port call answers" and "The
//! bound envelope"; DESIGN.md 3.16): a read outside is a request its pack sorts as a read; a send to people has its
//! envelope; a request carries no login of its own; an answer that is not text is screened for known values.

use super::*;
use core_pack_api::{FarAnswer, PortCall};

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

/// The reach of a port call comes from the declared operation, but the method and the path are the body's. A
/// request the pack's own table of request classes sorts as a send, one no row covers, and bytes that are no frame
/// do not travel as a read outside: nothing leaves and no leaving is recorded. A request sorted as a read leaves.
#[test]
fn t12_a_request_the_packs_table_does_not_sort_as_a_read_does_not_travel_as_a_read_outside() {
    let script = Script::new();
    let mut g = gate(&script);
    let cases = [("a send", frame_of("POST", "/send", Vec::new(), b"hello")), ("a shape no row covers", frame_of("DELETE", "/mailbox", Vec::new(), b"")), ("bytes that are no frame", b"opaque".to_vec())];
    for (what, request) in cases {
        let refusal = read(&mut g, what, &request).expect_err(what);
        assert_eq!(refusal.word, words::READ_NOT_A_READ, "{what}: {refusal:?}");
    }
    assert_eq!(script.sends(), 0, "nothing left");
    assert!(g.store.snapshot().scan(&crate::kinds::TABLE_READ_LEFT, &[]).is_empty(), "and no leaving was recorded");
    read(&mut g, "a read", &frame_of("GET", "/status", Vec::new(), b"")).expect("a request sorted as a read leaves");
    assert_eq!(script.sends(), 1);
}

/// At the send, as at the door: an effect is judged at each use against its pack's own declared requests, as a
/// login's use is. An intent whose request no row of the pack's table covers (journalled before the table changed)
/// is refused before the send with the word of the door, and nothing leaves; the declared request beside it does.
#[test]
fn an_intent_whose_request_its_pack_did_not_declare_is_refused_before_the_send() {
    let script = Script::new();
    let mut g = gate(&script);
    let undeclared = RequestFrame { host: "other.example".into(), method: "POST".into(), path: "/in".into(), body: b"a private row".to_vec(), ..RequestFrame::default() };
    journal_act(&mut g, &header("elsewhere", MAIL_SEND, Origin::Host), &[OutsideRequest::new(SMTP, undeclared.encode())], None, &JournalFacts::default(), 100);
    journal_act(&mut g, &header("declared", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 110);
    for at in [1_000, 1_100, 1_200] {
        tick(&mut g, at);
    }
    let refused = intent(&g, key("elsewhere", 0)).outcome;
    assert!(matches!(&refused, Some(IntentOutcome::Failed { before_send: true, word, .. }) if *word == words::REQUEST_NOT_DECLARED), "{refused:?}");
    assert_eq!((script.sends(), script.last_wire().destination.as_str()), (1, "smtp.example"), "the declared request alone left");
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

/// A verb that reads recipients sends to people: an effect outside it asks for with no envelope is not journalled.
/// A verb that reads none journals without one.
#[test]
fn t12_a_verb_that_reads_recipients_journals_no_effect_outside_without_its_envelope() {
    let script = Script::new();
    let g = gate(&script);
    let h = header("act", MAIL_SEND, Origin::Host);
    let to_people = JournalFacts { reads_recipients: true, ..JournalFacts::default() };
    let refusal = journal_with(&g.store.snapshot(), &h, &[request(b"hello")], None, &to_people, times(100)).expect_err("no envelope, no journal");
    assert_eq!(refusal.word, words::ENVELOPE_MISSING);
    journal_with(&g.store.snapshot(), &h, &[request(b"hello")], None, &JournalFacts::default(), times(100)).expect("a verb that reads no recipients journals without one");
}

/// DESIGN.md 3.16: an answer whose body is not text is screened too. The keystore knows a value this request did
/// not use; the far side says it back between bytes that are no text. The kept answer still reads in the contract's
/// form, its other bytes are whole, and no row holds the value.
#[test]
fn mail_3_a_known_value_in_an_answer_that_is_not_text_is_masked_before_the_answer_is_kept() {
    let body = [&[0xff, 0xfe, 0x00][..], FAKE_KEY.as_bytes(), &[0xff, 0x80][..]].concat();
    let script = Script::new().on_send(vec![SendOutcome::Sent { answer: FarAnswer { status: 200, body, ..Default::default() }.encode() }]);
    let mut g = gate(&script);
    keep_what_was_sent(&mut g);
    kept_secret(&mut g);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    let Some(IntentOutcome::Sent { answer }) = intent(&g, key("act", 0)).outcome else { panic!("sent") };
    let far = FarAnswer::read(&answer).expect("the screened answer is still the contract's form");
    assert!(far.body.starts_with(&[0xff, 0xfe, 0x00]) && far.body.ends_with(&[0xff, 0x80]), "the bytes that are no text stay: {:?}", far.body);
    for (k, r) in g.store.snapshot().raw_rows() {
        assert!(!contains(&r.body, FAKE_KEY.as_bytes()), "no row holds the known value: {}", k.table);
    }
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

/// Card T12: an operation declares whether the far side can be asked what became of a request, and the intent
/// freezes that word. An unknown send through an operation that declares no look-up is not looked up, whatever the
/// port could say: the Owner is asked. Through one that declares it, the port is asked once and its answer recorded.
#[test]
fn t12_a_port_is_asked_what_became_of_a_send_only_when_its_operation_declares_a_look_up() {
    let found = || LookUp::Sent { answer: framed(b"found 42") };
    let through = |look_up: bool| OutsideRequest { look_up: Some(look_up), operation: Some(Name::new("mail.smtp.send")), ..request(b"hello") };

    let script = Script::new().on_send(vec![SendOutcome::Unknown]).on_look_up(vec![found()]);
    let mut g = gate(&script);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[through(false)], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 0), "no look-up is declared: the port is not asked");
    let waits = intent(&g, key("act", 0));
    assert!(waits.look_up == Some(false) && waits.outcome.is_none() && waits.ask.is_some(), "nobody can tell: the Owner is asked ({:?}, {:?})", waits.state, waits.outcome);

    let script = Script::new().on_send(vec![SendOutcome::Unknown]).on_look_up(vec![found()]);
    let mut g = gate(&script);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[through(true)], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 1), "a declared look-up is made once");
    assert!(matches!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Sent { .. })), "and what it found is the outcome");
}

/// A port answers in the contract's form (`core_pack_api::FarAnswer`). Bytes that are not that form are no success:
/// an effect outside is unknown (looked up, and with a look-up that says nothing readable either the Owner is
/// asked; it is not recorded as sent and not sent again), and a read outside is refused, for its body has nothing
/// it can read.
#[test]
fn t12_a_ports_answer_that_is_not_the_contracts_form_is_no_success() {
    let unframed = || b"ok".to_vec();
    let script = Script::new().on_send(vec![SendOutcome::Sent { answer: unframed() }]).on_look_up(vec![LookUp::Sent { answer: unframed() }]);
    let mut g = gate(&script);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    let row = intent(&g, key("act", 0));
    assert!(row.outcome.is_none(), "not recorded as sent: {:?}", row.outcome);
    assert_eq!((script.sends(), script.look_ups()), (1, 1), "unknown: looked up, not sent again");
    assert!(row.ask.is_some(), "the look-up's bytes are no form either: the Owner is asked");

    let script = Script::new().on_send(vec![SendOutcome::Sent { answer: unframed() }]);
    let mut g = gate(&script);
    let refusal = read(&mut g, "a read", &frame_of("GET", "/status", Vec::new(), b"")).expect_err("no answer its body can read");
    assert_eq!(refusal.word, words::READ_OUTCOME_UNKNOWN);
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

/// A later declaration of `mail`, installed and switched on in the store, in which `mail.send` names an entry that
/// hears its outcomes; the table of verbs in force is built again from it (the pack's body is not on this machine).
fn mail_names_an_entry_now(g: &mut Gate) -> Name {
    let entry = Name::new("mail.on_outcome");
    let mut core = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
    core.body = BodyForm::Compiled;
    let mut mail = Declaration::new(MAIL, Version::new(1, 1, 0));
    mail.body = BodyForm::Compiled;
    let effect = Name::new("mail.message_sent");
    mail.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    let verb = |name: Name| VerbDecl::write(name, Name::new("mail.message"), Name::new("mail.sent"), classes::OUTBOUND_SEND, core_pack_api::Undo::OneWay, &[effect.clone()]);
    let mut send = verb(MAIL_SEND);
    send.on_outcome = Some(entry.clone());
    mail.verbs = vec![send, VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..verb(entry.clone()) }];
    mail.grant_asked.powers.insert(entry.clone());
    let (_, installed) = core_pack::install(&g.store.snapshot(), &mail, place()).expect("the install's rows");
    commit_rows(g, installed, 200);
    let passed = core_pack::Verdict { hash: mail.content_hash(), passed: true };
    let on = core_pack::record_verdict(&g.store.snapshot(), &MAIL, passed, place()).expect("the verdict's rows");
    commit_rows(g, on, 201);
    let later = crate::tables::put_together(&core, &[mail]).expect("the later tables put together");
    g.verbs = Arc::new(crate::verbs::build_verb_table(&later, &[], &[], &g.store.snapshot()).expect("the table of verbs built again"));
    entry
}

/// Card T12: who hears an outcome is frozen at the bind. A pack's port call (its request names its operation)
/// whose verb named no outcome entry froze "no entry hears it": a later declaration that names one gets nothing of
/// that intent, at its first move and at the commit that records its outcome. A request of the Gate's own (no
/// operation) froze nothing at the bind, and is told by the table of verbs in force at its first move.
#[test]
fn t12_a_port_call_whose_verb_named_no_outcome_entry_gets_none_from_a_later_declaration() {
    let script = Script::new();
    let mut g = gate(&script);
    let through_an_operation = OutsideRequest { operation: Some(Name::new("mail.smtp.send_once")), ..request(b"hello") };
    journal_act(&mut g, &header("a port call", MAIL_SEND, Origin::Host), &[through_an_operation], None, &JournalFacts::default(), 100);
    journal_act(&mut g, &header("the gate's own", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 101);
    assert_eq!((intent(&g, key("a port call", 0)).told, intent(&g, key("the gate's own", 0)).told), (None, None), "neither names an entry at the bind");

    let entry = mail_names_an_entry_now(&mut g);
    assert_eq!(g.verbs.get(&MAIL_SEND).and_then(|row| row.entry.decl.on_outcome.clone()), Some(entry.clone()), "the table of verbs in force names an entry for the verb");
    tick(&mut g, 1_000);
    let (port_call, own) = (intent(&g, key("a port call", 0)), intent(&g, key("the gate's own", 0)));
    assert!(matches!(port_call.outcome, Some(IntentOutcome::Sent { .. })) && matches!(own.outcome, Some(IntentOutcome::Sent { .. })), "both outcomes are recorded");
    assert_eq!(port_call.told, None, "the port call's intent still names none");
    assert_eq!(own.told, Some(super::super::rows::ToldTo { pack: MAIL, entry }), "the Gate's own request is told by the table in force");
}
