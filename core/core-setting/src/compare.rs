//! The key's own rule for comparing two values (ARCH-0086 1.5, "The order"): the meet (the
//! stricter of two), which the read uses to combine rows, and "no wider", which classifies a
//! change. Every meet here is lawful: the same in either order, `meet(a, a) = a`, and the same
//! however three values are grouped, because the read and the fold combine rows in no fixed order.

use crate::Value;
use core_decls::setting::{AbsentEnd, CompareRule, KeyDecl, SuppliedRule, ValueType};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// True when `value` is of the key's type and of the shape its rule compares. A list read as a set holds no entry
/// twice; how many entries it holds is never a reason to refuse it (SG12).
pub fn value_fits(decl: &KeyDecl, value: &Value) -> bool {
    // This map carries definition names only. Validate the whole slot on writes and
    // reads, including imports: a malformed row is unreadable, not a missing kind.
    if decl.name == crate::KEY_FORK_TEMPLATE {
        return value.as_map().is_some_and(|map| {
            map.values()
                .all(|v| v.as_text().is_some_and(|name| !name.trim().is_empty()))
        });
    }
    if *value == Value::Absent {
        return decl.absent.is_some();
    }
    if ValueType::of(value) != decl.value_type {
        return false;
    }
    let is_set = |v: &Value| v.as_list().is_some_and(|l| l.iter().collect::<BTreeSet<_>>().len() == l.len());
    match decl.rule {
        CompareRule::SubsetIsStricter | CompareRule::SupersetIsStricter => is_set(value),
        CompareRule::SubsetPerEntryIsStricter => value.as_map().is_some_and(|m| m.values().all(is_set)),
        _ => true,
    }
}

fn members(value: &Value) -> Option<BTreeSet<Value>> {
    value.as_list().map(|l| l.iter().cloned().collect())
}

fn list_of(members: BTreeSet<Value>) -> Value {
    Value::List(members.into_iter().collect())
}

/// The stricter of two values by the rule. `None` on a key with no order, or when a value is not
/// of the type the rule compares. A set's meet is in canonical form (sorted, no repeats).
pub fn meet(rule: CompareRule, a: &Value, b: &Value) -> Option<Value> {
    use CompareRule::*;
    match rule {
        SmallerIsStricter => Some(Value::Int(a.as_int()?.min(b.as_int()?))),
        LargerIsStricter => Some(Value::Int(a.as_int()?.max(b.as_int()?))),
        FalseIsStricter => Some(Value::Bool(a.as_bool()? && b.as_bool()?)),
        TrueIsStricter => Some(Value::Bool(a.as_bool()? || b.as_bool()?)),
        SubsetIsStricter => Some(list_of(members(a)?.intersection(&members(b)?).cloned().collect())),
        SupersetIsStricter => Some(list_of(members(a)?.union(&members(b)?).cloned().collect())),
        SubsetPerEntryIsStricter => {
            let (ma, mb) = (a.as_map()?, b.as_map()?);
            let mut out = BTreeMap::new();
            // An entry only one side names permits nothing on the other, so the meet drops it.
            for (entry, la) in ma {
                if let Some(lb) = mb.get(entry) {
                    out.insert(entry.clone(), meet(SubsetIsStricter, la, lb)?);
                }
            }
            Some(Value::Map(out))
        }
        NotComparable | OrderedNeverMerged => None,
    }
}

/// `a` is no wider than `b` by the rule. On a key with no order, only when they are equal.
pub fn no_wider(rule: CompareRule, a: &Value, b: &Value) -> bool {
    use CompareRule::*;
    match rule {
        NotComparable | OrderedNeverMerged => a == b,
        SubsetIsStricter => matches!((members(a), members(b)), (Some(x), Some(y)) if x.is_subset(&y)),
        SupersetIsStricter => matches!((members(a), members(b)), (Some(x), Some(y)) if x.is_superset(&y)),
        SubsetPerEntryIsStricter => match (a.as_map(), b.as_map()) {
            (Some(ma), Some(mb)) => ma.iter().all(|(entry, la)| {
                let lb = mb.get(entry).map_or(Some(BTreeSet::new()), members);
                matches!((members(la), lb), (Some(x), Some(y)) if x.is_subset(&y))
            }),
            _ => false,
        },
        _ => meet(rule, a, b).as_ref() == Some(a),
    }
}

