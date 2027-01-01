// COPIED FROM crates/oneiron-retrieval/src/analyzer/korean.rs @ fc850abbb26
//! Korean analyzer.
//!
//! Per plan §7: Lindera morphological segmentation (via mecab-ko-dic) when
//! a `<path>/ko/` dict directory is discoverable, with a Hangul syllable
//! bigram overlay on the `CjkNgram` channel. When no dict is discoverable
//! (Portable mode), defers to [`cjk_ngram::analyze`].
//!
//! mecab-ko-dic data is Apache-2.0 — the default Korean dict bundle per
//! plan §2.3. Lindera exposes the segmenter with byte offsets, so no
//! char→byte translation is needed (contrast with jieba-rs).

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lindera::dictionary::load_fs_dictionary;
use lindera::mode::Mode;
use lindera::segmenter::Segmenter;

use super::manifest::{AnalyzerAssetManifest, AnalyzerMode};
use super::token::{AnalyzerChannel, Token, TokenKind};
use super::{Dictionary, cjk_ngram};

pub const DICT_SUBDIR: &str = "ko";
/// Characteristic file that signals a loadable Lindera dict directory.
pub const DICT_MARKER: &str = "metadata.json";
/// Asset identity recorded in the manifest when a KO dict is loaded.
/// Fingerprinting is performed over every regular file in the dict
/// directory (via [`AnalyzerAssetManifest::probe_directory`]) so the
/// vault manifest hash binds to the exact bytes Lindera ingested, not
/// just to `metadata.json`.
const KO_ASSET_NAME: &str = "mecab-ko-dic";
const KO_ASSET_LICENSE: &str = "Apache-2.0";
const KO_ASSET_SOURCE: &str = "https://bitbucket.org/eunjeon/mecab-ko-dic";

/// Korean analyzer. Cheaply cloneable — Segmenter is held in `Arc`.
#[derive(Clone)]
pub struct KoreanAnalyzer {
    dictionary: Option<Dictionary<Arc<Segmenter>>>,
}

impl std::fmt::Debug for KoreanAnalyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KoreanAnalyzer")
            .field("mode", &self.mode())
            .field("dict_path", &self.dict_path())
            .finish()
    }
}

impl KoreanAnalyzer {
    pub fn portable() -> Self {
        Self { dictionary: None }
    }

    /// Walk `search_paths` in order and load the first `<path>/ko/` directory
    /// that looks like a Lindera dict (contains `metadata.json`). Returns
    /// Portable if none found.
    pub fn discover(search_paths: &[PathBuf]) -> Result<Self, DictLoadError> {
        for root in search_paths {
            let candidate = root.join(DICT_SUBDIR);
            if candidate.is_dir() && candidate.join(DICT_MARKER).is_file() {
                return Self::with_dict_dir(&candidate);
            }
        }
        Ok(Self::portable())
    }

    /// Build a Korean analyzer around a specific Lindera dict directory.
    pub fn with_dict_dir(path: &Path) -> Result<Self, DictLoadError> {
        let dictionary = load_fs_dictionary(path).map_err(|e| DictLoadError::Lindera {
            path: path.to_path_buf(),
            source: Box::new(e),
        })?;
        let segmenter = Segmenter::new(Mode::Normal, dictionary, None);
        let asset = AnalyzerAssetManifest::probe_directory(
            KO_ASSET_NAME,
            "unknown",
            KO_ASSET_LICENSE,
            Some(KO_ASSET_SOURCE.to_string()),
            path,
        )
        .map_err(|e| DictLoadError::Io {
            path: path.to_path_buf(),
            source: e,
        })?;
        Ok(Self {
            dictionary: Some(Dictionary {
                engine: Arc::new(segmenter),
                path: path.to_path_buf(),
                asset,
            }),
        })
    }

    pub fn mode(&self) -> AnalyzerMode {
        AnalyzerMode::for_asset(self.asset_manifest())
    }

    pub fn dict_path(&self) -> Option<&Path> {
        self.dictionary.as_ref().map(|dict| dict.path.as_path())
    }

    pub fn asset_manifest(&self) -> Option<&AnalyzerAssetManifest> {
        self.dictionary.as_ref().map(|dict| &dict.asset)
    }

    /// Analyze `text` as Korean and append tokens to `out`.
    ///
    /// Morphological path (dict present):
    /// * Lindera morphemes → `Surface` tokens at positions 0..N
    /// * Hangul syllable bigrams → `CjkNgram` overlay tokens
    ///
    /// Portable path (no dict): delegates to [`cjk_ngram::analyze`].
    pub fn analyze(
        &self,
        text: &str,
        offset_base: u32,
        position_base: u32,
        _query_mode: bool,
        out: &mut Vec<Token>,
    ) -> u32 {
        if text.is_empty() {
            return position_base;
        }
        let Some(dict) = &self.dictionary else {
            return cjk_ngram::analyze(text, offset_base, position_base, out);
        };
        let Ok(tokens) = dict.engine.segment(Cow::Borrowed(text)) else {
            return cjk_ngram::analyze(text, offset_base, position_base, out);
        };

        let mut position = position_base;
        for t in tokens {
            let start = offset_base + t.byte_start as u32;
            let end = offset_base + t.byte_end as u32;
            out.push(Token::new(
                t.surface.into_owned(),
                start,
                end,
                position,
                AnalyzerChannel::Surface,
                TokenKind::Cjk,
            ));
            position += 1;
        }

        position.max(cjk_ngram::emit_bigram_overlay(
            text,
            offset_base,
            position_base,
            out,
        ))
    }
}

/// Errors returned when a Korean dictionary directory cannot be loaded.
#[derive(Debug, thiserror::Error)]
pub enum DictLoadError {
    #[error("lindera rejected KO dictionary at {path:?}: {source}")]
    Lindera {
        path: PathBuf,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("failed to read KO dictionary file at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[cfg(test)]
mod tests {}
