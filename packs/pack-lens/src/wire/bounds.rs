//! The three bounds of the wire, handed in as one value. Their numbers are Settings of the pack
//! (`lens.text_max`, `lens.token_max`, `lens.prop_expression_depth`), not set by default: a bound nobody set is
//! `usize::MAX`. The old wire held them as constants.
//!
//! A decode cannot be handed a value, so the bounds are held in two steps:
//! 1. while a type decodes or is constructed it holds [`WireBounds::CEILING`]: how deep an expression nests, so that no
//!    file a stranger hands in crashes the reader. A text and a token have no ceiling in code;
//! 2. every door of the pack then calls [`check_wire_bounds`] on what it decoded, with the Settings' values.
//!
//! [`check_wire_bounds`] finds every bounded part by itself: a text, a token, a `$state` path and a component's
//! props each serialize as a newtype struct of a name below, which JSON and postcard write as the bare value.

use crate::wire::generated_ui::validate_prop_expressions;
use crate::{Error, Result, keys};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use serde::ser::{self, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt::Display;

/// The bounds in force for one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    /// The old wire's numbers, a set of bounds an Owner may set; the text's is also the size of the spans a long
    /// literal decodes into, all of which are kept.
    pub const TODAY: WireBounds = WireBounds { text_max: 16 * 1024, token_max: 128, prop_expression_depth: 8 };
    /// The ceiling in code, held while a value decodes: the nesting alone. A Setting above it has no effect. A text and
    /// a token have none: their Settings alone bind.
    pub const CEILING: WireBounds = WireBounds {
        text_max: usize::MAX,
        token_max: usize::MAX,
        prop_expression_depth: 64,
    };
}

/// One immutable snapshot of the pack's ceilings, shared by admission and replay.
/// Older callers supplying just WireBounds inherit today's seeds for the other limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LensLimits {
    pub wire: WireBounds,
    pub card_rows_max: usize,
    pub card_bytes_max: usize,
    pub file_bytes_max: usize,
    pub file_reads_max: usize,
    pub surface_primitives_max: usize,
    pub surface_components_max: usize,
    pub stream_text_bytes_max: usize,
    pub patch_copied_values_max: usize,
    pub patch_ops_max: usize,
    pub drawing_nodes_max: usize,
    pub drawing_path_bytes_max: usize,
    pub drawing_filters_max: usize,
    pub expression_work_max: usize,
}

impl LensLimits {
    pub const SEED: Self = Self {
        wire: WireBounds::CEILING,
        card_rows_max: 4_096,
        card_bytes_max: 67_108_864,
        file_bytes_max: 8_388_608,
        file_reads_max: 4_096,
        surface_primitives_max: 256,
        surface_components_max: 1_024,
        stream_text_bytes_max: 4_194_304,
        patch_copied_values_max: 1_048_576,
        patch_ops_max: 4_096,
        drawing_nodes_max: 4_096,
        drawing_path_bytes_max: 1_048_576,
        drawing_filters_max: 64,
        expression_work_max: 10_000,
    };

