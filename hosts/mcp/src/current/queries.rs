//! The queries of revision 2026-07-28. `server/discover` is static: the same catalogue for every caller, asked first
//! or later, read off this program alone (no seat, door, hook, setup, start or board). `tools/list` is the legacy
//! catalogue itself, the seat's own ([`Server::catalogue`]), each tool's schemas checked as JSON Schema 2020-12 before
//! it is sent; the legacy list is not touched.

use super::{
    Group, Refusal, Replies, Request, SERVER_KEY, Server, capabilities, identity, kind, supported,
    tools,
};
use crate::head;
use serde_json::{Map, Value, json};

const DISCOVER: &str = "server/discover";
const LIST: &str = "tools/list";

/// How long a client may keep the discovery: this program gives the same one at every call.
const DISCOVER_TTL_MS: u64 = 3_600_000;

/// The dialect a schema here is checked as, the default of revision 2026-07-28 and the one a schema may name.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// The names a schema's `type` may hold.
const TYPES: [&str; 7] = [
    "string", "integer", "number", "boolean", "object", "array", "null",
];

/// The queries: discovery (new in this revision) and the list of tools.
pub(super) const GROUP: Group = Group {
    methods: &[DISCOVER, LIST],
    fresh: &[DISCOVER],
    capabilities: tools,
    answer,
};

fn answer(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    match request.method {
        DISCOVER => Ok(discovered()),
        _ => listed(server, replies, request.params),
    }
}

/// The discovery: every revision this server speaks (newest first), its capabilities and its identity; public, the
/// same for every caller.
fn discovered() -> Value {
    json!({
        "supportedVersions": supported(),
        "capabilities": capabilities(),
        "_meta": {SERVER_KEY: identity()},
        "ttlMs": DISCOVER_TTL_MS,
        "cacheScope": "public",
    })
}

/// The list of tools: the legacy catalogue for this seat, mode and installation, private to the seat and stale at
/// once (it is the seat's grant, read now), every tool on one page; refused whole when a schema is no JSON Schema
/// 2020-12, never sent wrong.
fn listed(
    server: &Server,
    replies: &Replies,
    params: &Map<String, Value>,
) -> Result<Value, Refusal> {
    if let Some(cursor) = params.get("cursor") {
        let cursor = head(&cursor.to_string());
        return Err(Refusal::Params(format!(
            "tools/list gives every tool on one page: the cursor {cursor} names none"
        )));
    }
    let tools = server.catalogue(replies).map_err(Refusal::of)?;
    match tools.iter().find_map(tool_fault) {
        Some(fault) => Err(Refusal::Internal(fault)),
        None => Ok(json!({"tools": tools, "ttlMs": 0, "cacheScope": "private"})),
    }
}

/// What makes a tool's schemas no JSON Schema 2020-12 (both roots objects in that dialect; its input with type
/// `"object"` at the root), by name.
fn tool_fault(tool: &Value) -> Option<String> {
    let fault = root_fault(&tool["inputSchema"], "inputSchema", true).or_else(|| {
        tool.get("outputSchema")
            .and_then(|output| root_fault(output, "outputSchema", false))
    });
    let name = tool["name"].as_str().unwrap_or("-");
    fault.map(|why| format!("the tool {name} has no JSON Schema 2020-12 to list: {why}"))
}

/// What makes a tool's root schema (`inputSchema` or `outputSchema`) no JSON Schema 2020-12 object.
fn root_fault(schema: &Value, at: &str, object_type: bool) -> Option<String> {
    if !schema.is_object() {
        return Some(format!(
            "{at} is {}: a tool schema is an object",
            kind(schema)
        ));
    }
    if object_type && schema.get("type").and_then(Value::as_str) != Some("object") {
        return Some(format!("{at} has no type \"object\" at its root"));
    }
    if schema
        .get("$schema")
        .is_some_and(|dialect| dialect != DIALECT)
    {
        return Some(format!("{at} names another dialect than {DIALECT}"));
    }
    schema_fault(schema, at)
}

/// What makes `schema` (at `at`) no JSON Schema 2020-12 by the rules of its meta-schema: a schema is an object or a
/// boolean, and each keyword it holds is of its kind.
fn schema_fault(schema: &Value, at: &str) -> Option<String> {
    match schema {
        Value::Bool(_) => None,
        Value::Object(fields) => fields
            .iter()
            .find_map(|(keyword, value)| keyword_fault(keyword, value, at)),
        other => Some(format!(
            "{at} is {}: a schema is an object or a boolean",
            kind(other)
        )),
    }
}

