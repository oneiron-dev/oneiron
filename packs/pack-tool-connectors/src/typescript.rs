// COPIED FROM crates/oneiron/src/connector_key/typescript.rs @ fc850abbb26
//! A resolved tool schema as TypeScript (`tools.describe`): the type of a
//! tool's `args` and of its delivered reply's `structured_content`, rendered
//! from the schemas the Owner admitted. Pure text with no compiler, so it
//! renders at each read and a renderer change reaches every admitted tool
//! without a new admission.
//!
//! The schema is already resolved (`tool_schema`): no `$ref` is left.
//! Covered: `type` (one or a list), objects (`properties`, `required`,
//! `additionalProperties`), arrays (`items`, `prefixItems`), `const` and
//! `enum` as literal unions, `anyOf`/`oneOf` as unions, `allOf` as an
//! intersection, and each property's `description` and `format` as a doc
//! comment. Anything else renders `unknown`. Its two bounds are parameters
//! (`ParseBounds::typescript_bytes`, `typescript_depth`).

use serde_json::{Map, Value};
use std::collections::BTreeSet;

use crate::bounds::ParseBounds;

/// The TypeScript type of a tool's `args`, from its resolved input schema;
/// `object` when the rendering is longer than the `bounds.typescript_bytes`
/// the Owner set, whole while he has set none.
#[must_use]
pub fn input_typescript(schema: &Value, bounds: &ParseBounds) -> String {
    bounded(schema, "object", bounds)
}

/// The TypeScript type of a delivered reply's `structured_content`, from the
/// tool's resolved output schema; `unknown` when the rendering is longer than
/// the `bounds.typescript_bytes` the Owner set.
#[must_use]
pub fn output_typescript(schema: &Value, bounds: &ParseBounds) -> String {
    bounded(schema, "unknown", bounds)
}

/// Whether `schema` renders within `bounds.typescript_bytes`, so its type is
/// served rather than its fallback. A translator that may type a schema
/// less deeply asks this to keep the deepest typing that is still served.
#[must_use]
pub fn renders_within_bound(schema: &Value, bounds: &ParseBounds) -> bool {
    render(schema, 0, bounds.typescript_depth).len() <= bounds.typescript_bytes
}

fn bounded(schema: &Value, fallback: &str, bounds: &ParseBounds) -> String {
    let rendered = render(schema, 0, bounds.typescript_depth);
    if rendered.len() > bounds.typescript_bytes {
        fallback.to_owned()
    } else {
        rendered
    }
}

/// One schema node as a type; `depth` is its object nesting, for indentation.
/// `max_depth` is `ParseBounds::typescript_depth`: nesting past it renders `unknown`.
fn render(schema: &Value, depth: usize, max_depth: usize) -> String {
    if depth > max_depth {
        return unknown();
    }
    let node = match schema {
        Value::Bool(true) => return unknown(),
        Value::Bool(false) => return "never".to_owned(),
        Value::Object(node) => node,
        _ => return unknown(),
    };
    if let Some(constant) = node.get("const") {
        return literal(constant).unwrap_or_else(unknown);
    }
    if let Some(Value::Array(values)) = node.get("enum") {
        return match values.iter().map(literal).collect::<Option<Vec<_>>>() {
            Some(literals) if !literals.is_empty() => union(literals),
            _ => unknown(),
        };
    }
    let mut parts = Vec::new();
    if let Some(base) = base(node, depth, max_depth) {
        parts.push(base);
    }
    // A combinator whose every variant only constrains (no type of its own,
    // as `anyOf: [{"required": ["a"]}, ...]` does) adds nothing to read.
    for key in ["anyOf", "oneOf"] {
        if let Some(Value::Array(variants)) = node.get(key) {
            let variants = union(variants.iter().map(|v| render(v, depth, max_depth)).collect());
            if variants != unknown() {
                parts.push(variants);
            }
        }
    }
    if let Some(Value::Array(all)) = node.get("allOf") {
        parts.extend(
            all.iter()
                .map(|part| render(part, depth, max_depth))
                .filter(|part| *part != unknown()),
        );
    }
    match parts.len() {
        0 => unknown(),
        1 => parts.remove(0),
        _ => parts
            .into_iter()
            .map(|part| grouped(&part))
            .collect::<Vec<_>>()
            .join(" & "),
    }
}

/// The node's own type, from `type` or, without one, from the keywords that
/// imply it. `None` when it states none.
fn base(node: &Map<String, Value>, depth: usize, max_depth: usize) -> Option<String> {
    match node.get("type") {
        Some(Value::String(kind)) => Some(typed(kind, node, depth, max_depth)),
        Some(Value::Array(kinds)) => Some(union(
            kinds
                .iter()
                .map(|kind| {
                    kind.as_str()
                        .map_or_else(unknown, |kind| typed(kind, node, depth, max_depth))
                })
                .collect(),
        )),
        _ if node.contains_key("properties") || node.contains_key("additionalProperties") => {
            Some(object(node, depth, max_depth))
        }
        _ if node.contains_key("items") || node.contains_key("prefixItems") => {
            Some(array(node, depth, max_depth))
        }
        _ => None,
    }
}

