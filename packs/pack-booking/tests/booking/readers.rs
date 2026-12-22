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

/// The confirm states the booking's facts IN ITS OWN ACT, by the caller's hand, written from the event its put just
/// wrote: a press of the Owner's lands them approved, and a reader of believed claims counts all four at once, with
/// no tick between. The cancel the Owner makes in person states an approved claim, and the withdrawn status stays as
/// history.
#[test]
fn the_confirm_states_the_bookings_facts_in_its_own_act_and_an_owners_press_lands_them_believed_at_once() {
    use core_pack_api::rows::memory::BeliefState;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let first = booked(&mut vault, &page, "ada", nine);
    let event = first.booking.expect("booked");
    let claims = |vault: &mut Vault| -> Vec<ClaimBody> { own_rows(vault).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|claim| claim.subject.0 == event).collect() };
    let stated = claims(&mut vault);
    let believed: Vec<&str> = stated.iter().filter(|claim| claim.approval == ApprovalState::Approved && claim.belief == BeliefState::Believed).map(|claim| claim.predicate.as_str()).collect();
    assert_eq!(believed.len(), 4, "the four facts are believed in the confirm's own commit, before any tick: {stated:?}");
    for kind in [pack_booking::kinds::EVENT_TYPE_REF, pack_booking::kinds::SOURCE_PAGE, pack_booking::kinds::STATUS, pack_booking::kinds::BOOKER] {
        assert!(believed.contains(&kind.as_str()), "{kind} is believed: {believed:?}");
    }
    let approvals = |vault: &mut Vault| -> Vec<(String, ApprovalState)> {
        let mut seen: Vec<_> = claims(vault).into_iter().map(|claim| (claim.value, claim.approval)).collect();
        seen.sort_by(|a, b| a.0.cmp(&b.0));
        seen
    };
    let _: pack_booking::forms::Cancelled = vault.owner(verbs::CANCEL, &pack_booking::forms::CancelAsk { booking: event, token: first.cancel_token.clone() }, home());
    let after = approvals(&mut vault);
    assert!(after.contains(&("cancelled;visitor".to_owned(), ApprovalState::Approved)), "the Owner's own cancel is approved: {after:?}");
    assert!(after.iter().any(|(value, _)| value == "confirmed"), "the withdrawn status is kept as history: {after:?}");
}