/// What makes `value` no value of the keyword `keyword` in the schema at `at`; a keyword the dialect does not name
/// is an annotation of the schema's own and fits.
fn keyword_fault(keyword: &str, value: &Value, at: &str) -> Option<String> {
    let at = format!("{at}.{keyword}");
    let fits = match keyword {
        "properties" | "patternProperties" | "$defs" | "dependentSchemas" | "definitions" => {
            return map_fault(value, &at);
        }
        "dependencies" => return dependencies_fault(value, &at),
        "allOf" | "anyOf" | "oneOf" | "prefixItems" => return list_fault(value, &at),
        "items"
        | "additionalProperties"
        | "not"
        | "contains"
        | "if"
        | "then"
        | "else"
        | "propertyNames"
        | "unevaluatedItems"
        | "unevaluatedProperties"
        | "contentSchema" => return schema_fault(value, &at),
        "$schema" => value.as_str().is_some_and(is_uri),
        "$id" => value.as_str().is_some_and(is_id),
        "$ref" | "$dynamicRef" | "$recursiveRef" => value.as_str().is_some_and(uri_reference),
        "$anchor" | "$dynamicAnchor" | "$recursiveAnchor" => {
            value.as_str().is_some_and(anchor_fits)
        }
        "$vocabulary" => vocabulary_fits(value),
        "$comment" | "title" | "description" | "pattern" | "format" | "contentEncoding"
        | "contentMediaType" => value.is_string(),
        "type" => types_fit(value),
        "required" => unique_texts(value),
        "enum" | "examples" => value.is_array(),
        "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" => value.is_number(),
        "multipleOf" => value.as_f64().is_some_and(|n| n > 0.0 && n.is_finite()),
        "minItems" | "maxItems" | "minLength" | "maxLength" | "minProperties" | "maxProperties"
        | "minContains" | "maxContains" => value.is_u64(),
        "uniqueItems" | "deprecated" | "readOnly" | "writeOnly" => value.is_boolean(),
        "dependentRequired" => value
            .as_object()
            .is_some_and(|names| names.values().all(unique_texts)),
        "const" | "default" => true,
        _ => true,
    };
    (!fits).then(|| format!("{at} is not of its kind: {}", head(&value.to_string())))
}

/// Whether `text` matches the JSON Schema 2020-12 anchor syntax `^[A-Za-z_][A-Za-z0-9._-]*$`.
fn anchor_fits(text: &str) -> bool {
    let bytes = text.as_bytes();
    let tail = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
    bytes
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && bytes[1..].iter().all(tail)
}

/// Whether `value` is a `$vocabulary` map: an object mapping RFC 3986 URIs to booleans.
fn vocabulary_fits(value: &Value) -> bool {
    value.as_object().is_some_and(|vocab| {
        vocab
            .iter()
            .all(|(uri, required)| is_uri(uri) && required.is_boolean())
    })
}

/// Whether `text` is a valid `$id`: a URI-reference with no non-empty fragment (`^[^#]*#?$`).
fn is_id(text: &str) -> bool {
    uri_reference(text) && text.split_once('#').is_none_or(|(_, frag)| frag.is_empty())
}

/// Whether `text` is an RFC 3986 URI (`scheme:rest`).
fn is_uri(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once(':') else {
        return false;
    };
    let s = scheme.as_bytes();
    let valid_scheme = s.first().is_some_and(u8::is_ascii_alphabetic)
        && s.iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    valid_scheme && !rest.is_empty() && rest != "//" && uri_reference(rest)
}

/// Whether `text` is an RFC 3986 URI-reference (at most one `#`, valid URI bytes and `%HH` escapes).
fn uri_reference(text: &str) -> bool {
    match text.split_once('#') {
        Some((before, after)) => uri_part(before) && uri_part(after),
        None => uri_part(text),
    }
}

/// Whether `part` holds only valid RFC 3986 URI bytes (excluding `#`) and well-formed `%HH` escapes.
fn uri_part(part: &str) -> bool {
    let mut bytes = part.bytes();
    while let Some(b) = bytes.next() {
        if !uri_step(b, &mut bytes) {
            return false;
        }
    }
    true
}

