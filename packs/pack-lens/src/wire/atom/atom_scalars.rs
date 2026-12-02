// PORTED FROM crates/oneiron-lens-wire/src/lens/atom/atom_scalars.rs @ fc850abbb26
//! Scalar newtypes LensText/FiniteF64 with TryFrom/serde impls, and kit-version/kind-list consts.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::wire::bounds;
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
    /// The CEILING in code of one lens text. The bound in force is the Setting `lens.text_max` (16 KiB today):
    /// a pack that cuts a text cuts to that, not to this.
    pub const MAX_BYTES: usize = MAX_LENS_TEXT_BYTES;

    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        if value.len() > MAX_LENS_TEXT_BYTES {
            return Err(Error::InvalidConfig(format!(
                "lens text must be at most {MAX_LENS_TEXT_BYTES} bytes"
            )));
        }
        Ok(Self(value))
    }

    /// `value` as the lens texts it frames into (FIX 11257): each at most
    /// `text_max` bytes (held within [`MAX_LENS_TEXT_BYTES`], and at least one
    /// character's four bytes so a cut always moves on), cut on a character
    /// boundary, in order, so a text of any length is carried whole across
    /// them. An empty value is one empty text.
    #[must_use]
    pub fn frames(value: &str, text_max: usize) -> Vec<Self> {
        let text_max = text_max.clamp(4, MAX_LENS_TEXT_BYTES);
        let mut frames = Vec::with_capacity(value.len() / text_max + 1);
        let mut rest = value;
        while rest.len() > text_max {
            let mut cut = text_max;
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            let (head, tail) = rest.split_at(cut);
            frames.push(Self(head.to_owned()));
            rest = tail;
        }
        frames.push(Self(rest.to_owned()));
        frames
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for LensText {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        Self::new(value)
    }
}

impl TryFrom<&str> for LensText {
    type Error = Error;

    fn try_from(value: &str) -> Result<Self> {
        Self::new(value)
    }
}

impl From<LensText> for String {
    fn from(value: LensText) -> Self {
        value.0
    }
}

impl Serialize for LensText {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_newtype_struct(bounds::NEWTYPE_TEXT, self.0.as_str())
    }
}

impl<'de> Deserialize<'de> for LensText {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct FiniteF64(f64);

impl FiniteF64 {
    pub fn new(value: f64) -> Result<Self> {
        if !value.is_finite() {
            return Err(Error::InvalidConfig(
                "lens numeric value must be finite".to_string(),
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

impl TryFrom<f64> for FiniteF64 {
    type Error = Error;

    fn try_from(value: f64) -> Result<Self> {
        Self::new(value)
    }
}

impl From<FiniteF64> for f64 {
    fn from(value: FiniteF64) -> Self {
        value.0
    }
}

impl Serialize for FiniteF64 {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_f64(self.0)
    }
}

impl<'de> Deserialize<'de> for FiniteF64 {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = f64::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_text_past_the_ceiling_is_refused_with_the_old_text() {
        assert!(LensText::new("a".repeat(MAX_LENS_TEXT_BYTES)).is_ok());
        assert_eq!(
            LensText::new("a".repeat(MAX_LENS_TEXT_BYTES + 1)).unwrap_err(),
            Error::InvalidConfig(format!("lens text must be at most {MAX_LENS_TEXT_BYTES} bytes"))
        );
        assert!(serde_json::from_str::<LensText>(&format!("\"{}\"", "a".repeat(MAX_LENS_TEXT_BYTES + 1))).is_err());
    }

    #[test]
    fn a_text_writes_its_bare_string() {
        let text = LensText::new("hello").unwrap();
        assert_eq!(serde_json::to_string(&text).unwrap(), "\"hello\"");
        assert_eq!(postcard::from_bytes::<LensText>(&postcard::to_allocvec(&text).unwrap()).unwrap(), text);
    }

    #[test]
    fn a_number_that_is_not_finite_is_refused() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                FiniteF64::new(value).unwrap_err(),
                Error::InvalidConfig("lens numeric value must be finite".into())
            );
        }
        assert_eq!(FiniteF64::new(1.5).unwrap().get(), 1.5);
    }

    #[test]
    fn fix_11257_an_empty_value_frames_to_one_empty_text_and_a_tiny_bound_still_moves_on() {
        assert_eq!(LensText::frames("", 16), vec![LensText::new("").unwrap()]);
        let frames = LensText::frames("\u{1F600}\u{1F600}", 0);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames.concat_str(), "\u{1F600}\u{1F600}");
    }

    trait ConcatStr {
        fn concat_str(&self) -> String;
    }
    impl ConcatStr for Vec<LensText> {
        fn concat_str(&self) -> String {
            self.iter().map(LensText::as_str).collect()
        }
    }

    proptest! {
        /// FIX 11257: a text of any length is carried whole, in order, each frame within the bound and cut on a
        /// character boundary.
        #[test]
        fn fix_11257_frames_carry_any_text_whole_within_the_bound(value in "\\PC{0,200}", text_max in 4usize..40) {
            let frames = LensText::frames(&value, text_max);
            prop_assert!(!frames.is_empty());
            prop_assert!(frames.iter().all(|frame| frame.as_str().len() <= text_max));
            prop_assert_eq!(frames.concat_str(), value);
        }
    }
}
