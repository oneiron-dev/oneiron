// PORTED FROM crates/oneiron-speech/src/tts/irodori_moss.rs @ fc850abbb26
//! Irodori and MOSS speech: a text is split and resumed across refused sends. PORT, values in and out, of
//! `crates/oneiron-speech/src/tts/irodori_moss.rs` (531) and `tts/irodori_moss/` (`adapter.rs` 311,
//! `submissions.rs` 96). The queue of pending and held submissions is not carried: the walk tries again; the bounds
//! are the Settings `wire_speech_irodori.text_max_bytes`, `.voice_max_bytes` and `.pending_max`.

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
        return text.chars().next().expect("text exceeds the byte limit").len_utf8();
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
        resume_text_submission(&mut pending, 12, |piece| {
            taken.push(piece.to_owned());
            Ok::<(), &str>(())
        })
        .unwrap();
        assert_eq!(taken.concat(), text, "every byte once, in order");
        assert!(taken.iter().all(|piece| piece.len() <= 12), "{taken:?}");
        assert_eq!(pending.spoken_bytes, text.len(), "nothing is left unsent");
        assert_eq!(split_text(Model::Irodori, text, "", Bounds { text_max_bytes: 12, ..BOUNDS }).unwrap().concat(), text, "a text's submissions hold every byte of it");
    }
}
