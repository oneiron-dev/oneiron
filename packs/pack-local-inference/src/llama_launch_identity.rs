// PORTED FROM crates/oneiron-model/src/llm/backend_identity.rs (lines 1-55, the one alias parser) @ fc850abbb26
//! WHICH LAUNCH ANSWERED. A llama runtime started by the organ runs under exactly one alias,
//! `oneiron-llama/<epoch>/<manifest digest>`: 32 lowercase hex digits of the launch's epoch, then the SHA-256 of its
//! identity manifest's exact bytes. The answer's own `model` names it; this is the one parser (no second split or hex
//! check anywhere). An alias names no model: on a route it stands for the route's configured wire id.
//! Not kept: the resolver's process-wide map and its spawned GET (the organ host's channel), the manifest's check and
//! a call's execution mode.

/// The namespace every launch alias opens with.
pub const LLAMA_ALIAS_PREFIX: &str = "oneiron-llama/";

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

#[cfg(test)]
mod tests {
    use super::*;

    const EPOCH: &str = "0123456789abcdef0123456789abcdef";
    const MANIFEST_DIGEST: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    fn alias() -> String {
        format!("{LLAMA_ALIAS_PREFIX}{EPOCH}/{MANIFEST_DIGEST}")
    }

    #[test]
    fn the_one_parser_reads_an_alias_and_nothing_else() {
        assert_eq!(parse_llama_alias(&alias()), Some(LlamaAlias { epoch: EPOCH.into(), manifest: MANIFEST_DIGEST.into() }));
        for other in [format!("{}/", alias()), format!("{} ", alias()), alias().to_uppercase(), format!("{}/x", alias()), "qwen3-8b".into(), format!("{LLAMA_ALIAS_PREFIX}{EPOCH}")] {
            assert_eq!(parse_llama_alias(&other), None, "{other}");
        }
    }
}
