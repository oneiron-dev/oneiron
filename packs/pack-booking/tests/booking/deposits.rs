//! The deposit through the test filler of `booking.payment` (the brief's sentences 4 and 5): every move is counted
//! at the far side (`teller.ledger`).

use super::teller::{self, Ledger};
use super::*;
use pack_booking::deposit_moves::DepositState;
use pack_booking::deposit_terms::{DepositRefundRule, DepositTerms};
use pack_booking::forms::{BookingRef, BookingSeen, BookingState, CancelAsk, Cancelled, CheckoutAsk, CheckoutOpened, DepositRow, Filler, PaymentRef, PaymentSeen, PaymentState, PressOutcome};
use pack_booking::{kinds, words};

const AMOUNT: u64 = 5_000;

/// A vault with calendar, the teller and this pack; the Owner names the teller as the filler.
fn paid_vault() -> Vault {
    let build = Build::default().with_pack(pack_calendar::declaration(), pack_calendar::body()).with_pack(teller::declaration(), teller::body()).with_pack(declaration(), pack_booking::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_calendar::declaration());
    vault.install(&teller::declaration());
    vault.install(&declaration());
    let _: Filler = vault.owner(verbs::PAYMENT_FILLER_SET, &Filler { pack: teller::PACK }, home());
    vault
}

/// A published page whose event type asks a deposit of 5,000 in `eur`: all back until a day before, half later.
fn paid_page(vault: &mut Vault) -> Page {
    let mut paid = terms("paid-hour");
    paid.deposit = Some(DepositTerms { amount_minor: AMOUNT, currency: "eur".to_owned(), refund: DepositRefundRule { full_refund_notice_secs: DAY, late_cancel_refund_percent: 50 } });
    let paid_type = event_type(vault, &paid);
    publish(vault, "paid-door", paid_type)
}

fn checkout(vault: &mut Vault, page: &Page, who: &str, held: &Held) -> CheckoutOpened {
    vault.owner(verbs::CHECKOUT_OPEN, &CheckoutAsk { page: page.page, page_token: page.token.clone(), hold_token: held.hold_token.clone(), session: session(who) }, home())
}

fn authorise(vault: &mut Vault, reference: Id) {
    let seen: PaymentSeen = vault.owner(teller::AUTHORISE, &PaymentRef { reference }, home());
    assert_eq!(seen.state, PaymentState::Authorised, "the visitor authorised the payment at the far side");
}

fn ledger(vault: &mut Vault, reference: Id) -> Ledger {
    vault.owner(teller::LEDGER, &PaymentRef { reference }, home())
}

fn deposit_of(vault: &mut Vault, event: Id) -> DepositRow {
    own_rows(vault).into_iter().filter(|(key, row)| row.kind == kinds::DEPOSIT && key.key.starts_with(&event.to_stored())).filter_map(|(_, row)| row.read_in_form::<DepositRow>().ok()).next().expect("the booking names its deposit")
}

