// PORTED FROM crates/oneiron-records/src/connector_key/manifest_drift.rs @ fc850abbb26
//! A tool's schema resolved into the merged form the call validator and the compare of two declarations read:
//! local references inlined, `allOf` merged into one schema whose every bound is the tightest of its conjuncts,
//! unions kept with each variant resolved. What cannot be merged without widening or picking a branch is refused,
//! never stripped. Old lines 32-447 (`resolve_schema`, `merge_all_of`, `tightest`, `intersect_types`,
//! `intersect_enums`, `defaults`), with `is_resolved_schema` from the old `connector_key/slate.rs` (lines
//! 121-191).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::bounds::ParseBounds;
use crate::tool_schema::value_count;

/// Why a schema does not resolve; one reason for every refusal, as the old code gave.
pub const UNRESOLVED: &str = "invalid resolved connector manifest";

fn invalid() -> String {
    UNRESOLVED.to_owned()
}

/// `node` resolved against `root` (the whole schema its `$ref`s point into). Bounds: `merge_depth`, `variants`,
/// `schema_bytes` (each resolved node's JSON), and what the references of `root` may build in all
/// (`ParseBounds::expansion`).
pub fn resolve_schema(node: &Value, root: &Value, bounds: &ParseBounds) -> Result<Value, String> {
    let mut left = bounds.expansion(value_count(root));
    resolve(node, root, &mut Vec::new(), 0, bounds, &mut left)
}

fn resolve(
    node: &Value,
    root: &Value,
    stack: &mut Vec<String>,
    depth: usize,
    bounds: &ParseBounds,
    left: &mut usize,
) -> Result<Value, String> {
    if depth > bounds.merge_depth {
        return Err(invalid());
    }
    let Some(obj) = node.as_object() else {
        return if node.is_boolean() { Ok(node.clone()) } else { Err(invalid()) };
    };
    if let Some(reference) = obj.get("$ref") {
        if obj.len() != 1 {
            return Err(invalid());
        }
        let reference = reference.as_str().ok_or_else(invalid)?;
        if !reference.starts_with("#/") || stack.iter().any(|s| s == reference) {
            return Err(invalid());
        }
        let target = root.pointer(&reference[1..]).ok_or_else(invalid)?;
        stack.push(reference.to_owned());
        let result = resolve(target, root, stack, depth + 1, bounds, left);
        stack.pop();
        return result;
    }
    *left = left.checked_sub(1).ok_or_else(invalid)?;
    let variants = |value: &Value| value.as_array().filter(|a| !a.is_empty() && a.len() <= bounds.variants).cloned();
    let mut result = Map::new();
    let mut all_of = None;
    for (key, value) in obj {
        match key.as_str() {
            "$defs" | "definitions" => {}
            "properties" | "patternProperties" | "dependentSchemas" => {
                let entries = value.as_object().ok_or_else(invalid)?;
                let mut out = Map::new();
                for (name, child) in entries {
                    out.insert(
                        name.clone(),
                        resolve(child, root, stack, depth + 1, bounds, left)?,
                    );
                }
                result.insert(key.clone(), Value::Object(out));
            }
            "items" | "additionalProperties" | "not" | "if" | "then" | "else" | "contains" | "propertyNames" => {
                result.insert(
                    key.clone(),
                    resolve(value, root, stack, depth + 1, bounds, left)?,
                );
            }
            "allOf" => {
                let list = variants(value).ok_or_else(invalid)?;
                let mut out = Vec::with_capacity(list.len());
                for variant in &list {
                    out.push(resolve(variant, root, stack, depth + 1, bounds, left)?);
                }
                all_of = Some(out);
            }
            // Schema lists the call validator reads; each is resolved in place.
            "anyOf" | "oneOf" | "prefixItems" => {
                let list = variants(value).ok_or_else(invalid)?;
                let mut out = Vec::with_capacity(list.len());
                for variant in &list {
                    out.push(resolve(variant, root, stack, depth + 1, bounds, left)?);
                }
                result.insert(key.clone(), Value::Array(out));
            }
            "type" | "required" | "enum" | "const" | "title" | "description" | "default" | "examples" | "$schema"
            | "$id" | "deprecated" | "readOnly" | "writeOnly" | "x-mcp-header" => {
                result.insert(key.clone(), value.clone());
            }
            // Value assertions and `format`: none carries a schema, so none can hide a ref; the call validator
            // enforces each assertion.
            "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" | "multipleOf" | "minLength"
            | "maxLength" | "pattern" | "format" | "minItems" | "maxItems" | "uniqueItems" | "minProperties"
            | "maxProperties" | "dependentRequired" | "minContains" | "maxContains" => {
                result.insert(key.clone(), value.clone());
            }
            // Unknown schema-bearing keywords can hide refs. Refuse, never strip them.
            _ => return Err(invalid()),
        }
    }
    let resolved = if let Some(variants) = all_of {
        let mut conjuncts = Vec::with_capacity(variants.len() + 1);
        conjuncts.push(Value::Object(result));
        conjuncts.extend(variants);
        merge_all_of(&conjuncts)?
    } else {
        Value::Object(result)
    };
    if serde_json::to_vec(&resolved).map_err(|_| invalid())?.len() > bounds.schema_bytes {
        return Err(invalid());
    }
    Ok(resolved)
}

