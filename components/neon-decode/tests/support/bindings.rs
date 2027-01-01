// SPDX-License-Identifier: Apache-2.0
//! One refusal matrix for direct binding loads and both worker input encodings.
use serde_json::{json, Value};

pub const MODE: &str = "csm8_cursor_mix_v2_text";

pub fn word(scope: u64) -> String {
    format!("{scope:016x}")
}

pub fn binding(vault: &str, scopes: &[u64], params: Value) -> Value {
    json!({"vault":vault, "scopes":scopes.iter().copied().map(word).collect::<Vec<_>>(),
           "exact_memory":{"mode":MODE,"params":params}})
}

pub fn check_refusals(refuse: impl Fn(Value) -> Value) {
    let grant = binding("moon", &[10], json!({}));
    let replace = |field: &str, value| {
        let mut request = grant.clone();
        request[field] = value;
        request
    };
    let check = |request, code: &str, key: Option<&str>| {
        let reply = refuse(request);
        assert_eq!(reply["code"], code, "{reply}");
        if let Some(key) = key {
            assert_eq!(reply["key"], key, "{reply}");
        }
    };
    for key in ["vault", "scopes", "exact_memory"] {
        let mut missing = grant.clone();
        missing.as_object_mut().unwrap().remove(key);
        if key == "exact_memory" {
            check(missing, "unsupported_mode", Some("mode"));
        } else {
            check(missing, "invalid_request", None);
        }
    }
    for mode in [Value::Null, json!({}), json!({"mode":"csm8_cursor_mix_v1_text"})] {
        check(replace("exact_memory", mode), "unsupported_mode", Some("mode"));
    }
    check(replace("ngram_copy", json!({"enabled":true})), "unsupported_mode", Some("ngram_copy"));
    check(replace("scope_ids", json!([word(10)])), "invalid_request", Some("scope_ids"));
    check(
        replace("exact_memory", json!({"mode":MODE,"rule_version":2})),
        "invalid_request",
        Some("rule_version"),
    );
    for key in ["scope_ids", "scopes", "agreement", "agreement_floor", "bogus"] {
        for value in [json!(1), json!([word(10)])] {
            check(binding("moon", &[10, 20], json!({(key):value})), "unknown_param", Some(key));
        }
    }
    for (key, bad) in [("min_len_bytes", json!(2)), ("min_len_bytes", json!(3)), ("policy", json!("oldest"))]
    {
        check(binding("moon", &[10], json!({(key):bad})), "invalid_input", Some(key));
    }
    for bad in
        [json!([]), json!(["000000000000000A"]), json!([10]), json!(["0a"]), json!([word(10), word(10)])]
    {
        check(replace("scopes", bad), "invalid_input", None);
    }
    for bad in [json!(-1), json!("7")] {
        check(replace("generation", bad), "invalid_input", Some("generation"));
    }
    check(replace("vault", json!("")), "invalid_request", None);
    check(json!([1]), "invalid_request", None);
}
