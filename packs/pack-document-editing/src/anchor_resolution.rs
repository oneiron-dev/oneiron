// PORTED FROM crates/oneiron/src/entity_doc/pins.rs @ fc850abbb26
//! Resolving an anchor at a version, over plain values: an anchor made at one version resolves at a later
//! one, or answers detached with its quote kept; its quote stood at its own version. Where the anchor's cursors
//! point at a version is the core's handle's answer. (The old file's whole anchor of a citing row, FIX 853, and
//! its twins across two histories, FIX 3464, have no caller here: no row of this pack stores an anchor, and the
//! pin tables are dropped. Their ports left with their last caller.)

use crate::anchored_edit::{AnchorRefusal, SealedQuote, quote_of_span};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchored_edit::quote_hash;
    use proptest::prelude::*;

    #[test]
    fn an_anchor_whose_text_is_gone_or_whose_cursors_are_lost_is_detached() {
        assert_eq!(resolve_anchor((&7, &7), Some((4, 7)), "one TWO three", "two"), Ok(AnchorResolution::Detached));
        assert_eq!(resolve_anchor((&7, &7), None, "one two three", "two"), Ok(AnchorResolution::Detached));
        assert_eq!(resolve_anchor((&7, &7), Some((7, 4)), "one two three", "two"), Ok(AnchorResolution::Detached));
        assert_eq!(resolve_anchor((&7, &7), Some((4, 70)), "one two", "two"), Ok(AnchorResolution::Detached));
    }

    proptest! {
        // Build the text around the quote instead of indexing into it with the code under test.
        #[test]
        fn a_live_anchor_follows_its_cursors_even_with_a_second_copy_of_the_quote(
            before in "[a-zé😀 ]{0,12}",
            quote in "[a-z東🙂 ]{1,12}",
            after in "[a-zé😀 ]{0,12}",
        ) {
            let text = format!("{quote}/{before}{quote}{after}");
            let start = quote.chars().count() + 1 + before.chars().count();
            let end = start + quote.chars().count();
            let span = Some((start, end));
            let expected = AnchorResolution::Live { start, end, quote: quote.clone() };
            prop_assert_eq!(resolve_anchor((&7, &7), span, &text, &quote), Ok(expected));
            prop_assert_eq!(resolve_anchor((&9, &7), span, &text, &quote), Err(AnchorRefusal::AnotherDocument));
            let changed = format!("{quote}/{before}!{quote}{after}");
            prop_assert_eq!(resolve_anchor((&7, &7), span, &changed, &quote), Ok(AnchorResolution::Detached));
        }

        #[test]
        fn a_quote_at_the_end_needs_its_text_hash_and_exact_scalar_offsets(
            before in "[a-zé😀 ]{0,12}",
            quote in "[a-z東🙂 ]{0,12}",
        ) {
            let text = format!("{before}{quote}");
            let start = before.chars().count();
            let end = text.chars().count();
            let sealed = SealedQuote { text: &quote, hash: &quote_hash(&quote) };
            let check = |span, seal| check_quote_at_version(&text, span, seal);
            let wrong = Err(AnchorRefusal::QuoteNotAtVersion);
            prop_assert_eq!(check((start, end), sealed), Ok(()));
            prop_assert_eq!(check((start, end + 1), sealed), wrong);
            prop_assert_eq!(check((end + 1, end), sealed), Err(AnchorRefusal::Drifted));
            let other = quote_hash("!");
            let bad_hash = SealedQuote { hash: &other, ..sealed };
            let bad_text = SealedQuote { text: "!", ..sealed };
            prop_assert_eq!(check((start, end), bad_hash), wrong);
            prop_assert_eq!(check((start, end), bad_text), wrong);
        }
    }
}
