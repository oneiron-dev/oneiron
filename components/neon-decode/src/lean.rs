//! Lean pure-Rust `tokenizer.json` loader, encoder and streaming decoder.
//!
//! This module is part of the `neon_decode` crate. It loads a Hugging Face
//! `tokenizer.json` document once and encodes text to token ids, with no
//! network access, no C/C++ code, and no regular-expression engine crate.
//!
//! # Scope
//!
//! * Models: `BPE` (including byte-fallback BPE such as Gemma-4) and
//!   `Unigram` (including byte-fallback Unigram). Other model types are
//!   refused at load time.
//! * Added tokens (special and non-special) are matched before the model
//!   and emitted directly, honouring `single_word`, `lstrip`, `rstrip`
//!   and the `normalized` flag (tokens with `normalized: false` match the
//!   raw text; tokens with `normalized: true` match after the normalizer).
//! * Normalizers: identity/`null`, `Lowercase`, `Uppercase`, `Strip`,
//!   `Replace` (literal strings and a small set of `Regex` patterns),
//!   `Sequence`, and `NFC`/`NFD`/`NFKC`/`NFKD` through the
//!   `unicode-normalization` crate (required for the real Qwen3/Qwen3.5
//!   `{"type": "NFC"}` normalizer).
//! * Pre-tokenizers: `ByteLevel`, `WhitespaceSplit`/`Whitespace`,
//!   `Metaspace`, `Split` (literal patterns, simple character-class
//!   patterns, and the GPT-2/Qwen family of regex patterns — implemented
//!   directly, see below), `CharDelimiterSplit`, `Digits`, `Punctuation`,
//!   `BertPreTokenizer`, and `Sequence` (the `pretokenizers` key used by
//!   current files and the older `sequence` key are both accepted).
//! * The `post_processor` is intentionally ignored: encoding a chat
//!   prompt adds no BOS/EOS. Chat templates already spell out any special
//!   tokens (for example Gemma `<bos>` at the start of the rendered
//!   prompt), and those arrive here as added tokens in the text itself.
//! * `truncation` and `padding` are ignored. `decoder` is validated at load:
//!   ByteLevel, ByteFallback, Fuse, literal Replace, Strip, Metaspace and
//!   Sequence. No decoder means space-join, as in the stock tokenizer.
//!
//! # The GPT/Qwen pre-tokenizer pattern without a regex engine
//!
//! The Qwen3/Qwen3.5 (and GPT-2/cl100k-style) pattern is recognised by
//! shape at load time and executed by a dedicated matcher
//! ([`gpt_match_len`]) that reproduces the regex alternation order:
//! contractions, letters (with the pattern's optional one-character
//! prefix), numbers (with the pattern's grouping: a single digit for
//! Qwen3/Qwen3.5, `{1,3}`, or unbounded, and an optional leading space
//! in the GPT-2 form), punctuation/symbols (with optional leading space
//! and, in the Qwen form, trailing newlines), then the whitespace
//! alternatives `\s*[\r\n]+`, `\s+(?!\S)` (which leaves the last space
//! attached to the following word) and `\s+`. Any other regex pattern
//! is refused at load time rather than guessed at.
//!
//! `\p{L}`, `\p{M}` and `\p{N}` use Unicode general categories; the
//! broader Alphabetic property would wrongly merge Thai vowel marks.
//!
//! # Limitations (fail loudly, never silently guess)
//!
//! * `Precompiled` normalizers (a serialized charsmap trie) and any
//!   other unknown normalizer/pre-tokenizer/model type: `load` errors.
//! * BPE `dropout` other than `null`/`0`, and non-empty
//!   `continuing_subword_prefix`/`end_of_word_suffix`: `load` errors.
//! * Unknown `Split`/`Replace` regex patterns: `load` errors.
//! * A BPE symbol that is neither in the vocabulary (after merges),
//!   nor byte-fallback encodable, nor covered by an unk token:
//!   `encode` errors.
//! * Offsets are not computed; only token ids are produced, which is
//!   all the seam needs.
//!
//! No regex engine, offsets, model data or network features. BPE merges
//! operate on vocabulary IDs and use a rank/position priority queue.

mod decoder;
pub use decoder::StreamDecoder;

use unicode_general_category::{get_general_category as category, GeneralCategory as Category};
use std::collections::HashMap;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

/// A loaded `tokenizer.json` encoder and decoder. See the module documentation for
/// the supported scope.
///
/// `encode` adds nothing around the text: no BOS, no EOS, no padding.
/// Special tokens appear in the output only when they appear in the
/// input text (as added tokens).
pub struct Tokenizer {
    added_tokens: Vec<AddedToken>,
    /// Every id of the added-token array, special or not, taken before the dedup of contents below (B3 of the
    /// exact-memory mode as answer 29 N3 restates it); for a GGUF, every token of type CONTROL or USER_DEFINED.
    /// Ascending, each once.
    added_token_ids: Vec<u32>,
    normalizer: Normalizer,
    pre_tokenizer: Option<PreTokenizer>,
    model: Model,
    decoder: decoder::Decoder,
}

impl Tokenizer {
    /// Build directly from the GGUF records. CONTROL and USER_DEFINED pieces
    /// are both atomic on input; only CONTROL is suppressed on display.
    #[cfg(feature = "qwen35")]
    pub(crate) fn qwen35(gguf: &neon_decode_qwen35_gguf::Model) -> crate::Result<Self> {
        let count = gguf.hp.vocab;
        if gguf.tokens.len() != count || gguf.token_types.len() != count {
            return Err("qwen35 vocabulary length".into());
        }
        let mut vocab = HashMap::with_capacity(count);
        let mut added_tokens: Vec<AddedToken> = Vec::new();
        for (i, text) in gguf.tokens.iter().enumerate() {
            let id = u32::try_from(i).map_err(|_| "vocabulary overflow")?;
            if text.is_empty() || vocab.insert(text.clone(), id).is_some() {
                return Err("empty or duplicate GGUF token".into());
            }
            let kind = gguf.token_types[i];
            if matches!(kind, 3 | 4) {
                added_tokens.push(AddedToken {
                    id, content: text.clone(), special: kind == 3,
                    single_word: false, lstrip: false, rstrip: false, normalized: false,
                });
            }
        }
        let mut merges = HashMap::with_capacity(gguf.merges.len());
        for (rank, record) in gguf.merges.iter().enumerate() {
            let (a, b) = record.split_once(' ').ok_or("malformed GGUF merge")?;
            let pair = (*vocab.get(a).ok_or("left GGUF merge ID")?,
                        *vocab.get(b).ok_or("right GGUF merge ID")?);
            let out = *vocab.get(&format!("{a}{b}")).ok_or("GGUF merge output ID")?;
            merges.entry(pair).or_insert((u32::try_from(rank).map_err(|_| "rank overflow")?, out));
        }
        let model = Model::Bpe(BpeModel { vocab, merges, unk_id: None,
            fuse_unk: false, ignore_merges: false, byte_fallback: false });
        let decoder = decoder::Decoder::load(Some(&serde_json::json!({"type":"ByteLevel"})),
                                              &model, &added_tokens)?;
        let split = PreTokenizer::Split {
            pattern: SplitPattern::Gpt(classify_gpt_pattern(QWEN_M).ok_or("Qwen split")?),
            behavior: SplitBehavior::Isolated, invert: false,
        };
        let bytes = PreTokenizer::ByteLevel { add_prefix_space: false, use_regex: false };
        let added_token_ids = added_tokens.iter().map(|t| t.id).collect();
        Ok(Self { decoder, added_tokens, added_token_ids, normalizer: Normalizer::Identity,
            pre_tokenizer: Some(PreTokenizer::Sequence(vec![split, bytes])), model })
    }

    /// Load a tokenizer from the bytes of a `tokenizer.json` file.
    ///
    /// Returns `Err` (a message string) for invalid JSON and for any
    /// construct outside the supported scope listed in the module
    /// documentation; unsupported files fail here, at load, rather
    /// than producing wrong ids at encode time.
    pub fn load(json: &[u8]) -> crate::Result<Self> {
        let root: Value = serde_json::from_slice(json)
            .map_err(|e| format!("lean tokenizer: invalid tokenizer.json: {e}"))?;
        let obj = root
            .as_object()
            .ok_or_else(|| "lean tokenizer: tokenizer.json root must be a JSON object".to_string())?;
        let model_value = obj
            .get("model")
            .ok_or_else(|| "lean tokenizer: missing \"model\"".to_string())?;
        let model = parse_model(model_value)?;
        let normalizer = match obj.get("normalizer") {
            None | Some(Value::Null) => Normalizer::Identity,
            Some(v) => parse_normalizer(v)?,
        };
        let pre_tokenizer = match obj.get("pre_tokenizer") {
            None | Some(Value::Null) => None,
            Some(v) => Some(parse_pre_tokenizer(v)?),
        };
        let mut added_tokens = parse_added_tokens(obj.get("added_tokens"), &model)?;
        let mut added_token_ids: Vec<u32> = added_tokens.iter().map(|t| t.id).collect();
        added_token_ids.sort_unstable();
        added_token_ids.dedup();
        let mut seen = std::collections::HashSet::new();
        added_tokens.retain(|t| seen.insert(t.content.clone()));
        let decoder = decoder::Decoder::load(obj.get("decoder"), &model, &added_tokens)?;
        Ok(Self {
            decoder,
            added_tokens,
            added_token_ids,
            normalizer,
            pre_tokenizer,
            model,
        })
    }

    /// Every id of the added-token array before the dedup of contents (GGUF: every CONTROL or USER_DEFINED
    /// token), ascending.
    pub fn added_token_ids(&self) -> &[u32] { &self.added_token_ids }

    /// One more than the largest id the decoder or the added-token array knows (an added token dropped by the
    /// dedup of contents keeps its id in the table).
    pub fn vocab_len(&self) -> usize {
        self.decoder.vocab_len().max(self.added_token_ids.last().map_or(0, |&id| id as usize + 1))
    }

    /// Whether the decoder chain gives every token's bytes in mid-sequence context on its own; the reason if
    /// it does not (see [`Tokenizer::continuation_bytes`]).
    pub fn continuation_chain(&self) -> crate::Result<()> { self.decoder.continuation_chain() }

    /// Append to `out` the exact bytes token `id` adds to the decoded text in mid-sequence context: inside a
    /// run, never as the first token of a sequence (a Metaspace replacement is a space there), raw bytes for a
    /// byte-level piece or a byte-fallback token (no U+FFFD for half a character). `Inexact` (nothing appended)
    /// when the chain cannot give them for this token alone; `Absent` for an id no token has.
    pub fn continuation_bytes(&self, id: u32, out: &mut Vec<u8>) -> crate::exact_memory::EntryKind {
        self.decoder.continuation_bytes(id, out)
    }

    /// Encode text to token ids. No BOS/EOS is added (see the module
    /// documentation); an empty string encodes to an empty vector.
    pub fn encode(&self, text: &str) -> crate::Result<Vec<u32>> {
        let mut out: Vec<u32> = Vec::new();
        if text.is_empty() {
            return Ok(out);
        }
        for segment in split_added_tokens(text, &self.added_tokens, false) {
            match segment {
                AddedSegment::Token(id) => out.push(id),
                AddedSegment::Text(s) => self.encode_text_segment(&s, &mut out)?,
            }
        }
        Ok(out)
    }