fn typed(kind: &str, node: &Map<String, Value>, depth: usize, max_depth: usize) -> String {
    match kind {
        "string" => "string".to_owned(),
        "number" | "integer" => "number".to_owned(),
        "boolean" => "boolean".to_owned(),
        "null" => "null".to_owned(),
        "array" => array(node, depth, max_depth),
        "object" => object(node, depth, max_depth),
        _ => unknown(),
    }
}

fn array(node: &Map<String, Value>, depth: usize, max_depth: usize) -> String {
    let rest = match node.get("items") {
        Some(Value::Bool(false)) => None,
        Some(items) => Some(render(items, depth, max_depth)),
        None => Some(unknown()),
    };
    match node.get("prefixItems") {
        Some(Value::Array(prefix)) => {
            // `prefixItems` alone admits a shorter array, down to an empty
            // one: only the first `minItems` elements are sure to be there.
            let required = node
                .get("minItems")
                .and_then(Value::as_u64)
                .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX));
            let mut members: Vec<String> = prefix
                .iter()
                .enumerate()
                .map(|(at, item)| {
                    let member = render(item, depth, max_depth);
                    if at < required {
                        member
                    } else {
                        format!("{}?", grouped(&member))
                    }
                })
                .collect();
            if let Some(rest) = rest {
                members.push(format!("...{}[]", grouped(&rest)));
            }
            format!("[{}]", members.join(", "))
        }
        _ => format!("{}[]", grouped(&rest.unwrap_or_else(|| "never".to_owned()))),
    }
}

fn object(node: &Map<String, Value>, depth: usize, max_depth: usize) -> String {
    let pad = "  ".repeat(depth + 1);
    let properties = node.get("properties").and_then(Value::as_object);
    let no_properties = properties.is_none_or(Map::is_empty);
    let required: BTreeSet<&str> = node
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut lines = Vec::new();
    for (name, child) in properties.into_iter().flatten() {
        if let Some(doc) = doc_comment(child) {
            lines.push(format!("{pad}{doc}"));
        }
        let optional = if required.contains(name.as_str()) {
            ""
        } else {
            "?"
        };
        lines.push(format!(
            "{pad}{}{optional}: {};",
            property_key(name),
            render(child, depth + 1, max_depth)
        ));
    }
    // Absent `additionalProperties` admits any other key. A typed index
    // signature beside named properties would have to admit each of their
    // types, so there it reads `unknown`.
    match node.get("additionalProperties") {
        Some(Value::Bool(false)) => {}
        Some(extra @ Value::Object(_)) => {
            let extra = if no_properties {
                render(extra, depth + 1, max_depth)
            } else {
                unknown()
            };
            lines.push(format!("{pad}[key: string]: {extra};"));
        }
        _ if no_properties => lines.push(format!("{pad}[key: string]: unknown;")),
        _ => {}
    }
    if lines.is_empty() {
        "{}".to_owned()
    } else {
        format!("{{\n{}\n{}}}", lines.join("\n"), "  ".repeat(depth))
    }
}

/// A property's `description` and `format`, as one doc comment line.
fn doc_comment(schema: &Value) -> Option<String> {
    let text = |key: &str| {
        schema
            .get(key)
            .and_then(Value::as_str)
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|text| !text.is_empty())
    };
    let doc = match (text("description"), text("format")) {
        (Some(description), Some(format)) => format!("{description} (format: {format})"),
        (Some(description), None) => description,
        (None, Some(format)) => format!("format: {format}"),
        (None, None) => return None,
    };
    Some(format!("/** {} */", doc.replace("*/", "*\\/")))
}

/// A JSON scalar as a TypeScript literal type.
fn literal(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some("null".to_owned()),
        Value::Bool(_) | Value::Number(_) => Some(value.to_string()),
        Value::String(_) => serde_json::to_string(value).ok(),
        Value::Array(_) | Value::Object(_) => None,
    }
}

/// The members as one union, each once in first-seen order; `unknown` when
/// any member is, as TypeScript reads it.
fn union(members: Vec<String>) -> String {
    let mut seen = Vec::new();
    for member in members {
        if member == unknown() {
            return unknown();
        }
        if !seen.contains(&member) {
            seen.push(member);
        }
    }
    match seen.len() {
        0 => "never".to_owned(),
        1 => seen.remove(0),
        _ => seen.join(" | "),
    }
}

/// `text` in parentheses when it is a union or an intersection, so it can
/// stand as an array's element or an intersection's member.
fn grouped(text: &str) -> String {
    if text.contains(" | ") || text.contains(" & ") {
        format!("({text})")
    } else {
        text.to_owned()
    }
}

/// A property name, bare when it is an identifier, else a string literal.
fn property_key(name: &str) -> String {
    let mut chars = name.chars();
    let identifier = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if identifier {
        name.to_owned()
    } else {
        Value::String(name.to_owned()).to_string()
    }
}

fn unknown() -> String {
    "unknown".to_owned()
}

