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

    /// Any foreign ancestor makes the tier foreign, however deep; a cycle or a missing ancestor fails (FIX 10150).
    #[test]
    fn an_imported_ancestor_keeps_the_foreign_tier() {
        let local = |parent: Option<u32>| Ancestor {
            imported: false,
            parent,
            also: None,
        };
        let chain = |n: u32| {
            move |key: &u32| {
                Some(if *key == n {
                    Ancestor {
                        imported: true,
                        parent: None,
                        also: None,
                    }
                } else {
                    local(Some(key + 1))
                })
            }
        };
        assert_eq!(callable_tier(&0, local(Some(1)), chain(50_000)), Ok(GuestTier::Foreign));
        assert_eq!(callable_tier(&0, local(None), chain(1)), Ok(GuestTier::FirstParty));
        let imported_first = Ancestor {
            imported: true,
            parent: Some(1),
            also: None,
        };
        assert_eq!(callable_tier(&0, imported_first, |_| None), Ok(GuestTier::Foreign));
        assert_eq!(callable_tier(&0, local(Some(1)), |key: &u32| Some(local(Some(key % 3)))), Err(TierFault::Cyclic));
        assert_eq!(callable_tier(&0, local(Some(1)), |_: &u32| None), Err(TierFault::Missing));
        assert_eq!(callable_tier(&0, local(Some(1)), |key: &u32| Some(local(Some(key + 1)))), Err(TierFault::PastCeiling));
    }

    #[test]
    fn up7_fix_hold_callable_tier_follows_also_diamond_and_faults() {
        let node = |imported: bool, parent: Option<u32>, also: Option<u32>| Ancestor {
            imported,
            parent,
            also,
        };
        let lookup = |entries: &[(u32, Ancestor<u32>)]| {
            let map: BTreeMap<u32, Ancestor<u32>> = entries.iter().cloned().collect();
            move |key: &u32| map.get(key).cloned()
        };

        // parent: local, also: foreign -> Foreign (and stops immediately without reading missing grandparent 99).
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(1), Some(2)),
                lookup(&[
                    (1, node(false, None, None)),
                    (2, node(true, Some(99), None)),
                ]),
            ),
            Ok(GuestTier::Foreign)
        );

        // parent: foreign, also: local -> Foreign (and stops immediately without reading missing also 99).
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(2), Some(1)),
                lookup(&[
                    (1, node(false, None, None)),
                    (2, node(true, None, Some(99))),
                ]),
            ),
            Ok(GuestTier::Foreign)
        );
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(2), Some(99)),
                lookup(&[(2, node(true, None, None))]),
            ),
            Ok(GuestTier::Foreign)
        );

        // Multi-hop foreign ancestor reachable only via `also` -> Foreign.
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(1), Some(2)),
                lookup(&[
                    (1, node(false, None, None)),
                    (2, node(false, Some(3), Some(4))),
                    (3, node(false, None, None)),
                    (4, node(false, Some(5), None)),
                    (5, node(true, None, None)),
                ]),
            ),
            Ok(GuestTier::Foreign)
        );

        // Diamond DAG: m -> (a, b), a -> root, b -> root, all local -> FirstParty (NOT Cyclic), root read once.
        let mut root_reads = 0usize;
        let diamond_local = BTreeMap::from([
            (1u32, node(false, Some(3), None)),
            (2u32, node(false, Some(3), None)),
            (3u32, node(false, None, None)),
        ]);
        assert_eq!(
            callable_tier(&0, node(false, Some(1), Some(2)), |key| {
                if *key == 3 {
                    root_reads += 1;
                }
                diamond_local.get(key).cloned()
            }),
            Ok(GuestTier::FirstParty)
        );
        assert_eq!(root_reads, 1);

        // Deep chain of 40 reconverging local diamonds completes in linear time.
        let layers = 40u32;
        assert_eq!(
            callable_tier(&0, node(false, Some(1), Some(2)), |key| {
                let layer = (key - 1) / 2;
                if layer + 1 >= layers {
                    Some(node(false, None, None))
                } else {
                    let next = (layer + 1) * 2 + 1;
                    Some(node(false, Some(next), Some(next + 1)))
                }
            }),
            Ok(GuestTier::FirstParty)
        );

        // Duplicate edge to the same local parent is a DAG, not a cycle.
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(1), Some(1)),
                lookup(&[(1, node(false, None, None))]),
            ),
            Ok(GuestTier::FirstParty)
        );

        // Diamond DAG with foreign root -> Foreign.
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(1), Some(2)),
                lookup(&[
                    (1, node(false, Some(3), None)),
                    (2, node(false, Some(3), None)),
                    (3, node(true, None, None)),
                ]),
            ),
            Ok(GuestTier::Foreign)
        );

        // Missing `also` (directly or multi-hop) -> Missing.
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(1), Some(2)),
                lookup(&[(1, node(false, None, None))]),
            ),
            Err(TierFault::Missing)
        );
        assert_eq!(
            callable_tier(&0, node(false, None, Some(2)), |_| None),
            Err(TierFault::Missing)
        );

        // Cycles via `also`: self-loop, back-edge to start, and deeper cycle -> Cyclic.
        assert_eq!(
            callable_tier(&0, node(false, None, Some(0)), |_| None),
            Err(TierFault::Cyclic)
        );
        assert_eq!(
            callable_tier(
                &0,
                node(false, Some(1), Some(2)),
                lookup(&[
                    (1, node(false, None, None)),
                    (2, node(false, None, Some(0))),
                ]),
            ),
            Err(TierFault::Cyclic)
        );
        assert_eq!(
            callable_tier(
                &0,
                node(false, None, Some(1)),
                lookup(&[
                    (1, node(false, Some(2), None)),
                    (2, node(false, None, Some(1))),
                ]),
            ),
            Err(TierFault::Cyclic)
        );
    }

    proptest::proptest! {
        #[test]
        fn callable_tier_dag_law_is_order_independent_and_matches_reachability(
            specs in proptest::collection::vec(
                (
                    proptest::prelude::any::<bool>(),
                    proptest::prelude::any::<Option<u8>>(),
                    proptest::prelude::any::<Option<u8>>(),
                ),
                1..=12
            )
        ) {
            let n = specs.len();
            let nodes: Vec<Ancestor<usize>> = specs
                .iter()
                .enumerate()
                .map(|(i, &(imported, p, a))| {
                    let forward = |opt: Option<u8>| {
                        if i + 1 < n {
                            opt.map(|v| i + 1 + (v as usize) % (n - 1 - i))
                        } else {
                            None
                        }
                    };
                    Ancestor {
                        imported,
                        parent: forward(p),
                        also: forward(a),
                    }
                })
                .collect();
            let mut reachable = vec![false; n];
            reachable[0] = true;
            for i in 0..n {
                if reachable[i] {
                    if let Some(p) = nodes[i].parent {
                        reachable[p] = true;
                    }
                    if let Some(a) = nodes[i].also {
                        reachable[a] = true;
                    }
                }
            }
            let expected = if (0..n).any(|i| reachable[i] && nodes[i].imported) {
                GuestTier::Foreign
            } else {
                GuestTier::FirstParty
            };
            proptest::prop_assert_eq!(
                callable_tier(&0, nodes[0].clone(), |k| Some(nodes[*k].clone())),
                Ok(expected)
            );
            let swapped: Vec<Ancestor<usize>> = nodes
                .iter()
                .map(|one| Ancestor { imported: one.imported, parent: one.also, also: one.parent })
                .collect();
            proptest::prop_assert_eq!(
                callable_tier(&0, swapped[0].clone(), |k| Some(swapped[*k].clone())),
                Ok(expected)
            );
        }

        #[test]
        fn callable_tier_detects_every_reachable_cycle_on_local_graphs(
            specs in proptest::collection::vec(
                (proptest::prelude::any::<Option<u8>>(), proptest::prelude::any::<Option<u8>>()),
                1..=10
            )
        ) {
            let n = specs.len();
            let nodes: Vec<Ancestor<usize>> = specs
                .iter()
                .map(|&(p, a)| Ancestor {
                    imported: false,
                    parent: p.map(|v| (v as usize) % n),
                    also: a.map(|v| (v as usize) % n),
                })
                .collect();
            let mut reach = vec![vec![false; n]; n];
            for (i, node) in nodes.iter().enumerate() {
                if let Some(p) = node.parent {
                    reach[i][p] = true;
                }
                if let Some(a) = node.also {
                    reach[i][a] = true;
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
            let has_cycle = (0..n).any(|u| (u == 0 || reach[0][u]) && reach[u][u]);
            let expected = if has_cycle {
                Err(TierFault::Cyclic)
            } else {
                Ok(GuestTier::FirstParty)
            };
            proptest::prop_assert_eq!(
                callable_tier(&0, nodes[0].clone(), |k| Some(nodes[*k].clone())),
                expected
            );
        }
    }
}
