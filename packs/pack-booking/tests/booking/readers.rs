//! Who reads, and what an erase takes (the brief's sentence 8, and two of the four every pack owes).

use super::*;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::memory::{ApprovalState, ClaimBody, TABLE_ENTITY};
use pack_booking::forms::BookingRef;
use proofs_host::done;

const NO_POWER_WORD: &str = "grant.missing_power";

/// Sentence 8, but its deposit row and its refusal while a refund is owed (the deposit's moves are not built).
#[test]
fn a_member_with_no_power_at_the_pages_place_reads_no_hold_token_or_booking_and_the_erase_of_the_event_takes_its_claims_its_booking_row_and_its_tokens() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let nine = day + 9 * HOUR;
    let first = booked(&mut vault, &page, "ada", nine);
    vault.ticks(2);
    let event = first.booking.expect("booked");

    // A member of the place whose role gives no power of this pack: the page's token, which she holds, gives none.
    let mia = vault.let_in("Mia", Some(home()));
    assert_eq!(refusal_word(vault.call_as(&mia.key, verbs::BOOKING_READ, &BookingRef { booking: event }, home())), NO_POWER_WORD);
    let query = SlotsQuery { page: page.page, page_token: page.token.clone(), event_type: page.event_type, from_utc: day, to_utc: day + DAY - 1, visitor_zone: "UTC".to_owned(), duration_min: None, cursor: None };
    assert_eq!(refusal_word(vault.call_as(&mia.key, verbs::SLOTS, &query, home())), NO_POWER_WORD);
    assert_eq!(refusal_word(vault.call_as(&mia.key, verbs::HOLD, &hold_ask(&page, "mia", day + 10 * HOUR), home())), NO_POWER_WORD);
    let cancel = pack_booking::forms::CancelAsk { booking: event, token: first.cancel_token.clone() };
    assert_eq!(refusal_word(vault.call_as(&mia.key, verbs::CANCEL, &cancel, home())), NO_POWER_WORD, "a token is data: it gives no power");

    // In another place WITH the powers: the pack's own tables carry no reader rule, so the body itself cuts them to
    // the call's place. The right tokens open nothing there, and each case is the word of a row that is not there.
    let elsewhere = Place::whole_world(Id::of(Purpose::new("booking.real_vault_test"), &[b"elsewhere"]));
    let dan = vault.let_in("Dan", None);
    let powers = [verbs::BOOKING_READ, verbs::SLOTS, verbs::CANCEL, pack_calendar::verbs::BUSY, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_CANCEL];
    vault.give(Holder::person(dan.person), None, &powers, Reach::At(elsewhere));
    vault.never_ask_for_reversible_work();
    assert_eq!(refusal_word(vault.call_as(&dan.key, verbs::BOOKING_READ, &BookingRef { booking: event }, home())), NO_POWER_WORD, "his powers do not reach the page's place");
    assert_eq!(refusal_word(vault.call_as(&dan.key, verbs::BOOKING_READ, &BookingRef { booking: event }, elsewhere)), pack_booking::words::NO_SUCH_BOOKING.as_str());
    assert_eq!(refusal_word(vault.call_as(&dan.key, verbs::SLOTS, &query, elsewhere)), pack_booking::words::PAGE_GONE.as_str());
    assert_eq!(refusal_word(vault.call_as(&dan.key, verbs::CANCEL, &cancel, elsewhere)), pack_booking::words::NO_SUCH_BOOKING.as_str(), "the right cancel token, at another place");
    let still: pack_booking::forms::BookingSeen = vault.owner(verbs::BOOKING_READ, &BookingRef { booking: event }, home());
    assert_eq!(still.state, pack_booking::forms::BookingState::Confirmed, "nothing was cancelled from another place");

    // What stands before the erase: the booking's row, three token rows and four claims name the event; the
    // booker's address is in the pack's claim and in calendar's attendee claim.
    let ours = |vault: &mut Vault| -> usize {
        own_rows(vault).into_iter().filter(|(key, row)| key.key.starts_with(&event.to_stored()) || row.read::<ClaimBody>().is_some_and(|claim| claim.subject.0 == event)).count()
    };
    assert_eq!(ours(&mut vault), 8, "one booking row, three token rows, four claims");
    let naming: Vec<String> = tables_holding(&mut vault, &event.to_stored()).into_iter().filter(|table| table.contains("(booking.")).collect();
    assert!(naming.len() >= 8, "the scan finds the pack's rows before the erase: {naming:?}");
    let words = tables_holding(&mut vault, BOOKER.as_bytes());
    assert!(words.iter().any(|table| table.contains("(booking.booker)")), "the booker's address is in the pack's claim before the erase: {words:?}");

    // The erase reaches everything with the pack's body switched off.
    let switch = |vault: &mut Vault, verb: core_pack_api::base::register::Name| done(vault.owner_answer(verb.clone(), &pack_booking::PACK, core_vault::log::log_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&RowKey::by_id(TABLE_ENTITY, event), home());
    vault.ticks_and_refusals(8);
    assert_eq!(ours(&mut vault), 0, "the erase took the booking's row, its tokens and its claims");
    let left: Vec<String> = tables_holding(&mut vault, &event.to_stored()).into_iter().filter(|table| table.contains("(booking.")).collect();
    assert!(left.is_empty(), "no row of this pack names the erased event in a key or a body: {left:?}");
    let words = tables_holding(&mut vault, BOOKER.as_bytes());
    assert!(words.is_empty(), "no row of ANY table keeps the booker's address after the erase: {words:?}");
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    // Switched on again: the hour is offered again (the event is gone from calendar and from the pack's rows), and
    // a press again of the erased booking's confirm finds nothing.
    assert!(starts(&slots(&mut vault, &page, day, day + DAY - 1).slots).contains(&nine));
}

/// What the pack's own work states is a machine's writing: its claims wait for a person's approval (they are
/// stated in the confirm's own act, by the caller's hand, once the need BOOK-N2 is answered). The cancel an Owner
/// makes in person states an approved claim.
#[test]
fn the_facts_the_packs_own_work_states_wait_for_approval_and_an_owners_cancel_is_approved() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let first = booked(&mut vault, &page, "ada", nine);
    vault.ticks(2);
    let event = first.booking.expect("booked");
    let approvals = |vault: &mut Vault| -> Vec<(String, ApprovalState)> {
        let mut seen: Vec<_> = own_rows(vault).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|claim| claim.subject.0 == event).map(|claim| (claim.value, claim.approval)).collect();
        seen.sort_by(|a, b| a.0.cmp(&b.0));
        seen
    };
    let stated = approvals(&mut vault);
    assert_eq!(stated.len(), 4);
    assert!(stated.iter().all(|(_, approval)| *approval == ApprovalState::Proposed), "the work's claims are proposed: {stated:?}");
    let _: pack_booking::forms::Cancelled = vault.owner(verbs::CANCEL, &pack_booking::forms::CancelAsk { booking: event, token: first.cancel_token.clone() }, home());
    let after = approvals(&mut vault);
    assert!(after.contains(&("cancelled;visitor".to_owned(), ApprovalState::Approved)), "the Owner's own cancel is approved: {after:?}");
    assert!(after.iter().any(|(value, _)| value == "confirmed"), "the withdrawn status is kept as history: {after:?}");
}
