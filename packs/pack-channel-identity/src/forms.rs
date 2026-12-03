//! The pack's forms: the arguments and answers of its verbs, the forms of the port `identity.provider` that both
//! sides decode, and the bodies of its rows. Every form is postcard, fields in the order written here; an enum is
//! written by the index of its variant. The core never reads them.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub use crate::address_life::{AddressLife, AddressShape, AddressState};
pub use crate::selection::{Face, Relationship};
pub use crate::standing::Standing;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SELECT_ARGS: Name = Name::new("identity.form.select_args");
    pub const SELECTED: Name = Name::new("identity.form.selected");
    pub const READ_ARGS: Name = Name::new("identity.form.read_args");
    pub const READ_ANSWER: Name = Name::new("identity.form.read_answer");
    pub const PIN_ARGS: Name = Name::new("identity.form.pin_args");
    pub const PINNED: Name = Name::new("identity.form.pinned");
    pub const BIND_ARGS: Name = Name::new("identity.form.bind_args");
    pub const REQUEST_ARGS: Name = Name::new("identity.form.request_args");
    pub const RESERVE_ARGS: Name = Name::new("identity.form.reserve_args");
    pub const ADDRESS_REF: Name = Name::new("identity.form.address_ref");
    pub const CHANGED: Name = Name::new("identity.form.changed");
    pub const SIGNAL_ARGS: Name = Name::new("identity.form.signal_args");
    pub const SIGNAL_NOTED: Name = Name::new("identity.form.signal_noted");
    pub const ARMED: Name = Name::new("identity.form.armed");
    pub const HEARD: Name = Name::new("identity.form.heard");
    pub const NOTHING: Name = Name::new("identity.form.nothing");
    pub const DESCRIBED: Name = Name::new("identity.form.described");
    pub const PROVISION_REQUEST: Name = Name::new("identity.form.provision_request");
    pub const PROVISIONED: Name = Name::new("identity.form.provisioned");
    pub const PROVE_REQUEST: Name = Name::new("identity.form.prove_request");
    pub const PROVED: Name = Name::new("identity.form.proved");
    pub const RELEASE_REQUEST: Name = Name::new("identity.form.release_request");
    pub const RELEASED: Name = Name::new("identity.form.released");
    pub const SIGNALS_REQUEST: Name = Name::new("identity.form.signals_request");
    pub const SIGNALS_SEEN: Name = Name::new("identity.form.signals_seen");
    pub const MAKE_TOLD: Name = Name::new("identity.form.make_told");
}

/// `identity.select`: who speaks on this thread at this platform. `relationship` is what the thread is about,
/// when the caller knows it: the rule rows are kept by it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectArgs {
    pub thread: RowKey,
    pub platform: Name,
    pub relationship: Option<Relationship>,
}

/// What `identity.select` answers: the address that speaks, by its id and as the platform spells it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selected {
    pub identity: Id,
    pub address: String,
    pub face: Face,
    /// The mask the address wears (an id the persona's pack gave), when it wears one.
    pub facet: Option<Id>,
    /// True when the thread's passport chose it, false when a rule row or the one live address did.
    pub pinned: bool,
}

/// `identity.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    /// Every address inside the call's place.
    Addresses,
    /// One address by its id (its standing is what a sender reads).
    Address { identity: Id },
    /// The signals seen for one address.
    Signals { identity: Id },
    /// The passport of one thread.
    Passport { thread: RowKey },
    /// Who is handed what arrives at this address: its live holder, or the holder it was released from.
    Route { platform: Name, address: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAnswer {
    Addresses(Vec<AddressSeen>),
    Signals(Vec<SignalSeen>),
    Passport(Option<PassportSeen>),
    Route(Option<Id>),
}

/// The state of an address as a reader is told it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StateSeen {
    Requested,
    /// The provider has it; it is not live yet.
    Provisioned,
    /// Live: it may speak.
    Bound,
    Rotating,
    Released,
    HeldBack,
    Ended,
    /// A make was asked and the provider cannot tell yet what became of it: its `prove` is read again.
    Unresolved,
    /// The make made nothing: the row holds nothing and is never opened again.
    NotMade,
}

