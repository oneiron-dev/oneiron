// PORTED FROM crates/oneiron-server/src/models/worker_host/launch_manifest.rs @ fc850abbb26
//! The per-launch manifest: one record per launch binding the bytes verified before the worker was started (its code
//! bundle, its environment lock, its native binary, its weights' install record, its draft's identity, and the
//! model, template and tokenizer digests those bytes give) to one fresh launch nonce. The worker echoes the SHA-256
//! of the manifest's exact bytes beside its own epoch in every answer; an answer is tied to the manifest and the
//! epoch of the process that gave it, so a stale or foreign process never qualifies.
//!
//! Kept: the manifest's fields and their order (keys in name order, compact JSON), the nonce as 32 hex digits, the
//! hello's agreement with the launch. Not kept: the random nonce (an argument: 16 bytes the spine draws), the digest
//! of the bytes (the spine's hashing), the file written for the worker and the removal of older ones, the socket and
//! peer checks (the organ host starts and watches the process).

pub mod neon;

use serde::Serialize;
use serde_json::Value as JsonValue;

/// The schema the manifest is written in.
pub const LAUNCH_MANIFEST_SCHEMA: u64 = 1;

/// One launch's manifest, its keys in name order.
#[derive(Clone, Debug, Serialize)]
pub struct LaunchManifest<'a> {
    /// What the backend's identity names as its loaded weights.
    pub backend_model: Option<&'a str>,
    /// Kind-scoped code digest.
    pub bundle_sha256: &'a str,
    /// The stock draft's install record digest; `None` for a vault's own draft.
    pub draft_record_sha256: Option<&'a str>,
    /// The identity of the draft this launch loads, as every answer echoes it (old FIX 14976).
    pub draft_weights_digest: Option<&'a str>,
    pub env_freeze_sha256: Option<&'a str>,
    pub env_lock_sha256: Option<&'a str>,
    /// The worker's kind as the wire names it (`exl3`, `llama_cpp`, ...).
    pub kind: &'a str,
    /// 32 hex digits, new for every launch ([`launch_nonce_hex`]).
    pub launch_nonce: String,
    /// The llama runtime launch's own identity manifest digest.
    pub llama_identity_sha256: Option<&'a str>,
    pub model: &'a str,
    pub native_binary_sha256: Option<&'a str>,
    pub python_version: Option<&'a str>,
    /// The build digest the worker names as its `runtime`.
    pub runtime: &'a str,
    pub schema_version: u64,
    pub template_sha256: Option<&'a str>,
    pub tokenizer_sha256: Option<&'a str>,
    /// The install record's digest of the target's manifest.
    pub weights_record_sha256: &'a str,
    pub wire_model: &'a str,
    pub worker_id: &'a str,
}

/// The manifest's exact bytes, whose SHA-256 the worker echoes.
pub fn launch_manifest_bytes(manifest: &LaunchManifest<'_>) -> Vec<u8> {
    serde_json::to_vec(manifest).expect("plain launch manifest")
}

/// A launch nonce from 16 random bytes the caller drew: 32 lowercase hex digits.
pub fn launch_nonce_hex(random: [u8; 16]) -> String {
    random.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a launch's build is: the digest an EXL3 worker names as its `runtime` is the SHA-256 of these bytes.
#[derive(Clone, Debug, Serialize)]
pub struct BuildSection<'a> {
    pub bundle_sha256: &'a str,
    pub env_freeze_sha256: Option<&'a str>,
    pub env_lock_sha256: Option<&'a str>,
    pub python_version: Option<&'a str>,
}

/// The build section's compact JSON.
pub fn build_section_bytes(section: &BuildSection<'_>) -> Vec<u8> {
    serde_json::to_vec(section).expect("plain build section")
}

/// Whether a native worker's hello agrees with the launch: it names an epoch (the one expected, when one is), the
/// wire model, the launch manifest's digest, and the EXL3 kind.
pub fn hello_agrees(hello: &JsonValue, expected_epoch: Option<&str>, wire_model: &str, manifest_sha256: &str) -> bool {
    let epoch = hello.get("epoch").and_then(JsonValue::as_str);
    epoch.is_some()
        && expected_epoch.is_none_or(|expected| epoch == Some(expected))
        && hello.get("model").and_then(JsonValue::as_str) == Some(wire_model)
        && hello.get("launch_manifest").and_then(JsonValue::as_str) == Some(manifest_sha256)
        && hello.pointer("/worker/kind").and_then(JsonValue::as_str) == Some("exl3")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest(nonce: [u8; 16]) -> LaunchManifest<'static> {
        LaunchManifest {
            backend_model: None,
            bundle_sha256: "b",
            draft_record_sha256: None,
            draft_weights_digest: None,
            env_freeze_sha256: None,
            env_lock_sha256: None,
            kind: "exl3",
            launch_nonce: launch_nonce_hex(nonce),
            llama_identity_sha256: None,
            model: "m",
            native_binary_sha256: None,
            python_version: None,
            runtime: "r",
            schema_version: LAUNCH_MANIFEST_SCHEMA,
            template_sha256: None,
            tokenizer_sha256: None,
            weights_record_sha256: "w",
            wire_model: "wm",
            worker_id: "worker-1",
        }
    }

    #[test]
    fn the_manifest_is_compact_json_in_name_order_and_each_launch_differs_by_its_nonce() {
        let bytes = launch_manifest_bytes(&manifest([0xab; 16]));
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.starts_with("{\"backend_model\":null,\"bundle_sha256\":\"b\""));
        assert!(text.contains(&format!("\"launch_nonce\":\"{}\"", "ab".repeat(16))));
        assert_ne!(bytes, launch_manifest_bytes(&manifest([0xac; 16])));
        assert_eq!(launch_nonce_hex([0; 16]).len(), 32);
    }

    #[test]
    fn a_stale_or_foreign_process_does_not_qualify() {
        let hello = json!({"epoch": "e1", "model": "wm", "launch_manifest": "d1", "worker": {"kind": "exl3"}});
        assert!(hello_agrees(&hello, Some("e1"), "wm", "d1"));
        assert!(hello_agrees(&hello, None, "wm", "d1"));
        assert!(!hello_agrees(&hello, Some("e2"), "wm", "d1"), "another epoch");
        assert!(!hello_agrees(&hello, None, "wm", "d2"), "another launch's manifest");
        assert!(!hello_agrees(&hello, None, "other", "d1"), "another model");
        let no_epoch = json!({"model": "wm", "launch_manifest": "d1", "worker": {"kind": "exl3"}});
        assert!(!hello_agrees(&no_epoch, None, "wm", "d1"));
        let llama = json!({"epoch": "e1", "model": "wm", "launch_manifest": "d1", "worker": {"kind": "llama_cpp"}});
        assert!(!hello_agrees(&llama, None, "wm", "d1"));
    }
}
