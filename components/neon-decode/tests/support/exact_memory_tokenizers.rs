// SPDX-License-Identifier: Apache-2.0
//! Small self-made `tokenizer.json` documents for the exact-memory tests: a byte-level BPE in the Qwen form
//! (the Qwen3.5 split pattern, ByteLevel, NFC) with the added tokens `<tool_call>`, `</tool_call>` and
//! `<think>` (not special) and `<|endoftext|>` (special); a Metaspace BPE; and a document with two added
//! tokens of the same content.
#![allow(dead_code)]
use serde_json::{json, Map, Value};

/// The GPT-2 byte-level character of a byte.
pub fn byte_char(b: u8) -> char {
    let printable = |x: u32| (33..=126).contains(&x) || (161..=172).contains(&x) || (174..=255).contains(&x);
    if printable(u32::from(b)) {
        return char::from_u32(u32::from(b)).unwrap();
    }
    let rank = (0..u32::from(b)).filter(|&x| !printable(x)).count() as u32;
    char::from_u32(256 + rank).unwrap()
}

/// The byte-level piece of some bytes.
pub fn piece(bytes: &[u8]) -> String { bytes.iter().map(|&b| byte_char(b)).collect() }

/// Ids of the byte-level fixture: byte `b` is id `b`; merged tokens follow from 256; added tokens after them.
pub struct ByteLevelFixture {
    pub json: Value,
    pub tool_call: u32,
    pub tool_call_end: u32,
    pub think: u32,
    pub end_of_text: u32,
    /// (bytes, id) of every merged token.
    pub merged: Vec<(Vec<u8>, u32)>,
}

/// Words merged into one token each, every prefix a token too (merge ranks in this order). The last chain is a
/// token across a character boundary: the last byte of 日 and all of 本 (byte-level vocabularies hold such).
pub const MERGED_WORDS: [&[u8]; 9] = [
    b"<t", b"ool", b"_call", b"payload", b"name",
    "日本語".as_bytes(), "本".as_bytes(), "暗号鍵".as_bytes(), &[0xA5, 0xE6, 0x9C, 0xAC],
];

pub const QWEN35_SPLIT: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?[\p{L}\p{M}]+|\p{N}| ?[^\s\p{L}\p{M}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";

pub fn byte_level() -> ByteLevelFixture {
    let mut vocab = Map::new();
    for b in 0..=255u8 {
        vocab.insert(piece(&[b]), json!(b));
    }
    let mut merges: Vec<Value> = Vec::new();
    let mut merged = Vec::new();
    let mut next = 256u32;
    for word in MERGED_WORDS {
        for k in 2..=word.len() {
            let token = piece(&word[..k]);
            if vocab.contains_key(&token) {
                continue;
            }
            merges.push(json!([piece(&word[..k - 1]), piece(&word[k - 1..k])]));
            vocab.insert(token, json!(next));
            merged.push((word[..k].to_vec(), next));
            next += 1;
        }
    }
    let (tool_call, tool_call_end, think, end_of_text) = (next, next + 1, next + 2, next + 3);
    let added = |id: u32, content: &str, special: bool| json!({"id": id, "content": content, "single_word": false,
        "lstrip": false, "rstrip": false, "normalized": false, "special": special});
    let json = json!({
        "version": "1.0",
        "added_tokens": [
            added(tool_call, "<tool_call>", false), added(tool_call_end, "</tool_call>", false),
            added(think, "<think>", false), added(end_of_text, "<|endoftext|>", true),
        ],
        "normalizer": {"type": "NFC"},
        "pre_tokenizer": {"type": "Sequence", "pretokenizers": [
            {"type": "Split", "pattern": {"Regex": QWEN35_SPLIT}, "behavior": "Isolated", "invert": false},
            {"type": "ByteLevel", "add_prefix_space": false, "trim_offsets": false, "use_regex": false},
        ]},
        "post_processor": null,
        "decoder": {"type": "ByteLevel", "add_prefix_space": false, "trim_offsets": false, "use_regex": false},
        "model": {"type": "BPE", "dropout": null, "unk_token": null, "continuing_subword_prefix": "",
                  "end_of_word_suffix": "", "fuse_unk": false, "byte_fallback": false, "ignore_merges": false,
                  "vocab": vocab, "merges": merges},
    });
    ByteLevelFixture { json, tool_call, tool_call_end, think, end_of_text, merged }
}

/// A Metaspace BPE (SentencePiece form, `prepend_scheme: "always"`), no byte fallback.
pub fn metaspace() -> Value {
    let mut vocab = Map::new();
    let mut id = 0u32;
    for c in "\u{2581}abcdehlorwkqu".chars() {
        vocab.insert(c.to_string(), json!(id));
        id += 1;
    }
    let mut merges = Vec::new();
    for word in ["\u{2581}hello", "\u{2581}world", "\u{2581}a", "\u{2581}b", "hello"] {
        let chars: Vec<char> = word.chars().collect();
        for k in 2..=chars.len() {
            let token: String = chars[..k].iter().collect();
            if vocab.contains_key(&token) {
                continue;
            }
            merges.push(json!([chars[..k - 1].iter().collect::<String>(), chars[k - 1].to_string()]));
            vocab.insert(token, json!(id));
            id += 1;
        }
    }
    json!({
        "version": "1.0",
        "added_tokens": [{"id": id, "content": "<unk>", "single_word": false, "lstrip": false, "rstrip": false,
                          "normalized": false, "special": true}],
        "normalizer": null,
        "pre_tokenizer": {"type": "Metaspace", "replacement": "\u{2581}", "prepend_scheme": "always", "split": true},
        "decoder": {"type": "Metaspace", "replacement": "\u{2581}", "prepend_scheme": "always", "split": true},
        "model": {"type": "BPE", "dropout": null, "unk_token": null, "fuse_unk": false, "byte_fallback": false,
                  "ignore_merges": false, "vocab": vocab, "merges": merges},
    })
}

/// The byte-level fixture with two more added tokens of one content, `<x>`, at ids `first` and `first + 1`.
pub fn duplicate_added() -> (Value, u32) {
    let f = byte_level();
    let mut json = f.json;
    let first = f.end_of_text + 1;
    for id in [first, first + 1] {
        json["added_tokens"].as_array_mut().unwrap().push(json!({"id": id, "content": "<x>", "special": false}));
    }
    (json, first)
}
