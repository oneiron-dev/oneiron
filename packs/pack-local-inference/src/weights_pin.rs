// PORTED FROM crates/oneiron-server/src/model_artifacts/manifest.rs (lines 19-28 the kept names, 113-213 the
// checks) @ fc850abbb26; the hub's file address from crates/oneiron-server/src/embedder/local/model_manager.rs
// (lines 31, 936-942)
//! THE PIN. A pin is checked before anything is fetched: a plain model id and `org/name` repository, a full commit
//! (never a branch or a tag, which move), at least one file, each a relative path of plain names listed once (without
//! ASCII case), not a name the installer keeps, not executable code, with a lowercase hex SHA-256; and a licence id
//! whose file is one of the pinned files. And THE ONE OUTSIDE REQUEST: a GET of
//! `/<repo>/resolve/<revision>/<path>` at the declared source host, no body, for a file of the pin only.
//! Not kept: the old `class`, `format`, `quant` and `base_models` fields (the catalogue's `model.model` row holds
//! what a model is; a format is the organ's loader), the JSON digest (the spine fingerprints the pin's stored form).
//! Added: ceilings of 4,096 files, 256 bytes for each part of a path, the model id, the repository and a licence id
//! (`hub_revision::NAME_BYTES_AT_MOST`); a licence id holds no control character (it is shown in one line).

use crate::checkpoint_files::CHECKPOINT_FILES_AT_MOST;
use crate::forms::{ModelPin, PinnedFile};
use crate::hub_revision::{NAME_BYTES_AT_MOST, is_full_commit, is_plain_segment};

/// What a fetch in progress names its file: `<path>.partial`. No pin may name a file ending so.
pub const PARTIAL_SUFFIX: &str = ".partial";
/// The installed directory's record. No pin may name it.
pub const RECORD_FILE: &str = "oneiron-artifact.json";
/// File extensions that are executable code (without ASCII case): a model card that asks for remote code gets none.
pub const EXECUTABLE_EXTENSIONS: [&str; 7] = ["py", "so", "dylib", "dll", "exe", "sh", "js"];

/// Why a pin is refused (`local.pin_refused`, the reason in words; old `ArtifactError::Invalid` and
/// `ExecutableCode`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinRefusal {
    ModelNotPlain,
    RepoNotPlain,
    RevisionNotACommit,
    NoFile,
    TooManyFiles,
    PathNotPlain { path: String },
    KeptName { path: String },
    ExecutableCode { path: String },
    HashNotSha256 { path: String },
    ListedTwice { path: String },
    NoLicenceId,
    LicenceFileNotPinned,
    /// A row of this pin's key stands with another pin: a want never writes a pin it was not asked.
    NotTheStandingPin,
    /// Another pin of the same model stands on this machine: one pin a model, so a call for the model is served by
    /// the revision it was admitted for (drop the other first).
    ModelPinnedOtherwise,
    /// No model card of this pin was read: a want classes no licence and takes no yes before the card's GET answered
    /// (a 200 with its bytes, or 404: the commit holds no card). Another answer (a part, a redirect, a failure) reads
    /// no card.
    CardNotFetched,
    /// The card handed is not the fetch of this pin's card: not the GET of [`card_path`] (the same repository and
    /// commit as the weights) at the declared source host, with no query, header, body or login.
    CardNotOfThePin,
}

/// Every check of the pin, in the old order.
pub fn check_pin(pin: &ModelPin) -> Result<(), PinRefusal> {
    if !is_plain_segment(&pin.model) {
        return Err(PinRefusal::ModelNotPlain);
    }
    if !pin.source.repo.split_once('/').is_some_and(|(org, name)| is_plain_segment(org) && is_plain_segment(name)) {
        return Err(PinRefusal::RepoNotPlain);
    }
    if !is_full_commit(&pin.source.revision) {
        return Err(PinRefusal::RevisionNotACommit);
    }
    if pin.files.is_empty() {
        return Err(PinRefusal::NoFile);
    }
    if pin.files.len() > CHECKPOINT_FILES_AT_MOST {
        return Err(PinRefusal::TooManyFiles);
    }
    // Listed twice, without ASCII case: one ordered set, not a scan of the earlier files per file.
    let mut seen = std::collections::BTreeSet::new();
    for file in &pin.files {
        check_file(file)?;
        if !seen.insert(file.path.to_ascii_lowercase()) {
            return Err(PinRefusal::ListedTwice { path: file.path.clone() });
        }
    }
    let id = &pin.licence.id;
    if id.trim().is_empty() || id.len() > NAME_BYTES_AT_MOST || id.chars().any(char::is_control) {
        return Err(PinRefusal::NoLicenceId);
    }
    if !pin.files.iter().any(|file| file.path == pin.licence.file) {
        return Err(PinRefusal::LicenceFileNotPinned);
    }
    Ok(())
}

