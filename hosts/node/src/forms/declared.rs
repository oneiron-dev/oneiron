//! Declared forms describe JSON at the sandbox fence. Walked Rust forms keep their own codecs.

use super::{Name, NotTheForm, refused_form};
use core_pack_api::{FORM_DEPTH_LIMIT, FieldDecl, FormShape as S};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Registry {
    pub shapes: BTreeMap<Name, S>,
    pub verbs: BTreeMap<Name, (Name, Name)>,
}

impl Registry {
    pub fn args(
        &self,
        verb: &Name,
        form: &Name,
        input: serde_json::Result<Value>,
    ) -> Option<Result<Vec<u8>, NotTheForm>> {
        self.verbs.get(verb)?;
        let shape = self.shapes.get(form)?;
        let take = || {
            let value = input.map_err(|e| e.to_string())?;
            self.validate(shape, &value, FORM_DEPTH_LIMIT)?;
            serde_json::to_vec(&value).map_err(|e| e.to_string())
        };
        Some(take().map_err(|why| {
            let schema = self.schema(form).unwrap_or_default();
            refused_form(verb, form, why, (String::new(), schema))
        }))
    }

    pub fn output(&self, verb: &Name, form: &Name, bytes: &[u8]) -> Option<Value> {
        self.verbs.get(verb)?;
        let shape = self.shapes.get(form)?;
        let value = serde_json::from_slice(bytes).ok()?;
        self.validate(shape, &value, FORM_DEPTH_LIMIT).ok()?;
        Some(value)
    }

