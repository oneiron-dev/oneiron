//! The rules of the old moves (`booking/lifecycle/transition.rs`), each through the base host, and the close and
//! reopen every pack owes.

use super::*;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, TABLE_ENTITY};
use pack_booking::forms::{BookingRef, BookingShown, BookingState, CancelAsk, Cancelled, MoveAsk, Moved, PressOutcome};
use pack_booking::{kinds, words};
use pack_calendar::forms::{EventRef, EventSeen, StatusSaid};
use proofs_host::done;

fn events(vault: &mut Vault) -> Vec<Id> {
    scan(vault).into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).filter_map(|(key, _)| Id::from_stored(&key.key)).collect()
}

fn event_seen(vault: &mut Vault, event: Id) -> EventSeen {
    vault.owner(pack_calendar::verbs::READ, &EventRef { event }, home())
}

fn read(vault: &mut Vault, booking: Id) -> BookingShown {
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

/// The wall times a press says are checked against the slot BEFORE anything is written: a confirm whose wall says
/// another time than the held slot is refused and NO event is written (none is put and then taken back); a move
/// whose wall says another time than its target is refused and the event keeps its revision.
#[test]
fn a_confirm_or_a_move_whose_wall_time_is_not_its_slot_is_refused_before_any_event_is_written() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    let wrong = ConfirmAsk { start_wall: wall(nine + 2 * HOUR), end_wall: wall(nine + 3 * HOUR), ..confirm_ask(&page, "ada", &held, nine) };
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &wrong, home())), words::INVALID_REQUEST.as_str());
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.kind == kinds::BOOKING || row.kind == kinds::TOKEN).count(), 0, "no booking and no token");
    assert_eq!(events(&mut vault), Vec::<Id>::new(), "no event was written for the refused confirm");
    // A date that does not exist is no slot either.
    let never = ConfirmAsk { start_wall: WallClock { mo: 2, d: 30, ..wall(nine) }, ..confirm_ask(&page, "ada", &held, nine) };
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &never, home())), words::INVALID_REQUEST.as_str());
    assert_eq!(events(&mut vault), Vec::<Id>::new());
    // The hold still stands: the right wall confirms it.
    let right = confirm(&mut vault, &page, "ada", &held, nine);
    assert_eq!(right.outcome, PressOutcome::Done);
    let event = right.booking.expect("booked");
    assert_eq!(event_seen(&mut vault, event).span_utc, Some((nine, nine + HOUR - 1)));
    // A move whose wall is not its target: refused, and the event was not put again.
    let before = event_seen(&mut vault, event);
    let one = nine + 4 * HOUR;
    let wrong = MoveAsk { start_wall: wall(one + HOUR), end_wall: wall(one + 2 * HOUR), ..move_ask(event, right.move_token.as_deref(), one) };
    assert_eq!(refusal_word(vault.owner_answer(verbs::RESCHEDULE, &wrong, home())), words::INVALID_REQUEST.as_str());
    let after = event_seen(&mut vault, event);
    assert_eq!((after.revision, after.span_utc, after.status), (before.revision, before.span_utc, StatusSaid::Confirmed), "the event was not written by the refused move");
    assert_eq!(events(&mut vault), vec![event]);
}

/// A press again of a confirmed hold is answered what the confirm RECORDED, found by the hold token's digest: the
/// first revision although a move raised the event's since, also after the session's next hold replaced the hold's
/// row, and after the sweep deleted it.
#[test]
fn a_press_again_is_answered_the_revision_the_confirm_recorded_after_a_move_after_the_sessions_next_hold_replaced_its_hold_and_after_the_sweep() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let nine = day + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    let first = confirm(&mut vault, &page, "ada", &held, nine);
    let event = first.booking.expect("booked");
    let moved: Moved = vault.owner(verbs::RESCHEDULE, &move_ask(event, first.move_token.as_deref(), day + 13 * HOUR), home());
    assert!(moved.revision > first.revision, "the move raised the revision");
    assert_eq!(confirm(&mut vault, &page, "ada", &held, nine), first, "the recorded first answer, not today's revision");
    // The session takes its next hold: the hold's row now keeps another token's digest. The first token still
    // answers the first booking.
    hold(&mut vault, &page, "ada", day + 15 * HOUR);
    assert_eq!(confirm(&mut vault, &page, "ada", &held, nine), first, "answered after the session's next hold replaced the row");
    // The sweep (once an hour) deletes the hold's row; the press again is still answered.
    vault.tick_after(3_600_000);
    vault.ticks(3);
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.kind == kinds::HOLD).count(), 0, "the hold's row is swept");
    assert_eq!(confirm(&mut vault, &page, "ada", &held, nine), first, "answered after its hold is swept");
    assert_eq!(events(&mut vault), vec![event], "and no second event");
}

