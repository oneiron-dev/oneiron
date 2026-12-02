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
//! - no calendar file goes to someone who did not agree (CAL-I6) while the Setting stands at its default;
//! - an invitation is bound to its EXACT envelope and to the event's version: another recipient or another
//!   version is another invitation with its own draft, never a replay. The row says what was HANDED TO MAIL,
//!   never what was delivered (mail's outcome is not heard here): the same invitation approved again while mail
//!   holds its draft unsent asks mail's send again, and one mail knows as failed or set aside gets a new draft;
//! - a CANCEL goes only to a recipient an invitation of this event was handed to mail for (old
//!   `invite/hygiene.rs`: "a cancellation may only reach someone the invite already bound"), whatever the
//!   agreement Setting says; the row keeps a mark of each invited address, written from the event;
//! - a newer invitation RETIRES the older draft that has not left before its own is opened (mail's own
//!   `mail.draft.discard`: mail's send refuses a draft set aside since, also one held for its ask).
//! Not carried: the old outbound ledger and its frozen payload (mail's draft and its bound send stand for them),
//! the booking page's grant (a booking pack's).

use super::event::{address_mark, address_of, event_key, load_one, no_such_event};
use super::import::{parsed, put_from_event};
use super::{Call, bad_value, done, refuse};
use crate::claim_text::Fact;
use crate::forms::mail::{self, AccountSeen, CalendarPart, DraftArgs, DraftOutput, DraftParts, DraftViewHead, OutgoingRef, OutgoingState, SendArgs};
use crate::forms::{InviteArgs, InviteOutput, InviteRow};
use crate::ics::{CalendarInviteMethod, ImipEmitRequest, emit_imip_ics};
use crate::passport_decision::{InviteRevision, PassportHead, classify_invite_revision};
use crate::{keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, RecordId, record_key};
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
/// `binds`: every row whose content goes into the request (the contract's `ActInput::binds`): where mail's act is
/// held for an ask, the ask freezes those rows, and a yes after one of them changed runs nothing.
fn of_mail<Q: Serialize, T: DeserializeOwned>(call: &Call, verb: &Name, args: &Q, binds: Vec<RowKey>) -> Result<Result<T, Answer>, Refusal> {
    let frame = ActInput { args: postcard::to_allocvec(args).expect("plain data"), binds, ..ActInput::default() };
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
    // Each recipient's address as it is compared: no scheme, no space around it, in lower case.
    let normal = |recipient: &Recipient| address_of(&recipient.address).unwrap_or(recipient.address.trim()).to_ascii_lowercase();
    let key = invite_key(event.id, named.mail_account);
    let before: Option<InviteRow> = call.view.get(&key).filter(|row| row.place == call.cx.place).and_then(|row| row.read_in_form().ok());
    // What mail holds of the invitation before: its outgoing message as mail reads it, read once for every
    // invitation after the first. The same invitation again is told by it, a newer one retires it, and its state
    // says whether its send left. One that mail does not show to this act (refused, not at hand) cannot be
    // retired: the invitation is refused and nothing is written, so no newer draft ever stands beside an older
    // send that could still be approved.
    let standing: Option<DraftViewHead> = match &before {
        Some(row) => Some(answered!(of_mail(call, &mail::DRAFT_READ, &OutgoingRef { outgoing: row.outgoing }, Vec::new()).map_err(|refusal| refuse(words::MAIL_REFUSED, format!("the invitation before cannot be read at mail, so it cannot be retired and no newer one is opened: {}", refusal.why))))),
        None => None,
    };
    // Who a REQUEST of this event was SENT for: the marks before, and the recipients of the invitation before
    // whose send mail held then (`handed`), once MAIL says it admitted that send. A send that was declined,
    // dropped or set aside marks nobody.
    let mut invited = before.as_ref().map_or(Vec::new(), |row| row.invited.clone());
    if standing.is_some_and(|head| matches!(head.state, OutgoingState::Sending | OutgoingState::Sent | OutgoingState::NotConfirmed)) {
        invited.extend(before.iter().flat_map(|row| row.handed.iter().copied()));
    }
    // A cancel goes only to a recipient an invitation of this event was sent for. No Setting widens it.
    if named.cancel && !recipients.iter().all(|recipient| invited.contains(&address_mark(&normal(recipient)))) {
        return Err(refuse(words::NOT_INVITED, "a cancel goes only to a recipient an invitation of this event was sent for: mail says of no send to this one that it left"));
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
    let accounts: Vec<AccountSeen> = answered!(of_mail(call, &mail::ACCOUNT_LIST, &(), Vec::new()));
    let organizer = accounts.into_iter().find(|account| account.account == named.mail_account && account.connected).map(|account| account.address).ok_or_else(|| refuse(words::NO_SUCH_ACCOUNT, "no connected mail account with that id is shown here"))?;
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
    // The exact envelope: every recipient's role and address, normalized, in one order.
    let mut reached: Vec<(RecipientRole, String)> = recipients.iter().map(|recipient| (recipient.role, normal(recipient))).collect();
    reached.sort();
    reached.dedup();
    let envelope = Id::of(purposes::ENVELOPE, &[&postcard::to_allocvec(&reached).expect("plain data")]);
    let same_text = classify_invite_revision(method, sequence, live, content_hash).map_err(bad_value)? == InviteRevision::Replay;
    if let (Some(row), Some(head)) = (before.as_ref(), standing) {
        // The same invitation: the same text, the same envelope, the same version of the event.
        if same_text && row.cancel == named.cancel && row.envelope == Some(envelope) && row.event_version == named.version {
            match head.state {
                // Mail holds the draft unsent: its send waits for its person, or was refused or dropped; this pack
                // is not told which. This approval asks mail's send of that same draft again; no row moves.
                OutgoingState::Drafted => {
                    send_by_mail(call, &head, recipients, event.id)?;
                    return done(&InviteOutput { event: event.id.0, sequence: row.sequence, outgoing: row.outgoing }, Batch::new());
                }
                // In mail's hands, or left: a replay moves nothing.
                OutgoingState::Sending | OutgoingState::Sent | OutgoingState::NotConfirmed => return done(&InviteOutput { event: event.id.0, sequence: row.sequence, outgoing: row.outgoing }, Batch::new()),
                // Mail knows it did not leave: this approval opens a new draft of the same text.
                OutgoingState::Failed | OutgoingState::Discarded => {}
            }
        }
    }
    // The invitation before is replaced: its draft, where it has not left, is retired BEFORE the next is opened,
    // so that a later yes to its held send sends nothing.
    if let (Some(row), Some(head)) = (&before, standing) {
        if head.state == OutgoingState::Drafted {
            // The draft it names is the one this pack's own row of the invitation names: that row is named.
            let _: DraftOutput = answered!(of_mail(call, &mail::DRAFT_DISCARD, &OutgoingRef { outgoing: row.outgoing }, vec![key.clone()]));
        }
    }
    // The draft: its words, then the calendar part written FROM the event's row. The words hold NO word of the
    // event: mail's draft takes no source for its words, so a name of the event there would outlive the event's
    // erase. What the event is called, and when it is, stands in the part alone, which the erase takes.
    let (subject, words_of_the_draft) = if named.cancel { ("Invitation cancelled", "This message takes an invitation back. Its calendar part says which.") } else { ("Invitation", "This message carries an invitation as its calendar part.") };
    let draft = DraftArgs { outgoing: None, account: named.mail_account, recipients: recipients.to_vec(), subject: subject.to_owned(), text: words_of_the_draft.to_owned(), answers: None };
    // The draft's words and its recipients are the caller's own and the pack's fixed words: no row's content.
    let drafted: DraftOutput = answered!(of_mail(call, &mail::DRAFT_PUT, &draft, Vec::new()));
    let part = CalendarPart { method: if named.cancel { mail::CalendarMethod::Cancel } else { mail::CalendarMethod::Request }, text, written_from: vec![event_key(event.id)] };
    let parts = DraftParts { outgoing: drafted.outgoing, revision: drafted.revision, calendar: Some(part), attachments: Vec::new() };
    // The part is the event's text: the event's row is named.
    let _: DraftOutput = answered!(of_mail(call, &mail::DRAFT_PUT_PARTS, &parts, vec![event_key(event.id)]));
    let head: DraftViewHead = answered!(of_mail(call, &mail::DRAFT_READ, &OutgoingRef { outgoing: drafted.outgoing }, Vec::new()));
    // Mail's own send, of exactly the revision just read: mail asks its person and binds the send to that
    // revision. Held or done, the invitation is in mail's hands; this act waits on nothing.
    let sent = head.state == OutgoingState::Drafted && send_by_mail(call, &head, recipients, event.id)?;
    // The marks of a REQUEST's recipients: invited where mail's send answered done in this act; where it is held,
    // handed only, until mail says that send left. A cancel hands no invitation to anyone.
    let these: Vec<Id> = reached.iter().filter(|_| !named.cancel).map(|(_, address)| address_mark(address)).collect();
    let handed = if sent { Vec::new() } else { these.clone() };
    invited.extend(these.into_iter().filter(|_| sent));
    invited.sort();
    invited.dedup();
    let row = InviteRow { event: event.id.0, mail_account: named.mail_account, outgoing: drafted.outgoing, sequence, content_hash, cancel: named.cancel, event_version: named.version, asked_at: call.cx.at.0, envelope: Some(envelope), invited, handed };
    let batch = put_from_event(call, &kinds::INVITE_STATE, key, event.id, event.place, &row, Batch::new())?;
    done(&InviteOutput { event: event.id.0, sequence, outgoing: drafted.outgoing }, batch)
}

/// Mail's own send of exactly the revision of the draft that `head` names, to the frame's recipients. Held or done,
/// the invitation is handed to mail; mail's refusal ends this act in the pack's word. The call NAMES the rows its
/// request is made from (`ActInput::binds`): the draft's record, which mail's send binds its request to, and the
/// EVENT'S row, whose text the draft's calendar part is. Mail's ask freezes both: a yes after the event changed
/// runs nothing, and a yes while both stand covers mail's bound request with no second ask.
/// `true`: mail's send answered done in this act; `false`: it is held for its ask.
fn send_by_mail(call: &Call, head: &DraftViewHead, recipients: &[Recipient], event: EntityId) -> Result<bool, Refusal> {
    let approved = SendArgs { outgoing: head.outgoing, version: head.version, draft_version: head.draft_version };
    let binds = vec![record_key(RecordId(head.draft)), event_key(event)];
    let frame = ActInput { args: postcard::to_allocvec(&approved).expect("plain data"), recipients: recipients.to_vec(), binds, ..ActInput::default() };
    match call.core.call_verb(&mail::MESSAGE_SEND, &frame.encode()) {
        InnerCall::Refused(refusal) => Err(mail_refused(&mail::MESSAGE_SEND, &refusal)),
        InnerCall::Held(_) => Ok(false),
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(true),
    }
}
