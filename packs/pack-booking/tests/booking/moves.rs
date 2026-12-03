//! The rules of the old moves (`booking/lifecycle/transition.rs`), each through the base host, and the close and
//! reopen every pack owes.

use super::*;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, TABLE_ENTITY};
use pack_booking::forms::{BookingRef, BookingSeen, BookingState, CancelAsk, Cancelled, MoveAsk, Moved, PressOutcome};
use pack_booking::{kinds, words};
use pack_calendar::forms::{EventRef, EventSeen, StatusSaid};
use proofs_host::done;

fn events(vault: &mut Vault) -> Vec<Id> {
    scan(vault).into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).filter_map(|(key, _)| Id::from_stored(&key.key)).collect()
}

fn event_seen(vault: &mut Vault, event: Id) -> EventSeen {
    vault.owner(pack_calendar::verbs::READ, &EventRef { event }, home())
}

fn read(vault: &mut Vault, booking: Id) -> BookingSeen {
    vault.owner(verbs::BOOKING_READ, &BookingRef { booking }, home())
}

fn move_ask(booking: Id, token: Option<&str>, start_utc: u64) -> MoveAsk {
    MoveAsk { booking, token: token.map(str::to_owned), start_utc, end_utc: start_utc + HOUR, visitor_zone: "UTC".to_owned(), start_wall: wall(start_utc), end_wall: wall(start_utc + HOUR) }
}

/// The believed status claims of the pack about one event.
fn status_in_force(vault: &mut Vault, event: Id) -> Vec<String> {
    own_rows(vault)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::STATUS)
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|claim| claim.subject.0 == event && claim.belief == BeliefState::Believed)
        .map(|claim| claim.value)
        .collect()
}

/// BOOK-I1: nothing confirms on a lapsed hold; the lapsed hold frees its slot; the sweep deletes it.
#[test]
fn nothing_confirms_on_a_lapsed_hold_its_slot_is_offered_again_and_the_sweep_deletes_it() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    assert_eq!(held.expires_at, vault.now() / 1_000 + 300, "a hold lasts booking.hold.ttl_secs, 300 by default");
    // While it is live, another session is not offered the slot.
    assert_eq!(refusal_word(vault.owner_answer(verbs::HOLD, &hold_ask(&page, "bob", nine), home())), words::SLOT_TAKEN.as_str());
    vault.tick_after(301_000);
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&page, "ada", &held, nine), home())), words::HOLD_GONE.as_str());
    assert!(events(&mut vault).is_empty(), "no event was written for the lapsed hold");
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.kind == kinds::HOLD).count(), 1, "the lapsed hold's row stands until the sweep");
    // The slot is offered again, and the sweep (once an hour) deletes what lapsed.
    hold(&mut vault, &page, "bob", nine);
    vault.tick_after(3_600_000);
    vault.ticks(3);
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.kind == kinds::HOLD).count(), 0, "the sweep deleted both lapsed holds");
}

/// A hold token of another session, or a wrong one, finds no hold: one word.
#[test]
fn a_hold_token_of_another_session_finds_no_hold() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&page, "eve", &held, nine), home())), words::HOLD_GONE.as_str(), "ada's token in eve's session");
    let forged = Held { hold_token: "bkh_00000000000000000000000000000000".to_owned(), expires_at: held.expires_at };
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&page, "ada", &forged, nine), home())), words::HOLD_GONE.as_str(), "a forged token in ada's session");
    assert!(events(&mut vault).is_empty());
}

/// `calendar` says what instants a wall time is: a confirm whose wall says another time than the held slot is
/// refused, the event it put is taken back, and no row of a booking is written.
#[test]
fn a_wall_time_that_is_not_the_held_slot_is_refused_and_leaves_no_booking() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    let wrong = ConfirmAsk { start_wall: wall(nine + 2 * HOUR), end_wall: wall(nine + 3 * HOUR), ..confirm_ask(&page, "ada", &held, nine) };
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &wrong, home())), words::INVALID_REQUEST.as_str());
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.kind == kinds::BOOKING || row.kind == kinds::TOKEN).count(), 0, "no booking and no token");
    for event in events(&mut vault) {
        assert_eq!(event_seen(&mut vault, event).status, StatusSaid::Cancelled, "an event put at the wrong time is taken back");
    }
    // The hold still stands: the right wall confirms it.
    let right = confirm(&mut vault, &page, "ada", &held, nine);
    assert_eq!(right.outcome, PressOutcome::Done);
    assert_eq!(event_seen(&mut vault, right.booking.expect("booked")).span_utc, Some((nine, nine + HOUR - 1)));
}