    pub fn resolve(settings: &BTreeMap<Name, Value>) -> Self {
        let mut limits = Self::SEED;
        let read = |key: Name, seed| match settings.get(&key) {
            None => seed,
            Some(Value::Absent) => usize::MAX,
            Some(value) => value
                .as_int()
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0),
        };
        limits.wire.text_max = read(keys::TEXT_MAX, usize::MAX);
        limits.wire.token_max = read(keys::TOKEN_MAX, usize::MAX);
        let depth = WireBounds::CEILING.prop_expression_depth;
        limits.wire.prop_expression_depth = read(keys::PROP_EXPRESSION_DEPTH, depth).min(depth);
        limits.card_rows_max = read(keys::CARD_ROWS_MAX, limits.card_rows_max);
        limits.card_bytes_max = read(keys::CARD_BYTES_MAX, limits.card_bytes_max);
        limits.file_bytes_max = read(keys::FILE_BYTES_MAX, limits.file_bytes_max);
        limits.file_reads_max = read(keys::FILE_READS_MAX, limits.file_reads_max);
        limits.surface_primitives_max =
            read(keys::SURFACE_PRIMITIVES_MAX, limits.surface_primitives_max);
        limits.surface_components_max =
            read(keys::SURFACE_COMPONENTS_MAX, limits.surface_components_max);
        limits.stream_text_bytes_max =
            read(keys::STREAM_TEXT_BYTES_MAX, limits.stream_text_bytes_max);
        limits.patch_copied_values_max = read(
            keys::PATCH_COPIED_VALUES_MAX,
            limits.patch_copied_values_max,
        );
        limits.patch_ops_max = read(keys::PATCH_OPS_MAX, limits.patch_ops_max);
        limits.drawing_nodes_max = read(keys::DRAWING_NODES_MAX, limits.drawing_nodes_max);
        limits.drawing_path_bytes_max =
            read(keys::DRAWING_PATH_BYTES_MAX, limits.drawing_path_bytes_max);
        limits.drawing_filters_max = read(keys::DRAWING_FILTERS_MAX, limits.drawing_filters_max);
        limits.expression_work_max = read(keys::EXPRESSION_WORK_MAX, limits.expression_work_max);
        limits
    }

    pub fn check<T: Serialize + ?Sized>(&self, value: &T) -> Result<()> {
        self.remaining_work(value, self.expression_work_max)
            .map(|_| ())
    }

    /// When elements arrive separately, only a successful push commits this remainder.
    pub(crate) fn remaining_work<T: Serialize + ?Sized>(
        &self,
        value: &T,
        work_left: usize,
    ) -> Result<usize> {
        let mut walk = Walk {
            bounds: self,
            part: None,
            work_left,
        };
        value
            .serialize(&mut walk)
            .map_err(|Over(why)| Error::InvalidConfig(why))?;
        Ok(walk.work_left)
    }
}

impl From<&WireBounds> for LensLimits {
    fn from(wire: &WireBounds) -> Self {
        Self {
            wire: *wire,
            ..Self::SEED
        }
    }
}

impl From<&LensLimits> for LensLimits {
    fn from(limits: &LensLimits) -> Self {
        *limits
    }
}

pub(crate) fn within(key: Name, max: usize, actual: usize) -> std::result::Result<(), Refusal> {
    if actual > max {
        return Err(Refusal::new(
            crate::words::OVER_BOUND,
            format!("{actual} exceeds {key} ({max})"),
        ));
    }
    Ok(())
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
    LensLimits::from(bounds).check(value)
}

/// The walk over a value as it serializes: it writes nothing and stops at the first part over its bound.
struct Walk<'a> {
    bounds: &'a LensLimits,
    /// The newtype the walk is inside of, until its text is seen.
    part: Option<&'static str>,
    work_left: usize,
}

#[derive(Debug)]
struct Over(String);

impl Display for Over {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Over {}

impl ser::Error for Over {
    fn custom<T: Display>(why: T) -> Over {
        Over(why.to_string())
    }
}

macro_rules! pass {
    ($($method:ident: $type:ty),*) => {$(
        fn $method(self, _: $type) -> std::result::Result<(), Over> {
            Ok(())
        }
    )*};
}

macro_rules! walk_parts {
    ($($trait:ident: $($method:ident),+;)*) => {$(
        impl ser::$trait for &mut Walk<'_> {
            type Ok = ();
            type Error = Over;
            $(fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> std::result::Result<(), Over> {
                value.serialize(&mut **self)
            })+
            fn end(self) -> std::result::Result<(), Over> {
                Ok(())
            }
        }
    )*};
}

walk_parts! {
    SerializeSeq: serialize_element;
    SerializeTuple: serialize_element;
    SerializeTupleStruct: serialize_field;
    SerializeTupleVariant: serialize_field;
    SerializeMap: serialize_key, serialize_value;
}

macro_rules! walk_fields {
    ($($trait:ident),*) => {$(
        impl ser::$trait for &mut Walk<'_> {
            type Ok = ();
            type Error = Over;
            fn serialize_field<T: Serialize + ?Sized>(&mut self, _: &'static str, value: &T) -> std::result::Result<(), Over> {
                value.serialize(&mut **self)
            }
            fn end(self) -> std::result::Result<(), Over> {
                Ok(())
            }
        }
    )*};
}

walk_fields!(SerializeStruct, SerializeStructVariant);

