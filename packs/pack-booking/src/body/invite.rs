//! THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS (`INVITATION_OPEN` in the body's root; the need
//! MAIL-RECIPIENT-SOURCE): nothing arms this job, and a firing of it finds nothing and calls nothing. What follows
//! is the invitation's code, kept in the tree for the run that opens it.
//!
//! The invitation: one for each booking, to the booker its row pins, from the mail account its row pins, sent by
//! `calendar.invite.send` (calendar writes mail's draft from the event and asks mail's own send).
//! REWRITE of the invitation step of `crates/oneiron/src/booking/lifecycle/transition.rs` and of the revised
//! REQUEST of `booking/lifecycle/feed_move.rs` 7 to 16; the private "who may" (`booking/invite_grant/`) is DROPPED
//! for the Gate. The rules kept: one invitation for each booking and recipient, bound to the event's row and
//! version (calendar's own row of the invitation makes the same one again move nothing); it goes to the booker of
//! that booking and nobody else (BOOK-I9): the address and the account are PINNED on the booking's row at the
//! confirm, so an attendee added to the event later is mailed nothing, and an edit or an erase of the page neither
//! suppresses the CANCEL nor moves the send to another account; the METHOD is decided when the job runs, from the
//! event as calendar says it then (a cancel said in calendar is a CANCEL although the booking's row still says
//! confirmed); an outbound send asks unless a row of the Owner's says otherwise (the job's class). NOT here: the
//! page Grant that gives leave to invite (G39), so calendar's agreement Setting decides; and the lineage of the
//! draft's recipient (mail's draft takes no source for its recipients: `// NAMES[mail]`, `// NAMES[calendar]`).

use super::{BookingBody, Call, INVITATION_OPEN, booking_key, calendar_no_answer, done, encode, entity_key, own_firing};
use crate::calendar;
use crate::calendar_forms::{EventRef, EventSeen, InviteArgs, StatusSaid};
use crate::forms::{BookingSeen, BookingState};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use core_pack_api::{ActInput, Answer, InnerCall, Recipient, RecipientRole, armed_about};

impl BookingBody {
    /// The job `booking.invite.send`, armed for one booking at its confirm, its move and its cancel, also when a
    /// move or a cancel is heard from calendar: a REQUEST of the event as it stands, a CANCEL once the event or the
    /// booking is cancelled. A booking erased since, or one that pins no mail account, sends nothing; a CANCEL to
    /// a booker no invitation reached sends nothing.
    pub(super) fn invite_send(&self, call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
        own_firing(call.cx)?;
        let nothing = || Ok(done(&0u64, Batch::new()));
        // Closed: no row is read, no verb of calendar's or mail's is called.
        if !INVITATION_OPEN {
            return nothing();
        }
        let key = armed_about(input)?;
        let Some(kept) = call.view.get(&key) else { return nothing() };
        let Ok(booking) = kept.read_in_form::<BookingSeen>() else { return nothing() };
        if key != booking_key(booking.booking) {
            return nothing();
        }
        // The account and the recipient are the booking's own, pinned at its confirm.
        let Some(from) = booking.invite_from.filter(|_| !booking.booker.is_empty()) else { return nothing() };
        let place = kept.place;
        let read = ActInput { place: Some(place), args: encode(&EventRef { event: booking.booking }), ..ActInput::default() };
        let seen: EventSeen = match call.core.call_verb(&calendar::READ, &read.encode()) {
            InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| calendar_no_answer("the answer of calendar.read does not read"))?,
            _ => return Err(calendar_no_answer("calendar.read gave no answer about a booked event")),
        };
        // The method, decided NOW: the event's status as calendar says it at this firing, and the booking's own.
        let cancel = seen.status == StatusSaid::Cancelled || booking.state != BookingState::Confirmed;
        // The one recipient: the booker the booking's row pins. Never the event's attendees of today.
        let recipients = vec![Recipient { role: RecipientRole::To, address: booking.booker.clone() }];
        let args = InviteArgs { event: booking.booking, version: seen.version, mail_account: from, cancel };
        // The request is made from the event (its version and its status) and the booking's row (its recipient, its
        // account, that it stands): both are named, so a yes after one of them changed sends nothing.
        let frame = ActInput { place: Some(place), args: encode(&args), recipients, binds: vec![entity_key(booking.booking), key], ..ActInput::default() };
        match call.core.call_verb(&calendar::INVITE_SEND, &frame.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(done(&1u64, Batch::new())),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            // No invitation of this event reached the booker (mail does not say one left): nothing to take back.
            InnerCall::Refused(refusal) if cancel && refusal.word == calendar::NOT_INVITED => nothing(),
            InnerCall::Refused(refusal) => Err(calendar_no_answer(&format!("calendar.invite.send was refused with {}: {}", refusal.word, refusal.why))),
        }
    }
}
