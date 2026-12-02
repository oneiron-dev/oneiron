// PORTED FROM crates/oneiron/src/conversation_dag/quote_strips.rs, reply.rs @ fc850abbb26
//! The strips of what replies quote, paged, and the strip of what one reply answers. The spine hands in the quote
//! facts of a thread and what the reader's view admits; these functions order, filter, page and group them, and
//! read a reply's target. Who may read is the view's: nothing here widens it.

use crate::quote_anchor::QuoteAnchor;
use crate::room_pages::{PageCut, PageRefused, cut_page_after};
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::{Id, hex};
use std::collections::{BTreeMap, BTreeSet};

/// The most strips one page serves by default; today's `conversation_dag.reply_strips.max_page`.
pub const REPLY_STRIPS_PAGE_ROWS: usize = 256;

/// One quote on a thread, before the reader's view is applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuoteFact {
    /// The turn the citing record is part of, or is.
    pub reply: Id,
    /// The record that cites the quote: a message, or the reply turn itself (FIX 2028).
    pub citer: Id,
    /// The citing message's order within its turn; 0 when the turn cites.
    pub order: u32,
    /// The quoted message's turn.
    pub turn: Id,
    pub anchor: QuoteAnchor,
    /// The quoted message and its turn are live rows, so the reader must reach them; an erased one shows only
    /// its redaction.
    pub target_live: bool,
    /// When the reply was spoken.
    pub at: u64,
}

impl QuoteFact {
    /// The citing message; `None` when the reply turn cites.
    pub fn reply_message(&self) -> Option<Id> {
        (self.citer != self.reply).then_some(self.citer)
    }

    /// Every row the reader's view must give for this strip to show.
    pub fn rows_to_admit(&self) -> impl Iterator<Item = Id> {
        let target = self.target_live.then_some([self.turn, self.anchor.message()]);
        [self.reply].into_iter().chain(self.reply_message()).chain(target.into_iter().flatten())
    }
}

/// Orders a room's quote facts by (time, reply, message order, citer).
pub fn order_quote_facts(facts: &mut [QuoteFact]) {
    facts.sort_by_key(|fact| (fact.at, fact.reply, fact.order, fact.citer));
}

/// The facts whose every row the reader's view gives: a withheld strip never fills a slot or becomes the cursor.
pub fn facts_in_view(facts: Vec<QuoteFact>, admitted: &BTreeSet<Id>) -> Vec<QuoteFact> {
    facts.into_iter().filter(|fact| fact.rows_to_admit().all(|row| admitted.contains(&row))).collect()
}

/// One page of strips: the cursor names a strip's citer.
pub fn cut_strip_page(facts: &[QuoteFact], after: Option<Id>, rows_max: usize) -> Result<PageCut, PageRefused> {
    cut_page_after(facts, |fact| fact.citer, after, rows_max)
}

/// The facts of a page grouped by the message they quote, groups in the order their first strip comes, strips in
/// reply order: `(quoted message, indexes into facts)`.
pub fn group_by_quoted_message(facts: &[QuoteFact]) -> Vec<(Id, Vec<usize>)> {
    let mut groups: Vec<(Id, Vec<usize>)> = Vec::new();
    let mut place = BTreeMap::new();
    for (index, fact) in facts.iter().enumerate() {
        let message = fact.anchor.message();
        let at = *place.entry(message).or_insert_with(|| {
            groups.push((message, Vec::new()));
            groups.len() - 1
        });
        groups[at].1.push(index);
    }
    groups
}

/// The revision a reply pins of what it answers: the plain BLAKE3 hash of the text, in hex.
pub fn text_revision(text: &[u8]) -> String {
    hex::encode(&file_hash(text))
}

/// What one reply answers, as its reader finds it now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplyTargetState<'a> {
    /// Its words sit in a turn the reader does not read (FIX 5652, FIX 5938).
    Withheld,
    /// It stands: `pinned` is what its revision is taken over (a turn's body, a message's text), `text` the
    /// words it shows (none when it keeps no text).
    Live { pinned: &'a [u8], text: Option<&'a str> },
    /// Missing, deleted, or not the kind the pointer names.
    Gone,
}

