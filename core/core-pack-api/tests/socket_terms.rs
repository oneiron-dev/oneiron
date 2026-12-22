//! A socket offer is part of the canonical entry only when explicitly supplied.

use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, words};
use std::collections::BTreeMap;

fn entry(socket: Option<Value>) -> Value {
    let mut map = BTreeMap::from([
        ("url".into(), Value::Text("https://box.example/v1".into())),
        ("transport".into(), Value::Text("sse".into())),
    ]);
    if let Some(value) = socket {
        map.insert("socket".into(), value);
    }
    Value::Map(map)
}

fn fields() -> BTreeMap<String, Value> {
    BTreeMap::from([
        ("rotate_ms".into(), Value::Int(10)),
        ("lifetime_ms".into(), Value::Int(20)),
        ("max_active".into(), Value::Int(2)),
        ("stream_lanes".into(), Value::Bool(false)),
    ])
}

fn refused(socket: Value) {
    let refusal = Endpoint::parse(&entry(Some(socket))).unwrap_err();
    assert_eq!(refusal.word, words::SHAPE);
}

#[test]
fn numbers_are_positive_u32_and_rotation_precedes_expiry() {
    for key in ["rotate_ms", "lifetime_ms", "max_active"] {
        for n in [-1, 0, i64::from(u32::MAX) + 1] {
            let mut map = fields();
            map.insert(key.into(), Value::Int(n));
            refused(Value::Map(map));
        }
    }
    for rotate in [20, 21] {
        let mut map = fields();
        map.insert("rotate_ms".into(), Value::Int(rotate));
        refused(Value::Map(map));
    }
}
