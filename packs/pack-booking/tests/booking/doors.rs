//! The sentences of the gate (the brief, section 6) this version proves, one test each, named as the sentence.

use super::*;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{ClaimBody, TABLE_ENTITY};
use pack_booking::forms::{BookingRef, BookingShown, BookingState, PressOutcome};
use pack_booking::{keys, kinds, receipts, words};
use pack_calendar::forms::{EventRef, EventSeen};
use proofs_host::{done, refused};

/// With nothing set an event type offers every length its owner lists, past the 1,024 the code once stopped at; a
/// number the Owner sets binds.
#[test]
fn an_event_type_offers_every_length_its_owner_lists_until_he_sets_a_number() {
    let mut vault = vault();
    let mut many = terms("any-length");
    many.allowed_durations_min = (1..=1_025).collect();
    event_type(&mut vault, &many);

    vault.put_setting(keys::EVENT_TYPE_MAX_LENGTHS, SettingValue::Int(1_024));
    many.key = "one-too-many".to_owned();
    let refusal =
        refused(vault.owner_answer(verbs::EVENT_TYPE_PUT, &EventTypePut { terms: many }, home()));
    assert_eq!(refusal.word, words::INVALID_EVENT_TYPE);
}

/// Sentence 2, as far as it is proved. The two presses are calls of a HOLDER OF THE VERB'S POWER (the Owner in
/// person) through two pages, one after the other, and the press again is a NEW call that re-presents the hold
/// token. NOT PASSED in it: two VISITORS admitted by the page's token (G24: no door admits a press that proves a
/// token); a replay of the same call id; the "one commit" (the event commits in `calendar`'s own inner act, the
/// known limit LADOPT-N5; the claims are stated in the confirm's own act). The invitation has its own doors (`invite.rs`).
#[test]
fn two_presses_of_one_slot_by_a_holder_of_the_power_through_two_pages_the_first_confirm_writes_the_event_and_the_token_digests_the_second_gets_taken_with_other_slots_and_nothing_written_a_press_again_gets_the_recorded_answer_and_the_same_links_and_no_row_of_any_table_keeps_a_link() {
    let mut vault = vault();
    let first_page = published_page(&mut vault);
    // A second page that offers the same event type: holds are a page's own, so two visitors can hold one slot of
    // one host through two pages.
    let second_page = publish(&mut vault, "second-door", first_page.event_type);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let ada = hold(&mut vault, &first_page, "ada", nine);
    let bob = hold(&mut vault, &second_page, "bob", nine);

    let first = confirm(&mut vault, &first_page, "ada", &ada, nine);
    assert_eq!(first.outcome, PressOutcome::Done);
    let event = first.booking.expect("the first confirm answers the booking");
    let (cancel_token, move_token) = (first.cancel_token.clone().expect("a cancel token"), first.move_token.clone().expect("a move token"));
    // The event stands in calendar at the held slot, with the booker as its attendee.
    let seen: EventSeen = vault.owner(pack_calendar::verbs::READ, &EventRef { event }, home());
    assert_eq!(seen.span_utc, Some((nine, nine + HOUR - 1)));
    assert_eq!(seen.attendees.iter().map(|a| a.who.as_str()).collect::<Vec<_>>(), vec![BOOKER]);
    // The booking's row, the token rows and the four claims are written by the confirm, in its own commit, before
    // any tick; the rows keep digests, never a token.
    let rows = own_rows(&mut vault);
    let claims: Vec<(String, String)> = rows.iter().filter_map(|(_, row)| row.read::<ClaimBody>().filter(|claim| claim.subject.0 == event).map(|claim| (claim.predicate.as_str().to_owned(), claim.value))).collect();
    for (predicate, value) in [(kinds::STATUS, "confirmed".to_owned()), (kinds::EVENT_TYPE_REF, first_page.event_type.to_hex()), (kinds::BOOKER, BOOKER.to_owned()), (kinds::SOURCE_PAGE, first_page.page.to_hex())] {
        assert!(claims.contains(&(predicate.as_str().to_owned(), value.clone())), "the claim {predicate} = {value} is on the event: {claims:?}");
    }
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::BOOKING).count(), 1);
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == kinds::TOKEN).count(), 3, "the digests of the cancel, the move and the hold token");
    // The answers that carry a bearer link are kept nowhere: NO row of ANY table holds one, the Gate's included.
    for token in [&cancel_token, &move_token, &ada.hold_token, &bob.hold_token, &first_page.token, &second_page.token] {
        let holding = tables_holding(&mut vault, token.as_bytes());
        assert!(holding.is_empty(), "no row of any table keeps a bearer link: {holding:?}");
    }

    // The second visitor: taken, with other slots, and nothing written.
    let before = own_rows(&mut vault);
    let (output, receipt) = done(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&second_page, "bob", &bob, nine), home()), &verbs::CONFIRM);
    let second: Confirmed = postcard::from_bytes(&output).expect("the answer reads");
    assert_eq!((second.outcome, second.booking, second.cancel_token, second.move_token), (PressOutcome::Taken, None, None, None));
    assert_eq!(receipt.word, Some(receipts::TAKEN), "the receipt ends in the word taken");
    assert!(!second.alternatives.is_empty() && second.alternatives.iter().all(|slot| slot.start_utc != nine), "other slots, never the taken one: {:?}", second.alternatives);
    assert_eq!(own_rows(&mut vault), before, "the second press wrote nothing");
    let events = scan(&mut vault).into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).count();
    assert_eq!(events, 1, "one event for one slot");

    // The first press again: the recorded answer and the same links, and nothing written.
    let again = confirm(&mut vault, &first_page, "ada", &ada, nine);
    assert_eq!(again, first);
    assert_eq!(own_rows(&mut vault), before, "the press again wrote nothing");
    for token in [&cancel_token, &move_token, &ada.hold_token] {
        let holding = tables_holding(&mut vault, token.as_bytes());
        assert!(holding.is_empty(), "no row of any table keeps a bearer link after the press again: {holding:?}");
    }
    let read: BookingShown = vault.owner(verbs::BOOKING_READ, &BookingRef { booking: event }, home());
    assert_eq!((read.state, read.start_utc, read.end_utc, read.page), (BookingState::Confirmed, nine, nine + HOUR, first_page.page));
}

