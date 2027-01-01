// COPIED FROM crates/oneiron-retrieval/src/analyzer/mod.rs @ fc850abbb26
//! Each script run is analyzed independently. The manifest binds a text index
//! to the exact dictionary bytes and normalization rules used to produce it.

pub mod chinese;
pub mod cjk_ngram;
pub mod detect;
pub(crate) mod emoji;
pub mod icu;
pub mod japanese;
pub(crate) mod khmer;
pub mod korean;
pub mod latin;
pub mod manifest;
pub mod normalize;
pub mod script;
pub mod token;
pub mod vietnamese;
pub(crate) mod zawgyi;

use std::collections::HashSet;
use std::path::PathBuf;

pub use detect::DETECT_WINDOW_BYTES;
pub use manifest::{
    ANALYZER_VERSION, AnalyzerAssetManifest, AnalyzerManifest, AnalyzerMode, LangPolicy,
    NormalizationPolicy, canonical_hash, canonical_hash_hex, canonical_json,
};
pub use normalize::NormalizedText;
pub use script::{ScriptClass, ScriptRun, ScriptRunSplitter};
pub use token::{AnalyzerChannel, AnalyzerContext, LanguageHint, Token, TokenKind};

use chinese::ChineseAnalyzer;
use japanese::JapaneseAnalyzer;
use korean::KoreanAnalyzer;

// A loaded engine, its origin and its fingerprint must always change together.
#[derive(Clone)]
struct Dictionary<T> {
    engine: T,
    path: PathBuf,
    asset: AnalyzerAssetManifest,
}

fn find_dictionary(search_paths: &[PathBuf], lang: &str, file: &str) -> Option<PathBuf> {
    search_paths
        .iter()
        .map(|root| root.join(lang).join(file))
        .find(|path| path.is_file())
}

/// Routes each script run to the appropriate language analyzer.
#[derive(Debug, Clone)]
pub struct MultilingualAnalyzer {
    splitter: ScriptRunSplitter,
    japanese: JapaneseAnalyzer,
    chinese: ChineseAnalyzer,
    korean: KoreanAnalyzer,
    normalization: NormalizationPolicy,
}

impl MultilingualAnalyzer {
    /// Build without loading any dictionaries.
    pub fn portable() -> Self {
        Self {
            splitter: ScriptRunSplitter::new(),
            japanese: JapaneseAnalyzer::portable(),
            chinese: ChineseAnalyzer::portable(),
            korean: KoreanAnalyzer::portable(),
            normalization: NormalizationPolicy::default(),
        }
    }

    /// Build an analyzer by probing `search_paths` for each per-lang dict.
    /// Returns an error only when a dict file is present but fails to load
    /// (corrupt / wrong format). A missing dict silently downgrades that
    /// lang to Portable.
    pub fn discover(search_paths: &[PathBuf]) -> Result<Self, DiscoverError> {
        let japanese = JapaneseAnalyzer::discover(search_paths)
            .map_err(|source| DiscoverError::Japanese { source })?;
        let chinese = ChineseAnalyzer::discover(search_paths)
            .map_err(|source| DiscoverError::Chinese { source })?;
        let korean = KoreanAnalyzer::discover(search_paths)
            .map_err(|source| DiscoverError::Korean { source })?;
        Ok(Self {
            splitter: ScriptRunSplitter::new(),
            japanese,
            chinese,
            korean,
            normalization: NormalizationPolicy::default(),
        })
    }

    pub fn japanese(&self) -> &JapaneseAnalyzer {
        &self.japanese
    }

    pub fn chinese(&self) -> &ChineseAnalyzer {
        &self.chinese
    }

    pub fn korean(&self) -> &KoreanAnalyzer {
        &self.korean
    }

    pub fn normalization(&self) -> &NormalizationPolicy {
        &self.normalization
    }

    /// Analyze `text` and append tokens to `out`. Returns the next unused
    /// position index. Offsets on every emitted token are absolute byte
    /// positions into the caller's `text` — even when normalization
    /// rewrites the input, offsets are remapped back through the
    /// [`NormalizedText`] boundary table (plan §3.3).
    pub fn analyze(&self, text: &str, ctx: &AnalyzerContext, out: &mut Vec<Token>) -> u32 {
        if text.is_empty() {
            return 0;
        }

        // Vietnamese alone needs the original bytes, including their case.
        let normalized = normalize::normalize_with_offset_map(text, &self.normalization);
        let analysis_text = normalized.as_str();

        let runs = self.splitter.runs(analysis_text);
        let mut position: u32 = 0;

        for run in &runs {
            let slice = run.as_slice(analysis_text);
            // An adjacent kana run must not disable English stemming.
            let run_hint = detect::infer_from_script(run.script)
                .or(ctx.language_hint)
                .or_else(|| match run.script {
                    ScriptClass::Latin | ScriptClass::Cyrillic | ScriptClass::Han => {
                        detect::detect_with_whichlang(slice)
                    }
                    _ => None,
                });
            if run.script == ScriptClass::Latin && run_hint == Some(LanguageHint::Vi) {
                let start = normalized.remap(run.byte_start);
                let end = normalized.remap_end(run.byte_end);
                let original = &text[start as usize..end as usize];
                position = vietnamese::analyze(original, start, position, out);
                continue;
            }
            let run_start = out.len();
            position = self.dispatch_run(run, slice, run_hint, ctx.query_mode, position, out);
            if !normalized.is_unchanged() {
                for tok in &mut out[run_start..] {
                    tok.byte_start = normalized.remap(tok.byte_start);
                    tok.byte_end = normalized.remap_end(tok.byte_end);
                }
            }
        }

        position
    }

