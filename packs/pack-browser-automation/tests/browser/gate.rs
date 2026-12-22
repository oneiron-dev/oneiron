//! The sentences of the pack's gate (the brief's section 6), the CLIENT'S side of each, through the base host and
//! the real Gate against the scripted stand-in of the driver's contract. Every act goes through `open`, `call`
//! and `tick`: no Grant is given by hand and no hold is lifted by hand. A sentence's half that needs a running
//! guest is not proved here; the pack's notes say so sentence by sentence.

use crate::harness::*;
use core_gate::host::CallAnswer;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::decls::setting::Value;
use core_pack_api::base::register::Name;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_secret::KeyHandle;
use pack_browser_automation::forms::{Act, FillArgs, OfferArgs, PictureArgs, PictureTrigger, ReleaseArgs, SeatHolder, SeatRef, SeatSeen, SiteAction};
use pack_browser_automation::{keys, kinds, verbs, words};

fn row<'p>(page: &'p pack_browser_automation::forms::Observed, name: &str) -> &'p pack_browser_automation::forms::ObservedRow {
    page.rows.iter().find(|row| row.name == name).expect("the page shows the row")
}

#[test]
fn observe_and_act_nothing_asks_the_password_reads_as_masked_and_each_act_leaves_a_receipt() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let page = vault.observed(Some(member), seat);
    // The field the driver marked keeps its mark; the card number the driver left readable is masked by the client.
    assert_eq!((row(&page, "Password").value.as_deref(), row(&page, "Password").secret.as_ref().map(|kind| kind.as_str())), (Some("[secret sc1]"), Some("password")));
    assert_eq!((row(&page, "Card number").value.as_deref(), row(&page, "Card number").secret.as_ref().map(|kind| kind.as_str()), page.masked_here), (Some("[secret]"), Some("card"), 1));
    assert_eq!(page.origin.as_deref(), Some(SITE));
    // Each row says the verb a click of it goes under.
    let press = |name: &str| row(&page, name).press.clone();
    assert_eq!((press("Help"), press("Send message"), press("Publish post")), (None, Some(verbs::PRESS_SEND), Some(verbs::PRESS_PUBLISH)));
    assert_eq!((press("Delete account"), press("Pay now"), press("")), (Some(verbs::PRESS_DESTRUCTIVE), Some(verbs::PRESS_PAY), None));
    // A click of a row of no class and a typed line of plain text: done at once, nothing asks, each with a receipt.
    let click = vault.act(Some(member), seat, Act::Click { target: "e1".into() });
    let (_, receipt) = done(click, &verbs::ACT);
    assert_eq!(receipt.verb, verbs::ACT);
    let typed = vault.act(Some(member), seat, Act::Type { target: "e2".into(), text: "bob@example.org".into(), clear: true });
    done(typed, &verbs::ACT);
    assert!(vault.open_asks().is_empty(), "nothing asks");
    vault.ticks(4);
    assert_eq!(vault.acts_seen(), 2, "each act reached the driver once");
    let steps = vault.steps(Some(member), seat);
    assert_eq!(steps.iter().map(|step| (step.sequence, step.verb.clone(), step.state.clone(), step.control.clone())).collect::<Vec<_>>(), [(1, verbs::ACT, words::ACTED, Some("Help".to_string())), (2, verbs::ACT, words::ACTED, Some("Email".to_string()))]);
    // The typed text and the card number the page holds are in no stored row once the acts are settled.
    assert!(vault.tables_holding(CARD.as_bytes()).is_empty() && vault.tables_holding(b"bob@example.org").is_empty());
}

#[test]
fn a_send_button_refuses_act_with_use_press_verb_and_press_send_leaves_one_step_with_a_picture_that_names_what_set_its_press() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let refusal = refused(vault.act(Some(member), seat, Act::Click { target: "e5".into() }));
    assert_eq!(refusal.word, words::USE_PRESS_VERB);
    assert!(refusal.why.contains("browser.send") && refusal.why.contains(verbs::PRESS_SEND.as_str()), "the refusal names the class and its verb: {}", refusal.why);
    // A press under the verb of another class is refused the same way: never under a weaker one. (The Owner's own
    // send goes with no ask, so the body's refusal is seen at once.)
    for (verb, target, right) in [(verbs::PRESS_SEND, "e8", verbs::PRESS_PAY), (verbs::PRESS_SEND, "e6", verbs::PRESS_DESTRUCTIVE), (verbs::PRESS_PUBLISH, "e5", verbs::PRESS_SEND), (verbs::PRESS_SEND, "e1", verbs::ACT)] {
        let weaker = refused(vault.press(None, verb, seat, target));
        assert!(weaker.word == words::USE_PRESS_VERB && weaker.why.contains(right.as_str()), "{}", weaker.why);
    }
    assert_eq!((vault.acts_seen(), vault.presses_seen()), (0, 0), "nothing reached the driver");
    // The press meets the mode of its class: a member's send asks, and leaves once the Owner said yes.
    let held = vault.press(Some(member), verbs::PRESS_SEND, seat, "e5");
    assert!(matches!(held, CallAnswer::Held { .. }), "a member's send asks: {held:?}");
    assert_eq!(vault.presses_seen(), 0, "nothing leaves before the yes");
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    assert_eq!(vault.presses_seen(), 1, "one press");
    let steps = vault.steps(Some(member), seat);
    assert_eq!(steps.len(), 1, "one step");
    let step = &steps[0];
    assert_eq!((step.verb.clone(), step.class.as_ref().map(|class| class.as_str()), step.state.clone(), step.control.as_deref(), step.origin.as_deref()), (verbs::PRESS_SEND, Some("browser.send"), words::PRESSED, Some("Send message"), Some(SITE)));
    assert_eq!(step.picture.map(|picture| picture.len), Some(PICTURE.len() as u64), "the step keeps the picture of the page");
    assert!(!vault.large_bytes_holding(PICTURE).is_empty(), "the picture's bytes are kept as large bytes");
    // What every pack owes: close, reopen and tick with the same result once.
    vault.reopen();
    vault.ticks(4);
    assert_eq!((vault.presses_seen(), vault.steps(Some(member), seat).len()), (1, 1), "still one press after a close, a reopen and ticks");
}

#[test]
fn a_delete_button_at_the_site_asks_before_the_press() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let step = started(vault.prepare(Some(member), seat, "e6"), &verbs::PRESS_PREPARE).step;
    let held = vault.press_step(Some(member), verbs::PRESS_DESTRUCTIVE, seat, step);
    assert!(matches!(held, CallAnswer::Held { .. }), "data with no copy asks before the press: {held:?}");
    // The ask shows the one row the press names in `binds`, the step's record (what the press is about), at the
    // version its caller was shown, read through the caller's view: its key and version, never a word of it.
    let named: Vec<_> = vault.open_asks().into_iter().flat_map(|ask| ask.named).map(|row| (row.key, row.shown.is_some(), row.through)).collect();
    assert_eq!(named, vec![(record_key(RecordId(step)), true, None)], "the ask shows the step's record");
    vault.ticks(4);
    assert_eq!(vault.presses_seen(), 0, "nothing was pressed before the yes");
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    assert_eq!(vault.presses_seen(), 1);
    assert_eq!(vault.steps(Some(member), seat)[0].state, words::PRESSED);
}

/// Every verb on a seat that a member's call reaches the body of at once (a press and a fill are held for an ask
/// before the body runs), in an order in which the run's own member is answered by each: the offer, the release,
/// the reads, the take and at last the close.
fn each_verb_on(vault: &mut Vault, who: KeyHandle, seat: Id) -> Vec<(Name, CallAnswer)> {
    let mut answers = vec![(verbs::OBSERVE, vault.observe(Some(who), seat))];
    answers.push((verbs::PICTURE_READ, vault.call_with(Some(who), verbs::PICTURE_READ, &PictureArgs { seat, trigger: PictureTrigger::OutlineThin }, home())));
    answers.push((verbs::ACT, vault.act(Some(who), seat, Act::Click { target: "e1".into() })));
    answers.push((verbs::TAKEOVER_OFFER, vault.call_with(Some(who), verbs::TAKEOVER_OFFER, &OfferArgs { seat, reason: "a puzzle only a person solves".into() }, home())));
    answers.push((verbs::TAKEOVER_RELEASE, vault.call_with(Some(who), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home())));
    for verb in [verbs::SEAT_READ, verbs::STEP_LIST, verbs::RECORDED_READ, verbs::TAKEOVER_TAKE, verbs::CLOSE] {
        answers.push((verb.clone(), vault.call_with(Some(who), verb, &SeatRef { seat }, home())));
    }
    answers
}