/// The published cards are pinned: an edit of an offered event type, or of the page, opens nothing until the page
/// is published again, and a hold of a type that left the page is not confirmed.
#[test]
fn an_edit_of_an_offered_event_type_or_of_a_published_page_opens_nothing_until_a_new_publish_and_a_hold_of_a_type_taken_off_the_page_is_not_confirmed() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let nine = day + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    // The type's terms change after the publish: the hold taken under the old terms is not confirmed, and nothing new is held.
    let mut longer = terms("intro");
    longer.min_notice_secs = 60;
    assert_eq!(event_type(&mut vault, &longer), page.event_type, "the same event type, edited");
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&page, "ada", &held, nine), home())), words::INVALID_EVENT_TYPE.as_str(), "a confirm rechecks the type's version");
    assert_eq!(refusal_word(vault.owner_answer(verbs::HOLD, &hold_ask(&page, "bob", nine + HOUR), home())), words::INVALID_EVENT_TYPE.as_str());
    assert!(events(&mut vault).is_empty(), "no event was written");
    // Published again (a new token): the type is offered as it stands now.
    let again: Published = vault.owner(verbs::PAGE_PUBLISH, &PageRef { page: page.page }, home());
    let fresh = Page { page: page.page, token: again.page_token, event_type: page.event_type };
    let held = hold(&mut vault, &fresh, "bob", nine + HOUR);
    // The page is edited: another type takes the place of the first. The page opens nothing until its new publish.
    let other = event_type(&mut vault, &terms("other-hour"));
    let edited: PageStored = vault.owner(verbs::PAGE_PUT, &PagePut { terms: PageTerms { key: "office-hours".to_owned(), display_name: "Office hours".to_owned(), event_types: vec![other], invite_from: None } }, home());
    assert!(!edited.published, "the put of a published page takes it back, and its answer says so");
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&fresh, "bob", &held, nine + HOUR), home())), words::PAGE_GONE.as_str(), "an edited page needs a new publish");
    let last: Published = vault.owner(verbs::PAGE_PUBLISH, &PageRef { page: page.page }, home());
    let last = Page { page: page.page, token: last.page_token, event_type: page.event_type };
    assert_eq!(refusal_word(vault.owner_answer(verbs::CONFIRM, &confirm_ask(&last, "bob", &held, nine + HOUR), home())), words::INVALID_EVENT_TYPE.as_str(), "the held type is no longer on the page");
    assert!(events(&mut vault).is_empty(), "no event was written");
}

