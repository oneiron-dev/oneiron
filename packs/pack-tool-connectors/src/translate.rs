// PORTED FROM crates/oneiron-server/src/connector_translate/mod.rs @ fc850abbb26
//! API documents as tools. A document is a second way to list a server's tools: each operation becomes one
//! [`TranslatedTool`], and from there admission takes over unchanged (screening, resolve, the slate, the Owner's
//! yes). What a tool server learns from its wire, a translated tool carries in its [`HttpOperation`]: where its
//! call goes under the installed endpoint.
//!
//! The format is read from the document itself: an `openapi` key is an OpenAPI 3.0 or 3.1 document, a
//! `discoveryVersion` key a Discovery one.

mod discovery;
mod openapi;

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use url::Url;

use crate::bounds::ParseBounds;
use crate::http_operation::HttpOperation;
use crate::typescript::renders_within_bound;

/// The name of the argument that holds the request body.
pub const BODY_ARGUMENT: &str = "body";

/// One operation as a tool, before admission.
#[derive(Debug, Clone, PartialEq)]
pub struct TranslatedTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    /// The reply's schema, when the document declares an object one.
    pub output_schema: Option<Value>,
    pub read_only: bool,
    pub destructive: bool,
    /// A retry after an ambiguous reply sends no second effect.
    pub idempotent: bool,
    pub http: HttpOperation,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Translation {
    /// The document's format and version, pinned in place of a protocol revision: `openapi-3.0`, `openapi-3.1`
    /// or `discovery-v1`.
    pub revision: String,
    pub tools: Vec<TranslatedTool>,
    /// What the document holds that became no tool, each with why. The register reply lists them.
    pub skipped: Vec<String>,
}

/// Translates `document` (JSON or YAML) for the server installed at `endpoint`. Every call of the result goes to
/// `endpoint`. A refusal is one line naming what could not translate.
pub fn translate(document: &[u8], endpoint: &str, bounds: &ParseBounds) -> Result<Translation, String> {
    if document.len() > bounds.document_bytes {
        return Err(format!("the API document is over {} bytes (document_bytes)", bounds.document_bytes));
    }
    let endpoint = Url::parse(endpoint).map_err(|_| "the installed endpoint is not a URL".to_owned())?;
    let document: Value = match serde_json::from_slice(document) {
        Ok(document) => document,
        Err(_) => serde_yaml_ng::from_slice(document)
            .map_err(|_| "the API document is neither JSON nor YAML".to_owned())?,
    };
    if document.get("openapi").is_some() {
        return openapi::translate(&document, &endpoint, bounds);
    }
    if document.get("discoveryVersion").is_some() {
        return discovery::translate(&document, &endpoint, bounds);
    }
    Err("the API document is neither OpenAPI 3.0 or 3.1 (an `openapi` key) nor Discovery (a `discoveryVersion` key)"
        .to_owned())
}

/// A tool name the document keeps: letters, digits, `_`, `.` and `-`, at most 128.
fn is_tool_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}

/// A URL the document names for its calls may only have the installed endpoint's own origin: a call goes to the
/// endpoint the host installed, never where the document points. A URL that does not parse is a path the endpoint
/// already carries.
fn check_origin(url: &str, endpoint: &Url, at: &str) -> Result<(), String> {
    let Ok(parsed) = Url::parse(url) else {
        return Ok(());
    };
    if parsed.origin() != endpoint.origin() {
        return Err(format!(
            "{at} sends to {}, not the installed endpoint's origin {}",
            parsed.origin().ascii_serialization(),
            endpoint.origin().ascii_serialization()
        ));
    }
    Ok(())
}

/// One tool's arguments as one object schema.
#[derive(Clone, Default)]
struct InputSchema {
    properties: Map<String, Value>,
    required: Vec<Value>,
}

impl InputSchema {
    fn add(&mut self, name: &str, schema: Value, required: bool) -> Result<(), String> {
        if self.properties.contains_key(name) {
            return Err(format!("two of its arguments are named {name}"));
        }
        self.properties.insert(name.to_owned(), schema);
        if required {
            self.required.push(Value::String(name.to_owned()));
        }
        Ok(())
    }

    /// The object schema, with the words admission screening does not read taken out (see [`screened_input`]).
    fn into_schema(self) -> Value {
        let mut schema = Map::new();
        schema.insert("type".to_owned(), json!("object"));
        schema.insert("properties".to_owned(), Value::Object(self.properties));
        if !self.required.is_empty() {
            schema.insert("required".to_owned(), Value::Array(self.required));
        }
        schema.insert("additionalProperties".to_owned(), Value::Bool(false));
        let mut schema = Value::Object(schema);
        screened_input(&mut schema);
        schema
    }
}

