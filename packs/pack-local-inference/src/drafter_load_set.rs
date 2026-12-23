// PORTED FROM crates/oneiron-server/src/models/drafter_serving.rs (lines 60-125 the fit) and
// crates/oneiron/src/drafter/load_set.rs (lines 43, 55-68 the plain name) @ fc850abbb26
//! A DRAFTER BESIDE ITS TARGET (FIX 14976). A speculative-decoding draft is served beside the target model it was
//! made for. A vault's load set fits only an EXL3 target of the same model and tokenizer, and every file of it has a
//! plain name (a letter or digit first; letters, digits, `.`, `_`, `-`; at most 255 bytes).
//! Not kept: the draft's identity, the check of a load set at a launch, the choice of the runtime that takes a vault's
//! draft, the serving seam's process-wide map, the restart of the worker, the folder's reads and the BLAKE3 of the
//! files and of the listing.

/// The runtime a drafter target names for an EXL3 runtime.
pub const EXL3_DRAFTER_RUNTIME: &str = "exl3";
/// The longest file name of a load set.
pub const MAX_FILE_NAME_BYTES: usize = 255;

/// The target a drafter was made for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrafterTarget {
    pub model: String,
    pub tokenizer: String,
    pub runtime: String,
}

/// Whether a load set made for `target` drafts for the EXL3 target whose model digest is `model` and tokenizer
/// digest is `tokenizer`.
pub fn fits(target: &DrafterTarget, model: &str, tokenizer: Option<&str>) -> bool {
    target.runtime == EXL3_DRAFTER_RUNTIME && target.model == model && tokenizer == Some(target.tokenizer.as_str())
}

/// One plain file name of a load set: no path, no hidden file.
pub fn file_name_is_plain(name: &str) -> bool {
    name.len() <= MAX_FILE_NAME_BYTES
        && name.bytes().next().is_some_and(|byte| byte.is_ascii_alphanumeric())
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_load_set_fits_only_an_exl3_target_of_its_model_and_tokenizer() {
        let target = DrafterTarget { model: "m".into(), tokenizer: "t".into(), runtime: "exl3".into() };
        assert!(fits(&target, "m", Some("t")));
        assert!(!fits(&target, "m", None) && !fits(&target, "other", Some("t")));
        assert!(!fits(&DrafterTarget { runtime: "llama_cpp".into(), ..target }, "m", Some("t")));
    }

    proptest! {
        /// A plain name has no path, is not hidden, and is never `.` or `..`.
        #[test]
        fn a_plain_name_is_no_path_and_not_hidden(name in "\\PC{0,20}") {
            if file_name_is_plain(&name) {
                prop_assert!(!name.contains('/') && !name.starts_with('.') && !name.is_empty());
            }
        }
    }
}