/// Sentence 4. The "close after the intent of refund" is a provider that TAKES the refund and loses its answer,
/// then a close and a reopen: the look-up finds the refund and nothing is paid twice. NOT in it: the amounts as
/// entries of a line (G58): they stand in the deposit's row as the port's answers proved them.
#[test]
fn a_deposit_through_a_test_filler_of_booking_payment_checkout_authorised_confirm_captured_and_after_a_lost_answer_of_the_refund_a_reopen_and_a_tick_the_look_up_finds_it_and_nothing_is_paid_twice_and_what_went_back_is_not_above_what_came_in() {
    let mut vault = paid_vault();
    let page = paid_page(&mut vault);
    // Three days ahead: a cancel now gives all back.
    let nine = tomorrow(&vault) + 2 * DAY + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);

    // Not paid: no checkout, then a checkout nobody authorised.
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&page, "ada", &held, nine), home())), words::DEPOSIT_NOT_PAID.as_str());
    let opened = checkout(&mut vault, &page, "ada", &held);
    assert_eq!((opened.amount_minor, opened.currency.as_str(), opened.state), (AMOUNT, "eur", PaymentState::Open));
    assert_eq!(opened.expires_at, vault.now() / 1_000 + 900, "the lease lasts booking.checkout.ttl_secs");
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&page, "ada", &held, nine), home())), words::DEPOSIT_NOT_PAID.as_str(), "opened is not authorised");
    // The same hold opens the same payment: nothing is opened twice at the far side.
    assert_eq!(checkout(&mut vault, &page, "ada", &held).reference, opened.reference);
    assert_eq!(ledger(&mut vault, opened.reference).state, PaymentState::Open);

    authorise(&mut vault, opened.reference);
    let first = confirm(&mut vault, &page, "ada", &held, nine);
    assert_eq!(first.outcome, PressOutcome::Done);
    let event = first.booking.expect("booked");
    // Confirmed is not paid: the capture is due, and nothing was captured at the far side yet.
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::CaptureDue { amount_minor: AMOUNT });
    assert_eq!(ledger(&mut vault, opened.reference).captures, 0);
    // The settle job (once a minute): captured, once, proved by the far side's answer.
    vault.tick_after(60_000);
    vault.ticks(2);
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::Captured { amount_minor: AMOUNT });
    vault.tick_after(60_000);
    vault.ticks(2);
    let after_capture = ledger(&mut vault, opened.reference);
    assert_eq!((after_capture.state, after_capture.captured_minor, after_capture.captures, after_capture.capture_calls), (PaymentState::Captured, AMOUNT, 1, 1), "one capture, asked once");

    // The pack that moves the money does not change while a deposit stands; the same pack named again is taken.
    assert_eq!(refusal_word(vault.owner_answer(verbs::PAYMENT_FILLER_SET, &Filler { pack: pack_calendar::PACK }, home())), words::INVALID_REQUEST.as_str());
    let _: Filler = vault.owner(verbs::PAYMENT_FILLER_SET, &Filler { pack: teller::PACK }, home());

    // The visitor cancels three days ahead: all is owed back. The provider takes the refund and loses its answer.
    let _: u32 = vault.owner(teller::MOOD_SET, &1u32, home());
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: event, token: first.cancel_token.clone() }, home());
    assert_eq!(cancelled.refund_owed_minor, AMOUNT);
    vault.tick_after(60_000);
    vault.ticks(2);
    let lost = ledger(&mut vault, opened.reference);
    assert_eq!((lost.refunds.len(), lost.refund_calls), (1, 1), "the far side took the refund");
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::RefundDue { amount_minor: AMOUNT }, "an answer that proves nothing settles nothing");
    // A close, a reopen and a tick: the look-up finds the refund; no second refund is asked.
    vault.reopen();
    vault.tick_after(60_000);
    vault.ticks(2);
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::Refunded { amount_minor: AMOUNT });
    vault.tick_after(60_000);
    vault.ticks(2);
    let settled = ledger(&mut vault, opened.reference);
    assert_eq!((settled.refunds.len(), settled.refund_calls, settled.captures), (1, 1, 1), "nothing is paid twice: one refund, asked once, after one capture");
    assert!(settled.refunds.iter().map(|(_, amount)| amount).sum::<u64>() <= settled.captured_minor, "what went back is not above what came in");
    let booking: BookingSeen = vault.owner(verbs::BOOKING_READ, &BookingRef { booking: event }, home());
    assert_eq!(booking.state, BookingState::CancelledByVisitor);
}