impl StateSeen {
    /// The state a reader is told for a row: its life, and what its make came to.
    pub fn of_row(row: &AddressRow) -> StateSeen {
        match row.life.state {
            AddressState::Requested if row.no_make => StateSeen::NotMade,
            AddressState::Requested if (row.asked || row.make_opened) && row.reads > 0 => StateSeen::Unresolved,
            state => StateSeen::of(state),
        }
    }

    pub fn of(state: AddressState) -> StateSeen {
        match state {
            AddressState::Requested => StateSeen::Requested,
            AddressState::Pending(_) => StateSeen::Provisioned,
            AddressState::Active => StateSeen::Bound,
            AddressState::Rotating => StateSeen::Rotating,
            AddressState::Released => StateSeen::Released,
            AddressState::HeldBack { .. } => StateSeen::HeldBack,
            AddressState::Ended { .. } => StateSeen::Ended,
        }
    }
}

/// One address as `identity.read` gives it. The handle of its login is not in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressSeen {
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub shape: AddressShape,
    pub face: Face,
    pub speaks_for: Id,
    pub facet: Option<Id>,
    /// The pack that fills `identity.provider` for it; none for an account the person brought.
    pub provider: Option<Name>,
    pub state: StateSeen,
    pub held_back_until: Option<Moment>,
    pub standing: Standing,
    /// The mode its sends started at (the value of `identity.delegated.start_mode` when it was bound).
    pub start_mode: Option<Name>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SignalSort {
    Delivery,
    Bounce,
    Complaint,
    Reply,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalSeen {
    pub sort: SignalSort,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassportSeen {
    pub thread: RowKey,
    pub identity: Id,
    pub facet: Option<Id>,
    pub pinned_at: Moment,
}

/// `identity.pin` and `identity.repin`: the passport of a thread. A pin on a thread with no passport writes it,
/// the same pin again is the same row, another address is refused; a repin writes the one row again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinArgs {
    pub thread: RowKey,
    pub identity: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PinState {
    Written,
    Kept,
    Replaced,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pinned {
    pub identity: Id,
    pub state: PinState,
}

/// `identity.bind`: an account the caller already has. `login` is the HANDLE of a login the keystore keeps
/// (an id, never a value).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    pub platform: Name,
    pub address: String,
    pub login: Id,
    pub facet: Option<Id>,
}

/// `identity.request`: an address of the vault's own, asked of the pack that fills the port for its kind.
/// `address`: the whole address (`name@example.net`) for a provider that makes the name it is asked for; the
/// DOMAIN ALONE (`example.net`, no `@`) for a provider that derives the local part from the address's id: the
/// row's address is then [`crate::derived_local_part`] of the id, `@`, the domain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestArgs {
    pub provider: Name,
    pub platform: Name,
    pub address: String,
    pub shape: AddressShape,
    pub face: Face,
    /// The person or agent the address speaks for.
    pub speaks_for: Id,
    pub facet: Option<Id>,
}

/// `identity.reserve`: the request, and the key its address's id and its make's key are made from (the id of the
/// act of `identity.request`; a caller by hand names one of their own).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReserveArgs {
    pub request: RequestArgs,
    pub key: Id,
}

/// The input of `identity.unbind`, `identity.release` and `identity.make`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressRef {
    pub identity: Id,
}

/// What a write on an address answers: its id and its state. No word of the address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub identity: Id,
    pub state: StateSeen,
    pub held_back_until: Option<Moment>,
}

/// `identity.signal.note`: one signal seen for an address. `about` is the row it was seen on (a delivery, a
/// message): one signal of a sort per row, so a repeat writes nothing new.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalArgs {
    pub identity: Id,
    pub sort: SignalSort,
    pub about: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalNoted {
    pub standing: Standing,
}

// ---- The port `identity.provider`: data both sides decode. ----

/// `describe` answers: the platform, the shapes of address the provider gives, and its price for one period in
/// the smallest unit of `currency` (none: no price). `rotates` is read by nobody (no operation of the port puts a
/// new account behind an address: a new address is requested and the old one released); it keeps its place in
/// the form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    pub platform: Name,
    pub shapes: Vec<AddressShape>,
    pub rotates: bool,
    pub price_minor: Option<u64>,
    pub currency: Option<String>,
}

/// `provision`: make this address. `key` is the make's own key ([`crate::make_key`]): provision under it once;
/// `prove` finds by it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvisionRequest {
    pub key: Id,
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub shape: AddressShape,
    pub speaks_for: Id,
}

