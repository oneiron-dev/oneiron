// PORTED FROM crates/oneiron/src/ingest/meeting_audio/types.rs and error.rs @ fc850abbb26
//! The arithmetic of the speech steps: packs of speech cut at speech bounds, words aligned to the speaker who spoke
//! over the whole file, turns made from them, and a clean-up that fixes and does not invent. The steps that call a
//! model (voice activity, speech to text, who spoke, the clean-up's text) are the spine's, through `model-routing`.

mod alignment;
mod cleanup;
mod packing;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

pub use alignment::{align_words_to_speakers, make_turns};
pub use cleanup::{AcceptedCorrection, AcousticCandidate, apply_cleanup, validate_cleanup};
pub use packing::{pack_speech, packed_audio, source_times};

pub type AudioResult<T> = Result<T, AudioError>;

/// Why a speech step refused (the old producer's refusals these steps raise).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioError {
    InvalidAudio,
    InvalidVad,
    NoSpeech,
    InvalidWords,
    WordCrossesPackSeam,
    NonExclusiveTracks,
    UnlabelledWord { word_id: String },
    CleanupInventedContent,
    CleanupChangedTurns,
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidAudio => "empty or malformed audio",
            Self::InvalidVad => "invalid or unordered VAD spans",
            Self::NoSpeech => "VAD found no speech",
            Self::InvalidWords => "invalid or unordered ASR words",
            Self::WordCrossesPackSeam => "ASR word crosses a removed-silence seam",
            Self::NonExclusiveTracks => "diarization did not return a valid exclusive track",
            Self::UnlabelledWord { word_id } => return write!(f, "no speaker track intersects word {word_id}"),
            Self::CleanupInventedContent => "cleanup changed lexical content",
            Self::CleanupChangedTurns => "cleanup changed the turn count",
        })
    }
}

impl std::error::Error for AudioError {}

/// Speech packing bounds in milliseconds. By default, `pad_ms` adds 250 ms around speech,
/// and packs target a length from `min_ms` (90,000 ms) to `max_ms` (120,000 ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackBounds {
    pub pad_ms: u64,
    pub min_ms: u64,
    pub max_ms: u64,
}

impl Default for PackBounds {
    fn default() -> Self {
        Self { pad_ms: 250, min_ms: 90_000, max_ms: 120_000 }
    }
}

/// Canonical decoded mono signed 16-bit PCM at 16 kHz.
#[derive(Debug, Clone)]
pub struct Pcm16 {
    pub samples: Vec<i16>,
}

impl Pcm16 {
    /// # Errors
    ///
    /// [`AudioError::InvalidAudio`] when the count of samples does not fit.
    pub fn duration_ms(&self) -> AudioResult<u64> {
        let samples = u64::try_from(self.samples.len()).map_err(|_| AudioError::InvalidAudio)?;
        Ok(samples.div_ceil(16))
    }
}

/// Times always use milliseconds. VAD and diarization use the full-file clock; ASR uses the concatenated pack
/// clock and is mapped back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeechSpan {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSpan {
    pub source_start_ms: u64,
    pub source_end_ms: u64,
    pub pack_start_ms: u64,
    pub pack_end_ms: u64,
}

/// A full-file exclusive track, not an overlapping diarization track; labels keep their full-file identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeakerTrack {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker_cluster: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpeechPack {
    pub pack_id: String,
    pub speech_ms: u64,
    pub audio_ms: u64,
    pub oversize_no_boundary: bool,
    pub source_spans: Vec<SourceSpan>,
}

/// Language rules for a clean-up: a word is corrected only under its language's rule, an explicitly allowed pair
/// and an acoustic candidate from the same pack. An unknown language fails closed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleanupPolicy {
    pub language_rules: BTreeMap<String, LanguageCorrectionRules>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageCorrectionRules {
    pub protected_tokens: Vec<String>,
    pub protected_suffixes: Vec<String>,
    pub allowed_pairs: Vec<AllowedWordCorrection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllowedWordCorrection {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscriptWord {
    pub word_id: String,
    pub pack_id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub confidence: Option<f64>,
    pub speaker_cluster: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscriptTurn {
    pub turn_id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub source_word_ids: Vec<String>,
    pub speaker_cluster: String,
}
