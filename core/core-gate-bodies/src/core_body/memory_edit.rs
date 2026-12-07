//! The input form of `memory.edit_document` (row hole-doc-replace; ja-ocr's lead, its line of 10:05: a plan rewritten
//! with a `remove` it had to count kept 860 characters of the old revision, in silence). Two forms of one edit:
//!
//! - THE SPLICE, as it always was: `offset`, `remove` and `insert`, made on the text as it stands (the old door).
//! - THE REPLACE: `replace`, the whole new text, made on the text read at the pin `at` (null: as it stands). Applied on
//!   the pin the head stands at, the document then reads exactly the new text; where the head moved since that pin,
//!   what was written after it is merged by the document's own rule, as for any edit at a version.
//!
//! A splice given `at` is made on the text at that pin the same way. A pin that is no version of this document as the
//! caller is given it is made on the text as it stands: nothing is refused that an edit of the old door takes.
//!
//! The bytes keep the old form whole: the fields of [`super::memory::EditDocumentInput`] in their order, then one
//! more, the replace and the pin (`None` for a splice as it always was). Bytes of the old form alone (a pack's call)
//! read as that splice. The JSON leaves out what a form does not take; `tools/list` shows every field, and
//! `entity`, `source` and `written_from` as required.

use super::{kind_decl, write_context};
use crate::types::CoreFacts;
use core_memory::DocumentChange;
use core_pack_api::ActContext;
use core_base::register::Refusal;
use core_rows::document::{DocumentId, OpId, TextChange, Version};
use core_rows::memory::{EntityBody, EntityId, Source};
use core_rows::store::{Batch, RowKey, View};
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// What one call of `memory.edit_document` asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentEditForm {
    pub entity: EntityId,
    pub change: EditChange,
    /// The pin the edit is made on (`None`: the text as it stands).
    pub at: Option<Version>,
    pub source: Source,
    pub written_from: Vec<RowKey>,
}

/// The change: a splice of characters, or the whole text replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditChange {
    Splice { offset: usize, remove: usize, insert: String },
    Replace { text: String },
}

/// The words of a call that names neither form: never "missing field", so the schema's `required` is what both share.
const NEITHER: &str = "the edit names neither a splice (offset, remove and insert) nor a whole replace (replace, with the pin at it was read at)";
const BOTH: &str = "a replace takes the whole text: leave out offset, remove and insert with replace, or leave out replace for a splice";
const SAYS_REPLACE: &str = "the whole new text of the document, the replace form (leave out offset, remove and insert): made on the text read at the pin `at`, the document then reads exactly this text; where the head moved since that pin, what was written after it is merged";
const SAYS_AT: &str = "the pin the text was read at (the `pin` of memory_read_document_at, notes_create or memory_edit_document); null: the text as it stands";

impl DocumentEditForm {
    /// The splice of the old form, made on the text as it stands.
    pub fn splice(entity: EntityId, offset: usize, remove: usize, insert: String, source: Source, written_from: Vec<RowKey>) -> Self {
        DocumentEditForm { entity, change: EditChange::Splice { offset, remove, insert }, at: None, source, written_from }
    }
    /// The whole text replaced, made on the text at `at`.
    pub fn replace(entity: EntityId, text: String, at: Option<Version>, source: Source, written_from: Vec<RowKey>) -> Self {
        DocumentEditForm { entity, change: EditChange::Replace { text }, at, source, written_from }
    }
}

/// The bytes' tail after the old form's fields.
#[derive(Serialize, Deserialize)]
struct Tail {
    replace: Option<String>,
    at: Option<Version>,
}

/// The bytes: the old form's fields, then the tail.
#[derive(Serialize)]
struct Flat<'a> {
    entity: EntityId,
    offset: usize,
    remove: usize,
    insert: &'a str,
    source: Source,
    written_from: &'a [RowKey],
    tail: Option<Tail>,
}

/// The JSON as it is written.
#[derive(Serialize)]
struct Open<'a> {
    entity: EntityId,
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remove: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    insert: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replace: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<&'a Version>,
    source: Source,
    written_from: &'a [RowKey],
}

