// PORTED FROM crates/oneiron-server/src/connector_translate/openapi.rs @ fc850abbb26
//! OpenAPI 3.0 and 3.1 documents as tools.
//!
//! Each operation is one tool, named by its `operationId`: a guessed name would drift silently when the document
//! changes. Its input is one object with a property per path, query and header parameter, plus `body` for a JSON
//! request body; its output is the first 2xx JSON response's schema. Every `$ref` is resolved inside the document,
//! and OpenAPI's own schema words are rewritten into the JSON Schema the admission resolver reads. What this module
//! cannot translate faithfully refuses the whole document, naming the operation, except an output schema, which
//! only types the reply: one it cannot read is dropped and the reply types as `unknown`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};
use url::Url;

use super::{
    BODY_ARGUMENT, Growth, InputSchema, TranslatedTool, Translation, check_origin,
    check_path_template, is_tool_name, schema_size,
};
use crate::bounds::ParseBounds;
use crate::http_operation::{HttpMethod, HttpOperation};

/// The methods a tool may use, in the order OpenAPI lists them.
const METHODS: [(&str, HttpMethod); 6] = [
    ("get", HttpMethod::Get),
    ("put", HttpMethod::Put),
    ("post", HttpMethod::Post),
    ("delete", HttpMethod::Delete),
    ("patch", HttpMethod::Patch),
    ("head", HttpMethod::Head),
];

/// Methods with no tool: no effect an agent asks for.
const SKIPPED_METHODS: [&str; 2] = ["options", "trace"];

/// Headers the host itself sets: the credential's, the body's and the connection's. A document parameter cannot
/// take one.
const HOST_HEADERS: [&str; 7] =
    ["authorization", "cookie", "host", "content-type", "content-length", "transfer-encoding", "connection"];

/// The words a `$ref`'s siblings may carry and still read as the target itself: none changes what the schema
/// admits, except `nullable`, which widens the target's type by `null`.
const ANNOTATIONS: [&str; 9] =
    ["description", "title", "summary", "deprecated", "readOnly", "writeOnly", "example", "examples", "nullable"];

pub(super) fn translate(document: &Value, endpoint: &Url, bounds: &ParseBounds) -> Result<Translation, String> {
    let version = document.get("openapi").and_then(Value::as_str).unwrap_or_default();
    if !(version.starts_with("3.0") || version.starts_with("3.1")) {
        return Err(format!("the document is OpenAPI {version:?}; only 3.0 and 3.1 translate"));
    }
    check_servers(document.get("servers"), endpoint, "the document")?;
    let paths = document
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| "the OpenAPI document has no paths".to_owned())?;
    let schemes = SecuritySchemes::read(document, bounds.document_depth)?;
    let mut translation = Translation {
        revision: if version.starts_with("3.0") { "openapi-3.0" } else { "openapi-3.1" }.to_owned(),
        ..Translation::default()
    };
    let mut names = BTreeSet::new();
    // Apart, so that outputs that multiply, which are dropped, leave every input what it may build.
    let (inputs, outputs) = (Growth::of(document, bounds), Growth::of(document, bounds));
    for (path, item) in paths {
        let item = deref(item, document, bounds.document_depth)?;
        let item = item.as_object().ok_or_else(|| format!("path {path} is not an object"))?;
        check_servers(item.get("servers"), endpoint, &format!("path {path}"))?;
        for method in SKIPPED_METHODS {
            if item.contains_key(method) {
                translation.skipped.push(format!("{} {path}: no tool for this method", method.to_ascii_uppercase()));
            }
        }
        for (key, method) in METHODS {
            let Some(operation) = item.get(key) else {
                continue;
            };
            let tool = Operation {
                document,
                endpoint,
                bounds,
                schemes: &schemes,
                path,
                method,
                path_parameters: item.get("parameters"),
                operation,
                inputs: &inputs,
                outputs: &outputs,
            }
            .translate()?;
            if !names.insert(tool.name.clone()) {
                return Err(format!("operationId {} names two operations", tool.name));
            }
            translation.tools.push(tool);
        }
    }
    if translation.tools.is_empty() {
        return Err("the OpenAPI document lists no operation".to_owned());
    }
    Ok(translation)
}

