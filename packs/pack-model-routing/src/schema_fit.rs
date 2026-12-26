//! Whether a reply fits the schema its call asked for: values in, values out.
//!
//! The old engine asked again after a reply that did not parse (the intent of the old pull request 10362). The rule
//! kept here: a schema is held IN FULL or not at all. The keywords this rule holds a reply to are [`KEYWORDS`], at
//! every depth; a schema with any other keyword, or one nested deeper than [`DEPTH`], is refused before anything is
//! sent ([`fault`]), so no reply is ever called fitting against a constraint that was not checked.

use crate::forms::{Locality, Part};
use serde_json::Value;

/// The keywords a schema may carry. `type`: one of the seven JSON types; `enum`: the values allowed; `required`: the
/// keys an object must have; `properties`: a schema for a key; `additionalProperties`: `false`, or a schema for
/// every other key; `items`: a schema for every entry of an array; `title` and `description` say nothing of a reply.
pub const KEYWORDS: [&str; 8] = ["type", "enum", "required", "properties", "additionalProperties", "items", "title", "description"];

const TYPES: [&str; 7] = ["object", "array", "string", "number", "integer", "boolean", "null"];

/// The deepest a schema may nest. It keeps the walk over a caller's schema bounded: no policy.
pub const DEPTH: usize = 64;

/// The text of a reply: its text parts, in order.
pub fn text_of(parts: &[Part]) -> String {
    parts.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect()
}

/// Why no reply can be held to this schema; `None` when every keyword of it, at every depth, is one this rule
/// checks. A call whose schema has a fault is refused before anything is sent.
pub fn fault(schema: &str) -> Option<String> {
    match serde_json::from_str::<Value>(schema) {
        Ok(schema) => fault_in(&schema, DEPTH),
        Err(_) => Some("it is not JSON".to_string()),
    }
}

fn fault_in(schema: &Value, depth: usize) -> Option<String> {
    let Some(keywords) = schema.as_object() else { return Some("a schema is a JSON object".to_string()) };
    if depth == 0 {
        return Some(format!("it nests deeper than {DEPTH} schemas"));
    }
    for (keyword, value) in keywords {
        let fault = match keyword.as_str() {
            "type" => (!value.as_str().is_some_and(|named| TYPES.contains(&named))).then(|| "`type` names none of the seven JSON types".to_string()),
            "enum" => (!value.is_array()).then(|| "`enum` is not an array".to_string()),
            "required" => (!value.as_array().is_some_and(|keys| keys.iter().all(Value::is_string))).then(|| "`required` is not an array of keys".to_string()),
            "properties" => match value.as_object() {
                Some(properties) => properties.values().find_map(|property| fault_in(property, depth - 1)),
                None => Some("`properties` is not an object".to_string()),
            },
            "additionalProperties" if value.is_boolean() => None,
            "additionalProperties" | "items" => fault_in(value, depth - 1),
            "title" | "description" => None,
            other => Some(format!("the keyword `{}` is not one a reply is held to", other.chars().take(64).collect::<String>())),
        };
        if fault.is_some() {
            return fault;
        }
    }
    None
}

fn of_type(named: Option<&Value>, value: &Value) -> bool {
    match named.and_then(Value::as_str) {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("number") => value.is_number(),
        Some("integer") => {
            value.is_i64()
                || value.is_u64()
                || value.as_f64().is_some_and(|n| n.is_finite() && n.fract() == 0.0)
        }
        Some("boolean") => value.is_boolean(),
        Some("null") => value.is_null(),
        _ => true,
    }
}

/// True when the value fits the schema, at every depth. The schema has no fault ([`fault_in`]).
fn holds(schema: &Value, value: &Value) -> bool {
    let allowed = schema.get("enum").and_then(Value::as_array).is_none_or(|allowed| allowed.contains(value));
    let required = schema.get("required").and_then(Value::as_array).is_none_or(|keys| keys.iter().filter_map(Value::as_str).all(|key| value.get(key).is_some()));
    let (properties, others) = (schema.get("properties").and_then(Value::as_object), schema.get("additionalProperties"));
    let keys = value.as_object().is_none_or(|object| {
        object.iter().all(|(key, value)| match (properties.and_then(|properties| properties.get(key)), others) {
            (Some(property), _) => holds(property, value),
            (None, Some(Value::Bool(admitted))) => *admitted,
            (None, Some(other)) => holds(other, value),
            (None, None) => true,
        })
    });
    let items = schema.get("items").is_none_or(|item| value.as_array().is_none_or(|entries| entries.iter().all(|entry| holds(item, entry))));
    of_type(schema.get("type"), value) && allowed && required && keys && items
}

/// True when the reply's text parses as JSON and fits the schema in full. A schema with a fault fits no reply.
pub fn fits(schema: &str, parts: &[Part]) -> bool {
    let (Ok(reply), Ok(schema)) = (serde_json::from_str::<Value>(text_of(parts).trim()), serde_json::from_str::<Value>(schema)) else { return false };
    fault_in(&schema, DEPTH).is_none() && holds(&schema, &reply)
}

/// Whether an offer is asked again after a reply that did not fit its schema: only over a route the Gate ATTESTS is
/// no third party's, and at most `attempts` times in all. `None`: no route is attested, so no offer is asked again.
pub fn asks_again(attested: Option<Locality>, asking: u64, attempts: u64) -> bool {
    attested.is_some_and(|route| route != Locality::ThirdParty) && asking < attempts
}
