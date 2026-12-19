//! A socket offer is part of the canonical entry only when explicitly supplied.

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, Transport, words};
use core_pack_api::outside::socket::SocketTerms;
use core_pack_api::rows::form;
use std::collections::{BTreeMap, BTreeSet};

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

#[test]
fn socket_terms_round_trip_with_the_http_fallback() {
    let value = entry(Some(Value::Map(fields())));
    let endpoint = Endpoint::parse(&value).unwrap();
    assert_eq!(endpoint.transport, Transport::Sse);
    assert_eq!(
        endpoint.socket,
        Some(SocketTerms {
            rotate_ms: 10,
            lifetime_ms: 20,
            max_active: 2,
            stream_lanes: false,
        })
    );
    assert_eq!(endpoint.value(), value);
    assert_eq!(Endpoint::parse(&endpoint.value()).unwrap(), endpoint);
}

#[test]
fn no_socket_keeps_the_legacy_entry_and_digest() {
    let legacy = entry(None);
    let stored = form::encode(&legacy).unwrap();
    let digest = form::pin_of_stored(Purpose::new("pack.named_endpoint"), &stored);
    let endpoint = Endpoint::parse(&legacy).unwrap();
    assert_eq!(endpoint.socket, None);
    assert!(!endpoint.value().as_map().unwrap().contains_key("socket"));
    assert_eq!(endpoint.value(), legacy);
    assert_eq!(endpoint.digest, digest);
}

#[test]
fn every_socket_field_changes_the_entry_digest() {
    let plain = Endpoint::parse(&entry(None)).unwrap();
    let offered = Endpoint::parse(&entry(Some(Value::Map(fields())))).unwrap();
    assert_ne!(plain.digest, offered.digest);
    let mut digests = BTreeSet::from([plain.digest, offered.digest]);
    for (key, replacement) in [
        ("rotate_ms", Value::Int(1)),
        ("lifetime_ms", Value::Int(u32::MAX.into())),
        ("max_active", Value::Int(u32::MAX.into())),
        ("stream_lanes", Value::Bool(true)),
    ] {
        let mut socket = fields();
        socket.insert(key.into(), replacement);
        let value = entry(Some(Value::Map(socket)));
        let changed = Endpoint::parse(&value).unwrap();
        assert_eq!(changed.value(), value);
        assert!(digests.insert(changed.digest), "changing {key} alone");
    }
}

fn refused(socket: Value) {
    let refusal = Endpoint::parse(&entry(Some(socket))).unwrap_err();
    assert_eq!(refusal.word, words::SHAPE);
}

#[test]
fn socket_requires_exactly_the_four_typed_fields() {
    refused(Value::Absent);
    refused(Value::List(Vec::new()));
    refused(Value::Bool(true));
    for key in fields().keys() {
        let mut map = fields();
        map.remove(key);
        refused(Value::Map(map.clone()));
        map.insert(key.clone(), Value::Text("1".into()));
        refused(Value::Map(map));
    }
    let mut map = fields();
    map.insert("extra".into(), Value::Bool(false));
    refused(Value::Map(map));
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
