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

/// The deadline of a stream that is never ended as idle: `talk.stream.idle_after` is not set.
pub const NEVER: Moment = Moment(u64::MAX);

/// When a stream whose last part came at `last` is ended as idle: `idle_after_s` seconds later. A value below 0
/// reads as 0; the sum saturates, so a key that is not set (`declaration::NO_LIMIT`) gives [`NEVER`].
pub fn idle_at(last: Moment, idle_after_s: i64) -> Moment {
    Moment(last.0.saturating_add(u64::try_from(idle_after_s).unwrap_or(0).saturating_mul(1_000)))
}

/// A text as the messages of one turn: pieces of at most `split_at` bytes, cut between characters, in order. No
/// piece is empty, the pieces joined are the text, and a text of at most `split_at` bytes is one piece. A
/// `split_at` smaller than one character still takes one character a piece: nothing is refused and nothing is lost.
// CHOICE[TALK-split]: a text over the bound is split, not refused (the design follows `#interrupted-reply-built`).
pub fn split_text(text: &str, split_at: usize) -> Vec<&str> {
    pieces(text, split_at).collect()
}

/// How many pieces [`split_text`] makes of a text, with none of them collected.
pub fn split_text_count(text: &str, split_at: usize) -> usize {
    pieces(text, split_at).count()
}

/// The pieces of [`split_text`], each cut as it is asked for.
fn pieces(text: &str, split_at: usize) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let mut cut = split_at.min(rest.len());
        while cut > 0 && !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        if cut == 0 {
            cut = rest.chars().next()?.len_utf8();
        }
        let (piece, after) = rest.split_at(cut);
        rest = after;
        Some(piece)
    })
}

/// Where an append that brings a stream's saved text past `split_at` cuts it: the text before the cut is posted in
/// that act as the next messages of the stream's turn, and the rest stays saved as the stream's one part. The cut
/// is the start of the LAST piece of `split_text`, so what stays is never empty and never over the bound (the
/// stream's end always has a message to carry the end), and the messages of a stream flushed along the way are
/// exactly the pieces of its whole text split once. `None` while the text is one piece (also one character longer
/// than a `split_at` of 0 to 3): then nothing is posted, never an empty text, and the part is saved as before.
pub fn flush_cut(text: &str, split_at: usize) -> Option<usize> {
    let cut = text.len() - pieces(text, split_at).last().map_or(0, |last| last.len());
    (cut > 0).then_some(cut)
}

/// The id of the turn a stream's first hand-over writes: made from the STREAM's id, so the stream's row names its
/// turn from the begin on and every hand-over of one stream writes into that one turn.
pub fn turn_of_stream(stream: Id) -> Id {
    crate::turn_plan::turn_id(stream)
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

    proptest! {
        // The flush of a stream, on values. The state between two appends is only what the rows hold (the messages
        // already posted, the one saved text), so a close and a reopen between two flushes loses nothing: every
        // step below is made from those two values alone.
        #[test]
        fn a_stream_flushed_along_the_way_posts_every_byte_once_in_order_as_the_pieces_of_its_whole_text(parts in proptest::collection::vec("\\PC{0,24}", 0..12), split_at in 0usize..40) {
            let (mut posted, mut saved): (Vec<String>, String) = (Vec::new(), String::new());
            for part in &parts {
                let arrived = [saved.as_str(), part.as_str()].concat();
                let cut = flush_cut(&arrived, split_at);
                prop_assert_eq!(cut.is_some(), split_text(&arrived, split_at).len() > 1, "a flush is planned exactly when the saved text is past one piece");
                // A split of 0 to 3 and one character longer than it: no flush, so no empty text is handed over.
                prop_assert!(cut.is_none_or(|cut| cut > 0 && cut < arrived.len() && arrived.len() > split_at), "a flush posts some text and keeps some");
                let (posting, keeping) = arrived.split_at(cut.unwrap_or(0));
                posted.extend(split_text(posting, split_at).into_iter().map(str::to_string));
                prop_assert!(arrived.is_empty() || (!keeping.is_empty() && split_text(keeping, split_at).len() == 1), "what stays saved is one piece, never empty");
                saved = keeping.to_string();
            }
            // The stream's end posts what is saved.
            posted.extend(split_text(&saved, split_at).into_iter().map(str::to_string));
            let whole = parts.concat();
            prop_assert_eq!(posted.concat(), whole.clone(), "every byte of every part lands in exactly one message, in order");
            prop_assert!(posted.iter().all(|message| !message.is_empty() && (message.len() <= split_at || message.chars().count() == 1)), "no message is over the split");
            prop_assert_eq!(posted, split_text(&whole, split_at).into_iter().map(str::to_string).collect::<Vec<_>>(), "the same messages as the whole text posted at once");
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