/// A late cancel gives back the part the frozen terms say, never more; a host's cancel before the start gives all.
#[test]
fn a_late_visitors_cancel_gives_back_the_part_the_frozen_terms_say_and_a_hosts_cancel_gives_all() {
    let mut vault = paid_vault();
    let page = paid_page(&mut vault);
    let day = tomorrow(&vault);
    // An hour that is offered and starts within a day from now: inside the notice of the frozen terms.
    let now = vault.now() / 1_000;
    let soon = (now / HOUR + 1..now / HOUR + 24).map(|hour| hour * HOUR).find(|start| (9..17).contains(&((start % DAY) / HOUR))).expect("an offered hour within a day");
    assert!(soon - now < DAY, "the booked hour is inside the notice");
    let book = |vault: &mut Vault, who: &str, start: u64| {
        let held = hold(vault, &page, who, start);
        let opened = checkout(vault, &page, who, &held);
        authorise(vault, opened.reference);
        let confirmed = confirm(vault, &page, who, &held, start);
        vault.tick_after(60_000);
        vault.ticks(2);
        (opened.reference, confirmed)
    };
    let (reference, booked) = book(&mut vault, "ada", soon);
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: booked.booking.expect("booked"), token: booked.cancel_token.clone() }, home());
    let owed = AMOUNT / 2;
    assert_eq!(cancelled.refund_owed_minor, owed, "inside the notice: the late part of the frozen terms, 50 in 100");
    vault.tick_after(60_000);
    vault.ticks(2);
    let back = ledger(&mut vault, reference);
    assert_eq!(back.refunds.iter().map(|(_, amount)| *amount).collect::<Vec<_>>(), vec![owed]);

    // A host's cancel (an Owner in person, no token) before the start: all back.
    let (reference, booked) = book(&mut vault, "bob", day + 2 * DAY + 10 * HOUR);
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: booked.booking.expect("booked"), token: None }, home());
    assert_eq!(cancelled.refund_owed_minor, AMOUNT);
    vault.tick_after(60_000);
    vault.ticks(2);
    assert_eq!(ledger(&mut vault, reference).refunds.iter().map(|(_, amount)| *amount).collect::<Vec<_>>(), vec![AMOUNT]);
}

/// The Owner's return of a deposit (`booking.deposit.return`, the old rule `owner_return`), its three moves through
/// the door, counted at the far side: while a late cancel's part is still owed, the rest waits for that refund and
/// then goes, each under its own key; after a part went back, the rest goes at once; a capture still due is let go
/// and never captured. Asked again, a return moves nothing; what went back in all is what came in.
#[test]
fn the_owners_return_owes_the_rest_after_a_late_cancels_part_once_and_lets_a_capture_still_due_go() {
    use pack_booking::deposit_moves::OwnerReturn;
    use pack_booking::forms::{DepositReturnAsk, DepositReturned};
    let mut vault = paid_vault();
    let page = paid_page(&mut vault);
    let now = vault.now() / 1_000;
    let inside: Vec<u64> = (now / HOUR + 1..now / HOUR + 24).map(|hour| hour * HOUR).filter(|start| (9..17).contains(&((start % DAY) / HOUR))).collect();
    let settle = |vault: &mut Vault| {
        vault.tick_after(60_000);
        vault.ticks(2);
    };
    let book = |vault: &mut Vault, who: &str, start: u64| {
        let held = hold(vault, &page, who, start);
        let opened = checkout(vault, &page, who, &held);
        authorise(vault, opened.reference);
        (opened.reference, confirm(vault, &page, who, &held, start))
    };
    let give_back = |vault: &mut Vault, event: Id| -> DepositReturned { vault.owner(verbs::DEPOSIT_RETURN, &DepositReturnAsk { booking: event }, home()) };
    let refunds = |vault: &mut Vault, reference: Id| ledger(vault, reference).refunds.iter().map(|(_, amount)| *amount).collect::<Vec<_>>();

    // A late cancel owes half; the Owner's return before that refund is taken owes the rest after it.
    let (reference, booked) = book(&mut vault, "ada", inside[0]);
    let event = booked.booking.expect("booked");
    settle(&mut vault);
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: event, token: booked.cancel_token.clone() }, home());
    assert_eq!(cancelled.refund_owed_minor, AMOUNT / 2);
    let returned = give_back(&mut vault, event);
    assert_eq!((returned.moved, returned.state), (OwnerReturn::AfterOwedRefund, DepositState::RefundDue { amount_minor: AMOUNT / 2 }), "the refund owed keeps its amount and its key");
    assert_eq!(give_back(&mut vault, event).moved, OwnerReturn::Nothing, "asked again, a return moves nothing");
    for _ in 0..3 {
        settle(&mut vault);
    }
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::Refunded { amount_minor: AMOUNT });
    let after = ledger(&mut vault, reference);
    assert_eq!((refunds(&mut vault, reference), after.refund_calls), (vec![AMOUNT / 2, AMOUNT / 2], 2), "the late part, then the rest: each asked once");
    assert_eq!(give_back(&mut vault, event).moved, OwnerReturn::Nothing, "all went back: nothing is held");
    settle(&mut vault);
    assert_eq!(ledger(&mut vault, reference).refund_calls, 2, "no refund is asked after all went back");

    // A late cancel's part went back first: the return owes the rest at once.
    let (reference, booked) = book(&mut vault, "bob", inside[1]);
    let event = booked.booking.expect("booked");
    settle(&mut vault);
    let _: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: event, token: booked.cancel_token.clone() }, home());
    settle(&mut vault);
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::Refunded { amount_minor: AMOUNT / 2 });
    let returned = give_back(&mut vault, event);
    assert_eq!((returned.moved, returned.state), (OwnerReturn::Queued, DepositState::RefundDue { amount_minor: AMOUNT }), "owed in all: what went back and the rest");
    settle(&mut vault);
    settle(&mut vault);
    let back = ledger(&mut vault, reference);
    assert_eq!((refunds(&mut vault, reference), back.refund_calls, back.captured_minor), (vec![AMOUNT / 2, AMOUNT / 2], 2, AMOUNT));

    // A capture still due (the settle job has not fired since the confirm): let go, never captured.
    let far = tomorrow(&vault) + 2 * DAY + 10 * HOUR;
    let (reference, booked) = book(&mut vault, "cy", far);
    let event = booked.booking.expect("booked");
    // An admin holds every other power of the pack's preset, and not this one: the Owner's alone (a preset).
    let admin = vault.let_in("Admin", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(admin.person), Some(core_pack_api::decls::grant::roles::ADMIN), &[], core_pack_api::decls::grant::Reach::At(home()));
    let by_admin = vault.call_as(&admin.key, verbs::DEPOSIT_RETURN, &DepositReturnAsk { booking: event }, home());
    assert_eq!(refusal_word(by_admin), "grant.missing_power", "an admin holds no power to return a deposit");
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::CaptureDue { amount_minor: AMOUNT }, "and moves nothing");
    let returned = give_back(&mut vault, event);
    assert_eq!((returned.moved, returned.state), (OwnerReturn::Queued, DepositState::VoidDue));
    settle(&mut vault);
    let let_go = ledger(&mut vault, reference);
    assert_eq!((let_go.state, let_go.captures, let_go.void_calls), (PaymentState::Voided, 0, 1), "let go once, never captured");
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::Voided);
}