// The old cases (`crates/oneiron/tests/connector_typed_signatures.rs`, the pure ones). Properties render in key
// order here: the workspace's JSON reader keeps no document order (see `PORTED.md`).
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(schema: &Value) -> String {
        input_typescript(schema, &ParseBounds::default())
    }

    fn output(schema: &Value) -> String {
        output_typescript(schema, &ParseBounds::default())
    }

    #[test]
    fn typed_signatures_render_args_and_structured_content() {
        let search_input = json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Words to find."},
                "limit": {"type": "integer", "minimum": 1}
            },
            "required": ["query"]
        });
        assert_eq!(input(&search_input), "{\n  limit?: number;\n  /** Words to find. */\n  query: string;\n}");
        let search_output = json!({
            "type": "object",
            "properties": {"hits": {"type": "array", "items": {
                "type": "object",
                "properties": {"id": {"type": "string"}, "score": {"type": "number"}},
                "required": ["id", "score"]
            }}},
            "required": ["hits"]
        });
        assert_eq!(output(&search_output), "{\n  hits: {\n    id: string;\n    score: number;\n  }[];\n}");
        // Literal unions, nullable types, quoted keys, intersections and an escaped doc comment.
        let mixed = json!({
            "type": "object",
            "properties": {
                "mode": {"enum": ["fast", "exact"]},
                "cursor": {"type": ["string", "null"], "format": "byte"},
                "x-trace": {"const": 7, "description": "Ends a comment */ early."},
                "pair": {"type": "array", "prefixItems": [{"type": "string"}, {"type": "boolean"}], "items": false, "minItems": 2},
                "either": {"anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "number"}}]},
                "free": {"type": "object", "additionalProperties": {"type": "integer"}}
            },
            "required": ["mode"],
            "additionalProperties": false
        });
        assert_eq!(
            input(&mixed),
            "{\n  /** format: byte */\n  cursor?: string | null;\n  either?: string | number[];\n  free?: {\n    \
             [key: string]: number;\n  };\n  mode: \"fast\" | \"exact\";\n  pair?: [string, boolean];\n  \
             /** Ends a comment *\\/ early. */\n  \"x-trace\"?: 7;\n}"
        );
        // An object with no declared keys admits any; `true` reads `unknown`.
        assert_eq!(input(&json!({"type": "object"})), "{\n  [key: string]: unknown;\n}");
        assert_eq!(output(&json!(true)), "unknown");
    }

    /// One huge schema renders whole until a bound is set, and its fallback past the one set.
    #[test]
    fn a_rendering_past_the_bound_is_its_fallback() {
        let properties: serde_json::Map<String, Value> = (0..600)
            .map(|n| {
                (format!("field_{n}"), json!({"type": "string", "description": "A long, repeated description of this field."}))
            })
            .collect();
        let huge = json!({"type": "object", "properties": properties});
        assert!(serde_json::to_vec(&huge).map(|v| v.len()).unwrap_or(0) < 65_536);
        let whole = input(&huge);
        assert!((0..600).all(|n| whole.contains(&format!("field_{n}?: string;"))));
        assert_eq!(output(&huge), whole);
        assert!(renders_within_bound(&huge, &ParseBounds::default()));
        let set = ParseBounds {
            typescript_bytes: 16 * 1024,
            ..ParseBounds::default()
        };
        assert_eq!(input_typescript(&huge, &set), "object");
        assert_eq!(output_typescript(&huge, &set), "unknown");
        assert!(!renders_within_bound(&huge, &set));
        let wide = ParseBounds { typescript_bytes: 1 << 20, ..ParseBounds::default() };
        assert!(renders_within_bound(&huge, &wide));
        // Nesting past the depth bound renders `unknown`.
        let shallow = ParseBounds { typescript_depth: 0, ..ParseBounds::default() };
        let nested = json!({"type": "object", "properties": {"a": {"type": "object", "properties": {"b": {"type": "string"}}}}});
        assert_eq!(input_typescript(&nested, &shallow), "{\n  a?: unknown;\n}");
    }

    /// Fix REVIEW-7972 round 2, P1 1: a tuple guarantees only the prefix elements `minItems` requires; each later
    /// one reads optional, since `prefixItems` alone allows an empty array.
    #[test]
    fn a_tuple_prefix_past_min_items_reads_optional() {
        let schema = json!({
            "type": "object",
            "properties": {"v": {"type": "array", "prefixItems": [{"type": "string"}], "items": false}},
            "required": ["v"]
        });
        assert_eq!(output(&schema), "{\n  v: [string?];\n}");
        assert_eq!(
            input(&json!({"type": "array", "prefixItems": [{"type": "string"}, {"type": ["number", "null"]}], "minItems": 1})),
            "[string, (number | null)?, ...unknown[]]"
        );
        assert_eq!(
            input(&json!({"type": "array", "prefixItems": [{"type": "string"}, {"type": "boolean"}],
                          "items": {"type": "integer"}, "minItems": 3})),
            "[string, boolean, ...number[]]"
        );
    }
}