/// A supported conjunction compiled into the subset the call validator reads. `additionalProperties` is refused
/// when several schemas combine: its property-name scope is local to each conjunct, and merging property
/// declarations could otherwise widen it. The recursion follows the resolved schema, already within `merge_depth`.
pub fn merge_all_of(schemas: &[Value]) -> Result<Value, String> {
    let mut objects = Vec::new();
    for schema in schemas {
        match schema {
            Value::Bool(false) => return Ok(Value::Bool(false)),
            Value::Bool(true) => {}
            Value::Object(object) => objects.push(object),
            _ => return Err(invalid()),
        }
    }
    objects.retain(|object| !object.is_empty());
    if objects.is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    if objects.len() == 1 {
        return Ok(Value::Object((*objects[0]).clone()));
    }
    if objects.iter().any(|object| object.contains_key("additionalProperties")) {
        return Err(invalid());
    }
    let mut keys = BTreeSet::new();
    for object in &objects {
        keys.extend(object.keys().cloned());
    }
    let mut merged = Map::new();
    for key in keys {
        let values: Vec<&Value> = objects.iter().filter_map(|object| object.get(&key)).collect();
        let same = || values.iter().all(|value| *value == values[0]);
        match key.as_str() {
            "type" => match intersect_types(&values)? {
                Some(kind) => {
                    merged.insert(key, kind);
                }
                None => return Ok(Value::Bool(false)),
            },
            "required" => {
                let mut required = BTreeSet::new();
                for value in values {
                    for name in value.as_array().ok_or_else(invalid)? {
                        required.insert(name.as_str().ok_or_else(invalid)?.to_owned());
                    }
                }
                merged.insert(key, Value::Array(required.into_iter().map(Value::String).collect()));
            }
            "properties" => {
                let mut properties: BTreeMap<String, Vec<Value>> = BTreeMap::new();
                for value in values {
                    for (name, schema) in value.as_object().ok_or_else(invalid)? {
                        properties.entry(name.clone()).or_default().push(schema.clone());
                    }
                }
                let mut result = Map::new();
                for (name, schemas) in properties {
                    result.insert(name, merge_all_of(&schemas)?);
                }
                merged.insert(key, Value::Object(result));
            }
            "items" => {
                let schemas: Vec<Value> = values.into_iter().cloned().collect();
                merged.insert(key, merge_all_of(&schemas)?);
            }
            "enum" => match intersect_enums(&values)? {
                Some(options) => {
                    merged.insert(key, Value::Array(options));
                }
                None => return Ok(Value::Bool(false)),
            },
            "const" => {
                if !same() {
                    return Ok(Value::Bool(false));
                }
                merged.insert(key, values[0].clone());
            }
            // Annotations can affect defaults and header extraction when the Owner says yes, so no branch is picked.
            "title" | "description" | "default" | "examples" | "$schema" | "$id" | "deprecated" | "readOnly"
            | "writeOnly" | "x-mcp-header" => {
                if !same() {
                    return Err(invalid());
                }
                merged.insert(key, values[0].clone());
            }
            // Every conjunct's bound holds, so the tightest one does.
            "minimum" | "exclusiveMinimum" | "minLength" | "minItems" | "minProperties" => {
                merged.insert(key, tightest(&values, true)?);
            }
            "maximum" | "exclusiveMaximum" | "maxLength" | "maxItems" | "maxProperties" => {
                merged.insert(key, tightest(&values, false)?);
            }
            "uniqueItems" => {
                let mut unique = false;
                for value in values {
                    unique |= value.as_bool().ok_or_else(invalid)?;
                }
                merged.insert(key, Value::Bool(unique));
            }
            // Two different steps, patterns or formats have no one keyword that means both; independent
            // assertions hold as they stand when they agree. Differing ones have no single keyword.
            "multipleOf" | "pattern" | "format" | "anyOf" | "oneOf" | "not" | "if" | "then" | "else" | "contains"
            | "propertyNames" | "patternProperties" | "dependentSchemas" | "dependentRequired" | "minContains"
            | "maxContains" => {
                if !same() {
                    return Err(invalid());
                }
                merged.insert(key, values[0].clone());
            }
            // `prefixItems` changes what another conjunct's `items` covers, so a merge would broaden it; and a
            // keyword added later is never copied through with unknown meaning.
            _ => return Err(invalid()),
        }
    }
    if let (Some(options), Some(constant)) = (merged.get("enum"), merged.get("const"))
        && !options.as_array().ok_or_else(invalid)?.contains(constant)
    {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Object(merged))
}

