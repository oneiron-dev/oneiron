//! The **booking** pack: on what terms someone outside the vault may take a host's time, and how those terms are
//! kept. It offers slots, holds one, confirms it as an event of `calendar`, moves it and cancels it. The terms are
//! one row, the event type; the solver, the life of a booking and the deposit rule all read it.
//!
//! THE MONEY PATH IS CLOSED UNTIL G58: a paid event type is refused with `booking.deposit_not_offered` before any
//! operation of the port `booking.payment` is called. The deposit's code stays in the tree, unreached.
//!
//! THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS: no draft is made and no send is armed; a page
//! that names a mail account is refused at its put and its publish, and nothing is sent. The invitation's code
//! stays in the tree, unreached.
//!
//! Every name the pack declares is a constant here. [`declaration`] is the data the core carries it by; [`body`]
//! is the compiled body. `PORTED.md` says which old file each pure module stands for.

pub mod abuse_rules;
mod body;
pub mod calendar_forms;
pub mod civil_time;
pub mod constraint;
pub mod constraint_front;
pub mod conversion_view;
mod declaration;
pub mod deposit_moves;
pub mod deposit_terms;
pub mod emergency_proposals;
pub mod event_type;
pub mod forms;
pub mod hangout_proposal;
pub mod hold_expiry;
pub mod personal_link;
pub mod refusal;
pub mod reminder_plan;
pub mod slot_occurrence;
pub mod snippet_links;
pub mod solver;
pub mod solver_stages;
pub mod span;

#[cfg(test)]
mod tests;

pub use body::BookingBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("booking");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// The terms: hosts and their calendars, hours, lengths, step, buffers, notice, window, caps, routing, deposit
    /// terms. An Entity of Memory's; its document is the terms in JSON ([`crate::event_type::EventType`]).
    pub const EVENT_TYPE: Name = Name::new("booking.event_type");
    /// A page: its display name and the event types it offers. An Entity of Memory's; its document is
    /// [`crate::forms::PageTerms`] in JSON.
    pub const PAGE: Name = Name::new("booking.page");
    /// The published state of one page: whether it is published and the digest of its token. A row of the pack's
    /// own table, keyed `<page stored id>/published`; it goes with the page.
    pub const PAGE_STATE: Name = Name::new("booking.page_state");
    /// A claim on `calendar`'s event: `confirmed` or `cancelled;<visitor|host>`.
    pub const STATUS: Name = Name::new("booking.status");
    /// A claim on `calendar`'s event: the event type's id, 64 lowercase hex.
    pub const EVENT_TYPE_REF: Name = Name::new("booking.event_type_ref");
    /// A claim on `calendar`'s event: the booker's address as said.
    pub const BOOKER: Name = Name::new("booking.booker");
    /// A claim on `calendar`'s event: the page's id, 64 lowercase hex.
    pub const SOURCE_PAGE: Name = Name::new("booking.source_page");
    /// One booking's state for the pack's own reads: the slot, the host, the event type's and the page's ids, the
    /// state, and what its invitation is bound to (the booker's address and the mail account, pinned at the
    /// confirm). Keyed `<event stored id>/booking`; it goes with the event.
    pub const BOOKING: Name = Name::new("booking.booking");
    /// A hold of one slot for one session: the slot, the digest of its token, when it lapses. Keyed
    /// `<page stored id>/hold/<session stored id>`; it goes with the page.
    pub const HOLD: Name = Name::new("booking.hold");
    /// A token's digest and what it opens (cancel, move). Keyed `<event stored id>/token/<what>`.
    pub const TOKEN: Name = Name::new("booking.token");
    /// One deposit: the payment's reference, the terms frozen at checkout, the state. Keyed
    /// `<page stored id>/checkout/<session stored id>` until the confirm, then `<event stored id>/deposit`.
    pub const DEPOSIT: Name = Name::new("booking.deposit");
    /// The pack that fills `booking.payment` for the vault: one row, keyed `filler`.
    pub const PAYMENT_FILLER: Name = Name::new("booking.payment_filler");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The offer of slots: the solver's eight steps over `calendar.busy`.
    pub const SLOTS: Name = Name::new("booking.slots");
    /// The hold of one slot; it lapses.
    pub const HOLD: Name = Name::new("booking.hold");
    /// The confirm of a held slot: the event, the claims, the tokens; one invitation.
    pub const CONFIRM: Name = Name::new("booking.confirm");
    /// The cancel of a booking, by its token or by a host.
    pub const CANCEL: Name = Name::new("booking.cancel");
    /// The move of a booking to another slot: the same event, the revision up.
    pub const RESCHEDULE: Name = Name::new("booking.reschedule");
    /// The state of one booking, for a caller who is shown it.
    pub const BOOKING_READ: Name = Name::new("booking.read");
    /// Write an event type (a new one, or the version after).
    pub const EVENT_TYPE_PUT: Name = Name::new("booking.event_type.put");
    /// Write a page.
    pub const PAGE_PUT: Name = Name::new("booking.page.put");
    /// Publish a page: its token is answered once.
    pub const PAGE_PUBLISH: Name = Name::new("booking.page.publish");
    /// Take a page back: its token opens nothing any more.
    pub const PAGE_UNPUBLISH: Name = Name::new("booking.page.unpublish");
    /// An Owner in person names the pack that fills `booking.payment` for this vault.
    pub const PAYMENT_FILLER_SET: Name = Name::new("booking.payment.filler.set");
    /// Open a checkout for a held slot of an event type with a deposit.
    pub const CHECKOUT_OPEN: Name = Name::new("booking.checkout.open");
    /// The Owner gives a booking's deposit back whole (a capture due is let go; what came in is owed back).
    pub const DEPOSIT_RETURN: Name = Name::new("booking.deposit.return");
}

