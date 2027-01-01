//! Portable `snapshot_v1`: OIRS, little-endian schema and header length,
//! canonical UTF-8 JSON and contiguous little-endian tensors. The session
//! layer owns checkpoint semantics; this layer knows only metadata and bytes.
use serde_json::{json, Value};
use crate::Result;

pub const MAGIC: [u8; 4] = *b"OIRS";
pub const SCHEMA: u32 = 1;
pub const ENCODING: &str = "snapshot_v1";
pub const BASE_DTYPES: [&str; 5] = ["bfloat16", "float16", "float32", "int32", "int64"];
pub const OPTIONAL_DTYPES: [&str; 4] = ["uint8", "int8", "uint32", "float8_e4m3fn"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tensor {
    pub name: String,
    pub dtype: String,
    pub shape: Vec<usize>,
    pub data: Vec<u8>,
}

fn canonical_bytes(value: &Value) -> Result<Vec<u8>> {
    // serde_json's compact string escaping matches ensure_ascii=False. Sort
    // recursively even with preserve_order (used for tool argument order).
    fn normalize(v: &mut Value, depth: usize) -> Result<()> {
        if depth > 120 { return Err("snapshot header too deep".into()); }
        match v {
            Value::Number(n) if n.is_f64() => return Err("snapshot header holds no float".into()),
            Value::Object(m) => {
                m.sort_keys();
                for child in m.values_mut() { normalize(child, depth+1)?; }
            }
            Value::Array(a) => for child in a { normalize(child, depth+1)?; },
            _ => (),
        }
        Ok(())
    }
    let mut sorted = value.clone();
    normalize(&mut sorted, 0)?;
    serde_json::to_vec(&sorted).map_err(|e| e.to_string())
}

fn check(compat: &Value, extra: &[&str]) -> Result<()> {
    if !compat.is_object() || extra.iter().any(|tag| !OPTIONAL_DTYPES.contains(tag)) {
        return Err("invalid compatibility or dtype declaration".into());
    }
    Ok(())
}

fn byte_len(tag: &str, shape: &[usize], extra: &[&str]) -> Result<usize> {
    if !BASE_DTYPES.contains(&tag) && !extra.contains(&tag) { return Err("undeclared dtype".into()); }
    let width: usize = match tag {
        "bfloat16" | "float16" => 2,
        "float32" | "int32" | "uint32" => 4,
        "int64" => 8,
        "uint8" | "int8" | "float8_e4m3fn" => 1,
        _ => return Err("unknown dtype".into()),
    };
    shape.iter().try_fold(width, |n, &d| n.checked_mul(d)).ok_or_else(|| "shape overflow".into())
}

pub fn encode(compat: &Value, meta: &Value, tensors: &[Tensor], extra: &[&str]) -> Result<Vec<u8>> {
    check(compat, extra)?;
    if !meta.is_object() || meta.get("compatibility").is_some() || meta.get("tensors").is_some() {
        return Err("invalid snapshot metadata".into());
    }
    let mut ordered: Vec<_> = tensors.iter().collect();
    ordered.sort_unstable_by(|a,b| a.name.cmp(&b.name));
    let mut entries = Vec::with_capacity(ordered.len());
    let mut offset = 0usize;
    let mut prev = "";
    for t in &ordered {
        if t.name.as_str() <= prev { return Err("empty or duplicate tensor name".into()); }
        prev = &t.name;
        let length = byte_len(&t.dtype, &t.shape, extra)?;
        if length != t.data.len() { return Err("wrong tensor length".into()); }
        entries.push(json!({"name":t.name,"dtype":t.dtype,"shape":t.shape,"offset":offset,"length":length}));
        offset = offset.checked_add(length).ok_or("payload overflow")?;
    }
    let mut h = meta.clone();
    h["compatibility"] = compat.clone();
    h["tensors"] = Value::Array(entries);
    let header = canonical_bytes(&h)?;
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&SCHEMA.to_le_bytes());
    out.extend_from_slice(&(header.len() as u64).to_le_bytes());
    out.extend_from_slice(&header);
    out.reserve(offset);
    for t in ordered { out.extend_from_slice(&t.data); }
    Ok(out)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry { name: String, dtype: String, shape: Vec<usize>, offset: usize, length: usize }

pub fn decode(bytes: &[u8], compat: &Value, extra: &[&str]) -> Result<(Value, Vec<Tensor>)> {
    check(compat, extra)?;
    if bytes.len() < 16 || bytes[..4] != MAGIC || bytes[4..8] != SCHEMA.to_le_bytes() {
        return Err("invalid OIRS prefix".into());
    }
    let n = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
    if n > (bytes.len()-16) as u64 { return Err("short snapshot header".into()); }
    let (raw, data) = bytes[16..].split_at(n as usize);
    let mut h: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    // A duplicate key cannot survive a map round trip. Comparing every byte
    // rejects it even if both values are equal, as well as noncanonical escapes,
    // whitespace, unsorted keys or integer spellings. No unverified data used.
    if canonical_bytes(&h)? != raw { return Err("noncanonical snapshot header".into()); }
    let fields = h.as_object_mut().ok_or("expected snapshot object")?;
    let got = fields.remove("compatibility").ok_or("missing compatibility")?;
    if canonical_bytes(&got)? != canonical_bytes(compat)? { return Err("incompatible snapshot".into()); }
    let raw_entries = fields.remove("tensors").ok_or("missing tensors")?;
    // Derived struct deserializers also accept positional sequences. OIRS
    // requires each entry to be a named object, never a tuple.
    if !raw_entries.as_array().is_some_and(|entries| entries.iter().all(Value::is_object)) {
        return Err("expected tensor objects".into());
    }
    let entries: Vec<Entry> = serde_json::from_value(raw_entries).map_err(|e| e.to_string())?;
    let mut end = 0;
    let mut tensors: Vec<Tensor> = Vec::new();
    for e in entries {
        if e.name.is_empty() || tensors.last().is_some_and(|t| t.name >= e.name) {
            return Err("unordered or duplicate tensor".into());
        }
        if end != e.offset || byte_len(&e.dtype, &e.shape, extra)? != e.length {
            return Err("invalid tensor range".into());
        }
        end = e.offset.checked_add(e.length).ok_or("tensor overflow")?;
        let bytes = data.get(e.offset..end).ok_or("truncated snapshot")?;
        tensors.push(Tensor { name:e.name, dtype:e.dtype, shape:e.shape, data:bytes.to_vec() });
    }
    if end != data.len() { return Err("trailing bytes".into()); }
    Ok((h, tensors))
}
