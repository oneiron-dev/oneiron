// PORTED FROM crates/oneiron/src/entity_doc/verbs.rs @ fc850abbb26
//! The rules of an anchored edit over plain values: the quote an anchor keeps of a span and the hash that
//! seals it, where each of the three edits lands, and which way a whole new text goes. The document, its
//! versions and its cursors are the core's; the caller resolves an anchor's cursors to two offsets in
//! Unicode scalars and hands them here.

use core_pack_api::base::fingerprint::file_hash;

/// The hash an anchor keeps of its quote: the BLAKE3 of the quote's bytes (old lines 41 to 46). Every
/// write and every check of an anchor's hash goes through here.
pub fn quote_hash(quote: &str) -> [u8; 32] {
    file_hash(quote.as_bytes())
}

/// A quote as an anchor holds it: the text it was issued with and the hash of that text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SealedQuote<'a> {
    pub text: &'a str,
    pub hash: &'a [u8; 32],
}

impl SealedQuote<'_> {
    /// Whether `current`, the span the anchor resolves to now, is still the quote it was issued with: its
    /// hash and its text both (old lines 593 to 596).
    pub fn still_reads(&self, current: &str) -> bool {
        quote_hash(current) == *self.hash && current == self.text
    }
}

/// Why an anchor or an anchored edit is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorRefusal {
    /// `start > end`, or `end` past the text's length in Unicode scalars (old line 400).
    SpanOutOfBounds,
    /// The anchor names another entity's document (old line 433).
    AnotherDocument,
    /// The anchor's cursors resolve to a start after their end (old line 472).
    Drifted,
    /// A replace whose span no longer reads its quote (old line 574): the anchor is detached.
    QuotedSpanChanged,
    /// The span at the anchor's own version does not read the anchor's quote and hash (`pins.rs` line 254).
    QuoteNotAtVersion,
}

/// The text of `start..end` in `text`, counted in Unicode scalars (old lines 399 to 408): the quote an
/// anchor made there keeps. One pass over the text up to `end`.
pub fn quote_of_span(text: &str, start: usize, end: usize) -> Result<String, AnchorRefusal> {
    CharIndex::at(text, [start, end]).span(start, end).map(str::to_owned)
}

/// The byte where each of a FEW character offsets of a text starts, found in one walk of the text that stops at the
/// last of them: a call indexes the offsets its edits name, once, and reads each span by two look-ups. Its size is
/// the number of offsets named, never the text's (a call holds up to 4,096 edits of a text up to 16 MiB).
pub struct CharIndex<'a> {
    text: &'a str,
    bytes: std::collections::BTreeMap<usize, usize>,
}

impl<'a> CharIndex<'a> {
    /// The offsets `at` (in characters; the text's length is one too); an offset past the text is not indexed.
    pub fn at(text: &'a str, at: impl IntoIterator<Item = usize>) -> CharIndex<'a> {
        let mut bytes: std::collections::BTreeMap<usize, Option<usize>> = at.into_iter().map(|offset| (offset, None)).collect();
        let last = bytes.keys().next_back().copied().unwrap_or(0);
        for (offset, byte) in text.char_indices().map(|(byte, _)| byte).chain(std::iter::once(text.len())).enumerate().take(last.saturating_add(1)) {
            if let Some(slot) = bytes.get_mut(&offset) {
                *slot = Some(byte);
            }
        }
        CharIndex { text, bytes: bytes.into_iter().filter_map(|(offset, byte)| Some((offset, byte?))).collect() }
    }

    /// The characters `start..end` (Unicode scalars), both offsets indexed; a span that starts after its end or ends
    /// past the text is out of bounds.
    pub fn span(&self, start: usize, end: usize) -> Result<&'a str, AnchorRefusal> {
        if start > end {
            return Err(AnchorRefusal::SpanOutOfBounds);
        }
        match (self.bytes.get(&start), self.bytes.get(&end)) {
            (Some(from), Some(to)) => Ok(&self.text[*from..*to]),
            _ => Err(AnchorRefusal::SpanOutOfBounds),
        }
    }
}