/// Its jobs, each also a write verb of the same name.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Deletes lapsed holds, at `booking.hold.sweep_every`.
    pub const HOLD_SWEEP: Name = Name::new("booking.hold.sweep");
    /// The entry that hears `calendar`'s changes of an event that carries a booking: a cancel said in calendar, a
    /// new time.
    pub const HEARD: Name = Name::new("booking.heard");
    /// Armed for one checkout at its lease's end: lets an authorisation go that was not confirmed.
    pub const CHECKOUT_EXPIRE: Name = Name::new("booking.checkout.expire");
    /// Does what is owed on a deposit (capture, void, refund) and looks up what is unknown.
    pub const DEPOSIT_SETTLE: Name = Name::new("booking.deposit.settle");
    /// Armed for one booking at its confirm, its move and its cancel, also when either is heard from `calendar`,
    /// where the booking's row pins a mail account: the invitation to the booker the row pins, through
    /// `calendar.invite.send`. Declared only while the invitation is open: not in this version.
    pub const INVITE_SEND: Name = Name::new("booking.invite.send");

}

/// Its kinds of work, each also a write verb of the same name that only the core calls.
pub mod work {
    use core_pack_api::base::register::Name;
    /// States a new booking's facts as claims on `calendar`'s event, one tick after the confirm: the confirm's own
    /// act is not shown the event its inner call just put (`memory.source_not_shown`, the need BOOK-N2).
    pub const FACTS_STATE: Name = Name::new("booking.facts.state");
}