struct Operation<'a> {
    document: &'a Value,
    endpoint: &'a Url,
    bounds: &'a ParseBounds,
    schemes: &'a SecuritySchemes,
    path: &'a str,
    method: HttpMethod,
    path_parameters: Option<&'a Value>,
    operation: &'a Value,
    inputs: &'a Growth<'a>,
    outputs: &'a Growth<'a>,
}

impl Operation<'_> {
    fn translate(&self) -> Result<TranslatedTool, String> {
        let label = format!("{} {}", self.method.as_str(), self.path);
        let operation = self.operation.as_object().ok_or_else(|| format!("operation {label} is not an object"))?;
        let name = operation.get("operationId").and_then(Value::as_str).unwrap_or_default();
        if name.is_empty() {
            return Err(format!("operation {label} has no operationId: a tool needs a name the document keeps"));
        }
        if !is_tool_name(name) {
            return Err(format!(
                "operation {label}: operationId {name:?} is not a tool name (letters, digits, `_`, `.` and `-`, at \
                 most 128)"
            ));
        }
        let fail = |why: String| format!("operation {name} ({label}): {why}");
        check_servers(operation.get("servers"), self.endpoint, &format!("operation {name}"))?;
        self.schemes.check(operation.get("security").or(self.schemes.default.as_ref())).map_err(fail)?;

        let mut input = InputSchema::default();
        let mut idempotency_header = None;
        let mut query = Vec::new();
        let mut path_names = BTreeSet::new();
        for parameter in self.parameters().map_err(fail)? {
            let Parameter { name: argument, location, required, schema } = parameter;
            match location.as_str() {
                "path" => {
                    path_names.insert(argument.clone());
                    input.add(&argument, schema, true).map_err(fail)?;
                }
                "query" => {
                    input.add(&argument, schema, required).map_err(fail)?;
                    query.push(argument);
                }
                "header" if argument.eq_ignore_ascii_case("idempotency-key") => {
                    idempotency_header = Some(argument);
                }
                "header" => {
                    if HOST_HEADERS.iter().any(|host| argument.eq_ignore_ascii_case(host)) {
                        return Err(fail(format!("header parameter {argument} is one the host sets")));
                    }
                    let mut schema = schema;
                    if let Value::Object(fields) = &mut schema {
                        fields.insert("x-mcp-header".to_owned(), Value::String(argument.clone()));
                    } else {
                        return Err(fail(format!("header parameter {argument} needs an object schema")));
                    }
                    input.add(&argument, schema, required).map_err(fail)?;
                }
                other => {
                    return Err(fail(format!(
                        "parameter {argument} is in {other:?}; only path, query and header parameters translate"
                    )));
                }
            }
        }
        check_path_template(self.path, &path_names, false).map_err(fail)?;
        let json_body = match operation.get("requestBody") {
            None => false,
            Some(body) => {
                let (schema, required) = self.request_body(body).map_err(fail)?;
                input.add(BODY_ARGUMENT, schema, required).map_err(fail)?;
                true
            }
        };
        let input_schema = input.into_schema();
        if schema_size(&input_schema) > self.bounds.schema_bytes {
            return Err(fail(format!("its input schema is over {} bytes (schema_bytes)", self.bounds.schema_bytes)));
        }

        let read_only = matches!(self.method, HttpMethod::Get | HttpMethod::Head);
        let destructive = !read_only && operation.get("x-oneiron-destructive") != Some(&Value::Bool(false));
        let idempotent = match self.method {
            HttpMethod::Get | HttpMethod::Head | HttpMethod::Put | HttpMethod::Delete => true,
            HttpMethod::Post | HttpMethod::Patch => idempotency_header.is_some(),
        };
        Ok(TranslatedTool {
            name: name.to_owned(),
            description: description(operation),
            input_schema,
            output_schema: self.output_schema(operation),
            read_only,
            destructive,
            idempotent,
            http: HttpOperation {
                method: self.method,
                path: self.path.to_owned(),
                query,
                idempotency_header,
                json_body,
                reserved_patterns: BTreeMap::new(),
            },
        })
    }

    /// What `read` makes of one schema of this operation, within what `growth` still allows.
    fn build<T>(&self, growth: &Growth<'_>, read: impl FnOnce(&mut Schemas<'_>) -> T) -> T {
        let mut schemas = Schemas {
            document: self.document,
            max_depth: self.bounds.document_depth,
            max_nodes: growth.most(),
            nodes: 0,
        };
        let read = read(&mut schemas);
        growth.spend(schemas.nodes);
        read
    }

    /// The path item's parameters with the operation's own, the operation's winning where both name one place.
    fn parameters(&self) -> Result<Vec<Parameter>, String> {
        let mut by_place: BTreeMap<(String, String), (usize, Parameter)> = BTreeMap::new();
        let lists = [self.path_parameters, self.operation.get("parameters")];
        let mut order = 0;
        for list in lists.into_iter().flatten() {
            let list = list.as_array().ok_or_else(|| "its parameters are not a list".to_owned())?;
            for parameter in list {
                let parameter =
                    self.build(self.inputs, |schemas| Parameter::read(parameter, schemas))?;
                let key = (parameter.location.clone(), parameter.name.to_ascii_lowercase());
                let place = by_place.get(&key).map_or(order, |(place, _)| *place);
                order += 1;
                by_place.insert(key, (place, parameter));
            }
        }
        let mut parameters: Vec<_> = by_place.into_values().collect();
        parameters.sort_by_key(|(place, _)| *place);
        Ok(parameters.into_iter().map(|(_, parameter)| parameter).collect())
    }

    fn request_body(&self, body: &Value) -> Result<(Value, bool), String> {
        let body = deref(body, self.document, self.bounds.document_depth)?;
        let required = body.get("required") == Some(&Value::Bool(true));
        let content =
            body.get("content").and_then(Value::as_object).ok_or_else(|| "its request body names no content".to_owned())?;
        let schema = json_content(content)
            .ok_or_else(|| "its request body is not application/json".to_owned())?
            .get("schema")
            .map(|schema| {
                self.build(self.inputs, |schemas| {
                    schemas.normalize(schema, &mut Vec::new(), 0)
                })
            })
            .transpose()?
            .unwrap_or_else(|| json!({}));
        Ok((schema, required))
    }

    /// The first 2xx JSON response's schema when it is an object one. The output only types the reply, so one
    /// this cannot read is dropped.
    fn output_schema(&self, operation: &Map<String, Value>) -> Option<Value> {
        let responses = operation.get("responses")?.as_object()?;
        let mut codes: Vec<&String> = responses.keys().filter(|code| code.starts_with('2')).collect();
        // Exact codes first, in order, then the `2XX` range.
        codes.sort_by(|a, b| (a.eq_ignore_ascii_case("2XX"), a.as_str()).cmp(&(b.eq_ignore_ascii_case("2XX"), b.as_str())));
        let response = deref(responses.get(codes.first()?.as_str())?, self.document, self.bounds.document_depth).ok()?;
        let content = response.get("content")?.as_object()?;
        let schema = json_content(content)?.get("schema")?;
        let schema = self
            .build(self.outputs, |schemas| {
                schemas.normalize(schema, &mut Vec::new(), 0)
            })
            .ok()?;
        let object = schema.get("type") == Some(&json!("object"))
            || schema.get("type").is_none() && schema.get("properties").is_some();
        (object && schema_size(&schema) <= self.bounds.schema_bytes).then_some(schema)
    }
}