#[test]
fn a_member_who_is_not_of_the_run_reads_neither_the_seat_nor_its_steps_and_no_verb_returns_a_cookie() {
    let mut vault = Vault::installed();
    let of_the_run = vault.let_in("member-a", Some(home())).key;
    let (opened, _) = done(vault.call_with(Some(of_the_run), verbs::OPEN, &pack_browser_automation::forms::OpenArgs::default(), home()), &verbs::OPEN);
    let seat = decode::<SeatSeen>(&opened).seat;
    done(vault.act(Some(of_the_run), seat, Act::Click { target: "e1".into() }), &verbs::ACT);
    vault.ticks(4);
    // In another place with the power: the seat is not there.
    let elsewhere_with_the_power = vault.let_in("member-b", Some(elsewhere())).key;
    for verb in [verbs::SEAT_READ, verbs::STEP_LIST, verbs::CLOSE, verbs::RECORDED_READ] {
        let refusal = refused(vault.call_with(Some(elsewhere_with_the_power), verb.clone(), &SeatRef { seat }, elsewhere()));
        assert_eq!(refusal.word, words::NO_SUCH_SEAT, "{verb}: {}", refusal.why);
    }
    let refusal = refused(vault.call_with(Some(elsewhere_with_the_power), verbs::OBSERVE, &pack_browser_automation::forms::ObserveArgs { seat, full: true, cursor: None }, elsewhere()));
    assert_eq!(refusal.word, words::NO_SUCH_SEAT);
    // In the SAME place WITH the member's preset, and not of the run: the seat, its steps, the recorder's trail and
    // the page are not there.
    let same_place_with_the_power = vault.let_in("member-c", Some(home())).key;
    for verb in [verbs::SEAT_READ, verbs::STEP_LIST, verbs::RECORDED_READ] {
        let refusal = refused(vault.call_with(Some(same_place_with_the_power), verb.clone(), &SeatRef { seat }, home()));
        assert_eq!(refusal.word, words::NO_SUCH_SEAT, "{verb}: {}", refusal.why);
    }
    assert_eq!(refused(vault.observe(Some(same_place_with_the_power), seat)).word, words::NO_SUCH_SEAT);
    // In the same place without the power: the Gate refuses before the body runs.
    let without_the_power = vault.let_in("member-d", None).key;
    let refusal = refused(vault.call_with(Some(without_the_power), verbs::STEP_LIST, &SeatRef { seat }, home()));
    assert_ne!(refusal.word, words::NO_SUCH_SEAT, "a person with no Grant is refused by the Gate: {}", refusal.word);
    // The cookie. The far side keeps one, and this stand-in writes it into every answer in a field the contract
    // does not have. The output of every verb, the recorder's trail too, is searched for it, and every stored row.
    let mut outputs = vec![(verbs::OPEN, opened)];
    outputs.push((verbs::PRESS_SEND, done(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND).0));
    vault.ticks(4);
    outputs.push((verbs::SITE_ACTION_PUT, done(vault.call_with(Some(of_the_run), verbs::SITE_ACTION_PUT, &SiteAction { origin: SITE.into(), control: "Help".into(), class: None }, home()), &verbs::SITE_ACTION_PUT).0));
    for (verb, answer) in each_verb_on(&mut vault, of_the_run, seat) {
        outputs.push((verb.clone(), done(answer, &verb).0));
    }
    let carried = vault.guest.lock().expect("the guest").cookie_carried;
    assert!(carried >= outputs.len() - 6, "the far side's answers carried the cookie: {carried}");
    let recorded: pack_browser_automation::forms::Recorded = decode(&outputs.iter().find(|(verb, _)| verb == &verbs::RECORDED_READ).expect("the trail was read").1);
    assert!(String::from_utf8_lossy(&recorded.trail).contains("Send message"), "the recorder's trail was read: it names the press");
    for (verb, output) in &outputs {
        assert!(!output.windows(COOKIE.len()).any(|w| w == COOKIE.as_bytes()), "{verb} answers the far side's cookie");
    }
    assert_eq!(vault.tables_holding(COOKIE.as_bytes()), Vec::<String>::new(), "no stored row holds the cookie");
}

/// The first reading's HIGH line on what a yes binds (the old held act, `session/held.rs`): what the person is
/// asked about is frozen in the step before the ask, and a yes is for that and nothing else. The page changes
/// between the ask and the yes (the control under the same ref, the document, the tab, the guest's generation): the
/// press does not leave. It changes after the press was admitted and before it is dispatched: the driver, which is
/// handed the frozen identity, sends no input.
#[test]
fn a_yes_is_for_what_was_seen_when_the_page_changed_between_the_ask_and_the_yes_nothing_is_pressed() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let posts = |vault: &Vault| vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    let changes: [(&str, fn(&mut Guest)); 4] = [
        ("the control under the same ref", |guest| guest.rows[4]["name"] = "Send message to everyone".into()),
        ("the document", |guest| guest.scope = "page:s1:t1:d2".into()),
        ("the tab", |guest| guest.scope = "page:s1:t2:d2".into()),
        ("the guest's generation", |guest| guest.generation += 1),
    ];
    for (what, change) in changes {
        let held = vault.press(Some(member), verbs::PRESS_SEND, seat, "e5");
        assert!(matches!(held, CallAnswer::Held { .. }), "a member's send asks: {held:?}");
        change(&mut vault.guest.lock().expect("the guest"));
        vault.answer_the_one_open_ask();
        vault.ticks_and_refusals(8);
        assert_eq!((vault.presses_seen(), posts(&vault)), (0, 0), "{what} changed between the ask and the yes: nothing left and nothing is pressed");
        assert!(vault.open_asks().is_empty(), "{what}: the ask is closed");
    }
    let trail = vault.all_steps(Some(member), seat);
    assert!(trail.len() == 4 && trail.iter().all(|step| step.state == words::PREPARED), "each step stays prepared: {trail:?}");
    // The same change met by a press that is not held is refused in one word.
    let step = started(vault.prepare(None, seat, "e5"), &verbs::PRESS_PREPARE);
    assert_eq!(step.state, words::PREPARED);
    vault.guest.lock().expect("the guest").generation += 1;
    assert_eq!(refused(vault.press_step(None, verbs::PRESS_SEND, seat, step.step)).word, words::PAGE_CHANGED);
    // A prepared step is pressed under the verb of its class and no other, and once.
    let step = started(vault.prepare(None, seat, "e5"), &verbs::PRESS_PREPARE).step;
    let weaker = refused(vault.press_step(None, verbs::PRESS_PUBLISH, seat, step));
    assert!(weaker.word == words::USE_PRESS_VERB && weaker.why.contains(verbs::PRESS_SEND.as_str()), "{}", weaker.why);
    let nowhere = Id::of(Purpose::new("browser.gate_test"), &[b"no step has this id"]);
    assert_eq!(refused(vault.press_step(None, verbs::PRESS_SEND, seat, nowhere)).word, words::NO_SUCH_STEP);
    // The page changes after the press was admitted and before it is dispatched: the driver compares and sends no
    // input. (The step stays unknown: the driver's code of the failure is not handed on, the pack's need BROWSER-N2.)
    started(vault.press_step(None, verbs::PRESS_SEND, seat, step), &verbs::PRESS_SEND);
    assert_eq!(refused(vault.press_step(None, verbs::PRESS_SEND, seat, step)).word, words::NO_SUCH_STEP, "a step is pressed once");
    vault.guest.lock().expect("the guest").scope = "page:s1:t1:d3".into();
    vault.ticks_and_refusals(6);
    assert_eq!((vault.presses_seen(), posts(&vault)), (0, 1), "the press reached the driver once and the driver pressed nothing");
    assert_eq!(vault.steps(None, seat).iter().map(|step| step.state.clone()).collect::<Vec<_>>(), [words::UNKNOWN]);
}