/// A move solves the hosts the booking was CONFIRMED with, all of them: once one of them left the event type, the
/// booking is not moved onto the hosts that remain.
#[test]
fn a_booking_bound_to_two_hosts_is_not_moved_once_one_of_them_left_its_event_type() {
    let mut vault = vault();
    let mut both = terms("pair-hour");
    both.routing = RoutingMode::Both;
    let second = HostHours { host_ref: "host-b".to_owned(), ..both.hosts[0].clone() };
    both.hosts.push(second);
    let pair_type = event_type(&mut vault, &both);
    let page = publish(&mut vault, "pair-door", pair_type);
    let day = tomorrow(&vault);
    let first = booked(&mut vault, &page, "ada", day + 9 * HOUR);
    let event = first.booking.expect("booked");
    assert_eq!(read(&mut vault, event).hosts.len(), 2, "bound to both hosts");
    let mut one = both.clone();
    one.hosts.truncate(1);
    one.routing = RoutingMode::Either;
    assert_eq!(event_type(&mut vault, &one), pair_type);
    let before = event_seen(&mut vault, event).revision;
    assert_eq!(refusal_word(vault.owner_answer(verbs::RESCHEDULE, &move_ask(event, first.move_token.as_deref(), day + 13 * HOUR), home())), words::NOT_MOVABLE.as_str());
    assert_eq!((event_seen(&mut vault, event).revision, read(&mut vault, event).start_utc), (before, day + 9 * HOUR), "nothing moved");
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

/// The move puts the event AT THE INSTANTS IT CHECKED. The host edits a booked event in calendar into a wall time
/// in a zone one hour east of UTC, at the same instants (the booking stays as it is); a second booking stands in the
/// next hour. The booking is then moved two hours on: the event lands at the target's instants, as a UTC instant
/// and not as the target's wall time read in the event's zone (which would be the second booking's hour); the
/// booking's row and the event agree, before and after the hearing; calendar's busy spans of the day are the two
/// bookings' hours, with no second inside both.
#[test]
fn a_booking_whose_event_the_host_edited_into_a_wall_time_in_a_zone_is_moved_to_the_instants_the_move_checked_and_overlaps_no_other_booking() {
    use pack_calendar::forms::{Busy, BusyQuery, EventPut, EventPutOutput, TimeKindSaid};
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, ten, eleven) = (day + 9 * HOUR, day + 10 * HOUR, day + 11 * HOUR);
    let first = booked(&mut vault, &page, "ada", nine).booking.expect("booked");
    let other = booked(&mut vault, &page, "bob", ten).booking.expect("booked");
    vault.ticks(3);
    let seen = event_seen(&mut vault, first);
    let real = |w: WallClock| pack_calendar::forms::WallClock { y: w.y, mo: w.mo, d: w.d, h: w.h, mi: w.mi, s: w.s };
    // 10:00 to 11:00 on the wall of a zone at UTC+1 with no summer time: 09:00 to 10:00 UTC, the booked instants.
    let zoned = EventPut { uid: Some(seen.uid.clone()), origin: Some(seen.origin), summary: seen.summary.clone(), description: seen.description.clone(), time_kind: TimeKindSaid::Zoned, free: seen.free, start: real(wall(ten)), end: Some(real(wall(eleven))), zone: Some("Africa/Lagos".to_owned()), rrule: None, exception_of: None, attendees: seen.attendees.clone(), meeting_link: None, evidence: Vec::new() };
    let _: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &zoned, home());
    vault.ticks(3);
    let edited = event_seen(&mut vault, first);
    assert_eq!((edited.time_kind, edited.span_utc), (TimeKindSaid::Zoned, Some((nine, ten - 1))), "the host's edit: a wall time in a zone, at the booked instants");
    let before = read(&mut vault, first);
    assert_eq!((before.state, before.start_utc, before.end_utc), (BookingState::Confirmed, nine, ten), "the booking stands as it was");

    let moved: Moved = vault.owner(verbs::RESCHEDULE, &move_ask(first, None, eleven), home());
    assert_eq!(moved.outcome, PressOutcome::Done);
    let agree = |vault: &mut Vault| {
        let event = event_seen(vault, first);
        let row = read(vault, first);
        assert_eq!(event.span_utc, Some((eleven, eleven + HOUR - 1)), "the event stands at the instants the move checked");
        assert_eq!((row.state, row.start_utc, row.end_utc, row.revision), (BookingState::Confirmed, eleven, eleven + HOUR, event.revision), "the booking's row says what the event says");
    };
    agree(&mut vault);
    vault.ticks(3);
    agree(&mut vault);
    assert_eq!(event_seen(&mut vault, other).span_utc, Some((ten, eleven - 1)), "the other booking's event is where it was");
    let busy: Busy = vault.owner(pack_calendar::verbs::BUSY, &BusyQuery { from_utc: day, to_utc: day + DAY - 1, zone: "UTC".to_owned(), accounts: Vec::new(), cursor: None }, home());
    let mut spans: Vec<(u64, u64)> = busy.spans.iter().map(|span| (span.start.utc, span.end.utc)).collect();
    spans.sort_unstable();
    assert!(busy.next.is_none() && spans.windows(2).all(|pair| pair[0].1 < pair[1].0), "no second is busy twice: {spans:?}");
    assert_eq!((spans.first().map(|span| span.0), spans.last().map(|span| span.1), spans.iter().map(|span| span.1 + 1 - span.0).sum::<u64>()), (Some(ten), Some(eleven + HOUR - 1), 2 * HOUR), "the two bookings' hours, side by side: {spans:?}");
}

