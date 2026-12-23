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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    const GOLDEN_1_BIN: &[u8] = include_bytes!("../tests/fixtures/snapshot_golden_1.bin");
    const GOLDEN_1_JSON: &str = include_str!("../tests/fixtures/snapshot_golden_1.json");
    const GOLDEN_2_BIN: &[u8] = include_bytes!("../tests/fixtures/snapshot_golden_2.bin");
    const GOLDEN_2_JSON: &str = include_str!("../tests/fixtures/snapshot_golden_2.json");

    struct Fixture {
        compat: Value,
        meta: Value,
        tensors: Vec<Tensor>,
        extra: Vec<String>,
        bytes: Vec<u8>,
        sha256: String,
    }

    fn hex_decode(text: &str) -> Vec<u8> {
        assert!(text.len() % 2 == 0, "fixture hex has odd length");
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("fixture hex byte"))
            .collect()
    }

    fn load_fixture(manifest: &str, bin: &[u8]) -> Fixture {
        let manifest: Value =
            serde_json::from_str(manifest).expect("fixture manifest parses as JSON");
        let mut extra = Vec::new();
        for value in manifest["extra_dtypes"]
            .as_array()
            .expect("fixture extra_dtypes is an array")
        {
            extra.push(value.as_str().expect("extra dtype is a string").to_string());
        }
        let mut tensors = Vec::new();
        for entry in manifest["tensors"]
            .as_array()
            .expect("fixture tensors is an array")
        {
            let mut shape = Vec::new();
            for count in entry["shape"].as_array().expect("fixture shape is an array") {
                shape.push(
                    usize::try_from(count.as_u64().expect("fixture shape count"))
                        .expect("fixture shape count fits usize"),
                );
            }
            tensors.push(Tensor {
                name: entry["name"]
                    .as_str()
                    .expect("fixture tensor name")
                    .to_string(),
                dtype: entry["dtype"]
                    .as_str()
                    .expect("fixture tensor dtype")
                    .to_string(),
                shape,
                data: hex_decode(
                    entry["data_hex"]
                        .as_str()
                        .expect("fixture tensor data_hex"),
                ),
            });
        }
        Fixture {
            compat: manifest["compat"].clone(),
            meta: manifest["meta"].clone(),
            tensors,
            extra,
            bytes: bin.to_vec(),
            sha256: manifest["snapshot_sha256"]
                .as_str()
                .expect("fixture sha256")
                .to_string(),
        }
    }

    fn extra_refs(extra: &[String]) -> Vec<&str> {
        extra.iter().map(|dtype| dtype.as_str()).collect()
    }

    fn assert_golden(fixture: &Fixture) {
        let extra = extra_refs(&fixture.extra);
        assert_eq!(
            crate::sha256(&fixture.bytes),
            fixture.sha256,
            "fixture bytes hash to the manifest digest"
        );
        let (meta, tensors) =
            decode(&fixture.bytes, &fixture.compat, &extra).expect("golden snapshot decodes");
        assert_eq!(meta, fixture.meta, "decoded meta is the manifest meta");
        let mut expected = fixture.tensors.clone();
        expected.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(tensors, expected, "decoded tensors are the manifest tensors");
        assert_eq!(
            encode(&fixture.compat, &fixture.meta, &fixture.tensors, &extra)
                .expect("golden snapshot encodes"),
            fixture.bytes,
            "encoding the manifest reproduces the golden bytes exactly"
        );
    }

    #[test]
    fn golden_1_base_dtypes_round_trip_byte_exact() {
        assert_golden(&load_fixture(GOLDEN_1_JSON, GOLDEN_1_BIN));
    }

    #[test]
    fn golden_2_extra_dtypes_and_unicode_names_round_trip_byte_exact() {
        assert_golden(&load_fixture(GOLDEN_2_JSON, GOLDEN_2_BIN));
    }

    #[test]
    fn canonical_matches_python_ensure_ascii_false() {
        // Sorted keys, raw UTF-8 for non-ASCII and DEL, short escapes
        // for the named controls, \\u00xx (lowercase) for the rest,
        // quote and backslash escaped, slash raw. Verified against
        // Python json.dumps(..., ensure_ascii=False, sort_keys=True,
        // separators=(",", ":")).
        let value = json!({"é":"✓\u{1}\u{8}\u{c}\u{1f}\u{7f}\"\\/a\n\r\t","b":1,"A":2});
        let expected =
            "{\"A\":2,\"b\":1,\"é\":\"✓\\u0001\\b\\f\\u001f\u{7f}\\\"\\\\/a\\n\\r\\t\"}";
        assert_eq!(canonical_bytes(&value).unwrap(), expected.as_bytes());
    }

    #[test]
    fn canonical_and_encode_ignore_insertion_order() {
        let forward = json!({"a":1,"b":{"x":[1,2],"y":true},"c":"é"});
        let mut inner = Map::new();
        inner.insert("y".to_string(), json!(true));
        inner.insert("x".to_string(), json!([1, 2]));
        let mut backward = Map::new();
        backward.insert("c".to_string(), json!("é"));
        backward.insert("b".to_string(), Value::Object(inner));
        backward.insert("a".to_string(), json!(1));
        assert_eq!(
            canonical_bytes(&forward).unwrap(),
            canonical_bytes(&Value::Object(backward)).unwrap()
        );

        let compat_a = json!({"m": 1, "z": 2});
        let mut compat_b_map = Map::new();
        compat_b_map.insert("z".to_string(), json!(2));
        compat_b_map.insert("m".to_string(), json!(1));
        let compat_b = Value::Object(compat_b_map);
        let meta = json!({"token_count": 0});
        assert_eq!(
            encode(&compat_a, &meta, &[], &[]).unwrap(),
            encode(&compat_b, &meta, &[], &[]).unwrap(),
            "preserve_order must not change the encoded snapshot"
        );
    }

    fn one_tensor() -> Tensor {
        Tensor {
            name: "a".to_string(),
            dtype: "int32".to_string(),
            shape: vec![1],
            data: vec![0, 0, 0, 0],
        }
    }

    #[test]
    fn encode_rejects_floats_anywhere() {
        assert!(encode(&json!({"x": 1.0}), &json!({}), &[], &[])
            .unwrap_err()
            .contains("no float"));
        assert!(encode(&json!({}), &json!({"x": [1, {"y": 2.5}]}), &[], &[])
            .unwrap_err()
            .contains("no float"));
    }

    #[test]
    fn encode_rejects_bad_headers_tensors_and_declared_dtypes() {
        let compat = json!({"model": "m"});
        let meta = json!({"token_count": 1});
        let valid = vec![one_tensor()];
        assert!(encode(&compat, &meta, &valid, &[]).is_ok());

        let duplicate = vec![one_tensor(), one_tensor()];
        assert!(encode(&compat, &meta, &duplicate, &[]).is_err());

        let mut bad = one_tensor();
        bad.name = String::new();
        assert!(encode(&compat, &meta, &[bad], &[]).is_err());

        let mut bad = one_tensor();
        bad.dtype = "float64".to_string();
        bad.data = vec![0_u8; 8];
        assert!(encode(&compat, &meta, &[bad], &[]).is_err());

        // uint8 is known but undeclared here.
        let undeclared = Tensor {
            name: "u".to_string(),
            dtype: "uint8".to_string(),
            shape: vec![1],
            data: vec![0],
        };
        assert!(encode(&compat, &meta, &[undeclared.clone()], &[]).is_err());
        assert!(encode(&compat, &meta, &[undeclared], &["float64"]).is_err());

        let mut bad = one_tensor();
        bad.shape = vec![2];
        assert!(encode(&compat, &meta, &[bad], &[]).is_err());

        let mut bad = one_tensor();
        bad.dtype = "int64".to_string();
        bad.shape = vec![usize::MAX, 2];
        bad.data = Vec::new();
        assert!(encode(&compat, &meta, &[bad], &[]).is_err());

        assert!(encode(&compat, &meta, &valid, &["float64"]).is_err());
        assert!(encode(&compat, &json!({"tensors": []}), &valid, &[]).is_err());
        assert!(encode(&compat, &json!({"compatibility": {}}), &valid, &[]).is_err());
        assert!(encode(&json!([]), &meta, &valid, &[]).is_err());
        assert!(encode(&compat, &json!(1), &valid, &[]).is_err());
    }

    #[test]
    fn empty_tensor_list_round_trips() {
        let compat = json!({"model": "m"});
        let meta = json!({"token_count": 0});
        let bytes = encode(&compat, &meta, &[], &[]).unwrap();
        let (decoded_meta, tensors) = decode(&bytes, &compat, &[]).unwrap();
        assert_eq!(decoded_meta, meta);
        assert!(tensors.is_empty());
    }

    #[test]
    fn every_dtype_round_trips_when_declared() {
        let cases: [(&str, usize); 9] = [
            ("bfloat16", 2),
            ("float16", 2),
            ("float32", 4),
            ("int32", 4),
            ("int64", 8),
            ("uint8", 1),
            ("int8", 1),
            ("uint32", 4),
            ("float8_e4m3fn", 1),
        ];
        let mut tensors: Vec<Tensor> = cases
            .iter()
            .map(|(dtype, size)| Tensor {
                name: (*dtype).to_string(),
                dtype: (*dtype).to_string(),
                shape: vec![1],
                data: vec![0x5a_u8; *size],
            })
            .collect();
        tensors.reverse();
        let compat = json!({"model": "m"});
        let meta = json!({"token_count": 1});
        let bytes = encode(&compat, &meta, &tensors, &OPTIONAL_DTYPES[..]).unwrap();
        let (_, decoded) = decode(&bytes, &compat, &OPTIONAL_DTYPES[..]).unwrap();
        assert_eq!(decoded.len(), tensors.len());
        for tensor in &tensors {
            assert!(decoded.contains(tensor), "missing {}", tensor.name);
        }
    }

    fn wrap(header: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"OIRS");
        out.extend_from_slice(&1_u32.to_le_bytes());
        out.extend_from_slice(&(header.len() as u64).to_le_bytes());
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn entry_header(entries: &str) -> String {
        format!(r#"{{"compatibility":{{"model":"m"}},"tensors":{entries}}}"#)
    }

    #[test]
    fn decode_rejects_noncanonical_and_broken_headers() {
        let compat = json!({"model": "m"});
        let cases: Vec<Vec<u8>> = vec![
            // Unsorted top-level keys.
            wrap(r#"{"tensors":[],"compatibility":{"model":"m"}}"#, b""),
            // Whitespace everywhere.
            wrap(r#"{ "compatibility": {"model":"m"}, "tensors": [] }"#, b""),
            // Duplicate key.
            wrap(
                r#"{"compatibility":{"model":"m","model":"m"},"tensors":[]}"#,
                b"",
            ),
            // Floats, fraction and exponent spellings.
            wrap(r#"{"compatibility":{"model":"m"},"tensors":[],"x":1.0}"#, b""),
            wrap(r#"{"compatibility":{"model":"m"},"tensors":[],"x":1e2}"#, b""),
            // -0 is not the canonical spelling of 0.
            wrap(r#"{"compatibility":{"model":"m"},"tensors":[],"x":-0}"#, b""),
            // Leading zero.
            wrap(r#"{"compatibility":{"model":"m"},"tensors":[],"x":01}"#, b""),
            // One past u64::MAX.
            wrap(
                r#"{"compatibility":{"model":"m"},"tensors":[],"x":18446744073709551616}"#,
                b"",
            ),
            // Lone surrogate escape.
            wrap(r#"{"compatibility":{"model":"\ud800"},"tensors":[]}"#, b""),
            // Header is not an object.
            wrap("[]", b""),
            // No compatibility, and no tensors.
            wrap(r#"{"tensors":[]}"#, b""),
            wrap(r#"{"compatibility":{"model":"m"}}"#, b""),
        ];
        for (index, case) in cases.iter().enumerate() {
            assert!(
                decode(case, &compat, &[]).is_err(),
                "header case {index} must be refused"
            );
        }
    }

    #[test]
    fn decode_rejects_broken_tensor_entries_and_ranges() {
        let compat = json!({"model": "m"});
        let payload4 = [0_u8; 4];
        let cases: Vec<Vec<u8>> = vec![
            wrap(&entry_header(r#"[["a","int32",[1],0,4]]"#), &payload4),
            // Offset leaves a gap.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":1,"shape":[1]}]"#),
                &payload4,
            ),
            // Names out of order.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"b","offset":0,"shape":[1]},{"dtype":"int32","length":4,"name":"a","offset":4,"shape":[1]}]"#),
                &[0_u8; 8],
            ),
            // Duplicate name.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0,"shape":[1]},{"dtype":"int32","length":4,"name":"a","offset":4,"shape":[1]}]"#),
                &[0_u8; 8],
            ),
            // Unknown dtype.
            wrap(
                &entry_header(r#"[{"dtype":"float64","length":8,"name":"a","offset":0,"shape":[1]}]"#),
                &[0_u8; 8],
            ),
            // Length is not the shape's.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0,"shape":[2]}]"#),
                &payload4,
            ),
            // Empty name.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"","offset":0,"shape":[1]}]"#),
                &payload4,
            ),
            // Extra entry field.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0,"shape":[1],"x":1}]"#),
                &payload4,
            ),
            // Missing entry field.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0}]"#),
                &payload4,
            ),
            // Negative shape count.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0,"shape":[-1]}]"#),
                &payload4,
            ),
            // Trailing payload byte no tensor covers.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0,"shape":[1]}]"#),
                &[0_u8; 8],
            ),
            // Overlapping second tensor.
            wrap(
                &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0,"shape":[1]},{"dtype":"int32","length":4,"name":"b","offset":0,"shape":[1]}]"#),
                &payload4,
            ),
        ];
        for (index, case) in cases.iter().enumerate() {
            assert!(
                decode(case, &compat, &[]).is_err(),
                "tensor case {index} must be refused"
            );
        }

        let ok = wrap(
            &entry_header(r#"[{"dtype":"int32","length":4,"name":"a","offset":0,"shape":[1]}]"#),
            &payload4,
        );
        let (meta, tensors) = decode(&ok, &compat, &[]).expect("minimal snapshot decodes");
        assert!(meta.as_object().expect("meta is an object").is_empty());
        assert_eq!(tensors.len(), 1);
        assert_eq!(tensors[0].data, payload4.to_vec());
    }

    #[test]
    fn decode_rejects_prefix_damage_and_compat_mismatch() {
        let fixture = load_fixture(GOLDEN_1_JSON, GOLDEN_1_BIN);
        let extra = extra_refs(&fixture.extra);

        let mut bad_magic = fixture.bytes.clone();
        bad_magic[0] = b'X';
        assert!(decode(&bad_magic, &fixture.compat, &extra).is_err());

        let mut bad_schema = fixture.bytes.clone();
        bad_schema[4] = 2;
        assert!(decode(&bad_schema, &fixture.compat, &extra).is_err());

        assert!(decode(&fixture.bytes[..8], &fixture.compat, &extra).is_err());
        assert!(decode(&fixture.bytes[..26], &fixture.compat, &extra).is_err());

        let mut trailing = fixture.bytes.clone();
        trailing.push(0);
        assert!(decode(&trailing, &fixture.compat, &extra).is_err());

        assert!(decode(&fixture.bytes, &json!({"model": "someone-else"}), &extra).is_err());
        assert!(decode(&fixture.bytes, &fixture.compat, &["float64"]).is_err());
        assert!(decode(&fixture.bytes, &json!([]), &extra).is_err());
    }

    #[test]
    fn decode_rejects_undeclared_extra_dtypes() {
        let fixture = load_fixture(GOLDEN_2_JSON, GOLDEN_2_BIN);
        assert!(decode(&fixture.bytes, &fixture.compat, &[]).is_err());
        assert!(decode(
            &fixture.bytes,
            &fixture.compat,
            &["uint8", "int8", "uint32"]
        )
        .is_err());
        assert!(encode(&fixture.compat, &fixture.meta, &fixture.tensors, &[]).is_err());
    }
}
