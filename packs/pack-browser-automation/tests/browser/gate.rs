//! The sentences of the pack's gate (the brief's section 6), the CLIENT'S side of each, through the base host and
//! the real Gate against the scripted stand-in of the driver's contract. Every act goes through `open`, `call`
//! and `tick`: no Grant is given by hand and no hold is lifted by hand. A sentence's half that needs a running
//! guest is not proved here; the pack's notes say so sentence by sentence.

use crate::harness::*;
use core_gate::host::CallAnswer;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::base::register::Name;
use core_pack_api::base::fingerprint::{Id};
use core_pack_api::decls::setting::Value;
use core_secret::KeyHandle;
use pack_browser_automation::forms::{Act, OfferArgs, PictureArgs, PictureTrigger, ReleaseArgs, SeatRef, SeatSeen, SiteAction};
use pack_browser_automation::{keys, verbs, words};

fn row<'p>(page: &'p pack_browser_automation::forms::Observed, name: &str) -> &'p pack_browser_automation::forms::ObservedRow {
    page.rows.iter().find(|row| row.name == name).expect("the page shows the row")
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
    // In the SAME place WITH the member's preset, and not of the run: each read requires its
    // shut act power, so the Gate holds the call and discloses no seat, steps, trail, or page.
    let same_place_with_the_power = vault.let_in("member-c", Some(home())).key;
    for verb in [verbs::SEAT_READ, verbs::STEP_LIST, verbs::RECORDED_READ] {
        let answer = vault.call_with(
            Some(same_place_with_the_power),
            verb.clone(),
            &SeatRef { seat },
            home(),
        );
        vault.deny_held_power(answer, &verb);
    }
    let observe = vault.observe(Some(same_place_with_the_power), seat);
    vault.deny_held_power(observe, &verbs::OBSERVE);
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

fn seat_seen(answer: CallAnswer, verb: &Name) -> SeatSeen {
    decode(&done(answer, verb).0)
}

/// A press that did leave, settled by its receipt after a person took the guest: the press is made at the far
/// side and its answer is never heard; its receipt is found by the look-up; before the outcome is told a
/// person takes the guest. The step is then settled as pressed.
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

// A screenshot of a screen a person was using could be staged with the step.
#[test]
#[ignore = "takes 22 s: a guard of the Five-Loss Guard List in NOTES.md, run by name with --include-ignored"]
fn nothing_of_the_screen_is_kept_while_a_person_holds_the_guest_unless_the_owner_said_so() {
    let (mut vault, step) = a_press_in_flight_settled_while_a_person_holds_the_guest(false);
    assert_eq!((step.picture, step.picture_not_kept.clone()), (None, Some(words::HELD_BY_PERSON)), "no picture is kept, and the step says why: {step:?}");
    assert!(vault.large_bytes_holding(PICTURE).is_empty(), "nothing of the screen is in the large bytes");
    let (mut vault, step) = a_press_in_flight_settled_while_a_person_holds_the_guest(true);
    assert!(step.picture.is_some() && step.picture_not_kept.is_none(), "with the owner's setting on the picture is kept: {step:?}");
    assert!(!vault.large_bytes_holding(PICTURE).is_empty(), "the picture's bytes are kept as large bytes");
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

// Loss guarded: a typed password or card number is sent to the driver as plain text.
#[test]
fn a_typed_secret_is_refused_as_text() {
    let mut vault = Vault::installed();
    let seat = vault.open_seat(None).seat;
    let typed = refused(vault.act(None, seat, Act::Type { target: "e3".into(), text: PASSWORD.into(), clear: true }));
    assert_eq!(typed.word, words::USE_FILL_SECRET, "{}", typed.why);
    let card = refused(vault.act(None, seat, Act::Type { target: "e2".into(), text: CARD.into(), clear: false }));
    assert_eq!(card.word, words::USE_FILL_SECRET, "{}", card.why);
    assert_eq!(vault.acts_seen(), 0, "nothing reached the driver");
    assert!(vault.tables_holding(PASSWORD.as_bytes()).is_empty() && vault.tables_holding(CARD.as_bytes()).is_empty(), "the secret is in no stored row");
}