struct Parameter {
    name: String,
    location: String,
    required: bool,
    schema: Value,
}

impl Parameter {
    fn read(parameter: &Value, schemas: &mut Schemas<'_>) -> Result<Self, String> {
        let parameter = deref(parameter, schemas.document, schemas.max_depth)?;
        let name = parameter
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| "a parameter has no name".to_owned())?
            .to_owned();
        let location = parameter
            .get("in")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("parameter {name} names no place (`in`)"))?
            .to_owned();
        if parameter.get("content").is_some() {
            return Err(format!("parameter {name} is given by content; only a schema translates"));
        }
        let mut schema = match parameter.get("schema") {
            Some(schema) => schemas.normalize(schema, &mut Vec::new(), 0)?,
            None => return Err(format!("parameter {name} has no schema")),
        };
        if let (Value::Object(fields), Some(text)) = (&mut schema, parameter.get("description"))
            && !fields.contains_key("description")
        {
            fields.insert("description".to_owned(), text.clone());
        }
        Ok(Self { name, location, required: parameter.get("required") == Some(&Value::Bool(true)), schema })
    }
}

/// The operation's summary, then its description.
fn description(operation: &Map<String, Value>) -> String {
    let text = |key: &str| operation.get(key).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty());
    match (text("summary"), text("description")) {
        (Some(summary), Some(description)) => format!("{summary}\n\n{description}"),
        (Some(text), None) | (None, Some(text)) => text.to_owned(),
        (None, None) => String::new(),
    }
}