/// A caller with the powers whom the Owner's row asks about is held: the confirm waits, and under its yes the nested
/// `calendar.event.put` (another pack's verb) asks again. The confirm WAITS on the held put; after the Owner's yes it
/// is handed the put's outcome and does not solve the slot busy by its own event: the booking stands ONCE, on the
/// event the put wrote, and its hold is taken. A no to the put of another such press leaves no event and no booking.
#[test]
fn a_confirm_by_a_caller_for_whom_calendars_put_asks_waits_on_it_and_after_the_yes_books_once_on_its_event_and_after_a_no_leaves_none() {
    use core_checkin::{ProofKind, Reply};
    use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs};
    use core_gate::types::CallAnswer;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let ten = nine + HOUR;
    let at_nine = hold(&mut vault, &page, "ada", nine);
    let at_ten = hold(&mut vault, &page, "bea", ten);
    let front = vault.let_in("Front desk", None);
    // The powers of the verb and of every verb below it, and Memory's read: the page and its event type are rows
    // of Memory's, shown only to a reader of the place (no Grant of a page stands for a press yet: G39).
    let powers = [verbs::CONFIRM, core_pack_api::decls::grant::powers::READ, pack_calendar::verbs::BUSY, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_PUT, pack_calendar::verbs::EVENT_CANCEL];
    vault.give(Holder::person(front.person), None, &powers, Reach::At(home()));
    vault.always_ask_for_reversible_work_of(front.person);
    let events = |vault: &mut Vault| scan(vault).iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).count();
    let bookings = |vault: &mut Vault| scan(vault).iter().filter(|(_, row)| row.kind == pack_booking::kinds::BOOKING).count();

    // The yes: the confirm's ask, then the ask of the put it waits on.
    let answer = vault.call_as(&front.key, verbs::CONFIRM, &confirm_ask(&page, "ada", &at_nine, nine), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "this caller's work asks: {answer:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the confirm does not end refused: it waits on the held put: {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "the put's own ask is open, and the confirm waits on it");
    assert_eq!(events(&mut vault), 0, "nothing is put before the yes");
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the resumed confirm books: {refusals:?}");
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::CONFIRM && receipt.end == core_gate::types::ReceiptEnd::Applied).count(), 1, "the confirm is applied once: {receipts:?}");
    assert_eq!(events(&mut vault), 1, "one event: the put ran once");
    assert_eq!(bookings(&mut vault), 1, "one booking");
    let event = scan(&mut vault).into_iter().find(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).and_then(|(key, _)| Id::from_stored(&key.key)).expect("the event");
    let shown: pack_booking::forms::BookingShown = vault.owner(verbs::BOOKING_READ, &pack_booking::forms::BookingRef { booking: event }, home());
    assert_eq!((shown.start_utc, shown.state), (nine, pack_booking::forms::BookingState::Confirmed), "the booking stands on the event the put wrote");
    assert!(!starts(&slots(&mut vault, &page, nine - 9 * HOUR, nine + 15 * HOUR - 1).slots).contains(&nine), "the hour is booked");

    // The no: another such press, its confirm let through and its put refused by the Owner.
    let answer = vault.call_as(&front.key, verbs::CONFIRM, &confirm_ask(&page, "bea", &at_ten, ten), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    vault.confirm_every_open_ask();
    let asks = vault.open_asks();
    let [put] = asks.as_slice() else { panic!("the put's one ask: {asks:?}") };
    let no = AnswerArgs { ask: put.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: put.effect };
    proofs_host::done(vault.owner_answer(checkin_verbs::ANSWER, &no, core_vault::log::log_place()), &checkin_verbs::ANSWER);
    vault.ticks_and_refusals(8);
    assert!(vault.open_asks().is_empty(), "no ask is left");
    assert_eq!(events(&mut vault), 1, "no event for the press the Owner said no to");
    assert_eq!(bookings(&mut vault), 1, "no booking for it");
}

/// A move by a caller for whom `calendar.event.put` asks waits on the held put the same way: after the yes to the move
/// and the yes to its put, the booking stands once at the new hour on the same event, and the hour it left is offered
/// again.
#[test]
fn a_move_by_a_caller_for_whom_calendars_put_asks_waits_on_it_and_after_the_yes_moves_the_same_event_once() {
    use core_gate::types::CallAnswer;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, ten) = (day + 9 * HOUR, day + 10 * HOUR);
    let first = booked(&mut vault, &page, "ada", nine);
    let event = first.booking.expect("booked");
    let front = vault.let_in("Front desk", None);
    let powers = [verbs::RESCHEDULE, core_pack_api::decls::grant::powers::READ, pack_calendar::verbs::BUSY, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_PUT];
    vault.give(Holder::person(front.person), None, &powers, Reach::At(home()));
    vault.always_ask_for_reversible_work_of(front.person);
    let ask = pack_booking::forms::MoveAsk { booking: event, token: first.move_token.clone(), start_utc: ten, end_utc: ten + HOUR, visitor_zone: "UTC".to_owned(), start_wall: wall(ten), end_wall: wall(ten + HOUR) };
    let answer = vault.call_as(&front.key, verbs::RESCHEDULE, &ask, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "this caller's work asks: {answer:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the move does not end refused: it waits on the held put: {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "the put's own ask is open");
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the resumed move is done: {refusals:?}");
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::RESCHEDULE && receipt.word == Some(pack_booking::receipts::MOVED)).count(), 1, "moved once, not answered taken: {receipts:?}");
    let shown: pack_booking::forms::BookingShown = vault.owner(verbs::BOOKING_READ, &pack_booking::forms::BookingRef { booking: event }, home());
    assert_eq!((shown.start_utc, shown.state), (ten, pack_booking::forms::BookingState::Confirmed), "the same event, at the new hour");
    assert_eq!(scan(&mut vault).iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).count(), 1, "one event");
    let offered = starts(&slots(&mut vault, &page, day, day + DAY - 1).slots);
    assert!(offered.contains(&nine) && !offered.contains(&ten), "the hour it left is offered again: {offered:?}");
}

