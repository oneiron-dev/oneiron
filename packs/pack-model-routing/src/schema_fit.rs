//! Whether a reply fits the schema its call asked for: values in, values out.
//!
//! The old engine asked again after a reply that did not parse (the intent of the old pull request 10362). The rule
//! kept here is that one: the reply's text must parse as JSON, of the type the schema names at its top, with every
//! key the schema requires at its top. It is no JSON Schema validator: the caller reads the reply with its own form.

use crate::forms::Part;
use serde_json::Value;

/// The text of a reply: its text parts, in order.
pub fn text_of(parts: &[Part]) -> String {
    parts.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect()
}

/// True when the reply fits the schema's top level. A schema that is not JSON asks for nothing.
pub fn fits(schema: &str, parts: &[Part]) -> bool {
    let Ok(reply) = serde_json::from_str::<Value>(text_of(parts).trim()) else { return false };
    let Ok(schema) = serde_json::from_str::<Value>(schema) else { return true };
    let of_type = match schema.get("type").and_then(Value::as_str) {
        Some("object") => reply.is_object(),
        Some("array") => reply.is_array(),
        Some("string") => reply.is_string(),
        Some("number") => reply.is_number(),
        Some("integer") => reply.is_i64() || reply.is_u64(),
        Some("boolean") => reply.is_boolean(),
        _ => true,
    };
    let required = schema.get("required").and_then(Value::as_array).map_or(true, |keys| keys.iter().filter_map(Value::as_str).all(|key| reply.get(key).is_some()));
    of_type && required
}