/// Sentence 5.
#[test]
fn a_checkout_that_is_not_confirmed_is_voided_at_its_leases_end_also_when_the_job_fires_late() {
    let mut vault = paid_vault();
    let page = paid_page(&mut vault);
    let day = tomorrow(&vault) + 2 * DAY;
    // One authorised and never confirmed; one that fires late (the vault stands closed past the lease's end).
    let held = hold(&mut vault, &page, "ada", day + 9 * HOUR);
    let opened = checkout(&mut vault, &page, "ada", &held);
    authorise(&mut vault, opened.reference);
    assert_eq!(ledger(&mut vault, opened.reference).state, PaymentState::Authorised);
    // (Each of `ticks` is a second later: 890 s and two ticks stand before the lease's end at 900 s.)
    vault.tick_after(890_000);
    vault.ticks(2);
    assert_eq!(ledger(&mut vault, opened.reference).state, PaymentState::Authorised, "still held before the lease's end");
    vault.tick_after(10_000);
    vault.ticks(2);
    let let_go = ledger(&mut vault, opened.reference);
    assert_eq!((let_go.state, let_go.void_calls, let_go.captures), (PaymentState::Voided, 1, 0), "let go at the lease's end, once, never captured");
    // The lapsed checkout confirms nothing.
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&page, "ada", &held, day + 9 * HOUR), home())), words::HOLD_GONE.as_str());

    let held = hold(&mut vault, &page, "bob", day + 10 * HOUR);
    let late = checkout(&mut vault, &page, "bob", &held);
    authorise(&mut vault, late.reference);
    // The job fires late: hours after the lease's end, across a close and a reopen.
    vault.reopen();
    vault.tick_after(5 * HOUR * 1_000);
    vault.ticks(3);
    let let_go = ledger(&mut vault, late.reference);
    assert_eq!((let_go.state, let_go.void_calls, let_go.captures), (PaymentState::Voided, 1, 0), "a late firing still lets the authorisation go");
}

