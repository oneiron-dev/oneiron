//! What the pack hears from `calendar`: a cancel said there, a new time (the state half of the brief's sentence 6;
//! its amounts wait for the deposit's moves).

use super::*;
use core_pack_api::rows::memory::{BeliefState, ClaimBody};
use pack_booking::forms::{BookingRef, BookingShown, BookingState, CancelAsk, Cancelled};
use pack_booking::kinds;
use pack_calendar::forms::{EventPut, EventPutOutput, EventRef, EventSeen};

fn read(vault: &mut Vault, booking: Id) -> BookingShown {
    vault.owner(verbs::BOOKING_READ, &BookingRef { booking }, home())
}

fn offered(vault: &mut Vault, page: &Page, day: u64) -> Vec<u64> {
    starts(&slots(vault, page, day, day + DAY - 1).slots)
}

fn status_in_force(vault: &mut Vault, event: Id) -> Vec<String> {
    own_rows(vault).into_iter().filter(|(_, row)| row.kind == kinds::STATUS).filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|claim| claim.subject.0 == event && claim.belief == BeliefState::Believed).map(|claim| claim.value).collect()
}

/// The state half of sentence 6: a host's cancel heard from `calendar` and a visitor's cancel, in both orders,
/// give ONE cancel. In the second order the host ALSO cancels in calendar after the visitor did, and that cancel
/// is heard. NOT PASSED in it: the owed amount (THE MONEY PATH IS CLOSED UNTIL G58).
#[test]
fn a_hosts_cancel_heard_from_calendar_and_a_visitors_cancel_in_both_orders_give_one_cancel() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, ten) = (day + 9 * HOUR, day + 10 * HOUR);
    let first = booked(&mut vault, &page, "ada", nine);
    let second = booked(&mut vault, &page, "bob", ten);
    vault.ticks(2);
    let (event, other) = (first.booking.expect("booked"), second.booking.expect("booked"));

    // The host cancels in calendar, with calendar's own verb. Until the pack hears it, its own row still holds the hour.
    let _: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_CANCEL, &EventRef { event }, home());
    assert_eq!(read(&mut vault, event).state, BookingState::Confirmed, "not heard yet");
    assert!(!offered(&mut vault, &page, day).contains(&nine), "the pack's own row holds the hour until the cancel is heard");
    vault.ticks(3);
    assert_eq!(read(&mut vault, event).state, BookingState::CancelledByHost);
    assert_eq!(status_in_force(&mut vault, event), vec!["cancelled;host".to_owned()]);
    assert!(offered(&mut vault, &page, day).contains(&nine), "the heard cancel frees the hour");
    // Then the visitor's cancel: answered, and nothing written: one cancel.
    let before = own_rows(&mut vault);
    let _: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: event, token: first.cancel_token.clone() }, home());
    assert_eq!(own_rows(&mut vault), before, "the visitor's cancel after the host's writes nothing");

    // The other order: the visitor cancels, and what the pack then hears of its own cancel changes nothing.
    let _: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: other, token: second.cancel_token.clone() }, home());
    let before = own_rows(&mut vault);
    vault.ticks(3);
    assert_eq!(own_rows(&mut vault), before, "the hearing of the pack's own cancel writes nothing");
    // Then the host's own cancel of the same event, said in calendar with calendar's verb (whatever calendar answers
    // for an event that is cancelled already), and heard: still the visitor's one cancel, and nothing written.
    let _ = vault.owner_answer(pack_calendar::verbs::EVENT_CANCEL, &EventRef { event: other }, home());
    vault.ticks(3);
    assert_eq!(own_rows(&mut vault), before, "the host's cancel after the visitor's writes nothing");
    assert_eq!(read(&mut vault, other).state, BookingState::CancelledByVisitor);
    assert_eq!(status_in_force(&mut vault, other), vec!["cancelled;visitor".to_owned()]);
}

/// A new time said in `calendar` moves the booking's row: the old hour is offered again and the new one is not.
#[test]
fn a_new_time_heard_from_calendar_moves_the_bookings_row() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, two) = (day + 9 * HOUR, day + 14 * HOUR);
    let event = booked(&mut vault, &page, "ada", nine).booking.expect("booked");
    vault.ticks(2);
    let seen: EventSeen = vault.owner(pack_calendar::verbs::READ, &EventRef { event }, home());
    let real = |w: WallClock| pack_calendar::forms::WallClock { y: w.y, mo: w.mo, d: w.d, h: w.h, mi: w.mi, s: w.s };
    let moved = EventPut { uid: Some(seen.uid.clone()), origin: Some(seen.origin), summary: seen.summary.clone(), description: seen.description.clone(), time_kind: seen.time_kind, free: seen.free, start: real(wall(two)), end: Some(real(wall(two + HOUR))), zone: None, rrule: None, exception_of: None, attendees: seen.attendees.clone(), meeting_link: None, evidence: Vec::new() };
    let put: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &moved, home());
    assert_eq!(put.event, event, "the same event, put again");
    vault.ticks(3);
    let row = read(&mut vault, event);
    assert_eq!((row.start_utc, row.end_utc, row.state), (two, two + HOUR, BookingState::Confirmed));
    let free = offered(&mut vault, &page, day);
    assert!(free.contains(&nine) && !free.contains(&two), "the old hour is free and the new one is not: {free:?}");
}

/// A cancel said in `calendar` and NOT HEARD YET is the first cancel: a visitor's press on his cancel token before
/// the hearing records the host's cancel, cancels nothing a second time in calendar, and the hearing after it
/// writes nothing.
#[test]
fn a_visitors_cancel_pressed_after_the_hosts_cancel_in_calendar_and_before_its_hearing_records_the_hosts_one_cancel() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let first = booked(&mut vault, &page, "ada", nine);
    vault.ticks(2);
    let event = first.booking.expect("booked");
    let host: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_CANCEL, &EventRef { event }, home());
    assert_eq!(read(&mut vault, event).state, BookingState::Confirmed, "not heard yet");
    let pressed: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking: event, token: first.cancel_token.clone() }, home());
    assert_eq!(pressed.revision, host.revision, "calendar's event was not cancelled a second time");
    assert_eq!(read(&mut vault, event).state, BookingState::CancelledByHost, "the first cancel is the host's");
    let seen: EventSeen = vault.owner(pack_calendar::verbs::READ, &EventRef { event }, home());
    assert_eq!(seen.revision, host.revision);
    let before = own_rows(&mut vault);
    vault.ticks(3);
    assert_eq!(own_rows(&mut vault), before, "the hearing after it writes nothing");
    assert_eq!(status_in_force(&mut vault, event), vec!["cancelled;host".to_owned()]);
}
