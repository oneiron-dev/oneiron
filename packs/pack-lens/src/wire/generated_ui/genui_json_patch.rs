// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_json_patch.rs @ fc850abbb26
//! RFC-6902 JSON Patch for the patch stream profile (FIX 7968): the
//! operation type, its all-or-nothing application over RFC-6901 pointers,
//! and the diff that writes one card's refinement as operations.
//!
//! This is transport vocabulary only. The card-local `$state` patch
//! ([`super::GeneratedUiStatePatch`]) keeps its own add/replace/remove rules,
//! and a patched card is decoded and validated again whole, so a patch can
//! never carry what a complete card could not.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result};

/// One RFC-6902 operation. Paths and `from` are RFC-6901 JSON Pointers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum GeneratedUiJsonPatchOperation {
    Add { path: String, value: Value },
    Remove { path: String },
    Replace { path: String, value: Value },
    Move { from: String, path: String },
    Copy { from: String, path: String },
    Test { path: String, value: Value },
}

fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidConfig(format!("generated-ui card_state_patch: {}", message.into()))
}

/// The most JSON values the `copy` operations of one patch may write, all
/// copies counted together. A copy may take a value that holds earlier copies,
/// so without it a patch of a few dozen operations doubles the document each
/// time. A ceiling that keeps the process alive, set far above any card.
const COPIED_VALUES_CEILING: usize = 1 << 20;

/// Applies every operation to `document`, or none: a failing operation
/// leaves `document` as it was.
pub(super) fn apply_json_patch(
    document: &mut Value,
    operations: &[GeneratedUiJsonPatchOperation],
) -> Result<()> {
    let mut patched = document.clone();
    let mut copy_budget = COPIED_VALUES_CEILING;
    for operation in operations {
        match operation {
            GeneratedUiJsonPatchOperation::Add { path, value } => {
                add(&mut patched, path, value.clone())?;
            }
            GeneratedUiJsonPatchOperation::Remove { path } => {
                remove(&mut patched, path)?;
            }
            GeneratedUiJsonPatchOperation::Replace { path, value } => {
                *target_mut(&mut patched, path)? = value.clone();
            }
            GeneratedUiJsonPatchOperation::Move { from, path } => {
                if path.starts_with(&format!("{from}/")) {
                    return Err(invalid("move may not put a value inside itself"));
                }
                let value = remove(&mut patched, from)?;
                add(&mut patched, path, value)?;
            }
            GeneratedUiJsonPatchOperation::Copy { from, path } => {
                let source = target(&patched, from)?;
                copy_budget = spend_copy_budget(source, copy_budget)?;
                let value = source.clone();
                add(&mut patched, path, value)?;
            }
            GeneratedUiJsonPatchOperation::Test { path, value } => {
                if !json_equal(target(&patched, path)?, value) {
                    return Err(invalid(format!("test failed at {path}")));
                }
            }
        }
    }
    *document = patched;
    Ok(())
}

/// What is left of `budget` after copying `value`, one per JSON value it holds;
/// the walk stops at the ceiling, so it costs no more than the copy would.
fn spend_copy_budget(value: &Value, mut budget: usize) -> Result<usize> {
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        budget = budget.checked_sub(1).ok_or_else(|| {
            invalid(format!(
                "copy operations may write at most {COPIED_VALUES_CEILING} JSON values in one patch"
            ))
        })?;
        match value {
            Value::Array(items) => stack.extend(items),
            Value::Object(map) => stack.extend(map.values()),
            _ => {}
        }
    }
    Ok(budget)
}

/// RFC-6902 §4.6 equality: numbers are equal when their values are, an
/// integer and a float included; arrays element by element; objects member
/// by member, in any order. No integer is converted to a float.
fn json_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => numbers_equal(left, right),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| json_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, left)| right.get(key).is_some_and(|right| json_equal(left, right)))
        }
        _ => left == right,
    }
}

enum Numeric {
    Integer(i128),
    Float(f64),
}

fn numeric(number: &serde_json::Number) -> Option<Numeric> {
    if let Some(integer) = number.as_i64() {
        return Some(Numeric::Integer(i128::from(integer)));
    }
    if let Some(integer) = number.as_u64() {
        return Some(Numeric::Integer(i128::from(integer)));
    }
    number.as_f64().map(Numeric::Float)
}

fn numbers_equal(left: &serde_json::Number, right: &serde_json::Number) -> bool {
    match (numeric(left), numeric(right)) {
        (Some(Numeric::Integer(left)), Some(Numeric::Integer(right))) => left == right,
        (Some(Numeric::Float(left)), Some(Numeric::Float(right))) => left == right,
        (Some(Numeric::Integer(integer)), Some(Numeric::Float(float)))
        | (Some(Numeric::Float(float)), Some(Numeric::Integer(integer))) => {
            // Exact: a float equals an integer only when it is that whole
            // number; every whole float below 2^127 converts to i128 exactly.
            float.fract() == 0.0 && float.abs() < 2f64.powi(127) && float as i128 == integer
        }
        _ => false,
    }
}

