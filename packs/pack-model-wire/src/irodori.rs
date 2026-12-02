// PORTED FROM crates/oneiron-speech/src/tts/irodori_moss.rs @ fc850abbb26
//! Irodori and MOSS speech: a text is split and resumed across refused sends; PCM is normalised to one form. PORT,
//! values in and out, of `crates/oneiron-speech/src/tts/irodori_moss.rs` (531) and `tts/irodori_moss/`
//! (`adapter.rs` 311, `submissions.rs` 96). The queue of pending and held submissions is not carried: the walk
//! tries again; the bounds are the Settings `wire_speech_irodori.text_max_bytes`, `.voice_max_bytes` and
//! `.pending_max`.

use crate::forms::{Failure, FailureClass, WireResult};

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

fn invalid(detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(FailureClass::InvalidRequest) }
}

/// Old `voice_cascade/speakable.rs` `first_piece`: the byte length of `text`'s first piece within `max_bytes`, all of
/// it when it fits; it ends after a sentence, else after a space, else at a character boundary. A single character
/// wider than the bound goes alone.
pub fn speakable_first_piece(text: &str, max_bytes: usize) -> usize {
    if text.len() <= max_bytes {
        return text.len();
    }
    let mut limit = max_bytes;
    while !text.is_char_boundary(limit) {
        limit -= 1;
    }
    if limit == 0 {
        return text.chars().next().map_or(text.len(), char::len_utf8);
    }
    let (mut sentence, mut space, mut previous) = (None, None, None);
    for (at, ch) in text[..limit].char_indices() {
        let after = at + ch.len_utf8();
        if ch.is_whitespace() {
            space = Some(after);
            if ch == '\n' || matches!(previous, Some('.' | '!' | '?')) {
                sentence = Some(after);
            }
        } else if matches!(ch, '。' | '！' | '？') {
            sentence = Some(after);
        }
        previous = Some(ch);
    }
    sentence.or(space).unwrap_or(limit)
}

/// Old `speakable_pieces`: `text` as its pieces within `max_bytes`, in order; a piece of only whitespace is dropped.
/// Each scan of at most `max_bytes` is followed, at the latest by the next, by a cut past it: linear in the text.
pub fn speakable_pieces(text: &str, max_bytes: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (piece, tail) = rest.split_at(speakable_first_piece(rest, max_bytes));
        if !piece.trim().is_empty() {
            pieces.push(piece);
        }
        rest = tail;
    }
    pieces
}

/// Old `submit` of a Text with old `ProviderConfig::validate`'s voice check: an empty text is refused; a voice
/// reference, when there is one, is neither blank nor past `voice_max_bytes` (old `bounded`). Nothing is refused
/// for its length (old Rule 5): text past `text_max_bytes` goes as several submissions, in order. The adapter's
/// phases and its queue of at most `pending_max` answers are the walk's (not carried).
pub fn split_text(_model: Model, text: &str, voice: &str, bounds: Bounds) -> WireResult<Vec<String>> {
    if text.is_empty() {
        return Err(invalid("empty text"));
    }
    if !voice.is_empty() && (voice.len() > bounds.voice_max_bytes || voice.trim().is_empty()) {
        return Err(invalid("wire_speech_irodori.voice_max_bytes"));
    }
    // Every byte in order, as the old submission loop sent it: a piece of only whitespace is a piece here (the
    // pieces of a RENDER drop it; a text's submissions do not).
    let (mut pending, mut pieces) = (PendingText { text: text.to_owned(), spoken_bytes: 0 }, Vec::new());
    let _ = resume_text_submission(&mut pending, bounds.text_max_bytes, |piece| {
        pieces.push(piece.to_owned());
        Ok::<(), ()>(())
    });
    Ok(pieces)
}

