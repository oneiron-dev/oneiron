// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/manifest.rs @ fc850abbb26
//! The PACK.md front matter, read into a [`Declaration`] (draft.md chapter 11, "What a pack is made of").
//!
//! The grammar is the old one: the file opens with a line `---`, the front matter ends at the next line `---`; one
//! `key: value` per line; blank lines and lines starting with `#` are skipped; an indented line (nested YAML), a key
//! written twice and a key the declaration does not have are refused. A value is a JSON value, or for the prose
//! fields and the name a plain scalar. The keys are the [`Declaration`]'s own fields as serde names them, read off
//! the type itself, so no list of keys is kept by hand; `format`, `description`, `license` and `contact` are the
//! only others. Every item is read whole: a key repeated at any depth, a field the item's type does not have, a
//! member written twice into a set, or a value of the wrong shape refuses the file; nothing is cut or dropped (PK10).
use crate::declaration::{Declaration, Version};
use crate::validate::{check_format, validate};
use crate::words;
use core_base::register::{Name, Refusal};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// A PACK.md read: the declaration, and the prose that travels beside it and grants nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub declaration: Declaration,
    /// What the pack is for, in one paragraph for a person.
    pub description: String,
    pub license: Option<String>,
    /// An address for removal or defect requests. Display text only.
    pub contact: Option<String>,
}

/// The longest prose value (the old bound of a PACK.md scalar).
const PROSE_MAX: usize = 4096;
/// The longest contact line (the old bound).
const CONTACT_MAX: usize = 512;

fn unreadable(why: impl Into<String>) -> Refusal {
    Refusal::new(words::DECLARATION_UNREADABLE, why)
}

/// Reads a PACK.md: its front matter into a [`Manifest`], and the declaration checked whole by [`validate`].
pub fn parse(text: &str) -> Result<Manifest, Refusal> {
    let fields = front_matter(text)?;
    if let Some(format) = fields.get("format") {
        let format: u8 = scalar(format)?.parse().map_err(|_| unreadable("PACK.md: format is not a number"))?;
        check_format(format)?;
    }
    let required = |key: &str| fields.get(key).ok_or_else(|| unreadable(format!("PACK.md: the field {key} is missing"))).and_then(|v| scalar(v));
    let name = Name::parse(&required("name")?).map_err(|_| unreadable("PACK.md: the name is not a name"))?;
    let version = version(&required("version")?)?;
    let description = required("description")?;
    let license = fields.get("license").map(|v| scalar(v)).transpose()?;
    let contact = fields.get("contact").map(|v| scalar(v)).transpose()?;
    if contact.as_ref().is_some_and(|c| c.trim().is_empty() || c.len() > CONTACT_MAX) {
        return Err(unreadable(format!("PACK.md: the contact is blank or longer than {CONTACT_MAX} bytes")));
    }

    let items = field_names::<Declaration>();
    let Value::Object(mut whole) = serde_json::to_value(Declaration::new(name, version)).map_err(|e| unreadable(e.to_string()))? else {
        return Err(unreadable("a declaration is not a map"));
    };
    let mut given = Map::new();
    for (&key, &raw) in &fields {
        match key {
            "format" | "name" | "version" | "description" | "license" | "contact" => {}
            _ if items.contains(&key) => {
                let Strict(value) = serde_json::from_str(raw).map_err(|e| unreadable(format!("PACK.md: {key}: {e}")))?;
                given.insert(key.to_string(), value.clone());
                whole.insert(key.to_string(), value);
            }
            _ => return Err(unreadable(format!("PACK.md: the field {key} is not part of a declaration"))),
        }
    }
    let whole = Value::Object(whole);
    let declaration: Declaration = serde_json::from_value(whole.clone()).map_err(|e| unreadable(format!("PACK.md: {e}")))?;
    let read = serde_json::to_value(&declaration).map_err(|e| unreadable(e.to_string()))?;
    let known = |path: &[Seg]| field_read_at(&whole, path);
    for (key, value) in &given {
        if let Some(path) = lost(value, read.get(key).unwrap_or(&Value::Null), &[Seg::Key(key.clone())], &known) {
            return Err(unreadable(format!("PACK.md: {path} is not read as written (an unknown field, or a member written twice)")));
        }
    }
    validate(&declaration)?;
    Ok(Manifest { declaration, description: description_checked(description)?, license, contact })
}

fn description_checked(text: String) -> Result<String, Refusal> {
    if text.trim().is_empty() {
        return Err(unreadable("PACK.md: the description is blank"));
    }
    Ok(text)
}

/// The front matter's fields by key, each named once, with its raw value.
fn front_matter(text: &str) -> Result<BTreeMap<&str, &str>, Refusal> {
    let front = text.strip_prefix("---\n").ok_or_else(|| unreadable("PACK.md must open with a front matter between two lines ---"))?;
    let end = if front.starts_with("---\n") { 0 } else { front.find("\n---\n").map(|i| i + 1).ok_or_else(|| unreadable("PACK.md: the front matter is not closed"))? };
    let mut fields = BTreeMap::new();
    for line in front[..end].lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with(char::is_whitespace) {
            return Err(unreadable("PACK.md: a nested value must be written as JSON on its key's line"));
        }
        let (key, value) = line.split_once(':').ok_or_else(|| unreadable("PACK.md: a line is not `key: value`"))?;
        if fields.insert(key, value.trim()).is_some() {
            return Err(unreadable(format!("PACK.md: the field {key} is written twice")));
        }
    }
    Ok(fields)
}

