//! Only declared, required scalar fields are accepted. The index and the
//! uniqueness constraint use the same value encoding as an equality lookup.

use crate::body::{Act, Work, invalid};
use crate::forms::*;
use crate::kinds;
use crate::storage::read;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Expectation, Expected};
use serde::de::{Error, MapAccess, Visitor};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Schema = BTreeMap<String, CollectionDecl>;

impl Act<'_> {
    pub fn schema(&mut self) -> Result<Option<Schema>, Refusal> {
        let key = self.key(kinds::SCHEMA, &[]);
        let row = self.view.get(&key);
        let is = row
            .as_ref()
            .map_or(Expected::Absent, |r| Expected::Version(r.version()));
        self.batch.expects.push(Expectation { key, is });
        row.as_ref().map(read).transpose()
    }

    pub fn put_schema(&mut self, args: SchemaPut) -> Work<()> {
        let mut schema = Schema::new();
        for decl in args.collections {
            decl.validate()?;
            if schema.insert(decl.name.clone(), decl).is_some() {
                return Err(invalid().into());
            }
        }
        // No implicit migration that could strand rows or bypass a unique claim.
        if let Some(old) = self.schema()? {
            for (name, decl) in old {
                if schema.get(&name) != Some(&decl) {
                    return Err(invalid().into());
                }
            }
        }
        self.stage(self.key(kinds::SCHEMA, &[]), &schema, &[])?;
        Ok(())
    }

    pub fn get_schema(&mut self, _: SchemaGet) -> Work<Option<SchemaInfo>> {
        Ok(self.schema()?.map(|schema| SchemaInfo {
            collections: schema.into_values().collect(),
            commit_window_ms: self.window(),
        }))
    }
}

impl CollectionDecl {
    fn validate(&self) -> Result<(), Refusal> {
        if self.name.is_empty() || self.fields.keys().any(String::is_empty) {
            return Err(invalid());
        }
        for list in [&self.indexed, &self.unique] {
            let mut seen = BTreeSet::new();
            for field in list {
                if !self.fields.contains_key(field) || !seen.insert(field) {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }

    pub fn document(&self, doc_json: &str) -> Result<BTreeMap<String, String>, Refusal> {
        let mut json = serde_json::Deserializer::from_str(doc_json);
        let doc = serde::Deserializer::deserialize_map(&mut json, self).map_err(|_| invalid())?;
        json.end().map_err(|_| invalid())?;
        Ok(doc)
    }
}

// Validate before a generic map decoder can discard an earlier duplicate.
impl<'de> Visitor<'de> for &CollectionDecl {
    type Value = BTreeMap<String, String>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a document with each declared field once")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut doc = BTreeMap::new();
        while let Some((name, value)) = map.next_entry::<String, Value>()? {
            let field = self
                .fields
                .get(&name)
                .ok_or_else(|| M::Error::custom("unknown field"))?;
            let scalar = field
                .scalar(value)
                .map_err(|_| M::Error::custom("wrong field type"))?;
            if doc.insert(name, scalar).is_some() {
                return Err(M::Error::custom("duplicate field"));
            }
        }
        if doc.len() != self.fields.len() {
            return Err(M::Error::custom("missing field"));
        }
        Ok(doc)
    }
}

impl FieldType {
    pub fn equality(self, text: &str) -> Result<String, Refusal> {
        if self == Self::String {
            return Ok(text.to_owned());
        }
        self.scalar(serde_json::from_str(text).map_err(|_| invalid())?)
    }

    fn scalar(self, value: Value) -> Result<String, Refusal> {
        match (self, value) {
            (Self::String, Value::String(text)) => Ok(text),
            (Self::Int, Value::Number(n)) if n.is_i64() => Ok(n.to_string()),
            (Self::Number, Value::Number(n)) => {
                let number = n.as_f64().ok_or_else(invalid)?;
                Ok(if number == 0.0 {
                    "0".into()
                } else {
                    number.to_string()
                })
            }
            (Self::Bool, Value::Bool(b)) => Ok(b.to_string()),
            _ => Err(invalid()),
        }
    }
}
