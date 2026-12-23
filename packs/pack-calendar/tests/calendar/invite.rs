//! Sentence 6 of the gate, as far as it is reached with no mail service: the invitation is a draft of mail's
//! with the calendar text as its part, written from the event, and mail's own send, asked and held. "It leaves
//! once, counted at the service" needs mail's stand-in service, which this pack's tests cannot open: NOT PASSED.

use crate::set_up::*;
use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::{ActInput, Recipient, RecipientRole};
use pack_calendar::forms::{InviteArgs, InviteRow};
use pack_calendar::{body, declaration, keys, kinds, verbs};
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

// Loss: cancel mail is drafted and sent to a person who was never invited, speaking for the owner outside the vault.
#[test]
fn a_cancel_goes_only_to_a_recipient_an_invitation_was_actually_sent_for() {
    let mut invited = opened_to_invite_whoever_is_named();
    let asked = frame_to(&invited, false, vec![to(GUEST)]);
    assert!(invite_as_member(&mut invited, asked).is_empty());
    for reached in [vec![to(GUEST)], vec![to("stranger@example.org")]] {
        let asked = frame_to(&invited, true, reached);
        assert_eq!(invite_as_member(&mut invited, asked), vec![pack_calendar::words::NOT_INVITED], "no cancel goes to someone the invitation has not reached");
    }
}
