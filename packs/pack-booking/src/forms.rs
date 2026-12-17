//! The pack's forms: every verb's input and output and the forms of the port `booking.payment` (postcard, inside
//! the core's frame, fields in the order written; an enum's variants are numbered in the order written, from 0),
//! and the rows of its own tables (the stored form by name).
//!
//! A visitor's read has no field of an event (old `booking/public_lens.rs`, BOOK-I7): a slot is two instants.

use crate::calendar_forms::WallClock;
use crate::deposit_terms::DepositTerms;
use crate::event_type::EventType;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration lists them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SLOTS_QUERY: Name = Name::new("booking.form.slots_query");
    pub const SLOTS_SHOWN: Name = Name::new("booking.form.slots_shown");
    pub const HOLD_ASK: Name = Name::new("booking.form.hold_ask");
    pub const HELD: Name = Name::new("booking.form.held");
    pub const CONFIRM_ASK: Name = Name::new("booking.form.confirm_ask");
    pub const CONFIRMED: Name = Name::new("booking.form.confirmed");
    pub const CANCEL_ASK: Name = Name::new("booking.form.cancel_ask");
    pub const CANCELLED: Name = Name::new("booking.form.cancelled");
    pub const MOVE_ASK: Name = Name::new("booking.form.move_ask");
    pub const MOVED: Name = Name::new("booking.form.moved");
    pub const BOOKING_REF: Name = Name::new("booking.form.booking_ref");
    pub const BOOKING_SEEN: Name = Name::new("booking.form.booking_seen");
    pub const EVENT_TYPE_PUT: Name = Name::new("booking.form.event_type_put");
    pub const EVENT_TYPE_STORED: Name = Name::new("booking.form.event_type_stored");
    pub const PAGE_PUT: Name = Name::new("booking.form.page_put");
    pub const PAGE_REF: Name = Name::new("booking.form.page_ref");
    pub const PAGE_STORED: Name = Name::new("booking.form.page_stored");
    pub const PUBLISHED: Name = Name::new("booking.form.published");
    pub const FILLER: Name = Name::new("booking.form.payment_filler");
    pub const CHECKOUT_ASK: Name = Name::new("booking.form.checkout_ask");
    pub const CHECKOUT_OPENED: Name = Name::new("booking.form.checkout_opened");
    pub const PAYMENT_OPEN: Name = Name::new("booking.form.payment_open");
    pub const PAYMENT_REF: Name = Name::new("booking.form.payment_ref");
    pub const PAYMENT_CAPTURE: Name = Name::new("booking.form.payment_capture");
    pub const PAYMENT_REFUND: Name = Name::new("booking.form.payment_refund");
    pub const PAYMENT_SEEN: Name = Name::new("booking.form.payment_seen");
    pub const REFUNDS_FOUND: Name = Name::new("booking.form.refunds_found");
    pub const DEPOSIT_RETURN_ASK: Name = Name::new("booking.form.deposit_return_ask");
    pub const DEPOSIT_RETURNED: Name = Name::new("booking.form.deposit_returned");
    /// The input of a job's firing and of the entry that hears: the core's frame.
    pub const CORE_FRAME: Name = Name::new("booking.form.core_frame");
    /// The output of a job and of the entry that hears: how many rows it changed.
    pub const COUNT: Name = Name::new("booking.form.count");
}

// ---------------------------------------------------------------------------------------------
// The visitor's verbs
// ---------------------------------------------------------------------------------------------

/// `booking.slots` (read): the offer of slots of one event type of one published page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotsQuery {
    /// The page's id ([`PageStored::page`]).
    pub page: Id,
    /// The page's token, as `booking.page.publish` answered it once.
    pub page_token: String,
    /// The event type's id; one the page offers.
    pub event_type: Id,
    /// The window asked, UNIX seconds, both ends inside.
    pub from_utc: u64,
    pub to_utc: u64,
    /// The visitor's zone (IANA): caps count by its days and weeks.
    pub visitor_zone: String,
    /// One of the event type's lengths; `None`: its default length.
    pub duration_min: Option<u16>,
    /// The page's cursor ([`SlotsShown::next`]); `None`: from the start.
    pub cursor: Option<u32>,
}

/// One slot: two instants and whether it lies in a host's preferred hours. No field of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotShown {
    pub start_utc: u64,
    /// The first second after the slot.
    pub end_utc: u64,
    pub preferred: bool,
}

/// Which cap filled a day or a week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapShown {
    Daily,
    Weekly,
}

/// A day of the visitor's zone that a cap filled: the day's number since 1970-01-01 on the visitor's wall, and
/// the cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullDayShown {
    pub day: i64,
    pub cap: CapShown,
}

