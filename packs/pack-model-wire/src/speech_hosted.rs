//! The hosted speech and clone codecs. COPY of `crates/oneiron-speech/src/tts/cartesia.rs` (28),
//! `tts/elevenlabs.rs` (17), `tts/hosted.rs` (114), and `crates/oneiron-speech/src/design/` (`cartesia.rs` 77,
//! `elevenlabs.rs` 50, `hosted.rs` 113). The provider's own verification is relayed, never judged here.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Clip, Part, TargetState, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// Old `tts/hosted.rs` `PCM_RATE`: hosted speech is PCM at 24,000 Hz.
pub const PCM_RATE: u32 = 24_000;
/// Old `tts/cartesia.rs` `CARTESIA_VERSION`.
pub const CARTESIA_VERSION: &str = "2026-08-14";

/// Old `tts/hosted.rs` `HostedWire`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostedWire {
    OpenAi,
    Cartesia,
    ElevenLabs,
}

/// A voice made at the provider (old `design/hosted.rs` `VendorVoice`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VendorVoice {
    pub provider_voice_id: String,
    pub state: TargetState,
}

/// Old `tts/hosted.rs` `build`, with `tts/cartesia.rs` and `tts/elevenlabs.rs` `speech_request`.
pub fn build_speech(wire: HostedWire, wire_model: &str, text: &str, voice: &str) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-speech/src/tts/hosted.rs, cartesia.rs, elevenlabs.rs")
}

/// Old `tts/hosted.rs` `parse`: the reply's audio as one `Part::Audio` of PCM at [`PCM_RATE`].
pub fn parse_speech(wire: HostedWire, reply: WireReply<'_>) -> WireResult<Part> {
    todo!("from crates/oneiron-speech/src/tts/hosted.rs")
}

/// Old `design/hosted.rs` `clone_form` with the two vendors': the multipart request that makes a voice.
pub fn clone_request(wire: HostedWire, name: &str, language: &str, clips: &[Clip]) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-speech/src/design/hosted.rs, cartesia.rs, elevenlabs.rs")
}

/// Old `design/hosted.rs` `cloned_voice`.
pub fn cloned_voice(wire: HostedWire, body: &Value) -> WireResult<VendorVoice> {
    todo!("from crates/oneiron-speech/src/design/hosted.rs")
}

/// Old `design/hosted.rs` `voice_path`: refuses an id that is not URL-safe (old `url_safe`).
pub fn voice_path(wire: HostedWire, provider_voice_id: &str) -> WireResult<String> {
    todo!("from crates/oneiron-speech/src/design/hosted.rs")
}

/// Old `design/elevenlabs.rs` `is_verified`.
pub fn is_verified(wire: HostedWire, body: &Value) -> bool {
    todo!("from crates/oneiron-speech/src/design/elevenlabs.rs")
}
