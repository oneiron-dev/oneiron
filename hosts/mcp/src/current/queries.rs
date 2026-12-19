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

/// What makes a tool's schemas no JSON Schema 2020-12 (its input an object at the root, in that dialect), by name.
fn tool_fault(tool: &Value) -> Option<String> {
    let input = &tool["inputSchema"];
    let fault = if input["type"] != "object" {
        Some("inputSchema has no type \"object\" at its root".to_string())
    } else if input
        .get("$schema")
        .is_some_and(|dialect| dialect != DIALECT)
    {
        Some(format!("inputSchema names another dialect than {DIALECT}"))
    } else {
        let output = || {
            tool.get("outputSchema")
                .and_then(|output| schema_fault(output, "outputSchema"))
        };
        schema_fault(input, "inputSchema").or_else(output)
    };
    let name = tool["name"].as_str().unwrap_or("-");
    fault.map(|why| format!("the tool {name} has no JSON Schema 2020-12 to list: {why}"))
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
        "properties" | "patternProperties" | "$defs" | "dependentSchemas" => {
            return map_fault(value, &at);
        }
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
        | "unevaluatedProperties" => return schema_fault(value, &at),
        "$schema" | "$id" | "$ref" | "$anchor" | "$dynamicRef" | "$dynamicAnchor" | "$comment"
        | "title" | "description" | "pattern" | "format" | "contentEncoding"
        | "contentMediaType" => value.is_string(),
        "type" => types_fit(value),
        "required" => unique_texts(value),
        "enum" | "examples" => value.is_array(),
        "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" => value.is_number(),
        "multipleOf" => value.as_f64().is_some_and(|n| n > 0.0),
        "minItems" | "maxItems" | "minLength" | "maxLength" | "minProperties" | "maxProperties"
        | "minContains" | "maxContains" => value.is_u64(),
        "uniqueItems" | "deprecated" | "readOnly" | "writeOnly" => value.is_boolean(),
        "dependentRequired" => value
            .as_object()
            .is_some_and(|names| names.values().all(unique_texts)),
        _ => true,
    };
    (!fits).then(|| format!("{at} is not of its kind: {}", head(&value.to_string())))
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
}
