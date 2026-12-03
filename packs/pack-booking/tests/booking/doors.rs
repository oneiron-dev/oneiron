//! The sentences of the gate (the brief, section 6) this version proves, one test each, named as the sentence.

use super::*;
use core_pack_api::rows::memory::{ClaimBody, TABLE_ENTITY};
use pack_booking::forms::{BookingRef, BookingShown, BookingState, PressOutcome};
use pack_booking::{kinds, receipts, words};
use pack_calendar::forms::{AttendeeSaid, EventPut, EventPutOutput, EventRef, EventSeen, OriginSaid, TimeKindSaid};
use proofs_host::{done, refused_with_receipt};

/// A busy hour in the host's calendar, put by the Owner with calendar's own verb.
fn busy_hour(vault: &mut Vault, uid: &str, start_utc: u64) -> Id {
    let real = |w: WallClock| pack_calendar::forms::WallClock { y: w.y, mo: w.mo, d: w.d, h: w.h, mi: w.mi, s: w.s };
    let put = EventPut {
        uid: Some(uid.into()),
        origin: Some(OriginSaid::Native),
        summary: "Dentist".into(),
        description: String::new(),
        time_kind: TimeKindSaid::Absolute,
        free: false,
        start: real(wall(start_utc)),
        end: Some(real(wall(start_utc + HOUR))),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: Vec::<AttendeeSaid>::new(),
        meeting_link: None,
        evidence: Vec::new(),
    };
    let put: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &put, home());
    put.event
}

/// Sentence 1, as far as it is proved: the slots are compared with slots COMPUTED BY HAND for fixed hours and busy
/// spans (one host, every day 09:00 to 17:00 UTC, hours on the hour). NOT PASSED in it: parity with the frozen
/// outputs of the old solver over routing and a zone other than UTC (BOOK-N1).
#[test]
fn a_published_page_with_one_event_type_booking_slots_gives_the_slots_computed_by_hand_for_fixed_hours_and_busy_spans_and_offers_no_time_at_which_the_host_is_busy() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let hours = |list: &[u64]| list.iter().map(|hour| day + hour * HOUR).collect::<Vec<_>>();
    let free = slots(&mut vault, &page, day, day + DAY - 1);
    assert_eq!(starts(&free.slots), hours(&[9, 10, 11, 12, 13, 14, 15, 16]), "nothing busy: 09:00 to 17:00, on the hour");
    // Busy 10:00 to 11:00: exactly that hour goes.
    busy_hour(&mut vault, "dentist-1@example.com", day + 10 * HOUR);
    let offered = slots(&mut vault, &page, day, day + DAY - 1);
    assert_eq!(starts(&offered.slots), hours(&[9, 11, 12, 13, 14, 15, 16]), "busy 10:00 to 11:00");
    // Busy 12:30 to 13:30 as well: it cuts into two hours, and both go.
    busy_hour(&mut vault, "dentist-2@example.com", day + 12 * HOUR + HOUR / 2);
    let offered = slots(&mut vault, &page, day, day + DAY - 1);
    assert_eq!(starts(&offered.slots), hours(&[9, 11, 14, 15, 16]), "busy 10:00 to 11:00 and 12:30 to 13:30");
    let busy = [(day + 10 * HOUR, day + 11 * HOUR), (day + 12 * HOUR + HOUR / 2, day + 13 * HOUR + HOUR / 2)];
    assert!(offered.slots.iter().all(|slot| busy.iter().all(|(from, to)| slot.end_utc <= *from || slot.start_utc >= *to)), "no slot at which the host is busy: {:?}", offered.slots);
}

/// Sentence 2, as far as it is proved. The two presses are calls of a HOLDER OF THE VERB'S POWER (the Owner in
/// person) through two pages, one after the other, and the press again is a NEW call that re-presents the hold
/// token. NOT PASSED in it: two VISITORS admitted by the page's token (G24: no door admits a press that proves a
/// token); a replay of the same call id; the "one commit" (the event commits in `calendar`'s own inner act, the
/// known limit LADOPT-N5, and the claims at the next tick, BOOK-N2). The invitation has its own doors (`invite.rs`).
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
    // The booking's row and the two token rows are written by the confirm; the claims by the pack's own work at
    // the next tick (BOOK-N2); the rows keep digests, never a token.
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.read::<ClaimBody>().is_some_and(|claim| claim.subject.0 == event)).count(), 0, "no claim before the tick");
    vault.ticks(2);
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

