// PORTED FROM crates/oneiron-server/src/models/drafter_serving.rs (lines 60-125 the identities and the fit,
// 126-188 the load set's check), crates/oneiron/src/drafter/load_set.rs (lines 43, 55-68 the plain name) and
// crates/oneiron-server/src/models/worker_host/drafter_binding.rs (lines 1-22, 51-62, 100-158 the seat) @ fc850abbb26
//! A DRAFTER BESIDE ITS TARGET (FIX 14976). A speculative-decoding draft is served beside the target model it was
//! made for: a stock draft (its install record's SHA-256) or a vault's own retained one (its load set's digest). The
//! launch names the draft's identity and every answer of that launch echoes it (`runtime_probe` binds it). A vault's
//! load set fits only an EXL3 target of the same model and tokenizer, and it loads only when its listing is whole:
//! every file a plain name (a letter or digit first; letters, digits, `.`, `_`, `-`; at most 255 bytes), named once,
//! held at its length and digest, the listing's digest its record's, and the folder holding nothing else. Any
//! failure is permanent: stock is served until the binding moves.
//! WHICH RUNTIME TAKES A VAULT'S DRAFT: a managed EXL3 runtime this process launches, serving the target's model and
//! tokenizer with a draft, while this process serves one vault; otherwise the most precise reason any runtime gives
//! (old `draft_seat`, its order and its precedence kept).
//! Not kept: the serving seam's process-wide map, the restart of the worker, the folder's reads and the BLAKE3 of
//! the files and of the listing (the organ's files and the spine's fingerprint, handed in).

use std::collections::BTreeSet;

/// The runtime a drafter target names for an EXL3 runtime.
pub const EXL3_DRAFTER_RUNTIME: &str = "exl3";
/// What a draft identity opens with when a launch loads a vault's own load set; its digest follows in hex.
pub const VAULT_DRAFT_IDENTITY_PREFIX: &str = "load-set-blake3:";
/// What it opens with when a launch loads the stock draft; its install record's SHA-256 follows in hex.
pub const STOCK_DRAFT_IDENTITY_PREFIX: &str = "manifest-sha256:";
/// The longest file name of a load set.
pub const MAX_FILE_NAME_BYTES: usize = 255;

/// The target a drafter was made for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrafterTarget {
    pub model: String,
    pub tokenizer: String,
    pub runtime: String,
}

/// One file of a load set as its record names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadSetFile {
    pub name: String,
    pub bytes: u64,
    pub digest: [u8; 32],
}

/// One file as the organ holds it in the load set's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldFile {
    pub name: String,
    pub bytes: u64,
    pub digest: [u8; 32],
}

/// Why a load set is not loaded (each permanent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadSetRefusal {
    NotAnExl3Runtime,
    ListingDigestDiffers,
    NameNotPlain,
    FileDiffers,
    UnnamedFileHeld,
}

/// The identity a launch that loads a vault's load set names.
pub fn vault_draft_identity(load_set_digest: &[u8; 32]) -> String {
    let hex: String = load_set_digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{VAULT_DRAFT_IDENTITY_PREFIX}{hex}")
}

/// The identity a launch that loads the stock draft installed under `record_sha256` names.
pub fn stock_draft_identity(record_sha256: &str) -> String {
    format!("{STOCK_DRAFT_IDENTITY_PREFIX}{record_sha256}")
}