    /// The first id [`Tokenizer::encode`] gives for `text`, without running the model on the pieces after the
    /// first one that yields an id (exact-memory step A uses only `ids[0]`). The steps up to that piece are those
    /// of `encode`; an error `encode` would meet only in a later piece is not met.
    pub fn encode_first(&self, text: &str) -> crate::Result<Option<u32>> {
        if text.is_empty() {
            return Ok(None);
        }
        for segment in split_added_tokens(text, &self.added_tokens, false) {
            let text = match segment {
                AddedSegment::Token(id) => return Ok(Some(id)),
                AddedSegment::Text(s) => s,
            };
            let normalized = self.normalizer.apply(&text);
            let parts = if self.added_tokens.iter().any(|t| t.normalized) {
                split_added_tokens(&normalized, &self.added_tokens, true)
            } else {
                vec![AddedSegment::Text(normalized)]
            };
            for part in parts {
                let plain = match part {
                    AddedSegment::Token(id) => return Ok(Some(id)),
                    AddedSegment::Text(s) => s,
                };
                if plain.is_empty() {
                    continue;
                }
                let pieces: Vec<String> = match &self.pre_tokenizer {
                    None => vec![plain],
                    Some(pt) => pt.apply(&plain, true),
                };
                for piece in pieces.iter().filter(|p| !p.is_empty()) {
                    if let Some(&id) = self.model.encode(piece)?.first() {
                        return Ok(Some(id));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Normalize one non-added-token segment, extract any
    /// `normalized: true` added tokens from the normalized text, and
    /// encode the remaining pieces through pre-tokenizer and model.
    fn encode_text_segment(&self, text: &str, out: &mut Vec<u32>) -> crate::Result<()> {
        let normalized = self.normalizer.apply(text);
        if self.added_tokens.iter().any(|t| t.normalized) {
            for segment in split_added_tokens(&normalized, &self.added_tokens, true) {
                match segment {
                    AddedSegment::Token(id) => out.push(id),
                    AddedSegment::Text(s) => self.encode_plain_text(&s, out)?,
                }
            }
        } else {
            self.encode_plain_text(&normalized, out)?;
        }
        Ok(())
    }

    fn encode_plain_text(&self, text: &str, out: &mut Vec<u32>) -> crate::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let pieces: Vec<String> = match &self.pre_tokenizer {
            None => vec![text.to_string()],
            Some(pt) => pt.apply(text, out.is_empty()),
        };
        for piece in &pieces {
            if piece.is_empty() {
                continue;
            }
            out.extend(self.model.encode(piece)?);
        }
        Ok(())
    }
}

/// One entry of the `added_tokens` array.
#[derive(Clone, Debug)]
struct AddedToken {
    id: u32,
    content: String,
    special: bool,
    single_word: bool,
    lstrip: bool,
    rstrip: bool,
    normalized: bool,
}

/// A piece of text between added tokens.
enum AddedSegment {
    Text(String),
    Token(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnicodeForm {
    Nfc,
    Nfd,
    Nfkc,
    Nfkd,
}

#[derive(Clone, Debug)]
enum Normalizer {
    Identity,
    Lowercase,
    Uppercase,
    Unicode { form: UnicodeForm },
    Sequence(Vec<Normalizer>),
    Replace { pattern: ReplacePattern, content: String },
    Strip { left: bool, right: bool },
}

#[derive(Clone, Debug)]
enum ReplacePattern {
    Literal(String),
    WhitespaceRuns,
    WhitespaceEach,
    SpaceRuns,
    DigitRuns,
    DigitEach,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrependScheme {
    Always,
    Never,
    First,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SplitBehavior {
    Isolated,
    Removed,
    MergedWithPrevious,
    MergedWithNext,
}

#[derive(Clone, Debug)]
enum PreTokenizer {
    ByteLevel { add_prefix_space: bool, use_regex: bool },
    WhitespaceSplit,
    Metaspace { replacement: String, prepend: PrependScheme, split: bool },
    Split { pattern: SplitPattern, behavior: SplitBehavior, invert: bool },
    CharDelimiterSplit { delimiter: String },
    Digits { individual_digits: bool },
    Punctuation { behavior: SplitBehavior },
    BertPreTokenizer,
    Sequence(Vec<PreTokenizer>),
}

const QWEN_M: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?[\p{L}\p{M}]+|\p{N}| ?[^\s\p{L}\p{M}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";

/// Parameters of the recognised GPT/Qwen-family regex pattern.
#[derive(Clone, Copy, Debug)]
struct GptParams {
    contraction_case_insensitive: bool,
    digits_max: Option<usize>,
    letters_prefix_any: bool,
    include_marks: bool,
    numbers_prefix_space: bool,
    punctuation_trailing_newlines: bool,
    whitespace_newline_alt: bool,
}

/// The parameters of the classic GPT-2 pattern, used internally by
/// `ByteLevel` with `use_regex: true`.
const GPT2_PARAMS: GptParams = GptParams {
    contraction_case_insensitive: false,
    digits_max: None,
    letters_prefix_any: false,
    include_marks: false,
    numbers_prefix_space: true,
    punctuation_trailing_newlines: false,
    whitespace_newline_alt: false,
};

#[derive(Clone, Debug)]
enum SplitPattern {
    Literal(String),
    Gpt(GptParams),
    WhitespaceRuns,
    WhitespaceEach,
    DigitRuns,
    DigitEach,
    DotStar,
}

#[derive(Clone, Debug)]
enum Model {
    Bpe(BpeModel),
    Unigram(UnigramModel),
}

#[derive(Clone, Debug)]
struct BpeModel {
    vocab: HashMap<String, u32>,
    merges: HashMap<(u32,u32), (u32,u32)>,
    unk_id: Option<u32>,
    fuse_unk: bool,
    ignore_merges: bool,
    byte_fallback: bool,
}

#[derive(Clone, Debug)]
struct UnigramModel {
    vocab: HashMap<String, (u32, f64)>,
    unk_id: Option<u32>,
    byte_fallback: bool,
    min_score: f64,
    max_token_chars: usize,
}

// ---------------------------------------------------------------------------
// Small JSON helpers
// ---------------------------------------------------------------------------

fn value_as_u32(v: &Value) -> Option<u32> {
    if let Some(u) = v.as_u64() {
        u32::try_from(u).ok()
    } else if let Some(i) = v.as_i64() {
        u32::try_from(i).ok()
    } else if let Some(f) = v.as_f64() {
        if f.is_finite() && f.fract() == 0.0 && f >= 0.0 && f <= f64::from(u32::MAX) {
            Some(f as u32)
        } else {
            None
        }
    } else {
        None
    }
}

fn get_bool(obj: &serde_json::Map<String, Value>, key: &str, default: bool) -> crate::Result<bool> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("lean tokenizer: field {key:?} must be a boolean")),
    }
}

fn get_string_field(
    obj: &serde_json::Map<String, Value>,
    key: &str,
) -> crate::Result<Option<String>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => Ok(Some(
            v.as_str()
                .ok_or_else(|| format!("lean tokenizer: field {key:?} must be a string"))?
                .to_string(),
        )),
    }
}

/// Truncate a string for inclusion in an error message.
fn trunc_for_error(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

/// True if `s` contains no regex meta characters, so it can be treated
/// as a literal string whether it arrived as a `String` or a `Regex`
/// pattern.
fn is_literal_regex(s: &str) -> bool {
    !s.chars()
        .any(|c| matches!(c, '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'))
}

/// A pattern object decoded from JSON: either a literal string or a
/// regex string that still has to be classified.
#[derive(Clone, Debug)]
enum PatternSpec {
    Literal(String),
    Regex(String),
}

fn parse_pattern_spec(v: &Value) -> crate::Result<PatternSpec> {
    match v {
        Value::String(s) => Ok(PatternSpec::Regex(s.clone())),
        Value::Object(o) => {
            if let Some(r) = o.get("Regex") {
                match r {
                    Value::String(s) => Ok(PatternSpec::Regex(s.clone())),
                    Value::Object(ro) => {
                        let s = ro
                            .get("pat")
                            .or_else(|| ro.get("pattern"))
                            .or_else(|| ro.get("value"))
                            .and_then(|x| x.as_str())
                            .ok_or_else(|| {
                                "lean tokenizer: Regex pattern object has no pattern string"
                                    .to_string()
                            })?;
                        Ok(PatternSpec::Regex(s.to_string()))
                    }
                    _ => Err("lean tokenizer: Regex pattern must be a string".to_string()),
                }
            } else if let Some(sv) = o.get("String") {
                let s = sv
                    .as_str()
                    .ok_or_else(|| "lean tokenizer: String pattern must be a string".to_string())?;
                Ok(PatternSpec::Literal(s.to_string()))
            } else if let Some(s) = o.get("pattern").and_then(|x| x.as_str()) {
                Ok(PatternSpec::Regex(s.to_string()))
            } else {
                Err("lean tokenizer: unsupported pattern object".to_string())
            }
        }
        _ => Err("lean tokenizer: pattern must be a string or an object".to_string()),
    }
}

// ---------------------------------------------------------------------------
// Model parsing
// ---------------------------------------------------------------------------

fn parse_model(v: &Value) -> crate::Result<Model> {
    let obj = v
        .as_object()
        .ok_or_else(|| "lean tokenizer: \"model\" must be an object".to_string())?;
    let ty = obj
        .get("type")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "lean tokenizer: model.type is missing".to_string())?;
    match ty {
        "BPE" => parse_bpe_model(obj),
        "Unigram" => parse_unigram_model(obj),
        other => Err(format!(
            "lean tokenizer: unsupported model type {other:?} (only BPE and Unigram are supported)"
        )),
    }
}

fn parse_bpe_model(obj: &serde_json::Map<String, Value>) -> crate::Result<Model> {
    let vocab_obj = obj
        .get("vocab")
        .and_then(|x| x.as_object())
        .ok_or_else(|| "lean tokenizer: BPE model.vocab must be an object".to_string())?;
    let mut vocab: HashMap<String, u32> = HashMap::with_capacity(vocab_obj.len());
    for (token, id_value) in vocab_obj {
        let id = value_as_u32(id_value).ok_or_else(|| {
            format!("lean tokenizer: BPE vocab id for {token:?} is not an unsigned integer")
        })?;
        vocab.insert(token.clone(), id);
    }
    if vocab.is_empty() {
        return Err("lean tokenizer: BPE vocab is empty".to_string());
    }

    if let Some(d) = obj.get("dropout") {
        if !d.is_null() {
            let f = d
                .as_f64()
                .ok_or_else(|| "lean tokenizer: BPE dropout must be a number or null".to_string())?;
            if f != 0.0 {
                return Err(format!(
                    "lean tokenizer: BPE dropout {f} is not supported (only null/0)"
                ));
            }
        }
    }
    for field in ["continuing_subword_prefix", "end_of_word_suffix"] {
        if let Some(s) = get_string_field(obj, field)? {
            if !s.is_empty() {
                return Err(format!(
                    "lean tokenizer: BPE {field:?} {s:?} is not supported (only empty/null)"
                ));
            }
        }
    }

    let unk_id = resolve_unk_id(obj, &vocab)?;
    let fuse_unk = get_bool(obj, "fuse_unk", false)?;
    let ignore_merges = get_bool(obj, "ignore_merges", false)?;
    let byte_fallback = get_bool(obj, "byte_fallback", false)?;

    let mut merges: HashMap<(u32,u32), (u32,u32)> = HashMap::new();
    if let Some(merges_value) = obj.get("merges") {
        if !merges_value.is_null() {
            let arr = merges_value
                .as_array()
                .ok_or_else(|| "lean tokenizer: BPE merges must be an array".to_string())?;
            for (rank, entry) in arr.iter().enumerate() {
                let (a,b) = parse_merge(entry)?;
                let pair = (*vocab.get(&a).ok_or("missing left merge ID")?,
                            *vocab.get(&b).ok_or("missing right merge ID")?);
                let out = *vocab.get(&(a + &b)).ok_or("missing merged token ID")?;
                merges.entry(pair).or_insert((u32::try_from(rank).map_err(|_| "rank overflow")?,out));
            }
        }
    }

    Ok(Model::Bpe(BpeModel {
        vocab,
        merges,
        unk_id,
        fuse_unk,
        ignore_merges,
        byte_fallback,
    }))
}

fn parse_merge(entry: &Value) -> crate::Result<(String, String)> {
    if let Some(s) = entry.as_str() {
        // Serialized as "left right". Tokens in files using this form
        // (byte-level vocabularies) never contain a literal space, so
        // splitting at the first space is unambiguous there.
        let (a, b) = s
            .split_once(' ')
            .ok_or_else(|| format!("lean tokenizer: BPE merge string {s:?} has no space"))?;
        return Ok((a.to_string(), b.to_string()));
    }
    if let Some(arr) = entry.as_array() {
        if arr.len() != 2 {
            return Err(format!(
                "lean tokenizer: BPE merge array must have 2 entries, got {}",
                arr.len()
            ));
        }
        let a = arr[0]
            .as_str()
            .ok_or_else(|| "lean tokenizer: BPE merge entry must be a string".to_string())?;
        let b = arr[1]
            .as_str()
            .ok_or_else(|| "lean tokenizer: BPE merge entry must be a string".to_string())?;
        return Ok((a.to_string(), b.to_string()));
    }
    if let Some(o) = entry.as_object() {
        let left = merge_object_get(o, &["left", "first", "0", "a"]);
        let right = merge_object_get(o, &["right", "second", "1", "b"]);
        if let (Some(a), Some(b)) = (left, right) {
            return Ok((a, b));
        }
        return Err("lean tokenizer: BPE merge object has no left/right strings".to_string());
    }
    Err("lean tokenizer: unsupported BPE merge entry".to_string())
}

fn merge_object_get(o: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(s) = o.get(*k).and_then(|v| v.as_str()) {
            return Some(s.to_string());
        }
    }
    None
}

/// Resolve the unknown id for a BPE model from `unk_token` (the usual
/// field) or a numeric `unk_id`.
fn resolve_unk_id(
    obj: &serde_json::Map<String, Value>,
    vocab: &HashMap<String, u32>,
) -> crate::Result<Option<u32>> {
    if let Some(s) = get_string_field(obj, "unk_token")? {
        return match vocab.get(&s) {
            Some(id) => Ok(Some(*id)),
            None => Err(format!(
                "lean tokenizer: unk_token {s:?} is not in the vocabulary"
            )),
        };
    }
    if let Some(v) = obj.get("unk_id") {
        if !v.is_null() {
            let id = value_as_u32(v)
                .ok_or_else(|| "lean tokenizer: unk_id is not an unsigned integer".to_string())?;
            if !vocab.values().any(|x| *x == id) {
                return Err(format!(
                    "lean tokenizer: unk_id {id} is not in the vocabulary"
                ));
            }
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn parse_unigram_model(obj: &serde_json::Map<String, Value>) -> crate::Result<Model> {
    let vocab_value = obj
        .get("vocab")
        .ok_or_else(|| "lean tokenizer: Unigram model.vocab is missing".to_string())?;
    let mut vocab: HashMap<String, (u32, f64)> = HashMap::new();
    let mut min_score = f64::INFINITY;
    let mut max_token_chars: usize = 1;

    let push_entry = |token: &str, id: u32, score: f64, vocab: &mut HashMap<String, (u32, f64)>, min_score: &mut f64, max_token_chars: &mut usize| -> crate::Result<()> {
        if !score.is_finite() {
            return Err(format!(
                "lean tokenizer: Unigram score for {token:?} is not finite"
            ));
        }
        if token.is_empty() || vocab.contains_key(token) {
            return Ok(());
        }
        if score < *min_score {
            *min_score = score;
        }
        let chars = token.chars().count();
        if chars > *max_token_chars {
            *max_token_chars = chars;
        }
        vocab.insert(token.to_string(), (id, score));
        Ok(())
    };

    match vocab_value {
        Value::Array(arr) => {
            for (idx, entry) in arr.iter().enumerate() {
                let id = u32::try_from(idx).unwrap_or(u32::MAX);
                let (token, score) = parse_unigram_pair(entry)?;
                push_entry(token.as_str(), id, score, &mut vocab, &mut min_score, &mut max_token_chars)?;
            }
        }
        Value::Object(map) => {
            for (idx, (token, score_value)) in map.iter().enumerate() {
                let id = u32::try_from(idx).unwrap_or(u32::MAX);
                let score = unigram_score_of_value(score_value, token)?;
                push_entry(token, id, score, &mut vocab, &mut min_score, &mut max_token_chars)?;
            }
        }
        _ => {
            return Err(
                "lean tokenizer: Unigram vocab must be an array of [token, score] pairs".to_string(),
            )
        }
    }
    if vocab.is_empty() || !min_score.is_finite() {
        return Err("lean tokenizer: Unigram vocab is empty".to_string());
    }

    let byte_fallback = get_bool(obj, "byte_fallback", false)?;
    let unk_id = resolve_unigram_unk_id(obj, &vocab)?;

    Ok(Model::Unigram(UnigramModel {
        vocab,
        unk_id,
        byte_fallback,
        min_score,
        max_token_chars,
    }))
}

fn parse_unigram_pair(entry: &Value) -> crate::Result<(String, f64)> {
    if let Some(arr) = entry.as_array() {
        if arr.len() < 2 {
            return Err("lean tokenizer: Unigram vocab pair must be [token, score]".to_string());
        }
        let token = arr[0]
            .as_str()
            .ok_or_else(|| "lean tokenizer: Unigram token must be a string".to_string())?;
        let score = arr[1]
            .as_f64()
            .ok_or_else(|| "lean tokenizer: Unigram score must be a number".to_string())?;
        return Ok((token.to_string(), score));
    }
    if let Some(o) = entry.as_object() {
        let token = o
            .get("token")
            .or_else(|| o.get("content"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "lean tokenizer: Unigram vocab object has no token string".to_string())?;
        let score = unigram_score_of_value(
            o.get("score")
                .ok_or_else(|| "lean tokenizer: Unigram vocab object has no score".to_string())?,
            token,
        )?;
        return Ok((token.to_string(), score));
    }
    Err("lean tokenizer: unsupported Unigram vocab entry".to_string())
}

fn unigram_score_of_value(v: &Value, token: &str) -> crate::Result<f64> {
    if let Some(f) = v.as_f64() {
        return Ok(f);
    }
    if let Some(o) = v.as_object() {
        if let Some(f) = o.get("score").and_then(|x| x.as_f64()) {
            return Ok(f);
        }
    }
    Err(format!(
        "lean tokenizer: Unigram score for {token:?} is not a number"
    ))
}

fn resolve_unigram_unk_id(
    obj: &serde_json::Map<String, Value>,
    vocab: &HashMap<String, (u32, f64)>,
) -> crate::Result<Option<u32>> {
    if let Some(v) = obj.get("unk_id") {
        if !v.is_null() {
            let id = value_as_u32(v)
                .ok_or_else(|| "lean tokenizer: Unigram unk_id is not an unsigned integer".to_string())?;
            if !vocab.values().any(|(x, _)| *x == id) {
                return Err(format!(
                    "lean tokenizer: Unigram unk_id {id} is not in the vocabulary"
                ));
            }
            return Ok(Some(id));
        }
    }
    if let Some(s) = get_string_field(obj, "unk_token")? {
        return match vocab.get(&s) {
            Some((id, _)) => Ok(Some(*id)),
            None => Err(format!(
                "lean tokenizer: Unigram unk_token {s:?} is not in the vocabulary"
            )),
        };
    }
    Ok(None)
}

fn model_vocab_id(model: &Model, token: &str) -> Option<u32> {
    match model {
        Model::Bpe(m) => m.vocab.get(token).copied(),
        Model::Unigram(m) => m.vocab.get(token).map(|(id, _)| *id),
    }
}

// ---------------------------------------------------------------------------
// Added tokens
// ---------------------------------------------------------------------------

fn parse_added_tokens(
    value: Option<&Value>,
    model: &Model,
) -> crate::Result<Vec<AddedToken>> {
    let mut out: Vec<AddedToken> = Vec::new();
    let arr = match value {
        None | Some(Value::Null) => return Ok(out),
        Some(Value::Array(a)) => a,
        Some(Value::Object(map)) => {
            // Legacy map form: content -> id.
            for (content, id_value) in map {
                if content.is_empty() {
                    continue;
                }
                let id = value_as_u32(id_value).ok_or_else(|| {
                    format!("lean tokenizer: added token {content:?} id is not an unsigned integer")
                })?;
                out.push(AddedToken {
                    id,
                    content: content.clone(),
                    special: false,
                    single_word: false,
                    lstrip: false,
                    rstrip: false,
                    normalized: false,
                });
            }
            return Ok(out);
        }
        Some(_) => {
            return Err(
                "lean tokenizer: added_tokens must be an array or an object".to_string(),
            )
        }
    };
    for entry in arr {
        if let Some(s) = entry.as_str() {
            if s.is_empty() {
                continue;
            }
            let id = model_vocab_id(model, s).ok_or_else(|| {
                format!("lean tokenizer: added token {s:?} is not in the model vocabulary")
            })?;
            out.push(AddedToken {
                id,
                content: s.to_string(),
                special: false,
                single_word: false,
                lstrip: false,
                rstrip: false,
                normalized: false,
            });
            continue;
        }
        let o = entry
            .as_object()
            .ok_or_else(|| "lean tokenizer: added token entry must be an object".to_string())?;
        let content = o
            .get("content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "lean tokenizer: added token has no content string".to_string())?;
        if content.is_empty() {
            continue;
        }
        let id = match o.get("id") {
            Some(v) if !v.is_null() => value_as_u32(v).ok_or_else(|| {
                format!("lean tokenizer: added token {content:?} id is not an unsigned integer")
            })?,
            _ => model_vocab_id(model, content).ok_or_else(|| {
                format!("lean tokenizer: added token {content:?} has no id and is not in the model vocabulary")
            })?,
        };
        out.push(AddedToken {
            id,
            content: content.to_string(),
            special: get_bool(o, "special", false)?,
            single_word: get_bool(o, "single_word", false)?,
            lstrip: get_bool(o, "lstrip", false)?,
            rstrip: get_bool(o, "rstrip", false)?,
            normalized: get_bool(o, "normalized", false)?,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Normalizer
// ---------------------------------------------------------------------------

fn parse_normalizer(v: &Value) -> crate::Result<Normalizer> {
    if v.is_null() {
        return Ok(Normalizer::Identity);
    }
    let obj = v
        .as_object()
        .ok_or_else(|| "lean tokenizer: normalizer must be an object or null".to_string())?;
    let ty = obj
        .get("type")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "lean tokenizer: normalizer.type is missing".to_string())?;
    match ty {
        "Lowercase" | "lowercase" => Ok(Normalizer::Lowercase),
        "Uppercase" | "uppercase" => Ok(Normalizer::Uppercase),
        "NFC" => Ok(Normalizer::Unicode { form: UnicodeForm::Nfc }),
        "NFD" => Ok(Normalizer::Unicode { form: UnicodeForm::Nfd }),
        "NFKC" => Ok(Normalizer::Unicode { form: UnicodeForm::Nfkc }),
        "NFKD" => Ok(Normalizer::Unicode { form: UnicodeForm::Nfkd }),
        "Sequence" => {
            let seq_value = obj
                .get("sequence")
                .or_else(|| obj.get("normalizers"))
                .ok_or_else(|| "lean tokenizer: normalizer Sequence has no sequence array".to_string())?;
            let arr = seq_value
                .as_array()
                .ok_or_else(|| "lean tokenizer: normalizer Sequence.sequence must be an array".to_string())?;
            let mut seq = Vec::with_capacity(arr.len());
            for entry in arr {
                seq.push(parse_normalizer(entry)?);
            }
            Ok(Normalizer::Sequence(seq))
        }
        "Replace" => {
            let pattern_value = obj
                .get("pattern")
                .ok_or_else(|| "lean tokenizer: Replace normalizer has no pattern".to_string())?;
            let spec = parse_pattern_spec(pattern_value)?;
            let pattern = replace_pattern_from_spec(spec)?;
            let content_value = obj
                .get("content")
                .or_else(|| obj.get("replacement"))
                .ok_or_else(|| "lean tokenizer: Replace normalizer has no content".to_string())?;
            let content = content_value
                .as_str()
                .ok_or_else(|| "lean tokenizer: Replace content must be a string".to_string())?;
            Ok(Normalizer::Replace {
                pattern,
                content: content.to_string(),
            })
        }
        "Strip" => Ok(Normalizer::Strip {
            left: get_bool(obj, "left", true)?,
            right: get_bool(obj, "right", true)?,
        }),
        "Precompiled" => Err(
            "lean tokenizer: Precompiled normalizer (serialized charsmap) is not supported by the lean tokenizer"
                .to_string(),
        ),
        other => Err(format!(
            "lean tokenizer: unsupported normalizer type {other:?}"
        )),
    }
}

fn replace_pattern_from_spec(spec: PatternSpec) -> crate::Result<ReplacePattern> {
    match spec {
        PatternSpec::Literal(s) => {
            if s.is_empty() {
                Err("lean tokenizer: Replace pattern must not be empty".to_string())
            } else {
                Ok(ReplacePattern::Literal(s))
            }
        }
        PatternSpec::Regex(s) => {
            if s == "\\s+" {
                Ok(ReplacePattern::WhitespaceRuns)
            } else if s == "\\s" {
                Ok(ReplacePattern::WhitespaceEach)
            } else if s == " +" {
                Ok(ReplacePattern::SpaceRuns)
            } else if s == "\\d+" || s == "[0-9]+" {
                Ok(ReplacePattern::DigitRuns)
            } else if s == "\\d" || s == "[0-9]" {
                Ok(ReplacePattern::DigitEach)
            } else if is_literal_regex(&s) && !s.is_empty() {
                Ok(ReplacePattern::Literal(s))
            } else {
                Err(format!(
                    "lean tokenizer: unsupported Replace regex pattern {:?}",
                    trunc_for_error(&s, 80)
                ))
            }
        }
    }
}

impl Normalizer {
    fn apply(&self, text: &str) -> String {
        match self {
            Normalizer::Identity => text.to_string(),
            Normalizer::Lowercase => text.to_lowercase(),
            Normalizer::Uppercase => text.to_uppercase(),
            Normalizer::Unicode { form } => match form {
                // A text the quick check proves normalized is its own NFC (most text is): no recomposition.
                UnicodeForm::Nfc if unicode_normalization::is_nfc_quick(text.chars())
                    == unicode_normalization::IsNormalized::Yes => text.to_string(),
                UnicodeForm::Nfc => text.chars().nfc().collect(),
                UnicodeForm::Nfd => text.chars().nfd().collect(),
                UnicodeForm::Nfkc => text.chars().nfkc().collect(),
                UnicodeForm::Nfkd => text.chars().nfkd().collect(),
            },
            Normalizer::Sequence(seq) => {
                let mut current = text.to_string();
                for n in seq {
                    current = n.apply(&current);
                }
                current
            }
            Normalizer::Replace { pattern, content } => pattern.apply_replace(text, content),
            Normalizer::Strip { left, right } => {
                let mut s = text;
                if *left {
                    s = s.trim_start();
                }
                if *right {
                    s = s.trim_end();
                }
                s.to_string()
            }
        }
    }
}

impl ReplacePattern {
    fn apply_replace(&self, text: &str, content: &str) -> String {
        match self {
            ReplacePattern::Literal(pat) => text.replace(pat.as_str(), content),
            ReplacePattern::WhitespaceRuns => replace_char_runs(text, content, &|c: char| c.is_whitespace()),
            ReplacePattern::WhitespaceEach => replace_char_each(text, content, &|c: char| c.is_whitespace()),
            ReplacePattern::SpaceRuns => replace_char_runs(text, content, &|c: char| c == ' '),
            ReplacePattern::DigitRuns => replace_char_runs(text, content, &|c: char| category(c)==Category::DecimalNumber),
            ReplacePattern::DigitEach => replace_char_each(text, content, &|c: char| category(c)==Category::DecimalNumber),
        }
    }
}

fn replace_char_runs(text: &str, content: &str, pred: &dyn Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if pred(c) {
            out.push_str(content);
            while let Some(&next) = chars.peek() {
                if pred(next) {
                    chars.next();
                } else {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn replace_char_each(text: &str, content: &str, pred: &dyn Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if pred(c) {
            out.push_str(content);
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Pre-tokenizer parsing
// ---------------------------------------------------------------------------

fn parse_pre_tokenizer(v: &Value) -> crate::Result<PreTokenizer> {
    if v.is_null() {
        return Err("lean tokenizer: pre-tokenizer sequence entry must not be null".to_string());
    }
    let obj = v
        .as_object()
        .ok_or_else(|| "lean tokenizer: pre_tokenizer must be an object or null".to_string())?;
    let ty = obj
        .get("type")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "lean tokenizer: pre_tokenizer.type is missing".to_string())?;
    match ty {
        "ByteLevel" => Ok(PreTokenizer::ByteLevel {
            add_prefix_space: get_bool(obj, "add_prefix_space", false)?,
            use_regex: get_bool(obj, "use_regex", true)?,
        }),
        "WhitespaceSplit" | "Whitespace" => Ok(PreTokenizer::WhitespaceSplit),
        "Metaspace" => {
            let replacement = match get_string_field(obj, "replacement")? {
                Some(s) => s,
                None => "\u{2581}".to_string(),
            };
            if replacement.is_empty() {
                return Err("lean tokenizer: Metaspace replacement must not be empty".to_string());
            }
            let prepend = parse_prepend_scheme(obj.get("prepend_scheme"))?;
            let split = get_bool(obj, "split", true)?;
            Ok(PreTokenizer::Metaspace {
                replacement,
                prepend,
                split,
            })
        }
        "Split" => {
            let pattern_value = obj
                .get("pattern")
                .ok_or_else(|| "lean tokenizer: Split pre-tokenizer has no pattern".to_string())?;
            let spec = parse_pattern_spec(pattern_value)?;
            let pattern = split_pattern_from_spec(spec)?;
            let behavior = parse_split_behavior(obj.get("behavior"))?;
            let invert = get_bool(obj, "invert", false)?;
            Ok(PreTokenizer::Split {
                pattern,
                behavior,
                invert,
            })
        }
        "CharDelimiterSplit" => {
            let dv = obj
                .get("delimiter")
                .ok_or_else(|| "lean tokenizer: CharDelimiterSplit has no delimiter".to_string())?;
            let delimiter = match dv {
                Value::String(s) => s.clone(),
                _ => {
                    return Err(
                        "lean tokenizer: CharDelimiterSplit delimiter must be a string".to_string(),
                    )
                }
            };
            if delimiter.is_empty() {
                return Err("lean tokenizer: CharDelimiterSplit delimiter must not be empty".to_string());
            }
            Ok(PreTokenizer::CharDelimiterSplit { delimiter })
        }
        "Digits" => Ok(PreTokenizer::Digits {
            individual_digits: get_bool(obj, "individual_digits", true)?,
        }),
        "Punctuation" => Ok(PreTokenizer::Punctuation {
            behavior: parse_split_behavior(obj.get("behavior"))?,
        }),
        "BERTPreTokenizer" | "BertPreTokenizer" | "bert_pre_tokenizer" => {
            Ok(PreTokenizer::BertPreTokenizer)
        }
        "Sequence" => {
            let seq_value = obj
                .get("pretokenizers")
                .or_else(|| obj.get("sequence"))
                .ok_or_else(|| {
                    "lean tokenizer: pre-tokenizer Sequence has no pretokenizers array".to_string()
                })?;
            let arr = seq_value.as_array().ok_or_else(|| {
                "lean tokenizer: pre-tokenizer Sequence.pretokenizers must be an array".to_string()
            })?;
            let mut seq = Vec::with_capacity(arr.len());
            for entry in arr {
                seq.push(parse_pre_tokenizer(entry)?);
            }
            Ok(PreTokenizer::Sequence(seq))
        }
        other => Err(format!(
            "lean tokenizer: unsupported pre-tokenizer type {other:?}"
        )),
    }
}

fn parse_prepend_scheme(v: Option<&Value>) -> crate::Result<PrependScheme> {
    match v {
        None | Some(Value::Null) => Ok(PrependScheme::Always),
        Some(Value::Bool(b)) => Ok(if *b {
            PrependScheme::Always
        } else {
            PrependScheme::Never
        }),
        Some(Value::String(s)) => {
            let lower = s.to_lowercase();
            match lower.as_str() {
                "always" => Ok(PrependScheme::Always),
                "never" => Ok(PrependScheme::Never),
                "first" => Ok(PrependScheme::First),
                other => Err(format!(
                    "lean tokenizer: unsupported Metaspace prepend_scheme {other:?}"
                )),
            }
        }
        Some(_) => Err("lean tokenizer: Metaspace prepend_scheme must be a string".to_string()),
    }
}

fn parse_split_behavior(v: Option<&Value>) -> crate::Result<SplitBehavior> {
    match v {
        None | Some(Value::Null) => Ok(SplitBehavior::Isolated),
        Some(Value::String(s)) => {
            // Files spell these "Isolated"/"MergedWithPrevious" (and
            // older files "isolated"/"merged_with_previous"); compare
            // on the name with case and underscores removed.
            let key: String = s.to_lowercase().chars().filter(|c| *c != '_').collect();
            match key.as_str() {
                "isolated" => Ok(SplitBehavior::Isolated),
                "removed" => Ok(SplitBehavior::Removed),
                "mergedwithprevious" => Ok(SplitBehavior::MergedWithPrevious),
                "mergedwithnext" => Ok(SplitBehavior::MergedWithNext),
                other => Err(format!(
                    "lean tokenizer: unsupported Split behavior {other:?} (from {s:?})"
                )),
            }
        }
        Some(_) => Err("lean tokenizer: Split behavior must be a string".to_string()),
    }
}

fn split_pattern_from_spec(spec: PatternSpec) -> crate::Result<SplitPattern> {
    match spec {
        PatternSpec::Literal(s) => {
            if s.is_empty() {
                Err("lean tokenizer: Split pattern must not be empty".to_string())
            } else {
                Ok(SplitPattern::Literal(s))
            }
        }
        PatternSpec::Regex(s) => {
            if let Some(gpt) = classify_gpt_pattern(&s) {
                return Ok(SplitPattern::Gpt(gpt));
            }
            if s == "\\s+" {
                Ok(SplitPattern::WhitespaceRuns)
            } else if s == "\\s" {
                Ok(SplitPattern::WhitespaceEach)
            } else if s == "\\d+" || s == "[0-9]+" {
                Ok(SplitPattern::DigitRuns)
            } else if s == "\\d" || s == "[0-9]" {
                Ok(SplitPattern::DigitEach)
            } else if s == ".*" || s == ".+" {
                Ok(SplitPattern::DotStar)
            } else if is_literal_regex(&s) && !s.is_empty() {
                Ok(SplitPattern::Literal(s))
            } else {
                Err(format!(
                    "lean tokenizer: unsupported Split regex pattern {:?}",
                    trunc_for_error(&s, 80)
                ))
            }
        }
    }
}

/// Recognise the GPT-2/Qwen family of pre-tokenizer regex patterns by
/// shape and collect the parameters the dedicated matcher needs.
/// Returns `None` for anything else (the caller then tries the simple
/// patterns or refuses the file).
fn classify_gpt_pattern(s: &str) -> Option<GptParams> {
    const QWEN: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";
    const GPT2: &str = r"'s|'t|'re|'ve|'m|'ll|'d| ?\p{L}+| ?\p{N}+| ?[^\s\p{L}\p{N}]+|\s+(?!\S)|\s+";
    if s==GPT2 { return Some(GPT2_PARAMS); }
    let digits_max = if s==QWEN || s==QWEN_M { Some(1) }
        else if s==QWEN.replace(r"|\p{N}|", r"|\p{N}{1,3}|") { Some(3) }
        else { return None };
    Some(GptParams {
        contraction_case_insensitive: s.starts_with("(?i:"),
        digits_max,
        letters_prefix_any: s.contains("[^\\r\\n"),
        include_marks: s.contains("\\p{M}"),
        numbers_prefix_space: s.contains(" ?\\p{N}"),
        punctuation_trailing_newlines: s.contains("]+[\\r\\n]*"),
        whitespace_newline_alt: s.contains("\\s*[\\r\\n]+"),
    })
}

// ---------------------------------------------------------------------------
// Added-token splitting
// ---------------------------------------------------------------------------

fn token_is_better(new: &AddedToken, current: &AddedToken) -> bool {
    if new.content.len() != current.content.len() {
        return new.content.len() > current.content.len();
    }
    if new.special != current.special {
        return new.special;
    }
    new.id < current.id
}

fn single_word_ok(text: &str, start: usize, end: usize, token: &AddedToken) -> bool {
    if !token.single_word {
        return true;
    }
    // Rust regex \w = Alphabetic + marks + decimal digits + connector
    // punctuation + join controls. OtherNumber (e.g. ²) isn't a word digit.
    let is_word = |c: char| c.is_alphabetic() || matches!(c, '\u{200c}' | '\u{200d}') ||
        matches!(category(c), Category::DecimalNumber | Category::ConnectorPunctuation |
            Category::NonspacingMark | Category::SpacingMark | Category::EnclosingMark);
    if let Some(prev) = text[..start].chars().next_back() {
        if is_word(prev) {
            return false;
        }
    }
    if let Some(next) = text[end..].chars().next() {
        if is_word(next) {
            return false;
        }
    }
    true
}

/// Split `text` around added tokens of one stage (`normalized_stage`
/// selects `normalized: false` tokens matched on raw text, or
/// `normalized: true` tokens matched on normalized text). Matching is
/// leftmost; at any position the longest content wins (then special
/// over non-special, then the smaller id), which makes overlapping
/// tokens such as `<tool_call>` inside a longer special deterministic.
fn split_added_tokens(
    text: &str,
    added: &[AddedToken],
    normalized_stage: bool,
) -> Vec<AddedSegment> {
    let toks: Vec<&AddedToken> = added
        .iter()
        .filter(|t| t.normalized == normalized_stage && !t.content.is_empty())
        .collect();
    if toks.is_empty() {
        if text.is_empty() {
            return Vec::new();
        }
        return vec![AddedSegment::Text(text.to_string())];
    }

    // A position can start a match only with the first byte of some token's content.
    let mut first_bytes = [false; 256];
    for tok in &toks {
        first_bytes[tok.content.as_bytes()[0] as usize] = true;
    }
    let mut segments: Vec<AddedSegment> = Vec::new();
    let mut text_start: usize = 0;
    let mut scan_pos: usize = 0;
    while scan_pos < text.len() {
        let mut found: Option<(usize, &AddedToken)> = None;
        for (rel, _) in text[scan_pos..].char_indices() {
            let pos = scan_pos + rel;
            if !first_bytes[text.as_bytes()[pos] as usize] {
                continue;
            }
            let mut best_at_pos: Option<&AddedToken> = None;
            for tok in &toks {
                if !text[pos..].starts_with(tok.content.as_str()) {
                    continue;
                }
                let replace = match best_at_pos {
                    None => true,
                    Some(cur) => token_is_better(tok, cur),
                };
                if replace {
                    best_at_pos = Some(tok);
                }
            }
            if let Some(tok) = best_at_pos {
                found = Some((pos, tok));
                break;
            }
        }
        let (pos, tok) = match found {
            Some(x) => x,
            None => break,
        };
        // Stock applies the boundary check *after* leftmost-longest
        // selection. A rejected match still consumes the search span; it
        // must not expose a shorter overlapping added token.
        if !single_word_ok(text, pos, pos + tok.content.len(), tok) {
            scan_pos = pos + tok.content.len();
            continue;
        }
        let mut preceding = &text[text_start..pos];
        if tok.lstrip {
            preceding = preceding.trim_end();
        }
        if !preceding.is_empty() {
            segments.push(AddedSegment::Text(preceding.to_string()));
        }
        segments.push(AddedSegment::Token(tok.id));
        let mut next_start = pos + tok.content.len();
        if tok.rstrip {
            while next_start < text.len() {
                let c = text[next_start..].chars().next().unwrap_or('\0');
                if c.is_whitespace() {
                    next_start += c.len_utf8();
                } else {
                    break;
                }
            }
        }
        text_start = next_start;
        scan_pos = next_start;
    }
    if text_start < text.len() {
        segments.push(AddedSegment::Text(text[text_start..].to_string()));
    }
    segments
}

// ---------------------------------------------------------------------------
// Pre-tokenizer application
// ---------------------------------------------------------------------------

impl PreTokenizer {
    fn apply(&self, text: &str, at_start: bool) -> Vec<String> {
        match self {
            PreTokenizer::ByteLevel {
                add_prefix_space,
                use_regex,
            } => apply_byte_level(text, *add_prefix_space, *use_regex),
            PreTokenizer::WhitespaceSplit => text
                .split_whitespace()
                .map(|s| s.to_string())
                .collect(),
            PreTokenizer::Metaspace {
                replacement,
                prepend,
                split,
            } => apply_metaspace(text, replacement.as_str(), *prepend, *split, at_start),
            PreTokenizer::Split {
                pattern,
                behavior,
                invert,
            } => apply_split(text, pattern, *behavior, *invert),
            PreTokenizer::CharDelimiterSplit { delimiter } => text
                .split(delimiter.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect(),
            PreTokenizer::Digits { individual_digits } => {
                apply_digits(text, *individual_digits)
            }
            PreTokenizer::Punctuation { behavior } => {
                if text.is_empty() {
                    return Vec::new();
                }
                let matches = class_spans(text, &|c: char| is_punctuation_char(c), false);
                split_with_matches(text, &matches, *behavior, false)
            }
            PreTokenizer::BertPreTokenizer => apply_bert(text),
            PreTokenizer::Sequence(seq) => {
                if text.is_empty() {
                    return Vec::new();
                }
                let mut pieces: Vec<String> = vec![text.to_string()];
                for sub in seq {
                    let mut next: Vec<String> = Vec::new();
                    for (i,piece) in pieces.iter().enumerate() {
                        next.extend(sub.apply(piece, at_start && i==0));
                    }
                    pieces = next;
                    if pieces.is_empty() {
                        break;
                    }
                }
                pieces
            }
        }
    }
}

fn is_punctuation_char(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace()
}

fn apply_bert(text: &str) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            if !current.is_empty() {
                pieces.push(std::mem::take(&mut current));
            }
        } else if is_punctuation_char(c) {
            if !current.is_empty() {
                pieces.push(std::mem::take(&mut current));
            }
            pieces.push(c.to_string());
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    pieces
}

fn apply_digits(text: &str, individual_digits: bool) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_is_digit: Option<bool> = None;
    for c in text.chars() {
        let digit = c.is_numeric();
        if individual_digits && digit {
            if !current.is_empty() {
                pieces.push(std::mem::take(&mut current));
                current_is_digit = None;
            }
            pieces.push(c.to_string());
            continue;
        }
        match current_is_digit {
            None => {
                current.push(c);
                current_is_digit = Some(digit);
            }
            Some(cur) if cur == digit => {
                current.push(c);
            }
            Some(_) => {
                pieces.push(std::mem::take(&mut current));
                current.push(c);
                current_is_digit = Some(digit);
            }
        }
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    pieces
}

fn class_spans(text: &str, pred: &dyn Fn(char) -> bool, each: bool) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i: usize = 0;
    while i < chars.len() {
        if pred(chars[i].1) {
            let start = chars[i].0;
            if each {
                spans.push((start, start + chars[i].1.len_utf8()));
                i += 1;
            } else {
                let mut j = i + 1;
                while j < chars.len() && pred(chars[j].1) {
                    j += 1;
                }
                let end = if j < chars.len() { chars[j].0 } else { text.len() };
                spans.push((start, end));
                i = j;
            }
        } else {
            i += 1;
        }
    }
    spans
}

impl SplitPattern {
    fn find_matches(&self, text: &str) -> Vec<(usize, usize)> {
        match self {
            SplitPattern::Literal(pat) => {
                let mut spans: Vec<(usize, usize)> = Vec::new();
                let mut pos: usize = 0;
                while pos < text.len() {
                    match text[pos..].find(pat.as_str()) {
                        Some(rel) => {
                            let start = pos + rel;
                            let end = start + pat.len();
                            spans.push((start, end));
                            pos = end;
                        }
                        None => break,
                    }
                }
                spans
            }
            SplitPattern::Gpt(params) => gpt_spans(text, params),
            SplitPattern::WhitespaceRuns => class_spans(text, &|c: char| c.is_whitespace(), false),
            SplitPattern::WhitespaceEach => class_spans(text, &|c: char| c.is_whitespace(), true),
            SplitPattern::DigitRuns => class_spans(text, &|c: char| category(c)==Category::DecimalNumber, false),
            SplitPattern::DigitEach => class_spans(text, &|c: char| category(c)==Category::DecimalNumber, true),
            SplitPattern::DotStar => {
                if text.is_empty() {
                    Vec::new()
                } else {
                    vec![(0, text.len())]
                }
            }
        }
    }
}

fn apply_split(
    text: &str,
    pattern: &SplitPattern,
    behavior: SplitBehavior,
    invert: bool,
) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let matches = pattern.find_matches(text);
    split_with_matches(text, &matches, behavior, invert)
}

/// Split `text` given the byte spans its pattern matched. With
/// `invert: false` the matches are the delimiters (gaps are the
/// tokens); with `invert: true` the matches are the tokens (gaps are
/// the delimiters). `behavior` says what happens to delimiters:
/// kept as their own token, merged with the previous token, merged
/// with the next token, or removed. A merged delimiter with no
/// previous token is carried over to the next token, so no text is
/// silently lost except in the `Removed` case.
fn split_with_matches(
    text: &str,
    matches: &[(usize, usize)],
    behavior: SplitBehavior,
    invert: bool,
) -> Vec<String> {
    let mut segments: Vec<(bool, &str)> = Vec::new();
    let mut last: usize = 0;
    for &(s, e) in matches {
        if s > last {
            segments.push((false, &text[last..s]));
        }
        if e > s {
            segments.push((true, &text[s..e]));
        }
        if e > last {
            last = e;
        }
    }
    if last < text.len() {
        segments.push((false, &text[last..]));
    }

    let mut result: Vec<String> = Vec::new();
    let mut pending = String::new();
    for (is_match, seg) in segments {
        if seg.is_empty() {
            continue;
        }
        let is_delimiter = if invert { !is_match } else { is_match };
        if !is_delimiter {
            let mut piece = std::mem::take(&mut pending);
            piece.push_str(seg);
            result.push(piece);
            continue;
        }
        match behavior {
            SplitBehavior::Isolated => {
                if !pending.is_empty() {
                    result.push(std::mem::take(&mut pending));
                }
                result.push(seg.to_string());
            }
            SplitBehavior::Removed => {
                if !pending.is_empty() {
                    result.push(std::mem::take(&mut pending));
                }
            }
            SplitBehavior::MergedWithPrevious => {
                if let Some(prev) = result.last_mut() {
                    prev.push_str(seg);
                } else {
                    pending.push_str(seg);
                }
            }
            SplitBehavior::MergedWithNext => {
                pending.push_str(seg);
            }
        }
    }
    if !pending.is_empty() {
        result.push(pending);
    }
    result
}

fn apply_metaspace(
    text: &str,
    replacement: &str,
    prepend: PrependScheme,
    split: bool,
    at_start: bool,
) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let replaced = text.replace(' ', replacement);
    let add = prepend == PrependScheme::Always || (prepend == PrependScheme::First && at_start);
    let transformed = if add && !replaced.starts_with(replacement) {
        format!("{replacement}{replaced}")
    } else { replaced };
    if !split {
        if transformed.is_empty() {
            return Vec::new();
        }
        return vec![transformed];
    }
    let mut starts: Vec<usize> = Vec::new();
    if !transformed.starts_with(replacement) {
        starts.push(0);
    }
    for (idx, _) in transformed.match_indices(replacement) {
        starts.push(idx);
    }
    let mut pieces: Vec<String> = Vec::new();
    for (i, &start) in starts.iter().enumerate() {
        let end = if i + 1 < starts.len() {
            starts[i + 1]
        } else {
            transformed.len()
        };
        if end > start {
            pieces.push(transformed[start..end].to_string());
        }
    }
    pieces
}

fn byte_to_char(b: u8) -> char {
    // GPT-2 byte-level alphabet: printable bytes map to themselves,
    // the rest map to U+0100 onwards in byte order.
    let cp: u32 = if (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b) {
        u32::from(b)
    } else if b < 33 {
        256 + u32::from(b)
    } else if b < 161 {
        289 + u32::from(b - 127)
    } else {
        323
    };
    char::from_u32(cp).unwrap_or('\u{fffd}')
}

fn byte_level_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        out.push(byte_to_char(b));
    }
    out
}

fn apply_byte_level(text: &str, add_prefix_space: bool, use_regex: bool) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let prefixed: Option<String> = if add_prefix_space && !text.starts_with(' ') {
        Some(format!(" {text}"))
    } else {
        None
    };
    let whole: &str = match &prefixed {
        Some(s) => s.as_str(),
        None => text,
    };
    let splits: Vec<String> = if use_regex {
        gpt_split_strings(whole, &GPT2_PARAMS)
    } else {
        vec![whole.to_string()]
    };
    splits
        .iter()
        .map(|s| byte_level_encode(s))
        .filter(|s| !s.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// The GPT/Qwen pattern matcher
// ---------------------------------------------------------------------------

fn gpt_is_letter(c: char, params: &GptParams) -> bool {
    match category(c) {
        Category::LowercaseLetter | Category::UppercaseLetter | Category::ModifierLetter |
        Category::TitlecaseLetter | Category::OtherLetter => true,
        Category::SpacingMark | Category::EnclosingMark | Category::NonspacingMark => params.include_marks,
        _ => false,
    }
}
fn number(c: char) -> bool {
    matches!(category(c), Category::DecimalNumber | Category::LetterNumber | Category::OtherNumber)
}
fn gpt_is_punct_class(c: char, params: &GptParams) -> bool {
    !c.is_whitespace() && !gpt_is_letter(c,params) && !number(c)
}

fn count_letter_run(chars: &[char], start: usize, params: &GptParams) -> usize {
    let mut n: usize = 0;
    while start + n < chars.len() && gpt_is_letter(chars[start + n], params) {
        n += 1;
    }
    n
}

fn count_number_run(chars: &[char], start: usize, digits_max: Option<usize>) -> usize {
    let max = digits_max.unwrap_or(usize::MAX);
    let mut n: usize = 0;
    while n < max && start + n < chars.len() && number(chars[start + n]) {
        n += 1;
    }
    n
}

fn match_contraction(chars: &[char], pos: usize, case_insensitive: bool) -> Option<usize> {
    const CANDIDATES: [&str; 7] = ["s", "t", "re", "ve", "m", "ll", "d"];
    for cand in CANDIDATES {
        let clen = cand.len();
        if pos + 1 + clen > chars.len() {
            continue;
        }
        let mut matched = true;
        for (off, cc) in cand.chars().enumerate() {
            let input = chars[pos + 1 + off];
            let ok = if case_insensitive {
                // Regex (?i:...) uses Unicode simple case folding. Long s
                // folds to s, but Unicode lowercasing leaves it unchanged.
                input.eq_ignore_ascii_case(&cc) || (input == 'ſ' && cc == 's')
            } else {
                input == cc
            };
            if !ok {
                matched = false;
                break;
            }
        }
        if matched {
            return Some(1 + clen);
        }
    }
    None
}

/// Length (in chars) of the pattern match starting at `pos`,
/// following the alternation order of the recognised GPT/Qwen
/// patterns. Always at least 1 and never past the end.
fn gpt_match_len(chars: &[char], pos: usize, params: &GptParams) -> usize {
    let n = chars.len();
    // 1. Contractions: 's 't 're 've 'm 'll 'd
    if chars[pos] == '\u{27}' {
        if let Some(len) = match_contraction(chars, pos, params.contraction_case_insensitive) {
            return len;
        }
    }
    // 2. Letters, with the pattern's optional one-character prefix.
    if params.letters_prefix_any {
        if gpt_is_letter(chars[pos], params) {
            return count_letter_run(chars, pos, params);
        }
        let c = chars[pos];
        if c != '\r'
            && c != '\n'
            && !gpt_is_letter(c, params)
            && !number(c)
            && pos + 1 < n
            && gpt_is_letter(chars[pos + 1], params)
        {
            return 1 + count_letter_run(chars, pos + 1, params);
        }
    } else {
        if chars[pos] == ' ' && pos + 1 < n && gpt_is_letter(chars[pos + 1], params) {
            return 1 + count_letter_run(chars, pos + 1, params);
        }
        if gpt_is_letter(chars[pos], params) {
            return count_letter_run(chars, pos, params);
        }
    }
    // 3. Numbers, grouped as the pattern prescribes. The GPT-2 form
    //    allows one leading space.
    if params.numbers_prefix_space {
        if chars[pos] == ' ' && pos + 1 < n && number(chars[pos + 1]) {
            return 1 + count_number_run(chars, pos + 1, params.digits_max);
        }
        if number(chars[pos]) {
            return count_number_run(chars, pos, params.digits_max);
        }
    } else if number(chars[pos]) {
        return count_number_run(chars, pos, params.digits_max);
    }
    // 4. Punctuation/symbols: optional leading space, a run of
    //    characters that are neither whitespace, letters nor numbers,
    //    and (Qwen form only) trailing newlines.
    {
        let punct_start = if chars[pos] == ' '
            && pos + 1 < n
            && gpt_is_punct_class(chars[pos + 1], params)
        {
            pos + 1
        } else {
            pos
        };
        if gpt_is_punct_class(chars[punct_start], params) {
            let mut end = punct_start;
            while end < n && gpt_is_punct_class(chars[end], params) {
                end += 1;
            }
            if params.punctuation_trailing_newlines {
                while end < n && (chars[end] == '\r' || chars[end] == '\n') {
                    end += 1;
                }
            }
            return end - pos;
        }
    }
    // 5-7. Whitespace.
    if chars[pos].is_whitespace() {
        let mut run_end = pos + 1;
        while run_end < n && chars[run_end].is_whitespace() {
            run_end += 1;
        }
        if params.whitespace_newline_alt {
            // \s*[\r\n]+ : up to the end of the last newline run in
            // this whitespace run (regex backtracking behaviour).
            let mut last_seg_end: Option<usize> = None;
            let mut i = pos;
            while i < run_end {
                if chars[i] == '\r' || chars[i] == '\n' {
                    let mut j = i + 1;
                    while j < run_end && (chars[j] == '\r' || chars[j] == '\n') {
                        j += 1;
                    }
                    last_seg_end = Some(j);
                    i = j;
                } else {
                    i += 1;
                }
            }
            if let Some(seg_end) = last_seg_end {
                return seg_end - pos;
            }
        }
        // \s+(?!\S) : the whole run at end of text, otherwise the run
        // minus its last character (backtracking by one), then \s+.
        if run_end == n {
            return run_end - pos;
        }
        if run_end - pos >= 2 {
            return run_end - pos - 1;
        }
        return run_end - pos;
    }
    1
}

fn gpt_spans(text: &str, params: &GptParams) -> Vec<(usize, usize)> {
    let mut byte_pos: Vec<usize> = Vec::new();
    let mut chars: Vec<char> = Vec::new();
    for (b, c) in text.char_indices() {
        byte_pos.push(b);
        chars.push(c);
    }
    byte_pos.push(text.len());
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut pos: usize = 0;
    while pos < chars.len() {
        let len = gpt_match_len(&chars, pos, params)
            .max(1)
            .min(chars.len() - pos);
        let end = pos + len;
        spans.push((byte_pos[pos], byte_pos[end]));
        pos = end;
    }
    spans
}

fn gpt_split_strings(text: &str, params: &GptParams) -> Vec<String> {
    gpt_spans(text, params)
        .into_iter()
        .map(|(s, e)| text[s..e].to_string())
        .collect()
}

// ---------------------------------------------------------------------------
// Model encoding
// ---------------------------------------------------------------------------

impl Model {
    fn encode(&self, piece: &str) -> crate::Result<Vec<u32>> {
        match self {
            Model::Bpe(m) => m.encode_word(piece),
            Model::Unigram(m) => m.encode_word(piece),
        }
    }
}

// A candidate is (merge rank, left index, right index, output ID).
// Original indices never move, so equal-rank merges pick the leftmost pair.
type Queue = std::collections::BinaryHeap<std::cmp::Reverse<(u32,usize,usize,u32)>>;

struct Symbol { id: u32, prev: usize, next: usize, live: bool }

impl BpeModel {
    fn offer(&self, nodes: &[Symbol], i: usize, heap: &mut Queue) {
        if i >= nodes.len() { return; }
        let j = nodes[i].next;
        if j < nodes.len() {
            if let Some(&(rank,out)) = self.merges.get(&(nodes[i].id,nodes[j].id)) {
                heap.push(std::cmp::Reverse((rank,i,j,out)));
            }
        }
    }
    fn encode_word(&self, piece: &str) -> crate::Result<Vec<u32>> {
        if self.ignore_merges {
            if let Some(id) = self.vocab.get(piece) { return Ok(vec![*id]); }
        }
        let mut nodes = Vec::new();
        let mut push = |id| {
            let n = nodes.len();
            nodes.push(Symbol { id, prev:n.wrapping_sub(1), next:n+1, live:true });
        };
        let mut last_unknown = false;
        for c in piece.chars() {
            let mut buf = [0u8;4];
            let text: &str = c.encode_utf8(&mut buf);
            if let Some(&id) = self.vocab.get(text) {
                push(id);
            } else {
                if self.byte_fallback {
                    let bytes: Option<Vec<u32>> = text.bytes().map(|b| {
                        self.vocab.get(&format!("<0x{b:02X}>")).copied()
                    }).collect();
                    if let Some(ids) = bytes {
                        for id in ids { push(id); }
                        last_unknown = false;
                        continue;
                    }
                }
                if !self.fuse_unk || !last_unknown { push(self.unk_id.ok_or("unknown BPE symbol")?); }
                last_unknown = true;
                continue;
            }
            last_unknown = false;
        }
        let mut heap = Queue::new();
        for i in 0..nodes.len() { self.offer(&nodes,i,&mut heap); }
        while let Some(std::cmp::Reverse((rank,i,j,out))) = heap.pop() {
            // Neighbouring merges can invalidate queued pairs.
            if !nodes[i].live || nodes[i].next!=j || !nodes[j].live ||
                self.merges.get(&(nodes[i].id,nodes[j].id))!=Some(&(rank,out)) { continue; }
            let next = nodes[j].next;
            nodes[i].id = out;
            nodes[i].next = next;
            nodes[j].live = false;
            if next<nodes.len() { nodes[next].prev = i; }
            self.offer(&nodes,nodes[i].prev,&mut heap);
            self.offer(&nodes,i,&mut heap);
        }
        Ok(nodes.into_iter().filter(|s| s.live).map(|s| s.id).collect())
    }
}

impl UnigramModel {
    // Score first, then apply byte fallback to complete unknown runs. Byte
    // vocabulary scores must not influence segmentation of the original text.
    fn encode_word(&self, piece: &str) -> crate::Result<Vec<u32>> {
        let mut edge: Vec<_> = piece.char_indices().map(|(i,_)| i).collect();
        edge.push(piece.len());
        let n = edge.len()-1;
        let mut score = vec![f64::NEG_INFINITY;n+1];
        let mut start = vec![0usize;n+1];
        let mut unknown = vec![false;n+1];
        score[0] = 0.;
        for i in 0..n {
            for j in i+1..=n.min(i+self.max_token_chars) {
                let part = &piece[edge[i]..edge[j]];
                let (value,unk) = match self.vocab.get(part) {
                    Some(&(id,s)) => (s,Some(id)==self.unk_id),
                    None if j==i+1 => (self.min_score-10.,true),
                    _ => continue,
                };
                let candidate = score[i] + value;
                // First incoming edge wins a tie, i.e. the earliest start.
                if candidate>score[j] {
                    score[j] = candidate;
                    start[j] = i;
                    unknown[j] = unk;
                }
            }
        }
        let mut path = Vec::new();
        let mut end = n;
        while end>0 {
            let mut i = start[end];
            if unknown[end] { while i>0 && unknown[i] { i = start[i]; } }
            path.push(&piece[edge[i]..edge[end]]);
            end = i;
        }
        let mut ids = vec![];
        for piece in path.into_iter().rev() {
            if let Some(&(id,_)) = self.vocab.get(piece) { ids.push(id); continue; }
            if self.byte_fallback {
                let bytes: Option<Vec<u32>> = piece.bytes().map(|b| {
                    self.vocab.get(&format!("<0x{b:02X}>")).map(|&(id,_)| id)
                }).collect();
                if let Some(more) = bytes { ids.extend(more); continue; }
            }
            ids.push(self.unk_id.ok_or("unknown Unigram symbol")?);
        }
        Ok(ids)
    }
}

// ---------------------------------------------------------------------------
// Tests
//
// Small synthetic fixtures in the exact shapes of the real files:
// Qwen3 (NFC normalizer, Sequence with "pretokenizers" key, GPT-pattern
// Split spelled Isolated/invert=false, ByteLevel without regex, pair-array
// merges), Gemma-4 (Replace normalizer, String Split MergedWithPrevious,
// BPE with byte_fallback and fuse_unk), plus Metaspace Unigram, plain
// WhitespaceSplit BPE, ByteLevel with the GPT-2 regex, and a Lowercase
// normalizer with a normalized added token. Expected ids were computed
// by hand from the merge/vocab tables and cross-checked with an offline
// Python model of the same algorithms.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn load_value(value: &serde_json::Value) -> Tokenizer {
        let bytes = serde_json::to_vec(value).expect("fixture must serialize");
        Tokenizer::load(&bytes).expect("fixture must load")
    }

    fn load_value_result(value: &serde_json::Value) -> crate::Result<Tokenizer> {
        let bytes = serde_json::to_vec(value).expect("fixture must serialize");
        Tokenizer::load(&bytes)
    }

    fn qwen_fixture() -> Tokenizer {
        load_value(&serde_json::json!({
            "version": "1.0",
            "added_tokens": [
                {"id": 100, "content": "<|im_end|>", "special": true, "single_word": false, "lstrip": false, "rstrip": false, "normalized": false},
                {"id": 101, "content": "<tool_call>", "special": false, "single_word": false, "lstrip": false, "rstrip": false, "normalized": false}
            ],
            "normalizer": {"type": "NFC"},
            "pre_tokenizer": {"type": "Sequence", "pretokenizers": [
                {"type": "Split", "pattern": {"Regex": "(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\\r\\n\\p{L}\\p{N}]?\\p{L}+|\\p{N}| ?[^\\s\\p{L}\\p{N}]+[\\r\\n]*|\\s*[\\r\\n]+|\\s+(?!\\S)|\\s+"}, "behavior": "Isolated", "invert": false},
                {"type": "ByteLevel", "add_prefix_space": false, "trim_offsets": false, "use_regex": false}
            ]},
            "post_processor": {"type": "TemplateProcessing", "single": [{"Sequence": {"id": "A"}}], "pair": [], "special_tokens": {}},
            "model": {
                "type": "BPE", "dropout": null, "unk_token": null,
                "continuing_subword_prefix": "", "end_of_word_suffix": "",
                "fuse_unk": false, "byte_fallback": false, "ignore_merges": false,
                "vocab": {
                    "h": 1, "e": 2, "l": 3, "o": 4, "he": 5, "hell": 6, "hello": 7, "hel": 8,
                    "\u{0120}": 10, "\u{0120}w": 11, "w": 12, "r": 13, "d": 14,
                    "\u{0120}wo": 16, "\u{0120}wor": 17, "\u{0120}worl": 18, "\u{0120}world": 19,
                    "1": 20, "2": 21, "3": 22, "4": 23, "5": 24,
                    "n": 30, "do": 31, "don": 32, "t": 33, "'t": 34, "'": 35,
                    "\u{010a}": 40
                },
                "merges": [
                    ["h", "e"], ["he", "l"], ["hel", "l"], ["hell", "o"],
                    ["\u{0120}", "w"], ["\u{0120}w", "o"], ["\u{0120}wo", "r"],
                    ["\u{0120}wor", "l"], ["\u{0120}worl", "d"],
                    ["d", "o"], ["do", "n"], ["'", "t"]
                ]
            }
        }))
    }

    #[test]
    fn encode_first_is_the_first_id_of_encode() {
        let tok = qwen_fixture();
        for text in ["hello world", "hello<|im_end|>world", "<tool_call>hello", "don't", "12345", "hello  world",
                     "hello\nworld", "", "  hello", "\n\nhello", "'t hello"] {
            assert_eq!(tok.encode_first(text).unwrap(), tok.encode(text).unwrap().first().copied(), "{text:?}");
        }
        // Only the first piece goes through the model: a later piece outside the vocabulary is not met.
        assert!(tok.encode("hello Hello").is_err());
        assert_eq!(tok.encode_first("hello Hello").unwrap(), Some(7));
    }

    #[test]
    fn qwen_bpe_words_specials_and_edges() {
        let tok = qwen_fixture();
        assert_eq!(tok.encode("hello world").unwrap(), vec![7, 19]);
        // Special token splits the text; the bare "world" has no merges.
        assert_eq!(
            tok.encode("hello<|im_end|>world").unwrap(),
            vec![7, 100, 12, 4, 13, 3, 14]
        );
        assert_eq!(tok.encode("<tool_call>").unwrap(), vec![101]);
        assert_eq!(tok.encode("don't").unwrap(), vec![32, 34]);
        // The Qwen pattern groups single digits only.
        assert_eq!(tok.encode("12345").unwrap(), vec![20, 21, 22, 23, 24]);
        // \s+(?!\S) leaves one space of a double-space run attached to
        // the following word.
        assert_eq!(tok.encode("hello  world").unwrap(), vec![7, 10, 19]);
        // "\n" byte-levels to U+010A (id 40).
        assert_eq!(
            tok.encode("hello\nworld").unwrap(),
            vec![7, 40, 12, 4, 13, 3, 14]
        );
        assert_eq!(tok.encode("").unwrap(), Vec::<u32>::new());
        // Capital H is not in the vocabulary and there is no unk token.
        assert!(tok.encode("Hello").is_err());
    }

    fn gemma_bpe_fixture() -> Tokenizer {
        load_value(&serde_json::json!({
            "version": "1.0",
            "added_tokens": [
                {"id": 100, "content": "<bos>", "special": true, "single_word": false, "lstrip": false, "rstrip": false, "normalized": false}
            ],
            "normalizer": {"type": "Replace", "pattern": {"String": " "}, "content": "\u{2581}"},
            "pre_tokenizer": {"type": "Split", "pattern": {"String": " "}, "behavior": "MergedWithPrevious", "invert": false},
            "post_processor": {"type": "TemplateProcessing", "single": [{"Sequence": {"id": "A"}}], "pair": [], "special_tokens": {}},
            "model": {
                "type": "BPE", "dropout": null, "unk_token": "<unk>",
                "continuing_subword_prefix": null, "end_of_word_suffix": null,
                "fuse_unk": true, "byte_fallback": true, "ignore_merges": false,
                "vocab": {
                    "<unk>": 0, "\u{2581}": 1, "h": 2, "e": 3, "l": 4, "o": 5,
                    "\u{2581}h": 6, "\u{2581}he": 7, "\u{2581}hel": 9, "\u{2581}hell": 10,
                    "\u{2581}hello": 11, "w": 12, "r": 13, "d": 14,
                    "\u{2581}w": 15, "\u{2581}wo": 16, "\u{2581}wor": 17,
                    "\u{2581}worl": 18, "\u{2581}world": 19,
                    "<0xC3>": 20, "<0xA9>": 21
                },
                "merges": [
                    ["\u{2581}", "h"], ["\u{2581}h", "e"], ["\u{2581}he", "l"],
                    ["\u{2581}hel", "l"], ["\u{2581}hell", "o"],
                    ["\u{2581}", "w"], ["\u{2581}w", "o"], ["\u{2581}wo", "r"],
                    ["\u{2581}wor", "l"], ["\u{2581}worl", "d"]
                ]
            }
        }))
    }

    #[test]
    fn gemma_bpe_replace_split_and_byte_fallback() {
        let tok = gemma_bpe_fixture();
        // Spaces become U+2581 in the normalizer; the String Split then
        // finds no spaces and the whole text is one BPE piece.
        assert_eq!(tok.encode(" hello world").unwrap(), vec![11, 19]);
        // After <bos> there is no leading U+2581, so "hello" stays as
        // characters while the second word merges.
        assert_eq!(
            tok.encode("<bos>hello world").unwrap(),
            vec![100, 2, 3, 4, 4, 5, 19]
        );
        // U+00E9 is not a vocabulary character: byte fallback.
        assert_eq!(tok.encode(" \u{00e9}").unwrap(), vec![1, 20, 21]);
        assert_eq!(tok.encode("\u{00e9}").unwrap(), vec![20, 21]);
    }

    fn bytelevel_fixture() -> Tokenizer {
        load_value(&serde_json::json!({
            "version": "1.0",
            "added_tokens": [],
            "normalizer": null,
            "pre_tokenizer": {"type": "ByteLevel", "add_prefix_space": false, "trim_offsets": false, "use_regex": true},
            "post_processor": null,
            "model": {
                "type": "BPE", "dropout": null, "unk_token": null,
                "fuse_unk": false, "byte_fallback": false, "ignore_merges": false,
                "vocab": {
                    "h": 1, "i": 2, "t": 3, "e": 4, "r": 5, "\u{0120}": 6,
                    "hi": 7, "\u{0120}t": 8, "\u{0120}th": 9, "\u{0120}the": 10,
                    "\u{0120}ther": 11, "\u{0120}there": 12,
                    "1": 13, "2": 14, "3": 15
                },
                "merges": [
                    ["h", "i"], ["\u{0120}", "t"], ["\u{0120}t", "h"],
                    ["\u{0120}th", "e"], ["\u{0120}the", "r"], ["\u{0120}ther", "e"]
                ]
            }
        }))
    }

    #[test]
    fn bytelevel_with_gpt2_regex() {
        let tok = bytelevel_fixture();
        assert_eq!(tok.encode("hi there").unwrap(), vec![7, 12]);
        // One of the two spaces stays its own piece (U+0120, id 6).
        assert_eq!(tok.encode("hi  there").unwrap(), vec![7, 6, 12]);
        // GPT-2 numbers allow a leading space: " 123" is one piece.
        assert_eq!(tok.encode("hi 123").unwrap(), vec![7, 6, 13, 14, 15]);
    }

    fn unigram_fixture(byte_fallback: bool, fuse_unk: bool) -> Tokenizer {
        load_value(&serde_json::json!({
            "version": "1.0",
            "added_tokens": [],
            "normalizer": null,
            "pre_tokenizer": {"type": "Metaspace", "replacement": "\u{2581}", "prepend_scheme": "always", "split": true},
            "post_processor": null,
            "model": {
                "type": "Unigram", "unk_id": 0,
                "byte_fallback": byte_fallback, "fuse_unk": fuse_unk,
                "vocab": [
                    ["<unk>", -20.0],
                    ["\u{2581}", -10.0],
                    ["\u{2581}hello", -1.0],
                    ["\u{2581}world", -1.0],
                    ["\u{2581}h", -4.0],
                    ["h", -5.0],
                    ["l", -5.0],
                    ["o", -5.0],
                    ["<0xC3>", -20.0],
                    ["<0xA9>", -20.0]
                ]
            }
        }))
    }

    #[test]
    fn unigram_metaspace_and_byte_fallback() {
        let tok = unigram_fixture(true, false);
        assert_eq!(tok.encode("hello world").unwrap(), vec![2, 3]);
        assert_eq!(tok.encode("hello").unwrap(), vec![2]);
        // U+00E9 has no vocabulary entry: byte fallback pieces win
        // over unk when byte_fallback is on.
        assert_eq!(
            tok.encode("h\u{00e9}llo").unwrap(),
            vec![4, 8, 9, 6, 6, 7]
        );
    }

    #[test]
    fn long_s_contraction_uses_case_folding() {
        let chars: Vec<_> = "'ſound".chars().collect();
        assert_eq!(match_contraction(&chars, 0, true), Some(2));
        assert_eq!(match_contraction(&chars, 0, false), None);
    }

    #[test]
    fn categories_and_spm_spaces() {
        assert!(!gpt_is_letter('ิ', &GPT2_PARAMS));
        assert!(gpt_is_letter('ิ', &GptParams { include_marks:true, ..GPT2_PARAMS }));
        let tok = unigram_fixture(true,false);
        assert_eq!(tok.encode(" hello").unwrap(),vec![2]);
        assert_eq!(tok.encode("▁hello").unwrap(),vec![2]);
        assert_eq!(tok.encode("  hello").unwrap(),vec![1,2]);
        assert_eq!(apply_metaspace("abc","▁",PrependScheme::First,true,false),vec!["abc"]);
    }

    #[test]
    fn string_merges_and_stale_candidates() {
        let tok = load_value(&serde_json::json!({"model":{"type":"BPE",
            "vocab":{"a":1,"b":2,"c":3,"ab":4,"bc":5,"abc":6},
            "merges":["a b","b c","ab c"]}}));
        assert_eq!(tok.encode("abcabc").unwrap(),vec![6,6]);
    }

    #[test]
    fn unigram_fuse_unk() {
        let fused = unigram_fixture(false, true);
        assert_eq!(fused.encode("\u{00e9}\u{00e9}").unwrap(), vec![1, 0]);
        let unfused = unigram_fixture(false, false);
        assert_eq!(unfused.encode("\u{00e9}\u{00e9}").unwrap(), vec![1, 0]);
    }

    #[test]
    fn whitespace_split_and_single_word_added_token() {
        let tok = load_value(&serde_json::json!({
            "version": "1.0",
            "added_tokens": [
                {"id": 99, "content": "cat", "special": false, "single_word": true, "lstrip": false, "rstrip": false, "normalized": false}
            ],
            "normalizer": null,
            "pre_tokenizer": {"type": "WhitespaceSplit"},
            "post_processor": null,
            "model": {
                "type": "BPE", "dropout": null, "unk_token": null,
                "vocab": {"c": 1, "o": 2, "n": 3, "a": 4, "t": 5, "e": 6, "ca": 8, "cat": 9},
                "merges": [["c", "a"], ["ca", "t"]]
            }
        }));
        // "cat" inside "concatenate" is not an added-token match
        // (single_word), but merges into the vocabulary token "cat".
        assert_eq!(
            tok.encode("concatenate cat").unwrap(),
            vec![1, 2, 3, 9, 6, 3, 4, 5, 6, 99]
        );
        assert_eq!(tok.encode("cat").unwrap(), vec![99]);
    }

    #[test]
    fn lowercase_with_normalized_added_token() {
        let tok = load_value(&serde_json::json!({
            "version": "1.0",
            "added_tokens": [
                {"id": 50, "content": "<special>", "special": true, "single_word": false, "lstrip": false, "rstrip": false, "normalized": true}
            ],
            "normalizer": {"type": "Lowercase"},
            "pre_tokenizer": {"type": "WhitespaceSplit"},
            "post_processor": null,
            "model": {
                "type": "BPE", "dropout": null, "unk_token": null,
                "vocab": {"h": 1, "e": 2, "l": 3, "o": 4},
                "merges": []
            }
        }));
        // The added token only matches after lowercasing.
        assert_eq!(tok.encode("HELLO <SPECIAL>").unwrap(), vec![1, 2, 3, 3, 4, 50]);
    }

    #[test]
    fn nfc_normalizer_composes() {
        let mut vocab = serde_json::Map::new();
        vocab.insert("\u{00e9}".to_string(), serde_json::json!(1));
        vocab.insert("e".to_string(), serde_json::json!(2));
        vocab.insert("\u{301}".to_string(), serde_json::json!(3));
        let tok = load_value(&serde_json::json!({
            "normalizer": {"type": "NFC"},
            "pre_tokenizer": null,
            "model": {"type": "BPE", "vocab": vocab, "merges": []}
        }));
        // e + COMBINING ACUTE composes to U+00E9 under NFC.
        assert_eq!(tok.encode("e\u{301}").unwrap(), vec![1]);
        assert_eq!(tok.encode("\u{00e9}").unwrap(), vec![1]);
    }

    #[test]
    fn load_rejects_invalid_and_unsupported() {
        assert!(Tokenizer::load(b"not json").is_err());

        let wordpiece = serde_json::json!({
            "model": {"type": "WordPiece", "vocab": {"a": 0}, "unk_token": "a"}
        });
        assert!(load_value_result(&wordpiece).is_err());

        let precompiled = serde_json::json!({
            "normalizer": {"type": "Precompiled", "precompiled_charsmap": "AAAA"},
            "pre_tokenizer": null,
            "model": {"type": "BPE", "vocab": {"a": 0}, "merges": []}
        });
        assert!(load_value_result(&precompiled).is_err());

        let unknown_regex = serde_json::json!({
            "pre_tokenizer": {"type": "Split", "pattern": {"Regex": "^foo+$"}, "behavior": "Isolated", "invert": false},
            "model": {"type": "BPE", "vocab": {"a": 0}, "merges": []}
        });
        assert!(load_value_result(&unknown_regex).is_err());

        let dropout = serde_json::json!({
            "model": {"type": "BPE", "dropout": 0.5, "vocab": {"a": 0}, "merges": []}
        });
        assert!(load_value_result(&dropout).is_err());
    }
}