/// The first reading's HIGH line on the pay press: no pay press without a quote the driver read from the page for
/// that control, frozen in the step; the amount the Gate holds is compared with it and handed to the driver, which
/// compares once more before the press. A quote that cannot be read, a page that asks for more than is held, and a
/// page that asks in another currency: nothing is pressed.
#[test]
fn no_pay_press_without_a_quote_read_from_the_page_and_a_page_that_asks_for_more_or_in_another_currency_is_not_pressed() {
    use serde_json::json;
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let payer = vault.owner_person();
    let line = vault.open_line_with_cap(payer, proofs_host::Unit::new(proofs_host::UnitClass::Cash, Name::new("line.unit_of_payer")), home(), 1_000_000);
    let posts = |vault: &Vault| vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    // The Owner's pay press of a prepared step, naming the amount and the line: refused at once, or carried out
    // (after his own yes, where the vault asks him for one).
    let pay = |vault: &mut Vault, step: Id, amount: u64| -> Option<Name> {
        let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&pack_browser_automation::forms::PressStep { seat, step }).expect("plain data"), amount: Some(amount), payer: Some(line.0), binds: vec![record_key(RecordId(step))], ..Default::default() };
        match vault.call(None, verbs::PRESS_PAY, frame, home()) {
            CallAnswer::Refused { refusal, .. } => Some(refusal.word),
            CallAnswer::Held { .. } => {
                vault.answer_the_one_open_ask();
                vault.ticks_and_refusals(8).1.first().map(|refusal| refusal.word.clone())
            }
            _ => None,
        }
    };
    // A quote that cannot be read: no step is prepared for the control.
    let quote = vault.guest.lock().expect("the guest").rows[7].as_object_mut().expect("a row").remove("quote").expect("the pay control carries a quote");
    assert_eq!(refused(vault.prepare(None, seat, "e8")).word, words::QUOTE_NOT_READ);
    vault.guest.lock().expect("the guest").rows[7]["quote"] = quote;
    // The step freezes the quote; a call that names less than the page asks for is refused.
    let step = started(vault.prepare(None, seat, "e8"), &verbs::PRESS_PREPARE).step;
    let frozen = vault.all_steps(None, seat).pop().expect("the prepared step").quote.expect("the step froze the quote");
    assert_eq!((frozen.amount, frozen.currency.as_str()), (1_999, "EUR"));
    assert_eq!(pay(&mut vault, step, 1_998), Some(words::QUOTE_DIFFERS), "the page asks for more than the call names");
    // The page raises its price between the preparation and the press: refused by the body's own read.
    vault.guest.lock().expect("the guest").rows[7]["quote"] = json!({ "amount": 2_499, "currency": "EUR" });
    assert_eq!(pay(&mut vault, step, 1_999), Some(words::QUOTE_DIFFERS), "the page now asks for more than is held");
    vault.guest.lock().expect("the guest").rows[7]["quote"] = json!({ "amount": 1_999, "currency": "USD" });
    assert_eq!(pay(&mut vault, step, 1_999), Some(words::QUOTE_DIFFERS), "the page now asks in another currency");
    vault.guest.lock().expect("the guest").rows[7]["quote"] = json!({ "amount": 1_999, "currency": "EUR" });
    assert_eq!((vault.presses_seen(), posts(&vault)), (0, 0), "nothing left and nothing is pressed");
    // The page changes its price in the moment the press is dispatched, after the body read it: the driver, which
    // was handed the held amount, compares and sends no input. Once more for another currency.
    for at_dispatch in [json!({ "amount": 2_499, "currency": "EUR" }), json!({ "amount": 1_999, "currency": "USD" })] {
        let step = started(vault.prepare(None, seat, "e8"), &verbs::PRESS_PREPARE).step;
        vault.guest.lock().expect("the guest").quote_at_dispatch = Some(at_dispatch);
        let sent_before = posts(&vault);
        pay(&mut vault, step, 1_999);
        vault.ticks_and_refusals(6);
        assert_eq!((vault.presses_seen(), posts(&vault) - sent_before), (0, 1), "the press reached the driver once and the driver pressed nothing");
        vault.guest.lock().expect("the guest").rows[7]["quote"] = json!({ "amount": 1_999, "currency": "EUR" });
    }
    // The quote as it was frozen, held in full: pressed once, and the driver was handed the held amount.
    let step = started(vault.prepare(None, seat, "e8"), &verbs::PRESS_PREPARE).step;
    assert_eq!(pay(&mut vault, step, 1_999), None);
    vault.ticks(6);
    assert_eq!(vault.presses_seen(), 1, "one pay press");
    assert_eq!(vault.guest.lock().expect("the guest").presses[0]["held"], json!({ "amount": 1_999, "currency": "EUR" }));
    assert_eq!(vault.steps(None, seat).pop().map(|step| (step.state, step.verb)), Some((words::PRESSED, verbs::PRESS_PAY)));
}

/// The first reading's HIGH lines on "never sent again". The driver's contract: an act id is carried out at most
/// once for a seat, for good, and a repeat answers the first outcome. When the answer to a press is never heard and
/// the driver's history cannot be read, the look-up cannot tell. The pack declares the driver's press and act
/// never sent again (BROWSER-N6, in the core since its landing 70): NOBODY IS OFFERED A SECOND SEND AND NONE GOES;
/// the step stays unknown and is flagged for the Owner, who is shown it in the activity.
#[test]
fn a_press_whose_end_no_look_up_can_tell_is_offered_to_nobody_for_a_second_send_and_waits_flagged_for_the_owner() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let posts = |vault: &Vault| vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.guest.lock().expect("the guest").receipts_unavailable = true;
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks_and_refusals(4);
    let send = core_pack_api::decls::checkin::classes::OUTBOUND_SEND;
    assert!(vault.open_asks().iter().all(|ask| ask.class != send), "nobody is offered the press for a second send: {:?}", vault.open_asks());
    let step = vault.steps(None, seat).into_iter().next().expect("the press's step");
    assert_eq!((vault.presses_seen(), posts(&vault), step.state, step.flagged), (1, 1, words::UNKNOWN, Some(words::NOT_CONFIRMED)), "pressed once, unknown, flagged for the Owner");
    // The one ask that stands is the showing of the flag (the pack's own call of the activity's verb): its yes
    // shows the Owners one item that names the step and the word, and sends nothing again.
    vault.confirm_the_one_open_ask();
    vault.ticks_and_refusals(6);
    let line = format!("step {}: {}", step.step.to_hex(), words::NOT_CONFIRMED.as_str());
    let holding = vault.tables_holding(line.as_bytes());
    assert!(holding.iter().any(|table| table.starts_with("views.activity_item")), "one item of the activity names the step and the word: {holding:?}");
    vault.reopen();
    assert_eq!((vault.presses_seen(), posts(&vault), vault.steps(None, seat)[0].state.clone()), (1, 1, words::UNKNOWN), "nothing left again and the step is still unknown");
}

/// The twin of the line above for the driver's act: a click whose answer is never heard and whose end no look-up
/// can tell is sent by nobody again (the driver's act is declared never sent again as its press is); its step
/// stays unknown and waits flagged for the Owner.
#[test]
fn a_click_whose_end_no_look_up_can_tell_is_sent_by_nobody_again_and_waits_flagged_for_the_owner() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let _ = vault.act(None, seat, Act::Click { target: "e1".into() });
    vault.guest.lock().expect("the guest").receipts_unavailable = true;
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks_and_refusals(4);
    let posts = vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    let step = vault.steps(None, seat).into_iter().next().expect("the click's step");
    assert_eq!((vault.acts_seen(), posts, step.state, step.flagged), (1, 1, words::UNKNOWN, Some(words::NOT_CONFIRMED)), "clicked once, unknown, flagged for the Owner");
    let send = core_pack_api::decls::checkin::classes::OUTBOUND_SEND;
    assert!(vault.open_asks().iter().all(|ask| ask.class != send), "nobody is offered the click for a second send");
}

/// The other line: a look-up answered with the receipt of ANOTHER act settles no step. The step stays
/// `browser.unknown`, nothing is sent again and nobody is offered a second send. (Today the Gate itself takes that
/// answer as the send's: the look-up's reader is not handed the act it was asked for, the pack's need BROWSER-N5.)
#[test]
fn a_look_up_answered_with_another_acts_receipt_settles_no_step_and_nothing_is_sent_again() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.guest.lock().expect("the guest").receipt_of_another_act = true;
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks_and_refusals(6);
    vault.reopen();
    vault.ticks_and_refusals(4);
    let sent = vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    assert_eq!((vault.presses_seen(), sent, vault.steps(None, seat)[0].state.clone()), (1, 1, words::UNKNOWN));
    // The one ask that may stand is the showing of the flag to the Owners (the pack's own call of the activity's
    // verb, asked about once; `flagged_step.rs` says yes to it and counts the presses again): none is a send's.
    let send = core_pack_api::decls::checkin::classes::OUTBOUND_SEND;
    assert!(vault.open_asks().iter().all(|ask| ask.class != send), "the press is offered to nobody for a second send");
    // The second reading's MED line: the step is not closed silently. It is flagged for the Owner with the word
    // that says a receipt of another act came, and it keeps the request it left under: an answer for its own act
    // can still settle it.
    assert_eq!(vault.steps(None, seat)[0].flagged, Some(words::RECEIPT_OF_ANOTHER_ACT), "the step says what came");
    let states: Vec<pack_browser_automation::forms::StepStateRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_STEP_STATE).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert!(states.len() == 1 && states[0].sent_under.is_some() && states[0].settled_at.is_none(), "the step still waits under its request: {states:?}");
}

/// The first reading's HIGH line on the listing that sets a control's class: it is read at the call's place AND at
/// every place above it. A control the Owner listed for the whole world keeps that class in a project inside it;
/// a click of it there is no act of no class.
#[test]
fn a_site_action_listed_above_the_calls_place_sets_the_controls_class_there() {
    let mut vault = Vault::installed();
    let project = vault.start_project("a project of the home world", home().world);
    done(vault.call_with(None, verbs::SITE_ACTION_PUT, &SiteAction { origin: SITE.into(), control: "Help".into(), class: Some(Name::new("browser.destructive")) }, home()), &verbs::SITE_ACTION_PUT);
    let seat: SeatSeen = vault.done_by(None, verbs::OPEN, &pack_browser_automation::forms::OpenArgs::default(), project);
    let page: pack_browser_automation::forms::Observed = vault.done_by(None, verbs::OBSERVE, &pack_browser_automation::forms::ObserveArgs { seat: seat.seat, full: true, cursor: None }, project);
    assert_eq!(row(&page, "Help").press, Some(verbs::PRESS_DESTRUCTIVE), "the listing made above applies in the project");
    let click = refused(vault.call_with(None, verbs::ACT, &pack_browser_automation::forms::ActArgs { seat: seat.seat, act: Act::Click { target: "e1".into() } }, project));
    assert!(click.word == words::USE_PRESS_VERB && click.why.contains(verbs::PRESS_DESTRUCTIVE.as_str()), "{}", click.why);
    assert_eq!(vault.acts_seen(), 0, "nothing reached the driver");
}

