// PORTED FROM crates/oneiron/src/skill/call.rs @ fc850abbb26 (lines 143-152, 184-262)
//! The callable's pure rules: whether a value lies within a call contract, the step a call hands its runner (the
//! arguments as one prelude line, then the stored file), and the sandbox tier its ancestry gives it.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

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

/// One version as the tier walk reads it: whether it was taken from outside, and its parents (the version an
/// optimizer revised or it was forked from, plus an optional second parent for a two-parent merge).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ancestor<K> {
    pub imported: bool,
    pub parent: Option<K>,
    pub also: Option<K>,
}

/// Why a tier walk failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierFault {
    /// A cycle in the ancestry graph.
    Cyclic,
    /// An ancestor that is not there.
    Missing,
    /// More ancestors than [`ANCESTRY_CEILING`].
    PastCeiling,
}

/// Three-color DFS mark for iterative two-parent DAG traversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Visiting,
    Done,
}

/// The tier of the callable `start`: foreign when it or any reachable ancestor (through `parent` or `also`) was taken
/// from outside, so a wrapper or merge written here does not launder an imported script into the first-party tier
/// (FIX 10150). Uses an iterative three-color DFS bounded by [`ANCESTRY_CEILING`]: stops immediately with
/// `Ok(GuestTier::Foreign)` upon reaching an imported version without reading further ancestors, skips already-finished
/// (`Done`) ancestors so DAG diamond reconvergence succeeds, and returns `Ok(GuestTier::FirstParty)` once every
/// reachable ancestor is local. Fails with `Err(TierFault::Cyclic)` on meeting a `Visiting` ancestor on the active
/// stack, `Err(TierFault::Missing)` on a missing reachable ancestor before `Foreign` is reached, or
/// `Err(TierFault::PastCeiling)` if exploring a new ancestor would exceed [`ANCESTRY_CEILING`].
/// `ancestor_of` reads one version.
pub fn callable_tier<K: Ord + Clone>(
    start: &K,
    first: Ancestor<K>,
    mut ancestor_of: impl FnMut(&K) -> Option<Ancestor<K>>,
) -> Result<GuestTier, TierFault> {
    if first.imported {
        return Ok(GuestTier::Foreign);
    }
    if first.parent.is_none() && first.also.is_none() {
        return Ok(GuestTier::FirstParty);
    }
    let mut marks = BTreeMap::from([(start.clone(), Mark::Visiting)]);
    let mut seen: usize = 1;
    let mut stack = vec![(start.clone(), first.parent, first.also)];
    while let Some(top) = stack.last_mut() {
        let Some(next) = top.1.take().or_else(|| top.2.take()) else {
            if let Some((key, _, _)) = stack.pop() {
                marks.insert(key, Mark::Done);
            }
            continue;
        };
        let slot = match marks.entry(next) {
            Entry::Occupied(entry) if *entry.get() == Mark::Visiting => {
                return Err(TierFault::Cyclic);
            }
            Entry::Occupied(_) => continue,
            Entry::Vacant(slot) => slot,
        };
        if seen >= ANCESTRY_CEILING {
            return Err(TierFault::PastCeiling);
        }
        let ancestor = ancestor_of(slot.key()).ok_or(TierFault::Missing)?;
        if ancestor.imported {
            return Ok(GuestTier::Foreign);
        }
        seen += 1;
        if ancestor.parent.is_none() && ancestor.also.is_none() {
            slot.insert(Mark::Done);
            continue;
        }
        let key = slot.key().clone();
        slot.insert(Mark::Visiting);
        stack.push((key, ancestor.parent, ancestor.also));
    }
    Ok(GuestTier::FirstParty)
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

    type Node = Ancestor<usize>;

    fn local(parent: Option<usize>, also: Option<usize>) -> Node {
        Ancestor {
            imported: false,
            parent,
            also,
        }
    }

    fn tier(graph: &[Node]) -> Result<GuestTier, TierFault> {
        callable_tier(&0, graph[0].clone(), |id| graph.get(*id).cloned())
    }

    #[test]
    fn an_imported_ancestor_keeps_the_foreign_tier() {
        let chain = |id: &usize| local(Some(id + 1), None);
        let foreign = Node {
            imported: true,
            ..chain(&0)
        };
        assert_eq!(tier(&[foreign.clone()]), Ok(GuestTier::Foreign));
        let deep = callable_tier(&0, chain(&0), |id| {
            Some(if *id == 50_000 {
                foreign.clone()
            } else {
                chain(id)
            })
        });
        assert_eq!(deep, Ok(GuestTier::Foreign));
        let endless = callable_tier(&0, chain(&0), |id| Some(chain(id)));
        assert_eq!(endless, Err(TierFault::PastCeiling));

        // Forty layers of shared parents represent a trillion paths.
        let mut reads = 0;
        let layers = callable_tier(&0, local(Some(1), Some(2)), |id| {
            reads += 1;
            let next = ((id - 1) / 2 + 1) * 2 + 1;
            Some(if next > 80 {
                local(None, None)
            } else {
                local(Some(next), Some(next + 1))
            })
        });
        assert_eq!(layers, Ok(GuestTier::FirstParty));
        assert_eq!(reads, 80);
    }

    #[test]
    fn up7_fix_hold_callable_tier_follows_also_diamond_and_faults() {
        use GuestTier::{FirstParty, Foreign};
        use TierFault::{Cyclic, Missing};
        let leaf = || local(None, None);
        let parent = |id| local(Some(id), None);
        let also = |id| local(None, Some(id));
        let both = |a, b| local(Some(a), Some(b));
        let import = |node: Node| Node {
            imported: true,
            ..node
        };
        assert_eq!(tier(&[leaf()]), Ok(FirstParty));
        assert_eq!(tier(&[both(1, 1), leaf()]), Ok(FirstParty));
        assert_eq!(tier(&[both(1, 2), leaf(), import(parent(99))]), Ok(Foreign));
        assert_eq!(tier(&[both(2, 1), leaf(), import(also(99))]), Ok(Foreign));
        assert_eq!(tier(&[both(1, 99), import(leaf())]), Ok(Foreign));
        let deep = [
            both(1, 2),
            leaf(),
            both(3, 4),
            leaf(),
            parent(5),
            import(leaf()),
        ];
        assert_eq!(tier(&deep), Ok(Foreign));
        assert_eq!(tier(&[parent(1)]), Err(Missing));
        assert_eq!(tier(&[also(2)]), Err(Missing));
        assert_eq!(tier(&[both(1, 2), leaf()]), Err(Missing));
        assert_eq!(tier(&[parent(1), parent(1)]), Err(Cyclic));
        assert_eq!(tier(&[also(0)]), Err(Cyclic));
        assert_eq!(tier(&[both(1, 2), leaf(), also(0)]), Err(Cyclic));
        assert_eq!(tier(&[also(1), parent(2), also(1)]), Err(Cyclic));
        let mut diamond = [both(1, 2), parent(3), parent(3), leaf()];
        let mut reads = [0; 4];
        let result = callable_tier(&0, diamond[0].clone(), |id| {
            reads[*id] += 1;
            Some(diamond[*id].clone())
        });
        assert_eq!(result, Ok(FirstParty));
        assert_eq!(reads, [0, 1, 1, 1]);
        diamond[3].imported = true;
        assert_eq!(tier(&diamond), Ok(Foreign));
    }

    // Transitive closure is independent of the tier walk's traversal order.
    fn closure(nodes: &[Node]) -> Vec<Vec<bool>> {
        let n = nodes.len();
        let mut reach = vec![vec![false; n]; n];
        for (i, node) in nodes.iter().enumerate() {
            for next in [node.parent, node.also].into_iter().flatten() {
                reach[i][next] = true;
            }
        }
        for k in 0..n {
            for i in 0..n {
                if reach[i][k] {
                    for j in 0..n {
                        reach[i][j] |= reach[k][j];
                    }
                }
            }
        }
        reach
    }

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn callable_tier_dag_law_is_order_independent_and_matches_reachability(
            specs in prop::collection::vec(any::<(bool, Option<u8>, Option<u8>)>(), 1..=12)
        ) {
            let n = specs.len();
            let mut nodes: Vec<_> = specs.into_iter().enumerate()
                .map(|(i, (imported, p, a))| {
                    let remaining = n - 1 - i;
                    let forward = |v: u8| (remaining > 0).then(|| i + 1 + usize::from(v) % remaining);
                    Node { imported, parent: p.and_then(forward), also: a.and_then(forward) }
                })
                .collect();
            let reach = closure(&nodes);
            let foreign = nodes.iter().enumerate()
                .any(|(i, node)| node.imported && (i == 0 || reach[0][i]));
            let expected = Ok(if foreign { GuestTier::Foreign } else { GuestTier::FirstParty });
            prop_assert_eq!(tier(&nodes), expected);
            for node in &mut nodes {
                std::mem::swap(&mut node.parent, &mut node.also);
            }
            prop_assert_eq!(tier(&nodes), expected);
        }

        #[test]
        fn callable_tier_detects_every_reachable_cycle_on_local_graphs(
            specs in prop::collection::vec(any::<(Option<u8>, Option<u8>)>(), 1..=10)
        ) {
            let n = specs.len();
            let edge = |v: u8| usize::from(v) % n;
            let nodes: Vec<_> = specs.into_iter().map(|(p, a)| local(p.map(edge), a.map(edge))).collect();
            let reach = closure(&nodes);
            let cyclic = (0..n).any(|u| (u == 0 || reach[0][u]) && reach[u][u]);
            let expected = if cyclic { Err(TierFault::Cyclic) } else { Ok(GuestTier::FirstParty) };
            prop_assert_eq!(tier(&nodes), expected);
        }
    }
}
