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

    // This oracle packs characters forward. Even a zero budget admits one scalar.
    fn packed(text: &str, budget: usize) -> Vec<String> {
        let mut pieces: Vec<String> = Vec::new();
        for ch in text.chars() {
            if let Some(last) = pieces.last_mut()
                && last.len() + ch.len_utf8() <= budget
            {
                last.push(ch);
            } else {
                pieces.push(ch.to_string());
            }
        }
        pieces
    }

    proptest! {
        #[test]
        fn split_and_count_agree_on_whole_characters(text in "\\PC{0,200}", split_at in 0usize..40) {
            let expected = packed(&text, split_at);
            prop_assert_eq!(split_text_count(&text, split_at), expected.len());
            prop_assert_eq!(split_text(&text, split_at), expected);
        }

        #[test]
        fn the_idle_deadline_never_stands_before_the_last_part(last in any::<u64>(), after in any::<i64>()) {
            let exact = i128::from(last) + 1_000 * i128::from(after.max(0));
            prop_assert_eq!(idle_at(Moment(last), after).0, u64::try_from(exact).unwrap_or(u64::MAX));
        }

        #[test]
        fn flushes_keep_exactly_one_pending_piece(parts in proptest::collection::vec("\\PC{0,24}", 0..12), split_at in 0usize..40) {
            let mut posted = Vec::new();
            let mut saved = String::new();
            for part in &parts {
                saved.push_str(part);
                let expected = packed(&saved, split_at);
                let tail = expected.last().map_or("", String::as_str);
                let cut = flush_cut(&saved, split_at);
                prop_assert_eq!(cut.is_some(), expected.len() > 1);
                let (prefix, pending) = saved.split_at(cut.unwrap_or(0));
                prop_assert_eq!(pending, tail);
                posted.extend(split_text(prefix, split_at).into_iter().map(str::to_owned));
                saved = pending.to_owned();
            }
            posted.extend(split_text(&saved, split_at).into_iter().map(str::to_owned));
            let whole = parts.concat();
            prop_assert_eq!(&posted, &packed(&whole, split_at));
            prop_assert_eq!(posted, split_text(&whole, split_at));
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