/// The three anchored edits (old lines 49 to 58). Each is placed by the anchor's live cursors, never by
/// stale integer offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditPlacement {
    /// Replace the anchor's span, only while it still reads its quote.
    ReplaceQuotedSpan,
    /// Insert right after the anchor's span.
    InsertAfterAnchor,
    /// Append right after the section's span.
    AppendToSection,
}

/// What one anchored edit does to the text, in Unicode scalar offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplicePlan {
    /// The span taken out, `(start, end)`: empty (`start == end`) except for a replace.
    pub delete: (usize, usize),
    /// Where the new text goes in, after the delete.
    pub insert_at: usize,
    /// Where the new text landed, or `None` when a replace wrote the very text it replaced: that says
    /// nothing new (FIX 1227).
    pub landed_at: Option<usize>,
}

/// Plans one anchored edit (old lines 427 to 436, 472 to 474 and 554 to 588), in the old order: the
/// anchor's document, then the resolved span, then (for a replace) the quote. `resolved` is the span the
/// anchor's cursors give at the live version; `live` is the live text, indexed once for the call.
pub fn plan_anchored_edit<E: PartialEq>(
    placement: EditPlacement,
    (anchor_entity, entity): (&E, &E),
    (start, end): (usize, usize),
    quote: SealedQuote<'_>,
    live: &CharIndex<'_>,
    replacement: &str,
) -> Result<SplicePlan, AnchorRefusal> {
    if anchor_entity != entity {
        return Err(AnchorRefusal::AnotherDocument);
    }
    if start > end {
        return Err(AnchorRefusal::Drifted);
    }
    if placement != EditPlacement::ReplaceQuotedSpan {
        return Ok(SplicePlan { delete: (end, end), insert_at: end, landed_at: Some(end) });
    }
    // A span past the end reads no quote, as the old file's short read of it did not.
    let current = live.span(start, end).map_err(|_| AnchorRefusal::QuotedSpanChanged)?;
    if !quote.still_reads(current) {
        return Err(AnchorRefusal::QuotedSpanChanged);
    }
    let landed_at = (current != replacement).then_some(start);
    Ok(SplicePlan { delete: (start, end), insert_at: start, landed_at })
}

/// The edits of ONE call, planned on one read and landed as one operation (FIX 9848). The old verb applied
/// the edits of a call one after another, so a later edit met the text the earlier ones had left, and one
/// whose anchor they had changed rolled the whole set back. Planned on one read, that is asked here: the
/// spans the earlier edits took out (apart from one another, kept by their start) and the places they put
/// text in. Each question is one look-up in a sorted set, whatever the number of edits.
#[derive(Debug, Default)]
pub struct EarlierEditsOfTheCall {
    taken: std::collections::BTreeMap<usize, usize>,
    put_in: std::collections::BTreeSet<usize>,
}

impl EarlierEditsOfTheCall {
    /// Whether an edit whose anchor resolves to `start..end` finds that anchor changed by an earlier edit of
    /// the call: its span, or the character one of its cursors stands after, was taken out; or, for a
    /// replace, an earlier edit put text inside the span (from its first cursor on), so the span no longer
    /// reads its quote.
    pub fn changed_the_anchor(&self, (start, end): (usize, usize), replaces: bool) -> bool {
        let gone = |at: usize| self.taken.range(..=at).next_back().is_some_and(|(_, to)| at < *to);
        // The spans are apart: only the last that starts before `end` can reach past `start`.
        self.taken.range(..end).next_back().is_some_and(|(_, to)| start < *to)
            || start.checked_sub(1).is_some_and(gone)
            || end.checked_sub(1).is_some_and(gone)
            || (replaces && start < end && self.put_in.range(start..end).next().is_some())
    }