/// One logical cancel, one increment, however many presses; the slot is back in the offer; the status in force is
/// the cancel's. A token of another scope, or a wrong one, opens nothing.
#[test]
fn a_cancel_by_its_token_cancels_once_frees_the_slot_and_states_the_status_and_another_token_opens_nothing() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let nine = day + 9 * HOUR;
    let first = booked(&mut vault, &page, "ada", nine);
    vault.ticks(2);
    let event = first.booking.expect("booked");
    assert_eq!(status_in_force(&mut vault, event), vec!["confirmed".to_owned()]);
    assert!(!starts(&slots(&mut vault, &page, day, day + DAY - 1).slots).contains(&nine), "the booked hour is not offered");
    for wrong in [Some("bkc_0000".to_owned()), first.move_token.clone(), None::<String>.filter(|_| false)] {
        let Some(wrong) = wrong else { continue };
        assert_eq!(refusal_word(vault.owner_answer(verbs::CANCEL, &CancelAsk { booking: event, token: Some(wrong) }, home())), words::NO_SUCH_BOOKING.as_str());
    }
    let ask = CancelAsk { booking: event, token: first.cancel_token.clone() };
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &ask, home());
    assert!(cancelled.revision > first.revision, "calendar's revision went up: {} then {}", first.revision, cancelled.revision);
    assert_eq!(event_seen(&mut vault, event).status, StatusSaid::Cancelled);
    assert_eq!(read(&mut vault, event).state, BookingState::CancelledByVisitor);
    assert_eq!(status_in_force(&mut vault, event), vec!["cancelled;visitor".to_owned()], "the earlier status is withdrawn");
    assert!(starts(&slots(&mut vault, &page, day, day + DAY - 1).slots).contains(&nine), "the cancelled hour is offered again");
    // The press again: the same answer, nothing written, no second increment.
    let before = own_rows(&mut vault);
    let again: Cancelled = vault.owner(verbs::CANCEL, &ask, home());
    assert_eq!(again, cancelled);
    assert_eq!(own_rows(&mut vault), before);
    assert_eq!(event_seen(&mut vault, event).revision, cancelled.revision);
    // A cancelled booking is not moved.
    let moved = move_ask(event, first.move_token.as_deref(), day + 13 * HOUR);
    assert_eq!(refusal_word(vault.owner_answer(verbs::RESCHEDULE, &moved, home())), words::NOT_MOVABLE.as_str());
}

/// An Owner in person cancels with no token: the status says the host cancelled.
#[test]
fn an_owner_in_person_cancels_with_no_token_and_the_status_says_the_host() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let event = booked(&mut vault, &page, "ada", nine).booking.expect("booked");
    // Cancelled before the pack's work stated the facts: the work then states no `confirmed`.
    let _: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: event, token: None }, home());
    vault.ticks(2);
    assert_eq!(read(&mut vault, event).state, BookingState::CancelledByHost);
    assert_eq!(status_in_force(&mut vault, event), vec!["cancelled;host".to_owned()]);
}

/// One event and one UID for a booking's life (BOOK-I2): a move keeps the event and raises its revision; a press
/// again answers the move that happened; a busy target is answered taken; a started booking is not moved.
#[test]
fn a_move_keeps_the_event_and_raises_its_revision_a_busy_target_is_taken_and_a_started_booking_is_not_moved() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, one, three) = (day + 9 * HOUR, day + 13 * HOUR, day + 15 * HOUR);
    let first = booked(&mut vault, &page, "ada", nine);
    let other = booked(&mut vault, &page, "bob", three);
    let event = first.booking.expect("booked");
    let uid = event_seen(&mut vault, event).uid;
    assert_eq!(refusal_word(vault.owner_answer(verbs::RESCHEDULE, &move_ask(event, first.cancel_token.as_deref(), one), home())), words::NO_SUCH_BOOKING.as_str(), "the cancel token moves nothing");
    let ask = move_ask(event, first.move_token.as_deref(), one);
    let moved: Moved = vault.owner(verbs::RESCHEDULE, &ask, home());
    assert_eq!((moved.outcome, moved.booking), (PressOutcome::Done, event));
    assert!(moved.revision > first.revision);
    let seen = event_seen(&mut vault, event);
    assert_eq!((seen.span_utc, seen.uid.clone(), seen.attendees.len()), (Some((one, one + HOUR - 1)), uid, 1), "the same event and UID at the new time, its attendee kept");
    assert_eq!(events(&mut vault).len(), 2, "no third event");
    let offered = starts(&slots(&mut vault, &page, day, day + DAY - 1).slots);
    assert!(offered.contains(&nine) && !offered.contains(&one), "the old hour is free, the new one is not: {offered:?}");
    // The press again: the move that happened, nothing written.
    let before = own_rows(&mut vault);
    let again: Moved = vault.owner(verbs::RESCHEDULE, &ask, home());
    assert_eq!(again, moved);
    assert_eq!(own_rows(&mut vault), before);
    // A target another booking has: taken, with other slots, nothing written.
    let (output, _) = done(vault.owner_answer(verbs::RESCHEDULE, &move_ask(event, first.move_token.as_deref(), three), home()), &verbs::RESCHEDULE);
    let taken: Moved = postcard::from_bytes(&output).expect("the answer reads");
    assert_eq!(taken.outcome, PressOutcome::Taken);
    assert!(!taken.alternatives.is_empty() && taken.alternatives.iter().all(|slot| slot.start_utc != three && slot.start_utc != one));
    assert_eq!(own_rows(&mut vault), before);
    assert_eq!(read(&mut vault, other.booking.expect("booked")).start_utc, three);
    // The start second itself is the line: from it the booking is not moved while the Setting is off.
    let until_start = (one - vault.now() / 1_000) * 1_000;
    vault.tick_after(until_start);
    let refusal = proofs_host::refused(vault.owner_answer(verbs::RESCHEDULE, &move_ask(event, first.move_token.as_deref(), one + DAY), home()));
    assert_eq!(refusal.word, words::NOT_MOVABLE);
    assert!(refusal.why.contains("booking.reschedule.after_start"), "the refusal names the Setting that lets the move through: {}", refusal.why);
}

