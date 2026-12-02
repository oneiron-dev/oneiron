// PORTED FROM crates/oneiron/src/conversation_dag/quote.rs, quote_strips.rs @ fc850abbb26
//! A quote as a reference: a selection over one message becomes an anchor in the reply's own write, and is read
//! again under each reader's own view. No anchor copies the quoted text into the reply; a body anchor holds
//! hashes and a span of Unicode scalars, a document anchor names the citation pin of the message's document.

use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::{Id, hex};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The anchor a quote reply records. Made by the pack only: a caller names a span, never an anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuoteAnchor {
    /// A message that owns a document: its citation pin, keyed by the message and the citing reply, holds the
    /// frontier, the cursors, the quote and its hash.
    Document { message: Id, citation: Id },
    /// An atomic message (FIX 7743: one whose quote could not birth a document): the span is stable only as
    /// bound to the plain BLAKE3 hash of the text it was taken from.
    Body { message: Id, body_hash: [u8; 32], start: u32, end: u32, quote_hash: [u8; 32] },
}

/// A message's quote kept against the citing message: the turn that holds the quoted message, and the anchor. It
/// is never a parent, a typed trunk record or a root, and holds references and hashes only (OF-460, FIX 2028).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomQuote {
    pub target_turn: Id,
    pub anchor: QuoteAnchor,
}

/// Why a quote is refused; `reason` is the old refusal's text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuoteRefused {
    EmptySpan,
    OutsideText,
}

impl QuoteRefused {
    pub fn reason(self) -> &'static str {
        match self {
            Self::EmptySpan => "quote span must be nonempty and ordered",
            Self::OutsideText => "quote span is outside the message text",
        }
    }
}

impl fmt::Display for QuoteRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

/// The quoted message as the writer's read finds it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuotedText<'a> {
    /// It owns a document; the pin bounds the span against the document's text.
    Document,
    /// An atomic message with its text; `births_document` when this quote births its document in its author's
    /// name (FIX 7743).
    Atomic { text: &'a str, births_document: bool },
}

/// How a quote strip reads its quote now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuoteStripStatus {
    /// The quoted text stands as it was.
    Live,
    /// The message changed; the quoted span still reads the same.
    Edited,
    /// The span can no longer be found, or the message is not here yet.
    Drifted,
    /// The quoted message was erased.
    Redacted,
}