/// A booked event the host made a SERIES in calendar is not moved by a press: the move would carry every later
/// occurrence to an hour no solve cleared (here the next day's, where a second booking stands). The press is
/// refused with `booking.not_movable` and nothing is written: the event keeps its rule and its time, the booking's
/// row its slot, and the second booking's event stands alone in its hour.
#[test]
fn a_booked_event_the_host_made_a_series_in_calendar_is_not_moved_by_a_press_and_nothing_is_written() {
    use pack_calendar::forms::{EventPut, EventPutOutput, TimeKindSaid};
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, ten) = (day + 9 * HOUR, day + 10 * HOUR);
    let first = booked(&mut vault, &page, "ada", nine).booking.expect("booked");
    vault.ticks(3);
    let seen = event_seen(&mut vault, first);
    let real = |w: WallClock| pack_calendar::forms::WallClock { y: w.y, mo: w.mo, d: w.d, h: w.h, mi: w.mi, s: w.s };
    // Every day at the booked hour, on the wall of the zone UTC.
    let series = EventPut { uid: Some(seen.uid.clone()), origin: Some(seen.origin), summary: seen.summary.clone(), description: seen.description.clone(), time_kind: TimeKindSaid::Zoned, free: seen.free, start: real(wall(nine)), end: Some(real(wall(ten))), zone: Some("UTC".to_owned()), rrule: Some("FREQ=DAILY".to_owned()), exception_of: None, attendees: seen.attendees.clone(), meeting_link: None, evidence: Vec::new() };
    let _: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &series, home());
    vault.ticks(3);
    let made = event_seen(&mut vault, first);
    assert_eq!(made.rrule.as_deref(), Some("FREQ=DAILY"), "the host's series");
    // A second booking, the next day at ten: the hour the series would reach if the first were moved to ten.
    let other = booked(&mut vault, &page, "bob", ten + DAY).booking.expect("booked");
    vault.ticks(3);
    let before = (event_seen(&mut vault, first), read(&mut vault, first), event_seen(&mut vault, other));

    let answer = vault.owner_answer(verbs::RESCHEDULE, &move_ask(first, None, ten), home());
    assert_eq!(refusal_word(answer), words::NOT_MOVABLE.as_str(), "the press is refused by the pack's own word");
    vault.ticks(3);
    let after = (event_seen(&mut vault, first), read(&mut vault, first), event_seen(&mut vault, other));
    assert_eq!(after, before, "nothing is written: the series, the booking's row and the other booking's event stand as they were");
}

/// A booked event the host made a SERIES in calendar is not cancelled by a press either: `calendar.event.cancel`
/// sets the status of the whole event, rule and all, and calendar names no cancel of one occurrence, so a
/// visitor's cancel token would end every later occurrence of the host's series. The visitor's press and the
/// host's are refused with `booking.not_movable` and nothing is written: the event keeps its rule and its status,
/// the booking's row stays confirmed.
#[test]
fn a_booked_event_the_host_made_a_series_in_calendar_is_not_cancelled_by_a_press_and_nothing_is_written() {
    use pack_calendar::forms::{EventPut, EventPutOutput, TimeKindSaid};
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, ten) = (day + 9 * HOUR, day + 10 * HOUR);
    let first = booked(&mut vault, &page, "ada", nine);
    let event = first.booking.expect("booked");
    vault.ticks(3);
    let seen = event_seen(&mut vault, event);
    let real = |w: WallClock| pack_calendar::forms::WallClock { y: w.y, mo: w.mo, d: w.d, h: w.h, mi: w.mi, s: w.s };
    let series = EventPut { uid: Some(seen.uid.clone()), origin: Some(seen.origin), summary: seen.summary.clone(), description: seen.description.clone(), time_kind: TimeKindSaid::Zoned, free: seen.free, start: real(wall(nine)), end: Some(real(wall(ten))), zone: Some("UTC".to_owned()), rrule: Some("FREQ=DAILY".to_owned()), exception_of: None, attendees: seen.attendees.clone(), meeting_link: None, evidence: Vec::new() };
    let _: EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &series, home());
    vault.ticks(3);
    let before = (event_seen(&mut vault, event), read(&mut vault, event));
    assert_eq!(before.0.rrule.as_deref(), Some("FREQ=DAILY"), "the host's series");

    let visitor = vault.owner_answer(verbs::CANCEL, &CancelAsk { booking: event, token: first.cancel_token.clone() }, home());
    assert_eq!(refusal_word(visitor), words::NOT_MOVABLE.as_str(), "the visitor's press is refused by the pack's own word");
    let host = vault.owner_answer(verbs::CANCEL, &CancelAsk { booking: event, token: None }, home());
    assert_eq!(refusal_word(host), words::NOT_MOVABLE.as_str(), "the host's press too: he ends his series in calendar");
    vault.ticks(3);
    let after = (event_seen(&mut vault, event), read(&mut vault, event));
    assert_eq!(after, before, "nothing is written: every occurrence of the series stands, the booking's row is confirmed");
    assert_eq!(after.1.state, BookingState::Confirmed);
}
