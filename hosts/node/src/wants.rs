//! A form refusal can show field names and the corresponding input schema, never
//! a submitted value. A leaf error shows its nearest enclosing form. Paths use
//! the door's spelling (`bindings[0].name`) even for map keys containing dots.

use serde_json::{Map, Value};
use std::fmt::Write;

fn branch<'s>(schema: &'s Value, value: &Value) -> &'s Value {
    let Some(choices) = schema
        .get("anyOf")
        .or_else(|| schema.get("oneOf"))
        .and_then(Value::as_array)
    else {
        return schema;
    };
    let kind = match value {
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        _ => return schema,
    };
    let mut first = None;
    for choice in choices.iter().filter(|choice| choice["type"] == kind) {
        first.get_or_insert(choice);
        if let (Some(keys), Some(props)) = (value.as_object(), choice["properties"].as_object())
            && keys.keys().any(|key| props.contains_key(key))
        {
            return branch(choice, value);
        }
    }
    first.map_or(schema, |choice| branch(choice, value))
}

/// A scalar error shows the nearest enclosing schema that names fields or choices.
fn has_fields(schema: &Value) -> bool {
    schema.get("properties").is_some()
        || schema.get("enum").is_some()
        || ["anyOf", "oneOf", "prefixItems"].iter().any(|k| {
            schema
                .get(k)
                .and_then(Value::as_array)
                .is_some_and(|bs| bs.iter().any(has_fields))
        })
        || ["items", "additionalProperties"]
            .iter()
            .any(|k| schema.get(k).is_some_and(has_fields))
}

enum Query<'a> {
    Field(&'a str),
    Missing(&'a str),
    Unknown(&'a str),
    Stray,
}

fn unknown<'a>(fields: &'a Map<String, Value>, props: &Map<String, Value>) -> Option<&'a String> {
    fields.keys().find(|key| !props.contains_key(*key))
}

impl Query<'_> {
    fn matches(&self, value: &Value, schema: &Value, path: &str) -> bool {
        match (self, value.as_object(), schema["properties"].as_object()) {
            (Self::Field(target), _, _) => path == *target,
            (Self::Unknown(name), Some(fields), Some(props)) => {
                fields.contains_key(*name) && !props.contains_key(*name)
            }
            (Self::Missing(name), Some(fields), Some(_)) => {
                !fields.contains_key(*name)
                    && schema["required"]
                        .as_array()
                        .is_some_and(|r| r.iter().any(|n| n == *name))
            }
            (Self::Stray, Some(fields), Some(props)) => unknown(fields, props).is_some(),
            _ => false,
        }
    }

    // Walk in submission order. Only one path is live, including for multi-megabyte byte arrays.
    fn find<'s, 'v>(
        &self,
        value: &'v Value,
        raw: Option<&'s Value>,
        path: &mut String,
    ) -> Option<(&'v Value, &'s Value)> {
        if let Self::Field(target) = self {
            if !target.starts_with(path.as_str()) {
                return None;
            }
        } else if raw.is_none() {
            return None;
        }
        let raw = raw.unwrap_or(&Value::Null);
        let schema = branch(raw, value);
        if self.matches(value, schema, path) {
            return Some((value, raw));
        }
        let depth = path.len();
        let visit = |path: &mut String, item, below| {
            if let Some((found, shown)) = self.find(item, below, path) {
                if !matches!(self, Self::Field(_)) || has_fields(shown) {
                    return Some((found, shown));
                }
                path.truncate(depth);
                return Some((found, raw));
            }
            path.truncate(depth);
            None
        };
        match value {
            Value::Object(fields) => {
                for (key, item) in fields {
                    let below = schema["properties"]
                        .get(key)
                        .or_else(|| schema.get("additionalProperties").filter(|t| t.is_object()));
                    if depth != 0 {
                        path.push('.');
                    }
                    path.push_str(key);
                    if let Some(hit) = visit(path, item, below) {
                        return Some(hit);
                    }
                }
            }
            Value::Array(items) => {
                let shared = schema.get("items").filter(|t| t.is_object());
                // No item can hold an unexpected or missing field in a flat byte array.
                if !matches!(self, Self::Field(_)) && !has_fields(schema) {
                    return None;
                }
                for (i, item) in items.iter().enumerate() {
                    let below = shared.or_else(|| schema["prefixItems"].get(i));
                    write!(path, "[{i}]").unwrap();
                    if let Some(hit) = visit(path, item, below) {
                        return Some(hit);
                    }
                }
            }
            _ => {}
        }
        None
    }
}

/// The input schema to show beside a redacted conversion error. Prefer the
/// path reported by the door over inferring a location from serde's message.
pub fn place(sentence: &str, said: &str, value: &Value, schema: &Value) -> (String, Value) {
    let mut path = String::new();
    let quoted = |head: &str| sentence.strip_prefix(head)?.split('`').next();
    let query = said
        .strip_prefix("the field ")
        .and_then(|rest| rest.split(": ").next())
        .map(Query::Field)
        .or_else(|| quoted("unknown field `").map(Query::Unknown))
        .or_else(|| quoted("missing field `").map(Query::Missing));
    let shown = query
        .and_then(|q| q.find(value, Some(schema), &mut path))
        .map_or(schema, |(_, shown)| shown);
    (path, shown.clone())
}

/// The path, unexpected field and allowed fields of the first object that does
/// not match its form. Map entries and open-ended JSON have no declared fields.
pub fn stray(value: &Value, schema: &Value) -> Option<(String, String, Vec<String>)> {
    let mut path = String::new();
    let (object, raw) = Query::Stray.find(value, Some(schema), &mut path)?;
    let props = branch(raw, object)["properties"].as_object()?;
    let field = unknown(object.as_object()?, props)?;
    Some((path, field.clone(), props.keys().cloned().collect()))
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