fn check_file(file: &PinnedFile) -> Result<(), PinRefusal> {
    let path = &file.path;
    if !path.split('/').all(is_plain_segment) {
        return Err(PinRefusal::PathNotPlain { path: path.clone() });
    }
    if path == RECORD_FILE || path.ends_with(PARTIAL_SUFFIX) {
        return Err(PinRefusal::KeptName { path: path.clone() });
    }
    if is_executable(path) {
        return Err(PinRefusal::ExecutableCode { path: path.clone() });
    }
    if !is_sha256_hex(&file.sha256) {
        return Err(PinRefusal::HashNotSha256 { path: path.clone() });
    }
    Ok(())
}

fn is_executable(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(_, extension)| EXECUTABLE_EXTENSIONS.iter().any(|executable| extension.eq_ignore_ascii_case(executable)))
}

/// Sixty-four lowercase hex digits.
pub fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The pinned SHA-256 as bytes, for the comparison with the digest the spine computed of the held bytes.
pub fn sha256_bytes(text: &str) -> Option<[u8; 32]> {
    if !is_sha256_hex(text) {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, pair) in text.as_bytes().chunks(2).enumerate() {
        let digit = |byte: u8| if byte.is_ascii_digit() { byte - b'0' } else { byte - b'a' + 10 };
        out[index] = digit(pair[0]) << 4 | digit(pair[1]);
    }
    Some(out)
}

/// The one outside request: the path of a GET of one file of a pin, with no body and no login. `None` for a pin that
/// does not check (whatever row it came from) and for a path the pin does not name: nothing but a pinned file of a
/// checked pin, or its model card ([`card_path`]), is ever asked for.
/// NEEDS[LOCAL-FETCH-REDIRECT]: the hub answers this GET with a redirect to its file host, which the host does not
/// follow; NEEDS[G67]: a weights file is longer than the host's largest answer. Neither is the pack's to write.
pub fn fetch_path(pin: &ModelPin, path: &str) -> Option<String> {
    pin.files.iter().any(|file| file.path == path).then(|| resolve_path(pin, path))?
}

/// The GET of the pin's model card at its commit (`weights_licence::CARD_FILE`), pinned or not: the want classes the
/// licence the card declares there before a row is put, and only a card fetched at this path
/// (`organ_entry::CardFetched`). `None` for a pin that does not check.
pub fn card_path(pin: &ModelPin) -> Option<String> {
    resolve_path(pin, crate::weights_licence::CARD_FILE)
}