/// Sentence 3, as far as it is proved: the presses are calls of a HOLDER OF THE VERB'S POWER who presents a forged
/// page token, and the read of slots is that holder's. NOT PASSED in it: the same at a VISITOR's door, and "a good
/// one leaves a receipt that names the door" (G24: no door admits a press that proves a token; G36).
#[test]
fn a_press_by_a_holder_of_the_power_with_a_forged_page_token_writes_nothing_and_leaves_a_refusals_receipt_and_a_read_of_slots_has_no_field_of_an_event() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let forged = Page { page: page.page, token: "bkp_00000000000000000000000000000000".to_owned(), event_type: page.event_type };
    let before = own_rows(&mut vault);
    let (refusal, receipt) = refused_with_receipt(vault.owner_answer(verbs::HOLD, &hold_ask(&forged, "eve", day + 9 * HOUR), home()));
    assert_eq!(refusal.word, words::PAGE_GONE);
    assert_eq!(receipt.expect("the refusal leaves a receipt").verb, verbs::HOLD);
    let query = SlotsQuery { page: page.page, page_token: forged.token.clone(), event_type: page.event_type, from_utc: day, to_utc: day + DAY - 1, visitor_zone: "UTC".to_owned(), duration_min: None, cursor: None };
    assert_eq!(refusal_word(vault.owner_answer(verbs::SLOTS, &query, home())), words::PAGE_GONE.as_str());
    assert_eq!(own_rows(&mut vault), before, "the forged press wrote nothing");

    // A visitor's read with a booking and a busy hour in the window: instants and nothing of an event.
    let booked = booked(&mut vault, &page, "ada", day + 9 * HOUR);
    busy_hour(&mut vault, "dentist-2@example.com", day + 11 * HOUR);
    let query = SlotsQuery { page_token: page.token.clone(), ..query };
    let (output, _) = done(vault.owner_answer(verbs::SLOTS, &query, home()), &verbs::SLOTS);
    let shown: SlotsShown = postcard::from_bytes(&output).expect("the answer reads");
    assert_eq!(starts(&shown.slots), [10, 12, 13, 14, 15, 16].map(|hour| day + hour * HOUR).to_vec(), "the booked and the busy hour are not offered");
    let holds = |needle: &[u8]| output.windows(needle.len()).any(|window| window == needle);
    let event = booked.booking.expect("booked");
    assert!(!holds(b"Dentist") && !holds(BOOKER.as_bytes()) && !holds(&event.to_stored()) && !holds(b"intro"), "no title, attendee, id or key of an event in a visitor's read");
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

/// The claim `booking.booker` states the booker the confirm pinned, although another attendee stands FIRST on the
/// event by the time the pack's work states the facts.
#[test]
fn the_booker_claim_states_the_pinned_booker_although_another_attendee_stands_first_on_the_event_when_the_facts_are_stated() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let event = booked(&mut vault, &page, "ada", nine).booking.expect("booked");
    // Before the tick that states the facts: the host puts the event again with another attendee in front.
    let seen: EventSeen = vault.owner(pack_calendar::verbs::READ, &EventRef { event }, home());
    let mut attendees = vec![AttendeeSaid { who: "put-in-front@example.com".to_owned(), role: "req-participant".to_owned(), partstat: "needs-action".to_owned() }];
    attendees.extend(seen.attendees.clone());
    let again = EventPut { uid: Some(seen.uid.clone()), origin: Some(seen.origin), summary: seen.summary.clone(), description: seen.description.clone(), time_kind: seen.time_kind, free: seen.free, start: seen.start, end: seen.end, zone: None, rrule: None, exception_of: None, attendees, meeting_link: None, evidence: Vec::new() };
    let put: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &again, home());
    assert_eq!(put.event, event);
    vault.ticks(3);
    let bookers: Vec<String> = own_rows(&mut vault).iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|claim| claim.subject.0 == event && claim.predicate == kinds::BOOKER).map(|claim| claim.value).collect();
    assert_eq!(bookers, vec![BOOKER.to_owned()]);
}

/// What sentence 2's "a replayed press" comes to with answers that are kept nowhere. A repeat of the SAME call id of
/// a confirm is answered done with an EMPTY output and writes nothing; a press again by a NEW call that presents
/// the hold token again is answered the recorded answer and the same links. NOT PASSED: "a replayed press gets the
/// first answer and the same links" for a repeat of one call id.
#[test]
fn a_repeat_of_one_call_id_of_a_confirm_is_answered_an_empty_output_and_writes_nothing_and_a_press_again_by_a_new_call_gets_the_recorded_answer() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    vault.tick_after(10);
    let call = core_gate::types::CallId::of(&[b"booking door: one confirm told twice"]);
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&confirm_ask(&page, "ada", &held, nine)).expect("plain data"), ..core_pack_api::ActInput::default() }.encode();
    let tell = |vault: &mut Vault| vault.host().call_with_this_machines_key(call, verbs::CONFIRM, frame.clone(), home()).expect("this machine keeps the Owner's key");
    let (output, _) = done(tell(&mut vault), &verbs::CONFIRM);
    let first: Confirmed = postcard::from_bytes(&output).expect("the answer reads");
    assert_eq!(first.outcome, PressOutcome::Done);
    let before = own_rows(&mut vault);
    let (repeated, _) = done(tell(&mut vault), &verbs::CONFIRM);
    assert_eq!(repeated, Vec::<u8>::new(), "the Gate keeps no answer that carries a link: a repeat of the call id is answered empty");
    assert_eq!(own_rows(&mut vault), before, "the repeat wrote nothing");
    assert_eq!(confirm(&mut vault, &page, "ada", &held, nine), first, "a press again by a new call");
}