/// The port the payment connector fills, and its six operations. All answer inside the vault: the connector pack
/// declares its own requests that leave it.
pub mod payment {
    use core_pack_api::base::register::Name;
    pub const PORT: Name = Name::new("booking.payment");
    /// Open a payment that authorises an amount: request [`crate::forms::PaymentOpen`], answer `PaymentSeen`.
    pub const OPEN: Name = Name::new("booking.payment.open");
    /// What the payment's state is: request [`crate::forms::PaymentRef`], answer `PaymentSeen`.
    pub const READ: Name = Name::new("booking.payment.read");
    /// Capture what was authorised: request [`crate::forms::PaymentCapture`], answer `PaymentSeen`.
    pub const CAPTURE: Name = Name::new("booking.payment.capture");
    /// Let an authorisation go: request `PaymentRef`, answer `PaymentSeen`.
    pub const VOID: Name = Name::new("booking.payment.void");
    /// Give captured money back: request [`crate::forms::PaymentRefund`], answer `PaymentSeen`.
    pub const REFUND: Name = Name::new("booking.payment.refund");
    /// Every refund the far side knows of one payment: request `PaymentRef`, answer `RefundsFound`.
    pub const FIND_REFUNDS: Name = Name::new("booking.payment.find_refunds");
}

/// What the pack calls and reads of `calendar` (its published names).
/// The verbs of `mail` (landed: names copied from its crate) that `calendar.invite.send` calls inside the
/// invitation's act: every holder on the way of a nested call holds the called verb's power.
pub mod mail {
    use core_pack_api::base::register::Name;
    pub const ACCOUNT_LIST: Name = Name::new("mail.account.list");
    pub const DRAFT_PUT: Name = Name::new("mail.draft.put");
    pub const DRAFT_PUT_PARTS: Name = Name::new("mail.draft.put_parts");
    pub const DRAFT_READ: Name = Name::new("mail.draft.read");
    pub const DRAFT_DISCARD: Name = Name::new("mail.draft.discard");
    pub const MESSAGE_SEND: Name = Name::new("mail.message.send");
    /// The six, as the pack's Grant names them while the invitation is open (it asks none of them in this version).
    pub const CALLED_BY_THE_INVITATION: [Name; 6] = [ACCOUNT_LIST, DRAFT_PUT, DRAFT_PUT_PARTS, DRAFT_READ, DRAFT_DISCARD, MESSAGE_SEND];
}

pub mod calendar {
    use core_pack_api::base::register::Name;
    /// The event: an Entity of Memory's.
    pub const EVENT: Name = Name::new("calendar.event");
    /// `calendar.busy`: in `BusyQuery`, out `Busy`.
    pub const BUSY: Name = Name::new("calendar.busy");
    /// `calendar.event.put`: in `EventPut`, out `EventPutOutput`.
    pub const EVENT_PUT: Name = Name::new("calendar.event.put");
    /// `calendar.event.cancel`: in `EventRef`, out `EventPutOutput`.
    pub const EVENT_CANCEL: Name = Name::new("calendar.event.cancel");
    /// `calendar.invite.send`: in `InviteArgs`, the recipients in the frame; out `InviteOutput`.
    pub const INVITE_SEND: Name = Name::new("calendar.invite.send");
    /// The word `calendar.invite.send` refuses a CANCEL with when mail says no invitation to the recipient left.
    pub const NOT_INVITED: Name = Name::new("calendar.not_invited");
    /// `calendar.read`: in `EventRef`, out `EventSeen`.
    pub const READ: Name = Name::new("calendar.read");
    /// Heard: `<confirmed|cancelled>;<basis>;<UNIX seconds>`, a claim on the event.
    pub const STATUS: Name = Name::new("calendar.status");
    /// Heard: the wall time as said, a claim on the event.
    pub const WALL_TIME: Name = Name::new("calendar.wall_time");
}

