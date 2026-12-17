//! The forms: this pack's verbs (postcard, fields in the order written here, an enum by the index of its variant),
//! the row of a call (a stored form by name), and the forms of the ports it fills and of the verb it calls, spelt
//! again from those packs' names pages (a test compares them byte for byte with the landed packs).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of this pack's forms.
pub mod names {
    use super::Name;
    pub const REPORT: Name = Name::new("phone.form.report");
    pub const CALL_CHANGED: Name = Name::new("phone.form.call_changed");
    pub const CALL_REF: Name = Name::new("phone.form.call_ref");
    pub const ANSWERED: Name = Name::new("phone.form.answered");
    pub const REVIEW_ARGS: Name = Name::new("phone.form.review_args");
    pub const READ_ARGS: Name = Name::new("phone.form.read_args");
    pub const CALLS: Name = Name::new("phone.form.calls");
}

/// What the bridge reports of one call of one line (old `PhoneLineArrival { call_id, caller }`, and its end).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// The number that was rung: the id of its address (`identity.address`), as `identity` makes it.
    pub line: Id,
    /// The bridge's own id of the call; not blank (old `enqueue_phone_line_arrival_as`).
    pub call: String,
    /// The caller's number as the bridge read it; none when withheld. Data, never a proved person.
    pub caller: Option<String>,
    pub what: Reported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reported {
    /// The call rings: it is kept once by the line and the bridge's id.
    Rang,
    /// Either side ended the call.
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallState {
    Rang,
    Answered,
    Missed,
    Ended,
}

/// The answer of `phone.arrive` and `phone.answer`: the call's row and its state, never a word of the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallChanged {
    pub call: RowKey,
    pub state: CallState,
}

/// `phone.answer`'s input: the call to answer, and the sound the bridge will hand in (old `boot/phone_call.rs`: the
/// session's rate and channels are the bridge's), and the call's language (BCP 47).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallRef {
    pub call: RowKey,
    pub sample_rate: u32,
    pub channels: u16,
    pub language: String,
}

/// `phone.answer`'s answer, handed to the bridge and NOT kept by the Gate (it carries the session's state): the call,
/// its state, the state of `voice.session` the bridge hands in with the next part, and what the bridge tells the caller
/// first (a recording is announced while `phone.recording` is on).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    pub call: RowKey,
    pub state: CallState,
    pub session: Vec<u8>,
    pub announce_recording: bool,
}

/// `phone.review`'s input; its answer is the same form (what the row says now).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewArgs {
    pub call: RowKey,
    pub reviewed: bool,
}

/// `phone.read`'s input: the calls of one line, or of every line at the call's place; only those not reviewed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub line: Option<Id>,
    pub not_reviewed_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calls {
    pub calls: Vec<CallSeen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallSeen {
    pub call: RowKey,
    pub line: Id,
    pub caller: Option<String>,
    pub state: CallState,
    /// Why a call was missed (`phone.line_off`); none otherwise.
    pub why: Option<Name>,
    pub reviewed: bool,
    pub rang_at: Moment,
    pub changed_at: Moment,
}

/// The row of a call, written in the stored form by name. It holds the caller's number and nothing said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallRow {
    pub line: Id,
    /// The line's agent: the person the row is keyed by and goes with.
    pub agent: Id,
    /// The line's bridge when the call rang: the provider of the line's number, whose own act reported it. An answer
    /// is given only while the line still has this bridge (old `answer_line_in_txn`: `bridge_actor`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<Name>,
    /// The digest of the report that rang (old `input_digest`): a replay with other content is refused.
    pub rang_digest: Id,
    pub caller: Option<String>,
    pub state: CallState,
    pub why: Option<Name>,
    pub reviewed: bool,
    pub rang_at: Moment,
    pub changed_at: Moment,
    /// The reach in force when the call was answered (old `voice_call/reach.rs`: the meet with the reach of now).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach_at_answer: Option<Name>,
    /// The line's picked references at answer, only for caller history. Not read authority.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picked_documents_at_answer: Vec<String>,
}

