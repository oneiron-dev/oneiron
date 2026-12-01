// PORTED FROM crates/oneiron-speech/src/tts/voxcpm2.rs @ fc850abbb26
//! VoxCPM2's frame codec. PORT of `crates/oneiron-speech/src/tts/voxcpm2.rs` (141) and the PCM frames of
//! `crates/oneiron/src/voice_cascade/voxcpm2/pcm.rs` (175): the duplex protocol at version 1 on `/v1/voice`, audio
//! frames of at most the Setting `wire_speech_voxcpm2.frame_max_bytes`. The socket is a session of the broker (need
//! G25): only the frames are built now.

use crate::forms::{Failure, FailureClass, WireResult};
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

/// Old `text_pieces`: the text cut at the server's bounds, in order. NOT PORTED: the old rule cuts within the
/// server's `max_text_bytes` and splits again until each `text` frame fits `max_header_bytes`, through the old
/// `speakable_pieces` (now `irodori::speakable_pieces`); this signature's limits are characters and a count of pieces,
/// so it refuses as `unsupported` until its limits carry the old bounds (a line for the lead).
pub fn text_pieces(_text: &str, _limits: ServingLimits) -> WireResult<Vec<&str>> {
    Err(Failure { detail: "voxcpm2 text_pieces not ported".into(), ..Failure::of(FailureClass::Unsupported) })
}

/// Old `start_frame`. NOT PORTED: the old frame carries the reference transcript's and clip's byte counts and is
/// refused past `max_header_bytes`; this signature carries neither (a line for the lead).
#[allow(unused_variables)]
pub fn start_frame(target: &Value, sample_rate: u32, text: &str) -> Value {
    todo!("from crates/oneiron-speech/src/tts/voxcpm2.rs")
}

/// Old `started_matches`.
/// Whether a `started` frame answers this call's `start`: its generation, its target, its rate and its mono channel.
pub fn started_matches(meta: &Value, target: &Value, sample_rate: u32) -> bool {
    meta.get("generation").and_then(Value::as_u64) == Some(VOICE_GENERATION)
        && meta["target"] == *target
        && meta["sample_rate"].as_u64() == Some(u64::from(sample_rate))
        && meta["channels"].as_u64() == Some(1)
}

/// Old `worker_error`.
/// An `error` frame's code: a failed render may go again, as a 503 did; every other code refuses the call, as a 400
/// did.
pub fn worker_error(code: &str) -> Failure {
    let class = if code == "render_failed" { FailureClass::ServerError } else { FailureClass::InvalidRequest };
    Failure { detail: code.chars().take(crate::forms::DETAIL_MAX_BYTES / 4).collect(), ..Failure::of(class) }
}

/// Old `joined_wav_header`: the WAV header of renders of these lengths, or none past the format's bound.
/// The header old `pcm16_wav` writes for an empty mono clip, its RIFF and data lengths the joined audio's.
pub fn joined_wav_header(sample_rate: u32, render_lengths: &[u64]) -> Option<Vec<u8>> {
    let total = render_lengths.iter().try_fold(0u64, |sum, len| sum.checked_add(*len))?;
    let data = u32::try_from(total).ok()?;
    let riff = data.checked_add(36)?;
    let byte_rate = sample_rate.checked_mul(2)?;
    let mut wav = Vec::with_capacity(44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    Some(wav)
}

/// One audio frame of the protocol: refused past `frame_max_bytes`; PCM16LE, an even length.
/// The old spool took any frame; the bound is the Setting's and the even length keeps whole samples (old `pcm.rs`
/// line 22).
pub fn audio_frame(frame: &[u8], frame_max_bytes: usize) -> WireResult<&[u8]> {
    if frame.len() > frame_max_bytes {
        return Err(Failure { detail: "wire_speech_voxcpm2.frame_max_bytes".into(), ..Failure::of(FailureClass::InvalidRequest) });
    }
    if frame.len() % 2 != 0 {
        return Err(Failure { detail: "pcm16le odd length".into(), ..Failure::of(FailureClass::InvalidRequest) });
    }
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_started_frame_answers_only_its_own_start() {
        let target = json!({ "voice": "v1" });
        let meta = json!({ "generation": 1, "target": { "voice": "v1" }, "sample_rate": 24000, "channels": 1 });
        assert!(started_matches(&meta, &target, 24_000));
        assert!(!started_matches(&meta, &target, 16_000));
        assert!(!started_matches(&json!({ "generation": 2, "target": target, "sample_rate": 24000, "channels": 1 }), &target, 24_000));
        assert!(!started_matches(&json!({ "generation": 1, "target": target, "sample_rate": 24000, "channels": 2 }), &target, 24_000));
    }

    #[test]
    fn a_failed_render_hands_on_and_every_other_code_refuses() {
        assert_eq!(worker_error("render_failed").class, FailureClass::ServerError);
        assert_eq!(worker_error("bad_target").class, FailureClass::InvalidRequest);
    }

    #[test]
    fn the_joined_header_is_the_empty_clip_header_with_the_joined_lengths_and_none_past_32_bits() {
        let wav = joined_wav_header(24_000, &[4, 6]).unwrap();
        assert_eq!(wav.len(), 44);
        assert_eq!(&wav[4..8], &46u32.to_le_bytes());
        assert_eq!(&wav[40..44], &10u32.to_le_bytes());
        assert_eq!(&wav[28..32], &48_000u32.to_le_bytes());
        assert!(joined_wav_header(24_000, &[u64::from(u32::MAX)]).is_none());
        assert!(joined_wav_header(24_000, &[u64::MAX, 1]).is_none());
    }

    #[test]
    fn an_audio_frame_past_its_bound_or_of_odd_length_is_refused() {
        assert!(audio_frame(&[0; 4], 4).is_ok());
        assert_eq!(audio_frame(&[0; 6], 4).unwrap_err().detail, "wire_speech_voxcpm2.frame_max_bytes");
        assert!(audio_frame(&[0; 3], 4).is_err());
    }
}
