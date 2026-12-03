//! THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS (the need MAIL-RECIPIENT-SOURCE): the doors of
//! the close. The brief's sentence 2, its clause "exactly one invitation leaves", is NOT PASSED while it stands.

use super::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_booking::words;

const ORGANISER: &str = "host-desk@example.com";

/// A vault with calendar, mail and this pack, and one mail account connected (its login is a made-up handle: no
/// service is reached here).
fn vault_with_mail() -> (Vault, Id) {
    let build = Build::default().with_pack(pack_calendar::declaration(), pack_calendar::body()).with_pack(pack_mail::declaration(), pack_mail::body()).with_pack(declaration(), pack_booking::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_calendar::declaration());
    vault.install(&pack_mail::declaration());
    vault.install(&declaration());
    let login = Id::of(TEST, &[b"stand-in-login-handle-0001"]);
    let connected: pack_mail::forms::AccountSeen = vault.owner(pack_mail::verbs::ACCOUNT_CONNECT, &pack_mail::forms::ConnectArgs { address: ORGANISER.to_owned(), service: pack_mail::SERVICE_GMAIL, login }, home());
    (vault, connected.account)
}

fn inviting_page(vault: &mut Vault, from: Id) -> Page {
    let event_type = event_type(vault, &terms("intro"));
    let naming = |invite_from| PagePut { terms: PageTerms { key: "invite-door".to_owned(), display_name: "Office hours".to_owned(), event_types: vec![event_type], invite_from } };
    let before = own_rows(vault).len();
    assert_eq!(refusal_word(vault.owner_answer(verbs::PAGE_PUT, &naming(Some(from)), home())), words::INVITATION_NOT_OFFERED.as_str(), "a page that names a mail account is refused at its put");
    assert_eq!(own_rows(vault).len(), before, "and nothing is written: the name is not kept");
    let stored: PageStored = vault.owner(verbs::PAGE_PUT, &naming(None), home());
    let published: Published = vault.owner(verbs::PAGE_PUBLISH, &PageRef { page: stored.page }, home());
    Page { page: stored.page, token: published.page_token, event_type }
}