/// Whether `identity` is one a launch that loads a stock draft names (FIX 14975).
pub fn is_stock_draft_identity(identity: &str) -> bool {
    identity.starts_with(STOCK_DRAFT_IDENTITY_PREFIX)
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

/// The check of a load set at a launch, in the old order: an EXL3 runtime loads it; its listing's digest (the
/// spine's fingerprint of the listing) is its record's; every file a plain name, named once, held at its length and
/// digest; and the folder holds nothing it does not name.
pub fn check_load_set(runtime_is_exl3: bool, listing_digest: &[u8; 32], recorded_digest: &[u8; 32], files: &[LoadSetFile], held: &[HeldFile]) -> Result<(), LoadSetRefusal> {
    if !runtime_is_exl3 {
        return Err(LoadSetRefusal::NotAnExl3Runtime);
    }
    if listing_digest != recorded_digest {
        return Err(LoadSetRefusal::ListingDigestDiffers);
    }
    let held_by_name: std::collections::BTreeMap<&str, &HeldFile> = held.iter().map(|file| (file.name.as_str(), file)).collect();
    let mut names = BTreeSet::new();
    for file in files {
        if !file_name_is_plain(&file.name) || !names.insert(file.name.as_str()) {
            return Err(LoadSetRefusal::NameNotPlain);
        }
        match held_by_name.get(file.name.as_str()) {
            Some(found) if found.bytes == file.bytes && found.digest == file.digest => {}
            _ => return Err(LoadSetRefusal::FileDiffers),
        }
    }
    if held.iter().any(|file| !names.contains(file.name.as_str())) {
        return Err(LoadSetRefusal::UnnamedFileHeld);
    }
    Ok(())
}

/// A runtime kind as the seat reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeKind {
    Exl3,
    LlamaCpp,
    Other,
}

/// One runtime row as the seat reads it: its kind, whether this process manages it (launches it) or an operator
/// runs it, the model and tokenizer digests its current launch serves, and whether its launch serves a draft at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeRow {
    pub kind: RuntimeKind,
    pub managed: bool,
    pub model: Option<String>,
    pub tokenizer: Option<String>,
    pub serves_a_draft: bool,
}

/// Why a vault's draft is not served (old `DrafterUnservedReason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrafterUnserved {
    NoServingWorker,
    UnsupportedSharedWorker,
    UnsupportedExternalWorker,
    UnsupportedRuntime,
}

