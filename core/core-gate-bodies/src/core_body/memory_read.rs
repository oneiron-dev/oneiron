//! Reads select the head or a pinned version. Offsets and counts measure
//! characters. A tail replaces the starting offset and still honors the count.
//! The reply reports the whole version's character and byte lengths, the
//! slice's start and, while text remains, the next character offset.
//!
//! Whole reads keep the original two fields of [`super::memory::DocumentAt`].
//! The optional slice follows those fields only on a partial read.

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
