//! The invitation: one revision of one event to the people its frame names, as a draft of mail's with the calendar
//! text as its part, sent by mail's own send.
//!
//! Old code: `crates/oneiron/src/calendar/invite/admission.rs` (the UID and SEQUENCE law: `classify_invite_state`,
//! ported in `passport_decision.rs`), `invite/payload.rs` and `invite/mime.rs` (one `text/calendar` part with its
//! method beside the ordinary words; an update is a REQUEST and a cancel a CANCEL of the SAME UID at a strictly
//! higher SEQUENCE; the same revision with the same content is a replay and moves nothing). The rules kept:
//! - the text is rendered once for a revision, from the event, and what the person approves is what leaves: the
//!   draft is mail's, the part is written FROM the event's row, and mail binds its send to the draft's revision;
//! - the event's erase takes the part and stops the send (mail's lineage of the part's sources); the draft's own
//!   words name nothing of the event, since mail's draft takes no source for them;
//! - a change of the event after that does not change the draft: this pack's row of the invitation names the
//!   version of the event it was written from, and the next invitation is a new draft at the next SEQUENCE;
//! - no calendar file goes to someone who did not agree (CAL-I6) while the Setting stands at its default.
//! Not carried: the old outbound ledger and its frozen payload (mail's draft and its bound send stand for them),
//! the booking page's grant (a booking pack's).

use super::event::{event_key, load_one, no_such_event};
use super::import::{parsed, put_from_event};
use super::{Call, bad_value, done, refuse};
use crate::claim_text::Fact;
use crate::forms::mail::{self, AccountSeen, CalendarPart, DraftArgs, DraftOutput, DraftParts, DraftViewHead, OutgoingRef, OutgoingState, SendArgs};
use crate::forms::{InviteArgs, InviteOutput, InviteRow};
use crate::ics::{CalendarInviteMethod, ImipEmitRequest, emit_imip_ics};
use crate::passport_decision::{InviteRevision, PassportHead, classify_invite_revision};
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall, Recipient, RecipientRole};
use serde::Serialize;
use serde::de::DeserializeOwned;

fn invite_key(event: EntityId, mail_account: Id) -> RowKey {
    RowKey::new(kinds::INVITE_STATE, [event.0.to_stored().as_slice(), mail_account.to_stored().as_slice()].concat())
}

fn mail_refused(verb: &Name, refusal: &Refusal) -> Refusal {
    refuse(words::MAIL_REFUSED, format!("{verb} was refused with {}: {}", refusal.word, refusal.why))
}

/// One nested call of a verb of mail's that writes or reads the draft: its answer, or the answer of this act while
/// mail's act waits for an ask (this act then runs again, with the same calls). Mail's refusal ends this act in the
/// pack's own word, with mail's in the why.
fn of_mail<Q: Serialize, T: DeserializeOwned>(call: &Call, verb: &Name, args: &Q) -> Result<Result<T, Answer>, Refusal> {
    let frame = ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    match call.core.call_verb(verb, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map(Ok).map_err(|_| refuse(words::MAIL_REFUSED, format!("the answer of {verb} does not read as the form mail publishes"))),
        InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
        InnerCall::DoneNotAtHand(_) => Err(refuse(words::MAIL_REFUSED, format!("{verb} is done and its answer is not at hand"))),
        InnerCall::Refused(refusal) => Err(mail_refused(verb, &refusal)),
    }
}

/// The answer of a nested call, or this act's own answer while it waits.
macro_rules! answered {
    ($asked:expr) => {
        match $asked? {
            Ok(answer) => answer,
            Err(waits) => return Ok(waits),
        }
    };
}

