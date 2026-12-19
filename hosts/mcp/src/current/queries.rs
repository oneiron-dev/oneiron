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

impl Server {
    /// Checks one tool entry against the JSON Schema 2020-12 rules enforced by `tools/list`.
    pub fn tool_schema_fault(tool: &Value) -> Option<String> {
        tool_fault(tool)
    }
}

/// What makes a tool's root schema (`inputSchema` or `outputSchema`) no JSON Schema 2020-12 object.
pub(super) fn root_fault(schema: &Value, at: &str, object_type: bool) -> Option<String> {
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
        | "minContains" | "maxContains" => nonnegative_integer(value),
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

/// Whether `value` is a JSON Schema 2020-12 non-negative integer (`u64` or finite integer-valued float).
fn nonnegative_integer(value: &Value) -> bool {
    value.is_u64()
        || value
            .as_f64()
            .is_some_and(|v| v.is_finite() && v >= 0.0 && v.fract() == 0.0 && v <= u64::MAX as f64)
}

/// Whether `text` is an RFC 3986 URI (`scheme ":" hier-part [ "?" query ] [ "#" fragment ]`).
fn is_uri(text: &str) -> bool {
    let Some((head, query, frag)) = split_uri(text) else {
        return false;
    };
    let Some((scheme, hier)) = head.split_once(':') else {
        return false;
    };
    let has_body = !hier.is_empty() || query.is_some() || frag.is_some();
    is_scheme(scheme) && has_body && hier != "//" && is_hier_part(hier)
}

/// Whether `text` is an RFC 3986 URI-reference (`URI / relative-ref`).
fn uri_reference(text: &str) -> bool {
    let Some((head, _, _)) = split_uri(text) else {
        return false;
    };
    if let Some(after) = head.strip_prefix("//") {
        return is_authority_path(after);
    }
    let first = head.split_once('/').map_or(head, |(seg, _)| seg);
    if first.contains(':') {
        return is_uri(text);
    }
    is_path(head)
}

/// Splits `text` into `(head, query, fragment)`, validating `query` and `fragment` per RFC 3986.
fn split_uri(text: &str) -> Option<(&str, Option<&str>, Option<&str>)> {
    let (before_frag, frag) = split_part(text, '#')?;
    let (head, query) = split_part(before_frag, '?')?;
    Some((head, query, frag))
}

/// Splits `text` on the first `sep`, validating the optional suffix as an RFC 3986 query or fragment.
fn split_part(text: &str, sep: char) -> Option<(&str, Option<&str>)> {
    match text.split_once(sep) {
        Some((head, tail)) => is_query_or_frag(tail).then_some((head, Some(tail))),
        None => Some((text, None)),
    }
}

/// Whether `scheme` matches RFC 3986 `ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`.
fn is_scheme(scheme: &str) -> bool {
    let bytes = scheme.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// Whether `hier` matches RFC 3986 `hier-part`.
fn is_hier_part(hier: &str) -> bool {
    match hier.strip_prefix("//") {
        Some(after) => is_authority_path(after),
        None => is_path(hier),
    }
}

/// Whether `after` (following `"//"`) matches RFC 3986 `authority path-abempty`.
fn is_authority_path(after: &str) -> bool {
    match after.split_once('/') {
        Some((authority, path)) => is_authority(authority) && is_path(path),
        None => is_authority(after),
    }
}

/// Whether `authority` matches RFC 3986 `[ userinfo "@" ] host [ ":" port ]`.
fn is_authority(authority: &str) -> bool {
    match authority.split_once('@') {
        Some((userinfo, host_port)) => is_userinfo(userinfo) && is_host_port(host_port),
        None => is_host_port(authority),
    }
}

/// Whether `host_port` matches RFC 3986 `host [ ":" port ]`.
fn is_host_port(host_port: &str) -> bool {
    if let Some(after_open) = host_port.strip_prefix('[') {
        return after_open
            .split_once(']')
            .is_some_and(|(literal, tail)| is_ip_literal(literal) && is_optional_port(tail));
    }
    match host_port.split_once(':') {
        Some((host, port)) => is_reg_name(host) && is_port(port),
        None => is_reg_name(host_port),
    }
}

/// Whether `tail` after `]` in an IP-literal host is empty or `":" *DIGIT`.
fn is_optional_port(tail: &str) -> bool {
    tail.is_empty() || tail.strip_prefix(':').is_some_and(is_port)
}

/// Whether `port` matches RFC 3986 `*DIGIT`.
fn is_port(port: &str) -> bool {
    port.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `literal` (inside `[...]`) matches RFC 3986 `IPv6address / IPvFuture`.
fn is_ip_literal(literal: &str) -> bool {
    if let Some(rest) = literal.strip_prefix(['v', 'V']) {
        return is_ipvfuture(rest);
    }
    literal.parse::<std::net::Ipv6Addr>().is_ok()
}

/// Whether `rest` (after `v`/`V`) matches RFC 3986 `1*HEXDIG "." 1*( unreserved / sub-delims / ":" )`.
fn is_ipvfuture(rest: &str) -> bool {
    let Some((ver, addr)) = rest.split_once('.') else {
        return false;
    };
    !ver.is_empty()
        && ver.bytes().all(|b| b.is_ascii_hexdigit())
        && !addr.is_empty()
        && addr
            .bytes()
            .all(|b| is_unreserved(b) || is_sub_delim(b) || b == b':')
}

/// Whether `text` matches RFC 3986 `userinfo`.
fn is_userinfo(text: &str) -> bool {
    pct_bytes(text, |b| is_unreserved(b) || is_sub_delim(b) || b == b':')
}

/// Whether `text` matches RFC 3986 `reg-name`.
fn is_reg_name(text: &str) -> bool {
    pct_bytes(text, |b| is_unreserved(b) || is_sub_delim(b))
}

/// Whether `text` matches `*( pchar / "/" )`.
fn is_path(text: &str) -> bool {
    pct_bytes(text, |b| is_pchar_byte(b) || b == b'/')
}

/// Whether `text` matches RFC 3986 `query` and `fragment` (`*( pchar / "/" / "?" )`).
fn is_query_or_frag(text: &str) -> bool {
    pct_bytes(text, |b| is_pchar_byte(b) || matches!(b, b'/' | b'?'))
}

/// Whether every byte in `text` is a valid `%HH` escape or satisfies `allowed`.
fn pct_bytes(text: &str, allowed: fn(u8) -> bool) -> bool {
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if !pct_step(b, &mut bytes, allowed) {
            return false;
        }
    }
    true
}

/// Validates one byte (or `%HH` escape) against `allowed`.
fn pct_step(b: u8, rest: &mut std::str::Bytes<'_>, allowed: fn(u8) -> bool) -> bool {
    match b {
        b'%' => {
            rest.next().is_some_and(|x| x.is_ascii_hexdigit())
                && rest.next().is_some_and(|x| x.is_ascii_hexdigit())
        }
        other => allowed(other),
    }
}

/// Whether `b` is an unescaped RFC 3986 `pchar` byte.
fn is_pchar_byte(b: u8) -> bool {
    is_unreserved(b) || is_sub_delim(b) || matches!(b, b':' | b'@')
}

/// Whether `b` is an RFC 3986 `unreserved` byte.
fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// Whether `b` is an RFC 3986 `sub-delims` byte.
fn is_sub_delim(b: u8) -> bool {
    matches!(
        b,
        b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'='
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

    #[test]
    fn rfc3986_uri_authority_port_and_integer_valued_floats() {
        for bad_uri in [
            "https://example.com:bad/vocab",
            "https://example.com:bad",
            "https://example.com:80:90/vocab",
            "https://example.com:80a/vocab",
            "https://[::1]:bad/vocab",
            "https://[bad]/vocab",
            "https://[::1]extra/vocab",
            "https://a@b@example.com/vocab",
            "https://example.com/a[0]",
            "https://",
            "http:",
        ] {
            let vocab_tool = json!({
                "name": "bad_vocab",
                "inputSchema": {"type": "object", "$vocabulary": {bad_uri: true}}
            });
            assert!(
                tool_fault(&vocab_tool).is_some(),
                "expected $vocabulary rejection: {bad_uri}"
            );
            let ref_tool = json!({
                "name": "bad_ref",
                "inputSchema": {"type": "object", "properties": {"x": {"$ref": bad_uri}}}
            });
            assert!(
                tool_fault(&ref_tool).is_some(),
                "expected $ref rejection: {bad_uri}"
            );
        }
        let bad_netpath_ref = json!({
            "name": "bad_netpath_ref",
            "inputSchema": {"type": "object", "properties": {"x": {"$ref": "//example.com:bad/vocab"}}}
        });
        assert!(tool_fault(&bad_netpath_ref).is_some());

        for good_uri in [
            "https://example.com:8080/vocab",
            "https://example.com:/vocab",
            "https://[::1]:8443/vocab?a=1#frag",
            "https://[v1.fe80::a+en1]/vocab",
            "https://user:pass@example.com:443/path",
            "file:///etc/hosts",
            "urn:isbn:0451450523",
        ] {
            let vocab_tool = json!({
                "name": "good_vocab",
                "inputSchema": {"type": "object", "$vocabulary": {good_uri: true}}
            });
            assert_eq!(
                tool_fault(&vocab_tool),
                None,
                "good $vocabulary: {good_uri}"
            );
            let ref_tool = json!({
                "name": "good_ref",
                "inputSchema": {"type": "object", "properties": {"x": {"$ref": good_uri}}}
            });
            assert_eq!(tool_fault(&ref_tool), None, "good $ref: {good_uri}");
        }
        for good_ref in [
            "",
            "#/$defs/one",
            "//example.com:8080/vocab",
            "schemas/a:b.json#x",
        ] {
            let ref_tool = json!({
                "name": "good_rel_ref",
                "inputSchema": {"type": "object", "properties": {"x": {"$ref": good_ref}}}
            });
            assert_eq!(
                tool_fault(&ref_tool),
                None,
                "good relative $ref: {good_ref}"
            );
        }

        let float_tool: Value = serde_json::from_str(
            r#"{
                "name": "float_int_tool",
                "inputSchema": {
                    "type": "object",
                    "minProperties": 0.0,
                    "maxProperties": 5.0,
                    "properties": {
                        "payload": {
                            "type": "string",
                            "minLength": 1.0,
                            "maxLength": 100.0,
                            "contentMediaType": "application/json",
                            "contentSchema": {
                                "type": "array",
                                "minItems": 1.0,
                                "maxItems": 10.0,
                                "minContains": 1.0,
                                "maxContains": 2.0
                            }
                        }
                    }
                }
            }"#,
        )
        .unwrap();
        assert!(
            !float_tool["inputSchema"]["properties"]["payload"]["contentSchema"]["minItems"]
                .is_u64()
        );
        assert_eq!(tool_fault(&float_tool), None);

        for bad_num in ["-1", "-1.0", "1.5", "1e30", r#""1""#, "true"] {
            let tool: Value = serde_json::from_str(&format!(
                r#"{{"name":"bad_n","inputSchema":{{"type":"object","properties":{{"a":{{"type":"string","contentMediaType":"application/json","contentSchema":{{"type":"array","minItems":{bad_num}}}}}}}}}}}"#
            ))
            .unwrap();
            assert!(
                tool_fault(&tool).is_some(),
                "expected minItems rejection: {bad_num}"
            );
        }
    }
}
