// PORTED FROM crates/oneiron-server/src/models/llama_identity.rs (lines 1-23 the rules, 36-121 the header and the
// execution settings, 283-322 the canonical form, 395-408 the check) and crates/oneiron-model/src/llm/
// backend_identity.rs (lines 1-55, the one alias parser) @ fc850abbb26
//! WHICH LAUNCH ANSWERED. A llama runtime started by the organ runs under exactly one alias,
//! `oneiron-llama/<epoch>/<manifest digest>`: 32 lowercase hex digits of the launch's epoch, then the SHA-256 of its
//! identity manifest's exact bytes. The answer's own `model` names it; this is the one parser (no second split or hex
//! check anywhere). An alias names no model: on a route it stands for the route's configured wire id. A manifest is
//! kept only when the digest of its exact bytes is the alias's, and it names schema 1, the llama backend, the alias's
//! epoch and the route's wire id; one that does not check leaves its digests unknown and never makes the answer
//! another model's. A call's execution mode is the canonical form of the settings the engine SENT on that call (FIX
//! 8329), never the launch's configuration.
//! Not kept: the resolver's process-wide map and its spawned GET (the organ host's channel), the SHA-256 itself (the
//! spine hands in the digest of the held bytes, and fingerprints the execution settings' bytes under
//! [`EXECUTION_MODE_DOMAIN`]).

use crate::runtime_probe::RuntimeIdentity;
use serde::Deserialize;
use serde_json::{Map as JsonMap, Value as JsonValue};

/// The namespace every launch alias opens with.
pub const LLAMA_ALIAS_PREFIX: &str = "oneiron-llama/";
/// The manifest schema this reader knows.
pub const SCHEMA_VERSION: u64 = 1;
/// The backend a llama manifest names.
pub const BACKEND: &str = "llama_cpp";
/// The domain a call's execution mode is fingerprinted under (the old SHA-256's domain, kept for its bytes).
pub const EXECUTION_MODE_DOMAIN: &[u8] = b"oneiron.llama.execution_mode.v1\0";

/// The request keys that set how one call runs (FIX 8329): the chat template's arguments, reasoning, the sampler
/// chain, the constraints on what it may sample and its seed, and its own prompt-cache options.
pub const EXECUTION_SETTING_KEYS: &[&str] = &[
    "chat_template_kwargs", "reasoning_format", "reasoning_budget", "reasoning_effort", "thinking_forced_open",
    "temperature", "dynatemp_range", "dynatemp_exponent", "top_k", "top_p", "min_p", "typical_p", "top_n_sigma",
    "xtc_probability", "xtc_threshold", "repeat_last_n", "repeat_penalty", "presence_penalty", "frequency_penalty",
    "dry_multiplier", "dry_base", "dry_allowed_length", "dry_penalty_last_n", "dry_sequence_breakers", "mirostat",
    "mirostat_tau", "mirostat_eta", "samplers", "logit_bias", "ignore_eos", "grammar", "json_schema",
    "response_format", "seed", "cache_prompt", "n_cache_reuse",
];

/// A launch alias, read: the launch's epoch and the digest of its identity manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlamaAlias {
    pub epoch: String,
    pub manifest: String,
}

fn lower_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `value` read as a launch alias: exactly the prefix, 32 lowercase hex digits, `/`, 64 lowercase hex digits. No
/// trailing slash, suffix, whitespace or extra segment. `None` for anything else: some other model's name.
pub fn parse_llama_alias(value: &str) -> Option<LlamaAlias> {
    let (epoch, manifest) = value.strip_prefix(LLAMA_ALIAS_PREFIX)?.split_once('/')?;
    (lower_hex(epoch, 32) && lower_hex(manifest, 64)).then(|| LlamaAlias { epoch: epoch.to_string(), manifest: manifest.to_string() })
}

/// The wire id a reply's `returned` model stands for on a route whose configured target is `configured_target`.
pub fn returned_model_wire_id<'a>(returned: &'a str, configured_target: &'a str) -> &'a str {
    if parse_llama_alias(returned).is_some() { configured_target } else { returned }
}

/// The identity an answer of this launch shows (old `for_chat` and `for_native`, lines 245-272): the launch's
/// pinned identity under the alias's epoch. A native answer, a prompt the host rendered, carries NO template: the
/// chat template never ran on it, so a chat judgement that requires one never takes it as ready.
pub fn answer_identity(launch: &RuntimeIdentity, alias: &LlamaAlias, native: bool) -> RuntimeIdentity {
    let template = if native { None } else { launch.template.clone() };
    RuntimeIdentity { template, backend_epoch: Some(alias.epoch.clone()), ..launch.clone() }
}

#[derive(Deserialize)]
struct LlamaHeader {
    schema_version: u64,
    backend: String,
    backend_epoch: String,
    configured_wire_id: String,
}

/// Whether a manifest's exact bytes (whose SHA-256 the spine computed as `held_sha256_hex`) are the alias's and
/// name schema 1, the llama backend, the alias's epoch and `wire`.
pub fn manifest_header_checks(bytes: &[u8], held_sha256_hex: &str, alias: &LlamaAlias, wire: &str) -> bool {
    if held_sha256_hex != alias.manifest {
        return false;
    }
    let Ok(header) = serde_json::from_slice::<LlamaHeader>(bytes) else { return false };
    header.schema_version == SCHEMA_VERSION && header.backend == BACKEND && header.backend_epoch == alias.epoch && header.configured_wire_id == wire
}