/// One RFC-6901 reference token, escaped.
pub(super) fn pointer_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn tokens(pointer: &str) -> Result<Vec<String>> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    let Some(rest) = pointer.strip_prefix('/') else {
        return Err(invalid(format!("pointer {pointer:?} must start with '/'")));
    };
    rest.split('/')
        .map(|token| {
            if token.contains('~')
                && token
                    .split('~')
                    .skip(1)
                    .any(|after| !after.starts_with('0') && !after.starts_with('1'))
            {
                return Err(invalid(format!("pointer {pointer:?} has a bad '~' escape")));
            }
            Ok(token.replace("~1", "/").replace("~0", "~"))
        })
        .collect()
}

fn array_index(token: &str, len: usize, allow_end: bool) -> Result<usize> {
    if allow_end && token == "-" {
        return Ok(len);
    }
    let numeric = !token.is_empty()
        && token.bytes().all(|byte| byte.is_ascii_digit())
        && (token == "0" || !token.starts_with('0'));
    let index = numeric
        .then(|| token.parse::<usize>().ok())
        .flatten()
        .ok_or_else(|| invalid(format!("{token:?} is not an array index")))?;
    if index > len || (!allow_end && index == len) {
        return Err(invalid(format!("array index {index} is out of range")));
    }
    Ok(index)
}

fn target<'a>(document: &'a Value, pointer: &str) -> Result<&'a Value> {
    let mut current = document;
    for token in tokens(pointer)? {
        current = match current {
            Value::Object(map) => map.get(&token),
            Value::Array(items) => items.get(array_index(&token, items.len(), false)?),
            _ => None,
        }
        .ok_or_else(|| invalid(format!("{pointer} names no value")))?;
    }
    Ok(current)
}

fn target_mut<'a>(document: &'a mut Value, pointer: &str) -> Result<&'a mut Value> {
    let mut current = document;
    for token in tokens(pointer)? {
        current = match current {
            Value::Object(map) => map.get_mut(&token),
            Value::Array(items) => {
                let index = array_index(&token, items.len(), false)?;
                items.get_mut(index)
            }
            _ => None,
        }
        .ok_or_else(|| invalid(format!("{pointer} names no value")))?;
    }
    Ok(current)
}

/// The parent of `pointer` and its last token; `None` for the whole document.
fn split_last(pointer: &str) -> Result<Option<(String, String)>> {
    let mut parts = tokens(pointer)?;
    let Some(last) = parts.pop() else {
        return Ok(None);
    };
    let parent = parts
        .iter()
        .map(|token| format!("/{}", pointer_token(token)))
        .collect::<String>();
    Ok(Some((parent, last)))
}

fn add(document: &mut Value, pointer: &str, value: Value) -> Result<()> {
    let Some((parent, last)) = split_last(pointer)? else {
        *document = value;
        return Ok(());
    };
    match target_mut(document, &parent)? {
        Value::Object(map) => {
            map.insert(last, value);
        }
        Value::Array(items) => {
            let index = array_index(&last, items.len(), true)?;
            items.insert(index, value);
        }
        _ => return Err(invalid(format!("{pointer}'s parent holds no members"))),
    }
    Ok(())
}

fn remove(document: &mut Value, pointer: &str) -> Result<Value> {
    let Some((parent, last)) = split_last(pointer)? else {
        return Err(invalid("remove may not name the whole document"));
    };
    match target_mut(document, &parent)? {
        Value::Object(map) => map
            .remove(&last)
            .ok_or_else(|| invalid(format!("{pointer} names no value"))),
        Value::Array(items) => {
            let index = array_index(&last, items.len(), false)?;
            Ok(items.remove(index))
        }
        _ => Err(invalid(format!("{pointer}'s parent holds no members"))),
    }
}