/// A visitor's own move sets a ceiling on what his later cancel gives back: moved from inside the notice to far
/// ahead, the cancel still gives the late part and no more. Opening the checkout again does not move the lease.
#[test]
fn a_visitors_move_far_ahead_does_not_buy_back_a_late_cancels_full_refund_and_a_checkout_opened_again_keeps_its_lease() {
    use pack_booking::forms::{MoveAsk, Moved};
    let mut vault = paid_vault();
    let page = paid_page(&mut vault);
    // An hour that is offered and starts within a day from now (every hour from 09:00 to 16:00 is offered).
    let now = vault.now() / 1_000;
    let inside = (now / HOUR + 1..now / HOUR + 24).map(|hour| hour * HOUR).find(|start| (9..17).contains(&((start % DAY) / HOUR))).expect("an offered hour within a day");
    let held = hold(&mut vault, &page, "ada", inside);
    let opened = checkout(&mut vault, &page, "ada", &held);
    vault.tick_after(120_000);
    assert_eq!(checkout(&mut vault, &page, "ada", &held).expires_at, opened.expires_at, "the lease's end stands");
    authorise(&mut vault, opened.reference);
    let booked = confirm(&mut vault, &page, "ada", &held, inside);
    vault.tick_after(60_000);
    vault.ticks(2);
    let event = booked.booking.expect("booked");
    assert_eq!(deposit_of(&mut vault, event).state, DepositState::Captured { amount_minor: AMOUNT });
    // The visitor moves it five days ahead, then cancels: half, not all.
    let far = (inside / DAY + 5) * DAY + 9 * HOUR;
    let ask = MoveAsk { booking: event, token: booked.move_token.clone(), start_utc: far, end_utc: far + HOUR, visitor_zone: "UTC".to_owned(), start_wall: wall(far), end_wall: wall(far + HOUR) };
    let moved: Moved = vault.owner(verbs::RESCHEDULE, &ask, home());
    assert_eq!(moved.outcome, PressOutcome::Done);
    assert_eq!(deposit_of(&mut vault, event).refund_cap_minor, Some(AMOUNT / 2), "the ceiling of the slot he left");
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: event, token: booked.cancel_token.clone() }, home());
    assert_eq!(cancelled.refund_owed_minor, AMOUNT / 2);
    vault.tick_after(60_000);
    vault.ticks(2);
    assert_eq!(ledger(&mut vault, opened.reference).refunds.iter().map(|(_, amount)| *amount).collect::<Vec<_>>(), vec![AMOUNT / 2]);
}

