//! What a form wants at the place a call's arguments are not it (row hole-form-refusal). A refused call names, after
//! serde's sentence, the fields the form expects at the place that failed, in the one rendering of a form's fields:
//! the JSON Schema read off the form's type ([`crate::shape::schema`]), which tools/list shows too. Each field there
//! says its kind, `required` names the fields that may not be left out, and a field that is itself a form holds its
//! own fields to the leaf.
//!
//! The place is found by walking the call's JSON beside the schema: the field serde's sentence names
//! ([`crate::forms::unquoted`] writes `the field <path>: ...`), the object that holds an unknown field, or the object
//! that lacks a field it needs; else the form itself. A leaf place (a number, a text) shows the object that holds it.
//! A field the form does not have, which serde would drop unread, is found the same way ([`stray`]). Only the
//! schema and the names of fields are written: no value the call holds.

use serde_json::Value;

/// One step down a value: a field of an object (or an entry of a map) or an item of a list.
#[derive(Clone, Debug)]
enum Step {
    Field(String),
    Item(usize),
}

/// The path of `steps` as the door's sentences write it (`bindings[0].name`).
fn written(steps: &[Step]) -> String {
    let mut path = String::new();
    for step in steps {
        match step {
            Step::Field(name) if path.is_empty() => path.push_str(name),
            Step::Field(name) => {
                path.push('.');
                path.push_str(name);
            }
            Step::Item(at) => path.push_str(&format!("[{at}]")),
        }
    }
    path
}

/// The branch of `schema` that `value` is read as: an option's or an enum's (`anyOf`, `oneOf`) that takes a value of
/// its kind, an enum's variant by the field that names it; `schema` itself when it has no branches or none fits.
fn branch<'s>(schema: &'s Value, value: &Value) -> &'s Value {
    let Some(branches) = schema.get("anyOf").or_else(|| schema.get("oneOf")).and_then(Value::as_array) else { return schema };
    let kind = match value {
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        _ => return schema,
    };
    let of_kind: Vec<&Value> = branches.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some(kind)).collect();
    let named = value.as_object().and_then(|fields| of_kind.iter().find(|b| b.get("properties").and_then(Value::as_object).is_some_and(|p| fields.keys().any(|k| p.contains_key(k)))));
    named.or_else(|| of_kind.first()).map_or(schema, |b| branch(b, value))
}

/// The schema one step down from `schema` (read as `value`) along `step`.
fn down<'s>(schema: &'s Value, value: &Value, step: &Step) -> Option<&'s Value> {
    let schema = branch(schema, value);
    match step {
        Step::Field(name) => schema.get("properties").and_then(|p| p.get(name)).or_else(|| schema.get("additionalProperties").filter(|a| a.is_object())),
        Step::Item(at) => schema.get("items").filter(|i| i.is_object()).or_else(|| schema.get("prefixItems").and_then(|p| p.get(*at))),
    }
}

/// The value one step down.
fn value_at<'v>(value: &'v Value, step: &Step) -> Option<&'v Value> {
    match step {
        Step::Field(name) => value.get(name),
        Step::Item(at) => value.get(*at),
    }
}

/// Whether a schema names fields or choices (an object's fields, a map's values, an enum, a list of such); a leaf
/// says only its kind.
fn has_fields(schema: &Value) -> bool {
    schema.get("properties").is_some()
        || schema.get("enum").is_some()
        || ["anyOf", "oneOf", "prefixItems"].iter().any(|k| schema.get(k).and_then(Value::as_array).is_some_and(|bs| bs.iter().any(has_fields)))
        || ["items", "additionalProperties"].iter().any(|k| schema.get(k).is_some_and(has_fields))
}

/// The schema at the end of `steps`, or at the deepest place above it whose schema names fields: its path and schema.
fn shown_at(schema: &Value, value: &Value, steps: &[Step]) -> (String, Value) {
    let mut chain = vec![(0, schema)];
    let (mut here, mut at) = (value, schema);
    for (n, step) in steps.iter().enumerate() {
        let (Some(next), Some(below)) = (value_at(here, step), down(at, here, step)) else { break };
        chain.push((n + 1, below));
        (here, at) = (next, below);
    }
    let (depth, shown) = chain.iter().rev().find(|(_, s)| has_fields(s)).copied().unwrap_or((0, schema));
    (written(&steps[..depth]), shown.clone())
}