/// A held confirm whose hold lapses (300 s) while the Owner decides, and a second visitor who holds the same slot in
/// that time: the yes after 300 s books once on the event the put wrote. The resumed confirm is not refused by a hold
/// taken after its put was asked (one booking, one event; never an event with no booking).
#[test]
fn a_held_confirm_said_yes_to_after_its_hold_lapsed_and_another_visitor_held_the_slot_books_once_on_its_one_event() {
    use core_gate::types::CallAnswer;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let at_nine = hold(&mut vault, &page, "ada", nine);
    let front = vault.let_in("Front desk", None);
    let powers = [verbs::CONFIRM, core_pack_api::decls::grant::powers::READ, pack_calendar::verbs::BUSY, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_PUT, pack_calendar::verbs::EVENT_CANCEL];
    vault.give(Holder::person(front.person), None, &powers, Reach::At(home()));
    vault.always_ask_for_reversible_work_of(front.person);
    let confirm = confirm_ask(&page, "ada", &at_nine, nine);
    let answer = vault.call_as(&front.key, verbs::CONFIRM, &confirm, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "this caller's work asks: {answer:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the confirm waits on its held put: {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "the put's own ask is open");
    // The Owner takes longer than the hold's 300 s; another visitor holds the same hour in that time.
    vault.machine.later(301_000);
    let _second = hold(&mut vault, &page, "bea", nine);
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the resumed confirm is not refused after its put ran: {refusals:?}");
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::CONFIRM && receipt.end == core_gate::types::ReceiptEnd::Applied).count(), 1, "the confirm is applied once: {receipts:?}");
    let events = scan(&mut vault).iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).count();
    let bookings = scan(&mut vault).iter().filter(|(_, row)| row.kind == pack_booking::kinds::BOOKING).count();
    assert_eq!((events, bookings), (1, 1), "one event, one booking");
}

/// A held confirm whose page the Owner unpublishes while its put's ask is open: the page's rows are named by the put,
/// so the yes does not run the put over a page that changed. No event stands with no booking.
#[test]
fn a_held_confirm_whose_page_is_unpublished_while_the_owner_decides_leaves_no_event_without_a_booking() {
    use core_gate::types::CallAnswer;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let at_nine = hold(&mut vault, &page, "ada", nine);
    let front = vault.let_in("Front desk", None);
    let powers = [verbs::CONFIRM, core_pack_api::decls::grant::powers::READ, pack_calendar::verbs::BUSY, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_PUT, pack_calendar::verbs::EVENT_CANCEL];
    vault.give(Holder::person(front.person), None, &powers, Reach::At(home()));
    vault.always_ask_for_reversible_work_of(front.person);
    let confirm = confirm_ask(&page, "ada", &at_nine, nine);
    let answer = vault.call_as(&front.key, verbs::CONFIRM, &confirm, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "this caller's work asks: {answer:?}");
    vault.confirm_every_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the put's own ask is open");
    let _: pack_booking::forms::PageStored = vault.owner(verbs::PAGE_UNPUBLISH, &pack_booking::forms::PageRef { page: page.page }, home());
    // The Owner says yes to every ask that opens, again and again: the put still never runs over the changed page.
    for _ in 0..3 {
        vault.confirm_every_open_ask();
        vault.ticks_and_refusals(8);
    }
    let events = scan(&mut vault).iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == pack_calendar::kinds::EVENT).count();
    let bookings = scan(&mut vault).iter().filter(|(_, row)| row.kind == pack_booking::kinds::BOOKING).count();
    assert_eq!((events, bookings), (0, 0), "no event with no booking: the put does not run over the changed page");
}