/// The first reading's HIGH line on the picture (the old rule: evidence is best effort). A picture that cannot be
/// kept does not stop the settling of a press the driver confirmed: the step says "pressed", and says separately
/// that its picture was not kept and why.
#[test]
fn a_picture_that_cannot_be_kept_does_not_stop_the_settling_of_a_press_and_the_step_says_so() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    vault.guest.lock().expect("the guest").images_break = true;
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.ticks_and_refusals(6);
    assert!(vault.service.seen().iter().any(|seen| seen.path.starts_with("/image?")), "the picture's bytes were asked for");
    let step = vault.steps(None, seat).remove(0);
    assert_eq!((step.state.clone(), step.picture, vault.presses_seen()), (words::PRESSED, None, 1), "the confirmed press is settled without its picture: {step:?}");
    assert!(step.picture_not_kept.is_some(), "the step says that its picture was not kept, and why: {step:?}");
    vault.reopen();
    assert!(vault.large_bytes_holding(PICTURE).is_empty());
    vault.reopen();
    // A step whose picture was kept says nothing of the kind.
    vault.guest.lock().expect("the guest").images_break = false;
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.ticks(6);
    let kept = vault.steps(None, seat).remove(1);
    assert!(kept.picture.is_some() && kept.picture_not_kept.is_none(), "{kept:?}");
}

/// The first reading's HIGH line on the counterparty of a send (the old rule, FIX 11907 and FIX 12395): whom a
/// press reaches is resolved BEFORE the ask and frozen in the step with the control's identity: the recipient a
/// mail or phone link names, else the origin of the page. A press whose destination cannot be resolved is covered
/// by no release: it is refused, and nothing is pressed. (That the Gate judges a release for THAT destination is
/// not built: need G8.)
#[test]
fn a_press_names_whom_it_reaches_before_the_ask_and_one_whose_destination_cannot_be_resolved_is_refused() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    // A mail link reaches the recipient its href names; a button reaches the origin of its page.
    let to_the_shop = started(vault.prepare(None, seat, "e10"), &verbs::PRESS_PREPARE).step;
    let on_the_page = started(vault.prepare(None, seat, "e5"), &verbs::PRESS_PREPARE).step;
    let reaches: Vec<_> = vault.all_steps(None, seat).into_iter().map(|step| (step.step, step.counterparty)).collect();
    assert_eq!(reaches, [(to_the_shop, Some("mailto:orders@shop.example".to_string())), (on_the_page, Some(SITE.to_string()))]);
    // The link under the same ref and name now reaches somebody else: the prepared press is not made.
    vault.guest.lock().expect("the guest").rows[9]["href"] = "mailto:someone-else@other.example".into();
    assert_eq!(refused(vault.press_step(None, verbs::PRESS_SEND, seat, to_the_shop)).word, words::PAGE_CHANGED);
    // It changes after the press was admitted and before it is dispatched: the driver resolves it again and
    // sends no input.
    let again = started(vault.prepare(None, seat, "e10"), &verbs::PRESS_PREPARE).step;
    started(vault.press_step(None, verbs::PRESS_SEND, seat, again), &verbs::PRESS_SEND);
    vault.guest.lock().expect("the guest").rows[9]["href"] = "mailto:orders@shop.example".into();
    vault.ticks_and_refusals(6);
    assert_eq!(vault.presses_seen(), 0, "the driver pressed nothing for another recipient than the one admitted");
    // A page with no origin and a control that names no recipient: whom the press would reach is not known. It is
    // refused before any ask, and nothing is pressed.
    vault.guest.lock().expect("the guest").url = "about:blank".into();
    let unknown = refused(vault.prepare(None, seat, "e5"));
    assert_eq!(unknown.word, words::COUNTERPARTY_UNKNOWN, "{}", unknown.why);
    vault.ticks_and_refusals(4);
    assert_eq!(vault.presses_seen(), 0);
}

/// A row of an observation carries the identity of the item it shows: the id the page gives it and who it is from.
/// It is what a caller reads back to prove that what it sent is there. Both are bounded, and masked by the rule of
/// a field's value.
#[test]
fn an_observed_row_carries_the_items_id_and_its_sender_bounded_and_masked_as_text_is() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let page = vault.observed(None, seat);
    let message = row(&page, "Thanks for your order");
    assert_eq!((message.item_id.as_deref(), message.item_from.as_deref()), (Some("msg-0001"), Some("Orders at the shop")));
    assert_eq!((row(&page, "Help").item_id.clone(), row(&page, "Help").item_from.clone()), (None, None), "a row of no item carries none");
    // A sender that reads as a card number is masked like a field's value.
    vault.guest.lock().expect("the guest").rows[10]["item_from"] = CARD.into();
    let page = vault.observed(None, seat);
    assert_eq!((row(&page, "Thanks for your order").item_from.as_deref(), page.masked_here), (Some("[secret]"), 2));
    // An attribute past its ceiling refuses the observation.
    vault.guest.lock().expect("the guest").rows[10]["item_id"] = "m".repeat(pack_browser_automation::forms::ITEM_ATTRIBUTE_BYTES_CEILING + 1).into();
    assert_eq!(refused(vault.observe(None, seat)).word, words::TOO_LARGE);
}

/// The first reading's line on the pages of rows: a target is classed from rows of ONE capture. Two pages of one
/// capture are read as one page; a second page of another capture (the page changed between the two reads) is no
/// evidence, and nothing is prepared or pressed from it.
#[test]
fn rows_read_in_pages_are_of_one_capture_or_nothing_is_classed_from_them() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    vault.guest.lock().expect("the guest").page_rows = Some(4);
    let step = started(vault.prepare(None, seat, "e9"), &verbs::PRESS_PREPARE);
    assert_eq!(step.state, words::PREPARED, "a control on the second page of one capture is found");
    vault.guest.lock().expect("the guest").second_page_of_another_capture = true;
    assert_eq!(refused(vault.prepare(None, seat, "e9")).word, words::DRIVER_FAILED);
    assert_eq!(refused(vault.act(None, seat, Act::Click { target: "e1".into() })).word, words::DRIVER_FAILED);
    assert_eq!((vault.acts_seen(), vault.presses_seen()), (0, 0));
}

/// The first reading's line on the ask of a takeover: the piece of work that shows it looks at the seat first. An
/// offer the person handed back before the work ran is shown to nobody, and the Owner is asked nothing for it.
#[test]
fn an_ask_of_a_takeover_that_no_longer_stands_is_shown_to_nobody() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let reason = "the page shows a puzzle of nine pictures";
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_OFFER, &OfferArgs { seat, reason: reason.into() }, home()), &verbs::TAKEOVER_OFFER);
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home()), &verbs::TAKEOVER_RELEASE);
    vault.ticks_and_refusals(6);
    assert!(vault.open_asks().is_empty(), "nobody is asked about showing an ask that was handed back");
    let holding = vault.tables_holding(reason.as_bytes());
    assert!(holding.iter().all(|table| !table.starts_with("views.")), "no item of the activity shows it: {holding:?}");
}

/// The first reading's line on sentence 5: the machine stops while the step is STILL unknown. The press left once
/// and its answer was never heard; the one look-up, which names the act of the press, could not tell; the vault is
/// closed and opened again. After the reopen nothing is sent again and the step stays unknown: the act ended not
/// confirmed (the driver's press is declared never sent again, BROWSER-N6), so there is no second look-up once the
/// driver's history reads again and nobody is offered a second send; the one ask is the flag's showing.
#[test]
fn the_vault_is_closed_while_a_press_is_still_unknown_and_after_the_reopen_nothing_is_sent_again_and_the_step_stays_unknown() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let posts = |vault: &Vault| vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    let look_ups = |vault: &Vault| vault.service.seen().into_iter().filter(|seen| seen.path.starts_with("/receipt?")).map(|seen| seen.path).collect::<Vec<_>>();
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    // Its history cannot be read for now: the look-up that follows the lost answer cannot tell.
    vault.guest.lock().expect("the guest").receipts_unavailable = true;
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks_and_refusals(2);
    assert_eq!((vault.presses_seen(), posts(&vault), vault.steps(None, seat)[0].state.clone()), (1, 1, words::UNKNOWN), "pressed once at the far side, unknown in the vault");
    let act = vault.guest.lock().expect("the guest").presses[0]["act"].as_str().expect("the press names its act").to_string();
    let before = look_ups(&vault);
    assert!(before.len() == 1 && before[0].contains(&format!("act={act}")), "the one look-up names the act of the press: {before:?}");
    vault.reopen();
    assert_eq!(vault.steps(None, seat)[0].state, words::UNKNOWN, "still unknown after the reopen");
    vault.guest.lock().expect("the guest").receipts_unavailable = false;
    vault.ticks_and_refusals(4);
    assert_eq!((vault.presses_seen(), posts(&vault), vault.steps(None, seat)[0].state.clone()), (1, 1, words::UNKNOWN), "one press and one request, before and after the reopen; the step is still unknown");
    let send = core_pack_api::decls::checkin::classes::OUTBOUND_SEND;
    assert_eq!(look_ups(&vault).len(), 1, "no second look-up");
    assert!(vault.open_asks().iter().all(|ask| ask.class != send), "nobody is offered the press for a second send");
    assert_eq!(vault.steps(None, seat)[0].flagged, Some(words::NOT_CONFIRMED), "the step waits flagged for the Owner");
}