/// The tightest of one bound keyword's values across conjuncts: the largest lower bound, or the smallest upper one.
fn tightest(values: &[&Value], lower: bool) -> Result<Value, String> {
    let mut best: Option<(&Value, f64)> = None;
    for value in values {
        let number = value.as_f64().ok_or_else(invalid)?;
        if best.is_none_or(|(_, current)| if lower { number > current } else { number < current }) {
            best = Some((value, number));
        }
    }
    best.map(|(value, _)| value.clone()).ok_or_else(invalid)
}

/// JSON Schema's `integer` is a subset of `number`; integer and non-integer numbers are kept apart so a
/// conjunction does not broaden.
fn intersect_types(values: &[&Value]) -> Result<Option<Value>, String> {
    let mut accepted: Option<BTreeSet<&'static str>> = None;
    for value in values {
        let types: Vec<&str> = if let Some(kind) = value.as_str() {
            vec![kind]
        } else {
            value
                .as_array()
                .filter(|kinds| !kinds.is_empty())
                .ok_or_else(invalid)?
                .iter()
                .map(|kind| kind.as_str().ok_or_else(invalid))
                .collect::<Result<_, _>>()?
        };
        let mut current = BTreeSet::new();
        for kind in types {
            match kind {
                "null" => current.insert("null"),
                "boolean" => current.insert("boolean"),
                "string" => current.insert("string"),
                "object" => current.insert("object"),
                "array" => current.insert("array"),
                "integer" => current.insert("integer"),
                "number" => current.insert("integer") | current.insert("non_integer_number"),
                _ => return Err(invalid()),
            };
        }
        accepted = Some(match accepted {
            Some(previous) => previous.intersection(&current).copied().collect(),
            None => current,
        });
    }
    let accepted = accepted.ok_or_else(invalid)?;
    if accepted.is_empty() {
        return Ok(None);
    }
    let has_integer = accepted.contains("integer");
    let has_non_integer = accepted.contains("non_integer_number");
    if has_non_integer && !has_integer {
        // No supported JSON Schema type denotes only non-integer numbers.
        return Err(invalid());
    }
    let mut result = Vec::new();
    for kind in ["array", "boolean", "null", "object", "string"] {
        if accepted.contains(kind) {
            result.push(kind.to_owned());
        }
    }
    if has_integer && has_non_integer {
        result.push("number".to_owned());
    } else if has_integer {
        result.push("integer".to_owned());
    }
    result.sort();
    if result.len() == 1 {
        Ok(Some(Value::String(result.remove(0))))
    } else {
        Ok(Some(Value::Array(result.into_iter().map(Value::String).collect())))
    }
}

