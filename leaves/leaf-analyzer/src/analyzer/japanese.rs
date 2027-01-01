// COPIED FROM crates/oneiron-retrieval/src/analyzer/japanese.rs @ fc850abbb26
//! Sudachi reports UTF-8 byte offsets relative to one script run. All Japanese
//! tokens, including compound and kana overlays, need original document offsets.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sudachi::analysis::Mode;
use sudachi::analysis::stateless_tokenizer::StatelessTokenizer;
use sudachi::analysis::{Tokenize, morpheme::Morpheme};
use sudachi::config::Config;
use sudachi::dic::dictionary::JapaneseDictionary;
use sudachi::dic::storage::SudachiDicData;

use super::manifest::{AnalyzerAssetManifest, AnalyzerMode};
use super::normalize::kana_fold;
use super::token::{AnalyzerChannel, Token, TokenKind};
use super::{Dictionary, cjk_ngram};

/// Name of the system dictionary file that signals JP morphological support.
pub const DICT_FILENAME: &str = "system.dic";
/// Subdirectory under each dict-search path where the JP dict should live.
pub const DICT_SUBDIR: &str = "ja";
/// Asset identity used in the manifest when a JP dict is loaded. Version
/// is "unknown" because Sudachi binary dicts don't self-report a version
/// string; packagers override this at build time if stronger identity is
/// required (plan §2.3).
const JA_ASSET_NAME: &str = "SudachiDict";
const JA_ASSET_LICENSE: &str = "Apache-2.0";
const JA_ASSET_SOURCE: &str = "https://github.com/WorksApplications/SudachiDict";

/// Japanese analyzer. Cheaply cloneable — internal dict is `Arc`-shared.
#[derive(Clone)]
pub struct JapaneseAnalyzer {
    dictionary: Option<Dictionary<Arc<JapaneseDictionary>>>,
}

impl std::fmt::Debug for JapaneseAnalyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JapaneseAnalyzer")
            .field("mode", &self.mode())
            .field("dict_path", &self.dict_path())
            .finish()
    }
}

impl JapaneseAnalyzer {
    pub fn portable() -> Self {
        Self { dictionary: None }
    }

    /// Walk `search_paths` in order and load the first `<path>/ja/system.dic`
    /// found. Returns a Portable analyzer if no dict is found on any path.
    pub fn discover(search_paths: &[PathBuf]) -> Result<Self, DictLoadError> {
        match super::find_dictionary(search_paths, DICT_SUBDIR, DICT_FILENAME) {
            Some(path) => Self::with_system_dict(&path),
            None => Ok(Self::portable()),
        }
    }

    /// Build an analyzer around a specific `system.dic` file. The file is
    /// read into an owned byte buffer that Sudachi keeps alive.
    pub fn with_system_dict(path: &Path) -> Result<Self, DictLoadError> {
        let bytes = std::fs::read(path).map_err(|e| DictLoadError::Io {
            path: path.to_path_buf(),
            source: e,
        })?;
        let storage = SudachiDicData::new(sudachi::dic::storage::Storage::Owned(bytes));
        let cfg = Config::minimal_at(
            path.parent()
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf),
        );
        let dict = JapaneseDictionary::from_cfg_storage_with_embedded_chardef(&cfg, storage)
            .map_err(|e| DictLoadError::Sudachi {
                path: path.to_path_buf(),
                source: Box::new(e),
            })?;
        let asset = AnalyzerAssetManifest::probe_file(
            JA_ASSET_NAME,
            "unknown",
            JA_ASSET_LICENSE,
            Some(JA_ASSET_SOURCE.to_string()),
            path,
        )
        .map_err(|e| DictLoadError::Io {
            path: path.to_path_buf(),
            source: e,
        })?;
        Ok(Self {
            dictionary: Some(Dictionary {
                engine: Arc::new(dict),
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

    /// Analyze `text` as Japanese and append tokens to `out`.
    ///
    /// Morphological path (dict present):
    /// * Mode A morphemes → `Surface` tokens with per-morpheme position
    /// * Mode C morphemes whose span covers more than one Mode A morpheme
    ///   → `NormalizedOverlay` at the Mode A position of the first covered
    ///   morpheme, with `position_increment = 0` and `length_increment = 0`
    /// * Any Surface token containing katakana → kana-folded overlay
    ///   on `NormalizedOverlay` at the same position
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
        let tokenizer = StatelessTokenizer::new(Arc::clone(&dict.engine));
        let Ok(morphemes_a) = tokenizer.tokenize(text, Mode::A, false) else {
            return cjk_ngram::analyze(text, offset_base, position_base, out);
        };

        let a_count = morphemes_a.len();
        let mut a_by_start = HashMap::with_capacity(a_count);

        for i in 0..a_count {
            let m: Morpheme<'_, _> = morphemes_a.get(i);
            let start = offset_base + m.begin() as u32;
            let end = offset_base + m.end() as u32;
            let surface = m.surface();
            let position = position_base + i as u32;
            a_by_start.insert(start, (position, end));

            out.push(Token::new(
                &*surface,
                start,
                end,
                position,
                AnalyzerChannel::Surface,
                TokenKind::Word,
            ));

            if let std::borrow::Cow::Owned(folded) = kana_fold(&surface) {
                out.push(
                    Token::new(
                        folded,
                        start,
                        end,
                        position,
                        AnalyzerChannel::NormalizedOverlay,
                        TokenKind::Word,
                    )
                    .overlay()
                    .with_length_increment(0),
                );
            }
        }

        // A query for 大阪大学 needs the same compound posting as the indexed text.
        if let Ok(morphemes_c) = tokenizer.tokenize(text, Mode::C, false) {
            for i in 0..morphemes_c.len() {
                let m: Morpheme<'_, _> = morphemes_c.get(i);
                let start = offset_base + m.begin() as u32;
                let end = offset_base + m.end() as u32;
                let Some(&(position, first_a_end)) = a_by_start.get(&start) else {
                    continue;
                };
                if end > first_a_end {
                    let surface = m.surface().to_string();
                    out.push(
                        Token::new(
                            surface,
                            start,
                            end,
                            position,
                            AnalyzerChannel::NormalizedOverlay,
                            TokenKind::Word,
                        )
                        .overlay()
                        .with_length_increment(0),
                    );
                }
            }
        }

        let bigram_end = cjk_ngram::emit_bigram_overlay(text, offset_base, position_base, out);
        (position_base + a_count as u32).max(bigram_end)
    }
}

/// Errors returned when a JP dictionary file cannot be loaded.
#[derive(Debug, thiserror::Error)]
pub enum DictLoadError {
    #[error("failed to read JP dictionary at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("sudachi rejected JP dictionary at {path:?}: {source}")]
    Sudachi {
        path: PathBuf,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

#[cfg(test)]
mod tests;