/// The first reading's line on the takeover (the old FIX 7409: what was observed before a person had the guest
/// is no ground for an act after it). A step prepared before a takeover is not pressed after the hand-back, though
/// the page reads the same: it is prepared again.
#[test]
fn a_step_prepared_before_a_person_had_the_guest_is_not_pressed_after_the_hand_back() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let before = started(vault.prepare(None, seat, "e5"), &verbs::PRESS_PREPARE).step;
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home()), &verbs::TAKEOVER_TAKE);
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home()), &verbs::TAKEOVER_RELEASE);
    assert_eq!(refused(vault.press_step(None, verbs::PRESS_SEND, seat, before)).word, words::PAGE_CHANGED);
    let after = started(vault.prepare(None, seat, "e5"), &verbs::PRESS_PREPARE).step;
    started(vault.press_step(None, verbs::PRESS_SEND, seat, after), &verbs::PRESS_SEND);
    vault.ticks(6);
    assert_eq!(vault.presses_seen(), 1, "the step prepared after the hand-back is pressed");
}

/// A press that DID leave and whose outcome is told while a person holds the guest. The press is made at the far
/// side and its answer is never heard; its receipt is found by the look-up; before the outcome is told a person
/// takes the guest. The step is then settled as pressed. `keeps_screen`: the Owner's own value of the risky key.
fn a_press_in_flight_settled_while_a_person_holds_the_guest(keeps_screen: bool) -> (Vault, pack_browser_automation::forms::StepSeen) {
    let mut vault = Vault::installed();
    if keeps_screen {
        let set = vault.set(None, keys::PERSON_HOLDS_KEEPS_SCREEN, Value::Bool(true));
        vault.done_or_confirmed(set, &Name::new("setting.set"));
    }
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks_and_refusals(1);
    let looked_up = |vault: &Vault| vault.service.seen().iter().filter(|seen| seen.path.starts_with("/receipt?")).count();
    assert_eq!((vault.presses_seen(), looked_up(&vault), vault.steps(None, seat)[0].state.clone()), (1, 1, words::UNKNOWN), "the press was made, its answer was not heard, its receipt was found, and its outcome is not told yet");
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home()), &verbs::TAKEOVER_TAKE);
    vault.ticks_and_refusals(6);
    let step = vault.all_steps(Some(member), seat).remove(0);
    assert_eq!((step.state.clone(), vault.presses_seen(), looked_up(&vault)), (words::PRESSED, 1, 1), "settled by its receipt while a person holds the guest: {step:?}");
    vault.reopen();
    (vault, step)
}

/// The first reading's line on sentence 4: "nothing of the screen is kept while a person holds the guest" is proved
/// with a press that DID leave, not inferred from one that never did.
#[test]
fn a_press_in_flight_when_a_person_takes_the_guest_is_settled_and_nothing_of_the_screen_is_kept() {
    let (mut vault, step) = a_press_in_flight_settled_while_a_person_holds_the_guest(false);
    assert_eq!((step.picture, step.picture_not_kept.clone()), (None, Some(words::HELD_BY_PERSON)), "no picture is kept, and the step says why: {step:?}");
    assert!(vault.large_bytes_holding(PICTURE).is_empty(), "nothing of the screen is in the large bytes");
}

/// The other value of the risky key `browser.person_holds.keeps_screen`: with the Owner's own `true` the picture
/// of a step that is settled while a person holds the guest is kept.
#[test]
fn with_the_owners_value_the_picture_of_a_step_settled_while_a_person_holds_the_guest_is_kept() {
    let (mut vault, step) = a_press_in_flight_settled_while_a_person_holds_the_guest(true);
    assert!(step.picture.is_some() && step.picture_not_kept.is_none(), "{step:?}");
    assert!(!vault.large_bytes_holding(PICTURE).is_empty(), "the picture's bytes are kept as large bytes");
}

/// The first reading's HIGH lines on the seat's guard. A SEAT IS ITS RUN'S: a member at the same place with every
/// power of the seat who is not of the run is answered, by every verb, exactly as for a seat that is not there, and
/// changes nothing. While a person holds the guest, every other caller of the run is refused by every verb, the
/// close and the trail too, and only that person ends the hold.
#[test]
fn a_seat_is_its_runs_a_member_with_the_powers_who_is_not_of_the_run_meets_no_seat_and_only_the_person_who_holds_it_ends_a_hold() {
    let mut vault = Vault::installed();
    let of_the_run = vault.let_in("member-a", Some(home())).key;
    let not_of_the_run = vault.let_in("member-b", Some(home())).key;
    let seat = vault.open_seat(Some(of_the_run)).seat;
    done(vault.act(Some(of_the_run), seat, Act::Click { target: "e1".into() }), &verbs::ACT);
    vault.ticks(4);
    let seat_now = |vault: &mut Vault| -> SeatSeen { vault.done_by(Some(of_the_run), verbs::SEAT_READ, &SeatRef { seat }, home()) };
    let nowhere = Id::of(Purpose::new("browser.gate_test"), &[b"no seat has this id"]);
    let not_there = refused(vault.call_with(Some(not_of_the_run), verbs::SEAT_READ, &SeatRef { seat: nowhere }, home()));
    assert_eq!(not_there.word, words::NO_SUCH_SEAT);
    for (verb, answer) in each_verb_on(&mut vault, not_of_the_run, seat) {
        let refusal = match answer {
            CallAnswer::Refused { refusal, .. } => refusal,
            other => panic!("{verb} answered a member who is not of the run: {other:?}"),
        };
        assert_eq!((refusal.word, refusal.why), (not_there.word.clone(), not_there.why.clone()), "{verb} answers as for a seat that is not there");
    }
    vault.ticks(4);
    let still = seat_now(&mut vault);
    assert_eq!((still.state, still.holder, still.steps, vault.acts_seen()), (words::OPENED, SeatHolder::Agent, 1, 1), "nothing of the seat changed and nothing reached the driver");
    // An Owner takes the guest. The run's own member, who holds every power of the seat, is refused by every verb
    // on the page, by the trail and by the close; how the seat stands is still read by a person of the run.
    let taken = seat_seen(vault.call_with(None, verbs::TAKEOVER_TAKE, &SeatRef { seat }, home()), &verbs::TAKEOVER_TAKE);
    assert!(matches!(taken.holder, SeatHolder::Person(_)), "{taken:?}");
    for (verb, answer) in each_verb_on(&mut vault, of_the_run, seat) {
        if verb == verbs::SEAT_READ {
            assert_eq!(seat_seen(answer, &verb).holder, taken.holder);
        } else {
            assert_eq!(refused(answer).word, words::HELD_BY_PERSON, "{verb} while another person holds the guest");
        }
    }
    vault.ticks(4);
    assert_eq!((seat_now(&mut vault).holder, vault.acts_seen()), (taken.holder, 1), "the hold stands and nothing reached the driver");
    // The person who holds it reads the trail and ends the seat.
    assert_eq!(vault.steps(None, seat).len(), 1);
    let ended = seat_seen(vault.call_with(None, verbs::CLOSE, &SeatRef { seat }, home()), &verbs::CLOSE);
    assert_eq!((ended.state, ended.holder), (words::ENDED, SeatHolder::Nobody));
}

#[test]
fn a_typed_secret_is_refused_as_text_and_a_fill_on_another_origin_is_refused_with_origin_differs() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    // Text typed into the field the driver marked as a password is not typed as text: it is named by its handle.
    let typed = refused(vault.act(None, seat, Act::Type { target: "e3".into(), text: PASSWORD.into(), clear: true }));
    assert_eq!(typed.word, words::USE_FILL_SECRET, "{}", typed.why);
    // A card number is not typed as text into any field.
    let card = refused(vault.act(None, seat, Act::Type { target: "e2".into(), text: CARD.into(), clear: false }));
    assert_eq!(card.word, words::USE_FILL_SECRET, "{}", card.why);
    // The fill: on another origin than the one the login is bound to it is refused before anything is typed.
    let login = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("browser.gate_test"), &[b"a kept login"]);
    let fill = |origin: &str| FillArgs { seat, target: "e3".into(), login, origin: origin.into() };
    let other = refused(vault.call_with(None, verbs::FILL_SECRET, &fill("https://elsewhere.example"), home()));
    assert_eq!(other.word, words::ORIGIN_DIFFERS, "{}", other.why);
    // On its own origin nothing is typed either: the core's use `fill` is not built (need G5).
    let same = refused(vault.call_with(None, verbs::FILL_SECRET, &fill(SITE), home()));
    assert_eq!(same.word, words::FILL_NOT_BUILT, "{}", same.why);
    assert_eq!((vault.acts_seen(), vault.presses_seen()), (0, 0), "nothing reached the driver");
    assert!(vault.tables_holding(PASSWORD.as_bytes()).is_empty() && vault.tables_holding(CARD.as_bytes()).is_empty(), "the secret is in no stored row");
}

fn seat_seen(answer: CallAnswer, verb: &Name) -> SeatSeen {
    decode(&done(answer, verb).0)
}