/// The options every list holds, in the first list's sorted order. Membership is a set of each option's JSON text
/// (the old code scanned the list per option: quadratic in the options).
fn intersect_enums(values: &[&Value]) -> Result<Option<Vec<Value>>, String> {
    let mut intersection: Option<Vec<Value>> = None;
    for value in values {
        let options = value.as_array().filter(|options| !options.is_empty()).ok_or_else(invalid)?;
        let mut normalized = options.clone();
        normalized.sort_by_key(ToString::to_string);
        normalized.dedup();
        intersection = Some(match intersection {
            Some(mut previous) => {
                let held: BTreeSet<String> = normalized.iter().map(ToString::to_string).collect();
                previous.retain(|candidate| held.contains(&candidate.to_string()));
                previous
            }
            None => normalized,
        });
    }
    let intersection = intersection.ok_or_else(invalid)?;
    Ok((!intersection.is_empty()).then_some(intersection))
}

/// Whether `value` is a schema in the merged form: no `$ref` and no `allOf` anywhere a schema stands. Names under
/// `properties` are parameter names, and values in defaults, consts and enums are data, never read as keywords.
pub fn is_resolved_schema(value: &Value) -> bool {
    let Some(schema) = value.as_object() else {
        return false;
    };
    if schema.keys().any(|key| matches!(key.as_str(), "$ref" | "allOf")) {
        return false;
    }
    for key in ["anyOf", "oneOf", "prefixItems"] {
        if let Some(value) = schema.get(key)
            && !value
                .as_array()
                .is_some_and(|variants| variants.iter().all(|variant| variant.is_boolean() || is_resolved_schema(variant)))
        {
            return false;
        }
    }
    for key in ["properties", "patternProperties", "$defs", "definitions", "dependentSchemas"] {
        if let Some(value) = schema.get(key) {
            let Some(entries) = value.as_object() else {
                return false;
            };
            if !entries.values().all(is_resolved_schema) {
                return false;
            }
        }
    }
    for key in ["items", "additionalProperties", "unevaluatedProperties", "contains", "not", "if", "then", "else", "propertyNames"] {
        if let Some(value) = schema.get(key) {
            if value.is_boolean() {
                continue;
            }
            if key == "items" && value.is_array() {
                if !value.as_array().is_some_and(|items| items.iter().all(is_resolved_schema)) {
                    return false;
                }
            } else if !is_resolved_schema(value) {
                return false;
            }
        }
    }
    true
}