/// Validates one byte (or `%HH` escape) of a URI segment.
fn uri_step(b: u8, rest: &mut std::str::Bytes<'_>) -> bool {
    match b {
        b'%' => {
            rest.next().is_some_and(|x| x.is_ascii_hexdigit())
                && rest.next().is_some_and(|x| x.is_ascii_hexdigit())
        }
        other => uri_byte(other),
    }
}

/// Whether `b` is an allowed unescaped RFC 3986 URI byte (excluding `#`).
fn uri_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'-' | b'.'
                | b'_'
                | b'~'
                | b':'
                | b'/'
                | b'?'
                | b'['
                | b']'
                | b'@'
                | b'!'
                | b'$'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b';'
                | b'='
        )
}

/// What makes `value` (at `at`) no `dependencies` map (each value a subschema or a list of unique field names).
fn dependencies_fault(value: &Value, at: &str) -> Option<String> {
    let Some(entries) = value.as_object() else {
        return Some(format!(
            "{at} is {}: it maps names to schemas or field lists",
            kind(value)
        ));
    };
    entries.iter().find_map(|(name, entry)| {
        let here = format!("{at}.{name}");
        match entry {
            Value::Array(_) => (!unique_texts(entry))
                .then(|| format!("{here} is not a list of unique field names")),
            other => schema_fault(other, &here),
        }
    })
}

/// Whether `value` is a `type`: one of the seven names, or a list of them, one at least, each once.
fn types_fit(value: &Value) -> bool {
    let name = |value: &Value| value.as_str().is_some_and(|name| TYPES.contains(&name));
    match value {
        Value::Array(names) => !names.is_empty() && names.iter().all(name) && unique_texts(value),
        single => name(single),
    }
}

/// Whether `value` is a list of texts, each once.
fn unique_texts(value: &Value) -> bool {
    let Some(items) = value.as_array() else {
        return false;
    };
    items
        .iter()
        .enumerate()
        .all(|(at, item)| item.is_string() && !items[..at].contains(item))
}

/// What makes `value` (at `at`) no map of names to schemas.
fn map_fault(value: &Value, at: &str) -> Option<String> {
    let Some(schemas) = value.as_object() else {
        return Some(format!("{at} is {}: it maps names to schemas", kind(value)));
    };
    schemas
        .iter()
        .find_map(|(name, schema)| schema_fault(schema, &format!("{at}.{name}")))
}

