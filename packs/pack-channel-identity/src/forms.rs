//! The pack's forms: the arguments and answers of its verbs, the forms of the port `identity.provider` that both
//! sides decode, and the bodies of its rows. Every form is postcard, fields in the order written here; an enum is
//! written by the index of its variant. The core never reads them. Those that another pack sends or reads, the
//! port's among them, are written in the crate `forms-channel-identity`, which every such pack names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub use crate::address_life::{AddressLife, AddressShape, AddressState};
pub use crate::selection::{Face, Relationship};
pub use crate::standing::Standing;
pub use forms_channel_identity::{
    AddressSeen, Described, MakeTold, PassportSeen, ProveRequest, Proved, ProvisionRequest,
    Provisioned, ReadAnswer, ReadArgs, ReleaseRequest, Released, SelectArgs, Selected, SignalIn,
    SignalSeen, SignalSort, SignalsRequest, SignalsSeen, StateSeen,
};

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

impl AddressRow {
    /// The state a reader is told for the row: its life, and what its make came to.
    pub fn state_seen(&self) -> StateSeen {
        match self.life.state {
            AddressState::Requested if self.no_make => StateSeen::NotMade,
            AddressState::Requested if (self.asked || self.make_opened) && self.reads > 0 => StateSeen::Unresolved,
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