/// Old `resume_text_submission` (`crates/oneiron-speech/src/tts/irodori_moss/submissions.rs`, FIX 10213): sends
/// what `pending` has not sent, piece by piece, each at most `max_bytes` and cut where speech allows. `send`
/// submits one piece and answers whether the queue took it; the cursor moves past a piece ONLY once it did, so a
/// refusal leaves exactly the unsent rest, and a retry sends nothing of the taken prefix again.
pub fn resume_text_submission<E>(pending: &mut PendingText, max_bytes: usize, mut send: impl FnMut(&str) -> Result<(), E>) -> Result<(), E> {
    while let Some(rest) = pending.text.get(pending.spoken_bytes..).filter(|rest| !rest.is_empty()) {
        let len = speakable_first_piece(rest, max_bytes.max(1));
        send(&rest[..len])?;
        pending.spoken_bytes += len;
    }
    Ok(())
}

/// The unsent rest of a pending text (old FIX 10213): what the queue took stays taken and the rest is kept
/// exactly. None when all of it went or the count is not at a character boundary of the text.
pub fn resume_text(pending: &PendingText) -> Option<String> {
    pending.text.get(pending.spoken_bytes..).filter(|rest| !rest.is_empty()).map(str::to_owned)
}

/// Old `handle_pcm`: mono PCM16LE AT THE RATE THE SERVER WAS CONFIGURED FOR (`configured_rate`, the old
/// `metadata.sample_rate`), not empty, whole samples; never sliced, whatever its size. Audio at another rate is
/// refused, never handed on to be played at the wrong speed. The old checks of the chunk order and of the answer
/// matched to its submission need the state of the open session (need G25): not carried here.
pub fn normalize_pcm(audio: ServerAudio<'_>, configured_rate: u32) -> WireResult<NormalizedPcm> {
    if audio.sample_rate != configured_rate || audio.channels != 1 || audio.encoding != AudioEncoding::Pcm16Le || audio.bytes.is_empty() || audio.bytes.len() % 2 != 0 {
        return Err(invalid("expected mono PCM16LE at the configured rate"));
    }
    Ok(NormalizedPcm { sample_rate: audio.sample_rate, pcm16le: audio.bytes.to_vec() })
}