/// Removes `format` and `pattern` from every schema node of an input schema. Admission screening reads an input
/// schema in a closed profile that admits neither (`tool_schema`), so a tool whose arguments carry one would be
/// refused at register; real documents carry both on most string arguments. `format` only annotates; a `pattern`
/// the API itself still checks. A property that is *named* `format` or `pattern` stays: only schema words go. The
/// walk follows the schema, whose depth the translation already bounded.
fn screened_input(schema: &mut Value) {
    let Value::Object(fields) = schema else {
        return;
    };
    fields.remove("format");
    fields.remove("pattern");
    for (key, value) in fields.iter_mut() {
        match key.as_str() {
            "properties" | "patternProperties" | "dependentSchemas" | "$defs" | "definitions" => {
                if let Value::Object(children) = value {
                    children.values_mut().for_each(screened_input);
                }
            }
            "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                if let Value::Array(variants) = value {
                    variants.iter_mut().for_each(screened_input);
                }
            }
            "items" | "additionalProperties" | "not" | "if" | "then" | "else" | "contains" | "propertyNames" => {
                screened_input(value)
            }
            _ => {}
        }
    }
}

/// Every `{name}` in the path is a path parameter, and every path parameter has its place in the path. With
/// `reserved_expansion`, `{+name}` is also a place (Discovery's: the value may hold `/`, each part still one
/// segment).
fn check_path_template(path: &str, parameters: &BTreeSet<String>, reserved_expansion: bool) -> Result<(), String> {
    if !path.starts_with('/') {
        return Err(format!("its path {path:?} does not start with `/`"));
    }
    // A dot segment would move the call out from under the endpoint's path once the URL is normalized; `?` and
    // `#` would end the path.
    if path.split('/').any(|segment| segment == "." || segment == "..") || path.contains(['?', '#', '%', '\\']) {
        return Err(format!("its path {path:?} has a dot segment, `?`, `#`, `%` or `\\`"));
    }
    let mut named = BTreeSet::new();
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let close = after.find('}').ok_or_else(|| format!("its path {path:?} has an unclosed `{{`"))?;
        let name = &after[..close];
        let name = if reserved_expansion { name.strip_prefix('+').unwrap_or(name) } else { name };
        named.insert(name.to_owned());
        rest = &after[close + 1..];
    }
    if rest.contains('}') {
        return Err(format!("its path {path:?} has a stray `}}`"));
    }
    if let Some(missing) = named.difference(parameters).next() {
        return Err(format!("its path names {{{missing}}}, which no parameter fills"));
    }
    if let Some(unplaced) = parameters.difference(&named).next() {
        return Err(format!("path parameter {unplaced} has no place in its path"));
    }
    Ok(())
}

/// The size of `schema` as JSON bytes; `usize::MAX` when it does not encode.
fn schema_size(schema: &Value) -> usize {
    serde_json::to_vec(schema).map_or(usize::MAX, |bytes| bytes.len())
}

/// Whether `schema` fits both bounds a tool's schema meets after translation: the admission resolver's literal
/// bound (`schema_bytes`), and the bound its TypeScript renders within.
fn fits_bounds(schema: &Value, bounds: &ParseBounds) -> bool {
    schema_size(schema) <= bounds.schema_bytes && renders_within_bound(schema, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_schema_loses_format_and_pattern_but_keeps_such_named_properties() {
        let mut input = InputSchema::default();
        input.add("when", json!({"type": "string", "format": "date-time", "pattern": "^[0-9]"}), true).unwrap();
        input
            .add(
                "body",
                json!({"type": "object", "properties": {
                    "format": {"type": "string", "format": "uuid"},
                    "pattern": {"type": "array", "items": {"type": "string", "pattern": "a+"}}
                }}),
                false,
            )
            .unwrap();
        assert_eq!(
            input.into_schema(),
            json!({"type": "object", "properties": {
                "when": {"type": "string"},
                "body": {"type": "object", "properties": {
                    "format": {"type": "string"},
                    "pattern": {"type": "array", "items": {"type": "string"}}
                }}
            }, "required": ["when"], "additionalProperties": false})
        );
    }

    #[test]
    fn a_reserved_expansion_is_a_place_only_where_the_format_has_one() {
        let names = BTreeSet::from(["name".to_owned()]);
        assert!(check_path_template("/v1/{+name}", &names, true).is_ok());
        assert!(check_path_template("/v1/{+name}", &names, false).is_err());
        assert!(check_path_template("/v1/{name}:get", &names, false).is_ok());
        assert!(check_path_template("/v1/../{name}", &names, false).is_err());
        assert!(check_path_template("/v1/{name}?x", &names, false).is_err());
    }

    #[test]
    fn a_document_past_its_bound_or_of_no_known_format_is_refused() {
        let small = ParseBounds { document_bytes: 4, ..ParseBounds::default() };
        assert!(translate(b"{\"openapi\":\"3.1.0\"}", "https://api.example/", &small).unwrap_err().contains("document_bytes"));
        let bounds = ParseBounds::default();
        assert!(translate(b"{}", "not a url", &bounds).unwrap_err().contains("not a URL"));
        assert!(translate(b"kind: other\n", "https://api.example/", &bounds).unwrap_err().contains("neither OpenAPI"));
        assert!(translate(b"\x00\xff[", "https://api.example/", &bounds).unwrap_err().contains("neither JSON nor YAML"));
    }
}
