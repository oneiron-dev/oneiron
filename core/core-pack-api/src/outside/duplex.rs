//! One general broker-held duplex session behind an awaited named send: the typed [`Session`]
//! option, the tagged [`Frame`] wrapping an ordinary [`named::Frame`], the pure step inputs and
//! outputs for [`crate::CompiledBody::session_step`], and the five typed [`Outcome`] variants
//! consumed once on a held rerun ([`crate::CoreCalls::duplex_outcome`]).
//!
//! No pack gets a socket, a signing value, a target override, socket terms, or a spend override:
//! the Gate resolves the trusted destination, [`crate::outside::socket::SocketTerms`], and login
//! admission from `<pack>.servers` and the pack's declared request table. Ordinary [`RequestFrame`]
//! and no-session [`named::Frame`] byte forms are unchanged.
//!
//! Every refusal here ends in one of [`words`] with a fixed sentence that never repeats input
//! bytes.

use crate::outside::named;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::form;
use serde::{Deserialize, Serialize};

/// The words a duplex frame, session descriptor, codec step, or exchange end may carry.
pub mod words {
    use core_base::register::Name;

    /// The bytes are no duplex frame, or the session descriptor is malformed.
    pub const DESCRIPTOR: Name = Name::new("pack.duplex_descriptor");
    /// This pack body does not support duplex sessions for this frame or codec.
    pub const UNSUPPORTED: Name = Name::new("pack.duplex_unsupported");
    /// A codec step violated the duplex contract (bounds, disallowed send, or codec refusal).
    pub const STEP: Name = Name::new("pack.duplex_step");
    /// Pre-create transport unavailability before any logical message of this call left.
    pub const UNAVAILABLE: Name = Name::new("pack.duplex_unavailable");
    /// The duplex connection or exchange broke after a logical message may have been sent.
    pub const CUT_AFTER_SEND: Name = Name::new("pack.duplex_cut_after_send");
    /// This duplex call was cancelled.
    pub const CANCELLED: Name = Name::new("pack.duplex_cancelled");
    /// The duplex exchange ended in an unknown state.
    pub const UNKNOWN: Name = Name::new("pack.duplex_unknown");

    /// Every duplex word above.
    pub const ALL: &[Name] = &[
        DESCRIPTOR,
        UNSUPPORTED,
        STEP,
        UNAVAILABLE,
        CUT_AFTER_SEND,
        CANCELLED,
        UNKNOWN,
    ];
}

/// Hard ceiling on steps per single awaited duplex exchange.
pub const MAX_STEPS: u16 = 256;
/// Hard ceiling on outbound messages emitted by one `session_step` transition.
pub const MAX_MESSAGES_PER_STEP: usize = 16;
/// Hard ceiling on a single duplex message payload (4 MiB).
pub const MAX_MESSAGE_BYTES: u32 = 4 * 1024 * 1024;
/// Hard ceiling on opaque codec state carried between steps (64 KiB).
pub const MAX_STATE_BYTES: usize = 64 * 1024;
/// Hard ceiling on an opaque lane cursor left on `SessionBook` (4 KiB).
pub const MAX_CURSOR_BYTES: usize = 4 * 1024;

/// Allowed fallback variant on pre-create transport unavailability only.
/// Policy, authority, route, binding, login, Grant, issuer, and meter failures NEVER fall back,
/// nor does any failure after a logical message may have been written.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Fallback {
    /// Duplex only: never fall back to HTTP.
    #[default]
    None,
    /// Pre-create transport unavailability may fall back once to the admitted HTTP transport of
    /// the same endpoint and request under the same intent.
    Http,
}

/// One ordered WebSocket data message carried on a broker-held duplex connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    Text(String),
    Binary(#[serde(with = "core_rows::form::bytes")] Vec<u8>),
}

impl Message {
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Message::Text(text) => text.as_bytes(),
            Message::Binary(bytes) => bytes.as_slice(),
        }
    }

    pub fn len(&self) -> usize {
        self.as_bytes().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One typed duplex session descriptor beside an ordinary named send ([`named::Frame`]).
/// Carries no socket, no destination/path override, no headers, no login, no socket terms, and no
/// spend: the Gate resolves trusted endpoint, socket terms, and login admission independently.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Pure codec identifier within the sending pack for [`crate::CompiledBody::session_step`].
    pub codec: Name,
    /// Optional predecessor call id in the same run whose `SessionBook` lane cursor this call may
    /// continue from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<Id>,
    /// Allowed fallback variant on pre-create transport unavailability only.
    #[serde(default)]
    pub fallback: Fallback,
    /// Maximum `session_step` transitions for this exchange (`1..=MAX_STEPS`).
    pub max_steps: u16,
    /// Maximum byte size of a single duplex message (`1..=MAX_MESSAGE_BYTES`).
    pub max_message_bytes: u32,
    /// Optional opaque initial codec state (bounded by `MAX_STATE_BYTES`; checked clean of secrets).
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "core_rows::form::bytes"
    )]
    pub state: Vec<u8>,
}

impl Session {
    /// Validates every field strictly. Never repeats input bytes in the refusal.
    pub fn validate(&self) -> Result<(), Refusal> {
        let bad = |why: &str| Err(Refusal::new(words::DESCRIPTOR, why));
        if Name::parse(self.codec.as_str()).is_err() {
            return bad("a duplex session requires a valid codec name");
        }
        if self.max_steps == 0 || self.max_steps > MAX_STEPS {
            return bad("a duplex session step limit is out of bounds");
        }
        if self.max_message_bytes == 0 || self.max_message_bytes > MAX_MESSAGE_BYTES {
            return bad("a duplex session message byte limit is out of bounds");
        }
        if self.state.len() > MAX_STATE_BYTES {
            return bad("a duplex session initial state exceeds the byte ceiling");
        }
        Ok(())
    }
}