/// Old `handle_error` and `ProviderFailure`: the host's bounded class, never the raw error. An unsupported
/// configuration refuses; every other code is a runtime failure that may go again.
pub fn classify_error(code: &str) -> Failure {
    match code {
        "unsupported_configuration" => Failure { detail: "unsupported_configuration".into(), ..Failure::of(FailureClass::Unsupported) },
        _ => Failure { detail: "runtime_failure".into(), ..Failure::of(FailureClass::ServerError) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const BOUNDS: Bounds = Bounds { text_max_bytes: 8 * 1024, voice_max_bytes: 4096, pending_max: 16 };

    #[test]
    fn a_long_text_goes_as_several_submissions_in_order_and_is_never_refused_for_length() {
        let text = "One. Two three. ".repeat(1000);
        let pieces = split_text(Model::Irodori, &text, "", BOUNDS).unwrap();
        assert!(pieces.len() > 1 && pieces.iter().all(|piece| piece.len() <= BOUNDS.text_max_bytes));
        assert!(pieces.iter().all(|piece| piece.ends_with(". ")));
        assert_eq!(pieces.concat(), text);
        assert!(split_text(Model::Moss, "", "", BOUNDS).is_err());
        assert!(split_text(Model::Moss, "hi", " ", BOUNDS).is_err());
        assert!(split_text(Model::Moss, "hi", &"v".repeat(4097), BOUNDS).is_err());
        // One character wider than the bound goes alone.
        assert_eq!(speakable_first_piece("日本", 2), 3);
    }

    #[test]
    fn a_refused_send_resumes_exactly_the_unsent_rest_fix_10213() {
        let pending = PendingText { text: "First. Second.".into(), spoken_bytes: 7 };
        assert_eq!(resume_text(&pending).as_deref(), Some("Second."));
        assert_eq!(resume_text(&PendingText { text: "ab".into(), spoken_bytes: 2 }), None);
        assert_eq!(resume_text(&PendingText { text: "日".into(), spoken_bytes: 1 }), None);
    }

    #[test]
    fn pcm_is_mono_pcm16le_of_whole_samples_and_never_sliced() {
        let big = vec![0u8; 2 * 1024 * 1024 + 2];
        let audio = |encoding, channels, bytes: &[u8]| normalize_pcm(ServerAudio { encoding, sample_rate: 24_000, channels, bytes }, 24_000).map(|pcm| pcm.pcm16le.len());
        // Audio at another rate than the server was configured for is refused (old `handle_pcm`).
        let at_48k = ServerAudio { encoding: AudioEncoding::Pcm16Le, sample_rate: 48_000, channels: 1, bytes: &[1, 2] };
        assert_eq!(normalize_pcm(at_48k, 24_000).unwrap_err().class, FailureClass::InvalidRequest);
        assert!(normalize_pcm(at_48k, 48_000).is_ok());
        assert_eq!(audio(AudioEncoding::Pcm16Le, 1, &big), Ok(big.len()));
        assert!(audio(AudioEncoding::PcmF32Le, 1, &[0; 4]).is_err());
        assert!(audio(AudioEncoding::Pcm16Le, 2, &[0; 4]).is_err());
        assert!(audio(AudioEncoding::Pcm16Le, 1, &[0; 3]).is_err());
        assert!(audio(AudioEncoding::Pcm16Le, 1, &[]).is_err());
        assert_eq!(classify_error("unsupported_configuration").class, FailureClass::Unsupported);
        assert_eq!(classify_error("anything").class, FailureClass::ServerError);
    }

    proptest! {
        #[test]
        fn the_pieces_are_the_text_without_its_blank_pieces_each_within_the_bound(text in "[a-z .!?\n日。]{0,300}", max in 1usize..40) {
            let pieces = speakable_pieces(&text, max);
            for piece in &pieces {
                prop_assert!(piece.len() <= max || piece.chars().count() == 1);
                prop_assert!(!piece.trim().is_empty());
            }
            let kept: String = pieces.concat();
            prop_assert_eq!(kept.split_whitespace().collect::<String>(), text.split_whitespace().collect::<String>());
        }
    }

    /// Old `resume_text_submission` (FIX 10213): the cursor moves past a piece only once the queue took it. A
    /// refusal partway leaves exactly the unsent rest; the retry sends that rest and nothing of the prefix again;
    /// every byte of the text goes once, in order, whitespace included.
    #[test]
    fn a_piece_the_queue_refuses_stays_unsent_and_a_retry_sends_exactly_the_rest_every_byte_in_order() {
        let text = "First one. \n\n   Second one. Third.";
        let mut pending = PendingText { text: text.into(), spoken_bytes: 0 };
        let mut taken: Vec<String> = Vec::new();
        let refused = resume_text_submission(&mut pending, 12, |piece| {
            if taken.len() == 2 {
                return Err("queue full");
            }
            taken.push(piece.to_owned());
            Ok(())
        });
        assert_eq!(refused, Err("queue full"));
        assert_eq!(pending.spoken_bytes, taken.concat().len(), "the cursor stands after the last piece taken");
        assert_eq!(resume_text(&pending).as_deref(), Some(&text[pending.spoken_bytes..]));
        resume_text_submission(&mut pending, 12, |piece| {
            taken.push(piece.to_owned());
            Ok::<(), &str>(())
        })
        .unwrap();
        assert_eq!(taken.concat(), text, "every byte once, in order");
        assert!(taken.iter().all(|piece| piece.len() <= 12), "{taken:?}");
        assert_eq!(resume_text(&pending), None);
        assert_eq!(split_text(Model::Irodori, text, "", Bounds { text_max_bytes: 12, ..BOUNDS }).unwrap().concat(), text, "a text's submissions hold every byte of it");
    }
}
