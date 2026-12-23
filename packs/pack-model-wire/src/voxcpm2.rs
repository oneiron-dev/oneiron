// PORTED FROM crates/oneiron-speech/src/tts/voxcpm2.rs @ fc850abbb26
//! The frames a call sends VoxCPM2. PORT of a part of `crates/oneiron-speech/src/tts/voxcpm2.rs` (141): the `text`
//! and `start` frames of the duplex protocol at version 1 on `/v1/voice`. The socket is a session of the broker (need
//! G25): only these frames are built now.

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
}
