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
//! THE READ IS THE BASE (row hole-plan-pin-base; M2-13 of the batch read of M2: a replacement computed from an older
//! reading changed the wrong text). A splice with no `at` is made on the text its caller last read of that document
//! (`memory.read_document_at`, on this machine, since the host started), or on the text as it stands when it read
//! none. A splice made on a pin the head has moved past is carried to the head by the identity of its characters:
//! it takes out the characters it saw in its range and no other, and its text goes just before the first character
//! after its range that still stands, so what was written after the reading stays where it was written.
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
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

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

/// The optional tail at the end of binary `DocumentEditForm` bytes: genuine EOF before it begins
/// reads as `None` (legacy 6-field splice bytes), while any malformed tag or truncated payload once
/// tail bytes start fails closed.
struct TrailingTail(Option<Tail>);

impl<'de> Deserialize<'de> for TrailingTail {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        core_gate_read::opening::read_trailing_option(d).map(Self)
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
                // The old form ends here: genuine EOF before the tail begins is that splice;
                // once tail bytes start, any truncated or malformed tail fails closed.
                let tail: Option<Tail> = seq
                    .next_element::<TrailingTail>()?
                    .and_then(|TrailingTail(tail)| tail);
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

/// The version of a document each caller last read on this machine: (machine, actor, entity) to the version.
type ReadBases = BTreeMap<(core_base::Id, core_decls::grant::Holder, EntityId), Version>;
static READ_BASES: Mutex<ReadBases> = Mutex::new(BTreeMap::new());

/// The version `actor` read: the base of its next splice without `at`.
/// A read of a fork is not one of the head's.
pub(crate) fn read_seen(
    actor: core_decls::grant::Holder,
    machine: core_base::Id,
    document: DocumentId,
    version: &Version,
) {
    if document.fork.is_some() {
        return;
    }
    if let Ok(mut bases) = READ_BASES.lock() {
        bases.insert((machine, actor, document.entity), version.clone());
    }
}

/// The version the caller of `cx` last read of `entity`'s document on this machine, if it read one.
fn read_base(cx: &ActContext, facts: &CoreFacts<'_>, entity: EntityId) -> Option<Version> {
    READ_BASES.lock().ok()?.get(&(facts.machine, cx.actor, entity)).cloned()
}

/// A splice of `offset`, `remove` and `insert` made on the read `base`, as changes at the read `now` of the head: the
/// characters of the range that still stand are taken out (each run of them one change), and the text goes just
/// before the first character from the range's start on that still stands (after the last one before it that stands
/// when none does). `None` when nothing of the base stands to place it by.
fn carried(base: &core_rows::document::DocumentRead, now: &core_rows::document::DocumentRead, offset: usize, remove: usize, insert: &str) -> Option<Vec<TextChange>> {
    let start = offset.min(base.places.len());
    let end = start.saturating_add(remove).min(base.places.len());
    let cut: std::collections::BTreeSet<_> = base.places[start..end].iter().copied().collect();
    let at_now: BTreeMap<_, usize> = now.places.iter().enumerate().map(|(i, place)| (*place, i)).collect();
    let place = match base.places[start..].iter().find_map(|p| at_now.get(p)) {
        Some(i) => *i,
        None if start == 0 => if base.places.is_empty() { now.places.len() } else { return None },
        None => base.places[..start].iter().rev().find_map(|p| at_now.get(p)).map(|i| i + 1)?,
    };
    // The runs of the cut that stand in the head, in order.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, p) in now.places.iter().enumerate() {
        if !cut.contains(p) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.1 == i => run.1 = i + 1,
            _ => runs.push((i, i + 1)),
        }
    }
    let mut changes: Vec<TextChange> = Vec::new();
    let mut put = false;
    for (from, to) in runs {
        let text = if !put && from == place { put = true; insert.to_string() } else { String::new() };
        changes.push(TextChange { from: now.cursor(from), to: now.cursor(to), insert: text });
    }
    if !put {
        changes.push(TextChange { from: now.cursor(place), to: now.cursor(place), insert: insert.to_string() });
        changes.sort_by_key(|c| now.offset(&c.from).unwrap_or(0));
    }
    Some(changes)
}

