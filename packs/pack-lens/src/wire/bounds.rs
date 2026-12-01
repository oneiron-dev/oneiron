//! The three bounds of the wire, handed in as one value. Their numbers are Settings of the pack
//! (`lens.text_max`, `lens.token_max`, `lens.prop_expression_depth`); the old wire held them as constants.
//!
//! A decode cannot be handed a value, so the bounds are held in two steps:
//! 1. while a type decodes or is constructed it holds [`WireBounds::CEILING`], a ceiling in code that keeps the
//!    process alive and is no policy;
//! 2. every door of the pack then calls [`check_wire_bounds`] on what it decoded, with the Settings' values.
//!
//! [`check_wire_bounds`] finds every bounded part by itself: a text, a token, a `$state` path and a component's
//! props each serialize as a newtype struct of a name below, which JSON and postcard write as the bare value.

use crate::Result;
use serde::Serialize;

/// The bounds in force for one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireBounds {
    /// The most bytes of one text leaf (`lens.text_max`).
    pub text_max: usize,
    /// The most bytes of one wire token (`lens.token_max`); a `$state` patch path may be
    /// [`STATE_PATH_PREFIX_BYTES`] more.
    pub token_max: usize,
    /// How deep a property expression may nest (`lens.prop_expression_depth`).
    pub prop_expression_depth: usize,
}

impl WireBounds {
    /// Today's numbers: the defaults of the three keys.
    pub const TODAY: WireBounds = WireBounds { text_max: 16 * 1024, token_max: 128, prop_expression_depth: 8 };
    /// The ceiling in code, held while a value decodes. A Setting above it has no effect.
    pub const CEILING: WireBounds = WireBounds { text_max: 4 * 1024 * 1024, token_max: 4 * 1024, prop_expression_depth: 64 };
}

/// The bytes a `$state` patch path is longer than a token: the pointer prefix `/$state/`.
pub const STATE_PATH_PREFIX_BYTES: usize = 8;

/// The newtype names by which [`check_wire_bounds`] knows a bounded part. A `Serialize` impl of the wire writes
/// `serializer.serialize_newtype_struct(NEWTYPE_TEXT, self.as_str())`, and so on.
pub const NEWTYPE_TEXT: &str = "LensText";
pub const NEWTYPE_TOKEN: &str = "LensToken";
pub const NEWTYPE_STATE_PATH: &str = "LensStatePath";
pub const NEWTYPE_PROPS: &str = "LensProps";

/// Every text, token, `$state` path and property expression of `value` is within `bounds`; else the refusal names
/// the Setting that holds the bound.
pub fn check_wire_bounds<T: Serialize + ?Sized>(value: &T, bounds: &WireBounds) -> Result<()> {
    let _ = (value, bounds);
    todo!()
}
