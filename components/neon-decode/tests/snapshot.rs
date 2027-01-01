// SPDX-License-Identifier: Apache-2.0
//! Snapshot v1 byte interoperability through the public codec.
use neon_decode::{
    sha256,
    snapshot::{decode, encode, Tensor},
};
use serde_json::{json, Value};

fn wire(header: &str, bytes: usize) -> Vec<u8> {
    let mut out = b"OIRS".to_vec();
    out.extend(1u32.to_le_bytes());
    out.extend((header.len() as u64).to_le_bytes());
    out.extend(header.as_bytes());
    out.resize(out.len() + bytes, 0);
    out
}

#[test]
fn manifest_and_binary_round_trip_byte_for_byte() {
    for (text, bytes) in [
        (
            include_str!("fixtures/snapshot_golden_1.json"),
            include_bytes!("fixtures/snapshot_golden_1.bin").as_slice(),
        ),
        (
            include_str!("fixtures/snapshot_golden_2.json"),
            include_bytes!("fixtures/snapshot_golden_2.bin").as_slice(),
        ),
    ] {
        let manifest: Value = serde_json::from_str(text).unwrap();
        assert_eq!(manifest["snapshot_sha256"], sha256(bytes));
        let compat = &manifest["compat"];
        let meta = &manifest["meta"];
        let extra: Vec<_> =
            manifest["extra_dtypes"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let mut tensors: Vec<_> = manifest["tensors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                let hex = entry["data_hex"].as_str().unwrap();
                assert_eq!(hex.len() % 2, 0);
                Tensor {
                    name: entry["name"].as_str().unwrap().into(),
                    dtype: entry["dtype"].as_str().unwrap().into(),
                    shape: serde_json::from_value(entry["shape"].clone()).unwrap(),
                    data: (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                        .collect(),
                }
            })
            .collect();
        assert_eq!(encode(compat, meta, &tensors, &extra).unwrap(), bytes);
        tensors.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(decode(bytes, compat, &extra).unwrap(), (meta.clone(), tensors.clone()));
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n], compat, &extra).is_err(), "cut {n}");
        }
        for (i, value) in [(0, b'X'), (4, 2)] {
            let mut damaged = bytes.to_vec();
            damaged[i] = value;
            assert!(decode(&damaged, compat, &extra).is_err());
        }
        assert!(decode(&[bytes, &[0]].concat(), compat, &extra).is_err());
        assert!(decode(bytes, &json!({"model":"someone-else"}), &extra).is_err());
        assert!(decode(bytes, &json!([]), &extra).is_err());
        assert!(decode(bytes, compat, &["float64"]).is_err());
        if !extra.is_empty() {
            assert!(decode(bytes, compat, &[]).is_err());
            assert!(decode(bytes, compat, &["uint8", "int8", "uint32"]).is_err());
            assert!(encode(compat, meta, &tensors, &[]).is_err());
        }
    }
}

#[test]
fn canonical_python_json_ignores_key_order_but_preserves_utf8_and_escapes() {
    let value = json!({"é":"✓\u{1}\u{8}\u{c}\u{1f}\u{7f}\"\\/a\n\r\t","b":1,"A":2});
    let expected="{\"compatibility\":{\"A\":2,\"b\":1,\"é\":\"✓\\u0001\\b\\f\\u001f\u{7f}\\\"\\\\/a\\n\\r\\t\"},\"tensors\":[]}";
    assert_eq!(encode(&value, &json!({}), &[], &[]).unwrap(), wire(expected, 0));
    let meta = json!({"token_count":0});
    for (a, b) in [
        (json!({"a":1,"b":{"x":[1,2],"y":true},"c":"é"}), json!({"c":"é","b":{"y":true,"x":[1,2]},"a":1})),
        (json!({"m":1,"z":2}), json!({"z":2,"m":1})),
    ] {
        let bytes = encode(&a, &meta, &[], &[]).unwrap();
        assert_eq!(bytes, encode(&b, &meta, &[], &[]).unwrap());
        assert_eq!(decode(&bytes, &a, &[]).unwrap(), (meta.clone(), Vec::new()));
    }
    for (a, b) in [(json!({"x":1.0}), json!({})), (json!({}), json!({"x":[1,{"y":2.5}]}))] {
        assert!(encode(&a, &b, &[], &[]).unwrap_err().contains("no float"));
    }
}

fn tensor(name: &str, dtype: &str, size: usize) -> Tensor {
    Tensor { name: name.into(), dtype: dtype.into(), shape: vec![1], data: vec![0x5a; size] }
}

