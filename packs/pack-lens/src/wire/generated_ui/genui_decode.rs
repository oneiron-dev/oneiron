//! The staged version boundary every generated-UI envelope crosses first
//! (FIX 7967; CALLS "FIX 7967 7970 fallback outcome"): the protocol version
//! and the whole-card fallback are read before any typed tree or catalog
//! decoding. That first pass reads those two members alone and skips every
//! other value unread, at any depth. A version this build does not know
//! yields its fallback text alone, its body never interpreted; a supported
//! one is decoded from the same original text by its own typed decoder,
//! with every structural error it had before.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/generated_ui/genui_decode.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use std::fmt;

use serde::de::{self, DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Deserializer};

use super::{GENERATED_UI_WIRE_VERSION, GeneratedUiCard, GeneratedUiRender};
use crate::wire::atom::LensText;
use crate::wire::validate::validate_required_lens_text;
use crate::{Error, Result};

/// The whole card as text, from an envelope whose `protocolVersion` this
/// build does not know. It is not a card: it carries no tree, action or
/// backing ref, and nothing on it can be acted on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedUiFallback {
    pub protocol_version: u64,
    pub fallback_text: LensText,
}

/// What an envelope decodes to: the typed value of a supported protocol
/// version, or only the fallback text of an unsupported one.
#[derive(Debug, Clone, PartialEq)]
pub enum GeneratedUiDecoded<T> {
    Supported(T),
    Fallback(GeneratedUiFallback),
}

impl GeneratedUiCard {
    /// One card envelope from JSON text, version first.
    pub fn decode_json(text: &str) -> Result<GeneratedUiDecoded<Self>> {
        todo!()
    }
}

impl GeneratedUiRender {
    /// One flat render envelope from JSON text, version first.
    pub fn decode_json(text: &str) -> Result<GeneratedUiDecoded<Self>> {
        todo!()
    }
}

/// Decode `text` as `T` when its `protocolVersion` is this build's, else
/// return its whole-card fallback.
fn decode_staged<T: DeserializeOwned>(text: &str, kind: &str) -> Result<GeneratedUiDecoded<T>> {
        todo!()
    }

/// What the first pass reads of an envelope: its `protocolVersion` and its
/// whole-card `fallbackText`. Every other member is skipped unread. A member
/// of another shape, a repeated one, or a value that is no object reads as
/// naming nothing more, for the typed decode to judge.
#[derive(Debug, Default)]
pub(super) struct GeneratedUiEnvelopeHead {
    protocol_version: Option<u64>,
    fallback_text: Option<String>,
}

impl GeneratedUiEnvelopeHead {
    pub(super) fn protocol_version(&self) -> Option<u64> {
        todo!()
    }

    /// The fallback of an envelope that names a protocol version other than
    /// this build's; `None` when it names this build's, or none.
    pub(super) fn unsupported_fallback(&self, kind: &str) -> Result<Option<GeneratedUiFallback>> {
        todo!()
    }
}

impl<'de> Deserialize<'de> for GeneratedUiEnvelopeHead {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

/// What the first pass reads of one stream line: its `segment` name, when
/// it is a string, and the head of its `payload`. Every other member is
/// skipped unread.
#[derive(Debug, Default)]
pub(super) struct GeneratedUiSegmentHead {
    pub(super) segment: Option<String>,
    pub(super) payload: GeneratedUiEnvelopeHead,
}

impl<'de> Deserialize<'de> for GeneratedUiSegmentHead {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

/// One head member as the first pass reads it: a non-negative integer, a
/// string, or anything else, which is skipped unread.
enum HeadScalar {
    Number(u64),
    Text(String),
    Other,
}

impl<'de> Deserialize<'de> for HeadScalar {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}
