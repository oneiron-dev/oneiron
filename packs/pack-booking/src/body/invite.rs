//! The invitation: one for each booking, to the booker its event names, from the mail account its page names, sent
//! by `calendar.invite.send` (calendar writes mail's draft from the event and asks mail's own send).
//! REWRITE of the invitation step of `crates/oneiron/src/booking/lifecycle/transition.rs`; the private "who may"
//! (`booking/invite_grant/`) is DROPPED for the Gate. The rules kept: one invitation for each booking and recipient,
//! bound to the event's row and version (calendar's own row of the invitation makes the same one again move
//! nothing); it goes to the booker of that booking and nobody else (BOOK-I9: the event's attendee, read from the
//! event, never from a row of this pack); an outbound send asks unless a row of the Owner's says otherwise (the
//! job's class). NOT here: the page Grant that gives leave to invite (G39), so calendar's agreement Setting decides.

use super::{BookingBody, Call, booking_key, calendar_no_answer, done, encode, entity_key, own_firing};
use crate::calendar;
use crate::calendar_forms::{EventRef, EventSeen, InviteArgs};
use crate::forms::{BookingSeen, BookingState};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use core_pack_api::{ActInput, Answer, InnerCall, Recipient, RecipientRole, armed_about};

impl BookingBody {
    /// The job `booking.invite.send`, armed for one booking at its confirm, its move and its cancel: a REQUEST of
    /// the event as it stands while the booking stands, a CANCEL once it is cancelled. A booking erased since, or a
    /// page that names no mail account now, sends nothing; a CANCEL to a booker no invitation reached sends nothing.
    pub(super) fn invite_send(&self, call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
        own_firing(call.cx)?;
        let key = armed_about(input)?;
        let nothing = || Ok(done(&0u64, Batch::new()));
        let Some(kept) = call.view.get(&key) else { return nothing() };
        let Ok(booking) = kept.read_in_form::<BookingSeen>() else { return nothing() };
        if key != booking_key(booking.booking) {
            return nothing();
        }
        let cancel = booking.state != BookingState::Confirmed;
        let Some(from) = self.page_terms(call, booking.page).and_then(|terms| terms.invite_from) else { return nothing() };
        let place = kept.place;
        let read = ActInput { place: Some(place), args: encode(&EventRef { event: booking.booking }), ..ActInput::default() };
        let seen: EventSeen = match call.core.call_verb(&calendar::READ, &read.encode()) {
            InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| calendar_no_answer("the answer of calendar.read does not read"))?,
            _ => return Err(calendar_no_answer("calendar.read gave no answer about a booked event")),
        };
        let recipients: Vec<Recipient> = seen.attendees.iter().map(|attendee| Recipient { role: RecipientRole::To, address: attendee.who.clone() }).collect();
        let args = InviteArgs { event: booking.booking, version: seen.version, mail_account: from, cancel };
        // The request is made from the event (its version and its attendee), the page (its mail account) and the
        // booking's row (that it stands): all three are named, so a yes after one of them changed sends nothing.
        let frame = ActInput { place: Some(place), args: encode(&args), recipients, binds: vec![entity_key(booking.booking), entity_key(booking.page), key], ..ActInput::default() };
        match call.core.call_verb(&calendar::INVITE_SEND, &frame.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(done(&1u64, Batch::new())),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            // No invitation of this event reached the booker (mail does not say one left): nothing to take back.
            InnerCall::Refused(refusal) if cancel && refusal.word == calendar::NOT_INVITED => nothing(),
            InnerCall::Refused(refusal) => Err(calendar_no_answer(&format!("calendar.invite.send was refused with {}: {}", refusal.word, refusal.why))),
        }
    }
}