/// The answer of `booking.slots`: at most `booking.public.slots_page_size` slots in the solver's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotsShown {
    pub slots: Vec<SlotShown>,
    pub full_days: Vec<FullDayShown>,
    /// The slots come from the event type's flex windows.
    pub flex_used: bool,
    /// The cursor of the next page; `None`: this was the last.
    pub next: Option<u32>,
}

/// `booking.hold` (write): hold one offered slot for one session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldAsk {
    pub page: Id,
    pub page_token: String,
    pub event_type: Id,
    pub start_utc: u64,
    /// The first second after the slot.
    pub end_utc: u64,
    pub visitor_zone: String,
    /// The session's digest: the caller makes it; a second hold of the same session on the page replaces the
    /// first.
    pub session: Id,
}

/// The answer of `booking.hold`. The hold's token is answered once; the row keeps its digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub hold_token: String,
    pub expires_at: u64,
}

/// `booking.confirm` (write): confirm the session's held slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmAsk {
    pub page: Id,
    pub page_token: String,
    pub hold_token: String,
    pub session: Id,
    /// The booker's address as said: it becomes the event's attendee and the claim `booking.booker`.
    pub booker: String,
    /// The held slot's first second and the first second after it ON THE UTC WALL, as the caller's page says
    /// them. `calendar` takes an event's time as a wall time and this pack does no civil-date arithmetic
    /// (BOOK-N1): the pack reads the event back and takes it only when calendar says its span is the held slot.
    pub start_wall: WallClock,
    pub end_wall: WallClock,
}

/// How a confirm or a move ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PressOutcome {
    /// Written: the event stands at this slot.
    Done,
    /// The slot was taken since the hold: nothing was written; `alternatives` holds other slots.
    Taken,
}

/// The answer of `booking.confirm`. The two tokens are answered ONCE, to the one who pressed; the rows keep
/// their digests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirmed {
    pub outcome: PressOutcome,
    /// `calendar`'s event; `None` when taken.
    pub booking: Option<Id>,
    pub revision: u32,
    pub cancel_token: Option<String>,
    pub move_token: Option<String>,
    pub alternatives: Vec<SlotShown>,
}

/// `booking.cancel` (write): by the booking's cancel token, or by an Owner in person with no token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelAsk {
    pub booking: Id,
    pub token: Option<String>,
}

/// The answer of `booking.cancel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cancelled {
    pub booking: Id,
    pub revision: u32,
    /// What is owed back of a deposit, in the currency's minor unit; 0 with no deposit.
    pub refund_owed_minor: u64,
}

/// `booking.reschedule` (write): by the booking's move token, or by an Owner in person with no token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveAsk {
    pub booking: Id,
    pub token: Option<String>,
    pub start_utc: u64,
    pub end_utc: u64,
    pub visitor_zone: String,
    /// The new slot on the UTC wall, as in [`ConfirmAsk`].
    pub start_wall: WallClock,
    pub end_wall: WallClock,
}

/// The answer of `booking.reschedule`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub outcome: PressOutcome,
    pub booking: Id,
    pub revision: u32,
    pub alternatives: Vec<SlotShown>,
}

/// One booking, by `calendar`'s event id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingRef {
    pub booking: Id,
}

/// A booking's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookingState {
    Confirmed,
    CancelledByVisitor,
    CancelledByHost,
}

/// The answer of `booking.read`: ids, states and moments, and no word and no address. Its ten fields are the first
/// ten of [`BookingSeen`], in its order, so a reader that spells those ten reads it; the booker's address and the
/// mail account the row pins are not answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingShown {
    pub booking: Id,
    pub page: Id,
    pub event_type: Id,
    pub start_utc: u64,
    pub end_utc: u64,
    pub state: BookingState,
    /// `calendar`'s revision of the event when the pack last wrote it.
    pub revision: u32,
    /// The hosts bound to the slot: the digest of each host's key in the event type (no name in the row).
    pub hosts: Vec<Id>,
    pub confirmed_at: u64,
    /// The place the booking stands at: the page's.
    pub place: Place,
}

impl BookingShown {
    /// What `booking.read` answers of a booking's row.
    pub fn of(row: &BookingSeen) -> Self {
        Self { booking: row.booking, page: row.page, event_type: row.event_type, start_utc: row.start_utc, end_utc: row.end_utc, state: row.state, revision: row.revision, hosts: row.hosts.clone(), confirmed_at: row.confirmed_at, place: row.place }
    }
}

