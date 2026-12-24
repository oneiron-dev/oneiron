// SPDX-License-Identifier: Apache-2.0
//! B3 for a GGUF model (answer 29 N3 b): every token of type 3 (CONTROL) or 4 (USER_DEFINED) has an empty
//! entry; every other token keeps its byte-level bytes. For a GGUF-only load the added-token array is the set
//! of type-3 and type-4 tokens. Checked on the tiny synthetic Qwen3.5 GGUF, through `Vocab::from_gguf` and
//! through `Prompt` as `Qwen35::load` makes it.
#![cfg(feature = "qwen35")]
#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

use neon_decode::exact_memory::{map_tail, EntryKind, MapPath, Vocab};
use neon_decode_qwen35_gguf::Model;
use std::{fs, os::unix::fs::DirBuilderExt};

#[test]
fn gguf_control_and_user_defined_tokens_are_emptied() {
    let data = tiny::tiny();
    let mut model = Model::parse(&data).unwrap();
    assert_eq!(&model.token_types[..5], &[3, 3, 3, 3, 6]);
    // One byte token made USER_DEFINED (4), one NORMAL (1), one UNUSED (5).
    model.token_types[tiny::byte_id(b'Q') as usize] = 4;
    model.token_types[tiny::byte_id(b'R') as usize] = 1;
    model.token_types[tiny::byte_id(b'S') as usize] = 5;
    let vocab = Vocab::from_gguf(&model).unwrap();
    assert_eq!(vocab.len(), tiny::VOCAB);
    assert_eq!(vocab.emptied_ids(), &[0, 1, 2, 3, tiny::byte_id(b'Q')]);
    for id in [0, 1, 2, 3, tiny::byte_id(b'Q')] {
        assert_eq!(vocab.kind(id), EntryKind::Emptied);
        assert!(vocab.token_bytes(id).is_empty());
    }
    assert_eq!(vocab.token_bytes(tiny::byte_id(b'R')), b"R");
    assert_eq!(vocab.token_bytes(tiny::byte_id(b'S')), b"S");
    assert_eq!(vocab.token_bytes(tiny::byte_id(0xFF)), &[0xFF]);
    assert_eq!(vocab.token_bytes(tiny::byte_id(b' ')), b" ");
    assert!(vocab.inexact_ids().is_empty());
    // A stored "<|im_end|>" is spelled with byte tokens, never the control token.
    let tok_free = vocab.longest_prefix_token(b"<|im_end|>\n");
    assert_eq!(tok_free, Some(tiny::byte_id(b'<')));
    assert_eq!(vocab.longest_prefix_token(b"Q"), None, "the user-defined token is not in the trie");
}

#[test]
fn gguf_prompt_gives_the_same_table() {
    let dir = std::env::temp_dir().join(format!("em-gguf-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let path = dir.join("tiny.gguf");
    fs::write(&path, tiny::tiny()).unwrap();
    let (_, prompt) = neon_decode::qwen35::Qwen35::load(fs::File::open(&path).unwrap()).unwrap();
    let _ = fs::remove_dir_all(&dir);
    let vocab = Vocab::from_prompt(&prompt).unwrap();
    assert_eq!(vocab.emptied_ids(), &[0, 1, 2, 3]);
    assert_eq!(vocab.len(), tiny::VOCAB);
    for b in 0..=255u8 {
        assert_eq!(vocab.token_bytes(tiny::byte_id(b)), &[b]);
    }
    // Step A through the prompt's own encoder: "<|im_start|>" encodes to the control token, which is dropped.
    assert_eq!(prompt.encode_text("<|im_start|>").unwrap(), [tiny::IM_START_ID]);
    assert_eq!(map_tail(b"<|im_start|>user", &vocab, &prompt).unwrap(),
               Some((tiny::byte_id(b'<'), MapPath::Trie)));
    assert_eq!(map_tail(b"hello", &vocab, &prompt).unwrap(), Some((tiny::byte_id(b'h'), MapPath::Canonical)));
}