/// Its Setting keys, each with today's number from the old code.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// On, a booking may be moved after its start.
    pub const RESCHEDULE_AFTER_START: Name = Name::new("booking.reschedule.after_start");
    /// Seconds a hold lasts (old `HOLD_TTL_SECS`, 300; today's maximum of 300 is not carried).
    pub const HOLD_TTL_SECS: Name = Name::new("booking.hold.ttl_secs");
    /// The sweep's cadence: a trigger, once an hour by default.
    pub const HOLD_SWEEP_EVERY: Name = Name::new("booking.hold.sweep_every");
    /// Seconds a checkout's lease lasts, and the longest lease.
    pub const CHECKOUT_TTL_SECS: Name = Name::new("booking.checkout.ttl_secs");
    pub const CHECKOUT_MAX_SECS: Name = Name::new("booking.checkout.max_secs");
    /// NOT DECLARED in this version (the port has no member that tells a test key from a live one). RISKY. Off: an
    /// event type with a deposit is published only against a test key. `// CHOICE[BOOK-Q1]`
    pub const DEPOSIT_LIVE_MONEY: Name = Name::new("booking.deposit.live_money");
    /// The settle job's cadence: a trigger, once a minute by default.
    pub const DEPOSIT_SETTLE_EVERY: Name = Name::new("booking.deposit.settle_every");
    /// Seconds before a move of money that could not be proved is tried again by the lease's own job.
    pub const DEPOSIT_RETRY_SECS: Name = Name::new("booking.deposit.retry_secs");
    /// The slots one page of `booking.slots` answers (today's fixed prefix of 128).
    pub const PUBLIC_SLOTS_PAGE_SIZE: Name = Name::new("booking.public.slots_page_size");
    /// The most lengths an event type offers (old `MAX_ALLOWED_DURATIONS`, 8).
    pub const EVENT_TYPE_MAX_LENGTHS: Name = Name::new("booking.event_type.max_lengths");
    /// How far around a taken slot other slots are looked for (86,400 seconds).
    pub const CONFIRM_ALTERNATIVES_PAD_SECS: Name = Name::new("booking.confirm.alternatives_pad_secs");
    /// NOT DECLARED in this version, with the next: the longest name of a booker, in characters (old 120).
    pub const LINK_NAME_MAX_CHARS: Name = Name::new("booking.link.name_max_chars");
    /// The conversion policy of the public page, today's values: visible slots 5.
    pub const PUBLIC_VISIBLE_SLOTS: Name = Name::new("booking.public.visible_slots");
}

/// The effects its writes reach.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("booking.rows");
    /// Guarded: the invitation's job hands a booking's invitation (a REQUEST or a CANCEL) to `calendar.invite.send`.
    pub const SENT_OUTSIDE: Name = Name::new("booking.sent_outside");
    /// A confirm, a move, a cancel or a heard change of calendar's ARMS the invitation's job for a booking. Not
    /// guarded: the armed job is the send, and it asks at its own firing. This effect and the send outside are
    /// declared only while the invitation is open: not in this version.
    pub const INVITATION_ARMED: Name = Name::new("booking.invitation_armed");
    /// Guarded: money moved through the port (an authorisation opened or let go, a capture, a refund).
    pub const PAYMENT: Name = Name::new("booking.payment_moved");
    /// Guarded: derived offers shown to anyone who holds the page's token.
    pub const SHOWN_TO_PUBLIC: Name = Name::new("booking.shown_to_public");
}