/// What a reader holds of a document quote's citation pin.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PinState<'a> {
    /// No pin for this citer.
    Missing,
    /// A pin from another machine reached a vault that holds no document for the message (FIX 853).
    NoDocument { quote: &'a str },
    /// The document stands at the pin's frontier.
    AtFrontier { quote: &'a str },
    /// The document moved on; `cursor_live` when the pin's cursors still resolve.
    Moved { quote: &'a str, cursor_live: bool },
}

/// The quoted message as a strip's reader finds it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuoteTarget<'a> {
    /// Deleted or erased.
    Erased,
    /// Not received on this machine yet: nothing to show, nothing erased.
    NotHere,
    /// An atomic message's text now.
    Text(&'a str),
    /// A message that owns a document, with the pin for this citer.
    Document(PinState<'a>),
}

impl QuoteAnchor {
    /// The quoted message.
    pub fn message(&self) -> Id {
        match self {
            Self::Document { message, .. } | Self::Body { message, .. } => *message,
        }
    }

    /// `<message>:<citation>` names a document citation pin; `<message>#<body hash>` an atomic message's text.
    pub fn reference(&self) -> String {
        match self {
            Self::Document { message, citation } => format!("{}:{}", message.to_hex(), citation.to_hex()),
            Self::Body { message, body_hash, .. } => format!("{}#{}", message.to_hex(), hex::encode(body_hash)),
        }
    }

    /// Whether this is the body anchor the scalars `start..end` of `message`'s current `text` select: a kept body
    /// anchor that a retry quotes again keeps it (FIX 7743). Another span, text or message reads as a changed quote.
    pub fn is_body_quote_of(&self, message: Id, text: &str, start: u32, end: u32) -> bool {
        let Self::Body { message: quoted, body_hash, start: kept_start, end: kept_end, quote_hash } = *self else {
            return false;
        };
        quoted == message
            && (kept_start, kept_end) == (start, end)
            && file_hash(text.as_bytes()) == body_hash
            && scalar_slice(text, start as usize, end as usize)
                .is_some_and(|quote| file_hash(quote.as_bytes()) == quote_hash)
    }

    /// A stored anchor as read: a body anchor's span is nonempty and ordered.
    pub fn checked(self) -> Result<Self, QuoteRefused> {
        match self {
            Self::Body { start, end, .. } if start >= end => Err(QuoteRefused::EmptySpan),
            anchor => Ok(anchor),
        }
    }
}

/// The scalars `start..end` of `text`, or `None` for an empty span or one past its end.
pub fn scalar_slice(text: &str, start: usize, end: usize) -> Option<String> {
    if start >= end {
        return None;
    }
    let quoted: String = text.chars().skip(start).take(end - start).collect();
    (quoted.chars().count() == end - start).then_some(quoted)
}

/// The anchor for a quote of `message`'s scalars `start..end`, cited by `citation` (the citing record), once the
/// spine has proved the message is a visible message of the room on the writer's branch and in the writer's view.
/// The span is checked first; a document's pin bounds it against the document's text.
pub fn anchor_quote(
    message: Id,
    citation: Id,
    start: u32,
    end: u32,
    quoted: QuotedText<'_>,
) -> Result<QuoteAnchor, QuoteRefused> {
    if start >= end {
        return Err(QuoteRefused::EmptySpan);
    }
    let QuotedText::Atomic { text, births_document } = quoted else {
        return Ok(QuoteAnchor::Document { message, citation });
    };
    let excerpt = scalar_slice(text, start as usize, end as usize).ok_or(QuoteRefused::OutsideText)?;
    if births_document {
        return Ok(QuoteAnchor::Document { message, citation });
    }
    Ok(QuoteAnchor::Body {
        message,
        body_hash: file_hash(text.as_bytes()),
        start,
        end,
        quote_hash: file_hash(excerpt.as_bytes()),
    })
}

/// How a strip reads `anchor` against the quoted message now: its status and the excerpt it may show. A body
/// anchor on a message that has since gained a document reads the pin its birth wrote (OF-460, FIX 852).
pub fn read_quote(anchor: &QuoteAnchor, target: QuoteTarget<'_>) -> (QuoteStripStatus, Option<String>) {
    match (anchor, target) {
        (_, QuoteTarget::Erased) => (QuoteStripStatus::Redacted, None),
        (_, QuoteTarget::NotHere) => (QuoteStripStatus::Drifted, None),
        (_, QuoteTarget::Document(pin)) => read_pin(pin),
        (QuoteAnchor::Document { .. }, QuoteTarget::Text(_)) => (QuoteStripStatus::Drifted, None),
        (QuoteAnchor::Body { body_hash, start, end, quote_hash, .. }, QuoteTarget::Text(text)) => {
            let excerpt = scalar_slice(text, *start as usize, *end as usize)
                .filter(|quoted| file_hash(quoted.as_bytes()) == *quote_hash);
            let status = match (file_hash(text.as_bytes()) == *body_hash, &excerpt) {
                (true, Some(_)) => QuoteStripStatus::Live,
                (false, Some(_)) => QuoteStripStatus::Edited,
                (_, None) => QuoteStripStatus::Drifted,
            };
            (status, excerpt)
        }
    }
}

/// A document quote's status and excerpt from its pin: the pin's quote was proven against the pinned version.
fn read_pin(pin: PinState<'_>) -> (QuoteStripStatus, Option<String>) {
    match pin {
        PinState::Missing => (QuoteStripStatus::Drifted, None),
        PinState::NoDocument { quote } => (QuoteStripStatus::Drifted, Some(quote.to_owned())),
        PinState::AtFrontier { quote } => (QuoteStripStatus::Live, Some(quote.to_owned())),
        PinState::Moved { quote, cursor_live } => {
            let status = if cursor_live { QuoteStripStatus::Edited } else { QuoteStripStatus::Drifted };
            (status, Some(quote.to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("talk.test.message");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    fn body(text: &str, start: u32, end: u32) -> QuoteAnchor {
        anchor_quote(id(1), id(2), start, end, QuotedText::Atomic { text, births_document: false }).unwrap()
    }

    #[test]
    fn a_quote_keeps_hashes_and_a_span_and_copies_no_text() {
        let anchor = body("héllo wörld", 6, 11);
        let QuoteAnchor::Body { body_hash, quote_hash, start, end, .. } = anchor else { panic!("a body anchor") };
        assert_eq!((start, end), (6, 11));
        assert_eq!((body_hash, quote_hash), (file_hash("héllo wörld".as_bytes()), file_hash("wörld".as_bytes())));
        assert!(!format!("{anchor:?}").contains("wörld"));
        assert_eq!(anchor.reference(), format!("{}#{}", id(1).to_hex(), hex::encode(&body_hash)));
    }

    #[test]
    fn an_empty_reversed_or_outside_span_is_refused_the_span_first() {
        let atomic = QuotedText::Atomic { text: "abc", births_document: false };
        assert_eq!(anchor_quote(id(1), id(2), 2, 2, atomic), Err(QuoteRefused::EmptySpan));
        assert_eq!(anchor_quote(id(1), id(2), 3, 1, QuotedText::Document), Err(QuoteRefused::EmptySpan));
        assert_eq!(anchor_quote(id(1), id(2), 1, 4, atomic), Err(QuoteRefused::OutsideText));
        let stored = QuoteAnchor::Body { message: id(1), body_hash: [0; 32], start: 4, end: 4, quote_hash: [0; 32] };
        assert_eq!(stored.checked(), Err(QuoteRefused::EmptySpan));
    }

    #[test]
    fn fix_7743_a_quote_that_births_a_document_anchors_to_its_pin() {
        let births = QuotedText::Atomic { text: "abc", births_document: true };
        let anchor = anchor_quote(id(1), id(2), 0, 2, births).unwrap();
        assert_eq!(anchor, QuoteAnchor::Document { message: id(1), citation: id(2) });
        assert_eq!(anchor.reference(), format!("{}:{}", id(1).to_hex(), id(2).to_hex()));
        assert_eq!(anchor_quote(id(1), id(2), 0, 9, births), Err(QuoteRefused::OutsideText));
    }

    #[test]
    fn fix_7743_a_retry_that_quotes_the_same_span_of_the_same_text_keeps_its_body_anchor() {
        let anchor = body("one two", 4, 7);
        assert!(anchor.is_body_quote_of(id(1), "one two", 4, 7));
        assert!(!anchor.is_body_quote_of(id(1), "one two", 3, 7));
        assert!(!anchor.is_body_quote_of(id(1), "one tw0", 4, 7));
        assert!(!anchor.is_body_quote_of(id(3), "one two", 4, 7));
        assert!(!QuoteAnchor::Document { message: id(1), citation: id(2) }.is_body_quote_of(id(1), "one two", 4, 7));
    }

    #[test]
    fn a_strip_reads_live_edited_drifted_and_redacted() {
        let anchor = body("one two three", 4, 7);
        let two = Some("two".to_owned());
        assert_eq!(read_quote(&anchor, QuoteTarget::Text("one two three")), (QuoteStripStatus::Live, two.clone()));
        assert_eq!(read_quote(&anchor, QuoteTarget::Text("one two four")), (QuoteStripStatus::Edited, two));
        assert_eq!(read_quote(&anchor, QuoteTarget::Text("one six three")), (QuoteStripStatus::Drifted, None));
        assert_eq!(read_quote(&anchor, QuoteTarget::Erased), (QuoteStripStatus::Redacted, None));
        assert_eq!(read_quote(&anchor, QuoteTarget::NotHere), (QuoteStripStatus::Drifted, None));
    }

    #[test]
    fn fix_852_and_853_a_pin_is_read_where_a_document_stands() {
        let anchor = body("abc", 0, 1);
        let pin = |state| read_quote(&anchor, QuoteTarget::Document(state));
        assert_eq!(pin(PinState::Missing), (QuoteStripStatus::Drifted, None));
        assert_eq!(pin(PinState::NoDocument { quote: "a" }), (QuoteStripStatus::Drifted, Some("a".into())));
        assert_eq!(pin(PinState::AtFrontier { quote: "a" }), (QuoteStripStatus::Live, Some("a".into())));
        assert_eq!(pin(PinState::Moved { quote: "a", cursor_live: true }).0, QuoteStripStatus::Edited);
        assert_eq!(pin(PinState::Moved { quote: "a", cursor_live: false }).0, QuoteStripStatus::Drifted);
    }

    proptest! {
        #[test]
        fn a_slice_is_exactly_the_scalars_asked_or_none(text in "\\PC{0,24}", start in 0usize..30, len in 0usize..30) {
            let scalars: Vec<char> = text.chars().collect();
            let end = start + len;
            let expected = (len > 0 && end <= scalars.len()).then(|| scalars[start..end].iter().collect::<String>());
            prop_assert_eq!(scalar_slice(&text, start, end), expected);
        }
    }
}
