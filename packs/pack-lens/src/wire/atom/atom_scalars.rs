//! Scalar newtypes LensText/FiniteF64 with TryFrom/serde impls, and kit-version/kind-list consts.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/atom/atom_scalars.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{Error, Result};

pub const LENS_ATOM_KIT_VERSION: u16 = 3;

pub const GENERATED_LENS_ATOM_KINDS: &[&str] = &[
    "text_block",
    "ledger_row",
    "claim_line",
    "status_dot",
    "seal",
    "meta_line",
    "dossier_section",
    "thread_entry",
    "sheet",
    "slip",
    "receipt",
    "charter",
    "postmark",
    "pack_line",
    "answer_sheet",
    "two_clocks",
    "neighborhood_graph",
    "asof_scrubber",
    "throbber",
    "voice_line",
    "quick_filter",
    "inspector_sheet",
    "inspector_rail",
    "inspector_trail",
    "self_ui",
    "media",
    "result_set",
    "component",
];

/// Wire name of the selectable result-set atom minted at catalog version 3.
pub const RESULT_SET_ATOM_KIND: &str = "result_set";

/// The ceiling held while a text decodes; the Setting `lens.text_max` is held by `check_wire_bounds`.
pub(in crate::wire) const MAX_LENS_TEXT_BYTES: usize = crate::wire::bounds::WireBounds::CEILING.text_max;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LensText(String);

impl LensText {
    /// The most bytes one lens text holds.
    pub const MAX_BYTES: usize = MAX_LENS_TEXT_BYTES;

    pub fn new(value: impl Into<String>) -> Result<Self> {
        todo!()
    }

    /// `value` as the lens texts it frames into (FIX 11257): each at most
    /// [`MAX_LENS_TEXT_BYTES`], cut on a character boundary, in order, so a
    /// text of any length is carried whole across them. An empty value is
    /// one empty text.
    #[must_use]
    pub fn frames(value: &str, text_max: usize) -> Vec<Self> {
        todo!()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        todo!()
    }
}

impl TryFrom<String> for LensText {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        todo!()
    }
}

impl TryFrom<&str> for LensText {
    type Error = Error;

    fn try_from(value: &str) -> Result<Self> {
        todo!()
    }
}

impl From<LensText> for String {
    fn from(value: LensText) -> Self {
        todo!()
    }
}

impl Serialize for LensText {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer, {
        todo!()
    }
}

impl<'de> Deserialize<'de> for LensText {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct FiniteF64(f64);

impl FiniteF64 {
    pub fn new(value: f64) -> Result<Self> {
        todo!()
    }

    #[must_use]
    pub fn get(self) -> f64 {
        todo!()
    }
}

impl TryFrom<f64> for FiniteF64 {
    type Error = Error;

    fn try_from(value: f64) -> Result<Self> {
        todo!()
    }
}

impl From<FiniteF64> for f64 {
    fn from(value: FiniteF64) -> Self {
        todo!()
    }
}

impl Serialize for FiniteF64 {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer, {
        todo!()
    }
}

impl<'de> Deserialize<'de> for FiniteF64 {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}
