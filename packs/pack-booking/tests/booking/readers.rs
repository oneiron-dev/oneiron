//! Who reads, and what an erase takes (the brief's sentence 8, and two of the four every pack owes).

use super::*;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::memory::{ApprovalState, ClaimBody, TABLE_ENTITY};
use pack_booking::forms::BookingRef;
use proofs_host::done;

const NO_POWER_WORD: &str = "grant.missing_power";

/// Sentence 8, but its deposit row and its refusal while a refund is owed (THE MONEY PATH IS CLOSED UNTIL G58). The
/// booking's row pins the invitation's recipient: the scan of EVERY table after the erase finds the address nowhere.
#[test]
fn a_member_with_no_power_at_the_pages_place_reads_no_hold_token_or_booking_and_the_erase_of_the_event_takes_its_claims_its_booking_row_with_the_pinned_recipient_and_its_tokens() {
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
    let still: pack_booking::forms::BookingShown = vault.owner(verbs::BOOKING_READ, &BookingRef { booking: event }, home());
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
    assert!(words.iter().any(|table| table.contains("booking.booking")), "and in the booking's row, which pins the invitation's recipient: {words:?}");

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

/// A caller with the powers and no role is asked: the confirm is held, and under its yes the nested
/// `calendar.event.put` (another pack's verb) asks again. The confirm does not wait on it: it ends refused, the
/// held put ends with it, no event and no booking is left, and the hold still stands for a caller who is not asked.
/// This proves the CLEAN REFUSAL only. NOT PASSED: a press of such a caller that is approved and BOOKS (the need
/// BOOK-N3: a body that waited would solve again after the yes and find the slot busy by its own event).
#[test]
fn a_confirm_by_a_caller_for_whom_calendars_put_asks_is_not_waited_on_it_ends_refused_and_leaves_no_event_and_no_booking() {
    use core_gate::types::CallAnswer;
    use pack_booking::forms::PressOutcome;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    let front = vault.let_in("Front desk", None);
    // The powers of the verb and of every verb below it, and Memory's read: the page and its event type are rows
    // of Memory's, shown only to a reader of the place (no Grant of a page stands for a press yet: G39).
    let powers = [verbs::CONFIRM, core_pack_api::decls::grant::powers::READ, pack_calendar::verbs::BUSY, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_PUT, pack_calendar::verbs::EVENT_CANCEL];
    vault.give(Holder::person(front.person), None, &powers, Reach::At(home()));
    let answer = vault.call_as(&front.key, verbs::CONFIRM, &confirm_ask(&page, "ada", &held, nine), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "a caller with no role is asked: {answer:?}");
    assert_eq!(vault.open_asks().len(), 1, "one ask is open: the confirm's");
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert_eq!(refusals.iter().map(|refusal| refusal.word.as_str()).collect::<Vec<_>>(), vec![pack_booking::words::CALENDAR_NO_ANSWER.as_str()], "the confirm ends refused by its own word: {receipts:?}");
    vault.ticks(3);
    assert!(vault.open_asks().is_empty(), "the held put ended with the confirm: no ask is left for an act nobody waits for");
    let rows = scan(&mut vault);
    assert_eq!(rows.iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).count(), 0, "no event");
    assert_eq!(rows.iter().filter(|(_, row)| row.kind == pack_booking::kinds::BOOKING || row.kind == pack_booking::kinds::TOKEN).count(), 0, "no booking, no token");
    // The hold still stands: the Owner, who is not asked, confirms it.
    assert_eq!(confirm(&mut vault, &page, "ada", &held, nine).outcome, PressOutcome::Done);
}

/// The erase of a page takes its published state (the token's digest and what the publish pinned) and its holds,
/// and the page's token then opens nothing.
#[test]
fn the_erase_of_a_page_takes_its_published_state_and_its_holds_and_its_token_opens_nothing() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    hold(&mut vault, &page, "ada", day + 9 * HOUR);
    let under = |vault: &mut Vault| -> Vec<String> { own_rows(vault).into_iter().filter(|(key, _)| key.key.starts_with(&page.page.to_stored())).map(|(_, row)| row.kind.as_str().to_owned()).collect() };
    let before = under(&mut vault);
    for kind in [pack_booking::kinds::PAGE_STATE, pack_booking::kinds::HOLD] {
        assert!(before.contains(&kind.as_str().to_owned()), "a row of {kind} stands under the page: {before:?}");
    }
    vault.erase(&RowKey::by_id(TABLE_ENTITY, page.page), home());
    assert_eq!(under(&mut vault), Vec::<String>::new(), "the erase of the page took its state and its holds");
    let query = SlotsQuery { page: page.page, page_token: page.token.clone(), event_type: page.event_type, from_utc: day, to_utc: day + DAY - 1, visitor_zone: "UTC".to_owned(), duration_min: None, cursor: None };
    assert_eq!(refusal_word(vault.owner_answer(verbs::SLOTS, &query, home())), pack_booking::words::PAGE_GONE.as_str());
}
