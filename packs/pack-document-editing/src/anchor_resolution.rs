// PORTED FROM crates/oneiron/src/entity_doc/pins.rs @ fc850abbb26
//! Resolving an anchor at a version, over plain values: an anchor made at one version resolves at a later
//! one, or answers detached with its quote kept; two anchors of one span are twins; a whole anchor is
//! sealed by its quote. Where the anchor's cursors point at a version is the core's handle's answer.

use crate::anchored_edit::{AnchorRefusal, SealedQuote, quote_hash, quote_of_span};

/// What an anchor reads at a version (old lines 87 to 96).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnchorResolution {
    /// The span its cursors give still reads its quote.
    Live { start: usize, end: usize, quote: String },
    /// Its cursors are lost or its span reads something else: the caller answers with the anchor's
    /// original quote (`documents.anchor_detached`).
    Detached,
}

/// Resolves an anchor at a version (old lines 330 to 355 with `verbs.rs` lines 427 to 476): another
/// entity's anchor is refused; cursors the core could not place (`resolved` is `None`: unknown origin,
/// purged history, a lost cursor) or placed start after end or past the text are detached; a span that
/// reads the quote is live. As the old file did, the live test compares the quote's text, not its hash.
pub fn resolve_anchor<E: PartialEq>(
    (anchor_entity, entity): (&E, &E),
    resolved: Option<(usize, usize)>,
    text_at_version: &str,
    quote: &str,
) -> Result<AnchorResolution, AnchorRefusal> {
    if anchor_entity != entity {
        return Err(AnchorRefusal::AnotherDocument);
    }
    let live = resolved.and_then(|(start, end)| {
        let current = quote_of_span(text_at_version, start, end).ok().filter(|current| current == quote)?;
        Some(AnchorResolution::Live { start, end, quote: current })
    });
    Ok(live.unwrap_or(AnchorResolution::Detached))
}

/// Checks that the span an anchor gives at its OWN version reads its quote and hash (old lines 244 to
/// 262): an anchor whose quote was not there when it was made is refused, never stored.
pub fn check_quote_at_version(
    text_at_version: &str,
    (start, end): (usize, usize),
    quote: SealedQuote<'_>,
) -> Result<(), AnchorRefusal> {
    if start > end {
        return Err(AnchorRefusal::Drifted);
    }
    match quote_of_span(text_at_version, start, end) {
        Ok(current) if quote.still_reads(&current) => Ok(()),
        _ => Err(AnchorRefusal::QuoteNotAtVersion),
    }
}

/// Whether an anchor stored by a citing row is whole (old lines 30 to 47, FIX 853): it is on the entity
/// the row cites, its quote is not empty, and its hash proves its quote. That its version and cursors
/// decode is the core's handle's to say.
pub fn anchor_is_whole<E: PartialEq>((anchor_entity, cited_entity): (&E, &E), quote: SealedQuote<'_>) -> bool {
    anchor_entity == cited_entity && !quote.text.is_empty() && quote_hash(quote.text) == *quote.hash
}

/// Whether two anchors are twins: the same quote, sealed by the same hash, of the same entity's document,
/// bound in two histories (old lines 57 to 68, FIX 3464). Their versions and cursors may differ.
pub fn anchors_are_twins<E: PartialEq>(a: (&E, SealedQuote<'_>), b: (&E, SealedQuote<'_>)) -> bool {
    a.0 == b.0 && a.1 == b.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anchor_resolves_live_while_its_span_reads_its_quote() {
        let got = resolve_anchor((&7, &7), Some((4, 7)), "one two three", "two").unwrap();
        assert_eq!(got, AnchorResolution::Live { start: 4, end: 7, quote: "two".into() });
    }

    #[test]
    fn an_anchor_whose_text_is_gone_or_whose_cursors_are_lost_is_detached() {
        assert_eq!(resolve_anchor((&7, &7), Some((4, 7)), "one TWO three", "two"), Ok(AnchorResolution::Detached));
        assert_eq!(resolve_anchor((&7, &7), None, "one two three", "two"), Ok(AnchorResolution::Detached));
        assert_eq!(resolve_anchor((&7, &7), Some((7, 4)), "one two three", "two"), Ok(AnchorResolution::Detached));
        assert_eq!(resolve_anchor((&7, &7), Some((4, 70)), "one two", "two"), Ok(AnchorResolution::Detached));
    }

    #[test]
    fn an_anchor_of_another_entity_is_refused_not_detached() {
        assert_eq!(resolve_anchor((&7, &8), Some((0, 3)), "one", "one"), Err(AnchorRefusal::AnotherDocument));
    }

    #[test]
    fn an_anchor_is_kept_only_where_its_own_version_reads_its_quote() {
        let hash = quote_hash("two");
        let quote = SealedQuote { text: "two", hash: &hash };
        assert_eq!(check_quote_at_version("one two", (4, 7), quote), Ok(()));
        assert_eq!(check_quote_at_version("one TWO", (4, 7), quote), Err(AnchorRefusal::QuoteNotAtVersion));
        let forged = quote_hash("TWO");
        let forged = SealedQuote { text: "two", hash: &forged };
        assert_eq!(check_quote_at_version("one two", (4, 7), forged), Err(AnchorRefusal::QuoteNotAtVersion));
    }

    #[test]
    fn fix_853_a_whole_anchor_cites_its_entity_with_a_nonempty_quote_its_hash_proves() {
        let hash = quote_hash("two");
        assert!(anchor_is_whole((&1, &1), SealedQuote { text: "two", hash: &hash }));
        assert!(!anchor_is_whole((&1, &2), SealedQuote { text: "two", hash: &hash }));
        let empty = quote_hash("");
        assert!(!anchor_is_whole((&1, &1), SealedQuote { text: "", hash: &empty }));
        assert!(!anchor_is_whole((&1, &1), SealedQuote { text: "too", hash: &hash }));
    }

    #[test]
    fn fix_3464_twins_share_entity_quote_and_hash() {
        let hash = quote_hash("two");
        let other = quote_hash("three");
        let two = SealedQuote { text: "two", hash: &hash };
        assert!(anchors_are_twins((&1, two), (&1, two)));
        assert!(!anchors_are_twins((&1, two), (&2, two)));
        assert!(!anchors_are_twins((&1, two), (&1, SealedQuote { text: "three", hash: &other })));
        assert!(!anchors_are_twins((&1, two), (&1, SealedQuote { text: "two", hash: &other })));
    }
}