#[test]
fn every_declared_dtype_subset_round_trips_in_name_order() {
    let base = [("bfloat16", 2), ("float16", 2), ("float32", 4), ("int32", 4), ("int64", 8)];
    let optional = [("uint8", 1), ("int8", 1), ("uint32", 4), ("float8_e4m3fn", 1)];
    let compat = json!({"model":"m"});
    let meta = json!({"token_count":1});
    for mask in 0..16 {
        let mut extra = Vec::new();
        let mut tensors: Vec<_> = base.map(|(name, n)| tensor(name, name, n)).into();
        for (i, (name, n)) in optional.into_iter().enumerate() {
            if mask & (1 << i) != 0 {
                tensors.push(tensor(name, name, n));
                extra.push(name);
            }
        }
        tensors.reverse();
        let bytes = encode(&compat, &meta, &tensors, &extra).unwrap();
        tensors.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(decode(&bytes, &compat, &extra).unwrap(), (meta.clone(), tensors.clone()));
        for i in 0..extra.len() {
            let mut missing = extra.clone();
            missing.remove(i);
            assert!(encode(&compat, &meta, &tensors, &missing).is_err());
            assert!(decode(&bytes, &compat, &missing).is_err());
        }
    }
}

#[test]
fn invalid_tensors_and_reserved_metadata_cannot_be_encoded() {
    let compat = json!({"model":"m"});
    let meta = json!({"token_count":1});
    let valid = [tensor("a", "int32", 4)];
    assert!(encode(&compat, &meta, &valid, &[]).is_ok());
    for bad in [
        vec![valid[0].clone(); 2],
        vec![tensor("", "int32", 4)],
        vec![tensor("a", "float64", 8)],
        vec![tensor("u", "uint8", 1)],
        vec![Tensor { shape: vec![2], ..valid[0].clone() }],
        vec![Tensor { shape: vec![usize::MAX, 2], ..tensor("a", "int64", 0) }],
    ] {
        assert!(encode(&compat, &meta, &bad, &[]).is_err());
        assert!(encode(&compat, &meta, &bad, &["float64"]).is_err());
    }
    assert!(encode(&compat, &meta, &valid, &["float64"]).is_err());
    for bad in [json!({"tensors":[]}), json!({"compatibility":{}}), json!(1)] {
        assert!(encode(&compat, &bad, &valid, &[]).is_err());
    }
    assert!(encode(&json!([]), &meta, &valid, &[]).is_err());
}

#[test]
fn decoder_requires_canonical_json_and_sorted_contiguous_tensors() {
    let compat = json!({"model":"m"});
    let refuse = |header: &str| assert!(decode(&wire(header, 0), &compat, &[]).is_err(), "{header}");
    for header in [
        r#"{"tensors":[],"compatibility":{"model":"m"}}"#,
        r#"{ "compatibility": {"model":"m"}, "tensors": [] }"#,
        r#"{"compatibility":{"model":"m","model":"m"},"tensors":[]}"#,
        r#"{"compatibility":{"model":"\ud800"},"tensors":[]}"#,
        "[]",
        r#"{"tensors":[]}"#,
        r#"{"compatibility":{"model":"m"}}"#,
    ] {
        refuse(header);
    }
    for x in ["1.0", "1e2", "-0", "01", "18446744073709551616"] {
        refuse(&format!(r#"{{"compatibility":{{"model":"m"}},"tensors":[],"x":{x}}}"#));
    }
    let entry = |name: &str, offset: usize| json!({"dtype":"int32","length":4,"name":name,"offset":offset,"shape":[1]});
    let read = |entries: Value, n| {
        decode(&wire(&json!({"compatibility":compat,"tensors":entries}).to_string(), n), &compat, &[])
    };
    let a = entry("a", 0);
    let mut expected = tensor("a", "int32", 4);
    expected.data.fill(0);
    assert_eq!(read(json!([a]), 4).unwrap(), (json!({}), vec![expected]));
    let mut missing = a.clone();
    missing.as_object_mut().unwrap().remove("shape");
    for (entries, n) in [
        (json!([["a", "int32", [1], 0, 4]]), 4),
        (json!([entry("a", 1)]), 4),
        (json!([entry("b", 0), entry("a", 4)]), 8),
        (json!([a, entry("a", 4)]), 8),
        (json!([a, entry("b", 0)]), 4),
        (json!([a]), 8),
        (json!([missing]), 4),
    ] {
        assert!(read(entries, n).is_err());
    }
    for (key, value) in [
        ("shape", json!([2])),
        ("name", json!("")),
        ("x", json!(1)),
        ("shape", json!([-1])),
        ("dtype", json!("float64")),
    ] {
        let mut bad = a.clone();
        bad[key] = value;
        let n = if key == "dtype" { 8 } else { 4 };
        bad["length"] = json!(n);
        assert!(read(json!([bad]), n).is_err());
    }
}
