//! A turn that arrives in parts, as values: the keys of a stream's rows, the split of a long text into the
//! messages of one turn, and when an idle stream is ended.
//!
//! REWRITTEN FROM crates/oneiron/src/memory/witness/stream/ (admission, storage, lifecycle, completion) @
//! fc850abbb26: one row for a stream and one for each saved part, on one machine; the idle end is a deadline of the
//! Schedule and no pump; a text over `talk.message.split_at` goes on in a further message and is not refused.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;

/// The purpose a stream's id is made under: from the act that began it.
pub const PURPOSE_STREAM: Purpose = Purpose::new("talk.stream");

/// The id of the stream an act begins.
pub fn stream_id(act: Id) -> Id {
    Id::of(PURPOSE_STREAM, &[act.to_stored().as_slice()])
}

/// The key of a stream's row: the stored id of the person whose turn arrives, then `/stream/` and the stream's id,
/// so the row goes with an erase of that person, and only that person's own call finds it.
pub fn stream_key(writer: Id, stream: Id) -> RowKey {
    RowKey::new(crate::kinds::STREAM, [writer.to_stored().as_slice(), b"/stream/", stream.to_stored().as_slice()].concat())
}

/// The key of the saved part `order` of the stream whose row is `stream`: that row's key, then `/` and the order.
pub fn part_key(stream: &RowKey, order: u32) -> RowKey {
    RowKey::new(crate::kinds::STREAM_PART, [stream.key.as_slice(), b"/", order.to_be_bytes().as_slice()].concat())
}

/// When a stream whose last part came at `last` is ended as idle: `idle_after_s` seconds later. A value below 0
/// reads as 0; the sum saturates.
pub fn idle_at(last: Moment, idle_after_s: i64) -> Moment {
    Moment(last.0.saturating_add(u64::try_from(idle_after_s).unwrap_or(0).saturating_mul(1_000)))
}

/// A text as the messages of one turn: pieces of at most `split_at` bytes, cut between characters, in order. No
/// piece is empty, the pieces joined are the text, and a text of at most `split_at` bytes is one piece. A
/// `split_at` smaller than one character still takes one character a piece: nothing is refused and nothing is lost.
// CHOICE[TALK-split]: a text over the bound is split, not refused (the design follows `#interrupted-reply-built`).
pub fn split_text(text: &str, split_at: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut cut = split_at.min(rest.len());
        while cut > 0 && !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        if cut == 0 {
            cut = rest.chars().next().map_or(rest.len(), char::len_utf8);
        }
        let (piece, after) = rest.split_at(cut);
        pieces.push(piece);
        rest = after;
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_split_text_loses_nothing_and_no_piece_is_empty_or_over_the_bound(text in "\\PC{0,200}", split_at in 0usize..40) {
            let pieces = split_text(&text, split_at);
            prop_assert_eq!(pieces.concat(), text.clone());
            prop_assert!(pieces.iter().all(|piece| !piece.is_empty()));
            prop_assert!(pieces.iter().all(|piece| piece.len() <= split_at.max(4) && (piece.len() <= split_at || piece.chars().count() == 1)));
            if text.len() <= split_at && !text.is_empty() {
                prop_assert_eq!(pieces.len(), 1);
            }
        }

        #[test]
        fn the_idle_deadline_never_stands_before_the_last_part(last in any::<u64>(), after in any::<i64>()) {
            let due = idle_at(Moment(last), after);
            prop_assert!(due.0 >= last);
            if (0..1_000_000).contains(&after) && last < u64::MAX / 2 {
                prop_assert_eq!(due.0 - last, after as u64 * 1_000);
            }
        }
    }

    #[test]
    fn a_part_hangs_on_its_streams_key_and_a_stream_on_its_writers_id() {
        let (writer, stream) = (Id::of(PURPOSE_STREAM, &[b"a person"]), stream_id(Id::of(PURPOSE_STREAM, &[b"an act"])));
        let key = stream_key(writer, stream);
        assert!(key.key.starts_with(&writer.to_stored()) && key.key[writer.to_stored().len()..].starts_with(b"/stream/"));
        let part = part_key(&key, 7);
        assert!(part.key.starts_with(&key.key) && part.key[key.key.len()] == b'/');
        assert_ne!(part_key(&key, 7), part_key(&key, 8));
        assert_ne!(stream_key(writer, stream), stream_key(stream, writer), "another person's call makes another key");
    }
}