#[test]
fn a_pay_button_no_agent_can_press_it_the_guest_goes_to_a_person_and_the_release_closes_the_ask_with_no_effect() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let agent = vault.let_in_agent("agent-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let seat_now = |vault: &mut Vault| -> SeatSeen { vault.done_by(Some(member), verbs::SEAT_READ, &SeatRef { seat }, home()) };
    // A click of it is no act of no class, and no role holds the pay press: no agent and no member can press it.
    let click = refused(vault.act(Some(member), seat, Act::Click { target: "e8".into() }));
    assert!(click.word == words::USE_PRESS_VERB && click.why.contains(verbs::PRESS_PAY.as_str()), "{}", click.why);
    // The pay press names its amount and its payer in the frame; without them the frame itself is refused.
    assert_eq!(refused(vault.press(Some(member), verbs::PRESS_PAY, seat, "e8")).word.as_str(), "pack.input_frame");
    let payer = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("browser.gate_test"), &[b"a payer's line"]);
    let prepared = started(vault.prepare(Some(member), seat, "e8"), &verbs::PRESS_PREPARE).step;
    for who in [agent, member] {
        let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&pack_browser_automation::forms::PressStep { seat, step: prepared }).expect("plain data"), amount: Some(1_999), payer: Some(payer), ..Default::default() };
        let pay = refused(vault.call(Some(who), verbs::PRESS_PAY, frame, home()));
        assert_eq!(pay.word.as_str(), "grant.missing_power", "no role holds the pay press: {}", pay.why);
    }
    // The guest goes to a person: one ask with the reason. (By the vault's start an agent's own write waits for a
    // yes of its own; the offer is made here by the member the agent works for, which the body treats the same.)
    let reason = "the page asks for a payment of nineteen crowns";
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_OFFER, &OfferArgs { seat, reason: reason.into() }, home()), &verbs::TAKEOVER_OFFER);
    // The ask is shown by a piece of the pack's own work: one item of the activity about the run. By the vault's
    // start a pack's own call of another pack's verb is asked about once; the Owner says yes and the next try of
    // the same piece finds it done.
    vault.ticks_and_refusals(3);
    vault.confirm_the_one_open_ask();
    vault.ticks_and_refusals(6);
    let holding = vault.tables_holding(reason.as_bytes());
    assert!(holding.iter().any(|table| table.starts_with("memory.record")) && holding.iter().any(|table| table.starts_with("views.activity_item")), "the reason is a record of the run and one item of the activity: {holding:?}");
    assert!(holding.iter().all(|table| !table.starts_with("browser.") && !table.starts_with("run.") && !table.starts_with("gate.")), "no row of the pack's own tables, of the work or of the Gate holds a word of it: {holding:?}");
    vault.reopen();
    let asked = seat_now(&mut vault);
    assert_eq!((asked.state, asked.holder), (words::NEEDS_PERSON, SeatHolder::Awaited));
    assert_eq!(refused(vault.observe(Some(agent), seat)).word, words::NO_SUCH_SEAT, "an agent that is not of the run meets no seat");
    assert_eq!(refused(vault.observe(None, seat)).word, words::HELD_BY_PERSON, "while a person is awaited every call on the page is refused");
    // An agent does not take the guest itself, whatever is confirmed.
    let own_take = vault.call_with(Some(agent), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home());
    assert!(!matches!(own_take, CallAnswer::Done { .. }), "the agent's own take is not done: {own_take:?}");
    vault.ticks(2);
    assert_eq!(seat_now(&mut vault).holder, SeatHolder::Awaited, "the agent's own take changed nothing");
    let taken = seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home()), &verbs::TAKEOVER_TAKE);
    assert!(taken.state == words::TAKEN_OVER && matches!(taken.holder, SeatHolder::Person(_)), "{taken:?}");
    // While that person holds it the agent's calls are refused, and the Owner's own press as well.
    assert_eq!(refused(vault.observe(Some(agent), seat)).word, words::NO_SUCH_SEAT);
    assert_eq!(refused(vault.press(None, verbs::PRESS_SEND, seat, "e5")).word, words::HELD_BY_PERSON);
    assert_eq!(refused(vault.act(None, seat, Act::Click { target: "e1".into() })).word, words::HELD_BY_PERSON);
    // The release closes it with a receipt, and the Gate made no effect.
    let (output, receipt) = done(vault.call_with(Some(member), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home()), &verbs::TAKEOVER_RELEASE);
    let released: SeatSeen = decode(&output);
    assert_eq!((receipt.word.clone(), released.state, released.holder), (Some(words::RELEASED), words::OPENED, SeatHolder::Agent));
    vault.ticks(4);
    assert_eq!((vault.acts_seen(), vault.presses_seen()), (0, 0), "no act and no press reached the driver");
    vault.observed(Some(member), seat);
    assert!(vault.steps(Some(member), seat).is_empty() && vault.large_bytes_holding(PICTURE).is_empty(), "no step and no picture is kept");
    // An erase of the run takes the reason and the item that showed it.
    vault.reopen();
    vault.erase(&record_key(RecordId(seat)), home());
    assert_eq!(vault.tables_holding(reason.as_bytes()), Vec::<String>::new(), "no stored row holds a word of the reason after the erase");
}

#[test]
fn the_machine_stops_in_the_middle_of_a_press_the_step_is_unknown_then_settled_and_no_second_press_was_made() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    // The press reaches the driver and is made there; its answer is never heard.
    let step = started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    assert_eq!((step.state.clone(), vault.steps(None, seat)[0].state.clone()), (words::UNKNOWN, words::UNKNOWN), "the step is unknown until its outcome is told");
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks(3);
    // The driver is asked for the receipt of that act (a new observation of its history), and the step is settled.
    assert_eq!(vault.presses_seen(), 1, "one press was made");
    assert_eq!(vault.steps(None, seat)[0].state, words::PRESSED, "the receipt the driver holds settles the step");
    vault.reopen();
    vault.ticks(4);
    assert_eq!((vault.presses_seen(), vault.steps(None, seat)[0].state.clone()), (1, words::PRESSED), "no second press after a close, a reopen and ticks");
}

#[test]
fn an_erase_of_the_run_removes_its_seat_its_steps_and_their_pictures() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.ticks(4);
    assert!(vault.steps(None, seat)[0].picture.is_some());
    // Where the run's bytes sit before the erase: the control's name in the step's record, the seat's and the
    // step's rows, the picture in the large bytes.
    let of_the_pack = |vault: &mut Vault| {
        let n = vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::TABLE_SEAT || key.table == kinds::TABLE_STEP_STATE).count();
        vault.reopen();
        n
    };
    assert_eq!(of_the_pack(&mut vault), 2);
    // The run's opening record and the step's record, each by its own key.
    let step = vault.all_steps(None, seat)[0].step;
    let records = |vault: &mut Vault| {
        let keys = [record_key(RecordId(seat)), record_key(RecordId(step))];
        let n = vault.stored_rows().iter().filter(|(key, _)| keys.contains(key)).count();
        vault.reopen();
        n
    };
    assert_eq!(records(&mut vault), 2, "the run's record and the step's record are stored");
    assert!(!vault.tables_holding(b"Send message").is_empty());
    vault.reopen();
    assert!(!vault.large_bytes_holding(PICTURE).is_empty());
    vault.reopen();
    // The erase reaches everything with the pack's body switched off.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_browser_automation::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&record_key(RecordId(seat)), home());
    assert_eq!(of_the_pack(&mut vault), 0, "the seat's row and the step's state went with the run");
    assert_eq!(records(&mut vault), 0, "the run's record and the step's record are gone, by their keys");
    assert!(vault.tables_holding(b"Send message").is_empty(), "no stored row holds the control's name");
    vault.reopen();
    assert!(vault.large_bytes_holding(PICTURE).is_empty(), "the picture went with its step");
}