impl Serialize for DocumentEditForm {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let (offset, remove, insert, replace) = match &self.change {
            EditChange::Splice { offset, remove, insert } => (*offset, *remove, insert.as_str(), None),
            EditChange::Replace { text } => (0, 0, "", Some(text.as_str())),
        };
        if s.is_human_readable() {
            let splice = replace.is_none();
            return Open { entity: self.entity, offset: splice.then_some(offset), remove: splice.then_some(remove), insert: splice.then_some(insert), replace, at: self.at.as_ref(), source: self.source, written_from: &self.written_from }.serialize(s);
        }
        let tail = (replace.is_some() || self.at.is_some()).then(|| Tail { replace: replace.map(str::to_string), at: self.at.clone() });
        Flat { entity: self.entity, offset, remove, insert, source: self.source, written_from: &self.written_from, tail }.serialize(s)
    }
}

/// The JSON as it is read: each field of either form, every one of them a field `tools/list` shows.
#[derive(Deserialize)]
#[serde(rename = "DocumentEditForm")]
struct Loose {
    entity: EntityId,
    offset: Option<usize>,
    remove: Option<usize>,
    insert: Option<String>,
    replace: Option<WholeText>,
    at: Option<Pin>,
    source: Source,
    written_from: Vec<RowKey>,
}

impl Loose {
    fn form<E: de::Error>(self) -> Result<DocumentEditForm, E> {
        let change = match self.replace {
            Some(WholeText(text)) => {
                let says_nothing = self.offset.unwrap_or(0) == 0 && self.remove.unwrap_or(0) == 0 && self.insert.as_deref().unwrap_or("").is_empty();
                if !says_nothing {
                    return Err(E::custom(BOTH));
                }
                EditChange::Replace { text }
            }
            None => match (self.offset, self.remove, self.insert) {
                (None, None, None) => return Err(E::custom(NEITHER)),
                (Some(offset), Some(remove), Some(insert)) => EditChange::Splice { offset, remove, insert },
                (None, _, _) => return Err(E::missing_field("offset")),
                (_, None, _) => return Err(E::missing_field("remove")),
                (_, _, None) => return Err(E::missing_field("insert")),
            },
        };
        Ok(DocumentEditForm { entity: self.entity, change, at: self.at.map(|pin| pin.0), source: self.source, written_from: self.written_from })
    }
}

/// The text of `replace`: read as a text, and saying what it does (its words are the field's in `tools/list`).
struct WholeText(String);

impl<'de> Deserialize<'de> for WholeText {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Says;
        impl Visitor<'_> for Says {
            type Value = WholeText;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(SAYS_REPLACE)
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<WholeText, E> {
                Ok(WholeText(text.to_string()))
            }
            fn visit_string<E: de::Error>(self, text: String) -> Result<WholeText, E> {
                Ok(WholeText(text))
            }
        }
        d.deserialize_any(Says)
    }
}

/// The pin of `at`: one operation's id as its text (what every reply names `pin`), or a version's heads.
struct Pin(Version);

impl<'de> Deserialize<'de> for Pin {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Says;
        impl<'de> Visitor<'de> for Says {
            type Value = Pin;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(SAYS_AT)
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Pin, E> {
                let id = core_base::Id::deserialize(de::value::StrDeserializer::<E>::new(text))?;
                Ok(Pin(Version::of([OpId(id)])))
            }
            fn visit_map<M: de::MapAccess<'de>>(self, map: M) -> Result<Pin, M::Error> {
                Version::deserialize(de::value::MapAccessDeserializer::new(map)).map(Pin)
            }
        }
        d.deserialize_any(Says)
    }
}

