// COPIED FROM crates/oneiron-retrieval/src/analyzer/chinese.rs @ fc850abbb26
//! Chinese analyzer.
//!
//! Per plan §7: jieba-rs search-mode segmentation when a user-supplied
//! jieba dict is discoverable (plan §2.3 disallows shipping a default
//! Chinese dict — license constraints), with a Han bigram overlay on the
//! `CjkNgram` channel. When no dict is discoverable (Portable mode),
//! defers to [`cjk_ngram::analyze`] so Chinese text still tokenizes.
//!
//! jieba emits tokens with **character** (code-point) positions. Plan §3.3
//! requires a char→byte table per field so our emitted tokens always have
//! byte-accurate `byte_start` / `byte_end` into the caller's original UTF-8.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use jieba_rs::{Jieba, TokenizeMode};

use super::manifest::{AnalyzerAssetManifest, AnalyzerMode};
use super::token::{AnalyzerChannel, Token, TokenKind};
use super::{Dictionary, cjk_ngram};

pub const DICT_FILENAME: &str = "jieba.dict.utf8";
pub const DICT_SUBDIR: &str = "zh";
/// Identity recorded in the manifest when a Chinese dict is loaded. The
/// license is "user-supplied" on purpose — plan §2.3 disallows shipping a
/// default ZH dict, so the asset-policy gate (tests/analyzer_asset_policy.rs)
/// treats any discovered ZH asset as a soft warning, not a hard allow.
const ZH_ASSET_NAME: &str = "jieba-user-dict";
const ZH_ASSET_LICENSE: &str = "user-supplied";

/// Chinese analyzer. Cheaply cloneable — internal Jieba is `Arc`-shared.
#[derive(Clone)]
pub struct ChineseAnalyzer {
    dictionary: Option<Dictionary<Arc<Jieba>>>,
}

impl std::fmt::Debug for ChineseAnalyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChineseAnalyzer")
            .field("mode", &self.mode())
            .field("dict_path", &self.dict_path())
            .finish()
    }
}

impl ChineseAnalyzer {
    pub fn portable() -> Self {
        Self { dictionary: None }
    }

    /// Walk `search_paths` in order and load the first
    /// `<path>/zh/jieba.dict.utf8` found. Returns Portable if none.
    pub fn discover(search_paths: &[PathBuf]) -> Result<Self, DictLoadError> {
        match super::find_dictionary(search_paths, DICT_SUBDIR, DICT_FILENAME) {
            Some(path) => Self::with_dict(&path),
            None => Ok(Self::portable()),
        }
    }

    /// Build a Chinese analyzer around a specific jieba dict file.
    pub fn with_dict(path: &Path) -> Result<Self, DictLoadError> {
        let file = std::fs::File::open(path).map_err(|e| DictLoadError::Io {
            path: path.to_path_buf(),
            source: e,
        })?;
        let mut reader = std::io::BufReader::new(file);
        let jieba = Jieba::with_dict(&mut reader).map_err(|e| DictLoadError::Jieba {
            path: path.to_path_buf(),
            source: Box::new(e),
        })?;
        let asset = AnalyzerAssetManifest::probe_file(
            ZH_ASSET_NAME,
            "unknown",
            ZH_ASSET_LICENSE,
            None,
            path,
        )
        .map_err(|e| DictLoadError::Io {
            path: path.to_path_buf(),
            source: e,
        })?;
        Ok(Self {
            dictionary: Some(Dictionary {
                engine: Arc::new(jieba),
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

    /// Analyze `text` as Chinese and append tokens to `out`.
    ///
    /// Morphological path (dict present):
    /// * jieba search-mode words → `Surface` tokens at positions 0..N
    /// * script-safe Han character bigrams → `CjkNgram` overlay tokens
    ///   (always emitted regardless of morphological mode per plan §7)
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
        let c2b = char_to_byte_table(text);
        let mut position = position_base;
        for t in dict.engine.tokenize(text, TokenizeMode::Search, true) {
            let start = offset_base + c2b.byte_of_char(t.start) as u32;
            let end = offset_base + c2b.byte_of_char(t.end) as u32;
            out.push(Token::new(
                t.word,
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

/// Precomputed translation between UTF-8 byte offsets and char (code point)
/// indices. Built once per text slice and consulted whenever jieba-emitted
/// character positions need to be mapped back to byte offsets (plan §3.3).
pub struct CharByteTable {
    /// `byte_of_char[i]` = byte offset of the i-th char start.
    /// Length = char_count + 1 (last entry = input byte length).
    byte_of_char: Vec<usize>,
}

impl CharByteTable {
    pub fn byte_of_char(&self, char_idx: usize) -> usize {
        self.byte_of_char[char_idx]
    }

    pub fn char_count(&self) -> usize {
        self.byte_of_char.len().saturating_sub(1)
    }
}

pub fn char_to_byte_table(text: &str) -> CharByteTable {
    let mut byte_of_char: Vec<usize> = Vec::with_capacity(text.len() + 1);
    for (b, _) in text.char_indices() {
        byte_of_char.push(b);
    }
    byte_of_char.push(text.len());
    CharByteTable { byte_of_char }
}

/// Errors returned when a Chinese dictionary file cannot be loaded.
#[derive(Debug, thiserror::Error)]
pub enum DictLoadError {
    #[error("failed to read ZH dictionary at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("jieba rejected ZH dictionary at {path:?}: {source}")]
    Jieba {
        path: PathBuf,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

#[cfg(test)]
mod tests {}
