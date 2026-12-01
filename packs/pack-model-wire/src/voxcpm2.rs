//! VoxCPM2's frame codec. COPY of `crates/oneiron-speech/src/tts/voxcpm2.rs` (141) and the PCM frames of
//! `crates/oneiron/src/voice_cascade/voxcpm2/pcm.rs` (175): the duplex protocol at version 1 on `/v1/voice`, audio
//! frames of at most the Setting `wire_speech_voxcpm2.frame_max_bytes`. The socket is a session of the broker (need
//! G25): only the frames are built now.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, WireResult};
use serde_json::Value;

/// Old `VOICE_GENERATION`: the protocol's version.
pub const VOICE_GENERATION: u64 = 1;
/// The path of the duplex protocol.
pub const PATH: &str = "/v1/voice";

/// Old `VoiceServingLimits`: the server's own bounds on one piece of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServingLimits {
    pub piece_max_chars: usize,
    pub pieces_max: usize,
}

/// Old `text_pieces`: the text cut at the server's bounds, in order.
pub fn text_pieces(text: &str, limits: ServingLimits) -> WireResult<Vec<&str>> {
    todo!("from crates/oneiron-speech/src/tts/voxcpm2.rs")
}

/// Old `start_frame`.
pub fn start_frame(target: &Value, sample_rate: u32, text: &str) -> Value {
    todo!("from crates/oneiron-speech/src/tts/voxcpm2.rs")
}

/// Old `started_matches`.
pub fn started_matches(meta: &Value, target: &Value, sample_rate: u32) -> bool {
    todo!("from crates/oneiron-speech/src/tts/voxcpm2.rs")
}

/// Old `worker_error`.
pub fn worker_error(code: &str) -> Failure {
    todo!("from crates/oneiron-speech/src/tts/voxcpm2.rs")
}

/// Old `joined_wav_header`: the WAV header of renders of these lengths, or none past the format's bound.
pub fn joined_wav_header(sample_rate: u32, render_lengths: &[u64]) -> Option<Vec<u8>> {
    todo!("from crates/oneiron-speech/src/tts/voxcpm2.rs")
}

/// One audio frame of the protocol: refused past `frame_max_bytes`; PCM16LE, an even length.
pub fn audio_frame(frame: &[u8], frame_max_bytes: usize) -> WireResult<&[u8]> {
    todo!("from crates/oneiron/src/voice_cascade/voxcpm2/pcm.rs")
}
