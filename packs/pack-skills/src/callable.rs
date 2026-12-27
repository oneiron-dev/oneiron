// PORTED FROM crates/oneiron/src/skill/call.rs @ fc850abbb26 (lines 143-152, 184-262)
//! The callable's pure rules: whether a value lies within a call contract, the step a call hands its runner (the
//! arguments as one prelude line, then the stored file), and the sandbox tier its ancestry gives it.

use std::collections::BTreeSet;

use serde_json::Value as JsonValue;

/// The most ancestors a tier walk reads. Not a policy: it bounds the walk's own set.
pub const ANCESTRY_CEILING: usize = 1 << 20;

/// The sandbox tier a callable runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestTier {
    /// Taken from outside, or descended from what was.
    Foreign,
    /// Written here, and every ancestor too.
    FirstParty,
}

/// One version as the tier walk reads it: whether it was taken from outside, and its parent (the version an
/// optimizer revised, else the one it was forked from).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ancestor<K> {
    pub imported: bool,
    pub parent: Option<K>,
}

/// Why a tier walk failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierFault {
    /// An ancestor met twice.
    Cyclic,
    /// An ancestor that is not there.
    Missing,
    /// More ancestors than [`ANCESTRY_CEILING`].
    PastCeiling,
}

/// The tier of the callable `start`: foreign when it or any ancestor was taken from outside, so a wrapper written
/// here does not launder an imported script into the first-party tier (FIX 10150). The walk stops immediately with
/// `Ok(GuestTier::Foreign)` upon reaching an imported version without reading further ancestors, and returns
/// `Ok(GuestTier::FirstParty)` upon reaching a root with no imported ancestor. Otherwise it fails with
/// `Err(TierFault::PastCeiling)` if following another parent would exceed [`ANCESTRY_CEILING`],
/// `Err(TierFault::Cyclic)` on an ancestor met twice, or `Err(TierFault::Missing)` on a missing ancestor.
/// `ancestor_of` reads one version.
pub fn callable_tier<K: Ord + Clone>(
    start: &K,
    first: Ancestor<K>,
    mut ancestor_of: impl FnMut(&K) -> Option<Ancestor<K>>,
) -> Result<GuestTier, TierFault> {
    let mut visited = BTreeSet::from([start.clone()]);
    let mut current = first;
    loop {
        if current.imported {
            return Ok(GuestTier::Foreign);
        }
        let Some(parent) = current.parent else {
            return Ok(GuestTier::FirstParty);
        };
        if visited.len() >= ANCESTRY_CEILING {
            return Err(TierFault::PastCeiling);
        }
        if !visited.insert(parent.clone()) {
            return Err(TierFault::Cyclic);
        }
        current = ancestor_of(&parent).ok_or(TierFault::Missing)?;
    }
}

/// The arguments could not be written as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgumentsNotEncodable;

/// The step a call runs: its arguments as the runner's one prelude line, then its stored file. JSON writing embeds
/// the arguments safely as a JS expression; no host path or binary enters the guest.
pub fn callable_script(args: &JsonValue, source: &str) -> Result<String, ArgumentsNotEncodable> {
    let args = serde_json::to_string(args).map_err(|_| ArgumentsNotEncodable)?;
    Ok(format!("const skillArgs = {args};\n{source}"))
}

/// Whether `value` lies within the contract `shape`: a kind word (`string`, `number`, `integer`, `boolean`,
/// `object`, `array`, `null`), an object of exactly those fields, or a one-item array whose item every element
/// meets. Anything else is outside. Walks its own stack, so a contract of any depth or width is judged whole
/// (FIX 10156); the value is already parsed, so its size bounds the walk.
pub fn matches_shape(value: &JsonValue, shape: &JsonValue) -> bool {
    let mut pending = vec![(value, shape)];
    while let Some((value, shape)) = pending.pop() {
        let matched = match shape {
            JsonValue::String(kind) => match kind.as_str() {
                "string" => value.is_string(),
                "number" => value.is_number(),
                "integer" => value.is_i64() || value.is_u64(),
                "boolean" => value.is_boolean(),
                "object" => value.is_object(),
                "array" => value.is_array(),
                "null" => value.is_null(),
                _ => false,
            },
            JsonValue::Object(fields) => value.as_object().is_some_and(|actual| {
                actual.len() == fields.len()
                    && fields.iter().all(|(name, kind)| {
                        actual.get(name).is_some_and(|item| {
                            pending.push((item, kind));
                            true
                        })
                    })
            }),
            JsonValue::Array(items) if items.len() == 1 => value.as_array().is_some_and(|actual| {
                pending.extend(actual.iter().map(|item| (item, &items[0])));
                true
            }),
            _ => false,
        };
        if !matched {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A contract deeper than any recursion limit is judged whole (FIX 10156).
    #[test]
    fn a_contract_of_any_depth_is_judged_whole() {
        let nest = |mut value: JsonValue| {
            for _ in 0..10_000 {
                value = JsonValue::Array(vec![value]);
            }
            value
        };
        let (value, shape, wrong) = (nest(json!(1)), nest(json!("integer")), nest(json!("one")));
        assert!(matches_shape(&value, &shape));
        assert!(!matches_shape(&wrong, &shape));
        // serde_json drops deep values with recursion; leak them so the test proves the walk alone.
        std::mem::forget((value, shape, wrong));
    }

    #[test]
    fn an_object_contract_needs_exactly_its_fields() {
        let shape = json!({"a": "string", "b": ["number"]});
        assert!(matches_shape(&json!({"a": "x", "b": [1, 2.5]}), &shape));
        assert!(!matches_shape(&json!({"a": "x"}), &shape));
        assert!(!matches_shape(&json!({"a": "x", "b": [], "c": 1}), &shape));
        assert!(!matches_shape(&json!({"a": "x", "b": ["1"]}), &shape));
        assert!(!matches_shape(&json!([1]), &json!(["number", "number"])));
        assert!(!matches_shape(&json!(1), &json!("float")));
        assert!(!matches_shape(&json!(1), &json!(1)));
    }

    /// Any foreign ancestor makes the tier foreign, however deep; a cycle or a missing ancestor fails (FIX 10150).
    #[test]
    fn an_imported_ancestor_keeps_the_foreign_tier() {
        let local = |parent: Option<u32>| Ancestor { imported: false, parent };
        let chain = |n: u32| move |key: &u32| Some(if *key == n { Ancestor { imported: true, parent: None } } else { local(Some(key + 1)) });
        assert_eq!(callable_tier(&0, local(Some(1)), chain(50_000)), Ok(GuestTier::Foreign));
        assert_eq!(callable_tier(&0, local(None), chain(1)), Ok(GuestTier::FirstParty));
        assert_eq!(callable_tier(&0, Ancestor { imported: true, parent: Some(1) }, |_| None), Ok(GuestTier::Foreign));
        assert_eq!(callable_tier(&0, local(Some(1)), |key: &u32| Some(local(Some(key % 3)))), Err(TierFault::Cyclic));
        assert_eq!(callable_tier(&0, local(Some(1)), |_: &u32| None), Err(TierFault::Missing));
        assert_eq!(callable_tier(&0, local(Some(1)), |key: &u32| Some(local(Some(key + 1)))), Err(TierFault::PastCeiling));
    }
}
