//! The input form of `memory.read_document_at` (row hole-doc-read-inline; ja-ocr's lead, its line of 12:45: its plan
//! grew from 8,251 to 9,296 characters, the read back no longer came inline, and with no slice to ask for the read after
//! an edit was lost). A read takes the whole text, as always, or a SLICE of it, at a pin (`at`) or at the head:
//!
//! - `offset` and `count`, in characters: the text from the character `offset` (0 when not given), `count` characters of
//!   it (to the end when not given);
//! - `tail`: the last `tail` characters (it takes the place of `offset`; `count` still cuts from where it starts).
//!
//! With none of the three the whole text comes, as before. A slice never splits a character: it counts characters, not
//! bytes. The answer (`DocumentSeen`) says `chars` and `bytes` of the WHOLE text at that version, `offset`, the character
//! the text given starts at, and `next_offset`, the character after it, while text is left after it (none at the end).
//!
//! The bytes keep the old form whole: the fields of [`super::memory::DocumentAt`] in their order (`document`, `at`), then
//! one more, the slice, only when one is asked. Bytes of the old form alone (a pack's call, an older caller) read as the
//! whole text.

use core_rows::document::{DocumentId, Version};
use serde::de::{self, Deserializer, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// What one call of `memory.read_document_at` asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentReadForm {
    pub document: DocumentId,
    pub at: Option<Version>,
    pub slice: Slice,
}

/// The part of the text a read asks for, in characters; all three `None`: the whole text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slice {
    pub offset: Option<u64>,
    pub count: Option<u64>,
    pub tail: Option<u64>,
}

const SAYS_OFFSET: &str = "the character the read starts at, counted from 0 (optional; with count, a slice of the text: read on from next_offset)";
const SAYS_COUNT: &str = "how many characters the read gives from where it starts (optional; to the end when not given)";
const SAYS_TAIL: &str = "the last this many characters of the text (optional; in the place of offset)";

impl Slice {
    /// The whole text.
    pub fn whole(&self) -> bool {
        *self == Slice::default()
    }

    /// The characters `[start, end)` this slice takes of a text of `chars` characters.
    pub fn range(&self, chars: u64) -> (u64, u64) {
        let start = match self.tail {
            Some(last) => chars.saturating_sub(last),
            None => self.offset.unwrap_or(0).min(chars),
        };
        let end = self.count.map_or(chars, |count| start.saturating_add(count).min(chars));
        (start, end)
    }
}

/// The characters `[start, end)` of `text`: cut at characters' edges, never inside one.
pub fn sliced(text: &str, start: u64, end: u64) -> &str {
    let byte = |n: u64| usize::try_from(n).ok().and_then(|n| text.char_indices().nth(n)).map_or(text.len(), |(at, _)| at);
    let (from, to) = (byte(start), byte(end));
    &text[from..to.max(from)]
}

impl From<super::memory::DocumentAt> for DocumentReadForm {
    fn from(at: super::memory::DocumentAt) -> Self {
        DocumentReadForm { document: at.document, at: at.at, slice: Slice::default() }
    }
}

/// The JSON as it is written.
#[derive(Serialize)]
struct Open<'a> {
    document: &'a DocumentId,
    at: &'a Option<Version>,
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tail: Option<u64>,
}

impl Serialize for DocumentReadForm {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Slice { offset, count, tail } = self.slice;
        if s.is_human_readable() {
            return Open { document: &self.document, at: &self.at, offset, count, tail }.serialize(s);
        }
        // The old form's two fields; the slice after them only when one is asked.
        let whole = self.slice.whole();
        let mut t = s.serialize_tuple(if whole { 2 } else { 3 })?;
        t.serialize_element(&self.document)?;
        t.serialize_element(&self.at)?;
        if !whole {
            t.serialize_element(&Some(self.slice))?;
        }
        t.end()
    }
}

/// The JSON as it is read: the old form's fields and the slice's, each a field `tools/list` shows.
#[derive(Deserialize)]
#[serde(rename = "DocumentAt")]
struct Loose {
    document: DocumentId,
    at: Option<Version>,
    offset: Option<Offset>,
    count: Option<Count>,
    tail: Option<Tail>,
}