/// Every place `value` holds, itself first, each with its steps.
fn places(value: &Value, steps: &mut Vec<Step>, all: &mut Vec<Vec<Step>>) {
    all.push(steps.clone());
    match value {
        Value::Object(fields) => fields.iter().for_each(|(name, field)| {
            steps.push(Step::Field(name.clone()));
            places(field, steps, all);
            steps.pop();
        }),
        Value::Array(items) => items.iter().enumerate().for_each(|(at, item)| {
            steps.push(Step::Item(at));
            places(item, steps, all);
            steps.pop();
        }),
        _ => {}
    }
}

/// The schema of the object at `steps`, when the walk reaches one with fields.
fn object_at<'s>(schema: &'s Value, value: &Value, steps: &[Step]) -> Option<(&'s Value, &'s serde_json::Map<String, Value>)> {
    let (mut here, mut at) = (value, schema);
    for step in steps {
        (at, here) = (down(at, here, step)?, value_at(here, step)?);
    }
    let at = branch(at, here);
    Some((at, at.get("properties")?.as_object()?))
}

/// The field `name` between serde's backticks after `head` in `sentence`.
fn quoted<'a>(sentence: &'a str, head: &str) -> Option<&'a str> {
    sentence.strip_prefix(head)?.split('`').next()
}

/// The place a call's arguments `value` failed to be the form of `schema` at, by serde's `sentence` and the door's
/// `said` (its sentence without the call's values), and what the form wants there: the path (empty: the form
/// itself) and the schema of the place.
pub fn place(sentence: &str, said: &str, value: &Value, schema: &Value) -> (String, Value) {
    let mut all = Vec::new();
    places(value, &mut Vec::new(), &mut all);
    let found = if let Some(path) = said.strip_prefix("the field ").and_then(|rest| rest.split(": ").next()) {
        all.into_iter().find(|steps| written(steps) == path)
    } else if let Some(name) = quoted(sentence, "unknown field `") {
        all.into_iter().find(|steps| value_at_steps(value, steps).is_some_and(|v| v.get(name).is_some()) && object_at(schema, value, steps).is_some_and(|(_, p)| !p.contains_key(name)))
    } else if let Some(name) = quoted(sentence, "missing field `") {
        all.into_iter().find(|steps| {
            value_at_steps(value, steps).is_some_and(|v| v.is_object() && v.get(name).is_none())
                && object_at(schema, value, steps).is_some_and(|(s, _)| s.get("required").and_then(Value::as_array).is_some_and(|r| r.iter().any(|n| n == name)))
        })
    } else {
        None
    };
    match found {
        Some(steps) => shown_at(schema, value, &steps),
        None => (String::new(), schema.clone()),
    }
}

fn value_at_steps<'v>(value: &'v Value, steps: &[Step]) -> Option<&'v Value> {
    steps.iter().try_fold(value, value_at)
}

/// Only skip items whose type and every alternative are primitive. Even a mistyped
/// object or list then has no properties or child schemas for `stray` to follow.
fn schema_is_pure_primitive(schema: &Value) -> bool {
    const MAX_UNION_DEPTH: u8 = 16;

    fn primitive(kind: &Value) -> bool {
        matches!(
            kind.as_str(),
            Some("integer" | "number" | "string" | "boolean" | "null")
        )
    }

    fn check(schema: &Value, remaining: u8) -> bool {
        let Some(fields) = schema.as_object() else {
            return false;
        };
        let mut typed = false;
        for (key, value) in fields {
            let pure = match key.as_str() {
                "type" => match value {
                    Value::Array(types) => !types.is_empty() && types.iter().all(primitive),
                    _ => primitive(value),
                },
                "anyOf" | "oneOf" => value.as_array().is_some_and(|branches| {
                    remaining > 0
                        && !branches.is_empty()
                        && branches.iter().all(|b| check(b, remaining - 1))
                }),
                "properties" | "additionalProperties" | "patternProperties" | "items"
                | "prefixItems" | "$ref" | "allOf" | "not" | "if" | "then" | "else" => return false,
                _ => continue,
            };
            if !pure {
                return false;
            }
            typed = true;
        }
        typed
    }

    check(schema, MAX_UNION_DEPTH)
}