/// The body of a `booking.booking` row, read by the pack alone: what [`BookingShown`] answers, and the one address
/// and the one mail account the booking's invitation is pinned to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingSeen {
    pub booking: Id,
    pub page: Id,
    pub event_type: Id,
    pub start_utc: u64,
    pub end_utc: u64,
    pub state: BookingState,
    /// `calendar`'s revision of the event when the pack last wrote it.
    pub revision: u32,
    /// The hosts bound to the slot: the digest of each host's key in the event type (no name in the row).
    pub hosts: Vec<Id>,
    pub confirmed_at: u64,
    /// The place the booking stands at: the page's.
    pub place: Place,
    /// The booker's address as said at the confirm: the ONE recipient of this booking's invitation, pinned here.
    /// The invitation's job mails this address and no other, whoever the event's attendees are by then. The row
    /// goes with the event's erase. No verb answers it: `booking.read` answers [`BookingShown`].
    #[serde(default)]
    pub booker: String,
    /// The mail account (mail's id) the invitation leaves from, pinned at the confirm from the page's terms; none:
    /// no invitation is sent for this booking. A later edit or erase of the page changes nothing here.
    #[serde(default)]
    pub invite_from: Option<Id>,
}

// ---------------------------------------------------------------------------------------------
// The owner's verbs
// ---------------------------------------------------------------------------------------------

/// `booking.event_type.put` (write): the terms, whole. The same `terms.key` at the same place is the same row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventTypePut {
    pub terms: EventType,
}

/// The answer of `booking.event_type.put`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventTypeStored {
    pub event_type: Id,
    pub created: bool,
}

/// What a page says: its key, its display name and the event types it offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageTerms {
    /// The page's key, of the owner's choosing; the same key at the same place is the same page.
    pub key: String,
    pub display_name: String,
    pub event_types: Vec<Id>,
    /// The mail account (mail's id) the booking's invitation leaves from; none: no invitation is sent. While the
    /// invitation is closed a page that names one is refused (`booking.invitation_not_offered`).
    #[serde(default)]
    pub invite_from: Option<Id>,
}

/// `booking.page.put` (write).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PagePut {
    pub terms: PageTerms,
}

/// One page, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRef {
    pub page: Id,
}

/// The answer of `booking.page.put` and `booking.page.unpublish`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageStored {
    pub page: Id,
    pub published: bool,
}

/// The answer of `booking.page.publish`: the page's token, answered once (`bkp_` and 32 lowercase hex); the row
/// keeps its digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Published {
    pub page: Id,
    pub page_token: String,
}

/// `booking.payment.filler.set`: the pack that fills `booking.payment` for this vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filler {
    pub pack: Name,
}

/// `booking.checkout.open` (write): open the payment of a held slot's deposit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutAsk {
    pub page: Id,
    pub page_token: String,
    pub hold_token: String,
    pub session: Id,
}

/// `booking.deposit.return` (write): the Owner gives a booking's deposit back whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepositReturnAsk {
    /// The booking: its event's id.
    pub booking: Id,
}

/// The answer of `booking.deposit.return`: what the return changed, and where the deposit stands now. The money
/// moves in the settle job, each move looked up at the far side first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepositReturned {
    pub booking: Id,
    pub moved: crate::deposit_moves::OwnerReturn,
    pub state: crate::deposit_moves::DepositState,
}

/// The answer of `booking.checkout.open`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutOpened {
    /// The payment's reference: the far side finds the payment by it again.
    pub reference: Id,
    pub amount_minor: u64,
    pub currency: String,
    /// The lease's end: the hold lasts until then, and an authorisation not confirmed by then is voided.
    pub expires_at: u64,
    pub state: PaymentState,
}

// ---------------------------------------------------------------------------------------------
// The port `booking.payment`
// ---------------------------------------------------------------------------------------------

/// `booking.payment.open`: open a payment that authorises `amount_minor`. `reference` is the key the far side
/// finds the payment by again (its idempotency key): the same reference opens nothing twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentOpen {
    pub reference: Id,
    pub amount_minor: u64,
    /// ISO 4217, three lowercase letters.
    pub currency: String,
    /// The authorisation is let go at this moment unless captured.
    pub expires_at: u64,
}

/// `booking.payment.read`, `.void`, `.find_refunds`: one payment by its reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentRef {
    pub reference: Id,
}

/// `booking.payment.capture`: capture exactly this amount of what was authorised.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentCapture {
    pub reference: Id,
    pub amount_minor: u64,
    pub currency: String,
}

/// `booking.payment.refund`: give back `amount_minor`. `refund` is the refund's own key: the same key refunds
/// nothing twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentRefund {
    pub reference: Id,
    pub refund: Id,
    pub amount_minor: u64,
    pub currency: String,
}

