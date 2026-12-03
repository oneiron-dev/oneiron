//! The forms of the port `identity.provider`, spelt again from the names of the pack `identity`
//! (`packs/pack-channel-identity/src/forms.rs`): postcard, fields in the order written there, an enum by the
//! index of its variant. A test compares one request and one answer of each operation byte for byte.
// NAMES[channel-identity]: the pack `identity` has not landed on `rebuild`; these are the forms of its names file.
// NAMES-GAP[channel-identity]: `reference` at the END of `Provisioned::Held`, `Provisioned::Unknown`, `ProveRequest` and
// `ReleaseRequest` is the form the lead ordered into the spine run of `identity` (the provider's own bytes, kept on the
// address row and handed back; empty: none kept), and at the END of `Proved::Held` (the lead's ruling on HIGH 3 of the
// third reading: the checked account's reference, kept when the offerer settles). Not yet on its names page.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The port, its operations and the names of its forms.
pub mod port {
    use super::Name;
    pub const PROVIDER: Name = Name::new("identity.provider");
    pub const DESCRIBE: Name = Name::new("identity.provider.describe");
    pub const PROVISION: Name = Name::new("identity.provider.provision");
    pub const PROVE: Name = Name::new("identity.provider.prove");
    pub const RELEASE: Name = Name::new("identity.provider.release");
    pub const SIGNALS: Name = Name::new("identity.provider.signals");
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
    /// The port's word for a step its provider does not give: the answer of every operation while no server is named.
    pub const NOT_OFFERED: Name = Name::new("identity.not_offered");
    /// The operation the offerer fills itself: a provider's own act tells what became of a make (its item 6).
    pub const MAKE_TOLD: Name = Name::new("identity.provider.make_told");
    pub const MAKE_TOLD_FORM: Name = Name::new("identity.form.make_told");
    /// The offerer's word when no address stands under the key any more: its settle proved the address (it knows).
    pub const NO_SUCH_ADDRESS: Name = Name::new("identity.no_such_address");
    /// The pack that offers the port and fills `make_told`.
    pub const OFFERER: Name = Name::new("identity");
}

/// The form names of the server port: the core's request frame and the far side's answer.
pub mod wire_forms {
    use super::Name;
    pub const REQUEST_FRAME: Name = Name::new("nativemail.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("nativemail.form.far_answer");
    /// The core's `OutcomeTold`, the input of the make's outcome entry.
    pub const OUTCOME_TOLD: Name = Name::new("nativemail.form.outcome_told");
    /// `MakeRead`, what the outcome entry read of the make's answer.
    pub const MAKE_READ: Name = Name::new("nativemail.form.make_read");
    /// `MakeRow`, the row kept per make key.
    pub const MAKE_ROW: Name = Name::new("nativemail.form.make_row");
}

/// `identity.provider.make_told`'s request, byte for byte the offerer's `MakeTold` (`packs/pack-channel-identity/src/forms.rs`):
/// the make key, whether the server made it, the server's one word (kept in no row).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeTold {
    pub key: Id,
    pub made: bool,
    pub reason: String,
}

/// The row kept per make key (`nativemail.make`) while the make's outcome is not told: the request the make was
/// journalled as (its act and number, as the core tells the outcome) and the reference handed back with `Unknown`
/// (the server of now, no account). No account id, no address, no name, no word of a person. A `provision` asked
/// again under the key answers `Unknown` from it; the outcome entry deletes it in the commit that tells the offerer
/// (the read is that act's answer, and `prove` reads the account back).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeRow {
    pub act: Id,
    pub number: u32,
    pub reference: Vec<u8>,
}

/// What the make's outcome entry read of the far side's answer to the make (old `stalwart.rs` 290-298: the make
/// required `created/<creation id>/id` before it read the account). A 200 whose `notCreated` holds the creation is
/// `NotCreated`, never "sent and done".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MakeRead {
    /// The server made the account: its id, the outcome entry's answer (no row keeps it); `prove` reads it back.
    Created { account: String },
    /// The make made nothing: the server's set error type, or the fault of the answer, one word.
    NotCreated { reason: String },
    /// The request did not leave, or nobody could confirm it: no answer to read.
    NoAnswer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AddressShape {
    OwnAddress,
    OwnHandle,
    SharedPresence,
    Delegated,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    pub platform: Name,
    pub shapes: Vec<AddressShape>,
    pub rotates: bool,
    pub price_minor: Option<u64>,
    pub currency: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvisionRequest {
    pub key: Id,
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub shape: AddressShape,
    pub speaks_for: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provisioned {
    Held { login: Option<Id>, reference: Vec<u8> },
    Leaving,
    /// The make left and its outcome is not read: `reference` binds it to the server it went to (asked at `prove`).
    Unknown { reference: Vec<u8> },
    Failed { reason: String },
}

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
    /// The account stands: `reference` is the same `MailboxReference` bytes as `Provisioned::Held`'s (the server and
    /// the checked account's id); the offerer keeps it on the address row and hands it back at every later `prove`.
    Held { login: Option<Id>, reference: Vec<u8> },
    NotHeld,
    CannotTell,
    StillLeaving,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRequest {
    pub key: Id,
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub hold_until: Option<Moment>,
    pub reference: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Released {
    Done,
    Leaving,
    Failed { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalsRequest {
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub since: Option<Moment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignalSort {
    Delivery,
    Bounce,
    Complaint,
    Reply,
}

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

/// What this pack puts into `reference` at `provision` (old receipt `stalwart:<instance>:<account>`, `stalwart.rs`
/// `provision`): the server the mailbox was made on and the server's own id of its account (empty with `Unknown`:
/// not read yet). No secret; at most 512 bytes and no control character.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailboxReference {
    pub server: String,
    pub account: String,
}

/// The platform every address of this pack is on.
pub const PLATFORM_EMAIL: Name = Name::new("email");
