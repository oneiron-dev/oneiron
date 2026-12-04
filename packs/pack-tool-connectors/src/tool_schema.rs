// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/tool_schema.rs @ fc850abbb26
//! Closed Draft 2020-12 tool-schema profile: resource-aware nodes, not a JSON rewrite.
//!
//! A resolved tree can only exist after every schema position, resource, ref
//! and literal value fits this bounded profile. Unknown semantic keywords are
//! refused. Canonicalization follows typed links and lifts only a lone branch
//! with no validating sibling; structural inequality is a conservative hold.
//!
//! Its bounds are parameters (`ParseBounds`): `schema_depth` is the deepest builder or projection recursion (by
//! default the nesting the JSON parser admits, so the builder never refuses a parsed document for its depth, and
//! the ref path the projection walks keeps the same stack floor); the root projection may expand refs to
//! `ref_expansion_factor` times the schema's own node count, and to `min_expansion` however small it is.
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

use crate::bounds::ParseBounds;

const DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SchemaProfile {
    Draft202012,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SchemaResourceId(String);
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SchemaNodeId {
    resource: SchemaResourceId,
    pointer: String,
}
impl SchemaNodeId {
    fn child(&self, key: &str) -> Self {
        let escaped = key.replace('~', "~0").replace('/', "~1");
        Self {
            resource: self.resource.clone(),
            pointer: format!("{}/{}", self.pointer, escaped),
        }
    }
    fn label(&self) -> String {
        format!("{}#{}", self.resource.0, self.pointer)
    }
}
#[derive(Debug)]
enum SchemaField {
    Literal(Value),
    Node(SchemaNodeId),
    Nodes(Vec<SchemaNodeId>),
    Map(BTreeMap<String, SchemaNodeId>),
}
#[derive(Debug)]
struct SchemaNode {
    fields: BTreeMap<String, SchemaField>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    Text,
    ParameterDescription,
}
#[derive(Debug)]
pub struct SchemaText {
    pub role: TextRole,
    pub location: String,
    pub text: String,
}

#[derive(Debug)]
pub struct ResolvedToolSchema {
    _profile: SchemaProfile,
    root: SchemaNodeId,
    nodes: BTreeMap<SchemaNodeId, SchemaNode>,
    canonical: Value,
    max_depth: usize,
}
struct Builder {
    nodes: BTreeMap<SchemaNodeId, SchemaNode>,
    resources: BTreeSet<SchemaResourceId>,
    remaining: usize,
    max_depth: usize,
}
impl Builder {
    fn debit(&mut self, depth: usize) -> Result<(), String> {
        if depth > self.max_depth || self.remaining == 0 {
            return Err("schema resource bound exceeded".into());
        }
        self.remaining -= 1;
        Ok(())
    }
    fn literal(&mut self, value: &Value, depth: usize) -> Result<Value, String> {
        self.debit(depth)?;
        match value {
            Value::Object(fields) => {
                let mut copy = Map::new();
                for (name, child) in fields {
                    copy.insert(name.clone(), self.literal(child, depth + 1)?);
                }
                Ok(Value::Object(copy))
            }
            Value::Array(items) => Ok(Value::Array(
                items
                    .iter()
                    .map(|item| self.literal(item, depth + 1))
                    .collect::<Result<_, _>>()?,
            )),
            _ => Ok(value.clone()),
        }
    }
    fn schema(
        &mut self,
        raw: &Value,
        location: SchemaNodeId,
        depth: usize,
    ) -> Result<SchemaNodeId, String> {
        self.debit(depth)?;
        let fields = raw
            .as_object()
            .ok_or_else(|| format!("{}: schema must be an object", location.label()))?;
        let id = if let Some(value) = fields.get("$id") {
            let name = value.as_str().ok_or("$id must be a string")?;
            if !name.starts_with("https://")
                || name.contains('#')
                || name.len() > 1024
                || !name.is_ascii()
                || name.chars().any(char::is_whitespace)
            {
                return Err(format!("{}: unsupported $id resource", location.label()));
            }
            let resource = SchemaResourceId(name.to_owned());
            if !self.resources.insert(resource.clone()) {
                return Err("duplicate schema resource id".into());
            }
            SchemaNodeId {
                resource,
                pointer: String::new(),
            }
        } else {
            location
        };
        if self.nodes.contains_key(&id) {
            return Err(format!("{}: duplicate schema node", id.label()));
        }
        let mut parsed = BTreeMap::new();
        for (key, value) in fields {
            let field = match key.as_str() {
                "$schema" => {
                    if value.as_str() != Some(DRAFT) {
                        return Err(format!("{}: unsupported schema dialect", id.label()));
                    }
                    SchemaField::Literal(self.literal(value, depth + 1)?)
                }
                "$id" => SchemaField::Literal(self.literal(value, depth + 1)?),
                "$ref" => {
                    let Some(pointer) = value.as_str().and_then(|v| v.strip_prefix('#')) else {
                        return Err(format!("{}: external or invalid schema ref", id.label()));
                    };
                    if (!pointer.is_empty() && !pointer.starts_with('/')) || pointer.contains('%') {
                        return Err(format!("{}: unsupported schema ref", id.label()));
                    }
                    SchemaField::Literal(self.literal(value, depth + 1)?)
                }
                // `patternProperties` maps each regex to a schema, as
                // `properties` maps each name: the admission resolver and the
                // call validator take it, and its children are parameters.
                "$defs" | "properties" | "patternProperties" | "dependentSchemas" => {
                    let entries = value
                        .as_object()
                        .ok_or_else(|| format!("{}: {key} must be an object", id.label()))?;
                    let mut mapped = BTreeMap::new();
                    for (name, child) in entries {
                        let at = id.child(key).child(name);
                        mapped.insert(name.clone(), self.schema(child, at, depth + 1)?);
                    }
                    SchemaField::Map(mapped)
                }
                "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                    let items = value
                        .as_array()
                        .filter(|items| !items.is_empty())
                        .ok_or_else(|| format!("{}: empty or invalid {key}", id.label()))?;
                    let mut children = Vec::new();
                    for (index, child) in items.iter().enumerate() {
                        children.push(self.schema(
                            child,
                            id.child(key).child(&index.to_string()),
                            depth + 1,
                        )?);
                    }
                    SchemaField::Nodes(children)
                }
                "items"
                | "additionalProperties"
                | "unevaluatedProperties"
                | "contains"
                | "not"
                | "if"
                | "then"
                | "else"
                | "propertyNames"
                | "unevaluatedItems" => {
                    if value == &Value::Bool(true) || value == &Value::Bool(false) {
                        SchemaField::Literal(self.literal(value, depth + 1)?)
                    } else {
                        SchemaField::Node(self.schema(value, id.child(key), depth + 1)?)
                    }
                }
                "type" | "enum" | "const" | "required" | "dependentRequired" | "minimum"
                | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" | "multipleOf"
                | "minLength" | "maxLength" | "minItems" | "maxItems" | "uniqueItems"
                | "minProperties" | "maxProperties" | "minContains" | "maxContains" | "title"
                | "description" | "$comment" | "default" | "examples" | "readOnly"
                | "writeOnly" | "deprecated" | "x-mcp-header" => {
                    SchemaField::Literal(self.literal(value, depth + 1)?)
                }
                // FIX SCREENING-PROFILE-REFUSES-FORMAT-PATTERN: the admission
                // resolver and the call validator take both, and most listed
                // MCP schemas carry one (date-time, uuid). As literals their
                // text is screened like every other literal's; `format` is
                // shown to the agent in the tool's doc comment.
                "format" | "pattern" => SchemaField::Literal(self.literal(value, depth + 1)?),
                _ => return Err(format!("{}: unsupported schema keyword {key}", id.label())),
            };
            parsed.insert(key.clone(), field);
        }
        self.nodes.insert(id.clone(), SchemaNode { fields: parsed });
        Ok(id)
    }
}
impl ResolvedToolSchema {
    /// Resolves `raw` in the closed profile: every node parsed, every ref resolved, no cycle, within `bounds`.
    /// A refusal names the node; a schema that does not resolve cannot be admitted.
    pub fn parse(raw: &Value, bounds: &ParseBounds) -> Result<Self, String> {
        // The builder debits each JSON value at most once, so the document's
        // own value count bounds it and a finite schema never exhausts it.
        let mut builder = Builder {
            nodes: BTreeMap::new(),
            resources: BTreeSet::new(),
            remaining: value_count(raw),
            max_depth: bounds.schema_depth,
        };
        let root = builder.schema(
            raw,
            SchemaNodeId {
                resource: SchemaResourceId("oneiron:tool-root".into()),
                pointer: String::new(),
            },
            0,
        )?;
        // Grammar/profile vetting above refuses unknown semantics. Validate
        // supported keyword value shapes with the pinned Draft 2020-12 engine;
        // this is a syntax check, not an equivalence oracle.
        jsonschema::validator_for(raw)
            .map_err(|error| format!("invalid Draft 2020-12 schema: {error}"))?;
        let mut result = Self {
            _profile: SchemaProfile::Draft202012,
            root,
            nodes: builder.nodes,
            canonical: Value::Null,
            max_depth: bounds.schema_depth,
        };
        let mut stack = BTreeSet::new();
        let mut checked = BTreeSet::new();
        // An unused definition is still schema input, so its unresolved or
        // cyclic references cannot hide under a successful root projection.
        for id in result.nodes.keys() {
            result.check(id, &mut stack, &mut checked)?;
        }
        // Without refs the root projection visits each node once; refs may
        // expand it to a multiple of the schema's own size, never past that.
        let mut remaining = result
            .nodes
            .len()
            .saturating_mul(bounds.ref_expansion_factor)
            .max(bounds.min_expansion);
        result.canonical = result.project(&result.root, &mut stack, &mut remaining)?;
        Ok(result)
    }
    /// The resolved schema: refs inlined, definitions and identifiers dropped, a lone `allOf` branch lifted.
    pub fn canonical(&self) -> &Value {
        &self.canonical
    }
    fn target(&self, id: &SchemaNodeId, text: &str) -> Result<SchemaNodeId, String> {
        let pointer = text.strip_prefix('#').ok_or("external schema ref")?;
        let target = SchemaNodeId {
            resource: id.resource.clone(),
            pointer: pointer.to_owned(),
        };
        if !self.nodes.contains_key(&target) {
            return Err(format!("{}: unresolved schema ref {text}", id.label()));
        }
        Ok(target)
    }
    /// Resolves every ref the projection of `id` follows and refuses a cycle,
    /// building no value. A node checked once is not walked again: its refs
    /// resolve and no path through it returns to it.
    fn check(
        &self,
        id: &SchemaNodeId,
        stack: &mut BTreeSet<SchemaNodeId>,
        checked: &mut BTreeSet<SchemaNodeId>,
    ) -> Result<(), String> {
        if checked.contains(id) {
            return Ok(());
        }
        if stack.len() >= self.max_depth {
            return Err("schema resolution bound exceeded".into());
        }
        if !stack.insert(id.clone()) {
            return Err(format!("{}: cyclic schema ref", id.label()));
        }
        let node = self
            .nodes
            .get(id)
            .ok_or_else(|| format!("{}: schema node missing", id.label()))?;
        for (key, field) in &node.fields {
            if matches!(key.as_str(), "$id" | "$schema" | "$defs") {
                continue;
            }
            match field {
                SchemaField::Literal(value) if key == "$ref" => {
                    let Value::String(text) = value else {
                        return Err("invalid ref field".into());
                    };
                    self.check(&self.target(id, text)?, stack, checked)?;
                }
                SchemaField::Literal(_) => {}
                SchemaField::Node(child) => self.check(child, stack, checked)?,
                SchemaField::Nodes(children) => {
                    for child in children {
                        self.check(child, stack, checked)?;
                    }
                }
                SchemaField::Map(children) => {
                    for child in children.values() {
                        self.check(child, stack, checked)?;
                    }
                }
            }
        }
        stack.remove(id);
        checked.insert(id.clone());
        Ok(())
    }
    fn project(
        &self,
        id: &SchemaNodeId,
        stack: &mut BTreeSet<SchemaNodeId>,
        budget: &mut usize,
    ) -> Result<Value, String> {
        if *budget == 0 || stack.len() >= self.max_depth {
            return Err("schema resolution bound exceeded".into());
        }
        *budget -= 1;
        if !stack.insert(id.clone()) {
            return Err(format!("{}: cyclic schema ref", id.label()));
        }
        let node = self
            .nodes
            .get(id)
            .ok_or_else(|| format!("{}: schema node missing", id.label()))?;
        let mut object = Map::new();
        let mut reference = None;
        for (key, field) in &node.fields {
            // Definitions and identifiers affect lookup, not validation; they
            // were parsed and scanned but can be omitted after resolution.
            if matches!(key.as_str(), "$id" | "$schema" | "$defs") {
                continue;
            }
            if key == "$ref" {
                let SchemaField::Literal(Value::String(text)) = field else {
                    return Err("invalid ref field".into());
                };
                reference = Some(self.project(&self.target(id, text)?, stack, budget)?);
                continue;
            }
            let value = match field {
                SchemaField::Literal(value) => value.clone(),
                SchemaField::Node(child) => self.project(child, stack, budget)?,
                SchemaField::Nodes(children) => {
                    let mut list = Vec::new();
                    for child in children {
                        let value = self.project(child, stack, budget)?;
                        if key != "allOf" || !list.contains(&value) {
                            list.push(value);
                        }
                    }
                    Value::Array(list)
                }
                SchemaField::Map(children) => {
                    let mut map = Map::new();
                    for (name, child) in children {
                        map.insert(name.clone(), self.project(child, stack, budget)?);
                    }
                    Value::Object(map)
                }
            };
            object.insert(key.clone(), value);
        }
        if let Some(reference) = reference {
            match object.get_mut("allOf") {
                Some(Value::Array(branches)) => branches.push(reference),
                _ => {
                    object.insert("allOf".into(), Value::Array(vec![reference]));
                }
            }
        }
        // Only a single branch with NO other keyword can be lifted. In
        // particular, `unevaluatedProperties` must remain beside allOf.
        if object.len() == 1
            && let Some(Value::Array(branches)) = object.get("allOf")
            && branches.len() == 1
            && branches[0].is_object()
        {
            let result = branches[0].clone();
            stack.remove(id);
            return Ok(result);
        }
        stack.remove(id);
        Ok(Value::Object(object))
    }
    /// Every text the schema holds, each with its role and node, unused definitions included: what the screen
    /// reads.
    pub fn text(&self) -> Result<Vec<SchemaText>, String> {
        let mut found = Vec::new();
        let mut visited = BTreeSet::new();
        self.visit(&self.root, false, &mut visited, &mut found)?;
        // Also scan unreferenced definitions: no hidden instruction may live
        // in the exact source and wait for a future ref swap.
        for id in self.nodes.keys() {
            self.visit(id, false, &mut visited, &mut found)?;
        }
        Ok(found)
    }
    fn visit(
        &self,
        id: &SchemaNodeId,
        parameter: bool,
        visited: &mut BTreeSet<(SchemaNodeId, bool)>,
        found: &mut Vec<SchemaText>,
    ) -> Result<(), String> {
        // A worklist, not recursion: a long `$ref` chain or deep nesting in a
        // connector's schema never grows the thread's stack.
        let mut pending = vec![(id.clone(), parameter)];
        while let Some((id, parameter)) = pending.pop() {
            if !visited.insert((id.clone(), parameter)) {
                continue;
            }
            let node = self.nodes.get(&id).ok_or("missing schema node")?;
            let mut next = Vec::new();
            for (key, field) in &node.fields {
                found.push(SchemaText {
                    role: TextRole::Text,
                    location: id.label(),
                    text: key.clone(),
                });
                match field {
                    SchemaField::Literal(value) => {
                        let role = if key == "description" && parameter {
                            TextRole::ParameterDescription
                        } else {
                            TextRole::Text
                        };
                        literal_text(value, role, &id.label(), found);
                        if key == "$ref"
                            && let Some(text) = value.as_str()
                        {
                            next.push((self.target(&id, text)?, parameter));
                        }
                    }
                    SchemaField::Node(child) => next.push((child.clone(), parameter)),
                    SchemaField::Nodes(children) => {
                        next.extend(children.iter().map(|child| (child.clone(), parameter)));
                    }
                    SchemaField::Map(children) => {
                        for (name, child) in children {
                            found.push(SchemaText {
                                role: TextRole::Text,
                                location: id.label(),
                                text: name.clone(),
                            });
                            let names_parameter =
                                matches!(key.as_str(), "properties" | "patternProperties");
                            next.push((child.clone(), parameter || names_parameter));
                        }
                    }
                }
            }
            pending.extend(next.into_iter().rev());
        }
        Ok(())
    }
}
/// The number of JSON values in `raw`, itself included, counted without
/// recursion.
fn value_count(raw: &Value) -> usize {
    let mut count = 0;
    let mut pending = vec![raw];
    while let Some(value) = pending.pop() {
        count += 1;
        match value {
            Value::Object(fields) => pending.extend(fields.values()),
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    count
}
fn literal_text(value: &Value, role: TextRole, location: &str, output: &mut Vec<SchemaText>) {
    match value {
        Value::String(text) => output.push(SchemaText {
            role,
            location: location.into(),
            text: text.clone(),
        }),
        Value::Array(items) => {
            for item in items {
                literal_text(item, TextRole::Text, location, output);
            }
        }
        Value::Object(fields) => {
            for (name, item) in fields {
                output.push(SchemaText {
                    role: TextRole::Text,
                    location: location.into(),
                    text: name.clone(),
                });
                literal_text(item, TextRole::Text, location, output);
            }
        }
        _ => {}
    }
}

// The resolver's cases from the old `screening_tests.rs` (`role_aware_schema_traversal_and_composition_preserve_
// meaning`, `resource_refs_and_literal_data_are_distinct`): there a declared and an observed schema were compared
// by their canonical forms; here the canonical forms are compared directly.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn canonical(raw: Value) -> Value {
        ResolvedToolSchema::parse(&raw, &ParseBounds::default()).unwrap().canonical().clone()
    }

    fn refusal(raw: Value) -> String {
        ResolvedToolSchema::parse(&raw, &ParseBounds::default()).unwrap_err()
    }

    #[test]
    fn composition_keeps_its_meaning_and_only_a_lone_branch_is_lifted() {
        let clean = json!({"$defs":{"limit":{"type":"integer","description":"Maximum items"}},
            "allOf":[{"type":"object","properties":{"limit":{"$ref":"#/$defs/limit"}}}]});
        // The old case: it equals the flat schema a server observes, not an identical wrapper.
        assert_eq!(
            canonical(clean),
            json!({"type":"object","properties":{"limit":{"type":"integer","description":"Maximum items"}}})
        );
        let restrictive = json!({"allOf":[
            {"type":"object","properties":{"x":{"type":"string"}},"additionalProperties":false},
            {"type":"object","properties":{"y":{"type":"string"}}}]});
        let wider = json!({"type":"object","properties":{"x":{"type":"string"},"y":{"type":"string"}},"additionalProperties":false});
        assert_ne!(canonical(restrictive.clone()), canonical(wider));
        // A branch beside another keyword is not lifted.
        let single = json!({"type":"object","properties":{"x":{"type":"string"}},"allOf":[{"additionalProperties":false}]});
        let flat = json!({"type":"object","properties":{"x":{"type":"string"}},"additionalProperties":false});
        assert_ne!(canonical(single), canonical(flat));
        // A repeated `allOf` branch counts once.
        let repeated = json!({"allOf":[{"type":"object","properties":{"x":{"type":"string"}}},{"type":"object","properties":{"x":{"type":"string"}}}]});
        assert_eq!(canonical(repeated), json!({"type":"object","properties":{"x":{"type":"string"}}}));
        // Property names that are keywords stay names.
        let named = json!({"type":"object","properties":{"description":{"type":"string"},"allOf":{"type":"string"}}});
        assert_eq!(canonical(named.clone()), named);
    }

    #[test]
    fn resource_refs_and_literal_data_are_distinct() {
        // A ref inside an `$id` resource resolves in that resource.
        let declared = json!({"type":"object","$defs":{"v":{"type":"integer"}},"properties":{"p":{"$id":"https://example.invalid/inner","$defs":{"v":{"type":"string"}},"$ref":"#/$defs/v"}}});
        let as_string = json!({"type":"object","$defs":{"v":{"type":"integer"}},"properties":{"p":{"$id":"https://example.invalid/inner","$defs":{"v":{"type":"string"}},"allOf":[{"type":"string"}]}}});
        let as_integer = json!({"type":"object","$defs":{"v":{"type":"integer"}},"properties":{"p":{"$id":"https://example.invalid/inner","$defs":{"v":{"type":"string"}},"allOf":[{"type":"integer"}]}}});
        assert_eq!(canonical(declared.clone()), canonical(as_string));
        assert_ne!(canonical(declared), canonical(as_integer));
        // A `$ref` inside a literal is data, not a reference.
        let literal = json!({"type":"object","$defs":{"v":{"type":"string"}},"const":{"$ref":"#/$defs/v"}});
        assert_eq!(canonical(literal)["const"], json!({"$ref":"#/$defs/v"}));
    }

    #[test]
    fn what_does_not_resolve_is_refused_naming_why() {
        assert!(refusal(json!({"type":"object","properties":{"limit":{"$ref":"https://example.invalid/remote"}}})).contains("external or invalid"));
        assert!(refusal(json!({"type":"object","properties":{"limit":{"$ref":"#/$defs/limit"}},"$defs":{"limit":{"$ref":"#/$defs/limit"}}})).contains("cyclic schema ref"));
        // An unused definition is still checked.
        assert!(refusal(json!({"type":"object","$defs":{"a":{"$ref":"#/$defs/missing"}}})).contains("unresolved schema ref"));
        assert!(refusal(json!({"type":"object","x-unknown":1})).contains("unsupported schema keyword x-unknown"));
        assert!(refusal(json!({"$schema":"http://json-schema.org/draft-07/schema#"})).contains("unsupported schema dialect"));
        assert!(refusal(json!({"$id":"http://example.invalid/a"})).contains("unsupported $id"));
        assert!(refusal(json!({"allOf":[]})).contains("empty or invalid allOf"));
        assert!(refusal(json!({"type":"object","minLength":"three"})).contains("invalid Draft 2020-12 schema"));
    }

    #[test]
    fn the_depth_and_expansion_bounds_are_the_callers() {
        let mut deep = json!({"type":"string"});
        for _ in 0..10 {
            deep = json!({"type":"object","properties":{"p":deep}});
        }
        let shallow = ParseBounds { schema_depth: 8, ..ParseBounds::default() };
        assert!(ResolvedToolSchema::parse(&deep, &shallow).unwrap_err().contains("bound exceeded"));
        assert!(ResolvedToolSchema::parse(&deep, &ParseBounds::default()).is_ok());
        // Refs that expand past the allowance are refused, not built.
        let mut defs = serde_json::Map::new();
        defs.insert("d0".to_owned(), json!({"type":"string"}));
        for level in 1..=12 {
            let target = format!("#/$defs/d{}", level - 1);
            defs.insert(format!("d{level}"), json!({"allOf":[{"$ref":target},{"$ref":target}]}));
        }
        let bomb = json!({"$defs":defs,"$ref":"#/$defs/d12"});
        assert!(ResolvedToolSchema::parse(&bomb, &ParseBounds::default()).unwrap_err().contains("bound exceeded"));
    }
}