/// The first field of `value` that the form of `schema` does not have where it stands (a struct's, never a map's
/// entry): the path of the object that holds it, its name, and the fields that object takes. A place whose schema
/// does not say its fields (a value of any shape, a type inside itself) is not looked into.
pub fn stray(value: &Value, schema: &Value) -> Option<(String, String, Vec<String>)> {
    fn walk(value: &Value, schema: &Value, steps: &mut Vec<Step>) -> Option<(String, String, Vec<String>)> {
        let schema = branch(schema, value);
        match value {
            Value::Object(fields) => {
                if let Some(props) = schema.get("properties").and_then(Value::as_object) {
                    if let Some(name) = fields.keys().find(|k| !props.contains_key(*k)) {
                        return Some((written(steps), name.clone(), props.keys().cloned().collect()));
                    }
                }
                for (name, field) in fields {
                    let step = Step::Field(name.clone());
                    let Some(below) = down(schema, value, &step) else { continue };
                    steps.push(step);
                    let found = walk(field, below, steps);
                    steps.pop();
                    if found.is_some() {
                        return found;
                    }
                }
                None
            }
            Value::Array(items) => {
                if schema.get("prefixItems").is_none()
                    && let Some(item_schema) = schema.get("items")
                    && schema_is_pure_primitive(item_schema)
                {
                    return None;
                }
                for (at, item) in items.iter().enumerate() {
                    let Some(below) = down(schema, value, &Step::Item(at)) else { continue };
                    steps.push(Step::Item(at));
                    let found = walk(item, below, steps);
                    steps.pop();
                    if found.is_some() {
                        return found;
                    }
                }
                None
            }
            _ => None,
        }
    }
    walk(value, schema, &mut Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn room_args() -> Value {
        let after = json!({"type": "object", "properties": {"at": {"type": "integer", "minimum": 0}, "turn": {"type": "string"}}, "required": ["at", "turn"]});
        json!({"type": "object", "properties": {"room": {"type": "string"}, "after": {"anyOf": [after, {"type": "null"}]}, "rows": {"anyOf": [{"type": "integer", "minimum": 0}, {"type": "null"}]}}, "required": ["room"]})
    }

    #[test]
    fn a_field_the_form_does_not_have_is_found_where_it_stands() {
        let schema = room_args();
        assert_eq!(stray(&json!({"room": "r", "after": null, "rows": 3}), &schema), None);
        let (at, name, fields) = stray(&json!({"room": "r", "since": 3}), &schema).expect("since is no field");
        assert_eq!((at.as_str(), name.as_str()), ("", "since"));
        assert_eq!(fields, vec!["after", "room", "rows"]);
        let (at, name, _) = stray(&json!({"room": "r", "after": {"at": 1, "turn": "t", "seq": 2}}), &schema).expect("seq is no field");
        assert_eq!((at.as_str(), name.as_str()), ("after", "seq"));
        let map = json!({"type": "object", "properties": {"by": {"type": "object", "additionalProperties": {"type": "integer"}}, "any": {}}, "required": []});
        assert_eq!(stray(&json!({"by": {"anything": 1}, "any": {"x": {"y": 1}}}), &map), None);
    }

    #[test]
    fn stray_short_circuits_large_primitive_byte_array_and_still_catches_sibling_stray() {
        let schema = json!({
            "type": "object",
            "properties": {
                "bytes": {
                    "type": "array",
                    "items": {"type": "integer", "minimum": 0, "maximum": 255}
                },
                "meta": {"type": "object", "properties": {"name": {"type": "string"}}}
            }
        });
        let mut value = json!({"bytes": vec![42u8; 262_144], "meta": {"name": "file"}});
        assert_eq!(stray(&value, &schema), None);
        value["meta"]["extra"] = json!(1);
        assert_eq!(
            stray(&value, &schema),
            Some(("meta".into(), "extra".into(), vec!["name".into()]))
        );

        // A wrong item type is for deserialization, not a stray field.
        let bytes = &schema["properties"]["bytes"];
        assert_eq!(stray(&json!([{"bogus": 1}]), bytes), None);
        let labels = json!({
            "type": "array",
            "items": {"anyOf": [{"type": "string"}, {"type": "null"}]}
        });
        assert_eq!(stray(&json!(["a", null]), &labels), None);
    }

    #[test]
    fn stray_still_walks_object_and_nested_array_items_and_prefix_items() {
        let object = json!({"type": "object", "properties": {"id": {"type": "integer"}}});
        let objects = json!({"type": "array", "items": object});
        let nullable = json!({"type": "array", "items": {"anyOf": [object, {"type": "null"}]}});
        let nested = json!({"type": "array", "items": objects});
        let tuple = json!({"type": "array", "prefixItems": [{"type": "integer"}, object]});
        let bad = json!({"id": 1, "extra": true});
        for (schema, value, path) in [
            (objects, json!([bad]), "[0]"),
            (nullable, json!([null, bad]), "[1]"),
            (nested, json!([[bad]]), "[0][0]"),
            (tuple, json!([1, bad]), "[1]"),
        ] {
            assert_eq!(
                stray(&value, &schema),
                Some((path.into(), "extra".into(), vec!["id".into()])),
                "{schema}"
            );
        }
    }
}