    /// Notes an edit that says something new.
    pub fn note(&mut self, plan: &SplicePlan) {
        if plan.delete.0 < plan.delete.1 {
            self.taken.insert(plan.delete.0, plan.delete.1);
        }
        self.put_in.insert(plan.insert_at);
    }
}

/// Where the text of each edit of one call stands once all of them landed as ONE operation, in Unicode
/// scalars of the text after it: for each plan (with the count of characters it puts in) the span of those
/// characters; `None` for an edit that said nothing new. Texts go in by their place; two at one place stand
/// the later of the call first, as the core places a later change of one edit before an earlier one's at the
/// same character (and as the old verb's second insert at one anchor landed before its first).
pub fn landed_spans(plans: &[(SplicePlan, usize)]) -> Vec<Option<(usize, usize)>> {
    let mut order: Vec<usize> = (0..plans.len()).filter(|i| plans[*i].0.landed_at.is_some()).collect();
    order.sort_by_key(|i| (plans[*i].0.insert_at, std::cmp::Reverse(*i)));
    let mut landed = vec![None; plans.len()];
    let (mut put_in, mut taken, mut reach) = (0usize, 0usize, 0usize);
    for i in order {
        let (plan, chars) = plans[i];
        // Of the characters taken out so far, those before this place: only the last span can reach past it.
        let start = plan.insert_at + put_in - (taken - reach.saturating_sub(plan.insert_at));
        landed[i] = Some((start, start + chars));
        put_in += chars;
        taken += plan.delete.1 - plan.delete.0;
        reach = reach.max(plan.delete.1);
    }
    landed
}

/// How the diff of a whole new text against its base ran, as the core's handle reports it: a body has
/// no clock, so it reads only this (CHOICE[DOCED-8]). A diff that fails for any reason ran out, as the
/// old file read any error of the diff (old line 254).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRun {
    Finished,
    RanOut,
}

/// Where a whole new text goes (old lines 233 to 340).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WholeTextRoute {
    /// The diff's small operations merge into the head; no concurrent edit is overwritten.
    MergeIntoHead,
    /// The diff finished, but the writer may not write the head: its operations wait as a fork.
    ProposedFork,
    /// The whole text is kept, complete, as a rewrite fork, and never a partly found diff (DOCED-I4). It
    /// does not go to the head without a switch, whatever the writer's power (old line 186).
    RewriteFork,
}

/// Routes a whole new text (old lines 243 to 320), in the old order: the wait, then the diff, then the
/// writer's power. A wait of 0 takes the rewrite fork at once and the diff is not run (old line 243).
pub fn route_whole_text(
    diff_wait_ms: u32,
    run_diff: impl FnOnce(u32) -> DiffRun,
    may_write_head: bool,
) -> WholeTextRoute {
    if diff_wait_ms == 0 || run_diff(diff_wait_ms) == DiffRun::RanOut {
        WholeTextRoute::RewriteFork
    } else if may_write_head {
        WholeTextRoute::MergeIntoHead
    } else {
        WholeTextRoute::ProposedFork
    }
}