/// The strip of what a reply answers: its text only while it stands at the pinned revision; a withheld target
/// tells no stale bit, so its reader learns nothing of whether it changed (FIX 5871).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplyStripReading {
    pub text: Option<String>,
    pub stale: Option<bool>,
    pub withheld: bool,
}

/// Reads a reply's target against the `revision` the reply pinned (from [`text_revision`]).
pub fn read_reply_target(revision: &str, state: ReplyTargetState<'_>) -> ReplyStripReading {
    let (text, stale) = match state {
        ReplyTargetState::Withheld => return ReplyStripReading { text: None, stale: None, withheld: true },
        ReplyTargetState::Gone => (None, Some(true)),
        ReplyTargetState::Live { pinned, text } if text_revision(pinned) == revision => {
            (text.map(str::to_owned), Some(false))
        }
        ReplyTargetState::Live { .. } => (None, Some(true)),
    };
    ReplyStripReading { text, stale, withheld: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    const TEST: Purpose = Purpose::new("talk.test.strip");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    fn fact(reply: u8, citer: u8, message: u8, at: u64) -> QuoteFact {
        let anchor = QuoteAnchor::Document { message: id(message), citation: id(citer) };
        QuoteFact { reply: id(reply), citer: id(citer), order: 0, turn: id(50), anchor, target_live: true, at }
    }

    #[test]
    fn a_strip_shows_only_when_the_view_gives_every_row_it_names() {
        let quoted = fact(1, 2, 3, 0);
        let all = BTreeSet::from([id(1), id(2), id(3), id(50)]);
        assert_eq!(facts_in_view(vec![quoted], &all).len(), 1);
        for missing in [id(1), id(2), id(3), id(50)] {
            let mut view = all.clone();
            view.remove(&missing);
            assert!(facts_in_view(vec![quoted], &view).is_empty());
        }
        let erased = QuoteFact { target_live: false, ..quoted };
        assert_eq!(facts_in_view(vec![erased], &BTreeSet::from([id(1), id(2)])).len(), 1);
    }

    #[test]
    fn fix_2028_one_strip_per_citing_message_grouped_by_the_message_quoted() {
        let mut facts = vec![fact(1, 1, 9, 30), fact(2, 3, 8, 10), fact(2, 4, 9, 10)];
        facts[2].order = 1;
        order_quote_facts(&mut facts);
        assert_eq!(facts.iter().map(|fact| fact.citer).collect::<Vec<_>>(), vec![id(3), id(4), id(1)]);
        assert_eq!(facts[2].reply_message(), None);
        assert_eq!(facts[0].reply_message(), Some(id(3)));
        assert_eq!(group_by_quoted_message(&facts), vec![(id(8), vec![0]), (id(9), vec![1, 2])]);
        let page = cut_strip_page(&facts, Some(id(3)), 1).unwrap();
        assert_eq!(page, PageCut { start: 1, end: 2, next_after: Some(id(4)) });
        assert_eq!(cut_strip_page(&facts, Some(id(77)), 1), Err(PageRefused::CursorNotInList));
    }

    #[test]
    fn fix_5871_a_withheld_target_tells_no_stale_bit_and_a_changed_one_no_text() {
        let pinned = text_revision(b"hello");
        let live = read_reply_target(&pinned, ReplyTargetState::Live { pinned: b"hello", text: Some("hello") });
        assert_eq!(live, ReplyStripReading { text: Some("hello".into()), stale: Some(false), withheld: false });
        let changed = read_reply_target(&pinned, ReplyTargetState::Live { pinned: b"hullo", text: Some("hullo") });
        assert_eq!((changed.text, changed.stale), (None, Some(true)));
        let withheld = read_reply_target(&pinned, ReplyTargetState::Withheld);
        assert_eq!(withheld, ReplyStripReading { text: None, stale: None, withheld: true });
        assert_eq!(read_reply_target(&pinned, ReplyTargetState::Gone).stale, Some(true));
    }
}