fn resolve_path(pin: &ModelPin, path: &str) -> Option<String> {
    check_pin(pin).ok()?;
    Some(format!("/{}/resolve/{}/{}", pin.source.repo, pin.source.revision, path))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::forms::{Licence, WeightsSource};
    use proptest::prelude::*;

    pub(crate) const DIGEST_A: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    pub(crate) const DIGEST_B: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    pub(crate) fn pin() -> ModelPin {
        ModelPin {
            model: "example-embed".into(),
            source: WeightsSource { repo: "example-org/example-embed".into(), revision: "a".repeat(40) },
            files: vec![
                PinnedFile { path: "LICENSE".into(), sha256: DIGEST_A.into(), bytes: 11 },
                PinnedFile { path: "model.safetensors".into(), sha256: DIGEST_B.into(), bytes: 1024 },
            ],
            licence: Licence { id: "apache-2.0".into(), file: "LICENSE".into() },
        }
    }

    #[test]
    fn a_plain_pin_is_checked() {
        assert_eq!(check_pin(&pin()), Ok(()));
    }

    #[test]
    fn every_old_refusal_holds() {
        let refused = |change: &dyn Fn(&mut ModelPin)| {
            let mut p = pin();
            change(&mut p);
            check_pin(&p).unwrap_err()
        };
        assert_eq!(refused(&|p| p.model = "a/b".into()), PinRefusal::ModelNotPlain);
        assert_eq!(refused(&|p| p.model = "..".into()), PinRefusal::ModelNotPlain);
        assert_eq!(refused(&|p| p.source.repo = "noslash".into()), PinRefusal::RepoNotPlain);
        assert_eq!(refused(&|p| p.source.revision = "main".into()), PinRefusal::RevisionNotACommit);
        assert_eq!(refused(&|p| p.source.revision = "A".repeat(40)), PinRefusal::RevisionNotACommit);
        assert_eq!(refused(&|p| p.files.clear()), PinRefusal::NoFile);
        assert_eq!(refused(&|p| p.files[1].path = "../x.safetensors".into()), PinRefusal::PathNotPlain { path: "../x.safetensors".into() });
        assert_eq!(refused(&|p| p.files[1].path = "a//b".into()), PinRefusal::PathNotPlain { path: "a//b".into() });
        assert_eq!(refused(&|p| p.files[1].path = RECORD_FILE.into()), PinRefusal::KeptName { path: RECORD_FILE.into() });
        assert_eq!(refused(&|p| p.files[1].path = "w.bin.partial".into()), PinRefusal::KeptName { path: "w.bin.partial".into() });
        assert_eq!(refused(&|p| p.files[1].path = "modeling.PY".into()), PinRefusal::ExecutableCode { path: "modeling.PY".into() });
        assert_eq!(refused(&|p| p.files[1].sha256 = DIGEST_B.to_uppercase()), PinRefusal::HashNotSha256 { path: "model.safetensors".into() });
        assert_eq!(refused(&|p| p.files[1].path = "license".into()), PinRefusal::ListedTwice { path: "license".into() });
        assert_eq!(refused(&|p| p.licence.id = " ".into()), PinRefusal::NoLicenceId);
        assert_eq!(refused(&|p| p.licence.id = "mit\nshown".into()), PinRefusal::NoLicenceId);
        assert_eq!(refused(&|p| p.licence.file = "README.md".into()), PinRefusal::LicenceFileNotPinned);
    }

    #[test]
    fn the_hub_address_of_a_pinned_file_and_of_nothing_else() {
        let p = pin();
        assert_eq!(fetch_path(&p, "model.safetensors").as_deref(), Some(&*format!("/example-org/example-embed/resolve/{}/model.safetensors", "a".repeat(40))));
        assert_eq!(fetch_path(&p, "other.safetensors"), None);
        let mut climbing = pin();
        climbing.source.repo = "../../etc".into();
        assert_eq!(fetch_path(&climbing, "model.safetensors"), None, "a pin that does not check asks nothing");
    }

    proptest! {
        /// The hex digest reads back to the bytes it spells (and nothing else reads).
        #[test]
        fn a_digest_reads_back(bytes: [u8; 32]) {
            let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            prop_assert_eq!(sha256_bytes(&hex), Some(bytes));
            prop_assert_eq!(sha256_bytes(&hex.to_uppercase()).is_some(), hex == hex.to_uppercase());
        }

        /// A checked pin's request path stays under `/<repo>/resolve/<commit>/`: no segment of a checked path climbs
        /// out of it, whatever the path.
        #[test]
        fn a_checked_pins_request_stays_under_its_commit(path in "[a-zA-Z0-9._/-]{1,60}") {
            let mut p = pin();
            p.files[1].path = path.clone();
            if check_pin(&p).is_ok() {
                let asked = fetch_path(&p, &path).unwrap();
                let prefix = format!("/example-org/example-embed/resolve/{}/", "a".repeat(40));
                prop_assert!(asked.starts_with(&prefix));
                prop_assert!(asked[prefix.len()..].split('/').all(|s| !s.is_empty() && s != "." && s != ".."));
            }
        }
    }
}