/// The caps count the pack's confirmed bookings by the visitor's days, and a long window is answered in pages of
/// `booking.public.slots_page_size`.
#[test]
fn a_daily_cap_fills_its_day_and_a_long_window_is_answered_in_pages() {
    let mut vault = vault();
    let mut capped = terms("capped-hour");
    capped.daily_cap = Some(1);
    let capped_type = event_type(&mut vault, &capped);
    let page = publish(&mut vault, "capped-door", capped_type);
    let day = tomorrow(&vault);
    assert_eq!(slots(&mut vault, &page, day, day + DAY - 1).slots.len(), 8);
    booked(&mut vault, &page, "ada", day + 9 * HOUR);
    let full = slots(&mut vault, &page, day, day + 2 * DAY - 1);
    assert!(full.slots.iter().all(|slot| slot.start_utc >= day + DAY), "the capped day offers nothing more: {:?}", full.slots);
    assert_eq!(full.slots.len(), 8, "the next day is whole");
    assert_eq!(full.full_days, vec![pack_booking::forms::FullDayShown { day: (day / DAY) as i64, cap: pack_booking::forms::CapShown::Daily }]);

    // Twenty days of eight hours: 160 slots, in pages of 128.
    let plain = published_page(&mut vault);
    let query = SlotsQuery { page: plain.page, page_token: plain.token.clone(), event_type: plain.event_type, from_utc: day + DAY, to_utc: day + 21 * DAY - 1, visitor_zone: "UTC".to_owned(), duration_min: None, cursor: None };
    let first: SlotsShown = vault.owner(verbs::SLOTS, &query, home());
    assert_eq!((first.slots.len(), first.next), (128, Some(128)));
    let second: SlotsShown = vault.owner(verbs::SLOTS, &SlotsQuery { cursor: first.next, ..query }, home());
    assert_eq!((second.slots.len(), second.next), (32, None));
    assert!(first.slots.last().expect("a slot").start_utc < second.slots[0].start_utc, "the pages go on in the solver's order");
}

// Loss guarded: a forged page token reads slots and makes holds on another's page.
#[test]
fn a_press_with_a_forged_page_token_writes_nothing() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let forged = Page { page: page.page, token: "bkp_00000000000000000000000000000000".to_owned(), event_type: page.event_type };
    let before = own_rows(&mut vault);
    let refusal = refused(vault.owner_answer(verbs::HOLD, &hold_ask(&forged, "eve", day + 9 * HOUR), home()));
    assert_eq!(refusal.word, words::PAGE_GONE);
    let query = SlotsQuery { page: page.page, page_token: forged.token.clone(), event_type: page.event_type, from_utc: day, to_utc: day + DAY - 1, visitor_zone: "UTC".to_owned(), duration_min: None, cursor: None };
    assert_eq!(refusal_word(vault.owner_answer(verbs::SLOTS, &query, home())), words::PAGE_GONE.as_str());
    assert_eq!(own_rows(&mut vault), before, "the forged press wrote nothing");
    let held = hold(&mut vault, &page, "ada", day + 9 * HOUR);
    assert!(!held.hold_token.is_empty(), "the true token holds the slot");
}