    // Follow aliases before deciding whether a field can be omitted or a case is bare.
    // References consume levels too, so even a cycle of just aliases ends here.
    fn resolve<'a>(&'a self, mut shape: &'a S, mut levels: usize) -> Option<(&'a S, usize)> {
        while let S::Form(name) = shape {
            levels = levels.checked_sub(1)?;
            shape = self.shapes.get(name)?;
        }
        Some((shape, levels.checked_sub(1)?))
    }

    fn optional(&self, field: &FieldDecl, levels: usize) -> bool {
        matches!(
            self.resolve(&field.shape, levels),
            Some((S::Optional(_), _))
        )
    }

    fn bare(&self, case: &FieldDecl, levels: usize) -> bool {
        matches!(self.resolve(&case.shape, levels), Some((S::Nothing, _)))
    }

    fn validate(&self, shape: &S, value: &Value, levels: usize) -> Result<(), String> {
        let Some((shape, levels)) = self.resolve(shape, levels) else {
            return Err("missing or too deeply nested form".into());
        };
        let check = |shape: &S, value: &Value| self.validate(shape, value, levels);
        let (valid, expected) = match shape {
            S::Nothing => (value.is_null(), "null"),
            S::Bool => (value.is_boolean(), "a boolean"),
            S::Text => (value.is_string(), "text"),
            S::F32 => (
                value.as_f64().is_some_and(|n| (n as f32).is_finite()),
                "a finite f32",
            ),
            S::F64 => (value.is_number(), "a number"),
            S::Optional(inner) => {
                return if value.is_null() {
                    Ok(())
                } else {
                    check(inner, value)
                };
            }
            S::List(_) | S::Bytes | S::Tuple(_) => {
                let Some(items) = value.as_array() else {
                    return Err("expected an array".into());
                };
                return match shape {
                    S::Tuple(parts) if items.len() == parts.len() => parts
                        .iter()
                        .zip(items)
                        .try_for_each(|(part, item)| check(part, item)),
                    S::Tuple(parts) => Err(format!("expected {} items", parts.len())),
                    S::List(inner) => items.iter().try_for_each(|item| check(inner, item)),
                    _ if items
                        .iter()
                        .all(|v| v.as_u64().is_some_and(|n| n <= u64::from(u8::MAX))) =>
                    {
                        Ok(())
                    }
                    _ => Err("expected bytes".into()),
                };
            }
            S::Map { key, value: entry } => {
                let Some(map) = value.as_object() else {
                    return Err("expected a map".into());
                };
                let Some((key_shape, key_levels)) = self.resolve(key, levels) else {
                    return Err("missing or too deeply nested form".into());
                };
                for (name, item) in map {
                    self.map_key(key, key_shape, key_levels, name, levels)?;
                    check(entry, item)?;
                }
                return Ok(());
            }
            S::Record(fields) => return self.record(fields, value, levels),
            S::OneOf(cases) => return self.variant(cases, value, levels),
            _ => {
                let n = value
                    .as_i64()
                    .map(i128::from)
                    .or_else(|| value.as_u64().map(i128::from));
                let valid = n
                    .zip(bounds(shape))
                    .is_some_and(|(n, (min, max))| (min..=max).contains(&n));
                (valid, "an integer in range")
            }
        };
        valid
            .then_some(())
            .ok_or_else(|| format!("expected {expected}"))
    }

    fn record(&self, fields: &[FieldDecl], value: &Value, levels: usize) -> Result<(), String> {
        let Some(object) = value.as_object() else {
            return Err("expected an object".into());
        };
        for field in fields {
            match object.get(&field.name) {
                Some(item) => self
                    .validate(&field.shape, item, levels)
                    .map_err(|why| format!("the field {}: {why}", field.name))?,
                None if self.optional(field, levels) => (),
                None => return Err(format!("missing field `{}`", field.name)),
            }
        }
        if let Some(name) = object
            .keys()
            .find(|name| !fields.iter().any(|f| &f.name == *name))
        {
            return Err(format!("unknown field `{name}`"));
        }
        Ok(())
    }

    fn variant(&self, cases: &[FieldDecl], value: &Value, levels: usize) -> Result<(), String> {
        for case in cases {
            if self.bare(case, levels) {
                if value == case.name.as_str() {
                    return Ok(());
                }
            } else if let Some(object) = value.as_object()
                && object.len() == 1
                && let Some(item) = object.get(&case.name)
            {
                return self.validate(&case.shape, item, levels);
            }
        }
        Err("expected one declared case".into())
    }

    fn map_key(
        &self,
        key: &S,
        key_shape: &S,
        key_levels: usize,
        name: &str,
        levels: usize,
    ) -> Result<(), String> {
        match key_shape {
            S::Text => Ok(()),
            S::OneOf(cases) => self.one_of_map_key(cases, name, key_levels),
            _ => {
                let parsed = serde_json::from_str(name).map_err(|_| "invalid map key")?;
                self.validate(key, &parsed, levels)
            }
        }
    }

    fn one_of_map_key(&self, cases: &[FieldDecl], name: &str, levels: usize) -> Result<(), String> {
        if cases
            .iter()
            .any(|case| self.bare(case, levels) && case.name == *name)
        {
            return Ok(());
        }
        if cases.iter().all(|case| self.bare(case, levels)) {
            return Err("expected one declared case".into());
        }
        let parsed: Value = serde_json::from_str(name).map_err(|_| "invalid map key")?;
        let Some((tag, item)) = parsed
            .as_object()
            .filter(|object| object.len() == 1)
            .and_then(|object| object.iter().next())
        else {
            return Err("expected one declared case".into());
        };
        let Some(case) = cases
            .iter()
            .find(|case| !self.bare(case, levels) && case.name == *tag)
        else {
            return Err("expected one declared case".into());
        };
        self.validate(&case.shape, item, levels)
    }
}

// serde_json::Value holds integers from i64::MIN through u64::MAX. Avoid rounding
// an out-of-range number through f64, including for the wider integer shapes.
fn bounds(shape: &S) -> Option<(i128, i128)> {
    Some(match shape {
        S::U8 => (0, u8::MAX.into()),
        S::U16 => (0, u16::MAX.into()),
        S::U32 => (0, u32::MAX.into()),
        S::U64 | S::U128 => (0, u64::MAX.into()),
        S::I8 => (i8::MIN.into(), i8::MAX.into()),
        S::I16 => (i16::MIN.into(), i16::MAX.into()),
        S::I32 => (i32::MIN.into(), i32::MAX.into()),
        S::I64 => (i64::MIN.into(), i64::MAX.into()),
        S::I128 => (i64::MIN.into(), u64::MAX.into()),
        _ => return None,
    })
}