impl<'w> Serializer for &'w mut Walk<'_> {
    type Ok = ();
    type Error = Over;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    pass!(serialize_bool: bool, serialize_i8: i8, serialize_i16: i16, serialize_i32: i32, serialize_i64: i64, serialize_u8: u8, serialize_u16: u16, serialize_u32: u32, serialize_u64: u64, serialize_f32: f32, serialize_f64: f64, serialize_char: char, serialize_bytes: &[u8], serialize_unit_struct: &'static str);

    fn serialize_str(self, text: &str) -> std::result::Result<(), Over> {
        let (max, what, key) = match self.part.take() {
            Some(NEWTYPE_TEXT) => (self.bounds.text_max, "a lens text", "lens.text_max"),
            Some(NEWTYPE_TOKEN) => (self.bounds.token_max, "a lens token", "lens.token_max"),
            Some(NEWTYPE_STATE_PATH) => (self.bounds.token_max.saturating_add(STATE_PATH_PREFIX_BYTES), "a $state patch path", "lens.token_max"),
            _ => return Ok(()),
        };
        match text.len() > max {
            true => Err(Over(format!("{what} of {} bytes is over the {max} bytes that the Setting {key} allows", text.len()))),
            false => Ok(()),
        }
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, name: &'static str, value: &T) -> std::result::Result<(), Over> {
        if name == NEWTYPE_PROPS {
            let props = serde_json::to_value(value).map_err(|why| Over(why.to_string()))?;
            if let Some(data) = props.get("drawing")
                && let Ok(drawing) =
                    <super::generated_ui::Drawing as serde::Deserialize>::deserialize(data)
            {
                drawing
                    .validate(self.bounds)
                    .map_err(|why| Over(why.to_string()))?;
            }
            super::validate::charge_prop_work(&props, &mut self.work_left)
                .map_err(|why| Over(why.to_string()))?;
            return validate_prop_expressions(&props, self.bounds.prop_expression_depth).map_err(
                |why| {
                    Over(format!(
                        "{why}: the Setting lens.prop_expression_depth allows {}",
                        self.bounds.prop_expression_depth
                    ))
                },
            );
        }
        self.part = Some(name);
        let walked = value.serialize(&mut *self);
        self.part = None;
        walked
    }

    fn serialize_none(self) -> std::result::Result<(), Over> {
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> std::result::Result<(), Over> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> std::result::Result<(), Over> {
        Ok(())
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> std::result::Result<(), Over> {
        Ok(())
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, _: u32, _: &'static str, value: &T) -> std::result::Result<(), Over> {
        value.serialize(self)
    }
    fn serialize_seq(self, _: Option<usize>) -> std::result::Result<Self, Over> {
        Ok(self)
    }
    fn serialize_tuple(self, _: usize) -> std::result::Result<Self, Over> {
        Ok(self)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> std::result::Result<Self, Over> {
        Ok(self)
    }
    fn serialize_tuple_variant(self, _: &'static str, _: u32, _: &'static str, _: usize) -> std::result::Result<Self, Over> {
        Ok(self)
    }
    fn serialize_map(self, _: Option<usize>) -> std::result::Result<Self, Over> {
        Ok(self)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> std::result::Result<Self, Over> {
        Ok(self)
    }
    fn serialize_struct_variant(self, _: &'static str, _: u32, _: &'static str, _: usize) -> std::result::Result<Self, Over> {
        Ok(self)
    }
}

impl std::ops::Deref for LensLimits {
    type Target = WireBounds;
    fn deref(&self) -> &WireBounds {
        &self.wire
    }
}

impl LensLimits {
    pub(crate) fn card(
        &self,
        card_rows: usize,
        card_bytes: usize,
    ) -> std::result::Result<(), Refusal> {
        within(keys::CARD_ROWS_MAX, self.card_rows_max, card_rows)?;
        within(keys::CARD_BYTES_MAX, self.card_bytes_max, card_bytes)
    }

    pub(crate) fn surface(
        &self,
        primitives: usize,
        components: usize,
    ) -> std::result::Result<(), Refusal> {
        within(keys::SURFACE_PRIMITIVES_MAX, self.surface_primitives_max, primitives)?;
        within(keys::SURFACE_COMPONENTS_MAX, self.surface_components_max, components)
    }

    pub(crate) fn file(
        &self,
        file_bytes: usize,
        file_reads: usize,
    ) -> std::result::Result<(), Refusal> {
        within(keys::FILE_BYTES_MAX, self.file_bytes_max, file_bytes)?;
        within(keys::FILE_READS_MAX, self.file_reads_max, file_reads)
    }
}
