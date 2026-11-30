// COPIED FROM crates/oneiron-retrieval/src/analyzer/manifest.rs @ fc850abbb26
//! Analyzer + asset manifest types, plus the canonical-JSON hasher that
//! gates LMDB text-index compatibility.
//!
//! Canonical JSON here is `serde_json` output over struct-typed values with
//! `BTreeMap` for every map field. Struct fields serialize in declaration
//! order; `BTreeMap` iterates in lexicographic key order; no floats appear
//! in the payload. That gives a stable byte representation suitable for
//! sha256 hashing without pulling in a dedicated canonical-JSON crate.
//!
//! The manifest hash is stored beside the manifest JSON, so it keeps its
//! SHA-256 bytes through the fingerprint crate's K door
//! (`purposes::retrieval::ANALYZER_MANIFEST`; PLAN-UC-04 stage 1.4).

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use core_base::hex::encode as bytes_to_hex_lower;

/// v3 (ONE-1118): portable emoji lane — one Surface token per emoji grapheme
/// cluster (ARCH-0031 dispatch row "Emoji / unknown → Grapheme per token").
/// The lane covers the whole emoji/unknown bucket: pictographic clusters,
/// regional-indicator flag pairs (🇺🇦), and keycap sequences (1️⃣).
/// Tokenization output changed for any input containing those graphemes, so
/// the version bump flows into the manifest hash and a populated v2-built
/// index fails closed at the open-time handshake (`IncompatibleAnalyzer`)
/// instead of silently scoring against divergent postings.
///
/// v4 (ONE-COENG, ONE-ZAWGYI): Khmer syllables are put in UTN #61 order
/// before NFKC ([`NormalizationPolicy::khmer_coeng`]), so a Khmer word typed in
/// another order reaches the same postings. Myanmar input the detector reads as
/// Zawgyi (P > 0.95) is converted to Unicode first
/// ([`NormalizationPolicy::myanmar_zawgyi`]). Both changes share v4, so one
/// reindex covers them. Tokens change for Khmer and Myanmar text only, but the
/// handshake is per index: a populated v3 index fails closed the same way.
pub const ANALYZER_VERSION: &str = "v4";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyzerManifest {
    pub analyzer_version: String,
    pub normalization: NormalizationPolicy,
    pub langs: BTreeMap<String, LangPolicy>,
    pub channels: Vec<String>,
    pub stemmer_langs: Vec<String>,
}

impl AnalyzerManifest {
    pub fn canonical_json(&self) -> Result<String, serde_json::Error> {
        canonical_json(self)
    }

    pub fn canonical_hash(&self) -> Result<[u8; 32], serde_json::Error> {
        canonical_hash(self)
    }

    pub fn canonical_hash_hex(&self) -> Result<String, serde_json::Error> {
        canonical_hash_hex(self)
    }
}

/// Normalization flags carried in the analyzer manifest. Every bit is honored
/// by [`super::normalize::normalize_with_offset_map`] / [`super::normalize::kana_fold_overlay`].
/// Toggling any flag changes the manifest hash and thus requires a reindex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizationPolicy {
    pub nfkc: bool,
    pub casefold: bool,
    pub kana_fold: bool,
    /// Khmer canonical syllable order (UTN #61, the published L2/22-290),
    /// applied before NFKC. A stored manifest from before the flag parses
    /// with it off, so its hash differs from the current one, as the version
    /// bump already makes it.
    #[serde(default)]
    pub khmer_coeng: bool,
    /// Myanmar Zawgyi to Unicode conversion (ONE-ZAWGYI), applied before NFKC
    /// when the detector reads the input as Zawgyi. A stored manifest from
    /// before the flag parses with it off, so its hash differs from the
    /// current one, as the version bump already makes it.
    #[serde(default)]
    pub myanmar_zawgyi: bool,
}

