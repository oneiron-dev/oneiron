//! The forms of the port `identity.provider` (what a provider of addresses serves, makes, proves and releases, and the
//! signals it tells) and of the reads of `identity`: which address speaks, and what is known of an address; and the
//! names of its kinds ([`kinds`]). Every other crate that sends or reads one names this crate: `pack-channel-identity`
//! is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written
//! here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the kinds `identity` declares. A pack that hears or reads one names it here and spells it nowhere; a
/// name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One row per platform and address: who it speaks for, its shape, its life, its standing.
    pub const ADDRESS: Name = Name::new("identity.address");
    /// One row per platform and address TEXT, keyed by the text's fingerprint and holding the id of the address
    /// that has it: written from that address's row, so an erase of the address takes it and shuts its key.
    pub const ADDRESS_TEXT: Name = Name::new("identity.address_text");
    /// One row per thread: the address that speaks on it. Written from the thread's row, so it goes with it.
    pub const PASSPORT: Name = Name::new("identity.passport");
    /// One row per delivery, bounce, complaint or reply seen for an address. Ids, a sort and a moment.
    pub const SIGNAL: Name = Name::new("identity.signal");
}

/// The four shapes of an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AddressShape {
    /// An address of the agent's own.
    OwnAddress,
    /// A handle of its own.
    OwnHandle,
    /// A name inside a shared presence.
    SharedPresence,
    /// The owner's own account under a login he gave.
    Delegated,
}

impl AddressShape {
    /// Whether the vault itself holds the account (every shape but [`Self::Delegated`]).
    #[must_use]
    pub const fn is_vault_held(self) -> bool {
        !matches!(self, Self::Delegated)
    }

    /// The shape's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::OwnAddress => "own_address",
            Self::OwnHandle => "own_handle",
            Self::SharedPresence => "shared_presence",
            Self::Delegated => "delegated",
        }
    }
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

/// `provision`: make this address. `key` is the make's own key (the publisher's `make_key`): provision under it
/// once; `prove` finds by it.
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
    Held {
        login: Option<Id>,
        reference: Vec<u8>,
    },
    Leaving,
    Unknown {
        reference: Vec<u8>,
    },
    Failed {
        reason: String,
    },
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
    Held {
        login: Option<Id>,
        reference: Vec<u8>,
    },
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

/// What a thread is about, which the rules are kept by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Relationship {
    WorkDeal,
    SchedulingLogistics,
    CampaignOutreach,
    TransactionalSystem,
    PersonalFriends,
    GroupSpace,
}

/// The face an address wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Face {
    /// The owner's own account.
    OwnerAccount,
    /// The agent's own named address.
    AgentNamedAddress,
    /// An address on a side domain.
    SideDomainAddress,
    /// The house's address.
    HouseIdentity,
    /// The companion's address.
    CompanionIdentity,
    /// A named participant in a group.
    NamedGroupParticipant,
}

/// How an address stands with the services it sends to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Standing {
    New,
    Warming,
    Good,
    Constrained,
    Degraded,
}