/// A count of characters that says what it is (its words are the field's in `tools/list`).
macro_rules! said_count {
    ($name:ident, $says:expr) => {
        struct $name(u64);
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct Says;
                impl Visitor<'_> for Says {
                    type Value = $name;
                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        f.write_str($says)
                    }
                    fn visit_u64<E: de::Error>(self, n: u64) -> Result<$name, E> {
                        Ok($name(n))
                    }
                    fn visit_i64<E: de::Error>(self, n: i64) -> Result<$name, E> {
                        u64::try_from(n).map($name).map_err(|_| E::invalid_value(de::Unexpected::Signed(n), &self))
                    }
                }
                d.deserialize_any(Says)
            }
        }
    };
}
said_count!(Offset, SAYS_OFFSET);
said_count!(Count, SAYS_COUNT);
said_count!(Tail, SAYS_TAIL);

impl<'de> Deserialize<'de> for DocumentReadForm {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            let l = Loose::deserialize(d)?;
            let slice = Slice { offset: l.offset.map(|n| n.0), count: l.count.map(|n| n.0), tail: l.tail.map(|n| n.0) };
            return Ok(DocumentReadForm { document: l.document, at: l.at, slice });
        }
        // A length-delimited tuple may end after `at`. Postcard instead reports EOF at
        // the option tag; EOF inside a supplied slice must still fail.
        #[derive(Deserialize)]
        #[serde(expecting = "the fields of memory.document_at")]
        struct Bytes(
            DocumentId,
            Option<Version>,
            #[serde(
                default,
                deserialize_with = "core_gate_read::opening::read_trailing_option"
            )]
            Option<Slice>,
        );
        let Bytes(document, at, slice) = Bytes::deserialize(d)?;
        Ok(DocumentReadForm { document, at, slice: slice.unwrap_or_default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::memory::EntityId;

    fn head() -> DocumentId {
        DocumentId::head(EntityId::of(&[b"note".as_slice(), b"read-slice"]))
    }

    /// The old form's bytes read as the whole text; a slice goes to bytes and back (its JSON: hosts/node's forms).
    #[test]
    fn the_old_bytes_read_whole_and_a_slice_goes_both_ways() {
        let old = super::super::memory::DocumentAt { document: head(), at: None };
        let bytes = postcard::to_allocvec(&old).unwrap();
        let read: DocumentReadForm = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(read, DocumentReadForm::from(old.clone()));
        assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes, "a whole read is the old form's bytes");
        let sliced_form = DocumentReadForm { document: head(), at: None, slice: Slice { offset: Some(3000), count: Some(3000), tail: None } };
        let back: DocumentReadForm = postcard::from_bytes(&postcard::to_allocvec(&sliced_form).unwrap()).unwrap();
        assert_eq!(back, sliced_form);
    }

    #[test]
    fn document_read_form_rejects_malformed_slice_while_accepting_legacy_two_field() {
        let old = super::super::memory::DocumentAt { document: head(), at: None };
        let bytes = postcard::to_allocvec(&old).unwrap();
        let decode = |tail: &[u8]| {
            postcard::from_bytes::<DocumentReadForm>(&[bytes.as_slice(), tail].concat())
        };
        assert_eq!(decode(&[]).unwrap(), DocumentReadForm::from(old));
        assert!(decode(&[0]).unwrap().slice.whole());
        assert!(decode(&[2]).is_err());
        assert!(decode(&[1]).is_err());
        assert!(decode(&[1, 2]).is_err());
        assert!(decode(&[1, 0, 0]).is_err());
    }

    /// A slice counts characters and never splits one; tail is the last characters.
    #[test]
    fn a_slice_counts_characters() {
        let text = "ab\u{8a2d}\u{8a08}cd";
        let s = |offset, count, tail| Slice { offset, count, tail };
        assert_eq!(s(None, None, None).range(6), (0, 6));
        assert_eq!(s(Some(2), Some(2), None).range(6), (2, 4));
        assert_eq!(sliced(text, 2, 4), "\u{8a2d}\u{8a08}");
        assert_eq!(s(None, None, Some(3)).range(6), (3, 6));
        assert_eq!(sliced(text, 3, 6), "\u{8a08}cd");
        assert_eq!(s(None, None, Some(60)).range(6), (0, 6));
        assert_eq!(s(Some(60), None, None).range(6), (6, 6));
        assert_eq!(sliced(text, 6, 6), "");
        assert_eq!(s(Some(5), Some(9), None).range(6), (5, 6));
    }
}