impl<'de> Deserialize<'de> for DocumentEditForm {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            return Loose::deserialize(d)?.form();
        }
        struct Bytes;
        impl<'de> Visitor<'de> for Bytes {
            type Value = DocumentEditForm;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the fields of memory.document_edit")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<DocumentEditForm, A::Error> {
                let lacks = |n| de::Error::invalid_length(n, &"the fields of memory.document_edit");
                let entity = seq.next_element()?.ok_or_else(|| lacks(0))?;
                let offset = seq.next_element()?.ok_or_else(|| lacks(1))?;
                let remove = seq.next_element()?.ok_or_else(|| lacks(2))?;
                let insert = seq.next_element()?.ok_or_else(|| lacks(3))?;
                let source = seq.next_element()?.ok_or_else(|| lacks(4))?;
                let written_from = seq.next_element()?.ok_or_else(|| lacks(5))?;
                // The old form ends here: its bytes, with nothing after them, are that splice.
                let tail: Option<Tail> = seq.next_element::<Option<Tail>>().ok().flatten().flatten();
                let (replace, at) = tail.map_or((None, None), |tail| (tail.replace, tail.at));
                let change = match replace {
                    Some(text) => EditChange::Replace { text },
                    None => EditChange::Splice { offset, remove, insert },
                };
                Ok(DocumentEditForm { entity, change, at, source, written_from })
            }
        }
        d.deserialize_tuple(7, Bytes)
    }
}

/// The batch of the edit `a` on the entity of `row`, judged as the old door judges it (the caller's row inside the
/// act's place and shown, every source shown) before this is called.
pub(crate) fn edit_written(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, entity: &EntityBody, a: DocumentEditForm) -> Result<Batch, Refusal> {
    let kind = kind_decl(facts, &entity.kind)?;
    let wcx = write_context(cx, facts)?;
    let head = DocumentId::head(a.entity);
    // The text at the pin, as the caller is given it.
    if let Some(read) = a.at.as_ref().and_then(|at| core_memory::read_document_at(view, &cx.scope, head, Some(at))) {
        let (from, to, insert) = match &a.change {
            EditChange::Splice { offset, remove, insert } => (read.cursor(*offset), read.cursor(offset.saturating_add(*remove)), insert.clone()),
            EditChange::Replace { text } => (read.cursor(0), read.cursor(read.places.len()), text.clone()),
        };
        match core_memory::edit_text(view, kind, &wcx, head, &read.version, vec![TextChange { from, to, insert }], a.source, &a.written_from) {
            Ok((_, batch)) => return Ok(batch),
            // A version of another line than the head's: made on the text as it stands.
            Err(refused) if refused.word == core_memory::words::NOT_SHOWN => {}
            Err(refused) => return Err(refused),
        }
    }
    let (offset, remove, insert) = match a.change {
        EditChange::Splice { offset, remove, insert } => (offset, remove, insert),
        EditChange::Replace { text } => (0, core_memory::document_text(view, a.entity).chars().count(), text),
    };
    core_memory::edit_document(view, kind, &wcx, a.entity, DocumentChange { offset, remove, insert, source: a.source, written_from: a.written_from })
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::memory::EditDocumentInput;

    fn entity() -> EntityId {
        EntityId::of(&[b"note".as_slice(), b"edit-form"])
    }

    /// The bytes of the old form read as its splice; both forms go through bytes and back as they were.
    #[test]
    fn the_old_bytes_are_the_splice_and_both_forms_go_through_bytes() {
        let old = EditDocumentInput { entity: entity(), offset: 3, remove: 2, insert: "ab".into(), source: Source::Observed, written_from: Vec::new() };
        let read: DocumentEditForm = postcard::from_bytes(&postcard::to_allocvec(&old).unwrap()).unwrap();
        assert_eq!(read, DocumentEditForm::splice(entity(), 3, 2, "ab".into(), Source::Observed, Vec::new()));
        let pin = Version::of([OpId::of(&[b"op".as_slice()])]);
        for form in [read, DocumentEditForm::replace(entity(), "whole".into(), Some(pin), Source::Observed, Vec::new()), DocumentEditForm::replace(entity(), String::new(), None, Source::Observed, Vec::new())] {
            assert_eq!(postcard::from_bytes::<DocumentEditForm>(&postcard::to_allocvec(&form).unwrap()).unwrap(), form);
        }
    }
}