/// One scalar: a quoted JSON string, or plain text that starts with no YAML indicator and holds no ` #` comment.
fn scalar(value: &str) -> Result<String, Refusal> {
    let text: String = if value.starts_with('"') {
        serde_json::from_str(value).map_err(|_| unreadable("PACK.md: a quoted value is not a JSON string"))?
    } else {
        let comment = value.char_indices().any(|(i, c)| c == '#' && value[..i].ends_with(char::is_whitespace));
        if value.starts_with(['\'', '&', '*', '!', '{', '[', '|', '>', '#']) || comment {
            return Err(unreadable("PACK.md: a YAML form this reader does not read (quote it as JSON)"));
        }
        value.to_owned()
    };
    if text.is_empty() || text.len() > PROSE_MAX || text.chars().any(char::is_control) {
        return Err(unreadable(format!("PACK.md: a value is empty, longer than {PROSE_MAX} bytes, or holds a control character")));
    }
    Ok(text)
}

/// `major.minor.patch`, each a plain decimal number.
fn version(text: &str) -> Result<Version, Refusal> {
    let parts: Vec<u32> = text
        .split('.')
        .map(|p| if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None })
        .collect::<Option<_>>()
        .ok_or_else(|| unreadable(format!("PACK.md: the version {text} is not major.minor.patch")))?;
    match parts[..] {
        [major, minor, patch] => Ok(Version::new(major, minor, patch)),
        _ => Err(unreadable(format!("PACK.md: the version {text} is not major.minor.patch"))),
    }
}

/// One step of a path into the given value: a field of a map, or a place in a list.
#[derive(Clone)]
enum Seg {
    Key(String),
    At(usize),
}

fn shown(path: &[Seg]) -> String {
    path.iter().enumerate().map(|(i, seg)| match seg {
        Seg::Key(k) if i == 0 => k.clone(),
        Seg::Key(k) => format!(".{k}"),
        Seg::At(n) => format!("[{n}]"),
    }).collect()
}

/// The first place where the value read back lost part of the value given: a list grew shorter (a set took a member
/// twice), or a field given is absent and the type has no such field (`known` says whether it has; a field it has
/// that says nothing is left out of the written form).
fn lost(given: &Value, read: &Value, path: &[Seg], known: &dyn Fn(&[Seg]) -> bool) -> Option<String> {
    let deeper = |seg: Seg| [path, &[seg]].concat();
    match (given, read) {
        (Value::Array(g), Value::Array(r)) if g.len() != r.len() => Some(shown(path)),
        (Value::Array(g), Value::Array(r)) => g.iter().zip(r).enumerate().find_map(|(i, (g, r))| lost(g, r, &deeper(Seg::At(i)), known)),
        (Value::Object(g), Value::Object(r)) => g.iter().find_map(|(k, gv)| {
            let at = deeper(Seg::Key(k.clone()));
            match r.get(k) {
                Some(rv) => lost(gv, rv, &at, known),
                None if says_nothing(gv) && known(&at) => None,
                None => Some(shown(&at)),
            }
        }),
        _ => None,
    }
}

/// Whether the declaration's type reads the field at `path`. Two values no field's type takes both of (a fraction and
/// a text) are put there in turn: a field the type has refuses one of them; a field it does not have takes both
/// unread.
fn field_read_at(whole: &Value, path: &[Seg]) -> bool {
    [Value::from(0.5), Value::from("\u{0}")].into_iter().any(|probe| {
        let mut probed = whole.clone();
        let slot = path.iter().try_fold(&mut probed, |v, seg| match seg {
            Seg::Key(k) => v.get_mut(k.as_str()),
            Seg::At(n) => v.get_mut(*n),
        });
        if let Some(slot) = slot {
            *slot = probe;
        }
        serde_json::from_value::<Declaration>(probed).is_err()
    })
}

/// A value a field left out of the written form stands for.
fn says_nothing(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

/// The names of a struct's fields as serde reads them, renames included: the type itself is the one list.
fn field_names<T: for<'de> Deserialize<'de>>() -> &'static [&'static str] {
    struct Probe<'a>(&'a mut &'static [&'static str]);
    impl<'de> Deserializer<'de> for Probe<'_> {
        type Error = de::value::Error;
        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
            Err(de::Error::custom("not a struct"))
        }
        fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, fields: &'static [&'static str], _: V) -> Result<V::Value, Self::Error> {
            *self.0 = fields;
            Err(de::Error::custom("the fields are known"))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct
            newtype_struct seq tuple tuple_struct map enum identifier ignored_any
        }
    }
    let mut fields: &'static [&'static str] = &[];
    let _ = T::deserialize(Probe(&mut fields));
    fields
}

/// A JSON value read with no key repeated at any depth (serde_json's own `Value` keeps the last silently).
struct Strict(Value);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Walk;
        impl<'de> Visitor<'de> for Walk {
            type Value = Value;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON value")
            }
            fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
                Ok(Value::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
                Ok(v.into())
            }
            fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
                Ok(v.into())
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
                serde_json::Number::from_f64(v).map(Value::Number).ok_or_else(|| E::custom("a number that is not finite"))
            }
            fn visit_str<E>(self, v: &str) -> Result<Value, E> {
                Ok(Value::String(v.to_owned()))
            }
            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
                let mut items = Vec::new();
                while let Some(Strict(item)) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Value::Array(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
                let mut fields = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    let Strict(value) = map.next_value()?;
                    if fields.insert(key.clone(), value).is_some() {
                        return Err(de::Error::custom(format!("the key {key} is written twice")));
                    }
                }
                Ok(Value::Object(fields))
            }
        }
        deserializer.deserialize_any(Walk).map(Strict)
    }
}

#[cfg(test)]
mod tests;