fn invitations(vault: &mut Vault) -> Vec<pack_calendar::forms::InviteRow> {
    scan(vault).into_iter().filter(|(key, _)| key.table == pack_calendar::kinds::INVITE_STATE).filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

fn drafts(vault: &mut Vault) -> usize {
    scan(vault).into_iter().filter(|(key, _)| key.table.as_str().starts_with("mail.outgoing")).count()
}

/// The acts of the invitation among `receipts`: the pack's job and calendar's send.
fn invitation_acts(receipts: &[core_gate::types::Receipt]) -> usize {
    receipts.iter().filter(|receipt| receipt.verb == pack_booking::jobs::INVITE_SEND || receipt.verb == pack_calendar::verbs::INVITE_SEND).count()
}

/// The close, on a vault where the invitation would otherwise go (a connected mail account, calendar's agreement
/// Setting off): a page that names a mail account is REFUSED at its put with `booking.invitation_not_offered` and
/// nothing is written; the same page without the name is put and published, and the booking's row names no account; the confirm, a
/// press again, the Owner's move, a move heard from calendar, the Owner's cancel and a cancel heard from calendar
/// each open no ask, run neither the pack's job `booking.invite.send` nor `calendar.invite.send` (counted over
/// every tick's receipts: none), and leave no row of an invitation in calendar and no draft in mail.
#[test]
fn while_the_invitation_is_closed_a_page_that_names_a_mail_account_is_refused_at_its_put_and_a_confirm_a_move_and_a_cancel_pressed_or_heard_open_no_ask_run_no_invitation_act_and_leave_no_draft_in_mail() {
    let (mut vault, account) = vault_with_mail();
    let off = vault.set(None, pack_calendar::keys::INVITE_REQUIRES_AGREEMENT, Value::Bool(false));
    vault.done_or_confirmed(off, &Name::new("setting.set"));
    vault.never_ask_for_reversible_work();
    let page = inviting_page(&mut vault, account);
    let day = tomorrow(&vault);
    let nine = day + 9 * HOUR;
    let mut acts = 0;
    let mut nothing_of_an_invitation = |vault: &mut Vault, after: &str| {
        acts += invitation_acts(&vault.ticks(3));
        assert!(vault.open_asks().is_empty(), "no ask opens after {after}");
        assert_eq!((acts, invitations(vault).len(), drafts(vault)), (0, 0, 0), "no act of the invitation, no row of calendar's, no draft of mail's after {after}");
    };
    let held = hold(&mut vault, &page, "ada", nine);
    let first = confirm(&mut vault, &page, "ada", &held, nine);
    let event = first.booking.expect("booked");
    nothing_of_an_invitation(&mut vault, "the confirm");
    // The page names no account, and the booking's own row pins none, beside the booker.
    let pinned: Vec<pack_booking::forms::BookingSeen> = own_rows(&mut vault).iter().filter(|(_, row)| row.kind == pack_booking::kinds::BOOKING).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert!(pinned.len() == 1 && pinned[0].booker == BOOKER && pinned[0].invite_from.is_none(), "the booking's row pins the booker and no mail account: {pinned:?}");

    let again: Confirmed = vault.owner(verbs::CONFIRM, &confirm_ask(&page, "ada", &held, nine), home());
    assert_eq!(again, first);
    vault.reopen();
    nothing_of_an_invitation(&mut vault, "a press again and a reopen");

    let ten = day + 10 * HOUR;
    let moved: pack_booking::forms::Moved = vault.owner(verbs::RESCHEDULE, &pack_booking::forms::MoveAsk { booking: event, token: None, start_utc: ten, end_utc: ten + HOUR, visitor_zone: "UTC".to_owned(), start_wall: wall(ten), end_wall: wall(ten + HOUR) }, home());
    assert_eq!(moved.outcome, pack_booking::forms::PressOutcome::Done);
    nothing_of_an_invitation(&mut vault, "the Owner's move");

    // The host moves the event IN CALENDAR: heard.
    let seen: pack_calendar::forms::EventSeen = vault.owner(pack_calendar::verbs::READ, &pack_calendar::forms::EventRef { event }, home());
    let real = |w: WallClock| pack_calendar::forms::WallClock { y: w.y, mo: w.mo, d: w.d, h: w.h, mi: w.mi, s: w.s };
    let two = day + 14 * HOUR;
    let put = pack_calendar::forms::EventPut { uid: Some(seen.uid.clone()), origin: Some(seen.origin), summary: seen.summary.clone(), description: seen.description.clone(), time_kind: seen.time_kind, free: seen.free, start: real(wall(two)), end: Some(real(wall(two + HOUR))), zone: None, rrule: None, exception_of: None, attendees: seen.attendees.clone(), meeting_link: None, evidence: Vec::new() };
    let _: pack_calendar::forms::EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &put, home());
    nothing_of_an_invitation(&mut vault, "a move heard from calendar");

    let _: pack_booking::forms::Cancelled = vault.owner(verbs::CANCEL, &pack_booking::forms::CancelAsk { booking: event, token: None }, home());
    nothing_of_an_invitation(&mut vault, "the Owner's cancel");

    // A second booking, cancelled IN CALENDAR: heard.
    let second = booked(&mut vault, &page, "bob", day + 11 * HOUR).booking.expect("booked");
    let _: pack_calendar::forms::EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_CANCEL, &pack_calendar::forms::EventRef { event: second }, home());
    nothing_of_an_invitation(&mut vault, "a cancel heard from calendar");
}

/// `booking.read` answers ids, states and moments and NO address: the bytes of its answer do not hold the booker's
/// address, read as the ten fields of `BookingShown`, and the booking's own row (the one place the address is
/// pinned) still holds it.
#[test]
fn booking_read_answers_no_address_of_the_booker_and_the_bookings_own_row_keeps_it() {
    let mut vault = vault();
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let event = booked(&mut vault, &page, "ada", nine).booking.expect("booked");
    let answer = vault.owner_answer(verbs::BOOKING_READ, &pack_booking::forms::BookingRef { booking: event }, home());
    let (bytes, _) = proofs_host::done(answer, &verbs::BOOKING_READ);
    assert!(!bytes.windows(BOOKER.len()).any(|window| window == BOOKER.as_bytes()), "the answer of booking.read holds no address");
    let (shown, rest): (pack_booking::forms::BookingShown, &[u8]) = postcard::take_from_bytes(&bytes).expect("the answer reads as BookingShown");
    assert!(rest.is_empty() && (shown.booking, shown.page, shown.start_utc, shown.end_utc) == (event, page.page, nine, nine + HOUR), "ten fields and no byte more: {shown:?}");
    let rows: Vec<pack_booking::forms::BookingSeen> = own_rows(&mut vault).iter().filter(|(_, row)| row.kind == pack_booking::kinds::BOOKING).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert!(rows.len() == 1 && rows[0].booker == BOOKER, "the row pins the booker: {rows:?}");
}