/// The operations that turn `before` into `after`. The members named in
/// `keyed` are diffed one entry at a time, so a node is addressed by its
/// stable id and a `$state` value by its key; any other member that changed
/// is replaced whole.
pub(super) fn diff_json(
    before: &Value,
    after: &Value,
    keyed: &[&str],
) -> Vec<GeneratedUiJsonPatchOperation> {
    let (Value::Object(before), Value::Object(after)) = (before, after) else {
        return if before == after {
            Vec::new()
        } else {
            vec![GeneratedUiJsonPatchOperation::Replace {
                path: String::new(),
                value: after.clone(),
            }]
        };
    };
    let mut operations = Vec::new();
    let names = before.keys().chain(after.keys()).collect::<BTreeSet<_>>();
    for name in names {
        let path = format!("/{}", pointer_token(name));
        match (before.get(name), after.get(name)) {
            (Some(old), Some(new)) if old == new => {}
            (Some(Value::Object(old)), Some(Value::Object(new)))
                if keyed.contains(&name.as_str()) =>
            {
                let keys = old.keys().chain(new.keys()).collect::<BTreeSet<_>>();
                for key in keys {
                    let entry = format!("{path}/{}", pointer_token(key));
                    match (old.get(key), new.get(key)) {
                        (Some(a), Some(b)) if a == b => {}
                        (Some(_), Some(b)) => {
                            operations.push(GeneratedUiJsonPatchOperation::Replace {
                                path: entry,
                                value: b.clone(),
                            });
                        }
                        (None, Some(b)) => operations.push(GeneratedUiJsonPatchOperation::Add {
                            path: entry,
                            value: b.clone(),
                        }),
                        (Some(_), None) => {
                            operations.push(GeneratedUiJsonPatchOperation::Remove { path: entry });
                        }
                        (None, None) => {}
                    }
                }
            }
            (Some(_), Some(new)) => operations.push(GeneratedUiJsonPatchOperation::Replace {
                path,
                value: new.clone(),
            }),
            (None, Some(new)) => operations.push(GeneratedUiJsonPatchOperation::Add {
                path,
                value: new.clone(),
            }),
            (Some(_), None) => operations.push(GeneratedUiJsonPatchOperation::Remove { path }),
            (None, None) => {}
        }
    }
    operations
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use GeneratedUiJsonPatchOperation as Op;

    #[test]
    fn failing_operation_leaves_document_unchanged() {
        let mut document = json!({"a": 1, "b": [1, 2]});
        let before = document.clone();
        let result = apply_json_patch(
            &mut document,
            &[
                Op::Add { path: "/c".into(), value: json!(3) },
                Op::Remove { path: "/missing".into() },
            ],
        );
        assert!(result.is_err());
        assert_eq!(document, before);
    }

    #[test]
    fn move_into_itself_is_refused() {
        let mut document = json!({"a": {"b": 1}});
        let error = apply_json_patch(
            &mut document,
            &[Op::Move { from: "/a".into(), path: "/a/c".into() }],
        )
        .unwrap_err();
        assert!(error.to_string().contains("move may not put a value inside itself"));
    }

    #[test]
    fn copies_that_double_the_document_stop_at_the_ceiling() {
        let mut document = json!({"a": [1, 2, 3, 4]});
        let doubling = (0..40)
            .map(|step| Op::Copy { from: String::new(), path: format!("/copy{step}") })
            .collect::<Vec<_>>();
        let error = apply_json_patch(&mut document, &doubling).unwrap_err();
        assert!(error.to_string().contains("copy operations may write at most 1048576 JSON values"));
        assert_eq!(document, json!({"a": [1, 2, 3, 4]}));
        apply_json_patch(&mut document, &[Op::Copy { from: "/a".into(), path: "/b".into() }]).unwrap();
        assert_eq!(document["b"], json!([1, 2, 3, 4]));
    }

    #[test]
    fn test_operation_compares_integer_and_float_exactly() {
        let mut document = json!({"n": 1, "big": u64::MAX, "o": {"x": 1, "y": [1.0]}});
        apply_json_patch(&mut document, &[Op::Test { path: "/n".into(), value: json!(1.0) }]).unwrap();
        apply_json_patch(&mut document, &[Op::Test { path: "/o".into(), value: json!({"y": [1], "x": 1.0}) }]).unwrap();
        assert!(apply_json_patch(&mut document, &[Op::Test { path: "/n".into(), value: json!(1.5) }]).is_err());
        // u64::MAX is not 2^64 as a float: no integer is converted to a float.
        assert!(apply_json_patch(&mut document, &[Op::Test { path: "/big".into(), value: json!(18446744073709551616.0) }]).is_err());
    }

    #[test]
    fn pointers_refuse_bad_escape_and_leading_zero_index() {
        let mut document = json!({"a~b": 1, "list": [0, 1]});
        assert!(apply_json_patch(&mut document, &[Op::Remove { path: "/a~2b".into() }]).is_err());
        assert!(apply_json_patch(&mut document, &[Op::Remove { path: "list".into() }]).is_err());
        assert!(apply_json_patch(&mut document, &[Op::Remove { path: "/list/01".into() }]).is_err());
        assert!(apply_json_patch(&mut document, &[Op::Replace { path: "/list/2".into(), value: json!(9) }]).is_err());
        apply_json_patch(&mut document, &[Op::Add { path: "/list/-".into(), value: json!(2) }]).unwrap();
        apply_json_patch(&mut document, &[Op::Remove { path: "/a~0b".into() }]).unwrap();
        assert_eq!(document, json!({"list": [0, 1, 2]}));
        assert!(apply_json_patch(&mut document, &[Op::Remove { path: String::new() }]).is_err());
    }

    #[test]
    fn diff_addresses_keyed_members_by_entry_and_round_trips() {
        let before = json!({"nodes": {"a": 1, "b/c": 2}, "root": "a", "gone": true});
        let after = json!({"nodes": {"a": 1, "b/c": 3, "d": 4}, "root": "d"});
        let operations = diff_json(&before, &after, &["nodes"]);
        assert!(operations.contains(&Op::Replace { path: "/nodes/b~1c".into(), value: json!(3) }));
        assert!(operations.contains(&Op::Add { path: "/nodes/d".into(), value: json!(4) }));
        assert!(operations.contains(&Op::Remove { path: "/gone".into() }));
        let mut patched = before.clone();
        apply_json_patch(&mut patched, &operations).unwrap();
        assert_eq!(patched, after);
        assert!(diff_json(&after, &after, &["nodes"]).is_empty());
    }
}
