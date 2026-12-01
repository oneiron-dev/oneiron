// PORTED FROM crates/oneiron-lens-wire/src/lens/atom/atom_node.rs @ fc850abbb26
//! LensNode tree type with its Deserialize seeds: the tree decodes whole, at
//! any width or depth its codec reads (FIX 9900), and is validated once, at
//! its root.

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
        let fallback_text = atom.default_fallback_text();
        Self::with_fallback_text(id, atom, fallback_text)
    }

    #[must_use]
    pub fn with_fallback_text(id: LensAtomId, atom: LensAtom, fallback_text: LensText) -> Self {
        Self {
            id,
            atom,
            fallback_text,
            bindings: Vec::new(),
            state_bindings: Vec::new(),
            children: Vec::new(),
        }
    }
}

impl<'de> Deserialize<'de> for LensNode {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let node = LensNodeSeed.deserialize(deserializer)?;
        validate_lens_tree(&node).map_err(de::Error::custom)?;
        Ok(node)
    }
}

/// One node and its subtree, unvalidated: the root's `Deserialize` validates
/// the whole tree once.
pub(in crate::wire) struct LensNodeSeed;

impl<'de> de::DeserializeSeed<'de> for LensNodeSeed {
    type Value = LensNode;

    fn deserialize<D>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "camelCase")]
        enum Field {
            Id,
            Atom,
            FallbackText,
            Bindings,
            #[serde(rename = "$bind")]
            StateBindings,
            Children,
        }

        struct LensNodeVisitor;

        impl<'de> de::Visitor<'de> for LensNodeVisitor {
            type Value = LensNode;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("lens node")
            }

            fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::MapAccess<'de>,
            {
                let mut id = None;
                let mut atom = None;
                let mut fallback_text = None;
                let mut bindings = None;
                let mut state_bindings = None;
                let mut children = None;

                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::Id => {
                            if id.is_some() {
                                return Err(de::Error::duplicate_field("id"));
                            }
                            id = Some(map.next_value::<LensAtomId>()?);
                        }
                        Field::Atom => {
                            if atom.is_some() {
                                return Err(de::Error::duplicate_field("atom"));
                            }
                            atom = Some(map.next_value::<LensAtom>()?);
                        }
                        Field::FallbackText => {
                            if fallback_text.is_some() {
                                return Err(de::Error::duplicate_field("fallbackText"));
                            }
                            fallback_text = Some(map.next_value::<LensText>()?);
                        }
                        Field::Bindings => {
                            if bindings.is_some() {
                                return Err(de::Error::duplicate_field("bindings"));
                            }
                            bindings = Some(map.next_value::<Vec<LensHandleRef>>()?);
                        }
                        Field::StateBindings => {
                            if state_bindings.is_some() {
                                return Err(de::Error::duplicate_field("$bind"));
                            }
                            state_bindings = Some(map.next_value::<Vec<SelfUiBinding>>()?);
                        }
                        Field::Children => {
                            if children.is_some() {
                                return Err(de::Error::duplicate_field("children"));
                            }
                            children = Some(map.next_value_seed(LensChildrenSeed)?);
                        }
                    }
                }

                Ok(LensNode {
                    id: id.ok_or_else(|| de::Error::missing_field("id"))?,
                    atom: atom.ok_or_else(|| de::Error::missing_field("atom"))?,
                    fallback_text: fallback_text
                        .ok_or_else(|| de::Error::missing_field("fallbackText"))?,
                    bindings: bindings.unwrap_or_default(),
                    state_bindings: state_bindings.unwrap_or_default(),
                    children: children.unwrap_or_default(),
                })
            }

            fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                let id = seq
                    .next_element::<LensAtomId>()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let atom = seq
                    .next_element::<LensAtom>()?
                    .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                let fallback_text = seq
                    .next_element::<LensText>()?
                    .ok_or_else(|| de::Error::invalid_length(2, &self))?;
                let bindings = seq
                    .next_element::<Vec<LensHandleRef>>()?
                    .unwrap_or_default();
                let state_bindings = seq
                    .next_element::<Vec<SelfUiBinding>>()?
                    .unwrap_or_default();
                let children = seq.next_element_seed(LensChildrenSeed)?.unwrap_or_default();
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(6, &self));
                }

                Ok(LensNode {
                    id,
                    atom,
                    fallback_text,
                    bindings,
                    state_bindings,
                    children,
                })
            }
        }

        deserializer.deserialize_struct(
            "LensNode",
            &[
                "id",
                "atom",
                "fallbackText",
                "bindings",
                "$bind",
                "children",
            ],
            LensNodeVisitor,
        )
    }
}

struct LensChildrenSeed;

impl<'de> de::DeserializeSeed<'de> for LensChildrenSeed {
    type Value = Vec<LensNode>;

    fn deserialize<D>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_seq(LensChildrenVisitor)
    }
}

struct LensChildrenVisitor;

