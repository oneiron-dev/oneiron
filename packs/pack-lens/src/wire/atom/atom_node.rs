//! LensNode tree type with its Deserialize seeds: the tree decodes whole, at
//! any width or depth its codec reads (FIX 9900), and is validated once, at
//! its root.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/atom/atom_node.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, de, de::DeserializeSeed};

use super::{LensAtom, LensText};
use crate::wire::generated_ui::SelfUiBinding;
use crate::wire::validate::validate_lens_tree;
use crate::wire::wire_ids::{LensAtomId, LensHandleRef};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LensNode {
    pub id: LensAtomId,
    pub atom: LensAtom,
    #[serde(rename = "fallbackText")]
    pub fallback_text: LensText,
    #[serde(default)]
    pub bindings: Vec<LensHandleRef>,
    /// Declarative `$state` bindings; the wire key is literally `$bind`.
    #[serde(rename = "$bind", default)]
    pub state_bindings: Vec<SelfUiBinding>,
    #[serde(default)]
    pub children: Vec<LensNode>,
}

impl LensNode {
    #[must_use]
    pub fn new(id: LensAtomId, atom: LensAtom) -> Self {
        todo!()
    }

    #[must_use]
    pub fn with_fallback_text(id: LensAtomId, atom: LensAtom, fallback_text: LensText) -> Self {
        todo!()
    }
}

impl<'de> Deserialize<'de> for LensNode {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

/// One node and its subtree, unvalidated: the root's `Deserialize` validates
/// the whole tree once.
pub(in crate::wire) struct LensNodeSeed;

impl<'de> de::DeserializeSeed<'de> for LensNodeSeed {
    type Value = LensNode;

    fn deserialize<D>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

struct LensChildrenSeed;

impl<'de> de::DeserializeSeed<'de> for LensChildrenSeed {
    type Value = Vec<LensNode>;

    fn deserialize<D>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

struct LensChildrenVisitor;

impl<'de> de::Visitor<'de> for LensChildrenVisitor {
    type Value = Vec<LensNode>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }

    fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Self::Value, A::Error>
    where
        A: de::SeqAccess<'de>, {
        todo!()
    }
}
