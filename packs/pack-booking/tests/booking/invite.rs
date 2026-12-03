//! The invitation (the brief's sentence 2, "exactly one invitation leaves"), as far as it reaches with no mail
//! service: one invitation for each booking, a draft of mail's that calendar writes from the event, to the booker.

use super::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;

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
    let terms = PageTerms { key: "invite-door".to_owned(), display_name: "Office hours".to_owned(), event_types: vec![event_type], invite_from: Some(from) };
    let stored: PageStored = vault.owner(verbs::PAGE_PUT, &PagePut { terms }, home());
    let published: Published = vault.owner(verbs::PAGE_PUBLISH, &PageRef { page: stored.page }, home());
    Page { page: stored.page, token: published.page_token, event_type }
}

fn invitations(vault: &mut Vault) -> Vec<pack_calendar::forms::InviteRow> {
    scan(vault).into_iter().filter(|(key, _)| key.table == pack_calendar::kinds::INVITE_STATE).filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

fn drafts(vault: &mut Vault) -> usize {
    scan(vault).into_iter().filter(|(key, _)| key.table.as_str().starts_with("mail.outgoing")).count()
}

/// Every open ask answered yes by the Owner, round after round, with the ticks after each: the refusals the
/// chain ended with.
fn yes_to_every_ask(vault: &mut Vault) -> Vec<String> {
    let mut words = Vec::new();
    for _ in 0..6 {
        if vault.open_asks().is_empty() {
            break;
        }
        let (_, refusals) = vault.confirm_every_open_ask();
        words.extend(refusals.into_iter().map(|refusal| refusal.word.as_str().to_owned()));
        vault.ticks(3);
    }
    assert!(vault.open_asks().is_empty(), "the chain of asks ends");
    words
}

/// The brief's sentence 2, its clause "exactly one invitation leaves", as far as a test vault reaches: the confirm
/// of a booking whose page names a mail account arms ONE invitation; it asks (an outbound send); after the yes,
/// calendar writes ONE draft of mail's from the event, to the booker the booking's row pins, and asks mail's own send; a
/// press again and a close, a reopen and ticks add none; a move sends the same UID at the next SEQUENCE; a cancel
/// asks the CANCEL, which calendar sends only where mail says the invitation left (here: nowhere). What is counted
/// is calendar's row of the invitation and mail's DRAFT, not a mail at a service. NOT PASSED: "leaves, counted at a
/// service": this door sets up no stand-in of the mail service, so mail's send ends `gate.not_available_here` (the
/// stand-in mail's own doors use is not a helper another pack's doors can call); and calendar's agreement Setting
/// stands off here, in place of the page Grant (G39; the next door).
#[test]
fn a_confirmed_booking_on_a_page_that_names_a_mail_account_asks_one_invitation_and_calendar_drafts_one_mail_to_its_booker_a_press_again_adds_none_a_move_drafts_the_next_sequence_and_a_cancel_is_refused_where_no_invitation_left() {
    let (mut vault, account) = vault_with_mail();
    let off = vault.set(None, pack_calendar::keys::INVITE_REQUIRES_AGREEMENT, Value::Bool(false));
    vault.done_or_confirmed(off, &Name::new("setting.set"));
    vault.never_ask_for_reversible_work();
    let page = inviting_page(&mut vault, account);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    let first = confirm(&mut vault, &page, "ada", &held, nine);
    let event = first.booking.expect("booked");
    vault.ticks(3);
    let asks = vault.open_asks();
    assert!(asks.len() == 1 && asks[0].class == core_pack_api::decls::checkin::classes::OUTBOUND_SEND, "the invitation asks, as an outbound send: {asks:?}");
    let ended = yes_to_every_ask(&mut vault);
    assert_eq!(ended, vec!["gate.not_available_here".to_owned()], "mail's own send is the one way out, and no mail service stands here");
    let rows = invitations(&mut vault);
    assert!(rows.len() == 1 && rows[0].event == event && rows[0].sequence == 0 && !rows[0].cancel, "one invitation of the booked event: {rows:?}");
    assert_eq!(drafts(&mut vault), 1, "one draft of mail's");
    let draft: pack_mail::forms::DraftView = vault.owner(pack_mail::verbs::DRAFT_READ, &pack_mail::forms::OutgoingRef { outgoing: rows[0].outgoing }, home());
    assert_eq!(draft.recipients.iter().map(|recipient| recipient.address.as_str()).collect::<Vec<_>>(), vec![BOOKER], "to the booker alone");
    // This crate's copy of calendar's input writes the bytes calendar's own form writes.
    let ours = pack_booking::calendar_forms::InviteArgs { event, version: rows[0].event_version, mail_account: account, cancel: false };
    let theirs = pack_calendar::forms::InviteArgs { event, version: rows[0].event_version, mail_account: account, cancel: false };
    assert_eq!(postcard::to_allocvec(&ours).expect("plain data"), postcard::to_allocvec(&theirs).expect("plain data"), "InviteArgs");

    // A press again is the first answer and arms nothing; a close, a reopen and ticks add nothing.
    let again: Confirmed = vault.owner(verbs::CONFIRM, &confirm_ask(&page, "ada", &held, nine), home());
    assert_eq!(again, first);
    vault.reopen();
    vault.ticks(3);
    assert!(vault.open_asks().is_empty(), "no second invitation asks");
    assert_eq!((invitations(&mut vault).len(), drafts(&mut vault)), (1, 1));

    // The host moves the booking: the booker's invitation follows, under the same UID at the next SEQUENCE.
    let ten = tomorrow(&vault) + 10 * HOUR;
    let moved: pack_booking::forms::Moved = vault.owner(verbs::RESCHEDULE, &pack_booking::forms::MoveAsk { booking: event, token: None, start_utc: ten, end_utc: ten + HOUR, visitor_zone: "UTC".to_owned(), start_wall: wall(ten), end_wall: wall(ten + HOUR) }, home());
    assert_eq!(moved.outcome, pack_booking::forms::PressOutcome::Done);
    vault.ticks(3);
    assert_eq!(yes_to_every_ask(&mut vault), vec!["gate.not_available_here".to_owned()]);
    let after = invitations(&mut vault);
    assert!(after.len() == 1 && after[0].sequence == 1 && after[0].event_version != rows[0].event_version && after[0].outgoing != rows[0].outgoing, "the next SEQUENCE of the same invitation, a new draft: {after:?}");
    let draft: pack_mail::forms::DraftView = vault.owner(pack_mail::verbs::DRAFT_READ, &pack_mail::forms::OutgoingRef { outgoing: after[0].outgoing }, home());
    assert_eq!(draft.recipients.iter().map(|recipient| recipient.address.as_str()).collect::<Vec<_>>(), vec![BOOKER]);

    // The host cancels: the invitation's CANCEL is asked, and calendar sends it only to a recipient mail says the
    // invitation reached. Here none left (no mail service), so nothing is taken back and nothing is written.
    let _: pack_booking::forms::Cancelled = vault.owner(verbs::CANCEL, &pack_booking::forms::CancelAsk { booking: event, token: None }, home());
    vault.ticks(3);
    assert_eq!(yes_to_every_ask(&mut vault), vec!["calendar.not_invited".to_owned()], "calendar's word alone: the job ends with nothing to take back");
    let last = invitations(&mut vault);
    assert!(last.len() == 1 && last[0].sequence == 1 && !last[0].cancel, "calendar wrote no CANCEL: {last:?}");
}

/// Under calendar's agreement Setting at its default, the invitation sends nothing: calendar refuses it
/// (`calendar.no_agreement`) and no draft is written. The page Grant that gives leave to invite the booker of the
/// page's bookings (BOOK-I9) is G39: NOT PASSED until it stands.
#[test]
fn under_calendars_default_agreement_setting_the_invitation_is_refused_and_writes_no_draft() {
    let (mut vault, account) = vault_with_mail();
    vault.never_ask_for_reversible_work();
    let page = inviting_page(&mut vault, account);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let _ = booked(&mut vault, &page, "ada", nine);
    vault.ticks(3);
    let ended = yes_to_every_ask(&mut vault);
    assert_eq!(ended, vec!["calendar.no_agreement".to_owned(), "booking.calendar_no_answer".to_owned()], "calendar refuses the invitation by its own word, and the job ends with it");
    assert_eq!((invitations(&mut vault).len(), drafts(&mut vault)), (0, 0), "no invitation and no draft");
}

/// The invitation is bound to the booking: a move and a cancel HEARD from calendar each reach it; it goes to the
/// booker the confirm pinned and to nobody else, although the event names a second attendee since; it leaves from
/// the account the confirm pinned, although the page names none since; neither that edit nor the erase of the page
/// after it suppresses the CANCEL.
/// As far as a test vault reaches: what is counted is calendar's row of the invitation and mail's draft, and the
/// CANCEL is the one calendar judges (`calendar.not_invited`: no REQUEST left, with no mail service here).
#[test]
fn a_move_and_a_cancel_heard_from_calendar_each_reach_the_invitation_which_goes_to_the_pinned_booker_alone_from_the_pinned_account_although_an_attendee_was_added_and_the_page_edited_and_then_erased_since() {
    let (mut vault, account) = vault_with_mail();
    let off = vault.set(None, pack_calendar::keys::INVITE_REQUIRES_AGREEMENT, Value::Bool(false));
    vault.done_or_confirmed(off, &Name::new("setting.set"));
    vault.never_ask_for_reversible_work();
    let page = inviting_page(&mut vault, account);
    let day = tomorrow(&vault);
    let event = booked(&mut vault, &page, "ada", day + 9 * HOUR).booking.expect("booked");
    vault.ticks(3);
    assert_eq!(yes_to_every_ask(&mut vault), vec!["gate.not_available_here".to_owned()]);
    let first = invitations(&mut vault);
    assert!(first.len() == 1 && first[0].sequence == 0, "the first invitation: {first:?}");
    let read: pack_booking::forms::BookingSeen = vault.owner(verbs::BOOKING_READ, &pack_booking::forms::BookingRef { booking: event }, home());
    assert_eq!((read.booker.as_str(), read.invite_from), (BOOKER, Some(account)), "the booking's row pins its recipient and its account");

    // The page is edited: it names no mail account any more.
    let edited = PageTerms { key: "invite-door".to_owned(), display_name: "Office hours".to_owned(), event_types: vec![page.event_type], invite_from: None };
    let _: PageStored = vault.owner(verbs::PAGE_PUT, &PagePut { terms: edited }, home());
    // The host moves the event IN CALENDAR and adds an attendee there.
    let seen: pack_calendar::forms::EventSeen = vault.owner(pack_calendar::verbs::READ, &pack_calendar::forms::EventRef { event }, home());
    let real = |w: WallClock| pack_calendar::forms::WallClock { y: w.y, mo: w.mo, d: w.d, h: w.h, mi: w.mi, s: w.s };
    let two = day + 14 * HOUR;
    let mut attendees = seen.attendees.clone();
    attendees.push(pack_calendar::forms::AttendeeSaid { who: "added-later@example.com".to_owned(), role: "req-participant".to_owned(), partstat: "needs-action".to_owned() });
    let moved = pack_calendar::forms::EventPut { uid: Some(seen.uid.clone()), origin: Some(seen.origin), summary: seen.summary.clone(), description: seen.description.clone(), time_kind: seen.time_kind, free: seen.free, start: real(wall(two)), end: Some(real(wall(two + HOUR))), zone: None, rrule: None, exception_of: None, attendees, meeting_link: None, evidence: Vec::new() };
    let _: pack_calendar::forms::EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_PUT, &moved, home());
    vault.ticks(3);
    assert_eq!(yes_to_every_ask(&mut vault), vec!["gate.not_available_here".to_owned()], "the heard move asks the revised invitation");
    let after = invitations(&mut vault);
    assert!(after.len() == 1 && after[0].sequence == 1 && !after[0].cancel && after[0].mail_account == account, "the next SEQUENCE, from the pinned account: {after:?}");
    let draft: pack_mail::forms::DraftView = vault.owner(pack_mail::verbs::DRAFT_READ, &pack_mail::forms::OutgoingRef { outgoing: after[0].outgoing }, home());
    assert_eq!(draft.recipients.iter().map(|recipient| recipient.address.as_str()).collect::<Vec<_>>(), vec![BOOKER], "to the pinned booker alone: the added attendee is mailed nothing");

    // The page is ERASED. Then the host cancels IN CALENDAR: heard, the CANCEL is what calendar judges.
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, page.page), home());
    let _: pack_calendar::forms::EventPutOutput = vault.owner(pack_calendar::verbs::EVENT_CANCEL, &pack_calendar::forms::EventRef { event }, home());
    vault.ticks(3);
    assert_eq!(yes_to_every_ask(&mut vault), vec!["calendar.not_invited".to_owned()], "the heard cancel asks the CANCEL, the page's edit and its erase notwithstanding");
}