/// What makes `value` (at `at`) no list of schemas, one at least.
fn list_fault(value: &Value, at: &str) -> Option<String> {
    match value.as_array() {
        Some(schemas) if !schemas.is_empty() => schemas
            .iter()
            .enumerate()
            .find_map(|(n, schema)| schema_fault(schema, &format!("{at}[{n}]"))),
        _ => Some(format!("{at} is no list of schemas with one at least")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schema_is_checked_by_the_rules_of_2020_12() {
        let fits = json!({
            "type": "object",
            "properties": {
                "args": {"type": ["string", "null"], "description": "the args"},
                "place": true,
                "list": {"type": "array", "prefixItems": [{"type": "integer"}], "items": false},
            },
            "required": ["args"],
            "additionalProperties": false,
            "$defs": {"one": {"oneOf": [{"type": "string"}, {"enum": [1]}], "not": {"const": 2}}},
            "allOf": [{"$ref": "#/$defs/one"}],
        });
        assert_eq!(schema_fault(&fits, "inputSchema"), None);
        for wrong in [
            json!({"type": "object", "oneOf": []}),
            json!({"type": "object", "prefixItems": []}),
            json!({"type": "array", "items": [{"type": "string"}]}),
            json!({"type": ["string", "string"]}),
            json!({"type": []}),
            json!({"type": "text"}),
            json!({"required": ["a", "a"]}),
            json!({"properties": {"a": 1}}),
            json!({"patternProperties": []}),
            json!({"anyOf": {"type": "string"}}),
            json!({"not": "string"}),
            json!({"$ref": 1}),
            json!({"properties": {"deep": {"additionalProperties": {"type": 5}}}}),
        ] {
            assert!(schema_fault(&wrong, "inputSchema").is_some(), "{wrong}");
        }
    }

    #[test]
    fn a_tool_is_listed_with_an_object_at_the_root_of_its_input() {
        assert_eq!(tool_fault(&crate::more_tool(8_000)), None);
        assert_eq!(tool_fault(&crate::map_tool()), None);
        let draft = "http://json-schema.org/draft-07/schema#";
        for wrong in [
            json!({"name": "a", "inputSchema": {"type": "string"}}),
            json!({"name": "a", "inputSchema": {"type": "object", "$schema": draft}}),
            json!({"name": "a", "inputSchema": {"type": "object"}, "outputSchema": {"type": 1}}),
        ] {
            assert!(tool_fault(&wrong).is_some(), "{wrong}");
        }
    }

    #[test]
    fn july_schema_check_enforces_2020_12_keywords_and_object_roots() {
        let valid_tool = json!({
            "name": "valid_tool",
            "inputSchema": {
                "$schema": DIALECT,
                "$id": "https://example.com/tool/input",
                "$anchor": "root_Anchor.1-x",
                "$dynamicAnchor": "_dyn.A-2",
                "$vocabulary": {
                    "https://json-schema.org/draft/2020-12/vocab/core": true,
                    "https://json-schema.org/draft/2020-12/vocab/content": false
                },
                "type": "object",
                "properties": {
                    "args": {
                        "type": "string",
                        "contentMediaType": "application/json",
                        "contentSchema": {"type": "object", "additionalProperties": false},
                        "readOnly": true
                    },
                    "flag": true
                },
                "additionalProperties": false,
                "x-custom": 42
            },
            "outputSchema": {
                "$schema": DIALECT,
                "type": "object",
                "properties": {"ok": {"type": "boolean"}},
                "additionalProperties": false
            }
        });
        assert_eq!(tool_fault(&valid_tool), None);

        let draft = "http://json-schema.org/draft-07/schema#";
        for wrong in [
            json!({
                "name": "bad_content_schema",
                "inputSchema": {"type": "object", "properties": {"args": {"type": "string", "contentSchema": 1}}}
            }),
            json!({
                "name": "bad_nested_content_schema",
                "inputSchema": {"type": "object", "properties": {"args": {"type": "string", "contentSchema": {"type": 1}}}}
            }),
            json!({
                "name": "bad_anchor_space",
                "inputSchema": {"type": "object", "$anchor": "bad anchor"}
            }),
            json!({
                "name": "bad_anchor_digit",
                "inputSchema": {"type": "object", "$anchor": "1abc"}
            }),
            json!({
                "name": "bad_anchor_empty",
                "inputSchema": {"type": "object", "$anchor": ""}
            }),
            json!({
                "name": "bad_dynamic_anchor",
                "inputSchema": {"type": "object", "$dynamicAnchor": "bad anchor"}
            }),
            json!({
                "name": "bad_vocabulary_value",
                "inputSchema": {"type": "object", "$vocabulary": {"https://json-schema.org/draft/2020-12/vocab/core": 1}}
            }),
            json!({
                "name": "bad_vocabulary_uri",
                "inputSchema": {"type": "object", "$vocabulary": {"not a uri": true}}
            }),
            json!({
                "name": "bad_vocabulary_type",
                "inputSchema": {"type": "object", "$vocabulary": []}
            }),
            json!({
                "name": "bad_readonly",
                "inputSchema": {"type": "object", "readOnly": "yes"}
            }),
            json!({
                "name": "bad_additional_properties",
                "inputSchema": {"type": "object", "additionalProperties": 1}
            }),
            json!({
                "name": "bad_id_fragment",
                "inputSchema": {"type": "object", "$id": "https://example.com/s#frag"}
            }),
            json!({
                "name": "bad_definitions",
                "inputSchema": {"type": "object", "definitions": {"x": 1}}
            }),
            json!({
                "name": "bad_dependencies",
                "inputSchema": {"type": "object", "dependencies": {"a": ["b", "b"]}}
            }),
            json!({
                "name": "bool_output_false",
                "inputSchema": {"type": "object"},
                "outputSchema": false
            }),
            json!({
                "name": "bool_output_true",
                "inputSchema": {"type": "object"},
                "outputSchema": true
            }),
            json!({
                "name": "null_output",
                "inputSchema": {"type": "object"},
                "outputSchema": null
            }),
            json!({
                "name": "wrong_dialect_output",
                "inputSchema": {"type": "object"},
                "outputSchema": {"$schema": draft, "type": "object"}
            }),
            json!({
                "name": "bool_input_false",
                "inputSchema": false
            }),
        ] {
            assert!(tool_fault(&wrong).is_some(), "expected rejection: {wrong}");
        }
    }
}