/// A move pressed BEFORE the booking's start whose put the Owner says yes to AFTER the start: "the booking has started"
/// is judged once, at the press, and not again at the yes, so the move stands and the booking and the event agree.
#[test]
fn a_move_pressed_before_the_start_and_said_yes_to_after_the_start_stands_and_the_booking_and_its_event_agree() {
    use core_gate::types::CallAnswer;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let (nine, ten) = (day + 9 * HOUR, day + 10 * HOUR);
    let first = booked(&mut vault, &page, "ada", nine);
    let event = first.booking.expect("booked");
    let front = vault.let_in("Front desk", None);
    let powers = [verbs::RESCHEDULE, core_pack_api::decls::grant::powers::READ, pack_calendar::verbs::BUSY, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_PUT];
    vault.give(Holder::person(front.person), None, &powers, Reach::At(home()));
    vault.always_ask_for_reversible_work_of(front.person);
    let ask = pack_booking::forms::MoveAsk { booking: event, token: first.move_token.clone(), start_utc: ten, end_utc: ten + HOUR, visitor_zone: "UTC".to_owned(), start_wall: wall(ten), end_wall: wall(ten + HOUR) };
    let answer = vault.call_as(&front.key, verbs::RESCHEDULE, &ask, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "this caller's work asks: {answer:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the move waits on its held put: {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "the put's own ask is open");
    // The Owner decides after the booking's old start (nine) has come, before the new hour.
    vault.machine.later((nine + HOUR / 2) * 1_000 - vault.now());
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the resumed move is not judged started again at the yes: {refusals:?}");
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::RESCHEDULE && receipt.word == Some(pack_booking::receipts::MOVED)).count(), 1, "moved once: {receipts:?}");
    let shown: pack_booking::forms::BookingShown = vault.owner(verbs::BOOKING_READ, &pack_booking::forms::BookingRef { booking: event }, home());
    let seen: pack_calendar::forms::EventSeen = vault.owner(pack_calendar::verbs::READ, &pack_calendar::forms::EventRef { event }, home());
    assert_eq!(shown.start_utc, ten, "the booking sits at the new hour");
    assert_eq!(seen.revision, shown.revision, "the booking records the event's revision: the two agree");
}

/// A cancel by a caller for whom `calendar.event.cancel` asks waits on it the same way: after the two yeses the booking
/// is cancelled once, as the visitor's (the token's) cancel, not taken for the host's because the event reads
/// cancelled now, and the hour is offered again.
#[test]
fn a_cancel_by_a_caller_for_whom_calendars_cancel_asks_waits_on_it_and_after_the_yes_cancels_once_as_the_visitors() {
    use core_gate::types::CallAnswer;
    let mut vault = vault();
    let page = published_page(&mut vault);
    let day = tomorrow(&vault);
    let nine = day + 9 * HOUR;
    let first = booked(&mut vault, &page, "ada", nine);
    let event = first.booking.expect("booked");
    let front = vault.let_in("Front desk", None);
    let powers = [verbs::CANCEL, core_pack_api::decls::grant::powers::READ, pack_calendar::verbs::READ, pack_calendar::verbs::EVENT_CANCEL];
    vault.give(Holder::person(front.person), None, &powers, Reach::At(home()));
    vault.always_ask_for_reversible_work_of(front.person);
    let answer = vault.call_as(&front.key, verbs::CANCEL, &pack_booking::forms::CancelAsk { booking: event, token: first.cancel_token.clone() }, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "this caller's work asks: {answer:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the cancel waits on calendar's held cancel: {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "calendar's cancel's own ask is open");
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the resumed cancel is done: {refusals:?}");
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::CANCEL && receipt.word == Some(pack_booking::receipts::CANCELLED)).count(), 1, "cancelled once: {receipts:?}");
    let shown: pack_booking::forms::BookingShown = vault.owner(verbs::BOOKING_READ, &pack_booking::forms::BookingRef { booking: event }, home());
    assert_eq!(shown.state, pack_booking::forms::BookingState::CancelledByVisitor, "the token's cancel, not taken for the host's");
    assert!(starts(&slots(&mut vault, &page, day, day + DAY - 1).slots).contains(&nine), "the hour is offered again");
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