/// Which way a change moved its row, by the key's rule (ARCH-0086 1.5, "The rule": "Anything
/// else is loose, 'cannot tell' included"). The Gate judges who may make which; Setting classifies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Tightens,
    Loosens,
    Same,
    CannotCompare,
    /// A key with no order took another value: neither tighter nor looser. Only the list of changes says it
    /// ([`crate::value_change`]); the Gate judges it as it judges [`Direction::CannotCompare`].
    Changed,
}

impl Direction {
    /// True for a move that is not provably safe: a loosening, or one that cannot be compared.
    pub fn is_loose(self) -> bool {
        matches!(self, Direction::Loosens | Direction::CannotCompare | Direction::Changed)
    }
}

/// The direction of a change from `from` to `to`, by the rule.
pub fn direction(rule: CompareRule, from: &Value, to: &Value) -> Direction {
    direction_from(no_wider(rule, to, from), no_wider(rule, from, to))
}

/// The direction from the two "no wider" answers: the new value no wider than the old, the old no wider than the new.
fn direction_from(to_no_wider: bool, from_no_wider: bool) -> Direction {
    match (to_no_wider, from_no_wider) {
        (true, true) => Direction::Same,
        (true, false) => Direction::Tightens,
        (false, true) => Direction::Loosens,
        (false, false) => Direction::CannotCompare,
    }
}

/// The stricter of two values of a key: by its rule, and its absent value (card T30) at the end of the order the key
/// declares: on `Loosest` the other value, on `Strictest` the absent one. Lawful as `meet` is: the absent value is the
/// top or the bottom of the order.
pub fn meet_of(decl: &KeyDecl, a: &Value, b: &Value) -> Option<Value> {
    match (decl.absent, a, b) {
        (Some(AbsentEnd::Loosest), Value::Absent, x) | (Some(AbsentEnd::Loosest), x, Value::Absent) => Some(x.clone()),
        (Some(AbsentEnd::Strictest), Value::Absent, _) | (Some(AbsentEnd::Strictest), _, Value::Absent) => Some(Value::Absent),
        _ => meet(decl.rule, a, b),
    }
}

/// `a` is no wider than `b` among the values of a key, its absent value included.
pub fn no_wider_of(decl: &KeyDecl, a: &Value, b: &Value) -> bool {
    match (decl.absent, a == &Value::Absent, b == &Value::Absent) {
        (Some(_), true, true) => true,
        (Some(AbsentEnd::Loosest), a_absent, b_absent) if a_absent || b_absent => b_absent,
        (Some(AbsentEnd::Strictest), a_absent, b_absent) if a_absent || b_absent => a_absent,
        _ => no_wider(decl.rule, a, b),
    }
}

/// `a` is no wider than `b` among the values of a key: by the order its owning notion supplies when the key is ordered
/// and never merged (`CompareRule::OrderedNeverMerged`), else as [`no_wider_of`]. The key's absent value stands at the
/// end the key declares and is never handed to the supplied order. Such a key with no rule handed in has no order.
pub(crate) fn no_wider_under(decl: &KeyDecl, supplied: Option<&SuppliedRule>, a: &Value, b: &Value) -> bool {
    match (decl.rule, supplied) {
        (CompareRule::OrderedNeverMerged, Some(s)) if *a != Value::Absent && *b != Value::Absent => (s.no_wider)(a, b),
        _ => no_wider_of(decl, a, b),
    }
}

/// The direction of a change of a key's value, its absent value included: the one name for it. By [`no_wider_under`]:
/// the order `supplied` (`KeyTable::supplied`) of a key ordered and never merged, else the key's own rule, for which
/// `supplied` is not read and `None` does.
pub fn direction_under(decl: &KeyDecl, supplied: Option<&SuppliedRule>, from: &Value, to: &Value) -> Direction {
    direction_from(no_wider_under(decl, supplied, to, from), no_wider_under(decl, supplied, from, to))
}