/// Whether a whole new text says anything its base did not: a text equal to its base is no prose of its
/// writer's (old lines 231 to 241, FIX 1227).
pub fn whole_text_says_new(text: &str, base_text: &str) -> bool {
    text != base_text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every offset of a short text indexed.
    fn whole(text: &str) -> CharIndex<'_> {
        CharIndex::at(text, 0..=text.chars().count())
    }

    /// The plan carried out on a plain string, as the core's handle would on the document.
    fn apply(text: &str, plan: SplicePlan, replacement: &str) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        chars.drain(plan.delete.0..plan.delete.1);
        chars.splice(plan.insert_at..plan.insert_at, replacement.chars());
        chars.into_iter().collect()
    }

    #[test]
    fn quote_hash_is_the_plain_blake3_of_the_quote() {
        assert_eq!(quote_hash("abc"), file_hash(b"abc"));
        assert_ne!(quote_hash("abc"), quote_hash("abd"));
    }

    #[test]
    fn quote_of_span_counts_unicode_scalars_and_refuses_out_of_bounds() {
        let text = "héllo wörld";
        assert_eq!(quote_of_span(text, 1, 4).unwrap(), "éll");
        assert_eq!(quote_of_span(text, 6, 11).unwrap(), "wörld");
        assert_eq!(quote_of_span(text, 11, 11).unwrap(), "");
        assert_eq!(quote_of_span("", 0, 0).unwrap(), "");
        assert_eq!(quote_of_span(text, 3, 2), Err(AnchorRefusal::SpanOutOfBounds));
        assert_eq!(quote_of_span(text, 0, 12), Err(AnchorRefusal::SpanOutOfBounds));
        assert_eq!(quote_of_span(text, 12, 12), Err(AnchorRefusal::SpanOutOfBounds));
    }

    #[test]
    fn a_replace_lands_only_while_its_span_reads_the_quote() {
        let text = "one two three";
        let hash = quote_hash("two");
        let quote = SealedQuote { text: "two", hash: &hash };
        let plan = plan_anchored_edit(EditPlacement::ReplaceQuotedSpan, (&1, &1), (4, 7), quote, &whole(text), "2").unwrap();
        assert_eq!(plan, SplicePlan { delete: (4, 7), insert_at: 4, landed_at: Some(4) });
        assert_eq!(apply(text, plan, "2"), "one 2 three");
        let moved = "one TWO three";
        let refused = plan_anchored_edit(EditPlacement::ReplaceQuotedSpan, (&1, &1), (4, 7), quote, &whole(moved), "2");
        assert_eq!(refused, Err(AnchorRefusal::QuotedSpanChanged));
    }

    #[test]
    fn a_replace_with_a_hash_that_does_not_seal_its_quote_is_refused() {
        let wrong = quote_hash("other");
        let quote = SealedQuote { text: "two", hash: &wrong };
        let refused = plan_anchored_edit(EditPlacement::ReplaceQuotedSpan, (&1, &1), (4, 7), quote, &whole("one two"), "x");
        assert_eq!(refused, Err(AnchorRefusal::QuotedSpanChanged));
    }

    #[test]
    fn fix_1227_a_replace_by_the_same_text_lands_nowhere() {
        let hash = quote_hash("two");
        let quote = SealedQuote { text: "two", hash: &hash };
        let plan = plan_anchored_edit(EditPlacement::ReplaceQuotedSpan, (&1, &1), (4, 7), quote, &whole("one two"), "two");
        assert_eq!(plan.unwrap().landed_at, None);
        assert!(!whole_text_says_new("same", "same"));
        assert!(whole_text_says_new("same.", "same"));
    }

    /// The edits of one call as the old verb met them one after another, asked on one read.
    #[test]
    fn fix_9848_a_later_edit_whose_anchor_an_earlier_edit_of_the_call_changed_is_found() {
        let mut earlier = EarlierEditsOfTheCall::default();
        earlier.note(&SplicePlan { delete: (10, 20), insert_at: 10, landed_at: Some(10) });
        earlier.note(&SplicePlan { delete: (30, 30), insert_at: 30, landed_at: Some(30) });
        for replaces in [true, false] {
            assert!(earlier.changed_the_anchor((15, 25), replaces), "a span an earlier edit took part of");
            assert!(earlier.changed_the_anchor((5, 11), replaces));
            assert!(earlier.changed_the_anchor((20, 22), replaces), "its first cursor stands after a character taken out");
            assert!(earlier.changed_the_anchor((2, 20), replaces) && earlier.changed_the_anchor((12, 12), replaces));
            assert!(!earlier.changed_the_anchor((2, 10), replaces) && !earlier.changed_the_anchor((21, 30), replaces), "beside it");
            assert!(!earlier.changed_the_anchor((30, 30), replaces) && !earlier.changed_the_anchor((40, 35), replaces));
        }
        // Text put inside a span changes what it reads: a replace is detached, an insert after it is not.
        assert!(earlier.changed_the_anchor((25, 35), true) && earlier.changed_the_anchor((30, 35), true));
        assert!(!earlier.changed_the_anchor((25, 35), false) && !earlier.changed_the_anchor((25, 30), true));
    }

    #[test]
    fn the_texts_of_one_call_land_by_place_and_two_at_one_place_the_later_first() {
        let replace = |start, end| SplicePlan { delete: (start, end), insert_at: start, landed_at: Some(start) };
        let insert = |at| SplicePlan { delete: (at, at), insert_at: at, landed_at: Some(at) };
        // "0123456789": replace 6..8 by three, replace 2..4 by one, insert two at 4, insert one at 4, and one
        // replace that says nothing new.
        let said_nothing = SplicePlan { delete: (8, 9), insert_at: 8, landed_at: None };
        let landed = landed_spans(&[(replace(6, 8), 3), (replace(2, 4), 1), (insert(4), 2), (insert(4), 1), (said_nothing, 1)]);
        assert_eq!(landed, vec![Some((8, 11)), Some((2, 3)), Some((4, 6)), Some((3, 4)), None]);
        // An insert at the start of a span a LATER replace takes: the replace's text stands first.
        assert_eq!(landed_spans(&[(insert(4), 2), (replace(4, 6), 1)]), vec![Some((5, 7)), Some((4, 5))]);
        assert_eq!(landed_spans(&[(replace(4, 6), 1), (insert(4), 2), (replace(7, 9), 0)]), vec![Some((6, 7)), Some((4, 6)), Some((8, 8))]);
    }

    #[test]
    fn insert_and_append_land_after_the_span_and_take_nothing_out() {
        let hash = quote_hash("stale quote");
        let quote = SealedQuote { text: "stale quote", hash: &hash };
        for placement in [EditPlacement::InsertAfterAnchor, EditPlacement::AppendToSection] {
            let plan = plan_anchored_edit(placement, (&1, &1), (0, 3), quote, &whole("one two"), "!").unwrap();
            assert_eq!(plan, SplicePlan { delete: (3, 3), insert_at: 3, landed_at: Some(3) });
            assert_eq!(apply("one two", plan, "!"), "one! two");
        }
    }

    #[test]
    fn an_anchor_of_another_document_or_a_drifted_span_is_refused_before_the_quote() {
        let hash = quote_hash("x");
        let quote = SealedQuote { text: "x", hash: &hash };
        let other = plan_anchored_edit(EditPlacement::InsertAfterAnchor, (&1, &2), (0, 1), quote, &whole("x"), "y");
        assert_eq!(other, Err(AnchorRefusal::AnotherDocument));
        let drifted = plan_anchored_edit(EditPlacement::ReplaceQuotedSpan, (&1, &1), (2, 1), quote, &whole("xyz"), "y");
        assert_eq!(drifted, Err(AnchorRefusal::Drifted));
    }

    #[test]
    fn a_whole_text_past_the_wait_is_a_rewrite_fork_whatever_the_power() {
        let mut ran = false;
        assert_eq!(route_whole_text(0, |_| { ran = true; DiffRun::Finished }, true), WholeTextRoute::RewriteFork);
        assert!(!ran, "a wait of 0 runs no diff");
        assert_eq!(route_whole_text(2000, |_| DiffRun::RanOut, true), WholeTextRoute::RewriteFork);
        assert_eq!(route_whole_text(2000, |_| DiffRun::RanOut, false), WholeTextRoute::RewriteFork);
        assert_eq!(route_whole_text(2000, |wait| { assert_eq!(wait, 2000); DiffRun::Finished }, true), WholeTextRoute::MergeIntoHead);
        assert_eq!(route_whole_text(2000, |_| DiffRun::Finished, false), WholeTextRoute::ProposedFork);
    }
}
