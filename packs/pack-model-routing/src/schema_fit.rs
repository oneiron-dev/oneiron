//! Whether a reply fits the schema its call asked for: values in, values out.
//!
//! The old engine asked again after a reply that did not parse (the intent of the old pull request 10362). The rule
//! kept here: the reply's text must parse as JSON, of the type the schema names at its top, with every key the
//! schema requires at its top, and each key the schema describes at its top of the type named there. It is no JSON
//! Schema validator below the top level: the caller reads the reply with its own form.

use crate::forms::Part;
use serde_json::Value;

/// The text of a reply: its text parts, in order.
pub fn text_of(parts: &[Part]) -> String {
    parts.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect()
}

/// True when a call's schema is one a reply can be held to: a JSON object. A call whose schema is not is refused
/// before anything is sent.
pub fn readable(schema: &str) -> bool {
    serde_json::from_str::<Value>(schema).is_ok_and(|schema| schema.is_object())
}

fn of_type(named: Option<&Value>, value: &Value) -> bool {
    match named.and_then(Value::as_str) {
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("number") => value.is_number(),
        Some("integer") => value.is_i64() || value.is_u64(),
        Some("boolean") => value.is_boolean(),
        Some("null") => value.is_null(),
        _ => true,
    }
}

/// True when the reply fits the schema's top level. A schema that does not read fits no reply.
pub fn fits(schema: &str, parts: &[Part]) -> bool {
    let (Ok(reply), Ok(schema)) = (serde_json::from_str::<Value>(text_of(parts).trim()), serde_json::from_str::<Value>(schema)) else { return false };
    let required = schema.get("required").and_then(Value::as_array).is_none_or(|keys| keys.iter().filter_map(Value::as_str).all(|key| reply.get(key).is_some()));
    let described = schema.get("properties").and_then(Value::as_object).is_none_or(|properties| properties.iter().all(|(key, property)| reply.get(key).is_none_or(|value| of_type(property.get("type"), value))));
    of_type(schema.get("type"), &reply) && required && described
}
