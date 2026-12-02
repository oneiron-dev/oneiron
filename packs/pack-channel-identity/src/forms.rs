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
    pub const ADDRESS_REF: Name = Name::new("identity.form.address_ref");
    pub const CHANGED: Name = Name::new("identity.form.changed");
    pub const SIGNAL_ARGS: Name = Name::new("identity.form.signal_args");
    pub const SIGNAL_NOTED: Name = Name::new("identity.form.signal_noted");
    pub const ARMED: Name = Name::new("identity.form.armed");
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
}

impl StateSeen {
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

/// The input of `identity.unbind`, `identity.release` and `identity.rotate`.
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

/// `describe` answers: the platform, the shapes of address the provider gives, whether it can rotate one, and
/// its price for one period in the smallest unit of `currency` (none: no price).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    pub platform: Name,
    pub shapes: Vec<AddressShape>,
    pub rotates: bool,
    pub price_minor: Option<u64>,
    pub currency: Option<String>,
}

/// `provision`: make this address. `key` is the act id of `identity.request` (or of a rotate): provision under
/// it once; `prove` finds by it.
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provisioned {
    Held { login: Option<Id> },
    Leaving,
    Unknown,
    Failed { reason: String },
}

/// `prove`: is this address held, by the key it was asked under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProveRequest {
    pub key: Id,
    pub identity: Id,
    pub platform: Name,
    pub address: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proved {
    Held { login: Option<Id> },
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

// ---- The bodies of its rows (stored by name, so a field can be added with a default). ----

/// The body of an `identity.address` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressRow {
    pub platform: String,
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
    /// The holder it was released from: what arrives inside the hold is still routed to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released_from: Option<Id>,
}

/// The body of an `identity.passport` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassportRow {
    pub thread: RowKey,
    pub identity: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet: Option<Id>,
    pub pinned_at: Moment,
}

/// The body of an `identity.signal` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalRow {
    pub sort: SignalSort,
    pub at: Moment,
}