/// What `provision` answers. `login`: the handle of the login the provider put into the keystore for it.
/// `reference`: the provider's own reference to what it made or asked for (its instance, its account's id), the
/// last field of the variant, always written (empty: none). The identity pack keeps the bytes on the address's row
/// as handed, never reads them, and hands them back at every `prove` and `release` of that address. They hold NO
/// SECRET: a provider that puts one there breaks the port's rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provisioned {
    Held { login: Option<Id>, reference: Vec<u8> },
    Leaving,
    Unknown { reference: Vec<u8> },
    Failed { reason: String },
}

/// `prove`: is this address held, by the key it was asked under. `reference`: what `provision` or an earlier
/// `prove` answered for it, byte for byte (empty: none was kept).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProveRequest {
    pub key: Id,
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub reference: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proved {
    /// `reference`: as in [`Provisioned::Held`]; kept on the row in place of the one handed in.
    Held { login: Option<Id>, reference: Vec<u8> },
    /// Only where the provider documents it as proof that the request never arrived.
    NotHeld,
    CannotTell,
    StillLeaving,
}

/// `release`: the address is given back. `hold_until`: nobody else is given it before that moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRequest {
    pub key: Id,
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub hold_until: Option<Moment>,
    /// The provider's own reference, as kept on the address's row (empty: none).
    pub reference: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Released {
    Done,
    Leaving,
    Failed { reason: String },
}

/// `signals`: what the provider saw for the address since a moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalsRequest {
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub since: Option<Moment>,
}

/// One signal of the provider's: `id` is the provider's own id of the event (one signal per id and sort).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalIn {
    pub sort: SignalSort,
    pub id: String,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalsSeen {
    pub signals: Vec<SignalIn>,
}

/// `identity.provider.make_told`: a provider tells what became of the make it journalled under `key` (the `key`
/// of its `ProvisionRequest`). Only the own act of the pack that provides the address is heard. `made: false`:
/// nothing was made. `made: true` proves nothing: `prove` is asked at once. `reason` is one word of the provider's
/// (its error type); it is kept in no row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeTold {
    pub key: Id,
    pub made: bool,
    pub reason: String,
}

// ---- The bodies of its rows (stored by name, so a field can be added with a default). ----

/// The body of an `identity.address` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressRow {
    pub platform: Name,
    pub address: String,
    pub face: Face,
    pub speaks_for: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet: Option<Id>,
    /// The handle of its login in the keystore. Never a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Name>,
    pub life: AddressLife,
    /// The key the provider was asked under (the act id of the request), while its outcome is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_under: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_mode: Option<Name>,
    /// The provider's own reference to the address, as `provision` or `prove` answered it: kept as handed, never
    /// read here, handed back at every `prove` and `release`. No secret is in it (the port's rule).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference: Vec<u8>,
    /// True once the provider answered a release as done. A released address whose provider offers no release is
    /// held back here all the same, and this stays false: the account still stands at the provider.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub provider_released: bool,
    /// True once the provider's `provision` was asked under `asked_under`: from then on only `prove` is asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asked: bool,
    /// True once a make of the address was OPENED (`identity.make.open`): committed before the provider's
    /// `provision` is asked, so a provision is never out for a row that says nothing of it. From then on the row
    /// is given up only on the provider's own proof.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub make_opened: bool,
    /// How often `prove` answered that it cannot tell, for the make that is open.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reads: u32,
    /// True for good once the make made nothing: the row holds nothing and no step opens it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_make: bool,
    /// The id of this giving of the address to its holder: a passport pins it, and it never changes while the
    /// holder keeps the address. For an address of the vault's own it is the row's own id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignment: Option<Id>,
    /// The key the id of an address of the vault's own is made from, with the one it speaks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub born_under: Option<Id>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The body of an `identity.address_text` row: the address that has this text now. No word of the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRow {
    pub identity: Id,
}

/// The body of an `identity.passport` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassportRow {
    pub thread: RowKey,
    pub identity: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet: Option<Id>,
    pub pinned_at: Moment,
    /// The giving of the address that was pinned ([`AddressRow::assignment`]): a passport whose address was
    /// given to another since chooses nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignment: Option<Id>,
}

/// The body of an `identity.signal` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalRow {
    pub sort: SignalSort,
    pub at: Moment,
}
