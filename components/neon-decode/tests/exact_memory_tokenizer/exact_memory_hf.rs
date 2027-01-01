// SPDX-License-Identifier: Apache-2.0
//! The hf oracle must match lean on every token. Unsupported decoders refuse the mode.
#[path = "../support/private_dir.rs"]
mod private_dir;
use super::{env_path, prompt, tokenizers};
use neon_decode::exact_memory::{Vocab, UNSUPPORTED_MODE};

fn same_tables(a: &Vocab, b: &Vocab) {
    assert_eq!(a.len(), b.len());
    assert_eq!(a.emptied_ids(), b.emptied_ids());
    assert_eq!(a.inexact_ids(), b.inexact_ids());
    for id in 0..a.len() as u32 {
        assert_eq!((a.kind(id), a.token_bytes(id)), (b.kind(id), b.token_bytes(id)), "token {id}");
    }
}

pub(super) fn hf_and_lean_give_the_same_table() {
    let dir = private_dir::Dir::new();
    let save = |name: &str, mut json: serde_json::Value| {
        json["truncation"] = serde_json::Value::Null;
        json["padding"] = serde_json::Value::Null;
        let path = dir.0.join(name);
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        path
    };
    let path = save("byte_level.json", tokenizers::byte_level().json);
    let meta_path = save("metaspace.json", tokenizers::metaspace());
    let hf = Vocab::from_prompt(&prompt("hf", &path)).unwrap();
    let lean = Vocab::from_prompt(&prompt("lean", &path)).unwrap();
    same_tables(&hf, &lean);
    assert_eq!(hf.emptied_ids().len(), 4);
    let e = Vocab::from_prompt(&prompt("hf", &meta_path)).unwrap_err();
    assert_eq!(e.code(), UNSUPPORTED_MODE);
    assert!(Vocab::from_prompt(&prompt("lean", &meta_path)).is_ok());
}

pub(super) fn hf_and_lean_give_the_same_table_on_qwen35() {
    let path = env_path("NEON_QWEN35_TOKENIZER").unwrap();
    let hf = Vocab::from_prompt(&prompt("hf", &path)).unwrap();
    let lean = Vocab::from_prompt(&prompt("lean", &path)).unwrap();
    same_tables(&hf, &lean);
    assert_eq!((hf.len(), hf.emptied_ids().len()), (248_070, 26));
}
