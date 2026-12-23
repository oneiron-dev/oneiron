// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "qwen35")]
use neon_decode::{backend::DecodeBackend, frame::split_chat_request, ids_sha256, qwen35::Qwen35, sha256};
use serde_json::{json, Value};
use std::{env, fs::File};

#[test]
#[ignore = "requires NEON_QWEN35_GGUF from the pinned S7 fetch"]
fn real_gguf_prompt_gate() {
    let path = env::var_os("NEON_QWEN35_GGUF").unwrap();
    let file = File::open(path).unwrap();
    let seal: Value = serde_json::from_str(include_str!("../s7/v1/G/MODEL.json")).unwrap();
    assert_eq!(seal["bytes"], file.metadata().unwrap().len());
    let (device, prompt) = Qwen35::load(file).unwrap();
    assert_eq!(device.model_digest(), format!("sha256:{}", seal["sha256"].as_str().unwrap()));
    let raw = include_bytes!("../s7/v1/G/manifest.json");
    assert_eq!(sha256(raw), "6b5c835f3a0886821549f5d1d44a3c18838a3a96b25da0e7d747ca651e04d55c");
    let suite: Value = serde_json::from_slice(raw).unwrap();
    assert_eq!(suite["stop"]["stop_token_ids"], json!(device.stop_ids()));
    let hp = device.hparams();
    assert_eq!((hp.layers, hp.interval, hp.vocab), (32, 4, 248320));
    assert_eq!((0..hp.layers).filter(|&i| hp.recurrent(i)).count(), 24);
    assert_eq!((hp.rope_dim, hp.sections), (64, [11, 11, 10, 0]));
    assert_eq!(prompt.template_id, format!("mini:{}:{}",
        suite["runtime"]["template_sha256"].as_str().unwrap(), sha256(b"")));
    assert_eq!(prompt.tokenizer_id, format!("lean:{}",
        suite["runtime"]["tokenizer_sha256"].as_str().unwrap()));
    let cases = suite["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 20);
    for c in cases {
        let wire = c["request_wire"].as_str().unwrap();
        assert_eq!(c["request_wire_sha256"], sha256(wire.as_bytes()));
        let (chat, params) = split_chat_request(&serde_json::from_str(wire).unwrap());
        let (_, ids) = prompt.prepare(&chat, &params, true).unwrap();
        assert_eq!(c["rendered_token_count"], ids.len(), "{}", c["id"]);
        assert_eq!(c["prompt_ids_sha256"], ids_sha256(&ids), "{}", c["id"]);
        println!("{} {} {}", c["id"], ids.len(), ids_sha256(&ids));
    }
}