/// Zone rules are `calendar`'s alone until the contract shows civil time: another zone is refused by its own word.
#[test]
fn a_zone_other_than_utc_is_refused_by_its_own_word() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let query = SlotsQuery { page: page.page, page_token: page.token.clone(), event_type: page.event_type, from_utc: day, to_utc: day + DAY - 1, visitor_zone: "Europe/Berlin".to_owned(), duration_min: None, cursor: None };
    assert_eq!(refusal_word(vault.owner_answer(verbs::SLOTS, &query, home())), words::ZONE_NOT_SERVED.as_str());
    let mut tokyo = terms("tokyo-hours");
    tokyo.hosts[0].host_tz = "Asia/Tokyo".to_owned();
    let tokyo_type = event_type(&mut vault, &tokyo);
    let tokyo_page = publish(&mut vault, "tokyo-door", tokyo_type);
    let query = SlotsQuery { page: tokyo_page.page, page_token: tokyo_page.token, event_type: tokyo_type, visitor_zone: "UTC".to_owned(), ..query };
    assert_eq!(refusal_word(vault.owner_answer(verbs::SLOTS, &query, home())), words::ZONE_NOT_SERVED.as_str());
}

/// A page taken back opens nothing; published again, the old token stays dead and the new one opens.
#[test]
fn an_unpublished_page_opens_nothing_and_its_old_token_stays_dead() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let _: PageStored = vault.owner(verbs::PAGE_UNPUBLISH, &PageRef { page: page.page }, home());
    assert_eq!(refusal_word(vault.owner_answer(verbs::HOLD, &hold_ask(&page, "ada", day + 9 * HOUR), home())), words::PAGE_GONE.as_str());
    let again: Published = vault.owner(verbs::PAGE_PUBLISH, &PageRef { page: page.page }, home());
    assert_ne!(again.page_token, page.token);
    assert_eq!(refusal_word(vault.owner_answer(verbs::HOLD, &hold_ask(&page, "ada", day + 9 * HOUR), home())), words::PAGE_GONE.as_str(), "the old token");
    let fresh = Page { page: page.page, token: again.page_token, event_type: page.event_type };
    hold(&mut vault, &fresh, "ada", day + 9 * HOUR);
}

/// An event type with a deposit is not published while no pack fills the port `booking.payment`.
#[test]
fn an_event_type_with_a_deposit_is_not_published_while_no_pack_fills_the_payment_port() {
    use pack_booking::deposit_terms::{DepositRefundRule, DepositTerms};
    let mut vault = vault();
    let mut paid = terms("paid-hour");
    paid.deposit = Some(DepositTerms { amount_minor: 5_000, currency: "eur".to_owned(), refund: DepositRefundRule { full_refund_notice_secs: 86_400, late_cancel_refund_percent: 50 } });
    let paid_type = event_type(&mut vault, &paid);
    let stored: PageStored = vault.owner(verbs::PAGE_PUT, &PagePut { terms: PageTerms { key: "paid-door".to_owned(), display_name: "Paid".to_owned(), event_types: vec![paid_type], invite_from: None } }, home());
    assert_eq!(refusal_word(vault.owner_answer(verbs::PAGE_PUBLISH, &PageRef { page: stored.page }, home())), words::DEPOSIT_NOT_PAID.as_str());
}

/// Close, reopen and tick: the same result, once.
#[test]
fn after_a_close_a_reopen_and_ticks_the_booking_stands_once_and_a_press_again_answers_the_same() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    let first = confirm(&mut vault, &page, "ada", &held, nine);
    vault.ticks(2);
    let event = first.booking.expect("booked");
    let before = own_rows(&mut vault);
    assert_eq!(before.iter().filter(|(_, row)| row.read::<ClaimBody>().is_some_and(|claim| claim.subject.0 == event)).count(), 4, "the four facts, once");
    vault.reopen();
    vault.ticks(4);
    assert_eq!(own_rows(&mut vault), before, "a reopen and ticks change nothing");
    assert_eq!(events(&mut vault), vec![event], "one event");
    assert_eq!(confirm(&mut vault, &page, "ada", &held, nine), first);
    assert_eq!(read(&mut vault, event).state, BookingState::Confirmed);
}