/// `application/json` content, else the first `+json` media type.
fn json_content(content: &Map<String, Value>) -> Option<&Value> {
    let media = |key: &str| key.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    content
        .iter()
        .find(|(key, _)| media(key) == "application/json")
        .or_else(|| content.iter().find(|(key, _)| media(key).ends_with("+json")))
        .map(|(_, value)| value)
}

/// A `servers` entry may only name the installed endpoint's own origin: a call goes to the endpoint the host
/// installed, never where the document points. A relative server URL is a path the endpoint already carries.
fn check_servers(servers: Option<&Value>, endpoint: &Url, at: &str) -> Result<(), String> {
    for server in servers.and_then(Value::as_array).into_iter().flatten() {
        let Some(url) = server.get("url").and_then(Value::as_str) else {
            continue;
        };
        if url.contains('{') {
            return Err(format!("{at}: server URL {url} has variables; install the endpoint it resolves to"));
        }
        check_origin(url, endpoint, at)?;
    }
    Ok(())
}

/// The security schemes the host can present: each takes the server's login as the `Authorization` header, as a
/// tool server's does.
struct SecuritySchemes {
    presented: BTreeSet<String>,
    unsupported: BTreeMap<String, String>,
    default: Option<Value>,
}

impl SecuritySchemes {
    fn read(document: &Value, max_depth: usize) -> Result<Self, String> {
        let mut presented = BTreeSet::new();
        let mut unsupported = BTreeMap::new();
        let schemes = document.pointer("/components/securitySchemes").and_then(Value::as_object);
        for (name, scheme) in schemes.into_iter().flatten() {
            let scheme = deref(scheme, document, max_depth)?;
            let kind = scheme.get("type").and_then(Value::as_str).unwrap_or_default();
            let http = scheme.get("scheme").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
            match kind {
                "http" if http == "bearer" || http == "basic" => {
                    presented.insert(name.clone());
                }
                "oauth2" | "openIdConnect" => {
                    presented.insert(name.clone());
                }
                "http" => {
                    unsupported.insert(name.clone(), format!("http {http}"));
                }
                other => {
                    unsupported.insert(name.clone(), other.to_owned());
                }
            }
        }
        Ok(Self { presented, unsupported, default: document.get("security").cloned() })
    }

    /// One alternative of the requirement list must be met by the `Authorization` header alone (or by nothing).
    fn check(&self, security: Option<&Value>) -> Result<(), String> {
        let Some(alternatives) = security.and_then(Value::as_array) else {
            return Ok(());
        };
        if alternatives.is_empty() {
            return Ok(());
        }
        let mut seen = Vec::new();
        for alternative in alternatives {
            let Some(names) = alternative.as_object() else {
                continue;
            };
            if names.len() <= 1 && names.keys().all(|name| self.presented.contains(name)) {
                return Ok(());
            }
            seen.extend(names.keys().map(|name| match self.unsupported.get(name) {
                Some(kind) => format!("{name} ({kind})"),
                None => name.clone(),
            }));
        }
        Err(format!(
            "its security ({}) is none the host presents: an `Authorization` header from the server's login (http \
             bearer or basic, oauth2, openIdConnect)",
            seen.join(", ")
        ))
    }
}

/// Follows a `$ref` to a component (a parameter, a request body, a response, a path item) inside the document,
/// at most `max_depth` references deep.
fn deref<'a>(node: &'a Value, document: &'a Value, max_depth: usize) -> Result<&'a Value, String> {
    let mut node = node;
    let mut seen = Vec::new();
    while let Some(reference) = node.get("$ref").and_then(Value::as_str) {
        let target = pointer_target(reference, document, &seen)?;
        seen.push(reference.to_owned());
        if seen.len() > max_depth {
            return Err(format!("reference {reference} chains too deep (document_depth {max_depth})"));
        }
        node = target;
    }
    Ok(node)
}