impl Registry {
    pub fn schema(&self, name: &Name) -> Option<Value> {
        let root = self.shapes.get(name)?;
        let mut schema = Schema {
            registry: self,
            definitions: Map::new(),
        };
        let mut value = schema.shape(root, FORM_DEPTH_LIMIT);
        if !schema.definitions.is_empty() {
            value["$defs"] = Value::Object(schema.definitions);
        }
        Some(value)
    }
}

struct Schema<'a> {
    registry: &'a Registry,
    definitions: Map<String, Value>,
}

impl Schema<'_> {
    fn shape(&mut self, shape: &S, levels: usize) -> Value {
        let Some(levels) = levels.checked_sub(1) else {
            return json!({"not": {}});
        };
        match shape {
            S::Nothing => json!({"type":"null"}),
            S::Bool => json!({"type":"boolean"}),
            S::Text => json!({"type":"string"}),
            S::F32 => json!({"type":"number", "minimum":f32::MIN, "maximum":f32::MAX}),
            S::F64 => json!({"type":"number"}),
            S::Bytes => json!({"type":"array", "items": self.shape(&S::U8, 1)}),
            S::Optional(inner) => json!({"anyOf":[self.shape(inner, levels), {"type":"null"}]}),
            S::List(inner) => json!({"type":"array", "items": self.shape(inner, levels)}),
            S::Map { key, value } => {
                let mut map =
                    json!({"type":"object", "additionalProperties": self.shape(value, levels)});
                if let Some((S::OneOf(cases), key_levels)) = self.registry.resolve(key, levels)
                    && !cases.is_empty()
                    && cases.iter().all(|c| self.registry.bare(c, key_levels))
                {
                    let names: Vec<&str> = cases.iter().map(|c| c.name.as_str()).collect();
                    map["propertyNames"] = json!({"enum": names});
                }
                map
            }
            S::Tuple(items) => {
                let mut tuple =
                    json!({"type":"array", "minItems":items.len(), "maxItems":items.len()});
                if !items.is_empty() {
                    tuple["prefixItems"] =
                        Value::Array(items.iter().map(|s| self.shape(s, levels)).collect());
                }
                tuple
            }
            S::Record(fields) => self.record(fields, levels),
            S::OneOf(cases) => self.variants(cases, levels),
            S::Form(name) => self.reference(name, levels),
            _ => {
                let (min, max) = bounds(shape).expect("integer shape");
                json!({"type":"integer", "minimum":min, "maximum":max})
            }
        }
    }

    // Inline the first use for help and TypeScript. Sharing subsequent uses by name
    // bounds expansion even when a form mentions itself or another form many times.
    fn reference(&mut self, name: &Name, levels: usize) -> Value {
        let Some(shape) = self.registry.shapes.get(name) else {
            return json!({"not":{}});
        };
        if self.registry.resolve(shape, levels).is_none() {
            return json!({"not":{}});
        }
        if self.definitions.contains_key(name.as_str()) {
            return json!({"$ref": format!("#/$defs/{name}")});
        }
        self.definitions.insert(name.to_string(), Value::Null);
        let schema = self.shape(shape, levels);
        self.definitions.insert(name.to_string(), schema.clone());
        schema
    }

    fn record(&mut self, fields: &[FieldDecl], levels: usize) -> Value {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for field in fields {
            if !self.registry.optional(field, levels) {
                required.push(&field.name);
            }
            if properties
                .insert(field.name.clone(), self.shape(&field.shape, levels))
                .is_some()
            {
                return json!({"not":{}});
            }
        }
        json!({
            "type": "object", "properties": properties,
            "required": required, "additionalProperties": false
        })
    }

    fn variants(&mut self, cases: &[FieldDecl], levels: usize) -> Value {
        if cases.is_empty() {
            return json!({"not":{}});
        }
        let choices: Vec<_> = cases
            .iter()
            .map(|case| {
                let name = &case.name;
                if self.registry.bare(case, levels) {
                    json!({"type":"string", "enum":[name]})
                } else {
                    let payload = self.shape(&case.shape, levels);
                    json!({
                        "type": "object", "properties": {(name): payload},
                        "required": [name], "additionalProperties": false
                    })
                }
            })
            .collect();
        json!({"oneOf":choices})
    }
}