/// Sentence 6 with a deposit: a host's cancel heard from `calendar` and a visitor's cancel, in both orders, give
/// ONE owed amount: the first cancel's. NOT in it: an echo of the owner's own cancel (#10364 is calendar's).
#[test]
fn a_hosts_cancel_heard_from_calendar_and_a_visitors_cancel_in_both_orders_give_one_owed_amount() {
    use pack_calendar::forms::{EventPutOutput, EventRef};
    let mut vault = paid_vault();
    let page = paid_page(&mut vault);
    // Two bookings inside the notice (a visitor's cancel owes half), captured.
    let now = vault.now() / 1_000;
    let hours: Vec<u64> = (now / HOUR + 1..now / HOUR + 24).map(|hour| hour * HOUR).filter(|start| (9..17).contains(&((start % DAY) / HOUR))).take(2).collect();
    let mut booked_with_deposit = Vec::new();
    for (who, start) in [("ada", hours[0]), ("bob", hours[1])] {
        let held = hold(&mut vault, &page, who, start);
        let opened = checkout(&mut vault, &page, who, &held);
        authorise(&mut vault, opened.reference);
        booked_with_deposit.push((opened.reference, confirm(&mut vault, &page, who, &held, start)));
    }
    vault.tick_after(60_000);
    vault.ticks(2);
    let (first_reference, first) = booked_with_deposit[0].clone();
    let (second_reference, second) = booked_with_deposit[1].clone();
    let (first_event, second_event) = (first.booking.expect("booked"), second.booking.expect("booked"));
    assert_eq!(deposit_of(&mut vault, first_event).state, DepositState::Captured { amount_minor: AMOUNT });

    // The host first (said in calendar, heard): all is owed. The visitor's cancel after it changes nothing.
    let _: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_CANCEL, &EventRef { event: first_event }, home());
    vault.ticks(3);
    assert_eq!(deposit_of(&mut vault, first_event).state, DepositState::RefundDue { amount_minor: AMOUNT }, "the heard host's cancel owes all");
    let after: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: first_event, token: first.cancel_token.clone() }, home());
    assert_eq!(after.refund_owed_minor, AMOUNT, "the visitor's cancel after it answers what is owed and lowers nothing");
    vault.tick_after(60_000);
    vault.ticks(2);
    assert_eq!(ledger(&mut vault, first_reference).refunds.iter().map(|(_, amount)| *amount).collect::<Vec<_>>(), vec![AMOUNT], "one refund of all");

    // The visitor first (inside the notice: half). The host's cancel heard after it changes nothing.
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: second_event, token: second.cancel_token.clone() }, home());
    assert_eq!(cancelled.refund_owed_minor, AMOUNT / 2);
    vault.ticks(3);
    assert_eq!(deposit_of(&mut vault, second_event).state, DepositState::RefundDue { amount_minor: AMOUNT / 2 }, "what the pack hears of the cancelled event owes nothing more");
    vault.tick_after(60_000);
    vault.ticks(2);
    assert_eq!(ledger(&mut vault, second_reference).refunds.iter().map(|(_, amount)| *amount).collect::<Vec<_>>(), vec![AMOUNT / 2], "one refund of the late part");
}

/// The erase of an event takes its deposit's row with the booking's other rows; the erase of a page takes its
/// published state, its holds and its checkouts.
#[test]
fn the_erase_of_an_event_takes_its_deposits_row_and_the_erase_of_a_page_takes_its_state_its_holds_and_its_checkouts() {
    use core_pack_api::rows::memory::TABLE_ENTITY;
    let mut vault = paid_vault();
    let page = paid_page(&mut vault);
    let day = tomorrow(&vault) + 2 * DAY;
    let held = hold(&mut vault, &page, "ada", day + 9 * HOUR);
    let opened = checkout(&mut vault, &page, "ada", &held);
    authorise(&mut vault, opened.reference);
    let event = confirm(&mut vault, &page, "ada", &held, day + 9 * HOUR).booking.expect("booked");
    vault.tick_after(60_000);
    vault.ticks(2);
    // A second session's open checkout and hold stand under the page.
    let other = hold(&mut vault, &page, "bob", day + 10 * HOUR);
    checkout(&mut vault, &page, "bob", &other);
    let under = |vault: &mut Vault, id: Id| -> Vec<String> { own_rows(vault).into_iter().filter(|(key, _)| key.key.starts_with(&id.to_stored())).map(|(_, row)| row.kind.as_str().to_owned()).collect() };
    let of_event = under(&mut vault, event);
    assert!(of_event.contains(&kinds::DEPOSIT.as_str().to_owned()) && of_event.contains(&kinds::BOOKING.as_str().to_owned()), "the deposit's and the booking's rows stand under the event: {of_event:?}");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, event), home());
    assert!(under(&mut vault, event).is_empty(), "the erase of the event took every row of the pack under it");

    let of_page = under(&mut vault, page.page);
    for kind in [kinds::PAGE_STATE, kinds::HOLD, kinds::DEPOSIT] {
        assert!(of_page.contains(&kind.as_str().to_owned()), "a row of {kind} stands under the page: {of_page:?}");
    }
    vault.erase(&RowKey::by_id(TABLE_ENTITY, page.page), home());
    assert!(under(&mut vault, page.page).is_empty(), "the erase of the page took its state, its holds and its checkouts");
    let query = SlotsQuery { page: page.page, page_token: page.token.clone(), event_type: page.event_type, from_utc: day, to_utc: day + DAY - 1, visitor_zone: "UTC".to_owned(), duration_min: None, cursor: None };
    assert_eq!(refusal_word(vault.owner_answer(verbs::SLOTS, &query, home())), words::PAGE_GONE.as_str());
}