    fn dispatch_run(
        &self,
        run: &ScriptRun,
        slice: &str,
        hint: Option<LanguageHint>,
        query_mode: bool,
        position_base: u32,
        out: &mut Vec<Token>,
    ) -> u32 {
        let offset_base = run.byte_start;

        match run.script {
            ScriptClass::Hiragana | ScriptClass::Katakana => {
                self.japanese
                    .analyze(slice, offset_base, position_base, query_mode, out)
            }
            ScriptClass::Hangul => {
                self.korean
                    .analyze(slice, offset_base, position_base, query_mode, out)
            }
            ScriptClass::Han => {
                self.dispatch_han(slice, offset_base, position_base, hint, query_mode, out)
            }
            ScriptClass::Latin | ScriptClass::Cyrillic | ScriptClass::Greek => {
                latin::analyze(slice, offset_base, position_base, hint, query_mode, out)
            }
            ScriptClass::Arabic
            | ScriptClass::Hebrew
            | ScriptClass::Thai
            | ScriptClass::Lao
            | ScriptClass::Khmer
            | ScriptClass::Myanmar
            | ScriptClass::Devanagari
            | ScriptClass::Tamil
            | ScriptClass::Common
            | ScriptClass::Other => icu::analyze(slice, offset_base, position_base, out),
        }
    }

    /// A Japanese or Chinese hint wins even if only the other dictionary is
    /// available. Unhinted Han uses all available dictionaries.
    fn dispatch_han(
        &self,
        slice: &str,
        offset_base: u32,
        position_base: u32,
        hint: Option<LanguageHint>,
        query_mode: bool,
        out: &mut Vec<Token>,
    ) -> u32 {
        let (ja, zh) = match hint {
            Some(LanguageHint::Ja) => (true, false),
            Some(LanguageHint::Zh) => (false, true),
            _ => (
                self.japanese.asset_manifest().is_some(),
                self.chinese.asset_manifest().is_some(),
            ),
        };
        match (ja, zh) {
            (true, true) => self.dual_han(slice, offset_base, position_base, query_mode, out),
            (true, false) => {
                self.japanese
                    .analyze(slice, offset_base, position_base, query_mode, out)
            }
            (false, true) => {
                self.chinese
                    .analyze(slice, offset_base, position_base, query_mode, out)
            }
            (false, false) => cjk_ngram::analyze(slice, offset_base, position_base, out),
        }
    }

    /// Both dicts' analyses of one ambiguous Han run (FIX 8632): Sudachi's
    /// tokens, then each jieba token Sudachi did not already emit on the same
    /// channel and span. Both start at `position_base` as parallel readings
    /// of the run, each with its own offsets; the run ends at the later of
    /// their next positions.
    fn dual_han(
        &self,
        slice: &str,
        offset_base: u32,
        position_base: u32,
        query_mode: bool,
        out: &mut Vec<Token>,
    ) -> u32 {
        let start = out.len();
        let japanese_end =
            self.japanese
                .analyze(slice, offset_base, position_base, query_mode, out);
        let mut chinese = Vec::new();
        let chinese_end =
            self.chinese
                .analyze(slice, offset_base, position_base, query_mode, &mut chinese);
        let emitted: HashSet<_> = out[start..].iter().map(span_key).collect();
        chinese.retain(|token| !emitted.contains(&span_key(token)));
        out.extend(chinese);
        japanese_end.max(chinese_end)
    }

    /// A dictionary swap changes the manifest hash and requires a reindex.
    pub fn manifest(&self) -> AnalyzerManifest {
        let langs = [
            ("ja", self.japanese.asset_manifest()),
            ("zh", self.chinese.asset_manifest()),
            ("ko", self.korean.asset_manifest()),
            ("*", None),
        ]
        .into_iter()
        .map(|(lang, asset)| {
            let policy = LangPolicy {
                mode: AnalyzerMode::for_asset(asset),
                dict: asset.cloned(),
            };
            (lang.to_owned(), policy)
        })
        .collect();

        AnalyzerManifest {
            analyzer_version: ANALYZER_VERSION.into(),
            normalization: self.normalization.clone(),
            langs,
            channels: AnalyzerChannel::ALL_V1
                .iter()
                .map(|c| c.as_str().to_string())
                .collect(),
            stemmer_langs: latin::STEMMERS
                .iter()
                .map(|(lang, _)| lang.as_bcp47().to_owned())
                .collect(),
        }
    }
}

/// A token's channel, term and span: what makes two analyses' tokens one.
fn span_key(token: &Token) -> (AnalyzerChannel, &str, u32, u32) {
    (
        token.channel,
        &*token.term,
        token.byte_start,
        token.byte_end,
    )
}

impl Default for MultilingualAnalyzer {
    fn default() -> Self {
        Self::portable()
    }
}

/// Errors returned from [`MultilingualAnalyzer::discover`] when a dict
/// file exists on disk but fails to load. Missing dicts are not errors —
/// they silently downgrade the affected lang to Portable.
#[derive(Debug, thiserror::Error)]
pub enum DiscoverError {
    #[error("japanese dict load failed: {source}")]
    Japanese {
        #[source]
        source: japanese::DictLoadError,
    },
    #[error("chinese dict load failed: {source}")]
    Chinese {
        #[source]
        source: chinese::DictLoadError,
    },
    #[error("korean dict load failed: {source}")]
    Korean {
        #[source]
        source: korean::DictLoadError,
    },
}

#[cfg(test)]
mod tests;