/// The words its receipts end in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const HELD: Name = Name::new("booking.held");
    pub const CONFIRMED: Name = Name::new("booking.confirmed");
    pub const MOVED: Name = Name::new("booking.moved");
    pub const CANCELLED: Name = Name::new("booking.cancelled");
    /// The slot was taken between the offer and the press: nothing is written, other slots are answered.
    pub const TAKEN: Name = Name::new("booking.taken");
    pub const ALL: &[Name] = &[HELD, CONFIRMED, MOVED, CANCELLED, TAKEN];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The page is not published, not shown to the caller, or its token does not prove it.
    pub const PAGE_GONE: Name = Name::new("booking.page_gone");
    /// The slot is not offered any more (another hold or booking has it).
    pub const SLOT_TAKEN: Name = Name::new("booking.slot_taken");
    /// The hold is not there, lapsed, or is another session's.
    pub const HOLD_GONE: Name = Name::new("booking.hold_gone");
    /// No booking with that id is shown to the caller, or the token does not open it.
    pub const NO_SUCH_BOOKING: Name = Name::new("booking.no_such_booking");
    /// The event type breaks one of its rules (the old `InvalidConfig`), or is not there.
    pub const INVALID_EVENT_TYPE: Name = Name::new("booking.invalid_event_type");
    /// The visitor's request breaks a rule: its window, its zone, its slot (the old `InvalidConstraint`).
    pub const INVALID_REQUEST: Name = Name::new("booking.invalid_request");
    /// The input does not read as the verb's form, or a list in it is longer than its ceiling.
    pub const INPUT_UNREADABLE: Name = Name::new("booking.input_unreadable");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("booking.no_such_entry");
    /// A zone other than UTC: zone rules are `calendar`'s alone until the contract shows civil time (BOOK-N1).
    pub const ZONE_NOT_SERVED: Name = Name::new("booking.zone_not_served");
    /// `calendar` gave no answer (the call was refused, or its answer does not read).
    pub const CALENDAR_NO_ANSWER: Name = Name::new("booking.calendar_no_answer");
    /// The booking is cancelled already, or started already and `booking.reschedule.after_start` is off, or a host
    /// it is bound to left its event type, or its event was made a series in `calendar` (a press then neither moves
    /// nor cancels it: `booking.cancel` answers this word as well).
    pub const NOT_MOVABLE: Name = Name::new("booking.not_movable");
    /// The event type asks a deposit and no pack fills `booking.payment` in this vault, or the payment is not
    /// authorised: `booking.payment.filler.set`, then `booking.checkout.open`.
    pub const DEPOSIT_NOT_PAID: Name = Name::new("booking.deposit_not_paid");
    /// What the far side holds of the payment is not at hand, or it does not say the money came in: the Owner's
    /// return reckons nothing from the row alone (asked again when the far side answers).
    pub const PAYMENT_UNKNOWN: Name = Name::new("booking.payment_unknown");
    /// NOT DECLARED in this version: more would go back than came in.
    pub const REFUND_OVER_PAID: Name = Name::new("booking.refund_over_paid");
    /// A job's verb called by anyone but the pack's own firing.
    pub const JOB_ONLY: Name = Name::new("booking.job_only");
    /// THE MONEY PATH IS CLOSED UNTIL G58: an event type that asks a price or a deposit is not offered. A page that
    /// offers one is refused at its put and at its publish, a press on one is refused, and the checkout, the
    /// Owner's return and the naming of a payment filler answer this word, before any operation of
    /// `booking.payment` is called.
    pub const DEPOSIT_NOT_OFFERED: Name = Name::new("booking.deposit_not_offered");
    /// THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS: no invitation is offered for a booking.
    /// A page that names a mail account to invite from is refused with it at its put and at its publish, before
    /// anything is written: the name is not kept, and nothing is sent.
    pub const INVITATION_NOT_OFFERED: Name = Name::new("booking.invitation_not_offered");
    pub const ALL: &[Name] = &[
        PAGE_GONE,
        SLOT_TAKEN,
        HOLD_GONE,
        NO_SUCH_BOOKING,
        INVALID_EVENT_TYPE,
        INVALID_REQUEST,
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        ZONE_NOT_SERVED,
        CALENDAR_NO_ANSWER,
        NOT_MOVABLE,
        DEPOSIT_NOT_PAID,
        PAYMENT_UNKNOWN,
        JOB_ONLY,
        DEPOSIT_NOT_OFFERED,
        INVITATION_NOT_OFFERED,
    ];
}

/// The purposes its fingerprints are made under.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// The digest of a token (the page's, a cancel's, a move's): the row keeps the digest, never the token.
    pub const TOKEN: Purpose = Purpose::new("booking.token");
    /// The origin of an event type's and a page's Entity: who named it and by what key.
    pub const ORIGIN: Purpose = Purpose::new("booking.origin");
    /// A hold's id, a payment's reference, a session's digest.
    pub const REF: Purpose = Purpose::new("booking.ref");
    pub const ALL: &[Purpose] = &[TOKEN, ORIGIN, REF];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> BookingBody {
    BookingBody::new()
}