impl<'de> de::Visitor<'de> for LensChildrenVisitor {
    type Value = Vec<LensNode>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("lens node children")
    }

    fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Self::Value, A::Error>
    where
        A: de::SeqAccess<'de>,
    {
        let mut children = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(16));
        while let Some(child) = seq.next_element_seed(LensNodeSeed)? {
            children.push(child);
        }
        Ok(children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use serde_json::{Value, json};

    fn text_node(id: &str) -> Value {
        json!({
            "id": id,
            "atom": { "kind": "text_block", "props": { "spans": [{ "type": "literal", "value": "hi" }] } },
            "fallbackText": "hi",
        })
    }

    fn decode(value: &Value) -> Result<LensNode, String> {
        serde_json::from_value::<LensNode>(value.clone()).map_err(|error| error.to_string())
    }

    #[test]
    fn fix_9900_a_wide_and_a_deep_tree_decode_whole_and_validate_once() {
        let mut wide = text_node("root");
        wide["children"] = Value::Array((0..5_000).map(|i| text_node(&format!("child-{i}"))).collect());
        assert_eq!(decode(&wide).unwrap().children.len(), 5_000);

        let mut deep = text_node("leaf");
        for depth in 0..40 {
            let mut parent = text_node(&format!("level-{depth}"));
            parent["children"] = json!([deep]);
            deep = parent;
        }
        let node = decode(&deep).unwrap();
        // The tree's own walk keeps its stack on the heap.
        assert_eq!(validate_lens_tree(&node), Ok(()));
    }

    #[test]
    fn a_tree_refuses_a_duplicate_node_id_anywhere() {
        let mut root = text_node("same");
        let mut middle = text_node("middle");
        middle["children"] = json!([text_node("same")]);
        root["children"] = json!([middle]);
        assert!(decode(&root).unwrap_err().contains("generated lens nodes must not contain duplicate ids"));
    }

    #[test]
    fn a_node_refuses_an_empty_fallback_text_and_a_duplicate_field() {
        let mut node = text_node("n");
        node["fallbackText"] = json!("   ");
        assert!(decode(&node).unwrap_err().contains("lens node fallbackText must not be empty"));
        let twice = r#"{"id":"a","id":"b","atom":{"kind":"text_block","props":{"spans":[{"type":"literal","value":"x"}]}},"fallbackText":"x"}"#;
        assert!(serde_json::from_str::<LensNode>(twice).unwrap_err().to_string().contains("duplicate field `id`"));
    }

    fn result_set_node(id: &str, handles: &[&str], row_handle: &str, actions: &[&str]) -> Value {
        json!({
            "id": id,
            "atom": { "kind": "result_set", "props": {
                "rows": [{ "id": "row-1", "label": "Row", "target_handle": row_handle }],
                "select_all": { "mode": "disabled" },
                "action_bar": actions,
            } },
            "fallbackText": "rows",
            "bindings": handles.iter().map(|name| json!({ "name": name, "role": "query_result" })).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn a_result_set_row_names_a_handle_its_own_node_declared_exactly_once() {
        assert!(decode(&result_set_node("rs", &["h"], "h", &[])).is_ok());
        for handles in [&[][..], &["h", "h"][..], &["other"][..]] {
            assert!(
                decode(&result_set_node("rs", handles, "h", &[]))
                    .unwrap_err()
                    .contains("result set handles must be declared exactly once by their own node"),
                "{handles:?}"
            );
        }
        // A handle another node declared does not count for this one.
        let mut root = result_set_node("rs", &[], "h", &[]);
        root["children"] = json!([result_set_node("child", &["h"], "h", &[])]);
        assert!(decode(&root).is_err());
    }

    #[test]
    fn an_action_id_is_allowlisted_by_at_most_one_result_set_in_the_tree() {
        let mut root = result_set_node("rs-1", &["h"], "h", &["act.archive"]);
        root["children"] = json!([result_set_node("rs-2", &["h"], "h", &["act.archive"])]);
        assert_eq!(
            validate_lens_tree(&LensNodeSeed.deserialize(root).unwrap()),
            Err(Error::InvalidConfig(
                "generated-ui result set action ids must be allowlisted by at most one atom".into()
            ))
        );
    }

    /// From the old crates/oneiron/src/lens/tests/atom_fuzz.rs: an unknown kind is refused even when its props
    /// would be valid for a known kind.
    #[test]
    fn an_unknown_atom_kind_is_refused_even_with_valid_props() {
        for mut node in [text_node("n"), result_set_node("rs", &["h"], "h", &[])] {
            assert!(decode(&node).is_ok());
            node["atom"]["kind"] = json!("unknown_kind_33e4");
            assert!(decode(&node).is_err());
        }
    }

    proptest::proptest! {
        /// From the old atom_fuzz.rs: a mutated tree (a flipped bit, a byte cut, inserted or dropped) is
        /// decoded or refused, never a panic; what decodes is a valid tree.
        #[test]
        fn a_mutated_tree_is_decoded_or_refused_never_a_panic(
            position in 0usize..4096, byte in proptest::prelude::any::<u8>(), operation in 0u8..4,
        ) {
            let mut root = text_node("root");
            root["children"] = json!([result_set_node("rs", &["h"], "h", &["act.archive"]), text_node("leaf")]);
            let mut bytes = serde_json::to_vec(&root).unwrap();
            let at = position % bytes.len();
            match operation {
                0 => bytes[at] ^= 1 << (byte % 8),
                1 => { bytes.remove(at); }
                2 => bytes.insert(at, byte),
                _ => bytes.truncate(at),
            }
            if let Ok(node) = serde_json::from_slice::<LensNode>(&bytes) {
                proptest::prop_assert_eq!(validate_lens_tree(&node), Ok(()));
            }
        }
    }
}
