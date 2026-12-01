//! Irodori and MOSS speech: a text is split and resumed across refused sends; PCM is normalised to one form. PORT,
//! values in and out, of `crates/oneiron-speech/src/tts/irodori_moss.rs` (531) and `tts/irodori_moss/`
//! (`adapter.rs` 311, `submissions.rs` 96). The queue of pending and held submissions is not carried: the walk
//! tries again; the bounds are the Settings `wire_speech_irodori.text_max_bytes`, `.voice_max_bytes` and
//! `.pending_max`.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, WireResult};

/// Old `Provider`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Irodori,
    Moss,
}

/// The bounds of one submission (old `MAX_TEXT_BYTES`, `MAX_VOICE_BYTES`, `MAX_PENDING_RESPONSES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub text_max_bytes: usize,
    pub voice_max_bytes: usize,
    pub pending_max: usize,
}

/// Old `AudioEncoding`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioEncoding {
    Pcm16Le,
    PcmF32Le,
}

/// One answer's audio as the server sent it (old `ProviderAudio`).
#[derive(Clone, Copy, Debug)]
pub struct ServerAudio<'a> {
    pub encoding: AudioEncoding,
    pub sample_rate: u32,
    pub channels: u16,
    pub bytes: &'a [u8],
}

/// PCM in the one form the caller gets (old `NormalizedPcm`): 16-bit little-endian, mono.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedPcm {
    pub sample_rate: u32,
    pub pcm16le: Vec<u8>,
}

/// A text not wholly spoken yet (old `PendingTextSubmission`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingText {
    pub text: String,
    pub spoken_bytes: usize,
}

/// Old `submit`: the text checked against the bounds and cut into submissions, in order.
pub fn split_text(model: Model, text: &str, voice: &str, bounds: Bounds) -> WireResult<Vec<String>> {
    todo!("from crates/oneiron-speech/src/tts/irodori_moss.rs and irodori_moss/adapter.rs")
}

/// Old `resume_text_submission`: what is still to send after a refused send.
pub fn resume_text(pending: &PendingText) -> Option<String> {
    todo!("from crates/oneiron-speech/src/tts/irodori_moss/submissions.rs")
}

/// Old `handle_pcm`.
pub fn normalize_pcm(audio: ServerAudio<'_>) -> WireResult<NormalizedPcm> {
    todo!("from crates/oneiron-speech/src/tts/irodori_moss/adapter.rs")
}

/// Old `handle_error` and `ProviderFailure`: a server's error as one failure.
pub fn classify_error(code: &str) -> Failure {
    todo!("from crates/oneiron-speech/src/tts/irodori_moss.rs")
}
