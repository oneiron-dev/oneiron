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

/// A text of a lens, of any length: the Setting `lens.text_max`, where it is set, is held by `check_wire_bounds`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LensText(String);

impl LensText {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        Ok(Self(value.into()))
    }

    /// `value` as the lens texts it frames into (FIX 11257): each at most
    /// `text_max` bytes, cut on a character boundary, in order, so a text of
    /// any length is carried whole across them. Returns an error when a single
    /// Unicode scalar is wider than `text_max` bytes (including non-empty text
    /// when `text_max == 0`). An empty value is one empty text.
    pub fn try_frames(value: &str, text_max: usize) -> Result<Vec<Self>> {
        if value.is_empty() {
            return Ok(vec![Self(String::new())]);
        }
        let mut frames = Vec::with_capacity(value.len() / text_max.max(1) + 1);
        let mut rest = value;
        while rest.len() > text_max {
            let mut cut = text_max;
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            if cut == 0 {
                let width = rest.chars().next().map_or(0, char::len_utf8);
                return Err(Error::InvalidConfig(format!(
                    "a lens text character of {width} bytes is over the {text_max} bytes that the Setting lens.text_max allows"
                )));
            }
            let (head, tail) = rest.split_at(cut);
            frames.push(Self(head.to_owned()));
            rest = tail;
        }
        frames.push(Self(rest.to_owned()));
        Ok(frames)
    }

    /// `value` as the lens texts it frames into (FIX 11257): each at most
    /// `text_max` bytes whenever every Unicode scalar fits in `text_max`, cut on
    /// a character boundary, in order, so a text of any length is carried whole
    /// across them. A single scalar wider than `text_max` is emitted as its own
    /// frame so framing always makes progress; callers enforcing a strict byte
    /// bound should use [`Self::try_frames`]. An empty value is one empty text.
    #[must_use]
    pub fn frames(value: &str, text_max: usize) -> Vec<Self> {
        if value.is_empty() {
            return vec![Self(String::new())];
        }
        let mut frames = Vec::with_capacity(value.len() / text_max.max(1) + 1);
        let mut rest = value;
        while rest.len() > text_max {
            let mut cut = text_max;
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            if cut == 0 {
                cut = rest.chars().next().map_or(rest.len(), char::len_utf8);
            }
            let (head, tail) = rest.split_at(cut);
            frames.push(Self(head.to_owned()));
            rest = tail;
        }
        if !rest.is_empty() {
            frames.push(Self(rest.to_owned()));
        }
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
    fn a_text_past_the_old_ceiling_of_four_mebibytes_is_a_text() {
        let long = "a".repeat(4 * 1024 * 1024 + 1);
        assert_eq!(LensText::new(long.clone()).unwrap().as_str(), long);
        let read: LensText = serde_json::from_str(&format!("\"{long}\"")).unwrap();
        assert_eq!(read.as_str(), long);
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

    #[test]
    fn atom_frames_respects_small_text_max_below_four_bytes() {
        use crate::file::reframe_literals;
        use crate::wire::atom::{LensAtom, LensTextSpan};
        use crate::wire::bounds::{WireBounds, check_wire_bounds};

        let strs = |frames: Vec<LensText>| -> Vec<String> {
            frames.into_iter().map(String::from).collect()
        };

        assert_eq!(strs(LensText::frames("ab", 1)), vec!["a", "b"]);
        assert_eq!(strs(LensText::try_frames("ab", 1).unwrap()), vec!["a", "b"]);
        assert_eq!(strs(LensText::frames("abcd", 2)), vec!["ab", "cd"]);
        assert_eq!(strs(LensText::frames("abcd", 3)), vec!["abc", "d"]);
        assert_eq!(strs(LensText::try_frames("éa", 2).unwrap()), vec!["é", "a"]);
        assert_eq!(strs(LensText::try_frames("€a", 3).unwrap()), vec!["€", "a"]);
        assert_eq!(strs(LensText::try_frames("", 0).unwrap()), vec![""]);

        // Single scalars wider than text_max return an error in try_frames and progress in frames.
        assert!(LensText::try_frames("é", 1).is_err());
        assert!(LensText::try_frames("€", 2).is_err());
        assert!(LensText::try_frames("😀", 3).is_err());
        assert!(LensText::try_frames("a", 0).is_err());
        assert_eq!(strs(LensText::frames("éa", 1)), vec!["é", "a"]);

        // reframe_literals and check_wire_bounds agree when lens.text_max is 1..=3.
        for (input, text_max, expected) in [
            ("ab", 1, vec!["a", "b"]),
            ("abcd", 2, vec!["ab", "cd"]),
            ("abcd", 3, vec!["abc", "d"]),
        ] {
            let mut json = serde_json::json!({
                "kind": "text_block",
                "props": { "spans": [{ "type": "literal", "value": input }] }
            });
            reframe_literals(&mut json, text_max).expect("fitting scalars reframe cleanly");
            let atom: LensAtom = serde_json::from_value(json).expect("valid text block");
            let bounds = WireBounds {
                text_max,
                ..WireBounds::TODAY
            };
            check_wire_bounds(&atom, &bounds).expect("reframed spans pass check_wire_bounds");
            let LensAtom::TextBlock(block) = atom else {
                panic!("expected text_block");
            };
            let got: Vec<&str> = block
                .spans
                .iter()
                .map(|span| match span {
                    LensTextSpan::Literal(text) => text.as_str(),
                    LensTextSpan::Interpolation { .. } => "",
                })
                .collect();
            assert_eq!(got, expected);
        }

        let mut wide = serde_json::json!({
            "kind": "text_block",
            "props": { "spans": [{ "type": "literal", "value": "é" }] }
        });
        let refusal = reframe_literals(&mut wide, 1).expect_err("2-byte scalar exceeds text_max=1");
        assert_eq!(refusal.word, crate::words::OVER_BOUND);
    }
}