/// The row (by index) that may take a vault's draft for `target`, or the most precise reason none may.
/// `launch_permitted`: this process launches its runtimes (false: a per-vault process calls another's); `vaults`:
/// how many vaults this process serves drafters for.
pub fn draft_seat(rows: &[RuntimeRow], target: &DrafterTarget, launch_permitted: bool, vaults: usize) -> Result<usize, DrafterUnserved> {
    let mut refused = None;
    for (index, row) in rows.iter().enumerate() {
        if !matches!(row.kind, RuntimeKind::Exl3 | RuntimeKind::LlamaCpp) {
            continue;
        }
        let managed_exl3 = row.managed && row.kind == RuntimeKind::Exl3;
        if managed_exl3 && !launch_permitted && target.runtime == EXL3_DRAFTER_RUNTIME {
            refused = refused.or(Some(DrafterUnserved::UnsupportedSharedWorker));
            continue;
        }
        let names_target = row.model.as_deref() == Some(target.model.as_str()) && row.tokenizer.as_deref() == Some(target.tokenizer.as_str());
        if !names_target {
            continue;
        }
        if !row.managed {
            refused = Some(DrafterUnserved::UnsupportedExternalWorker);
            continue;
        }
        if row.kind != RuntimeKind::Exl3 || target.runtime != EXL3_DRAFTER_RUNTIME {
            refused = Some(DrafterUnserved::UnsupportedRuntime);
            continue;
        }
        if vaults != 1 {
            refused = Some(DrafterUnserved::UnsupportedSharedWorker);
            continue;
        }
        if !row.serves_a_draft {
            refused = refused.or(Some(DrafterUnserved::NoServingWorker));
            continue;
        }
        return Ok(index);
    }
    Err(refused.unwrap_or(DrafterUnserved::NoServingWorker))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn named(name: &str, fill: u8) -> (LoadSetFile, HeldFile) {
        (LoadSetFile { name: name.into(), bytes: 10, digest: [fill; 32] }, HeldFile { name: name.into(), bytes: 10, digest: [fill; 32] })
    }

    #[test]
    fn a_whole_load_set_loads_and_every_old_refusal_holds() {
        let (a, ha) = named("draft.safetensors", 1);
        let (b, hb) = named("config.json", 2);
        let files = vec![a.clone(), b.clone()];
        let held = vec![ha.clone(), hb.clone()];
        let d = [7u8; 32];
        assert_eq!(check_load_set(true, &d, &d, &files, &held), Ok(()));
        assert_eq!(check_load_set(false, &d, &d, &files, &held), Err(LoadSetRefusal::NotAnExl3Runtime));
        assert_eq!(check_load_set(true, &d, &[8u8; 32], &files, &held), Err(LoadSetRefusal::ListingDigestDiffers));
        assert_eq!(check_load_set(true, &d, &d, &[a.clone(), a.clone()], &[ha.clone()]), Err(LoadSetRefusal::NameNotPlain));
        let mut short = hb.clone();
        short.bytes = 9;
        assert_eq!(check_load_set(true, &d, &d, &files, &[ha.clone(), short]), Err(LoadSetRefusal::FileDiffers));
        let (_, stray) = named("stray.bin", 3);
        assert_eq!(check_load_set(true, &d, &d, &files, &[ha, hb, stray]), Err(LoadSetRefusal::UnnamedFileHeld));
    }

    #[test]
    fn identities_and_the_fit() {
        assert_eq!(vault_draft_identity(&[0xab; 32]), format!("load-set-blake3:{}", "ab".repeat(32)));
        assert!(is_stock_draft_identity(&stock_draft_identity("00")));
        assert!(!is_stock_draft_identity(&vault_draft_identity(&[0; 32])));
        let target = DrafterTarget { model: "m".into(), tokenizer: "t".into(), runtime: "exl3".into() };
        assert!(fits(&target, "m", Some("t")));
        assert!(!fits(&target, "m", None) && !fits(&target, "other", Some("t")));
        assert!(!fits(&DrafterTarget { runtime: "llama_cpp".into(), ..target }, "m", Some("t")));
    }

    fn row(kind: RuntimeKind, managed: bool, serves_a_draft: bool) -> RuntimeRow {
        RuntimeRow { kind, managed, model: Some("m".into()), tokenizer: Some("t".into()), serves_a_draft }
    }

    #[test]
    fn the_seat_is_a_managed_exl3_runtime_with_a_draft_in_a_one_vault_process() {
        let target = DrafterTarget { model: "m".into(), tokenizer: "t".into(), runtime: "exl3".into() };
        assert_eq!(draft_seat(&[row(RuntimeKind::Exl3, true, true)], &target, true, 1), Ok(0));
        assert_eq!(draft_seat(&[row(RuntimeKind::Exl3, true, true)], &target, true, 2), Err(DrafterUnserved::UnsupportedSharedWorker));
        assert_eq!(draft_seat(&[row(RuntimeKind::Exl3, true, true)], &target, false, 1), Err(DrafterUnserved::UnsupportedSharedWorker));
        assert_eq!(draft_seat(&[row(RuntimeKind::Exl3, false, true)], &target, true, 1), Err(DrafterUnserved::UnsupportedExternalWorker));
        assert_eq!(draft_seat(&[row(RuntimeKind::LlamaCpp, true, true)], &target, true, 1), Err(DrafterUnserved::UnsupportedRuntime));
        assert_eq!(draft_seat(&[row(RuntimeKind::Exl3, true, false)], &target, true, 1), Err(DrafterUnserved::NoServingWorker));
        assert_eq!(draft_seat(&[row(RuntimeKind::Other, true, true)], &target, true, 1), Err(DrafterUnserved::NoServingWorker));
        // A later, more precise reason replaces "no draft served"; the first match wins.
        let rows = [row(RuntimeKind::Exl3, true, false), row(RuntimeKind::Exl3, false, true), row(RuntimeKind::Exl3, true, true)];
        assert_eq!(draft_seat(&rows, &target, true, 1), Ok(2));
        assert_eq!(draft_seat(&rows[..2], &target, true, 1), Err(DrafterUnserved::UnsupportedExternalWorker));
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