/// The meet of many values of a key (none: `None`). Used by the read and by the fold.
pub(crate) fn meet_many(decl: &KeyDecl, values: impl IntoIterator<Item = Value>, fail_closed: &Value) -> Option<Value> {
    values.into_iter().fold(None, |acc, v| {
        Some(match acc {
            None => v,
            // Both values fit the key, so the meet exists; if it did not, fail closed (SG-2).
            Some(a) => meet_of(decl, &a, &v).unwrap_or_else(|| fail_closed.clone()),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use CompareRule::*;

    fn int(i: i64) -> Value {
        Value::Int(i)
    }
    fn list(xs: &[&str]) -> Value {
        Value::List(xs.iter().map(|x| Value::Text(x.to_string())).collect())
    }
    fn roles(entries: &[(&str, &[&str])]) -> Value {
        Value::Map(entries.iter().map(|(r, ps)| (r.to_string(), list(ps))).collect())
    }

    fn samples(rule: CompareRule) -> Vec<Value> {
        match rule {
            SmallerIsStricter | LargerIsStricter => vec![int(-3), int(0), int(5), int(9)],
            FalseIsStricter | TrueIsStricter => vec![Value::Bool(false), Value::Bool(true)],
            SubsetIsStricter | SupersetIsStricter => vec![list(&[]), list(&["a"]), list(&["a", "b"]), list(&["b", "c"])],
            SubsetPerEntryIsStricter => vec![
                roles(&[]),
                roles(&[("admin", &["read", "write"])]),
                roles(&[("admin", &["read"]), ("guest", &["read"])]),
                roles(&[("guest", &["read", "share"])]),
            ],
            NotComparable | OrderedNeverMerged => vec![],
        }
    }

    #[test]
    fn every_meet_is_lawful() {
        for rule in [SmallerIsStricter, LargerIsStricter, FalseIsStricter, TrueIsStricter, SubsetIsStricter, SupersetIsStricter, SubsetPerEntryIsStricter] {
            let xs = samples(rule);
            for a in &xs {
                let aa = meet(rule, a, a).unwrap();
                assert!(no_wider(rule, &aa, a) && no_wider(rule, a, &aa), "{rule:?}: meet(a, a) = a");
                for b in &xs {
                    let ab = meet(rule, a, b).unwrap();
                    assert_eq!(ab, meet(rule, b, a).unwrap(), "{rule:?}: the same in either order");
                    assert!(no_wider(rule, &ab, a) && no_wider(rule, &ab, b), "{rule:?}: the meet is no wider than either");
                    for c in &xs {
                        let left = meet(rule, &meet(rule, a, b).unwrap(), c).unwrap();
                        let right = meet(rule, a, &meet(rule, b, c).unwrap()).unwrap();
                        assert_eq!(left, right, "{rule:?}: the same however three are grouped");
                    }
                }
            }
        }
    }

    #[test]
    fn a_change_is_classified_by_the_key_rule() {
        assert_eq!(direction(SmallerIsStricter, &int(10), &int(5)), Direction::Tightens);
        assert_eq!(direction(LargerIsStricter, &int(10), &int(5)), Direction::Loosens);
        assert_eq!(direction(FalseIsStricter, &Value::Bool(true), &Value::Bool(false)), Direction::Tightens);
        assert_eq!(direction(TrueIsStricter, &Value::Bool(true), &Value::Bool(false)), Direction::Loosens);
        assert_eq!(direction(SubsetIsStricter, &list(&["a", "b"]), &list(&["b", "a"])), Direction::Same);
        assert_eq!(direction(SubsetIsStricter, &list(&["a"]), &list(&["b"])), Direction::CannotCompare);
        assert_eq!(direction(SupersetIsStricter, &list(&["a"]), &list(&["a", "b"])), Direction::Tightens);
        let t = Value::Text("x".into());
        assert_eq!(direction(NotComparable, &t, &t), Direction::Same);
        assert_eq!(direction(NotComparable, &t, &Value::Text("y".into())), Direction::CannotCompare);
        assert!(Direction::CannotCompare.is_loose() && Direction::Loosens.is_loose() && !Direction::Same.is_loose());
    }

    #[test]
    fn the_role_table_compares_entry_by_entry_and_an_absent_role_permits_nothing() {
        let wide = roles(&[("admin", &["read", "write"]), ("guest", &["read"])]);
        let narrower = roles(&[("admin", &["read"])]);
        assert_eq!(direction(SubsetPerEntryIsStricter, &wide, &narrower), Direction::Tightens);
        // A new role is a widening.
        let with_new_role = roles(&[("admin", &["read", "write"]), ("guest", &["read"]), ("auditor", &["read"])]);
        assert_eq!(direction(SubsetPerEntryIsStricter, &wide, &with_new_role), Direction::Loosens);
        // An entry with no powers and no entry at all are the same.
        assert_eq!(direction(SubsetPerEntryIsStricter, &roles(&[("guest", &[])]), &roles(&[])), Direction::Same);
        assert_eq!(
            meet(SubsetPerEntryIsStricter, &wide, &roles(&[("guest", &["read", "share"])])).unwrap(),
            roles(&[("guest", &["read"])])
        );
    }
}