/// The bytes of a call's execution mode: the execution settings it SENT (nulls left out), keys sorted at every
/// depth. Equal settings give equal bytes whatever order they were sent in. `None` only for a body with no form.
pub fn execution_settings_bytes(sent: &JsonValue) -> Option<Vec<u8>> {
    let mut keys = EXECUTION_SETTING_KEYS.to_vec();
    keys.sort_unstable();
    let settings: JsonMap<String, JsonValue> = keys
        .into_iter()
        .filter_map(|key| {
            let value = sent.get(key).filter(|value| !value.is_null())?;
            Some((key.to_owned(), canonical(value)))
        })
        .collect();
    serde_json::to_vec(&settings).ok()
}

fn canonical(value: &JsonValue) -> JsonValue {
    match value {
        JsonValue::Array(values) => JsonValue::Array(values.iter().map(canonical).collect()),
        JsonValue::Object(entries) => {
            let mut keys: Vec<&String> = entries.keys().collect();
            keys.sort_unstable();
            JsonValue::Object(keys.into_iter().map(|key| (key.clone(), canonical(&entries[key]))).collect())
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    const EPOCH: &str = "0123456789abcdef0123456789abcdef";
    const MANIFEST_DIGEST: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    fn alias() -> String {
        format!("{LLAMA_ALIAS_PREFIX}{EPOCH}/{MANIFEST_DIGEST}")
    }

    #[test]
    fn a_native_answer_carries_no_template_so_it_never_claims_the_chat_template_ran() {
        use crate::runtime_probe::{Observed, Readiness, RuntimeIdentity, judge_chat};
        let launch = RuntimeIdentity { model: Some("a".repeat(64)), runtime: Some("b".repeat(64)), template: Some("c".repeat(64)), ..Default::default() };
        let alias = parse_llama_alias(&alias()).unwrap();
        let chat = answer_identity(&launch, &alias, false);
        assert_eq!((chat.template.as_ref(), chat.backend_epoch.as_deref()), (launch.template.as_ref(), Some(EPOCH)));
        let native = answer_identity(&launch, &alias, true);
        assert_eq!(native.template, None);
        assert_eq!(RuntimeIdentity { template: launch.template.clone(), ..native.clone() }, chat);
        assert_ne!(judge_chat(&Observed { identity: native, artifacts_verified: true }, &launch, None), Readiness::Ready);
    }

    #[test]
    fn the_one_parser_reads_an_alias_and_nothing_else() {
        assert_eq!(parse_llama_alias(&alias()), Some(LlamaAlias { epoch: EPOCH.into(), manifest: MANIFEST_DIGEST.into() }));
        for other in [format!("{}/", alias()), format!("{} ", alias()), alias().to_uppercase(), format!("{}/x", alias()), "qwen3-8b".into(), format!("{LLAMA_ALIAS_PREFIX}{EPOCH}")] {
            assert_eq!(parse_llama_alias(&other), None, "{other}");
        }
        assert_eq!(returned_model_wire_id(&alias(), "example-model"), "example-model");
        assert_eq!(returned_model_wire_id("other-model", "example-model"), "other-model");
    }

    #[test]
    fn a_manifest_is_kept_only_when_its_digest_and_header_are_the_alias_and_routes() {
        let a = parse_llama_alias(&alias()).unwrap();
        let bytes = serde_json::to_vec(&json!({"schema_version": 1, "backend": "llama_cpp", "backend_epoch": EPOCH, "configured_wire_id": "example-model", "identity": {}})).unwrap();
        assert!(manifest_header_checks(&bytes, MANIFEST_DIGEST, &a, "example-model"));
        assert!(!manifest_header_checks(&bytes, &"0".repeat(64), &a, "example-model"), "another digest");
        assert!(!manifest_header_checks(&bytes, MANIFEST_DIGEST, &a, "another-model"), "another wire id");
        let other_epoch = serde_json::to_vec(&json!({"schema_version": 1, "backend": "llama_cpp", "backend_epoch": "f".repeat(32), "configured_wire_id": "example-model"})).unwrap();
        assert!(!manifest_header_checks(&other_epoch, MANIFEST_DIGEST, &a, "example-model"));
        let schema_two = serde_json::to_vec(&json!({"schema_version": 2, "backend": "llama_cpp", "backend_epoch": EPOCH, "configured_wire_id": "example-model"})).unwrap();
        assert!(!manifest_header_checks(&schema_two, MANIFEST_DIGEST, &a, "example-model"));
    }

    #[test]
    fn the_execution_mode_is_what_was_sent_and_not_what_reads_or_returns() {
        let sent = json!({"temperature": 0, "messages": [{"role": "user", "content": "words"}], "seed": null, "chat_template_kwargs": {"b": 1, "a": 2}});
        let bytes = execution_settings_bytes(&sent).unwrap();
        assert_eq!(bytes, br#"{"chat_template_kwargs":{"a":2,"b":1},"temperature":0}"#.to_vec());
    }

    proptest! {
        /// Equal settings give equal bytes whatever order their keys were sent in.
        #[test]
        fn the_order_of_keys_never_changes_the_mode(top_k in 0u32..100, temperature in 0u32..3, swap: bool) {
            let a = json!({"top_k": top_k, "temperature": temperature, "chat_template_kwargs": {"x": 1, "y": [ {"q": 1, "p": 2} ]}});
            let mut b = serde_json::Map::new();
            if swap { b.insert("temperature".into(), json!(temperature)); b.insert("top_k".into(), json!(top_k)); }
            else { b.insert("top_k".into(), json!(top_k)); b.insert("temperature".into(), json!(temperature)); }
            b.insert("chat_template_kwargs".into(), json!({"y": [ {"p": 2, "q": 1} ], "x": 1}));
            prop_assert_eq!(execution_settings_bytes(&a), execution_settings_bytes(&JsonValue::Object(b)));
        }
    }
}