impl Default for NormalizationPolicy {
    fn default() -> Self {
        Self {
            nfkc: true,
            casefold: true,
            kana_fold: true,
            khmer_coeng: true,
            myanmar_zawgyi: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LangPolicy {
    pub mode: AnalyzerMode,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub dict: Option<AnalyzerAssetManifest>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnalyzerMode {
    Morphological,
    Portable,
}

impl AnalyzerMode {
    /// Stable machine identifier. Matches the serde-serialized form so
    /// round-tripping the manifest never changes mode strings.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Morphological => "morphological",
            Self::Portable => "portable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyzerAssetManifest {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub license: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source: Option<String>,
}

impl AnalyzerAssetManifest {
    /// Fingerprint a dict file at `path` into an [`AnalyzerAssetManifest`].
    /// Streams the file once to compute sha256 without allocating a second
    /// buffer of dict bytes. Fails only on IO errors; caller is responsible
    /// for filling in the name / version / license fields per dict identity.
    pub fn probe_file(
        name: impl Into<String>,
        version: impl Into<String>,
        license: impl Into<String>,
        source: Option<String>,
        path: &Path,
    ) -> io::Result<Self> {
        use std::fs::File;
        let mut file = File::open(path)?;
        let mut hasher = Sha256::new();
        // `sha2::Sha256` implements `io::Write`, so streaming the file
        // through `io::copy` lets libstd own buffering and the final byte
        // count. Avoids a separate `metadata()?.len()` syscall and the
        // TOCTOU window between stat and read.
        let size_bytes = io::copy(&mut file, &mut hasher)?;
        let digest: [u8; 32] = hasher.finalize().into();
        Ok(Self {
            name: name.into(),
            version: version.into(),
            sha256: bytes_to_hex_lower(&digest),
            size_bytes,
            license: license.into(),
            source,
        })
    }

    /// Fingerprint a whole dict *directory* by streaming every regular
    /// file, in sorted filename order, through a single sha256. Each file
    /// contributes its filename length, filename bytes, content, then
    /// content length — so reordering or swapping files always changes
    /// the digest. Used by [`super::korean::KoreanAnalyzer`] since Lindera
    /// loads a multi-file dict tree rather than a single binary blob.
    /// Subdirectories are not descended into (all current Lindera dicts
    /// are flat).
    pub fn probe_directory(
        name: impl Into<String>,
        version: impl Into<String>,
        license: impl Into<String>,
        source: Option<String>,
        dir: &Path,
    ) -> io::Result<Self> {
        use std::fs::File;
        let mut entries: Vec<(std::ffi::OsString, std::path::PathBuf)> = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let ft = entry.file_type()?;
            if ft.is_file() {
                entries.push((entry.file_name(), entry.path()));
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        let mut hasher = Sha256::new();
        let mut size_bytes: u64 = 0;
        for (file_name, file_path) in &entries {
            let name_bytes = file_name.as_encoded_bytes();
            hasher.update((name_bytes.len() as u64).to_le_bytes());
            hasher.update(name_bytes);
            let mut file = File::open(file_path)?;
            // Frame is `name_len | name | content | content_len`. Hashing
            // the observed byte count after `io::copy` means a single
            // streaming read per file and no pre-read `metadata().len()` —
            // same stat syscall saved, plus no TOCTOU window to police.
            let copied = io::copy(&mut file, &mut hasher)?;
            hasher.update(copied.to_le_bytes());
            size_bytes = size_bytes.saturating_add(copied);
        }
        let digest: [u8; 32] = hasher.finalize().into();
        Ok(Self {
            name: name.into(),
            version: version.into(),
            sha256: bytes_to_hex_lower(&digest),
            size_bytes,
            license: license.into(),
            source,
        })
    }
}

pub fn canonical_json<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string(value)
}

/// SHA-256 of [`canonical_json`], with no tag written: the bytes main stores under
/// the text index's `_hash` key (K, the stored-hash guard).
pub fn canonical_hash<T: Serialize>(value: &T) -> Result<[u8; 32], serde_json::Error> {
    let json = canonical_json(value)?;
    // CHOICE[analyzer-manifest-hash]: the old body went through the old fingerprint crate's K door
    // (`LegacyDigest`, purpose `oneiron.retrieval.analyzer_manifest.v1`: SHA-256, tag not hashed).
    // NEW has no such door; these are the same bytes, held by tests/fingerprint_keep_analyzer_manifest.rs.
    let mut hasher = Sha256::new();
    hasher.update(json.as_bytes());
    Ok(hasher.finalize().into())
}

pub fn canonical_hash_hex<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    let bytes = canonical_hash(value)?;
    Ok(bytes_to_hex_lower(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_directory_matches_reference_hash_and_detects_swaps() {
        use std::fs::{File, write};
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        // Write in reverse-alphabetical creation order so the test
        // exercises the sort step rather than raw read_dir iteration.
        write(dir.path().join("b.bin"), b"second").unwrap();
        write(dir.path().join("a.bin"), b"first").unwrap();
        let probed =
            AnalyzerAssetManifest::probe_directory("d", "v", "Apache-2.0", None, dir.path())
                .unwrap();
        assert_eq!(probed.size_bytes, (b"first".len() + b"second".len()) as u64);

        // Reference digest: sorted order is a.bin, b.bin; frame each as
        // `name_len | name | content | content_len`. If the sort step were
        // dropped or the framing changed, this assertion would fail.
        let mut reference = Sha256::new();
        for (name, content) in [("a.bin", &b"first"[..]), ("b.bin", &b"second"[..])] {
            reference.update((name.len() as u64).to_le_bytes());
            reference.update(name.as_bytes());
            reference.update(content);
            reference.update((content.len() as u64).to_le_bytes());
        }
        let expected: [u8; 32] = reference.finalize().into();
        assert_eq!(probed.sha256, bytes_to_hex_lower(&expected));

        // Swapping file *contents* (same filenames) must change the hash.
        let mut f = File::create(dir.path().join("a.bin")).unwrap();
        f.write_all(b"FIRST").unwrap();
        drop(f);
        let mutated =
            AnalyzerAssetManifest::probe_directory("d", "v", "Apache-2.0", None, dir.path())
                .unwrap();
        assert_ne!(probed.sha256, mutated.sha256);
    }
}