/// The batch of the edit `a` on the entity of `row`, judged as the old door judges it (the caller's row inside the
/// act's place and shown, every source shown) before this is called, and the version it was made on (`None`: the text
/// as it stands; row hole-edit-reply-around: the reply says that base and whether it was the head).
pub(crate) fn edit_written(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, entity: &EntityBody, mut a: DocumentEditForm) -> Result<(Batch, Option<Version>), Refusal> {
    let kind = kind_decl(facts, &entity.kind)?;
    super::pack::text_update::no_shipped_text(facts, &entity.kind)?;
    let wcx = write_context(cx, facts)?;
    let head = DocumentId::head(a.entity);
    // A splice that names no pin is made on the text its caller last read (row hole-plan-pin-base).
    if a.at.is_none() && matches!(a.change, EditChange::Splice { .. }) {
        a.at = read_base(cx, facts, a.entity);
    }
    // The text at the pin, as the caller is given it.
    if let Some(read) = a.at.as_ref().and_then(|at| core_memory::read_document_at(view, &cx.scope, head, Some(at))) {
        // A splice on a pin the head moved past: carried to the head by its characters (row hole-plan-pin-base).
        if let EditChange::Splice { offset, remove, insert } = &a.change
            && let Some(now) = core_memory::read_document_at(view, &cx.scope, head, None)
            && now.version != read.version
            && let Some(changes) = carried(&read, &now, *offset, *remove, insert)
        {
            match core_memory::edit_text(view, kind, &wcx, head, &now.version, changes, a.source, &a.written_from) {
                Ok((_, batch)) => return Ok((batch, Some(read.version))),
                Err(refused) if refused.word == core_memory::words::NOT_SHOWN => {}
                Err(refused) => return Err(refused),
            }
        }
        let (from, to, insert) = match &a.change {
            EditChange::Splice { offset, remove, insert } => (read.cursor(*offset), read.cursor(offset.saturating_add(*remove)), insert.clone()),
            EditChange::Replace { text } => (read.cursor(0), read.cursor(read.places.len()), text.clone()),
        };
        match core_memory::edit_text(view, kind, &wcx, head, &read.version, vec![TextChange { from, to, insert }], a.source, &a.written_from) {
            Ok((_, batch)) => return Ok((batch, Some(read.version))),
            // A version of another line than the head's: made on the text as it stands.
            Err(refused) if refused.word == core_memory::words::NOT_SHOWN => {}
            Err(refused) => return Err(refused),
        }
    }
    let (offset, remove, insert) = match a.change {
        EditChange::Splice { offset, remove, insert } => (offset, remove, insert),
        EditChange::Replace { text } => (0, core_memory::document_text(view, a.entity).chars().count(), text),
    };
    core_memory::edit_document(view, kind, &wcx, a.entity, DocumentChange { offset, remove, insert, source: a.source, written_from: a.written_from }).map(|batch| (batch, None))
}

/// How many characters of the new head an edit's reply gives before and after the edited span (row
/// hole-edit-reply-around).
pub const AROUND: usize = 200;