#[test]
fn on_a_signed_in_origin_a_click_that_cannot_be_classed_is_no_act_and_only_the_owner_changes_that_rule() {
    let mut vault = Vault::installed();
    let let_in = vault.let_in("member-a", Some(home()));
    let member = let_in.key;
    let seat = vault.open_seat(Some(member)).seat;
    // A person takes the guest, signs in at the site and hands it back saying so.
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home()), &verbs::TAKEOVER_TAKE);
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: Some(SITE.into()) }, home()), &verbs::TAKEOVER_RELEASE);
    // The control with no name cannot be classed: on the signed-in origin a click of it is of the strictest class.
    let page = vault.observed(Some(member), seat);
    assert_eq!(row(&page, "").press, Some(verbs::PRESS_PAY));
    let click = refused(vault.act(Some(member), seat, Act::Click { target: "e7".into() }));
    assert!(click.word == words::USE_PRESS_VERB && click.why.contains("browser.unknown") && click.why.contains(verbs::PRESS_PAY.as_str()), "{}", click.why);
    assert_eq!(vault.acts_seen(), 0);
    // A member cannot change the rule; the Owner can, and his change is a row in the list of changes.
    // The member is a member whom the Owner lets set the vault's Settings: her change of a normal key of this pack is
    // admitted, so her refusal is for the risky mark of the key and not for a power she lacks.
    let act = Value::Name(Name::new("act"));
    vault.give(core_pack_api::decls::grant::Holder::person(let_in.person), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let normal = vault.set_signed(Some(member), keys::STEP_PICTURE, Value::Bool(false));
    assert!(!matches!(normal, CallAnswer::Refused { .. }), "her change of a normal key is admitted: {normal:?}");
    let by_a_member = refused(vault.set(Some(member), keys::SIGNED_IN_UNLISTED_EFFECT, act.clone()));
    assert_eq!(by_a_member.word.as_str(), "setting.risky_needs_owner", "a member's change of the risky key is refused for its mark: {}", by_a_member.why);
    let changes = |vault: &mut Vault| {
        let key = keys::SIGNED_IN_UNLISTED_EFFECT;
        let n = vault.stored_rows().iter().filter(|(row_key, row)| row_key.table.as_str() == "setting.change" && row.body.windows(key.as_str().len()).any(|w| w == key.as_str().as_bytes())).count();
        vault.reopen();
        n
    };
    let before = changes(&mut vault);
    let set = vault.set(None, keys::SIGNED_IN_UNLISTED_EFFECT, act);
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    assert_eq!(changes(&mut vault), before + 1, "the Owner's change is a row in the list of changes");
    // With the Owner's value `act` the click goes as an act of no class. Its step still names what the control
    // was: the class of a click's receipt is kept apart from the choice to ask (`browser.unknown` for a blank name).
    done(vault.act(Some(member), seat, Act::Click { target: "e7".into() }), &verbs::ACT);
    vault.ticks(4);
    let step = vault.steps(Some(member), seat).pop().expect("the click's step");
    assert_eq!((step.verb, step.class.as_ref().map(|class| class.as_str()), step.state), (verbs::ACT, Some("browser.unknown"), words::ACTED));
}

#[test]
fn a_listed_site_action_raises_a_controls_class_and_never_lowers_the_class_its_name_gives() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let list = |vault: &mut Vault, control: &str, class: Option<&'static str>| done(vault.call_with(None, verbs::SITE_ACTION_PUT, &SiteAction { origin: SITE.into(), control: control.into(), class: class.map(Name::new) }, home()), &verbs::SITE_ACTION_PUT);
    list(&mut vault, "Help", Some("browser.destructive"));
    list(&mut vault, "Pay now", None);
    list(&mut vault, "Send message", Some("browser.pay"));
    let page = vault.observed(None, seat);
    assert_eq!((row(&page, "Help").press.clone(), row(&page, "Pay now").press.clone(), row(&page, "Send message").press.clone()), (Some(verbs::PRESS_DESTRUCTIVE), Some(verbs::PRESS_PAY), Some(verbs::PRESS_PAY)));
    let click = refused(vault.act(None, seat, Act::Click { target: "e1".into() }));
    assert!(click.word == words::USE_PRESS_VERB && click.why.contains(verbs::PRESS_DESTRUCTIVE.as_str()), "{}", click.why);
}

/// The pack fills `web.render` of the pack `web`: that pack's own code writes the request this entry reads and
/// reads the answer it writes. The entry is a read, so no word of the page stays in any row.
#[test]
fn a_page_rendered_through_this_filler_reaches_the_web_pack_and_no_stored_row_holds_a_word_of_it() {
    let mut vault = Vault::installed();
    vault.install_web_with_this_renderer();
    let address = "https://pages.example.com/heron";
    let page: pack_web_access::forms::Page = vault.owner(pack_web_access::verbs::FETCH, &pack_web_access::forms::FetchArgs { address: address.into() }, home());
    assert!(page.text.starts_with(PAGE_WORDS), "the words of the page reached the caller: {}", page.text);
    assert_eq!((page.title.as_str(), page.renderer.clone()), ("Heron count", pack_browser_automation::PACK));
    let asked = vault.service.seen();
    assert!(asked.iter().any(|seen| seen.method == "GET" && seen.path.starts_with("/render?")), "the driver was asked to render: {:?}", asked.iter().map(|seen| seen.path.clone()).collect::<Vec<_>>());
    vault.ticks(2);
    assert_eq!(vault.tables_holding(PAGE_WORDS.as_bytes()), Vec::<String>::new(), "no stored row holds a word of the page");
}

/// A step the driver answered with a failure is never sent again. Today it stays unknown whatever the driver said:
/// the outcome's entry is told the failure as one word of the Gate's and is not handed the driver's own code, so
/// "not made" (no input was sent) cannot be told from "may have been sent" (the pack's need BROWSER-N2).
#[test]
fn a_step_the_driver_answered_with_a_failure_stays_unknown_and_is_never_sent_again() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    for code in ["browser_stale_ref", "browser_timeout"] {
        vault.guest.lock().expect("the guest").next_effect_fails = Some(code);
        started(vault.act(None, seat, Act::Click { target: "e1".into() }), &verbs::ACT);
        vault.ticks(4);
    }
    vault.reopen();
    vault.ticks(4);
    let states: Vec<_> = vault.steps(None, seat).into_iter().map(|step| step.state).collect();
    assert_eq!(states, [words::UNKNOWN, words::UNKNOWN]);
    let sent = vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    assert_eq!((sent, vault.acts_seen()), (2, 0), "each act left once, and none was made or sent again");
}

/// The old rule of the held act: what was admitted is the exact act on the seat as it stood. A press that was
/// admitted and has not left does not leave once a person took the guest, and nothing of the screen is kept.
#[test]
fn a_press_that_has_not_left_does_not_leave_once_a_person_took_the_guest_and_no_picture_is_kept() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_TAKE, &SeatRef { seat }, home()), &verbs::TAKEOVER_TAKE);
    vault.ticks(6);
    assert_eq!(vault.presses_seen(), 0, "the press did not reach the driver");
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_RELEASE, &ReleaseArgs { seat, signed_in: None }, home()), &verbs::TAKEOVER_RELEASE);
    vault.ticks(4);
    let steps = vault.steps(None, seat);
    assert_eq!((vault.presses_seen(), steps.len(), steps[0].picture), (0, 1, None), "it is not made after the release either, and its step keeps no picture: {steps:?}");
    assert!(vault.large_bytes_holding(PICTURE).is_empty());
}

/// The Owner's two switches the body reads beside the rule of sentence 9: with the mask off the client adds no mask
/// of its own (the driver's own mark stays), and with the picture off a step asks for none and keeps none.
#[test]
fn with_the_owners_mask_off_the_client_adds_none_and_with_the_picture_off_a_step_keeps_none() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let set = |vault: &mut Vault, key: Name, value: Value| {
        let answer = vault.set(None, key, value);
        vault.done_or_confirmed(answer, &Name::new("setting.set"));
    };
    assert_eq!(row(&vault.observed(None, seat), "Card number").value.as_deref(), Some("[secret]"), "masked by the client at the default");
    set(&mut vault, keys::MASK_SECRET_FIELDS, Value::Bool(false));
    let page = vault.observed(None, seat);
    assert_eq!((row(&page, "Card number").value.as_deref(), row(&page, "Password").value.as_deref(), page.masked_here), (Some(CARD), Some("[secret sc1]"), 0));
    set(&mut vault, keys::STEP_PICTURE, Value::Bool(false));
    started(vault.press(None, verbs::PRESS_SEND, seat, "e5"), &verbs::PRESS_SEND);
    vault.ticks(4);
    let step = vault.steps(None, seat).remove(0);
    assert_eq!((step.state, step.picture), (words::PRESSED, None));
    assert_eq!(vault.guest.lock().expect("the guest").presses[0]["screenshot"], false, "the driver was asked for no picture");
    assert!(vault.large_bytes_holding(PICTURE).is_empty());
}

/// The pack `views` is an optional neighbour: without it the pack installs, an offer of a takeover stands (the
/// seat says a person is needed), and the piece of work that would show the ask ends refused.
#[test]
fn without_the_views_pack_an_offer_stands_and_the_ask_is_shown_to_nobody() {
    let mut vault = Vault::open();
    vault.install();
    let seat = vault.open_seat(None).seat;
    let asked = seat_seen(vault.call_with(None, verbs::TAKEOVER_OFFER, &OfferArgs { seat, reason: "the page asks for a code sent by post".into() }, home()), &verbs::TAKEOVER_OFFER);
    assert_eq!((asked.state, asked.holder), (words::NEEDS_PERSON, SeatHolder::Awaited));
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().any(|refusal| refusal.word.as_str() == "gate.no_such_verb"), "the work's try is refused for the missing verb: {refusals:?}");
    let still: SeatSeen = vault.done_by(None, verbs::SEAT_READ, &SeatRef { seat }, home());
    assert_eq!(still.holder, SeatHolder::Awaited);
}