fn pointer_target<'a>(reference: &str, document: &'a Value, stack: &[String]) -> Result<&'a Value, String> {
    let Some(pointer) = reference.strip_prefix('#') else {
        return Err(format!("reference {reference} points outside the document; only local references translate"));
    };
    if stack.iter().any(|seen| seen == reference) {
        return Err(format!("reference {reference} refers to itself"));
    }
    document.pointer(pointer).ok_or_else(|| format!("reference {reference} names nothing in the document"))
}

/// One schema's normalization: the document it refers into, its depth bound, and the count of nodes it built.
struct Schemas<'a> {
    document: &'a Value,
    max_depth: usize,
    /// A ceiling the old code lacked ([`Growth::most`]): each `$ref` is inlined whole, so a few references used many
    /// times build a schema many times the document's size. Past it the schema is refused, naming `nodes`.
    max_nodes: usize,
    nodes: usize,
}

impl Schemas<'_> {
    /// OpenAPI's schema object as the JSON Schema the admission resolver reads: references inlined, `nullable` as
    /// a `null` type, 3.0's boolean exclusive bounds as numbers, `example` as `examples`, and the words that only
    /// annotate (`discriminator`, `xml`, `externalDocs`, `x-*`) dropped.
    fn normalize(&mut self, node: &Value, stack: &mut Vec<String>, depth: usize) -> Result<Value, String> {
        if depth > self.max_depth {
            return Err(format!("a schema nests too deep (document_depth {})", self.max_depth));
        }
        self.nodes += 1;
        if self.nodes > self.max_nodes {
            return Err(format!("a schema builds over {} nodes (nodes)", self.max_nodes));
        }
        let fields = match node {
            Value::Bool(_) => return Ok(node.clone()),
            Value::Object(fields) => fields,
            _ => return Err("a schema is not an object".to_owned()),
        };
        if let Some(reference) = fields.get("$ref").and_then(Value::as_str) {
            let target = pointer_target(reference, self.document, stack)?;
            stack.push(reference.to_owned());
            let resolved = self.normalize(target, stack, depth + 1);
            stack.pop();
            let resolved = resolved?;
            let siblings: Map<String, Value> = fields
                .iter()
                .filter(|(key, _)| key.as_str() != "$ref")
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            if siblings.is_empty() {
                return Ok(resolved);
            }
            // 3.1 lets a reference carry its own words, and both hold. Words that only annotate overlay the
            // target; any other is a conjunct.
            if let Value::Object(mut target) = resolved {
                if siblings.keys().all(|key| ANNOTATIONS.contains(&key.as_str())) {
                    let Value::Object(own) = self.normalize(&Value::Object(siblings), stack, depth + 1)? else {
                        unreachable!("an object normalizes to an object")
                    };
                    target.extend(own);
                    if fields.get("nullable") == Some(&Value::Bool(true)) {
                        allow_null(&mut target);
                    }
                    return Ok(Value::Object(target));
                }
                let mut own = self.normalize(&Value::Object(siblings), stack, depth + 1)?;
                if let Value::Object(own) = &mut own {
                    match own.get_mut("allOf") {
                        Some(Value::Array(conjuncts)) => conjuncts.push(Value::Object(target)),
                        _ => {
                            own.insert("allOf".to_owned(), Value::Array(vec![Value::Object(target)]));
                        }
                    }
                }
                return Ok(own);
            }
            return Ok(resolved);
        }
        let mut out = Map::new();
        for (key, value) in fields {
            match key.as_str() {
                "nullable" | "discriminator" | "xml" | "externalDocs" | "summary" => {}
                _ if key.starts_with("x-") => {}
                "example" => {
                    if !fields.contains_key("examples") {
                        out.insert("examples".to_owned(), Value::Array(vec![value.clone()]));
                    }
                }
                "properties" | "patternProperties" | "dependentSchemas" | "$defs" | "definitions" => {
                    let entries = value.as_object().ok_or_else(|| format!("a schema's {key} is not an object"))?;
                    let mut normalized = Map::new();
                    for (name, child) in entries {
                        normalized.insert(name.clone(), self.normalize(child, stack, depth + 1)?);
                    }
                    out.insert(key.clone(), Value::Object(normalized));
                }
                "items" | "additionalProperties" | "not" | "if" | "then" | "else" | "contains" | "propertyNames" => {
                    out.insert(key.clone(), self.normalize(value, stack, depth + 1)?);
                }
                "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                    let variants = value.as_array().ok_or_else(|| format!("a schema's {key} is not a list"))?;
                    let normalized = variants
                        .iter()
                        .map(|variant| self.normalize(variant, stack, depth + 1))
                        .collect::<Result<Vec<_>, _>>()?;
                    out.insert(key.clone(), Value::Array(normalized));
                }
                "exclusiveMinimum" | "exclusiveMaximum" => match value {
                    Value::Bool(true) => {
                        let bound = if key == "exclusiveMinimum" { "minimum" } else { "maximum" };
                        if let Some(limit) = fields.get(bound) {
                            out.insert(key.clone(), limit.clone());
                        }
                    }
                    Value::Bool(false) => {}
                    _ => {
                        out.insert(key.clone(), value.clone());
                    }
                },
                "minimum" | "maximum" => {
                    let exclusive = if key == "minimum" { "exclusiveMinimum" } else { "exclusiveMaximum" };
                    if fields.get(exclusive) != Some(&Value::Bool(true)) {
                        out.insert(key.clone(), value.clone());
                    }
                }
                _ => {
                    out.insert(key.clone(), value.clone());
                }
            }
        }
        if fields.get("nullable") == Some(&Value::Bool(true)) {
            allow_null(&mut out);
        }
        Ok(Value::Object(out))
    }
}