/// The text around an edit as the new head `new` reads it, the head having read `old` before it: the edited span is
/// what lies between the characters the two share at the front and at the back (a whole replace: the whole text), and
/// `before` and `after` are up to [`AROUND`] characters of the head on each side of it (a whole replace: its first and
/// its last [`AROUND`]). Cut by characters, never inside one.
pub fn around(old: &str, new: &str, whole: bool) -> super::memory::Around {
    let now: Vec<char> = new.chars().collect();
    let n = now.len();
    let text = |from: usize, to: usize| now[from..to].iter().collect::<String>();
    if whole {
        return super::memory::Around { from: 0, to: n as u64, before: text(0, n.min(AROUND)), after: text(n.saturating_sub(AROUND), n) };
    }
    let was: Vec<char> = old.chars().collect();
    let front = was.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let room = n.min(was.len()) - front;
    let back = was.iter().rev().zip(now.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    let (from, to) = (front, n - back);
    super::memory::Around { from: from as u64, to: to as u64, before: text(from.saturating_sub(AROUND), from), after: text(to, to.saturating_add(AROUND).min(n)) }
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

    #[test]
    fn document_edit_binary_distinguishes_legacy_splice_eof_from_truncated_replace_tail() {
        let entity = entity();
        let pin = Version::of([OpId::of(&[b"op".as_slice()])]);
        let old = EditDocumentInput {
            entity,
            offset: 3,
            remove: 2,
            insert: "ab".into(),
            source: Source::Observed,
            written_from: Vec::new(),
        };
        let legacy_bytes = postcard::to_allocvec(&old).unwrap();
        let expected_legacy = DocumentEditForm::splice(
            entity,
            3,
            2,
            "ab".into(),
            Source::Observed,
            Vec::new(),
        );

        let decl = super::super::memory::verbs()
            .into_iter()
            .find(|verb| verb.decl.name == super::super::memory::EDIT_DOCUMENT)
            .expect("memory.edit_document verb")
            .decl;
        let actor_id = EntityId::of(&[b"actor".as_slice()]).id();
        let actor = core_decls::grant::Holder::person(actor_id);
        let place = core_vault::log::log_place();
        let at = core_rows::scope::Moment(1);
        let cx = ActContext {
            actor,
            for_whom: actor,
            place,
            settings: BTreeMap::new(),
            at,
            act: actor_id,
            scope: core_rows::scope::ScopeValue::nothing(actor_id, at),
        };
        let decode_via_args = |raw: Vec<u8>| -> Result<DocumentEditForm, Refusal> {
            let framed = core_pack_api::ActInput {
                place: Some(place),
                args: raw,
                ..core_pack_api::ActInput::default()
            }
            .encode();
            super::super::args(&decl, &cx, &framed)
        };

        // Genuine EOF right after the 6 legacy splice fields still reads as that splice.
        assert_eq!(
            postcard::from_bytes::<DocumentEditForm>(&legacy_bytes).unwrap(),
            expected_legacy
        );
        assert_eq!(
            decode_via_args(legacy_bytes.clone()).unwrap(),
            expected_legacy
        );

        // Complete 7-field binary forms round-trip through both postcard and part_a::args.
        let mut pinned_splice = expected_legacy.clone();
        pinned_splice.at = Some(pin.clone());
        let replace_unpinned = DocumentEditForm::replace(
            entity,
            "whole text".into(),
            None,
            Source::Observed,
            Vec::new(),
        );
        let replace_pinned = DocumentEditForm::replace(
            entity,
            "whole text".into(),
            Some(pin),
            Source::Observed,
            Vec::new(),
        );
        for form in [
            expected_legacy,
            pinned_splice.clone(),
            replace_unpinned.clone(),
            replace_pinned.clone(),
        ] {
            let bytes = postcard::to_allocvec(&form).unwrap();
            assert_eq!(
                postcard::from_bytes::<DocumentEditForm>(&bytes).unwrap(),
                form
            );
            assert_eq!(decode_via_args(bytes).unwrap(), form);
        }

        // Replace writes placeholder splice fields (0, 0, "") followed by `Some(Tail)`.
        // Every truncation once tail bytes begin must fail closed with INPUT_UNREADABLE.
        let placeholder_prefix = postcard::to_allocvec(&EditDocumentInput {
            entity,
            offset: 0,
            remove: 0,
            insert: String::new(),
            source: Source::Observed,
            written_from: Vec::new(),
        })
        .unwrap();
        for form in [replace_unpinned, replace_pinned] {
            let bytes = postcard::to_allocvec(&form).unwrap();
            assert!(bytes.starts_with(&placeholder_prefix));
            assert_eq!(bytes[placeholder_prefix.len()], 1);
            for cut in (placeholder_prefix.len() + 1)..bytes.len() {
                let truncated = &bytes[..cut];
                assert!(
                    postcard::from_bytes::<DocumentEditForm>(truncated).is_err(),
                    "truncated replace tail of {cut} bytes must fail"
                );
                let refused = decode_via_args(truncated.to_vec()).unwrap_err();
                assert_eq!(refused.word, super::super::words::INPUT_UNREADABLE);
            }
        }

        // Truncated pinned-splice tail must also fail closed.
        let pinned_splice_bytes = postcard::to_allocvec(&pinned_splice).unwrap();
        assert!(pinned_splice_bytes.starts_with(&legacy_bytes));
        assert_eq!(pinned_splice_bytes[legacy_bytes.len()], 1);
        for cut in (legacy_bytes.len() + 1)..pinned_splice_bytes.len() {
            assert!(
                postcard::from_bytes::<DocumentEditForm>(&pinned_splice_bytes[..cut]).is_err(),
                "truncated pinned-splice tail of {cut} bytes must fail"
            );
        }

        // Malformed tail bytes after the 6-field prefix must fail closed with INPUT_UNREADABLE.
        for bad_tail in [
            &[2u8][..],
            &[0xFF][..],
            &[1, 2, 0][..],
            &[1, 1, 2, 0xFF, 0xFE, 0][..],
            &[1, 1, 1, b'x', 2][..],
        ] {
            let mut bytes = placeholder_prefix.clone();
            bytes.extend_from_slice(bad_tail);
            assert!(
                postcard::from_bytes::<DocumentEditForm>(&bytes).is_err(),
                "malformed tail {bad_tail:?} must fail"
            );
            let refused = decode_via_args(bytes).unwrap_err();
            assert_eq!(refused.word, super::super::words::INPUT_UNREADABLE);
        }
    }
}