/// The forms of the port `channels.platform` (the names page of `channels`): `describe` only.
pub mod platform {
    use super::*;
    pub const PORT: Name = Name::new("channels.platform");
    pub const DESCRIBE: Name = Name::new("channels.platform.describe");
    pub const NOTHING: Name = Name::new("channels.form.nothing");
    pub const DESCRIBED: Name = Name::new("channels.form.described");

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Described {
        pub platform: Name,
        pub pushes: bool,
        pub words: Vec<WordCarried>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct WordCarried {
        pub word: String,
        pub platform_call: String,
        pub interrupts: bool,
        pub after: AfterSend,
        pub repeat: Repeat,
        pub carries_text: bool,
        pub about_a_message: bool,
        pub creates_a_message: bool,
        pub terms: Option<String>,
        pub metered: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum AfterSend {
        FireAndForget,
        Editable,
        Retractable,
        Replaceable,
        ReactionTarget,
        Ephemeral,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Repeat {
        IdempotentNative,
        IdempotentEmulated,
        ReplaceIdempotent,
        NonIdempotentInterrupt,
    }
}

/// The forms of the port `identity.provider` (the names page of `identity`).
pub mod provider {
    use super::*;
    pub const PORT: Name = Name::new("identity.provider");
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
    /// The port's word for a step its provider does not give.
    pub const NOT_OFFERED: Name = Name::new("identity.not_offered");
    /// The port's word for an input out of form.
    pub const UNREADABLE: Name = Name::new("identity.unreadable");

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
    pub struct ProveRequest {
        pub key: Id,
        pub identity: Id,
        pub platform: Name,
        pub address: String,
        pub reference: Vec<u8>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Proved {
        Held { login: Option<Id>, reference: Vec<u8> },
        NotHeld,
        CannotTell,
        StillLeaving,
    }
}

/// The forms of `identity.read` this pack hands in and reads (the names page of `identity`): the line's address.
pub mod identity {
    use super::*;
    pub const READ: Name = Name::new("identity.read");
    /// The same reads, answered only for the addresses that speak for the person the act is for.
    pub const READ_OWN: Name = Name::new("identity.read.own");

    /// Only the first two variants are spelt: the read of one address is variant 1.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ReadArgs {
        Addresses,
        Address { identity: Id },
    }

    /// Only the first variant is spelt: the answer to `Address` is `Addresses` with one row or none.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ReadAnswer {
        Addresses(Vec<AddressSeen>),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AddressSeen {
        pub identity: Id,
        pub platform: Name,
        pub address: String,
        pub shape: provider::AddressShape,
        pub face: Face,
        pub speaks_for: Id,
        pub facet: Option<Id>,
        pub provider: Option<Name>,
        pub state: StateSeen,
        pub held_back_until: Option<Moment>,
        pub standing: Standing,
        pub start_mode: Option<Name>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Face {
        OwnerAccount,
        AgentNamedAddress,
        SideDomainAddress,
        HouseIdentity,
        CompanionIdentity,
        NamedGroupParticipant,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum StateSeen {
        Requested,
        Provisioned,
        Bound,
        Rotating,
        Released,
        HeldBack,
        Ended,
        Unresolved,
        NotMade,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Standing {
        New,
        Warming,
        Good,
        Constrained,
        Degraded,
    }
}

/// The core's item read, keyed by the answering line's identity.
pub mod setting {
    use super::*;
    pub const READ_ITEM: Name = Name::new("setting.read_item");

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ItemKey {
        pub key: Name,
        pub item: Id,
    }
}

/// The forms of `voice.session` this pack hands in and reads (the names page of `voice`, part 1).
// NAMES[voice]: `voice` has not landed; spelt from `shared/names/voice.md` as of bd81f25e.
pub mod voice {
    use super::*;
    pub const SESSION: Name = Name::new("voice.session");

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SessionPart {
        pub state: Option<Vec<u8>>,
        pub at_ms: u64,
        pub part: PartIn,
    }

    /// Only `Start` is spelt: it is variant 0 of the page's `PartIn`, so its index is the page's without the others.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum PartIn {
        Start(CallStart),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CallStart {
        pub sample_rate: u32,
        pub channels: u16,
        pub language: String,
        pub thread: Option<Id>,
        pub voice: Option<VoiceWanted>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct VoiceWanted {
        pub label: String,
        pub provider: Name,
    }

    /// The answer: the call's state (handed to the bridge, which keeps it) and the parts out (not read here).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SessionStarted {
        pub state: Vec<u8>,
    }
}