/// OpenAPI 3.0's `nullable: true`: the schema's type also admits `null`.
fn allow_null(schema: &mut Map<String, Value>) {
    match schema.get_mut("type") {
        Some(Value::String(kind)) => {
            let kind = std::mem::take(kind);
            schema.insert("type".to_owned(), json!([kind, "null"]));
        }
        Some(Value::Array(kinds)) if !kinds.contains(&json!("null")) => {
            kinds.push(json!("null"));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint() -> Url {
        Url::parse("http://127.0.0.1:9/api").unwrap()
    }

    fn translated(document: &Value) -> Result<Translation, String> {
        translate(document, &endpoint(), &ParseBounds::default())
    }

    fn notes_document() -> Value {
        json!({
            "openapi": "3.1.0",
            "info": {"title": "Notes", "version": "1"},
            "servers": [{"url": "/api"}],
            "security": [{"bearer": []}],
            "components": {
                "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}},
                "schemas": {
                    "Note": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string"},
                            "text": {"type": "string", "nullable": true},
                            "tags": {"type": "array", "items": {"type": "string"}}
                        },
                        "required": ["id"]
                    }
                },
                "parameters": {
                    "NoteId": {"name": "id", "in": "path", "required": true, "schema": {"type": "string"}}
                }
            },
            "paths": {
                "/notes/{id}": {
                    "parameters": [{"$ref": "#/components/parameters/NoteId"}],
                    "get": {
                        "operationId": "getNote",
                        "summary": "Read one note.",
                        "responses": {"200": {"description": "ok", "content": {
                            "application/json": {"schema": {"$ref": "#/components/schemas/Note"}}}}}
                    },
                    "delete": {"operationId": "deleteNote", "responses": {"204": {"description": "gone"}}}
                },
                "/notes": {
                    "get": {
                        "operationId": "listNotes",
                        "parameters": [{"name": "tag", "in": "query", "schema": {"type": "string"}}],
                        "responses": {"200": {"description": "ok", "content": {"application/json": {
                            "schema": {"type": "array", "items": {"$ref": "#/components/schemas/Note"}}}}}}
                    },
                    "post": {
                        "operationId": "createNote",
                        "parameters": [
                            {"name": "Idempotency-Key", "in": "header", "required": true, "schema": {"type": "string"}},
                            {"name": "X-Trace", "in": "header", "schema": {"type": "string"}}
                        ],
                        "requestBody": {"required": true, "content": {"application/json": {
                            "schema": {"$ref": "#/components/schemas/Note"}}}},
                        "responses": {"201": {"description": "made", "content": {"application/json": {
                            "schema": {"$ref": "#/components/schemas/Note"}}}}}
                    },
                    "options": {"operationId": "notesOptions", "responses": {"200": {"description": "ok"}}}
                }
            }
        })
    }

    fn tool<'a>(translation: &'a Translation, name: &str) -> &'a TranslatedTool {
        translation.tools.iter().find(|tool| tool.name == name).unwrap()
    }

    #[test]
    fn each_operation_is_one_tool_with_its_place_and_hints() {
        let translation = translated(&notes_document()).unwrap();
        assert_eq!(translation.revision, "openapi-3.1");
        let names: Vec<&str> = translation.tools.iter().map(|tool| tool.name.as_str()).collect();
        // Paths in key order, methods in OpenAPI's order within a path.
        assert_eq!(names, ["listNotes", "createNote", "getNote", "deleteNote"]);
        assert_eq!(translation.skipped, ["OPTIONS /notes: no tool for this method"]);

        let get = tool(&translation, "getNote");
        assert!(get.read_only && !get.destructive && get.idempotent);
        assert_eq!(get.http.method, HttpMethod::Get);
        assert_eq!(get.http.path, "/notes/{id}");
        assert_eq!(get.description, "Read one note.");
        assert_eq!(
            get.input_schema,
            json!({"type": "object", "properties": {"id": {"type": "string"}},
                   "required": ["id"], "additionalProperties": false})
        );
        assert_eq!(get.output_schema.as_ref().unwrap()["properties"]["text"]["type"], json!(["string", "null"]));

        let delete = tool(&translation, "deleteNote");
        assert!(!delete.read_only && delete.destructive && delete.idempotent);
        assert!(delete.output_schema.is_none());

        let list = tool(&translation, "listNotes");
        assert_eq!(list.http.query, ["tag"]);
        // An array reply is not an object: it types as `unknown`.
        assert!(list.output_schema.is_none());

        let create = tool(&translation, "createNote");
        assert!(!create.read_only && create.destructive && create.idempotent);
        assert_eq!(create.http.idempotency_header.as_deref(), Some("Idempotency-Key"));
        assert!(create.http.json_body);
        let properties = create.input_schema["properties"].as_object().unwrap();
        assert_eq!(properties.keys().collect::<Vec<_>>(), ["X-Trace", "body"]);
        assert_eq!(properties["X-Trace"]["x-mcp-header"], json!("X-Trace"));
        assert_eq!(create.input_schema["required"], json!(["body"]));
    }

    #[test]
    fn a_post_without_an_idempotency_key_is_at_most_once() {
        let mut document = notes_document();
        document["paths"]["/notes"]["post"]["parameters"] = json!([]);
        document["paths"]["/notes"]["post"]["x-oneiron-destructive"] = json!(false);
        let translation = translated(&document).unwrap();
        let create = tool(&translation, "createNote");
        assert!(!create.idempotent && !create.destructive);
        assert!(create.http.idempotency_header.is_none());
    }

    #[test]
    fn what_cannot_translate_is_refused_naming_the_operation() {
        let mut document = notes_document();
        document["paths"]["/notes/{id}"]["delete"].as_object_mut().unwrap().remove("operationId");
        assert!(translated(&document).unwrap_err().contains("DELETE /notes/{id} has no operationId"));

        let mut document = notes_document();
        document["paths"]["/notes"]["post"]["requestBody"]["content"]["application/json"]["schema"] =
            json!({"$ref": "https://schemas.example/note.json"});
        let reason = translated(&document).unwrap_err();
        assert!(reason.contains("operation createNote") && reason.contains("outside the document"));

        let mut document = notes_document();
        document["components"]["schemas"]["Note"]["properties"]["parent"] = json!({"$ref": "#/components/schemas/Note"});
        assert!(translated(&document).unwrap_err().contains("refers to itself"));

        let mut document = notes_document();
        document["paths"]["/notes"]["get"]["parameters"] =
            json!([{"name": "session", "in": "cookie", "schema": {"type": "string"}}]);
        assert!(translated(&document).unwrap_err().contains("operation listNotes"));

        let mut document = notes_document();
        document["paths"]["/notes"]["get"]["operationId"] = json!("getNote");
        assert!(translated(&document).unwrap_err().contains("names two operations"));

        let mut document = notes_document();
        document["paths"]["/notes"]["get"]["parameters"] =
            json!([{"name": "Authorization", "in": "header", "schema": {"type": "string"}}]);
        assert!(translated(&document).unwrap_err().contains("one the host sets"));

        let mut document = notes_document();
        document["openapi"] = json!("2.0");
        assert!(translated(&document).unwrap_err().contains("only 3.0 and 3.1"));
    }

    #[test]
    fn the_document_cannot_name_another_origin() {
        let mut document = notes_document();
        document["servers"] = json!([{"url": "https://other.example/api"}]);
        let reason = translated(&document).unwrap_err();
        assert!(reason.contains("https://other.example"), "{reason}");

        let mut document = notes_document();
        document["servers"] = json!([{"url": "http://127.0.0.1:9/api"}]);
        assert!(translated(&document).is_ok());

        let mut document = notes_document();
        document["servers"] = json!([{"url": "http://{host}/api"}]);
        assert!(translated(&document).unwrap_err().contains("has variables"));
    }

    #[test]
    fn a_scheme_the_host_cannot_present_is_refused() {
        let mut document = notes_document();
        document["components"]["securitySchemes"]["key"] = json!({"type": "apiKey", "in": "query", "name": "key"});
        document["security"] = json!([{"key": []}]);
        let reason = translated(&document).unwrap_err();
        assert!(reason.contains("key (apiKey)"), "{reason}");
    }

    #[test]
    fn openapi_3_0_bounds_and_examples_read_as_json_schema() {
        let schema = json!({"type": "integer", "minimum": 1, "exclusiveMinimum": true,
                            "example": 3, "x-internal": true, "discriminator": {"propertyName": "k"}});
        let document = json!({});
        let mut schemas = Schemas { document: &document, max_depth: 24, max_nodes: 20_000, nodes: 0 };
        assert_eq!(
            schemas.normalize(&schema, &mut Vec::new(), 0).unwrap(),
            json!({"type": "integer", "exclusiveMinimum": 1, "examples": [3]})
        );
    }

    /// The ceilings: a schema nesting past `document_depth`, and references that inline to more than `nodes`
    /// (ten references to a schema of ten references, six levels: a million nodes from a page of text).
    #[test]
    fn a_schema_past_its_depth_or_node_ceiling_is_refused_naming_the_bound() {
        let mut deep = json!({"type": "string"});
        for _ in 0..30 {
            deep = json!({"type": "object", "properties": {"p": deep}});
        }
        let mut document = notes_document();
        document["components"]["schemas"]["Note"] = deep;
        assert!(translated(&document).unwrap_err().contains("document_depth"));

        let mut document = notes_document();
        let schemas = document["components"]["schemas"].as_object_mut().unwrap();
        schemas.insert("L0".to_owned(), json!({"type": "string"}));
        for level in 1..=6 {
            let fields: Map<String, Value> =
                (0..10).map(|n| (format!("f{n}"), json!({"$ref": format!("#/components/schemas/L{}", level - 1)}))).collect();
            schemas.insert(format!("L{level}"), json!({"type": "object", "properties": fields}));
        }
        document["paths"]["/notes"]["post"]["requestBody"]["content"]["application/json"]["schema"] =
            json!({"$ref": "#/components/schemas/L6"});
        assert!(translated(&document).unwrap_err().contains("(nodes)"));
    }

    /// With nothing set a body of any size translates, both ways; a bound the Owner set refuses it and names itself.
    #[test]
    fn a_body_of_any_size_translates_until_the_owner_sets_a_bound() {
        let fields: Map<String, Value> = (0..21_000)
            .map(|n| (format!("f{n}"), json!({"type": "string"})))
            .collect();
        let long = json!({"type": "object", "properties": fields});
        let mut document = notes_document();
        document["components"]["schemas"]["Note"] = long.clone();
        let translation = translated(&document).unwrap();
        let create = tool(&translation, "createNote");
        assert_eq!(create.input_schema["properties"]["body"], long);
        assert_eq!(create.output_schema.as_ref(), Some(&long));
        let refusal = |bounds: ParseBounds| translate(&document, &endpoint(), &bounds).unwrap_err();
        assert!(
            refusal(ParseBounds {
                nodes: 20_000,
                ..ParseBounds::default()
            })
            .contains("(nodes)")
        );
        assert!(
            refusal(ParseBounds {
                schema_bytes: 65_536,
                ..ParseBounds::default()
            })
            .contains("(schema_bytes)")
        );
    }
}
