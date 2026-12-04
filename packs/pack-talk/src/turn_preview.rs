// PORTED FROM crates/oneiron/src/conversation/preview.rs, retrieval_turn.rs, memory/conversation_preview.rs @ fc850abbb26
//! A conversation's preview as plain values: which turns it looks at and in what order, which message of a turn
//! it shows, the snippet it clips to, and a turn's place among the conversation's turns.

use core_pack_api::base::Id;

/// The Unicode scalars a preview shows at most: 49 and an ellipsis when the text is longer.
pub const SNIPPET_SCALARS: usize = 50;

/// `source` clipped to [`SNIPPET_SCALARS`] scalars.
pub fn snippet(source: &str) -> String {
    let mut clipped = source.char_indices().map(|(at, _)| at);
    match clipped.nth(SNIPPET_SCALARS) {
        None => source.to_owned(),
        Some(_) => source.chars().take(SNIPPET_SCALARS - 1).chain(std::iter::once('…')).collect(),
    }
}

/// One message of a turn as a preview reads it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewMessage<'a> {
    pub id: Id,
    pub visible: bool,
    pub text: Option<&'a str>,
    pub order: u64,
}

/// The text a turn's preview shows: its latest visible message with text, by its order in the turn then its id;
/// else the turn's own text.
pub fn turn_preview_text<'a>(
    messages: impl IntoIterator<Item = PreviewMessage<'a>>,
    turn_text: Option<&'a str>,
) -> Option<&'a str> {
    messages
        .into_iter()
        .filter(|message| message.visible)
        .filter_map(|message| message.text.map(|text| (message.order, message.id, text)))
        .max_by_key(|(order, id, _)| (*order, *id))
        .map(|(_, _, text)| text)
        .or(turn_text)
}

/// The turns a preview looks at, the one it prefers first: the selected main line from its head back when a head
/// is selected (`main_line`, root first), else every turn by time then id, the latest first. Only turns the reader
/// reads are handed in and kept, so a turn the reader may not read never decides it.
pub fn preview_order(main_line: Option<Vec<Id>>, mut readable: Vec<(u64, Id)>) -> Vec<Id> {
    match main_line {
        Some(path) => {
            readable.sort_unstable_by_key(|(_, id)| *id);
            let reads = |id: &Id| readable.binary_search_by_key(id, |(_, turn)| *turn).is_ok();
            path.into_iter().rev().filter(reads).collect()
        }
        None => {
            readable.sort_unstable_by(|left, right| right.cmp(left));
            readable.into_iter().map(|(_, id)| id).collect()
        }
    }
}

/// The place of `turn` among a conversation's live turns by time then id, or their count when it is not written
/// yet: the index a recall stamps for the turn it ran for.
pub fn turn_place(mut turns: Vec<(u64, Id)>, turn: Id) -> u64 {
    turns.sort_unstable();
    let place = turns.iter().position(|(_, id)| *id == turn).unwrap_or(turns.len());
    u64::try_from(place).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("talk.test.preview");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    #[test]
    fn a_preview_shows_the_latest_visible_message_with_text_else_the_turn_text() {
        let message = |n, visible, text, order| PreviewMessage { id: id(n), visible, text, order };
        let messages =
            [message(1, true, Some("first"), 0), message(2, false, Some("hidden"), 5), message(3, true, None, 9)];
        assert_eq!(turn_preview_text(messages, Some("turn")), Some("first"));
        assert_eq!(turn_preview_text([message(2, false, Some("hidden"), 5)], Some("turn")), Some("turn"));
        let tie = [message(4, true, Some("a"), 1), message(5, true, Some("b"), 1)];
        let later = if id(4) > id(5) { "a" } else { "b" };
        assert_eq!(turn_preview_text(tie, None), Some(later));
    }

    #[test]
    fn a_preview_follows_the_main_line_from_its_head_else_the_latest_turn_first() {
        let readable = vec![(5, id(1)), (9, id(2)), (7, id(3))];
        assert_eq!(preview_order(Some(vec![id(1), id(4), id(2)]), readable.clone()), vec![id(2), id(1)]);
        assert_eq!(preview_order(None, readable), vec![id(2), id(3), id(1)]);
        assert_eq!(turn_place(vec![(9, id(2)), (5, id(1))], id(2)), 1);
        assert_eq!(turn_place(vec![(9, id(2)), (5, id(1))], id(7)), 2);
    }

    proptest! {
        #[test]
        fn a_snippet_is_the_text_up_to_fifty_scalars_else_forty_nine_and_an_ellipsis(text in "\\PC{0,80}") {
            let scalars: Vec<char> = text.chars().collect();
            let expected = if scalars.len() <= 50 { text.clone() } else { scalars[..49].iter().chain(['…'].iter()).collect() };
            prop_assert_eq!(snippet(&text), expected);
        }
    }
}