/// A payment's state at the far side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaymentState {
    /// The far side knows no payment under this reference.
    NotThere,
    /// Opened: the visitor has not authorised it yet.
    Open,
    /// The amount is authorised (held on the visitor's side), not captured.
    Authorised,
    Captured,
    /// The authorisation was let go, or lapsed.
    Voided,
    /// The far side refused the payment.
    Failed,
    /// The filler cannot tell (the far side did not answer, or answered what it cannot read): look up again.
    Unknown,
}

/// The answer of every operation but `find_refunds`: what the far side says of the payment NOW.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentSeen {
    pub reference: Id,
    pub state: PaymentState,
    pub authorised_minor: u64,
    pub captured_minor: u64,
    /// The sum of the refunds the far side took.
    pub refunded_minor: u64,
    pub currency: String,
}

/// One refund the far side knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefundSeen {
    /// The refund's key as [`PaymentRefund::refund`] gave it.
    pub refund: Id,
    pub amount_minor: u64,
    /// The far side took it (money is on its way back or back).
    pub taken: bool,
}

/// The answer of `booking.payment.find_refunds`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefundsFound {
    pub reference: Id,
    pub refunds: Vec<RefundSeen>,
}

// ---------------------------------------------------------------------------------------------
// The rows of the pack's own tables (the stored form by name): ids, states and moments, no word
// ---------------------------------------------------------------------------------------------

/// `booking.page_state`, keyed `<page stored id>/published`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageStateRow {
    pub published: bool,
    /// The digest of the page's token; `None` once taken back.
    pub token_digest: Option<Id>,
    pub changed_at: u64,
    /// What the publish showed: the page's own row and the row of each event type it offered, each at the version
    /// the publish read. A press is served only while each still stands at that version: an edit of the page or of
    /// an offered type needs a new publish.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<Pinned>,
}

/// One row a publish showed, at the version it read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pinned {
    /// The id of the page's or the event type's Entity.
    pub row: Id,
    pub version: Id,
}

/// `booking.hold`, keyed `<page stored id>/hold/<session stored id>`: one hold for each session on a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRow {
    pub event_type: Id,
    pub token_digest: Id,
    pub start_utc: u64,
    pub end_utc: u64,
    pub expires_at: u64,
    /// Once confirmed it holds no slot any more. The row names no event (it does not go with the event's erase):
    /// a press again finds its booking by the hold token's digest among the booking's own token rows.
    pub confirmed: bool,
}

/// `booking.token`, keyed `<event stored id>/token/<cancel|move|hold>`: it goes with the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenRow {
    pub digest: Id,
    /// On the `hold` row alone: `calendar`'s revision of the event as the confirm recorded it. A press again of
    /// the same hold token is answered this revision, whatever moved the event since.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub first_revision: u32,
}

/// `booking.payment_filler`, keyed `filler`: the pack that fills `booking.payment` for the vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FillerRow {
    pub pack: Name,
}

/// `booking.deposit`: one deposit. Before the confirm it is keyed `<page stored id>/checkout/<session stored id>`
/// (it goes with the page); the confirm writes it again at `<event stored id>/deposit` (it goes with the event).
/// The amounts in `state` are what the port's answers proved, or what is owed by the frozen terms; they become
/// entries of a line when money that comes in is the core's (G58).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepositRow {
    pub reference: Id,
    /// The terms frozen at checkout: the terms shown are the terms kept (BOOK-I8).
    pub terms: DepositTerms,
    pub state: crate::deposit_moves::DepositState,
    /// The lease's end: an authorisation not confirmed by then is let go.
    pub lease_expires_at: u64,
    /// The booking's start; 0 before the confirm.
    pub start_utc: u64,
    /// True once the confirm took this checkout: its row at the event's key carries the deposit on.
    pub confirmed: bool,
    /// The ceiling a visitor's own move set on what a later cancel of his gives back: what a cancel at the moment
    /// of the move would have given (a move far ahead does not buy back a late cancel's full refund).
    pub refund_cap_minor: Option<u64>,
    /// The Owner's return asked the rest back while a smaller refund was owed: once that refund is taken, all that
    /// came in is owed (old `owner_return`: the refund owed settles first, under its own key).
    #[serde(default, skip_serializing_if = "is_false")]
    pub balance_after_refund: bool,
    /// Frozen at checkout. Omit Full so older rows retain their canonical stored bytes.
    #[serde(default, skip_serializing_if = "crate::deposit_moves::HostCancelRefund::is_full")]
    pub host_cancel_refund: crate::deposit_moves::HostCancelRefund,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}
