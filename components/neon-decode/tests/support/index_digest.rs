// SPDX-License-Identifier: Apache-2.0
//! Independent wire oracle for the canonical digest of a file list.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn staged(scope: u64, base: u64, kind: &str, bytes: &[u8]) -> Value {
    json!({"scope":format!("{scope:016x}"),"base":format!("{base:016x}"),
           "kind":kind,"bytes":bytes.len(),"sha256":sha(bytes)})
}

pub fn digest_of(files: &[Value]) -> String {
    let mut sorted: Vec<(u64, u64, u8, u64, Vec<u8>)> = files
        .iter()
        .map(|file| {
            let kind = match file["kind"].as_str().unwrap() {
                "segment" => 1,
                "text" => 2,
                "tail" => 3,
                other => panic!("{other}"),
            };
            let hex = file["sha256"].as_str().unwrap();
            let raw = (0..32).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
            (
                u64::from_str_radix(file["scope"].as_str().unwrap(), 16).unwrap(),
                u64::from_str_radix(file["base"].as_str().unwrap(), 16).unwrap(),
                kind,
                file["bytes"].as_u64().unwrap(),
                raw,
            )
        })
        .collect();
    sorted.sort_by_key(|file| (file.0, file.1, file.2));
    let mut input = Vec::new();
    input.extend_from_slice(b"oneiron.index.attach.v1\0");
    input.extend_from_slice(&(files.len() as u64).to_le_bytes());
    for (scope, base, kind, bytes, raw) in sorted {
        input.extend_from_slice(&scope.to_le_bytes());
        input.extend_from_slice(&base.to_le_bytes());
        input.extend_from_slice(&[kind]);
        input.extend_from_slice(&bytes.to_le_bytes());
        input.extend_from_slice(&raw);
    }
    assert_eq!(input.len(), 32 + 57 * files.len());
    sha(&input)
}

pub fn attach_body(vault: &str, generation: u64, activate: bool, files: &[Value]) -> Value {
    json!({"vault": vault, "generation": generation, "activate": activate, "format": "onix0001_v2",
           "index_digest": digest_of(files), "files": files})
}