/// `calendar.invite.send`.
pub(crate) fn send(call: &Call, named: InviteArgs, recipients: &[Recipient]) -> Result<Answer, Refusal> {
    let event = load_one(call, EntityId(named.event)).filter(|event| event.place == call.cx.place).ok_or_else(no_such_event)?;
    if event.version != named.version {
        return Err(refuse(words::EVENT_CHANGED, "the event changed since it was read: read it again and name that version"));
    }
    // To and Cc are named in the text as attendees; a Bcc is reached and named nowhere.
    let attendees: Vec<String> = recipients.iter().filter(|recipient| recipient.role != RecipientRole::Bcc).map(|recipient| recipient.address.clone()).collect();
    if attendees.is_empty() {
        return Err(refuse(words::BAD_VALUE, "an invitation names who it goes to, in the frame's recipients"));
    }
    // CAL-I6, a default with its key: no calendar file goes to someone who did not agree. A body is shown nothing
    // that proves an agreement of a recipient (no Grant that names them, no thread of mail's, no booking), so with
    // the key on every recipient is one with none.
    if call.cx.settings.get(&keys::INVITE_REQUIRES_AGREEMENT).and_then(|value| value.as_bool()).unwrap_or(true) {
        return Err(refuse(words::NO_AGREEMENT, "no agreement of the recipients is shown here, and calendar.invite.requires_agreement is on"));
    }
    let (first, last) = event.span();
    // NOT DONE: the invitation's text names instants on the UTC clock; a series and an event in civil time wait.
    if (first, last) == (0, 0) || event.has_series() {
        return Err(refuse(words::BAD_VALUE, "an invitation of a series or of an event in civil time is not rendered by this build"));
    }
    let accounts: Vec<AccountSeen> = answered!(of_mail(call, &mail::ACCOUNT_LIST, &()));
    let organizer = accounts.into_iter().find(|account| account.account == named.mail_account && account.connected).map(|account| account.address).ok_or_else(|| refuse(words::NO_SUCH_ACCOUNT, "no connected mail account with that id is shown here"))?;
    let key = invite_key(event.id, named.mail_account);
    let before: Option<InviteRow> = call.view.get(&key).filter(|row| row.place == call.cx.place).and_then(|row| row.read_in_form().ok());
    let method = if named.cancel { CalendarInviteMethod::Cancel } else { CalendarInviteMethod::Request };
    let zone = event.believed().find_map(|fact| if let Fact::Tz(zone) = fact { Some(zone.clone()) } else { None }).unwrap_or_else(|| "UTC".to_owned());
    let written_at = call.core.memory().read_row(call.view, &event_key(event.id)).map_or(0, |row| row.stamp.when.0 / 1000);
    // One revision's text, a pure function of the event's row and the frame: the same act renders the same bytes.
    let rendered = |sequence: u32| -> Result<(Vec<u8>, [u8; 32]), Refusal> {
        let request = ImipEmitRequest { method, uid: event.uid().to_owned(), sequence, organizer: organizer.clone(), attendees: attendees.clone(), summary: event.body.label.clone(), starts_at_utc: first, ends_at_utc: last.saturating_add(1), tz_label: zone.clone(), dtstamp_utc: written_at };
        let text = emit_imip_ics(&request).map_err(bad_value)?;
        let hash = parsed(&text)?.first().map(|came| came.event.content_hash).ok_or_else(|| refuse(words::TEXT_UNREADABLE, "the text rendered for the invitation does not read back as one event"))?;
        Ok((text, hash))
    };
    // The UID and SEQUENCE law: the first is a REQUEST at 0; the same content again is a replay and moves nothing;
    // anything else is the same UID one SEQUENCE higher.
    let live = before.as_ref().map(|row| PassportHead { last_sequence: row.sequence, content_hash: row.content_hash, present: true });
    let (sequence, text, content_hash) = match &before {
        None => rendered(0).map(|(text, hash)| (0, text, hash))?,
        Some(row) => match rendered(row.sequence)? {
            (text, hash) if hash == row.content_hash => (row.sequence, text, hash),
            _ => rendered(row.sequence.saturating_add(1)).map(|(text, hash)| (row.sequence.saturating_add(1), text, hash))?,
        },
    };
    if classify_invite_revision(method, sequence, live, content_hash).map_err(bad_value)? == InviteRevision::Replay {
        let row = before.expect("a replay has a row before it");
        return done(&InviteOutput { event: event.id.0, sequence: row.sequence, outgoing: row.outgoing }, Batch::new());
    }
    // The draft: its words, then the calendar part written FROM the event's row. The words hold NO word of the
    // event: mail's draft takes no source for its words, so a name of the event there would outlive the event's
    // erase. What the event is called, and when it is, stands in the part alone, which the erase takes.
    let (subject, words_of_the_draft) = if named.cancel { ("Invitation cancelled", "This message takes an invitation back. Its calendar part says which.") } else { ("Invitation", "This message carries an invitation as its calendar part.") };
    let draft = DraftArgs { outgoing: None, account: named.mail_account, recipients: recipients.to_vec(), subject: subject.to_owned(), text: words_of_the_draft.to_owned(), answers: None };
    let drafted: DraftOutput = answered!(of_mail(call, &mail::DRAFT_PUT, &draft));
    let part = CalendarPart { method: if named.cancel { mail::CalendarMethod::Cancel } else { mail::CalendarMethod::Request }, text, written_from: vec![event_key(event.id)] };
    let parts = DraftParts { outgoing: drafted.outgoing, revision: drafted.revision, calendar: Some(part), attachments: Vec::new() };
    let _: DraftOutput = answered!(of_mail(call, &mail::DRAFT_PUT_PARTS, &parts));
    let head: DraftViewHead = answered!(of_mail(call, &mail::DRAFT_READ, &OutgoingRef { outgoing: drafted.outgoing }));
    // Mail's own send, of exactly the revision just read: mail asks its person and binds the send to that
    // revision. Held or done, the invitation is in mail's hands; this act waits on nothing.
    if head.state == OutgoingState::Drafted {
        let approved = SendArgs { outgoing: head.outgoing, version: head.version, draft_version: head.draft_version };
        let frame = ActInput { args: postcard::to_allocvec(&approved).expect("plain data"), recipients: recipients.to_vec(), ..ActInput::default() };
        if let InnerCall::Refused(refusal) = call.core.call_verb(&mail::MESSAGE_SEND, &frame.encode()) {
            return Err(mail_refused(&mail::MESSAGE_SEND, &refusal));
        }
    }
    let row = InviteRow { event: event.id.0, mail_account: named.mail_account, outgoing: drafted.outgoing, sequence, content_hash, cancel: named.cancel, event_version: named.version, asked_at: call.cx.at.0 };
    let batch = put_from_event(call, &kinds::INVITE_STATE, key, event.id, event.place, &row, Batch::new())?;
    done(&InviteOutput { event: event.id.0, sequence, outgoing: drafted.outgoing }, batch)
}