/// The picture half of the look: a picture needs one of the named reasons, it reaches the caller as the driver
/// took it, and the vault keeps nothing of it (a picture is kept only with the step of an effect).
#[test]
fn a_picture_of_the_page_is_read_for_a_named_reason_and_nothing_of_it_is_kept() {
    use pack_browser_automation::forms::{PictureArgs, PictureTrigger, Pictured};
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let picture: Pictured = vault.done_by(Some(member), verbs::PICTURE_READ, &PictureArgs { seat, trigger: PictureTrigger::OutlineThin }, home());
    assert_eq!((picture.bytes.as_slice(), picture.media_type.as_str(), picture.width, picture.height), (PICTURE, "image/png", 1280, 800));
    assert!(vault.service.seen().iter().any(|seen| seen.path.starts_with("/screenshot?") && seen.path.contains("trigger=outline_thin")), "the driver was told the reason");
    // While a person holds the guest the picture is refused like every call of the agent's.
    seat_seen(vault.call_with(Some(member), verbs::TAKEOVER_OFFER, &OfferArgs { seat, reason: "a puzzle only a person solves".into() }, home()), &verbs::TAKEOVER_OFFER);
    let refusal = refused(vault.call_with(None, verbs::PICTURE_READ, &PictureArgs { seat, trigger: PictureTrigger::NoAccessibilityTree }, home()));
    assert_eq!(refusal.word, words::HELD_BY_PERSON);
    assert_eq!(vault.tables_holding(PICTURE), Vec::<String>::new(), "no stored row holds the picture");
    vault.reopen();
    assert!(vault.large_bytes_holding(PICTURE).is_empty(), "and no large bytes do");
}

/// The second reading's HIGH line: an act of no class is classed when the body looks, and its request leaves after
/// the commit. EVERY act that names a row carries what was seen of it and the class it was judged at (`none`), and
/// the driver compares at dispatch. The page changes between the look and the dispatch so that the ref names a
/// send control (one the Owner listed, which no driver knows by its name; then one whose name says it): nothing is
/// clicked. The twins of the click: a type, a select and a scroll to a row. A locator is turned into its one row's
/// live handle and identity at the look.
#[test]
fn an_act_carries_what_was_seen_and_when_the_page_changes_before_the_dispatch_so_that_the_ref_names_a_send_control_nothing_is_clicked() {
    use pack_browser_automation::forms::ScrollDirection;
    use serde_json::json;
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    done(vault.call_with(None, verbs::SITE_ACTION_PUT, &SiteAction { origin: SITE.into(), control: "Onward".into(), class: Some(Name::new("browser.send")) }, home()), &verbs::SITE_ACTION_PUT);
    let posts = |vault: &Vault| vault.service.seen().iter().filter(|seen| seen.method == "POST").count();
    let changes: [(&str, Act, fn(&mut Guest)); 5] = [
        ("the ref names a control the Owner listed as a send", Act::Click { target: "e1".into() }, |guest| guest.rows[0]["name"] = "Onward".into()),
        ("the ref names a control whose name says it sends", Act::Click { target: "loc-e1".into() }, |guest| (guest.rows[0]["name"], guest.rows[0]["role"]) = ("Send message".into(), "button".into())),
        ("the ref names another field (a type)", Act::Type { target: "e2".into(), text: "bob@example.org".into(), clear: true }, |guest| guest.rows[1]["name"] = "A note to everyone".into()),
        ("the guest was started again (a select)", Act::Select { target: "e2".into(), option: "one".into() }, |guest| guest.generation += 1),
        ("the document is another (a scroll to a row)", Act::Scroll { direction: ScrollDirection::Down, amount: 1, target: Some("loc-e1".into()) }, |guest| guest.scope = "page:s1:t1:d2".into()),
    ];
    for (n, (what, act, change)) in changes.into_iter().enumerate() {
        let before = {
            let guest = vault.guest.lock().expect("the guest");
            (guest.rows.clone(), guest.scope.clone(), guest.generation)
        };
        started(vault.act(None, seat, act), &verbs::ACT);
        change(&mut vault.guest.lock().expect("the guest"));
        vault.ticks_and_refusals(6);
        assert_eq!((vault.acts_seen(), posts(&vault)), (0, n + 1), "{what}: the act reached the driver once and the driver touched nothing");
        let mut guest = vault.guest.lock().expect("the guest");
        (guest.rows, guest.scope, guest.generation) = before;
    }
    // The page as it was seen: the act is made. Its request names the one row by its live handle, whatever the
    // caller named it by, with what was seen of it and the class it was judged at.
    started(vault.act(None, seat, Act::Click { target: "loc-e1".into() }), &verbs::ACT);
    vault.ticks(4);
    let guest = vault.guest.lock().expect("the guest");
    assert_eq!(guest.acts.len(), 1, "the act was made once");
    let (asked, seen) = (&guest.acts[0], &guest.acts[0]["frozen"]);
    assert_eq!((&asked["input"]["ref"], &asked["effect_class"]), (&json!("e1"), &json!("none")));
    assert_eq!(seen, &json!({ "ref": "e1", "locator": "loc-e1", "role": "link", "name": "Help", "url": format!("{SITE}/account"), "scope": "page:s1:t1:d1", "generation": 1, "counterparty": SITE }));
}

/// The second reading's MED line on the listing that sets a control's class: THE STRICTEST applicable listing wins,
/// and a listing lowers a class only when an Owner wrote it. The Owner lists a control as pay and a member lists it
/// as of no class after it: pay stands, and a click of it is no act. A member's weaker class lowers nothing either;
/// the Owner's own later listing does, and a member's listing raises it again.
#[test]
fn the_owner_lists_a_control_as_pay_and_a_members_later_listing_of_no_class_does_not_lower_it() {
    let mut vault = Vault::installed();
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let list = |vault: &mut Vault, who: Option<KeyHandle>, class: Option<&'static str>| done(vault.call_with(who, verbs::SITE_ACTION_PUT, &SiteAction { origin: SITE.into(), control: "Help".into(), class: class.map(Name::new) }, home()), &verbs::SITE_ACTION_PUT);
    let press = |vault: &mut Vault| row(&vault.observed(Some(member), seat), "Help").press.clone();
    list(&mut vault, None, Some("browser.pay"));
    list(&mut vault, Some(member), None);
    assert_eq!(press(&mut vault), Some(verbs::PRESS_PAY), "the Owner listed pay and a member listed none after it: pay stands");
    let click = refused(vault.act(Some(member), seat, Act::Click { target: "e1".into() }));
    assert!(click.word == words::USE_PRESS_VERB && click.why.contains(verbs::PRESS_PAY.as_str()), "{}", click.why);
    list(&mut vault, Some(member), Some("browser.send"));
    assert_eq!(press(&mut vault), Some(verbs::PRESS_PAY), "a member's weaker class lowers nothing");
    vault.ticks(2);
    assert_eq!(vault.acts_seen(), 0, "nothing reached the driver");
    list(&mut vault, None, None);
    assert_eq!(press(&mut vault), None, "the Owner's own later listing lowers the class");
    list(&mut vault, Some(member), Some("browser.send"));
    assert_eq!(press(&mut vault), Some(verbs::PRESS_SEND), "a member's listing raises it");
}

/// What the pack `workflow-replay` asked of the recorded trail: each step carries its act's operands (the control's
/// role and locator, the option chosen, the text typed), from which a replay is drafted. The text typed into a
/// secret field, and text that reads as a secret wherever it was typed, is never in the trail, whatever the
/// recorder kept: the step says that a secret was typed.
#[test]
fn the_recorded_trail_carries_each_acts_operands_and_never_the_text_of_a_typed_secret() {
    use serde_json::{Value as Json, json};
    let mut vault = Vault::installed();
    let opened = vault.open_seat(None);
    assert!(!opened.guest_fresh, "a new seat does not say that its guest is fresh: the open starts no guest and cannot promise it");
    let seat = opened.seat;
    for act in [Act::Click { target: "e1".into() }, Act::Type { target: "e2".into(), text: "bob@example.org".into(), clear: true }, Act::Select { target: "e2".into(), option: "one".into() }] {
        started(vault.act(None, seat, act), &verbs::ACT);
        vault.ticks(4);
    }
    // A recorder that kept as readable text what a person typed into the password field, and a card number typed
    // into a plain field.
    for (seq, name, locator, text) in [(4, "Password", "loc-e3", PASSWORD), (5, "Email", "loc-e2", CARD)] {
        let step = json!({ "seq": seq, "verb": "type", "url": format!("{SITE}/account"), "title": "Account", "target_name": name, "target_role": "textbox", "target_locator": locator, "text": text });
        vault.guest.lock().expect("the guest").recorded.push(step);
    }
    let recorded: pack_browser_automation::forms::Recorded = vault.done_by(None, verbs::RECORDED_READ, &SeatRef { seat }, home());
    let trail: Json = serde_json::from_slice(&recorded.trail).expect("the trail is JSON");
    let steps = trail["steps"].as_array().expect("the trail's steps");
    assert_eq!(steps.len(), 5, "{trail}");
    assert_eq!((&steps[0]["verb"], &steps[0]["target_name"], &steps[0]["target_role"], &steps[0]["target_locator"]), (&json!("click"), &json!("Help"), &json!("link"), &json!("loc-e1")));
    assert_eq!((&steps[1]["text"], &steps[1]["target_locator"], &steps[1]["secret_typed"]), (&json!("bob@example.org"), &json!("loc-e2"), &Json::Null));
    assert_eq!((&steps[2]["verb"], &steps[2]["option"]), (&json!("select"), &json!("one")));
    for secret in &steps[3..] {
        assert_eq!((&secret["text"], &secret["secret_typed"]), (&Json::Null, &json!(true)), "a typed secret leaves a mark and no text: {secret}");
    }
    let whole = String::from_utf8_lossy(&recorded.trail);
    assert!(!whole.contains(PASSWORD) && !whole.contains(CARD), "no text of a typed secret is handed on");
}
