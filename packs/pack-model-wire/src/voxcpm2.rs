// PORTED FROM crates/oneiron-speech/src/tts/voxcpm2.rs @ fc850abbb26
//! VoxCPM2's frame codec. PORT of `crates/oneiron-speech/src/tts/voxcpm2.rs` (141) and the PCM frames of
//! `crates/oneiron/src/voice_cascade/voxcpm2/pcm.rs` (175): the duplex protocol at version 1 on `/v1/voice`, audio
//! frames of at most the Setting `wire_speech_voxcpm2.frame_max_bytes`. The socket is a session of the broker (need
//! G25): only the frames are built now.

use crate::forms::{Failure, FailureClass, WireResult};
use crate::irodori::speakable_pieces;
use serde_json::{Value, json};

/// Old `VOICE_GENERATION`: the protocol's version.
pub const VOICE_GENERATION: u64 = 1;
/// The path of the duplex protocol.
pub const PATH: &str = "/v1/voice";

/// Old `VoiceServingLimits`: the worker's own bounds, as it serves them: the bytes of text one render takes and
/// the bytes of one JSON frame its decoder reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServingLimits {
    pub max_text_bytes: u64,
    pub max_header_bytes: u64,
}

fn invalid(detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(FailureClass::InvalidRequest) }
}

/// Old `VoiceClientFrame::Text`: one render's text.
pub fn text_frame(text: &str) -> String {
    json!({ "type": "text", "generation": VOICE_GENERATION, "text": text }).to_string()
}

/// The bytes `text` takes as a JSON string, without its quotes.
fn escaped_len(text: &str) -> usize {
    serde_json::to_string(text).map_or(usize::MAX, |quoted| quoted.len().saturating_sub(2))
}

/// Old `text_pieces`: the renders `text` goes as, so every `text` frame stays within the worker's decoder bound
/// `max_header_bytes`. The text is cut within `max_text_bytes` first, then each piece splits again until its frame
/// fits. Refused only when not one character fits; never for its length or the count of its pieces (old Rule 5).
pub fn text_pieces(text: &str, limits: ServingLimits) -> WireResult<Vec<&str>> {
    let max_text = usize::try_from(limits.max_text_bytes).unwrap_or(usize::MAX);
    let max_header = usize::try_from(limits.max_header_bytes).unwrap_or(usize::MAX);
    // Every text frame differs from the empty-text one only by its text.
    let overhead = text_frame("").len();
    let fits = |piece: &str| overhead.saturating_add(escaped_len(piece)) <= max_header;
    let mut fitted = Vec::new();
    for piece in speakable_pieces(text, max_text) {
        split_to_fit(piece, &fits, &mut fitted)?;
    }
    Ok(fitted)
}

/// Old `split_to_fit`: `piece` as pieces whose frame `fits`, in order: one that does not is split again within
/// half its length. Each step halves the piece, so the depth is at most the bits of its length.
fn split_to_fit<'t>(piece: &'t str, fits: &dyn Fn(&str) -> bool, out: &mut Vec<&'t str>) -> WireResult<()> {
    if fits(piece) {
        out.push(piece);
        return Ok(());
    }
    // One character whose frame does not fit cannot go.
    if piece.chars().nth(1).is_none() {
        return Err(invalid("voxcpm2 max_header_bytes: text"));
    }
    for part in speakable_pieces(piece, piece.len() / 2) {
        split_to_fit(part, fits, out)?;
    }
    Ok(())
}

/// Old `start_frame`: the generation's `start` frame for `target`, carrying the reference transcript's and clip's
/// byte counts. Refused when the frame or the transcript passes the worker's decoder bound `max_header_bytes`; the
/// clip itself still goes whole, however long (old Rule 5).
pub fn start_frame(target: &Value, transcript: &str, audio: &[u8], max_header_bytes: u64) -> WireResult<String> {
    let start = json!({ "type": "start", "generation": VOICE_GENERATION, "target": target, "transcript_bytes": transcript.len() as u64, "reference_bytes": audio.len() as u64 }).to_string();
    if start.len() as u64 > max_header_bytes || transcript.len() as u64 > max_header_bytes {
        return Err(invalid("voxcpm2 max_header_bytes: start"));
    }
    Ok(start)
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

/// One audio frame of the protocol: refused past `frame_max_bytes`; PCM16LE, an even length, never empty (old
/// `handle_pcm` of `crates/oneiron/src/voice_cascade/voxcpm2.rs` refused a reply with no audio).
/// The old spool took any frame; the bound is the Setting's and the even length keeps whole samples (old `pcm.rs`
/// line 22).
pub fn audio_frame(frame: &[u8], frame_max_bytes: usize) -> WireResult<&[u8]> {
    if frame.len() > frame_max_bytes {
        return Err(Failure { detail: "wire_speech_voxcpm2.frame_max_bytes".into(), ..Failure::of(FailureClass::InvalidRequest) });
    }
    if frame.is_empty() || frame.len() % 2 != 0 {
        return Err(Failure { detail: "pcm16le empty or odd length".into(), ..Failure::of(FailureClass::InvalidRequest) });
    }
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_text_is_cut_until_every_text_frame_fits_the_decoder_bound_and_no_word_is_lost() {
        let text = "One sentence here. Another sentence follows it, with a quote \" that takes two bytes. A third.";
        let limits = ServingLimits { max_text_bytes: 4096, max_header_bytes: 64 };
        let pieces = text_pieces(text, limits).unwrap();
        assert!(pieces.len() > 1, "the frame bound, not the text bound, cut it");
        assert!(pieces.iter().all(|piece| text_frame(piece).len() <= 64), "every text frame fits: {pieces:?}");
        let (joined, kept): (String, String) = (pieces.concat().split_whitespace().collect(), text.split_whitespace().collect());
        assert_eq!(joined, kept, "in order, nothing but whitespace dropped");
        // Never refused for its length or its count of pieces (old Rule 5): only when not one character fits.
        assert!(text_pieces(&"word ".repeat(2000), limits).is_ok());
        assert_eq!(text_pieces("a", ServingLimits { max_text_bytes: 4096, max_header_bytes: 8 }).unwrap_err().class, FailureClass::InvalidRequest);
    }

    #[test]
    fn a_start_frame_names_the_byte_counts_and_is_refused_past_the_decoder_bound_while_the_clip_goes_whole() {
        let target = json!({ "voice": "v1" });
        let frame: Value = serde_json::from_str(&start_frame(&target, "the words", &[0; 1_000_000], 256).unwrap()).unwrap();
        assert_eq!(frame, json!({ "type": "start", "generation": 1, "target": { "voice": "v1" }, "transcript_bytes": 9, "reference_bytes": 1_000_000 }));
        assert!(start_frame(&target, &"w".repeat(257), &[], 256).is_err(), "a transcript past the bound");
        assert!(start_frame(&json!({ "voice": "v".repeat(300) }), "", &[], 256).is_err(), "a frame past the bound");
    }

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

    /// Old `handle_pcm` (`crates/oneiron/src/voice_cascade/voxcpm2.rs`): a reply with no audio is refused, as one of
    /// an odd length is; it is never a render that played nothing.
    #[test]
    fn an_audio_frame_with_no_samples_is_refused() {
        assert_eq!(audio_frame(&[], 1024).unwrap_err().class, FailureClass::InvalidRequest);
        assert!(audio_frame(&[0, 0], 1024).is_ok());
    }
}