/// Every `default` in a schema, with the pointer path it stands at, in walk order.
pub fn defaults(value: &Value) -> Vec<(String, Value)> {
    fn visit(value: &Value, path: &str, out: &mut Vec<(String, Value)>) {
        if let Some(object) = value.as_object() {
            if let Some(default) = object.get("default") {
                out.push((path.to_owned(), default.clone()));
            }
            for (key, child) in object {
                if key != "default" {
                    visit(child, &format!("{path}/{key}"), out);
                }
            }
        } else if let Some(array) = value.as_array() {
            for (index, child) in array.iter().enumerate() {
                visit(child, &format!("{path}/{index}"), out);
            }
        }
    }
    let mut result = Vec::new();
    visit(value, "", &mut result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn resolved(schema: Value) -> Result<Value, String> {
        resolve_schema(&schema, &schema, &ParseBounds::default())
    }

    /// The old `all_of_refs_resolve_to_a_schema_accepted_by_prepare_tool_call`, its resolve half.
    #[test]
    fn all_of_and_refs_merge_into_one_schema_with_the_tightest_bounds() {
        let schema = resolved(json!({
            "$defs": {"name": {"type":"string", "enum":["alpha", "beta"]}},
            "type":"object",
            "allOf":[
                {"properties":{"recipient":{"$ref":"#/$defs/name"}}},
                {"required":["recipient"], "properties":{"recipient":{"enum":["beta", "gamma"]}}}
            ]
        }))
        .unwrap();
        assert!(schema.get("allOf").is_none() && is_resolved_schema(&schema));
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["required"], json!(["recipient"]));
        assert_eq!(schema["properties"]["recipient"]["type"], "string");
        assert_eq!(schema["properties"]["recipient"]["enum"], json!(["beta"]));
        let bounds = resolved(json!({"allOf":[{"type":"number","minimum":1,"maximum":9},{"type":"integer","minimum":3,"maximum":12}]})).unwrap();
        assert_eq!(bounds, json!({"type":"integer","minimum":3,"maximum":9}));
        assert_eq!(resolved(json!({"allOf":[{"type":"string"},{"type":"integer"}]})).unwrap(), json!(false));
        assert_eq!(resolved(json!({"allOf":[{"const":1},{"const":2}]})).unwrap(), json!(false));
    }

    #[test]
    fn what_would_widen_or_pick_a_branch_is_refused() {
        for schema in [
            json!({"$ref":"#/$defs/loop","$defs":{"loop":{"$ref":"#/$defs/loop"}}}),
            json!({"properties":{"a":{"$ref":"https://example.invalid/x"}}}),
            json!({"properties":{"a":{"$ref":"#/$defs/a","description":"beside"}},"$defs":{"a":{"type":"string"}}}),
            json!({"type":"object","properties":{"known":{"type":"string"}},"additionalProperties":false,
                   "allOf":[{"properties":{"other":{"type":"string"}}}]}),
            json!({"allOf":[{"description":"one"},{"description":"two"}]}),
            json!({"allOf":[{"pattern":"a"},{"pattern":"b"}]}),
            json!({"allOf":[{"prefixItems":[true]},{"prefixItems":[true]}]}),
            json!({"x-unknown":{"$ref":"#/x"}}),
            json!({"allOf":[]}),
        ] {
            assert_eq!(resolved(schema.clone()), Err(UNRESOLVED.to_owned()), "{schema}");
        }
    }

    #[test]
    fn the_depth_variant_and_size_bounds_are_the_callers() {
        let mut deep = json!({"type":"string"});
        for _ in 0..30 {
            deep = json!({"type":"object","properties":{"p":deep}});
        }
        assert!(resolved(deep.clone()).is_err());
        let deeper = ParseBounds { merge_depth: 64, ..ParseBounds::default() };
        assert!(resolve_schema(&deep, &deep, &deeper).is_ok());
        let many = json!({"anyOf": vec![json!({"type":"string"}); 65]});
        assert!(resolved(many.clone()).is_err());
        let wide = ParseBounds { variants: 65, ..ParseBounds::default() };
        assert!(resolve_schema(&many, &many, &wide).is_ok());
        let small = ParseBounds { schema_bytes: 10, ..ParseBounds::default() };
        assert!(resolve_schema(&json!({"type":"string","description":"long enough"}), &json!({}), &small).is_err());
    }

    /// With no size set, a long schema resolves whole, and a few lines whose references multiply are refused before
    /// they fill the memory: ten uses of a schema of ten uses, a hundred thousand nodes at the fifth level.
    #[test]
    fn a_long_schema_resolves_whole_and_references_that_multiply_are_refused_with_no_size_set() {
        let fields: Map<String, Value> = (0..5_000)
            .map(|n| (format!("f{n}"), json!({"type":"string"})))
            .collect();
        let long = json!({"type":"object","properties":fields});
        assert!(serde_json::to_vec(&long).is_ok_and(|bytes| bytes.len() > 65_536));
        assert_eq!(resolved(long.clone()), Ok(long));
        let multiplying = |levels: usize| {
            let mut defs = Map::from_iter([("d0".to_owned(), json!({"type":"string"}))]);
            for level in 1..=levels {
                let below = json!({"$ref": format!("#/$defs/d{}", level - 1)});
                let uses: Map<String, Value> =
                    (0..10).map(|n| (format!("f{n}"), below.clone())).collect();
                defs.insert(
                    format!("d{level}"),
                    json!({"type":"object","properties":uses}),
                );
            }
            resolved(
                json!({"$defs":defs,"properties":{"all":{"$ref":format!("#/$defs/d{levels}")}}}),
            )
        };
        assert!(multiplying(3).is_ok());
        assert_eq!(multiplying(5), Err(UNRESOLVED.to_owned()));
    }
}
