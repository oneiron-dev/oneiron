// SPDX-License-Identifier: Apache-2.0
//! The token-bytes table through the `hf` oracle codec against the lean one, on the self-made byte-level
//! fixture and, when `NEON_QWEN35_TOKENIZER` is set, on the real Qwen3.5 tokenizer: every entry, every kind,
//! the emptied ids. A decoder the hf path cannot cut per token (Metaspace) refuses the mode by name.
#![cfg(all(feature = "hf", feature = "lean"))]
#[path = "support/exact_memory_tokenizers.rs"]
mod tokenizers;

use neon_decode::exact_memory::{Vocab, UNSUPPORTED_MODE};
use neon_decode::prompt::{Config, Prompt};
use std::{fs, os::unix::fs::DirBuilderExt, path::Path};

fn prompt(codec: &str, path: &Path) -> Prompt {
    let config: Config = serde_json::from_value(serde_json::json!({"tokenizer": codec, "tokenizer_file": path}))
        .unwrap();
    Prompt::load(&config).unwrap()
}

fn same_tables(a: &Vocab, b: &Vocab) {
    assert_eq!(a.len(), b.len());
    assert_eq!(a.emptied_ids(), b.emptied_ids());
    assert_eq!(a.inexact_ids(), b.inexact_ids());
    for id in 0..a.len() as u32 {
        assert_eq!((a.kind(id), a.token_bytes(id)), (b.kind(id), b.token_bytes(id)), "token {id}");
    }
}

#[test]
fn hf_and_lean_give_the_same_table() {
    let dir = std::env::temp_dir().join(format!("em-hf-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let mut json = tokenizers::byte_level().json;
    json["truncation"] = serde_json::Value::Null;
    json["padding"] = serde_json::Value::Null;
    let path = dir.join("byte_level.json");
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    let mut meta = tokenizers::metaspace();
    meta["truncation"] = serde_json::Value::Null;
    meta["padding"] = serde_json::Value::Null;
    let meta_path = dir.join("metaspace.json");
    fs::write(&meta_path, serde_json::to_vec(&meta).unwrap()).unwrap();
    let hf = Vocab::from_prompt(&prompt("hf", &path)).unwrap();
    let lean = Vocab::from_prompt(&prompt("lean", &path)).unwrap();
    same_tables(&hf, &lean);
    assert_eq!(hf.emptied_ids().len(), 4);
    let e = Vocab::from_prompt(&prompt("hf", &meta_path)).unwrap_err();
    assert_eq!(e.code(), UNSUPPORTED_MODE);
    assert!(Vocab::from_prompt(&prompt("lean", &meta_path)).is_ok());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "requires NEON_QWEN35_TOKENIZER (the Qwen3.5 tokenizer.json)"]
fn hf_and_lean_give_the_same_table_on_qwen35() {
    let path = std::path::PathBuf::from(std::env::var_os("NEON_QWEN35_TOKENIZER").unwrap());
    let hf = Vocab::from_prompt(&prompt("hf", &path)).unwrap();
    let lean = Vocab::from_prompt(&prompt("lean", &path)).unwrap();
    same_tables(&hf, &lean);
    assert_eq!((hf.len(), hf.emptied_ids().len()), (248_070, 26));
}