/// Leading tag of every encoded duplex frame. Starts with a zero byte and differs from
/// `named::Frame` (`\0named-frame.1\0`) and `core_rows::form` (version byte >= 1), so no ordinary
/// `RequestFrame` or no-session `named::Frame` reads as a duplex frame and vice versa.
const FRAME_TAG: &[u8] = b"\0duplex-frame.1\0";

/// One awaited duplex request: an ordinary [`named::Frame`] paired with one typed [`Session`]
/// option. Its bytes are strictly tagged ([`Frame::encode`]) and validated ([`Frame::read`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub named: named::Frame,
    pub session: Session,
}

impl Frame {
    /// Builds a validated duplex frame.
    pub fn new(named: named::Frame, session: Session) -> Result<Self, Refusal> {
        session.validate()?;
        Ok(Self { named, session })
    }

    /// Encodes the frame strictly after validating its [`Session`] descriptor.
    pub fn encode(&self) -> Result<Vec<u8>, Refusal> {
        self.session.validate()?;
        let stored = form::encode(self).map_err(|_| {
            Refusal::new(words::DESCRIPTOR, "the duplex frame could not be encoded")
        })?;
        Ok([FRAME_TAG, &stored].concat())
    }

    /// Reads canonical bytes produced by [`Self::encode`] and validates [`Session`]. Never falls
    /// back to `named::Frame` or `RequestFrame` and never repeats input bytes.
    pub fn read(bytes: &[u8]) -> Result<Self, Refusal> {
        let Some(stored) = bytes.strip_prefix(FRAME_TAG) else {
            return Err(Refusal::new(
                words::DESCRIPTOR,
                "the bytes are no duplex frame",
            ));
        };
        let frame: Self = form::decode(stored)
            .map_err(|_| Refusal::new(words::DESCRIPTOR, "the duplex frame is malformed"))?;
        frame.session.validate()?;
        Ok(frame)
    }

    /// True when `bytes` carry the duplex frame tag (even if malformed after the tag), so the
    /// broker rejects malformed duplex descriptors explicitly before I/O or legacy paths.
    pub fn has_tag(bytes: &[u8]) -> bool {
        bytes.starts_with(FRAME_TAG)
    }
}

/// One clean event delivered by the Gate broker into [`crate::CompiledBody::session_step`].
/// Every inbound byte has already passed Secret credential stripping and release checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CleanEvent {
    /// The duplex lane is open and ready for this call's initial message(s).
    /// `reused`: true when continuing on an existing warm pooled socket of this run.
    /// `cursor`: opaque lane cursor handed over from `session.predecessor`, if any.
    Opened {
        reused: bool,
        cursor: Option<Vec<u8>>,
    },
    /// One complete inbound message from the far side, already cleaned of any secret value.
    Message(Message),
    /// The far side closed the duplex cleanly between messages.
    Closed,
}

/// Pure input handed to [`crate::CompiledBody::session_step`].
/// Contains no socket, no credentials, no vault view, no `CoreCalls`, and no destination override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepInput<'a> {
    /// The admitted duplex frame (immutable).
    pub frame: &'a Frame,
    /// Zero-based step index within this exchange.
    pub step: u16,
    /// Opaque codec state carried from `frame.session.state` and prior steps.
    pub state: &'a [u8],
    /// Clean event for this transition.
    pub event: CleanEvent,
}

/// Clean terminal result returned by a codec when an exchange finishes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    /// The finished answer and optional reported usage/price (same contract as `named::Finished`).
    pub finished: named::Finished,
    /// Optional opaque cursor left on this run's `SessionBook` lane for a successor call that
    /// names this call as `predecessor` (bounded by `MAX_CURSOR_BYTES`, checked clean of secrets).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "option_bytes"
    )]
    pub cursor: Option<Vec<u8>>,
}

mod option_bytes {
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        value: &Option<Vec<u8>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(bytes) => core_rows::form::bytes::serialize(bytes, serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Vec<u8>>, D::Error> {
        use serde::Deserialize;
        #[derive(Deserialize)]
        struct Wrapped(#[serde(with = "core_rows::form::bytes")] Vec<u8>);
        Option::<Wrapped>::deserialize(deserializer).map(|opt| opt.map(|w| w.0))
    }
}

/// Whether the exchange continues or ends cleanly after this step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepStatus {
    /// Keep waiting for the next clean event on this duplex lane.
    Continue,
    /// The exchange reached its clean terminal outcome.
    Terminal(Terminal),
}

/// Pure output returned by [`crate::CompiledBody::session_step`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepOutput {
    /// Ordered outbound messages to write on the admitted duplex lane.
    pub send: Vec<Message>,
    /// Ordered progress pieces to publish through Gate's release-checked live observer stream.
    pub progress: Vec<named::Piece>,
    /// Next opaque codec state for the following step (bounded by `MAX_STATE_BYTES`).
    pub state: Vec<u8>,
    /// Continue or terminal.
    pub status: StepStatus,
}

/// Typed final outcome of a duplex awaited send, consumed once by the waiting act on its rerun
/// ([`crate::CoreCalls::duplex_outcome`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// Clean terminal answer (either over duplex or via admitted pre-create HTTP fallback).
    Terminal(named::Finished),
    /// Pre-create unavailability: nothing of this call's logical request left.
    Unavailable { word: Name },
    /// The duplex connection or exchange broke after a logical message may have been sent.
    CutAfterSend { word: Name },
    /// This call was cancelled (outer abort, deadline expired, or explicit per-call cancel).
    Cancelled { word: Name },
    /// Unknown outcome (e.g. crash/reopen after launch, secret withhold, or unconfirmed end).
    Unknown,
}
