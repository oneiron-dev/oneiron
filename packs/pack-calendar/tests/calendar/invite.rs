//! Sentence 6 of the gate, as far as it is reached with no mail service: the invitation is a draft of mail's
//! with the calendar text as its part, written from the event, and mail's own send, asked and held. "It leaves
//! once, counted at the service" needs mail's stand-in service, which this pack's tests cannot open: NOT PASSED.

use crate::set_up::*;
use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::{ActInput, Recipient, RecipientRole};
use pack_calendar::forms::{InviteArgs, InviteRow, mail as copied};
use pack_calendar::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, refused};

const PLANNED_UID: &str = "planning-0002@example.com";
const ORGANISER: &str = "organiser@example.com";
const GUEST: &str = "guest@example.org";

struct Invited {
    vault: Vault,
    mail_account: Id,
    member: LetIn,
    event: Id,
    version: Id,
}

/// A vault with the pack and mail installed, one mail account connected (its login is a handle: no service is
/// reached here), one event made by hand, and a member who holds `calendar.invite.send` by a Grant that names it.
fn opened_with_mail() -> Invited {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_mail::declaration(), pack_mail::body()));
    vault.install(&declaration());
    vault.install(&pack_mail::declaration());
    let login = Id::of(Purpose::new("calendar.door_test"), &[b"stand-in-login-handle-0001"]);
    let connected: pack_mail::forms::AccountSeen = owner(&mut vault, pack_mail::verbs::ACCOUNT_CONNECT, &pack_mail::forms::ConnectArgs { address: ORGANISER.to_owned(), service: pack_mail::SERVICE_GMAIL, login });
    let made = put(&mut vault, &timed(PLANNED_UID, "planning of the quarter", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    let version = read(&mut vault, made.event).version;
    let member = vault.let_in("a member who invites", Some(home()));
    vault.give(Holder::person(member.person), None, &[verbs::INVITE_SEND], Reach::At(home()));
    Invited { vault, mail_account: connected.account, member, event: made.event, version }
}

fn frame(invited: &Invited, cancel: bool) -> ActInput {
    let args = InviteArgs { event: invited.event, version: invited.version, mail_account: invited.mail_account, cancel };
    ActInput { args: postcard::to_allocvec(&args).expect("plain data"), recipients: vec![Recipient { role: RecipientRole::To, address: GUEST.to_owned() }], ..ActInput::default() }
}

fn invite_rows(vault: &mut Vault) -> Vec<InviteRow> {
    stored(vault).into_iter().filter(|(key, _)| key.table == kinds::INVITE_STATE).filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

fn outgoing_rows(vault: &mut Vault) -> usize {
    stored(vault).into_iter().filter(|(key, _)| key.table.as_str().starts_with("mail.outgoing")).count()
}

/// Sentence 6, its first clause: with the Setting at its default an invitation to a contact with no agreement ends
/// in `calendar.no_agreement`, and no draft is written.
#[test]
fn calendar_invite_send_to_a_contact_with_no_agreement_ends_in_calendar_no_agreement_and_writes_no_draft() {
    let mut invited = opened_with_mail();
    let asked = frame(&invited, false);
    let answer = invited.vault.owner_frame(verbs::INVITE_SEND, asked, home());
    assert_eq!(refused(answer).word, words::NO_AGREEMENT);
    assert_eq!((outgoing_rows(&mut invited.vault), invite_rows(&mut invited.vault).len()), (0, 0), "no draft of mail's and no row of the invitation");
}

/// Sentence 6, what stands with no mail service. With the agreement's Setting turned off by the Owner, a member's
/// invitation is a draft of mail's whose calendar part is written from the event, under the event's UID at
/// SEQUENCE 0, and mail's own send of that revision is ASKED and held; the pack's row names the version of the
/// event it was written from. The Owner erases the event before the yes: the part is gone with it, the send does
/// not leave under a later yes, and no row keeps a word of the event.
#[test]
fn an_invitation_is_a_draft_of_mails_with_its_part_written_from_the_event_mails_send_is_asked_and_held_and_the_erase_of_the_event_before_the_yes_lets_nothing_leave() {
    let mut invited = opened_with_mail();
    let off = invited.vault.set(None, keys::INVITE_REQUIRES_AGREEMENT, core_pack_api::decls::setting::Value::Bool(false));
    invited.vault.done_or_confirmed(off, &core_pack_api::base::register::Name::new("setting.set"));
    invited.vault.never_ask_for_reversible_work();
    let asked = frame(&invited, false);
    let answer = invited.vault.call(Some(invited.member.key.clone()), verbs::INVITE_SEND, asked, home());
    let CallAnswer::Held { held, .. } = answer else { panic!("a member's invitation is a send and asks: {answer:?}") };
    invited.vault.answer_the_ask_of(held);
    let receipts = invited.vault.ticks(8);
    let applied: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == verbs::INVITE_SEND && receipt.end == core_gate::types::ReceiptEnd::Applied).collect();
    assert_eq!(applied.len(), 1, "the invitation's own act is applied once: {receipts:?}");
    assert!(!receipts.iter().any(|receipt| receipt.verb == pack_mail::verbs::MESSAGE_SEND && receipt.end == core_gate::types::ReceiptEnd::Applied), "mail's send has not gone");

    // The pack's row of the invitation, and mail's draft with its part.
    let rows = invite_rows(&mut invited.vault);
    assert!(rows.len() == 1 && rows[0].sequence == 0 && !rows[0].cancel && rows[0].event_version == invited.version && rows[0].event == invited.event, "{rows:?}");
    let parts: pack_mail::forms::DraftParts = owner(&mut invited.vault, pack_mail::verbs::DRAFT_READ_PARTS, &pack_mail::forms::OutgoingRef { outgoing: rows[0].outgoing });
    let part = parts.calendar.clone().expect("the draft carries a calendar part");
    assert_eq!((part.method, part.written_from.clone()), (pack_mail::forms::CalendarMethod::Request, vec![entity_key(invited.event)]), "the part is a REQUEST written from the event's row");
    let text = String::from_utf8(part.text.clone()).expect("a calendar text");
    for line in ["METHOD:REQUEST\r\n", "UID:planning-0002@example.com\r\n", "SEQUENCE:0\r\n", "SUMMARY:planning of the quarter\r\n", "ORGANIZER:mailto:organiser@example.com\r\n", "mailto:guest@example.org\r\n", "DTSTART:20260305T130000Z\r\n"] {
        assert!(text.contains(line), "the text holds {line:?}: {text}");
    }
    // This crate's copies of mail's forms write the bytes mail's own forms write.
    let bytes = |value: &dyn erased::Bytes| value.bytes();
    let copy = copied::DraftParts { outgoing: parts.outgoing, revision: parts.revision, calendar: Some(copied::CalendarPart { method: copied::CalendarMethod::Request, text: part.text.clone(), written_from: part.written_from.clone() }), attachments: Vec::new() };
    assert_eq!(bytes(&copy), bytes(&parts), "DraftParts");
    let view: pack_mail::forms::DraftView = owner(&mut invited.vault, pack_mail::verbs::DRAFT_READ, &pack_mail::forms::OutgoingRef { outgoing: rows[0].outgoing });
    let head: copied::DraftViewHead = postcard::from_bytes(&bytes(&view)).expect("the head of mail's view reads");
    assert_eq!((head.outgoing, head.version, head.revision, head.draft, head.draft_version, head.state), (view.outgoing, view.version, view.revision, view.draft, view.draft_version, copied::OutgoingState::Drafted));
    assert_eq!(view.state, pack_mail::forms::OutgoingState::Drafted, "the draft waits for its send");
    // The draft's own words hold no word of the event (mail's draft takes no source for them): the event is named
    // in the part alone.
    assert_eq!((view.subject.as_str(), view.recipients.len(), view.calendar_method), ("Invitation", 1, Some(pack_mail::forms::CalendarMethod::Request)));
    assert!(!view.text.contains("planning"), "{view:?}");
    assert_eq!(bytes(&copied::SendArgs { outgoing: view.outgoing, version: view.version, draft_version: view.draft_version }), bytes(&pack_mail::forms::SendArgs { outgoing: view.outgoing, version: view.version, draft_version: view.draft_version }), "SendArgs");
    let draft = |outgoing| (copied::DraftArgs { outgoing, account: invited.mail_account, recipients: view.recipients.clone(), subject: view.subject.clone(), text: view.text.clone(), answers: None }, pack_mail::forms::DraftArgs { outgoing, account: invited.mail_account, recipients: view.recipients.clone(), subject: view.subject.clone(), text: view.text.clone(), answers: None });
    let (ours, mails) = draft(None);
    assert_eq!(bytes(&ours), bytes(&mails), "DraftArgs");
    let accounts: Vec<pack_mail::forms::AccountSeen> = owner(&mut invited.vault, pack_mail::verbs::ACCOUNT_LIST, &());
    let read_as_ours: Vec<copied::AccountSeen> = postcard::from_bytes(&bytes(&accounts)).expect("mail's list of accounts reads as the copy");
    assert_eq!((read_as_ours.len(), read_as_ours[0].account, read_as_ours[0].address.as_str()), (1, invited.mail_account, ORGANISER));

    // Mail's send is asked of a person and held: one open ask, mail's.
    let asks = invited.vault.open_asks();
    assert_eq!(asks.len(), 1, "one ask is open, mail's send of the draft: {asks:?}");

    // The Owner erases the event before the yes.
    invited.vault.erase_confirmed(&entity_key(invited.event), home());
    invited.vault.ticks(8);
    // The erase took the part the held send was bound to, and with it the ask: no yes is left to give. (With no
    // mail service here a send could not be counted at one: what is proved is that nothing is left to approve.)
    let left = invited.vault.open_asks();
    assert!(left.is_empty(), "the ask of mail's send went with the event's erase: {left:?}");
    let (after, _refused) = invited.vault.confirm_every_open_ask();
    assert!(!after.iter().any(|receipt| receipt.verb == pack_mail::verbs::MESSAGE_SEND), "no send runs after the erase: {after:?}");
    assert!(invite_rows(&mut invited.vault).is_empty(), "the pack's row of the invitation went with the event");
    let gone = invited.vault.owner_answer(pack_mail::verbs::DRAFT_READ_PARTS, &pack_mail::forms::OutgoingRef { outgoing: rows[0].outgoing }, home());
    assert!(matches!(gone, CallAnswer::Refused { .. }), "the draft's part went with the event: {gone:?}");
    // The recipient's address is the caller's own word in mail's draft, not the event's: it is not looked for.
    for words in [&b"planning of the quarter"[..], PLANNED_UID.as_bytes()] {
        let left = invited.vault.tables_holding(words);
        invited.vault.reopen();
        assert!(left.is_empty(), "{:?} is still in {left:?}", String::from_utf8_lossy(words));
        let left = invited.vault.large_bytes_holding(words);
        invited.vault.reopen();
        assert!(left.is_empty(), "{:?} is still in the large bytes of {left:?}", String::from_utf8_lossy(words));
    }
}

/// Sentence 6, "under one UID, and a later change raises the revision": the same invitation asked again moves
/// nothing (a replay: the same outgoing message, no second draft); after a change of the event the next invitation
/// is a NEW draft under the same UID at the next SEQUENCE, and the pack's row names the new version of the event;
/// the draft approved before is not changed. A cancel is the same UID one SEQUENCE higher again.
#[test]
fn the_same_invitation_again_moves_nothing_and_after_a_change_of_the_event_the_next_is_a_new_draft_under_the_same_uid_at_the_next_sequence() {
    let mut invited = opened_with_mail();
    let off = invited.vault.set(None, keys::INVITE_REQUIRES_AGREEMENT, core_pack_api::decls::setting::Value::Bool(false));
    invited.vault.done_or_confirmed(off, &core_pack_api::base::register::Name::new("setting.set"));
    invited.vault.never_ask_for_reversible_work();
    let ask = |invited: &mut Invited, cancel: bool| {
        let asked = frame(invited, cancel);
        let answer = invited.vault.call(Some(invited.member.key.clone()), verbs::INVITE_SEND, asked, home());
        let CallAnswer::Held { held, .. } = answer else { panic!("a member's invitation is a send and asks: {answer:?}") };
        invited.vault.answer_the_ask_of(held);
        invited.vault.ticks(8);
    };
    let part_of = |vault: &mut Vault, outgoing: Id| -> String {
        let parts: pack_mail::forms::DraftParts = owner(vault, pack_mail::verbs::DRAFT_READ_PARTS, &pack_mail::forms::OutgoingRef { outgoing });
        String::from_utf8(parts.calendar.expect("a calendar part").text).expect("a calendar text")
    };
    ask(&mut invited, false);
    let first = invite_rows(&mut invited.vault);
    assert!(first.len() == 1 && first[0].sequence == 0, "{first:?}");
    // The same invitation again: a replay.
    ask(&mut invited, false);
    assert_eq!(invite_rows(&mut invited.vault), first, "a replay moves nothing");
    assert_eq!(outgoing_rows(&mut invited.vault), 1, "and writes no second draft");
    // The event changes; the next invitation names its new version.
    let changed = put(&mut invited.vault, &timed(PLANNED_UID, "planning of the quarter, in the large room", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    assert_eq!(changed.event, invited.event);
    let stale = frame(&invited, false);
    let refused_stale = invited.vault.owner_frame(verbs::INVITE_SEND, stale, home());
    assert_eq!(refused(refused_stale).word, words::EVENT_CHANGED, "an invitation names the version of the event that was read");
    invited.version = read(&mut invited.vault, invited.event).version;
    ask(&mut invited, false);
    let second = invite_rows(&mut invited.vault);
    assert!(second.len() == 1 && second[0].sequence == 1 && second[0].outgoing != first[0].outgoing && second[0].event_version == invited.version, "{second:?}");
    assert_eq!(outgoing_rows(&mut invited.vault), 2, "the next invitation is a new draft");
    let (before, after) = (part_of(&mut invited.vault, first[0].outgoing), part_of(&mut invited.vault, second[0].outgoing));
    assert!(before.contains("SEQUENCE:0\r\n") && before.contains("SUMMARY:planning of the quarter\r\n"), "the draft written before is as it was: {before}");
    assert!(after.contains("SEQUENCE:1\r\n") && after.contains("UID:planning-0002@example.com\r\n") && after.contains("SUMMARY:planning of the quarter\\, in the large room\r\n"), "{after}");
    // A cancel while mail holds every invitation of the event unsent reaches nobody the invitation reached: it
    // is refused, and nothing moves. (A cancel's own draft, the same UID one SEQUENCE higher as a CANCEL, needs a
    // send that mail admitted: mail's stand-in service, which this pack's tests cannot open.)
    let asked = frame(&invited, true);
    assert_eq!(invite_as_member(&mut invited, asked), vec![words::NOT_INVITED]);
    assert_eq!((invite_rows(&mut invited.vault), outgoing_rows(&mut invited.vault)), (second, 2), "the refused cancel wrote nothing");
}

const SECOND_GUEST: &str = "second-guest@example.org";
const STRANGER: &str = "stranger@example.net";

fn to(address: &str) -> Recipient {
    Recipient { role: RecipientRole::To, address: address.to_owned() }
}

fn frame_to(invited: &Invited, cancel: bool, recipients: Vec<Recipient>) -> ActInput {
    ActInput { recipients, ..frame(invited, cancel) }
}

/// A vault as [`opened_with_mail`], with the agreement Setting off and no ask for reversible work.
fn opened_to_invite_whoever_is_named() -> Invited {
    let mut invited = opened_with_mail();
    let off = invited.vault.set(None, keys::INVITE_REQUIRES_AGREEMENT, core_pack_api::decls::setting::Value::Bool(false));
    invited.vault.done_or_confirmed(off, &core_pack_api::base::register::Name::new("setting.set"));
    invited.vault.never_ask_for_reversible_work();
    invited
}

/// The member's invitation, approved by the Owner: the words the ticks after his yes refused with.
fn invite_as_member(invited: &mut Invited, asked: ActInput) -> Vec<core_pack_api::base::register::Name> {
    match invited.vault.call(Some(invited.member.key.clone()), verbs::INVITE_SEND, asked, home()) {
        CallAnswer::Held { held, .. } => {
            invited.vault.answer_the_ask_of(held);
            invited.vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word).collect()
        }
        other => vec![refused(other).word],
    }
}

fn draft_of(vault: &mut Vault, outgoing: Id) -> pack_mail::forms::DraftView {
    owner(vault, pack_mail::verbs::DRAFT_READ, &pack_mail::forms::OutgoingRef { outgoing })
}

/// The invitation is bound to its EXACT envelope: a change of one recipient (here a Bcc, which the calendar text
/// does not name) is a new invitation with its own draft, never a replay of the one before. The pack does not know
/// what mail did with a send (it says "handed to mail", never "delivered"): the same invitation approved again
/// while mail still holds it as a draft asks mail's send again, with no second draft and no change of the row.
#[test]
fn a_change_of_one_recipient_is_a_new_invitation_and_never_a_replay_and_the_same_invitation_approved_again_asks_mail_again() {
    let mut invited = opened_to_invite_whoever_is_named();
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    let first = invite_rows(&mut invited.vault);
    assert!(first.len() == 1 && first[0].envelope.is_some() && first[0].invited.is_empty() && first[0].handed.len() == 1, "mail holds the send: its recipient is handed, not invited: {first:?}");
    // One more recipient, reached and named nowhere in the text: the same text, another envelope.
    let wider = vec![to(GUEST), Recipient { role: RecipientRole::Bcc, address: SECOND_GUEST.to_owned() }];
    let asked = frame_to(&invited, false, wider.clone());
    assert!(invite_as_member(&mut invited, asked).is_empty());
    let second = invite_rows(&mut invited.vault);
    assert!(second.len() == 1 && second[0].outgoing != first[0].outgoing && second[0].sequence == first[0].sequence && second[0].content_hash == first[0].content_hash && second[0].envelope != first[0].envelope && second[0].invited.is_empty() && second[0].handed.len() == 2, "a new intent for the new envelope: {second:?}");
    assert_eq!(outgoing_rows(&mut invited.vault), 2, "the new envelope is a new draft of mail's");
    assert_eq!(draft_of(&mut invited.vault, second[0].outgoing).recipients.len(), 2, "the new draft reaches both");
    // The same invitation, approved again: mail still holds the draft unsent. Mail's send is asked again.
    let sends_asked = |vault: &mut Vault| vault.open_asks().len();
    let before = sends_asked(&mut invited.vault);
    let asked = frame_to(&invited, false, wider);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    assert_eq!(invite_rows(&mut invited.vault), second, "the same invitation again moves no row of the pack");
    assert_eq!(outgoing_rows(&mut invited.vault), 2, "and writes no other draft");
    assert_eq!(sends_asked(&mut invited.vault), before + 1, "the new approval asked mail's send of the standing draft again");
}

/// A newer revision RETIRES the older held send before the next is opened (mail's own `mail.draft.discard`: its
/// send refuses a draft that was discarded since). Two overlapping approvals, counted at mail's side: after the
/// Owner's yes to every open ask the first draft is discarded and has not left; only the newer one is in mail's
/// hands. (No mail service is reached in this pack's tests: what is counted is the state of mail's own rows.)
#[test]
fn a_newer_revision_retires_the_older_held_send_before_the_next_is_opened_and_a_later_yes_to_the_older_sends_nothing() {
    let mut invited = opened_to_invite_whoever_is_named();
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    let first = invite_rows(&mut invited.vault);
    let _ = put(&mut invited.vault, &timed(PLANNED_UID, "planning of the quarter, in the large room", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    invited.version = read(&mut invited.vault, invited.event).version;
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    let second = invite_rows(&mut invited.vault);
    assert!(second[0].sequence == 1 && second[0].outgoing != first[0].outgoing, "{second:?}");
    assert_eq!(draft_of(&mut invited.vault, first[0].outgoing).state, pack_mail::forms::OutgoingState::Discarded, "the older draft is retired");
    assert_eq!(draft_of(&mut invited.vault, second[0].outgoing).state, pack_mail::forms::OutgoingState::Drafted);
    // The Owner says yes to everything that is still asked, the older send among it.
    invited.vault.confirm_every_open_ask();
    assert_eq!(draft_of(&mut invited.vault, first[0].outgoing).state, pack_mail::forms::OutgoingState::Discarded, "a yes to the older send sent nothing: its draft is still set aside");
    assert_ne!(draft_of(&mut invited.vault, second[0].outgoing).state, pack_mail::forms::OutgoingState::Discarded, "the newer invitation is the one in mail's hands");
}

/// The chief's rule of landing 61 (a call that may be held names in `ActInput::binds` every row its request is made
/// from): the invitation's nested call of mail's send names the draft's row (the row mail's send binds) and the
/// EVENT'S row (the calendar part is its text). Mail's send is held; the event changes before the yes; the yes then
/// runs nothing (`gate.envelope_changed`), and the draft of the invitation as it was has not left.
#[test]
fn an_invitation_held_at_mail_whose_event_changed_before_the_yes_sends_nothing_because_its_send_named_the_events_row() {
    let mut invited = opened_to_invite_whoever_is_named();
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    let rows = invite_rows(&mut invited.vault);
    assert_eq!(invited.vault.open_asks().len(), 1, "mail's send of the draft is held: one ask");
    // The event changes while mail's send waits for its yes; nobody invites again.
    let _ = put(&mut invited.vault, &timed(PLANNED_UID, "planning of the quarter, in the large room", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    let (receipts, refused_at_the_yes) = invited.vault.confirm_every_open_ask();
    // Mail's held send is dropped by the Gate with its own word; mail's body did not run.
    let of_the_send: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == pack_mail::verbs::MESSAGE_SEND).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.to_string()))).collect();
    assert_eq!(of_the_send, vec![(core_gate::types::ReceiptEnd::Dropped, Some("gate.envelope_changed".to_owned()))], "the yes to a send whose named row changed runs nothing: {refused_at_the_yes:?}");
    assert_eq!(draft_of(&mut invited.vault, rows[0].outgoing).state, pack_mail::forms::OutgoingState::Drafted, "the invitation of the event as it was has not left");
    assert!(invited.vault.open_asks().is_empty(), "and no second ask is open");
}

/// The bytes a form writes, for the comparisons of this crate's copies of mail's forms with mail's own.
mod erased {
    pub trait Bytes {
        fn bytes(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Bytes for T {
        fn bytes(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}


/// The fifth reading's line on the mark "invited", and the old rule it keeps (old
/// `crates/oneiron/src/calendar/invite/hygiene.rs`: "a cancellation may only reach someone the invite already
/// bound"). A recipient is marked as invited only where MAIL admitted the send of the REQUEST: in the invitation's
/// own act, or as mail's own state of that outgoing says at the next invitation. While mail holds the send for its
/// ask the recipient is HANDED, not invited: no CANCEL with the event's title and time goes to someone the REQUEST
/// has not reached, whatever the agreement Setting says (here it is off), and none to a stranger. The row keeps
/// marks, no address. After the Owner's yes mail's send still does not leave here (no mail service is filled on
/// this machine) and mail says so: the cancel stays refused. NOT PROVED here: the cancel that goes once mail says
/// the send left (mail's stand-in service, which this pack's tests cannot open).
#[test]
fn a_cancel_goes_only_to_a_recipient_whose_invitation_mail_says_left_and_a_send_that_mail_still_holds_marks_nobody_as_invited() {
    use pack_mail::forms::OutgoingState;
    let mut invited = opened_to_invite_whoever_is_named();
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    let request = invite_rows(&mut invited.vault);
    assert_eq!(draft_of(&mut invited.vault, request[0].outgoing).state, OutgoingState::Drafted, "mail's send of the invitation is held for its ask");
    assert!(request[0].invited.is_empty() && request[0].handed.len() == 1, "a send that has not left marks nobody as invited: {request:?}");
    for reached in [vec![to(GUEST), to(STRANGER)], vec![to(GUEST)]] {
        let asked = frame_to(&invited, true, reached);
        assert_eq!(invite_as_member(&mut invited, asked), vec![words::NOT_INVITED], "no cancel goes to someone the invitation has not reached");
    }
    assert_eq!((invite_rows(&mut invited.vault), outgoing_rows(&mut invited.vault)), (request.clone(), 1), "and nothing was written for it");
    let held: Vec<_> = stored(&mut invited.vault).into_iter().filter(|(key, row)| key.table == kinds::INVITE_STATE && row.body.windows(GUEST.len()).any(|bytes| bytes == GUEST.as_bytes())).collect();
    assert!(held.is_empty(), "the pack's row keeps marks of the addresses, no address");
    // The Owner says yes to mail's held send. No mail service is filled here: the send does not leave.
    invited.vault.confirm_every_open_ask();
    assert_eq!(draft_of(&mut invited.vault, request[0].outgoing).state, OutgoingState::Drafted, "mail says the send has not left");
    let asked = frame_to(&invited, true, vec![to(GUEST)]);
    assert_eq!(invite_as_member(&mut invited, asked), vec![words::NOT_INVITED], "a yes that sent nothing invites nobody");
}

/// The fifth reading's line on the retire: it FAILS CLOSED. A newer invitation retires the older draft that has
/// not left before its own is opened. Where mail does not show that draft any more (here the Owner erased the
/// record of the draft's words at mail) it cannot be read and so cannot be retired: the newer invitation is
/// refused in the pack's word and nothing is written, so no newer draft ever stands beside an older send whose
/// state is not known.
#[test]
fn a_newer_invitation_is_refused_and_writes_nothing_when_mail_does_not_show_the_older_draft() {
    use core_pack_api::rows::memory::{RecordId, record_key};
    let mut invited = opened_to_invite_whoever_is_named();
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    let first = invite_rows(&mut invited.vault);
    let draft = draft_of(&mut invited.vault, first[0].outgoing).draft;
    invited.vault.erase(&record_key(RecordId(draft)), home());
    let _ = put(&mut invited.vault, &timed(PLANNED_UID, "planning of the quarter, in the large room", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    invited.version = read(&mut invited.vault, invited.event).version;
    let before = (invite_rows(&mut invited.vault), outgoing_rows(&mut invited.vault));
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert_eq!(invite_as_member(&mut invited, asked), vec![words::MAIL_REFUSED], "the older draft cannot be read, so it cannot be retired: no newer invitation is opened");
    assert_eq!((invite_rows(&mut invited.vault), outgoing_rows(&mut invited.vault)), before, "nothing was written");
}
