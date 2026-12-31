//! Need G37: the text operations of a document, and the ONE fold that makes their text.
//!
//! An operation ([`DocumentOp`]) is a row of `memory.document` under its entity's id and its own id; its id is a
//! hash of its content, its cause, its writer and its moment ([`op_id`]), and a row whose id does not match is
//! read as no operation. The edits written before operations (`crate::shapes::DocumentEdit`, offset splices) are
//! the base every line starts from: their live characters get places of their own ([`base_of`]), each edit a link of the head's line
//! ([`Loaded::of`]), and once an
//! entity stands every write of its text is an operation at the head (`crate::moves`), so
//! the document has one head and one writer of it. A text put WHOLE says so ([`OperationRow::whole`]) and the entity's
//! row names it (`EntityBody::text_version`): of two put apart, the head reads the named one, and the other at its version
//! ([`standing`]). The fold ([`Loaded`], then `fold_places`) is a pure function of a
//! set of operations closed under cause, so two machines that hold the same rows read the same text, whatever order
//! the rows came in.

use crate::moves::{document_edits, no_such_row};
use crate::shapes::{DocumentEdit, Source, TABLE_DOCUMENT, WriteContext, Writer};
use crate::stored::Body;
use crate::words;
use crate::{EntityBody, EntityId};
use crate::keys::ID_LEN;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::document::{CharId, CharSpan, DocumentId, DocumentOp, DocumentRead, OpId, TextChange, TextCursor, Version};
use core_rows::scope::Moment;
use core_rows::store::{
    ROWS_A_LOOK, Row, RowKey, StagedEntry, StagedView, View, is_search_index_table,
};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The kind of an operation's row, in `memory.document` beside the edits of the old door.
pub const KIND_DOCUMENT_OP: Name = Name::new("memory.document_op");

/// The most characters one operation inserts (or, emptied, keeps the places of). A longer insert is written as a
/// chain of operations; an arrived row past it is skipped, so no stored length makes a read walk more than this.
pub const MOST_CHARS_OF_ONE_OP: u32 = 1 << 16;

/// The most times one text operation may be redacted with a new non-empty generation split.
pub const MAX_REDACTIONS_PER_OP: usize = 16;

/// The stored body of an operation's row, of a text ([`OpRow`]) or of a layout (`crate::layout_ops::LayoutOpRow`): the
/// operation, who wrote it, where its words came from, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationRow<O> {
    pub op: O,
    pub writer: Writer,
    pub source: Source,
    pub at: Moment,
    /// An operation of a text put WHOLE: how many operations of that text come after this one, so that its last (0) is
    /// the text, and a part that arrived alone is never read as it. `None`: an edit, every operation of a layout, and a
    /// row written before the field.
    pub whole: Option<u64>,
    /// Prior non-zero split boundaries strictly below `op.emptied` when a text operation has been redacted two or more
    /// times; empty on unredacted and single-redacted rows.
    pub redaction_splits: Vec<u32>,
}

impl<O: Serialize> Serialize for OperationRow<O> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let len = if !self.redaction_splits.is_empty() {
            6
        } else if self.whole.is_some() {
            5
        } else {
            4
        };
        let mut s = serializer.serialize_struct("OperationRow", len)?;
        s.serialize_field("op", &self.op)?;
        s.serialize_field("writer", &self.writer)?;
        s.serialize_field("source", &self.source)?;
        s.serialize_field("at", &self.at)?;
        if !self.redaction_splits.is_empty() {
            s.serialize_field("whole", &self.whole)?;
            s.serialize_field("redaction_splits", &self.redaction_splits)?;
        } else if self.whole.is_some() {
            s.serialize_field("whole", &self.whole)?;
        }
        s.end()
    }
}

fn is_postcard_eof(err: &impl std::fmt::Display) -> bool {
    use std::fmt::Write;
    const EOF_MSG: &str = "Hit the end of buffer, expected more data";
    struct Exact<'a>(&'a [u8], bool);
    impl Write for Exact<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            let bytes = s.as_bytes();
            if self.1 && self.0.starts_with(bytes) {
                self.0 = &self.0[bytes.len()..];
            } else {
                self.1 = false;
            }
            Ok(())
        }
    }
    let mut exact = Exact(EOF_MSG.as_bytes(), true);
    let _ = write!(exact, "{err}");
    exact.1 && exact.0.is_empty()
}

struct TrailingWhole<'a>(&'a mut bool);

impl<'de> serde::de::DeserializeSeed<'de> for TrailingWhole<'_> {
    type Value = Option<u64>;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        struct WholeVisitor<'a>(&'a mut bool);

        impl<'de> serde::de::Visitor<'de> for WholeVisitor<'_> {
            type Value = Option<u64>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("optional whole count")
            }

            fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                *self.0 = true;
                Ok(None)
            }

            fn visit_some<D: serde::Deserializer<'de>>(
                self,
                deserializer: D,
            ) -> Result<Self::Value, D::Error> {
                *self.0 = true;
                u64::deserialize(deserializer).map(Some)
            }
        }

        deserializer.deserialize_option(WholeVisitor(self.0))
    }
}

struct TrailingSplits<'a>(&'a mut bool);

impl<'de> serde::de::DeserializeSeed<'de> for TrailingSplits<'_> {
    type Value = Vec<u32>;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        struct SplitsVisitor<'a>(&'a mut bool);

        impl<'de> serde::de::Visitor<'de> for SplitsVisitor<'_> {
            type Value = Vec<u32>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("redaction split boundaries")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                *self.0 = true;
                let mut splits = Vec::new();
                while let Some(split) = seq.next_element::<u32>()? {
                    splits.push(split);
                }
                Ok(splits)
            }
        }

        deserializer.deserialize_seq(SplitsVisitor(self.0))
    }
}

impl<'de, O: Deserialize<'de>> Deserialize<'de> for OperationRow<O> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        const FIELDS: &[&str] = &["op", "writer", "source", "at", "whole", "redaction_splits"];

        struct OperationRowVisitor<O>(std::marker::PhantomData<O>);

        impl<'de, O: Deserialize<'de>> serde::de::Visitor<'de> for OperationRowVisitor<O> {
            type Value = OperationRow<O>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("struct OperationRow")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let op = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                let writer = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                let source = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(2, &self))?;
                let at = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(3, &self))?;
                let mut saw_whole = false;
                let (whole, redaction_splits) =
                    match seq.next_element_seed(TrailingWhole(&mut saw_whole)) {
                        Ok(Some(whole)) => {
                            let mut saw_splits = false;
                            let splits =
                                match seq.next_element_seed(TrailingSplits(&mut saw_splits)) {
                                    Ok(Some(splits)) => splits,
                                    Ok(None) => Vec::new(),
                                    Err(err) if !saw_splits && is_postcard_eof(&err) => Vec::new(),
                                    Err(err) => return Err(err),
                                };
                            (whole, splits)
                        }
                        Ok(None) => (None, Vec::new()),
                        Err(err) if !saw_whole && is_postcard_eof(&err) => (None, Vec::new()),
                        Err(err) => return Err(err),
                    };
                Ok(OperationRow {
                    op,
                    writer,
                    source,
                    at,
                    whole,
                    redaction_splits,
                })
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut op = None;
                let mut writer = None;
                let mut source = None;
                let mut at = None;
                let mut whole = None;
                let mut redaction_splits = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "op" => {
                            if op.is_some() {
                                return Err(serde::de::Error::duplicate_field("op"));
                            }
                            op = Some(map.next_value()?);
                        }
                        "writer" => {
                            if writer.is_some() {
                                return Err(serde::de::Error::duplicate_field("writer"));
                            }
                            writer = Some(map.next_value()?);
                        }
                        "source" => {
                            if source.is_some() {
                                return Err(serde::de::Error::duplicate_field("source"));
                            }
                            source = Some(map.next_value()?);
                        }
                        "at" => {
                            if at.is_some() {
                                return Err(serde::de::Error::duplicate_field("at"));
                            }
                            at = Some(map.next_value()?);
                        }
                        "whole" => {
                            if whole.is_some() {
                                return Err(serde::de::Error::duplicate_field("whole"));
                            }
                            whole = Some(map.next_value()?);
                        }
                        "redaction_splits" => {
                            if redaction_splits.is_some() {
                                return Err(serde::de::Error::duplicate_field("redaction_splits"));
                            }
                            redaction_splits = Some(map.next_value()?);
                        }
                        _ => {
                            let _ = map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(OperationRow {
                    op: op.ok_or_else(|| serde::de::Error::missing_field("op"))?,
                    writer: writer.ok_or_else(|| serde::de::Error::missing_field("writer"))?,
                    source: source.ok_or_else(|| serde::de::Error::missing_field("source"))?,
                    at: at.ok_or_else(|| serde::de::Error::missing_field("at"))?,
                    whole: whole.unwrap_or(None),
                    redaction_splits: redaction_splits.unwrap_or_default(),
                })
            }
        }

        deserializer.deserialize_struct(
            "OperationRow",
            FIELDS,
            OperationRowVisitor(std::marker::PhantomData),
        )
    }
}

/// The stored body of a text operation's row.
pub type OpRow = OperationRow<DocumentOp>;

/// The id of an operation: a hash of its whole row (line, cause, place, text, deletes, writer and class, source,
/// moment), taken with `emptied` at 0 and `redaction_splits` empty, so a row with the same id and another source or
/// writer is no operation.
pub fn op_id(row: &OpRow) -> OpId {
    if row.op.emptied == 0 && row.redaction_splits.is_empty() {
        return OpId::of(&[&crate::stored::bytes(row)]);
    }
    let mut whole = row.clone();
    whole.op.emptied = 0;
    whole.redaction_splits.clear();
    OpId::of(&[&crate::stored::bytes(&whole)])
}

/// The key of an operation's row: its entity's id, then its own (two ids; an edit's key is two ids with a number
/// between, so the two layouts never meet).
pub fn op_key(entity: EntityId, op: OpId) -> RowKey {
    let mut k = entity.0.to_stored().to_vec();
    k.extend_from_slice(&op.0.to_stored());
    RowKey::new(TABLE_DOCUMENT, k)
}

/// The entity and the operation of an operation's key: the inverse of [`op_key`].
pub fn op_of_key(key: &RowKey) -> Option<(EntityId, OpId)> {
    if key.table != TABLE_DOCUMENT || key.key.len() != 2 * ID_LEN {
        return None;
    }
    let entity = EntityId(Id::from_stored(&key.key[..ID_LEN])?);
    let op = OpId(Id::from_stored(&key.key[ID_LEN..])?);
    (op_key(entity, op) == *key).then_some((entity, op))
}

/// Both the operation list and the single-pass fold must reject a body not bound to its key.
fn bound_op(view: &dyn View, key: &RowKey, row: &Row, entity: EntityId, id: OpId) -> Option<OpRow> {
    let body = row.body::<OpRow>()?;
    if body.op.document.entity != entity {
        return None;
    }
    if body.op.emptied == 0 && body.redaction_splits.is_empty() && op_id(&body) == id {
        return Some(body);
    }
    replacement_allowed(view, key, body.op.emptied, body.op.insert.is_empty()).then_some(body)
}

fn replacement_allowed(view: &dyn View, key: &RowKey, emptied: u32, empty: bool) -> bool {
    // Only a redaction mark authorizes replacement text under the original id.
    crate::marks::mark_of(view, key).is_some_and(|mark| {
        matches!(mark, crate::marks::Mark::Redacted { .. })
            || (emptied > 0 && empty && mark.keeps_out())
    })
}

/// Every operation row of an entity the view gives, by id. A row whose body does not read as an operation, or
/// whose id is not the hash of its content, is left out: a version that names it is missing. An emptied
/// operation (no words, its length kept) can no longer prove its id, so it is taken only under a mark that
/// keeps its key out (an erase or a delete): no row of another machine's making hides words or deletes by it.
pub fn op_rows(view: &dyn View, entity: EntityId) -> BTreeMap<OpId, (RowKey, Row, OpRow)> {
    let mut ops = BTreeMap::new();
    for (k, row) in view.scan(&TABLE_DOCUMENT, &entity.0.to_stored()) {
        let key = RowKey::new(TABLE_DOCUMENT, k);
        let Some((of, id)) = op_of_key(&key) else { continue };
        if of == entity && let Some(body) = bound_op(view, &key, &row, entity, id) {
            ops.insert(id, (key, row, body));
        }
    }
    ops
}

/// The operations of texts put whole, by id: how many of the same text come after each ([`OperationRow::whole`]), and
/// the moment it was written.
type Wholes = BTreeMap<OpId, (u64, Moment)>;

/// The operations of `rows` that are of a text put whole.
fn wholes_of<'a>(rows: impl IntoIterator<Item = (OpId, &'a OpRow)>) -> Wholes {
    let whole = |(id, row): (OpId, &OpRow)| Some((id, (row.whole?, row.at)));
    rows.into_iter().filter_map(whole).collect()
}

// Postcard is positional: it cannot deserialize_ignored_any. Ask it for a string with
// IgnoredAny as the visitor, and consume the delete sequence one typed span at a time.
fn ignore_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<IgnoredAny, D::Error> {
    d.deserialize_str(IgnoredAny)
}

#[derive(Deserialize)]
struct EditMetadata {
    entity: EntityId,
    offset: usize,
    remove: usize,
    #[serde(deserialize_with = "ignore_text")]
    _insert: IgnoredAny,
    writer: Writer,
    source: Source,
    #[serde(default, deserialize_with = "crate::shapes::number_if_kept")]
    follows: Option<u64>,
}

fn edit_metadata(row: &Row) -> Option<DocumentEdit> {
    let edit = row.read::<EditMetadata>()?;
    Some(DocumentEdit {
        entity: edit.entity,
        offset: edit.offset,
        remove: edit.remove,
        insert: String::new(),
        writer: edit.writer,
        source: edit.source,
        follows: edit.follows,
    })
}

/// Read the delete count and spans without a Vec. Keep their canonical encoding in place:
/// postcard accepts overlong integers but the id is always of the shortest encoding.
fn ignore_deletes(bytes: &mut [u8]) -> Option<(usize, usize)> {
    let (count, rest) = postcard::take_from_bytes::<usize>(bytes).ok()?;
    let mut read = bytes.len() - rest.len();
    let mut written = postcard::to_slice(&count, bytes).ok()?.len();
    for _ in 0..count {
        let (span, rest) = postcard::take_from_bytes::<CharSpan>(&bytes[read..]).ok()?;
        read = bytes.len() - rest.len();
        written += postcard::to_slice(&span, &mut bytes[written..]).ok()?.len();
    }
    Some((read, written))
}

/// The same fields and key binding as `bound_op`, without ever owning the insert or the
/// deletes. Hash the scanned buffer itself. An older or noncanonical row can have longer
/// field encodings or trailing bytes: write the prefix and suffix up against the original
/// string, which never moves. The buffer belongs to this one scan.
fn head_op(
    view: &dyn View,
    key: &RowKey,
    row: &mut Row,
    entity: EntityId,
    id: OpId,
) -> Option<OpRow> {
    let bytes = &mut row.body;
    let ((document, cause, after), rest) =
        postcard::take_from_bytes::<(DocumentId, Version, Option<CharId>)>(bytes).ok()?;
    if document.entity != entity {
        return None;
    }
    let (len, _) = postcard::take_from_bytes::<usize>(rest).ok()?;
    let mut de = postcard::Deserializer::from_bytes(rest);
    ignore_text(&mut de).ok()?;
    let end = bytes.len() - de.finalize().ok()?.len();
    let (read, written) = ignore_deletes(&mut bytes[end..])?;
    let tail: OperationRow<(u32, bool)> = postcard::from_bytes(&bytes[end + read..]).ok()?;
    let (emptied, opens_fork) = tail.op;
    let bound = if emptied == 0 && tail.redaction_splits.is_empty() {
        let prefix = (document, &cause, after, len);
        let size = postcard::experimental::serialized_size(&prefix).ok()?;
        let start = end.checked_sub(len + size)?;
        if start != 0 {
            postcard::to_slice(&prefix, &mut bytes[start..end - len]).ok()?;
        }
        let pos = end + written;
        let size = postcard::to_slice(&tail, &mut bytes[pos..]).ok()?.len();
        OpId::of(&[&bytes[start..pos + size]]) == id
    } else {
        false
    };
    if !bound && !replacement_allowed(view, key, emptied, len == 0) {
        return None;
    }
    Some(OperationRow {
        op: DocumentOp {
            document,
            cause,
            after,
            insert: String::new(),
            delete: Vec::new(),
            emptied,
            opens_fork,
        },
        writer: tail.writer,
        source: tail.source,
        at: tail.at,
        whole: tail.whole,
        redaction_splits: tail.redaction_splits,
    })
}

/// One pass over an entity's rows in `memory.document`: its valid text operations, whole-text metadata,
/// old-door edits, and the newest stamp among every document row (matching `moves::document_edited`).
struct ScannedDocument {
    ops: BTreeMap<OpId, DocumentOp>,
    redaction_splits: HashMap<OpId, Vec<u32>>,
    wholes: Wholes,
    edits: Vec<(RowKey, DocumentEdit)>,
    newest: Option<(Moment, Id)>,
}

/// Scans `entity`'s rows of `memory.document` once (or reuses `scanned`), extracting text operations,
/// old-door edits and the newest stamp in a single pass.
fn scan_document(
    view: &dyn View,
    entity: EntityId,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
) -> ScannedDocument {
    scan_document_with(
        view,
        entity,
        scanned,
        |key, row, id| bound_op(view, key, row, entity, id),
        |row| row.body::<DocumentEdit>(),
    )
}

fn scan_document_with(
    view: &dyn View,
    entity: EntityId,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
    mut read_op: impl FnMut(&RowKey, &mut Row, OpId) -> Option<OpRow>,
    read_edit: impl Fn(&Row) -> Option<DocumentEdit>,
) -> ScannedDocument {
    let rows = scanned.unwrap_or_else(|| view.scan(&TABLE_DOCUMENT, &entity.0.to_stored()));
    let mut ops = BTreeMap::new();
    let mut redaction_splits = HashMap::new();
    let mut wholes = BTreeMap::new();
    let mut edits = Vec::new();
    let mut newest: Option<(Moment, Id)> = None;
    let mut note_newest = |row: &Row| {
        if newest.is_none_or(|(best, _)| row.stamp.when >= best) {
            newest = Some((row.stamp.when, row.stamp.who));
        }
    };
    for (k, mut row) in rows {
        let key = RowKey::new(TABLE_DOCUMENT, k);
        if let Some((of, id)) = op_of_key(&key) {
            note_newest(&row);
            if of == entity && let Some(body) = read_op(&key, &mut row, id) {
                if let Some(left) = body.whole {
                    wholes.insert(id, (left, body.at));
                }
                if !body.redaction_splits.is_empty() {
                    redaction_splits.insert(id, body.redaction_splits);
                }
                ops.insert(id, body.op);
            }
        } else if crate::keys::document_key_parts(&key).is_some() {
            if let Some(edit) = read_edit(&row) {
                note_newest(&row);
                edits.push((key, edit));
            }
        } else if crate::layout_ops::layout_op_of_key(&key).is_some() {
            note_newest(&row);
        }
    }
    ScannedDocument { ops, redaction_splits, wholes, edits, newest }
}

/// Every edit key of the old door that stands for `entity`, reusing the already-scanned old-door edits
/// instead of scanning `memory.document` again.
fn edit_keys_from(
    view: &dyn View,
    entity: EntityId,
    edits: &[(RowKey, DocumentEdit)],
) -> BTreeSet<Vec<u8>> {
    let probe = crate::shapes::key_bytes(&crate::shapes::document_key(entity, 0, entity.0));
    let marked = view
        .scan(&crate::shapes::TABLE_MARK, &probe[..probe.len() - 8 - ID_LEN])
        .into_iter()
        .filter(|(_, mark)| {
            mark.body::<crate::marks::Mark>()
                .is_some_and(|mark| mark.keeps_out())
        })
        .filter_map(|(k, _)| crate::shapes::key_from_bytes(&k))
        .filter(|key| {
            crate::keys::document_key_parts(key).is_some_and(|(of, _, _)| of == entity)
        });
    edits
        .iter()
        .map(|(key, _)| key.key.clone())
        .chain(marked.map(|key| key.key))
        .collect()
}

/// The id of the old door's edit at `key`: the `op` of its characters' places and of its link in the head's line
/// (see [`Loaded::of`]).
pub(crate) fn link_id(key: &[u8]) -> OpId {
    OpId::of(&[b"legacy", key])
}

/// Every edit key of the old door that stands for `entity`, in their order: its edit reads, or an erase or a delete
/// took it (its mark keeps the key out, whether its row stands emptied or was purged).
pub(crate) fn edit_keys(view: &dyn View, entity: EntityId) -> BTreeSet<Vec<u8>> {
    let probe = crate::shapes::key_bytes(&crate::shapes::document_key(entity, 0, entity.0));
    let marked = view.scan(&crate::shapes::TABLE_MARK, &probe[..probe.len() - 8 - ID_LEN]).into_iter();
    let marked = marked.filter(|(_, mark)| mark.body::<crate::marks::Mark>().is_some_and(|mark| mark.keeps_out())).filter_map(|(k, _)| crate::shapes::key_from_bytes(&k));
    let marked = marked.filter(|key| crate::keys::document_key_parts(key).is_some_and(|(of, _, _)| of == entity));
    document_edits(view, entity).into_iter().map(|(key, _, _)| key.key).chain(marked.map(|key| key.key)).collect()
}

/// The edits of the old door that read, in their order, each with its id ([`link_id`]); and every edit key that
/// stands ([`edit_keys`]), in the same order, as a link: its id and the link of the same writer's edit before it.
/// That is the edit its row names (`DocumentEdit::follows`: the writer's last edit on the machine that wrote it, so
/// one writer's late edit from a second machine joins no version read before it), else, for an edit written before
/// the field, an erased one or one whose named edit is not here, the same writer's key before it among those that
/// stand (each writer's edits are one chain, so an edit another writer made behind this machine, which sorts in the
/// middle of the order, joins no version read before it). An erase of one edit never cuts the line that an
/// operation's cause names, and the operations stay, without the erased words. Last, the links of the edits that put
/// the text an entity was BORN with, each a text put whole: numbered 0, over nothing.
#[allow(clippy::type_complexity)]
fn legacy_edits_from(
    view: &dyn View,
    entity: EntityId,
    edits: Vec<(RowKey, DocumentEdit)>,
) -> (Vec<(OpId, DocumentEdit)>, Vec<(OpId, Option<OpId>)>, Vec<OpId>) {
    let number = |key: &RowKey| crate::keys::document_key_parts(key).map(|(_, number, _)| number);
    let births = edits
        .iter()
        .filter(|(key, edit)| (edit.offset, edit.remove, number(key)) == (0, 0, Some(0)))
        .map(|(key, _)| link_id(&key.key))
        .collect();
    let keys = edit_keys_from(view, entity, &edits);
    if keys.is_empty() {
        return (Vec::new(), Vec::new(), births);
    }
    let named: HashMap<&[u8], u64> = edits
        .iter()
        .filter_map(|(key, edit)| Some((key.key.as_slice(), edit.follows?)))
        .collect();
    let stored = |key: &[u8]| {
        let (of, number, writer) =
            crate::keys::document_key_parts(&RowKey::new(TABLE_DOCUMENT, key.to_vec()))?;
        let before = named.get(key).filter(|n| **n < number)?;
        Some(crate::shapes::document_key(of, *before, writer).key)
            .filter(|k| keys.contains(k))
            .map(|k| link_id(&k))
    };
    let mut last_of_writer: HashMap<&[u8], OpId> = HashMap::new();
    let links = keys
        .iter()
        .map(|key| {
            let id = link_id(key);
            (
                id,
                stored(key).or(last_of_writer.insert(&key[key.len() - ID_LEN..], id)),
            )
        })
        .collect();
    (
        edits
            .into_iter()
            .map(|(key, edit)| (link_id(&key.key), edit))
            .collect(),
        links,
        births,
    )
}

/// The characters of the old door's `edits`, folded in their order, each with a place of its own: the operation id of
/// an edit is a hash of its key, and a character's index is its index in that edit's text. A character an edit took
/// out stays where it stood, hidden (`None`), only where an operation anchors on it (`anchored`, see [`anchors`]):
/// that operation keeps its place whatever edit of the old door arrives later, and every other hidden place is
/// dropped, so the base costs the live text, never every character the document held. The text is the same either
/// way: a hidden place no run hangs on adds nothing to the fold.
fn base_of<'a>(edits: impl IntoIterator<Item = &'a (OpId, DocumentEdit)>, anchored: &BTreeSet<CharId>) -> Vec<(CharId, Option<char>)> {
    let mut seq: Vec<(CharId, Option<char>)> = Vec::new();
    let mut hidden = 0;
    // The index in `seq` of the shown character at `offset` (past the end: the end); hidden places stand before it.
    let index = |seq: &[(CharId, Option<char>)], hidden: usize, offset: usize| {
        if hidden == 0 { offset.min(seq.len()) } else { seq.iter().enumerate().filter(|(_, (_, c))| c.is_some()).nth(offset).map_or(seq.len(), |(i, _)| i) }
    };
    for (op, edit) in edits {
        let op = *op;
        let start = edit.offset.min(seq.len() - hidden);
        let end = start.saturating_add(edit.remove).min(seq.len() - hidden);
        let (from, to) = (index(&seq, hidden, start), index(&seq, hidden, end));
        let kept: Vec<(CharId, Option<char>)> = seq[from..to].iter().filter(|(place, c)| c.is_none() || anchored.contains(place)).map(|(place, _)| (*place, None)).collect();
        hidden += kept.len() - seq[from..to].iter().filter(|(_, c)| c.is_none()).count();
        let new = edit.insert.chars().enumerate().map(|(i, c)| (CharId { op, index: i as u32 }, Some(c)));
        seq.splice(from..to, new.chain(kept));
    }
    seq
}

/// Every character an operation of `ops` anchors on: the hidden places of the old door's base that stay.
fn anchors(ops: &BTreeMap<OpId, DocumentOp>) -> BTreeSet<CharId> {
    ops.values().filter_map(|op| op.after).collect()
}

/// What the walks over operations need of one: the operations it names as its cause. One walk serves the text
/// operations and the layout operations (need G48, `crate::layout_ops`).
pub trait Caused {
    fn causes(&self) -> &[OpId];
}

impl Caused for DocumentOp {
    fn causes(&self) -> &[OpId] {
        &self.cause.heads
    }
}

impl<T: Caused> Caused for &T {
    fn causes(&self) -> &[OpId] {
        (*self).causes()
    }
}

/// Which line an operation is of: the fork it opens, or the line it was written on.
fn line_of(id: OpId, op: &DocumentOp) -> DocumentId {
    if op.opens_fork { DocumentId { entity: op.document.entity, fork: Some(id) } } else { op.document }
}

/// The operations a version holds: its frontier and every operation their causes reach. `None` when one of them
/// is not among `ops` (erased, not shown, or of another entity): the version is missing, never read in part.
pub fn closure<T: Caused>(ops: &BTreeMap<OpId, T>, version: &Version) -> Option<BTreeSet<OpId>> {
    let mut held = BTreeSet::new();
    let mut todo: Vec<OpId> = version.heads.clone();
    while let Some(id) = todo.pop() {
        if held.insert(id) {
            todo.extend(ops.get(&id)?.causes().iter().copied());
        }
    }
    Some(held)
}

/// The frontier of a set of operations: those no other of the set names as its cause.
pub(crate) fn frontier<T: Caused>(ops: &BTreeMap<OpId, T>, set: &BTreeSet<OpId>) -> Version {
    let named: BTreeSet<OpId> = set.iter().flat_map(|id| ops[id].causes().iter().copied()).collect();
    Version::of(set.iter().copied().filter(|id| !named.contains(id)))
}

/// The operations of `ops` whose causes are all here, through every cause; one pass, each operation once. An
/// operation with a cause that is not here (not yet carried, never made, erased) or in a ring is not among them.
pub(crate) fn complete<T: Caused>(ops: &BTreeMap<OpId, T>) -> BTreeSet<OpId> {
    let mut done: BTreeMap<OpId, bool> = BTreeMap::new();
    let mut open: BTreeSet<OpId> = BTreeSet::new();
    for start in ops.keys() {
        let mut stack = vec![(*start, false)];
        while let Some((id, expanded)) = stack.pop() {
            let Some(op) = ops.get(&id) else {
                done.insert(id, false);
                continue;
            };
            if expanded {
                done.insert(id, op.causes().iter().all(|c| done.get(c).copied().unwrap_or(false)));
                open.remove(&id);
            } else if !done.contains_key(&id) && open.insert(id) {
                stack.push((id, true));
                stack.extend(op.causes().iter().filter(|c| !done.contains_key(*c) && !open.contains(*c)).map(|c| (*c, false)));
            }
        }
    }
    done.into_iter().filter_map(|(id, ok)| ok.then_some(id)).collect()
}

/// The version a line stands at now, and whether an operation of the line waits: the line's operations whose
/// causes are all here ([`complete`]) and what they reach. An operation that waits for a cause is of no line until
/// the cause comes, so one arrived row never ends a line. `None` for a fork no such operation opened.
fn line_and_waits(ops: &BTreeMap<OpId, DocumentOp>, document: DocumentId) -> Option<(Version, Vec<OpId>)> {
    let complete = complete(ops);
    if let Some(fork) = document.fork {
        ops.get(&fork).filter(|op| op.opens_fork && op.document.entity == document.entity && complete.contains(&fork))?;
    }
    let (own, waits): (Vec<OpId>, Vec<OpId>) = ops.iter().filter(|(id, op)| line_of(**id, op) == document).map(|(id, _)| *id).partition(|id| complete.contains(id));
    let all = closure(ops, &Version::of(own))?;
    Some((frontier(ops, &all), waits))
}

/// The version a line stands at now ([`line_and_waits`]) judged on the view: `None` also where an operation of the line waits and a cause some
/// operation names was taken by an erase (a mark keeps its key out): a line that holds an erased operation is
/// missing, never read without it.
fn line_now(view: &dyn View, ops: &BTreeMap<OpId, DocumentOp>, document: DocumentId) -> Option<Version> {
    line_now_waiting(view, ops, document).map(|(version, _)| version)
}

/// [`line_now`] and the operations of the line that wait for a cause, by id.
fn line_now_waiting(view: &dyn View, ops: &BTreeMap<OpId, DocumentOp>, document: DocumentId) -> Option<(Version, Vec<OpId>)> {
    let (version, waits) = line_and_waits(ops, document)?;
    let erased = |id: &OpId| crate::marks::mark_of(view, &op_key(document.entity, *id)).is_some_and(|mark| mark.keeps_out());
    let cut = !waits.is_empty() && ops.values().flat_map(|op| &op.cause.heads).any(|c| !ops.contains_key(c) && erased(c));
    (!cut).then_some((version, waits))
}

/// The operations of `order`, each after its causes, that are of `roots` or hang on one of them.
fn hanging_on(ops: &BTreeMap<OpId, &DocumentOp>, order: &[OpId], roots: impl Fn(&OpId) -> bool) -> BTreeSet<OpId> {
    let mut held = BTreeSet::new();
    for id in order {
        if roots(id) || ops[id].causes().iter().any(|cause| held.contains(cause)) {
            held.insert(*id);
        }
    }
    held
}

/// Row a-text-rewritten-on-two-machines-is-kept: the version `document` READS at, and the operations that wait. For the
/// head of an entity whose row names a text (`named`), that is [`line_now_waiting`] without what hangs on another
/// text put whole (`wholes`) apart from the one that stands: the newest text put after the named one, or the named
/// one. An edit made apart hangs on no such text and is merged by the fold; an operation made on the standing text AND
/// on a rival (an import of it) is followed; a text of which a part has not arrived is left out, also where no whole one
/// is here. A named text that is not here waits, by its name, and the newest text here stands meanwhile. A row that names
/// none, and a fork, read as the line stands.
fn standing(view: &dyn View, ops: &BTreeMap<OpId, DocumentOp>, wholes: &Wholes, named: Option<OpId>, document: DocumentId) -> Option<(Version, Vec<OpId>)> {
    let (line, mut waits) = line_now_waiting(view, ops, document)?;
    let Some(named) = named.filter(|_| document.fork.is_none()) else { return Some((line, waits)) };
    let here = ops.contains_key(&named) && !waits.contains(&named);
    if !ops.contains_key(&named) && !crate::marks::mark_of(view, &op_key(document.entity, named)).is_some_and(|mark| mark.keeps_out()) {
        waits.push(named);
        waits.sort();
    }
    // One head that is no part of a text still arriving holds every operation of the line: nothing stands apart.
    if line.heads.len() < 2 && !line.heads.iter().any(|head| wholes.get(head).is_some_and(|(left, _)| *left > 0)) {
        return Some((line, waits));
    }
    let held = closure(ops, &line)?.into_iter();
    let held: BTreeMap<OpId, &DocumentOp> = held.map(|id| (id, &ops[&id])).collect();
    let depth = depths(&held)?;
    let mut order: Vec<OpId> = held.keys().copied().collect();
    order.sort_by_key(|id| depth[id]);
    let after_named = hanging_on(&held, &order, |id| !here || *id == named);
    let whole = |id: &OpId| wholes.get(id).is_some_and(|(left, _)| *left == 0);
    let is_text = |id: &OpId| *id == named || (whole(id) && line_of(*id, held[id]) == document);
    let texts: Vec<OpId> = after_named.into_iter().filter(is_text).collect();
    // The texts no other of them was put after; two put apart after the named one: the later, then the higher id.
    let causes = texts.iter().flat_map(|id| held[id].causes().iter().copied());
    let under = closure(ops, &Version::of(causes))?;
    let moment = |id: &OpId| wholes.get(id).map(|(_, at)| *at);
    let newest = texts.into_iter().filter(|id| !under.contains(id));
    let text = newest.max_by_key(|id| (moment(id), *id));
    let own = closure(ops, &Version::of(text))?;
    let apart = |id: &OpId| wholes.contains_key(id) && !own.contains(id);
    let on_text = hanging_on(&held, &order, |id| Some(*id) == text);
    let on_another = hanging_on(&held, &order, apart);
    let on_a_part = hanging_on(&held, &order, |id| apart(id) && on_text.contains(id));
    let on_both = |id: &OpId| on_text.contains(id) && !on_a_part.contains(id);
    let read = order.into_iter().filter(|id| !on_another.contains(id) || on_both(id));
    Some((frontier(ops, &closure(ops, &Version::of(read))?), waits))
}

/// A document folded: its text, the place of each character shown, and every character in order with whether
/// it shows (a deleted one stands where it stood, so a cursor on it still has a place).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folded {
    pub text: String,
    pub places: Vec<CharId>,
    pub order: Vec<(CharId, bool)>,
    /// The operations of the set the fold could not place, by id: each is left out whole, never the end of the read.
    pub skipped: Vec<OpId>,
}

impl Folded {
    /// This fold as a read of the version `at` gives it.
    pub(crate) fn into_read(self, at: Version) -> DocumentRead {
        DocumentRead {
            text: self.text,
            version: at,
            places: self.places,
            skipped: self.skipped,
            waiting: Vec::new(),
        }
    }
}

/// The causal depth of each operation: one more than the deepest of its causes. `None` for a ring or a cause that
/// is not among `ops`.
pub(crate) fn depths<T: Caused>(ops: &BTreeMap<OpId, T>) -> Option<BTreeMap<OpId, u64>> {
    let mut depth: BTreeMap<OpId, u64> = BTreeMap::new();
    let mut open: BTreeSet<OpId> = BTreeSet::new();
    for start in ops.keys() {
        let mut stack = vec![(*start, false)];
        while let Some((id, expanded)) = stack.pop() {
            let op = ops.get(&id)?;
            if expanded {
                let d = 1 + op.causes().iter().map(|c| depth[c]).max().unwrap_or(0);
                depth.insert(id, d);
                open.remove(&id);
                continue;
            }
            if depth.contains_key(&id) {
                continue;
            }
            if !open.insert(id) {
                return None;
            }
            stack.push((id, true));
            for cause in op.causes() {
                if open.contains(cause) {
                    return None;
                }
                if !depth.contains_key(cause) {
                    stack.push((*cause, false));
                }
            }
        }
    }
    Some(depth)
}

/// Which auxiliary per-character vectors a fold caller actually uses.
#[derive(Clone, Copy)]
struct FoldNeed {
    places: bool,
    order: bool,
}

impl FoldNeed {
    const ALL: FoldNeed = FoldNeed { places: true, order: true };
    const READ: FoldNeed = FoldNeed { places: true, order: false };
    const TEXT: FoldNeed = FoldNeed { places: false, order: false };
}

/// Causal depths over a hash-indexed map of operations (`None` on cycle or missing cause).
fn depths_hash<T: Caused>(ops: &HashMap<OpId, T>) -> Option<HashMap<OpId, u64>> {
    let mut depth: HashMap<OpId, u64> = HashMap::with_capacity(ops.len());
    let mut open: HashSet<OpId> = HashSet::new();
    for start in ops.keys() {
        let mut stack = vec![(*start, false)];
        while let Some((id, expanded)) = stack.pop() {
            let op = ops.get(&id)?;
            if expanded {
                let d = 1 + op.causes().iter().map(|c| depth[c]).max().unwrap_or(0);
                depth.insert(id, d);
                open.remove(&id);
                continue;
            }
            if depth.contains_key(&id) {
                continue;
            }
            if !open.insert(id) {
                return None;
            }
            stack.push((id, true));
            for cause in op.causes() {
                if open.contains(cause) {
                    return None;
                }
                if !depth.contains_key(cause) {
                    stack.push((*cause, false));
                }
            }
        }
    }
    Some(depth)
}

/// Validates and builds the chronological generation ranges `[(lo, hi), ...]` for an operation's
/// character indices `0..(emptied + insert_len)`.
///
/// Returns `None` when any generation invariant fails; returns `Some((len, None))` for a single
/// generation (identity walk) or `Some((len, Some(gens)))` when two or more generations must be
/// walked newest-first.
type RedactionRanges = Vec<(u32, u32)>;

fn build_generations(
    emptied: u32,
    insert_len: u32,
    redaction_splits: &[u32],
) -> Option<(u32, Option<RedactionRanges>)> {
    if insert_len > MOST_CHARS_OF_ONE_OP || redaction_splits.len() > MAX_REDACTIONS_PER_OP {
        return None;
    }
    let len = emptied.checked_add(insert_len)?;
    if emptied == 0 {
        return redaction_splits.is_empty().then_some((len, None));
    }
    let mut gens = Vec::with_capacity(redaction_splits.len() + 1 + usize::from(insert_len > 0));
    let mut prev = 0u32;
    for &split in redaction_splits {
        if split <= prev || split >= emptied || split - prev > MOST_CHARS_OF_ONE_OP {
            return None;
        }
        gens.push((prev, split));
        prev = split;
    }
    if emptied - prev > MOST_CHARS_OF_ONE_OP {
        return None;
    }
    gens.push((prev, emptied));
    if insert_len > 0 {
        gens.push((emptied, len));
    }
    let multi = (gens.len() > 1).then_some(gens);
    Some((len, multi))
}

/// True when `(emptied, insert_len, redaction_splits)` satisfies every generation invariant of
/// [`build_generations`].
pub(crate) fn valid_redaction_generations(
    emptied: u32,
    insert_len: u32,
    redaction_splits: &[u32],
) -> bool {
    build_generations(emptied, insert_len, redaction_splits).is_some()
}

fn run_pos_of(gens: Option<&[(u32, u32)]>, index: u32) -> u32 {
    let Some(gens) = gens else {
        return index;
    };
    let mut pos = 0u32;
    for &(lo, hi) in gens.iter().rev() {
        if index >= lo && index < hi {
            return pos + (index - lo);
        }
        pos += hi - lo;
    }
    debug_assert!(false, "char index {index} out of generation ranges {gens:?}");
    index
}

fn run_char_index(gens: Option<&[(u32, u32)]>, pos: u32) -> u32 {
    let Some(gens) = gens else {
        return pos;
    };
    let mut rem = pos;
    for &(lo, hi) in gens.iter().rev() {
        let span = hi - lo;
        if rem < span {
            return lo + rem;
        }
        rem -= span;
    }
    debug_assert!(false, "walk pos {pos} out of generation ranges {gens:?}");
    pos
}

/// THE fold of a text document: the base characters of the old door, then every operation of `set`, which must be
/// closed under cause (see [`closure`]). A run of inserted characters goes just after its anchor, before every run
/// anchored there by a shallower operation, and two runs of one depth go in the order of their ids, highest first:
/// so the text is the same whatever order the operations came in. An operation that cannot be placed (its anchor is
/// no character placed before it, or it holds more than [`MOST_CHARS_OF_ONE_OP`]) is left out whole and named in
/// [`Folded::skipped`]: one arrived row never ends the read. A read walks the characters that exist, never a stored
/// span. `None` only when the set is not closed. With `kept` (`None`: every place), an operation every character of
/// which is hidden (emptied, or each one deleted), on which no operation of the set anchors and that is not in `kept`
/// (the operations a write's cursors name) is left out of `order` and of the walk: it adds no character and no run
/// hangs on it, so the text, `places` and every kept cursor's place are the same, and a read or a write costs the
/// characters that can still show. [`Loaded`] gives it the base of the old door's edits the set holds.
fn fold_places(
    base: &[(CharId, Option<char>)],
    ops: &BTreeMap<OpId, DocumentOp>,
    redaction_splits: &HashMap<OpId, Vec<u32>>,
    set: &BTreeSet<OpId>,
    kept: Option<&BTreeSet<OpId>>,
) -> Option<Folded> {
    fold_places_need(base, ops, redaction_splits, set, kept, FoldNeed::ALL)
}

fn fold_places_need(
    base: &[(CharId, Option<char>)],
    ops: &BTreeMap<OpId, DocumentOp>,
    redaction_splits: &HashMap<OpId, Vec<u32>>,
    set: &BTreeSet<OpId>,
    kept: Option<&BTreeSet<OpId>>,
    need: FoldNeed,
) -> Option<Folded> {
    let mut chosen: HashMap<OpId, &DocumentOp> = HashMap::with_capacity(set.len());
    for id in set {
        chosen.insert(*id, ops.get(id)?);
    }
    let depth = depths_hash(&chosen)?;
    // Row hole-long-document-edit-returns-in-time: the fold walks RUNS, an operation's characters at a time, never a
    // map entry for each character, so a long document costs a few vectors, not a tree of every character.
    let base_places: HashSet<CharId> = if base.is_empty() {
        HashSet::new()
    } else {
        base.iter().map(|(place, _)| *place).collect()
    };
    // In causal order, so an anchor is placed before every run that hangs on it.
    let mut in_order: Vec<(u64, OpId)> = chosen.keys().map(|id| (depth[id], *id)).collect();
    in_order.sort_unstable();
    // Which operations are placed: an anchor is a character of the base or of an operation placed before.
    let mut op_gens: HashMap<OpId, Vec<(u32, u32)>> = HashMap::new();
    let mut lens: HashMap<OpId, u32> = HashMap::with_capacity(in_order.len());
    let mut placed: Vec<(u64, OpId, &DocumentOp, u32)> = Vec::with_capacity(in_order.len());
    let mut skipped: Vec<OpId> = Vec::new();
    for (d, id) in in_order {
        let op = chosen[&id];
        let insert_len = u32::try_from(op.insert.chars().count()).unwrap_or(u32::MAX);
        let op_splits = if redaction_splits.is_empty() {
            &[][..]
        } else {
            redaction_splits.get(&id).map_or(&[][..], Vec::as_slice)
        };
        let Some((len, gens)) = build_generations(op.emptied, insert_len, op_splits) else {
            skipped.push(id);
            continue;
        };
        if op.after.is_some_and(|after| {
            (base_places.is_empty() || !base_places.contains(&after))
                && lens.get(&after.op).is_none_or(|l| after.index >= *l)
        }) {
            skipped.push(id);
            continue;
        }
        lens.insert(id, len);
        if let Some(gens) = gens {
            op_gens.insert(id, gens);
        }
        placed.push((d, id, op, len));
    }
    // Every span of every placed operation, merged: the characters of each operation it hides.
    let mut spans: Vec<(OpId, u32, u32)> = placed
        .iter()
        .flat_map(|(_, _, op, _)| &op.delete)
        .map(|s| (s.op, s.from, s.to))
        .collect();
    spans.sort_unstable();
    let mut merged: Vec<(OpId, u32, u32)> = Vec::with_capacity(spans.len());
    let mut hidden: HashMap<OpId, u32> = HashMap::new();
    let mut prior_hidden: HashMap<OpId, Vec<u32>> = HashMap::new();
    let mut walked: Option<(OpId, u32)> = None;
    for (op, from, to) in spans {
        let from = match walked {
            Some((of, until)) if of == op => from.max(until),
            _ => from,
        };
        if from < to {
            let len = lens.get(&op).copied().unwrap_or(0);
            *hidden.entry(op).or_default() += to.min(len).saturating_sub(from);
            if !op_gens.is_empty()
                && let Some(gens) = op_gens.get(&op)
            {
                let emptied = chosen[&op].emptied;
                if from < emptied {
                    let prior_count = gens.iter().take_while(|&&(_, hi)| hi <= emptied).count();
                    let counts = prior_hidden
                        .entry(op)
                        .or_insert_with(|| vec![0u32; prior_count]);
                    for (slot, &(lo, hi)) in counts.iter_mut().zip(&gens[..prior_count]) {
                        let overlap_lo = from.max(lo);
                        let overlap_hi = to.min(hi);
                        if overlap_lo < overlap_hi {
                            *slot += overlap_hi - overlap_lo;
                        }
                    }
                }
            }
            merged.push((op, from, to));
            walked = Some((op, to));
        }
    }
    let hangs: HashSet<OpId> = chosen.values().filter_map(|op| op.after.map(|a| a.op)).collect();
    // Keep undeleted runs borrowed directly from `DocumentOp::insert` and only materialize
    // `Vec<Option<char>>` when a delete span hits a run or a redaction needs hidden slots.
    enum RunData<'a> {
        Live(&'a str, u32),
        Emptied(u32),
        Sparse(Vec<Option<char>>),
    }
    impl RunData<'_> {
        fn len(&self) -> usize {
            match self {
                RunData::Live(_, len) | RunData::Emptied(len) => *len as usize,
                RunData::Sparse(chars) => chars.len(),
            }
        }
    }
    let mut runs: Vec<(OpId, RunData<'_>, Option<RedactionRanges>)> =
        Vec::with_capacity(placed.len());
    let mut run_of: HashMap<OpId, usize> = HashMap::with_capacity(placed.len());
    let mut kids: HashMap<Option<CharId>, Vec<(u64, OpId, usize)>> = HashMap::new();
    let mut est_bytes = base.len();
    let mut est_live = base.len();
    let mut est_all = base.len();
    for (d, id, op, len) in placed {
        let hid = hidden.get(&id).copied().unwrap_or(0);
        let gens = if op_gens.is_empty() {
            None
        } else {
            op_gens.remove(&id)
        };
        let prior_any_deleted = gens.as_ref().is_some_and(|gens| {
            prior_hidden.get(&id).is_some_and(|counts| {
                gens.iter()
                    .zip(counts.iter())
                    .any(|(&(lo, hi), &del)| hi <= op.emptied && del >= hi - lo)
            })
        });
        let emptied_blank = (op.emptied > 0 && op.insert.is_empty()) || prior_any_deleted;
        let gone = emptied_blank || hid >= len;
        if len == 0 || (gone && !hangs.contains(&id) && kept.is_some_and(|kept| !kept.contains(&id))) {
            continue;
        }
        let data = if emptied_blank {
            RunData::Emptied(len)
        } else if op.emptied > 0 {
            // Walk the newest replacement before all hidden prior generations. Anchors in any
            // prior generation keep their indexes and stay in newest-first generation order.
            let mut chars: Vec<Option<char>> = op.insert.chars().map(Some).collect();
            chars.resize(len as usize, None);
            RunData::Sparse(chars)
        } else {
            est_bytes = est_bytes.saturating_add(op.insert.len());
            est_live = est_live.saturating_add(len.saturating_sub(hid) as usize);
            RunData::Live(&op.insert, len)
        };
        if need.order {
            est_all = est_all.saturating_add(len as usize);
        }
        kids.entry(op.after).or_default().push((d, id, runs.len()));
        run_of.insert(id, runs.len());
        runs.push((id, data, gens));
    }
    for k in kids.values_mut() {
        k.sort_unstable();
    }
    // The merged spans, walked over the characters that exist: of a run, or of the base.
    let mut base_hidden: HashMap<OpId, Vec<(u32, u32)>> = HashMap::new();
    for (op, from, to) in merged {
        if let Some(&r) = run_of.get(&op) {
            let (_, data, gens) = &mut runs[r];
            if let RunData::Live(text, _) = data {
                *data = RunData::Sparse(text.chars().map(Some).collect());
            }
            if let RunData::Sparse(chars) = data {
                let len = chars.len() as u32;
                let gens = gens.as_deref();
                for idx in from..to.min(len) {
                    chars[run_pos_of(gens, idx) as usize] = None;
                }
            }
        }
        if !base.is_empty() {
            base_hidden.entry(op).or_default().push((from, to));
        }
    }
    let base_shown = |place: &CharId, c: Option<char>| {
        if base_hidden.is_empty() {
            c
        } else {
            c.filter(|_| {
                base_hidden.get(&place.op).is_none_or(|spans| {
                    !spans
                        .iter()
                        .any(|(from, to)| *from <= place.index && place.index < *to)
                })
            })
        }
    };
    // Where a run stops to give way to the runs that hang on one of its characters: walk positions, in order.
    let mut stops: Vec<Vec<u32>> = vec![Vec::new(); runs.len()];
    let mut base_stops: HashSet<CharId> = HashSet::new();
    for at in kids.keys().flatten() {
        match run_of.get(&at.op) {
            Some(&r) if (at.index as usize) < runs[r].1.len() => {
                stops[r].push(run_pos_of(runs[r].2.as_deref(), at.index));
            }
            _ if !base.is_empty() => {
                base_stops.insert(*at);
            }
            _ => {}
        }
    }
    for s in &mut stops {
        s.sort_unstable();
    }
    // The walk: a run goes just after its anchor, before every run anchored there by a shallower operation, and two
    // runs of one depth in the order of their ids, highest first; the anchor's own next character comes after them.
    enum Frame {
        Base(usize),
        Run(usize, u32),
    }
    let mut folded = Folded {
        text: String::with_capacity(est_bytes),
        places: if need.places { Vec::with_capacity(est_live) } else { Vec::new() },
        order: if need.order { Vec::with_capacity(est_all) } else { Vec::new() },
        skipped,
    };
    let mut stack: Vec<Frame> = Vec::new();
    let push = |stack: &mut Vec<Frame>, at: Option<CharId>| {
        if let Some(k) = kids.get(&at) {
            stack.extend(k.iter().map(|(_, _, r)| Frame::Run(*r, 0)));
        }
    };
    if !base.is_empty() {
        stack.push(Frame::Base(0));
    }
    push(&mut stack, None);
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Base(mut i) => loop {
                let (place, c) = base[i];
                let shown = base_shown(&place, c);
                if need.order {
                    folded.order.push((place, shown.is_some()));
                }
                if let Some(c) = shown {
                    folded.text.push(c);
                    if need.places {
                        folded.places.push(place);
                    }
                }
                i += 1;
                if !base_stops.is_empty() && base_stops.contains(&place) {
                    if i < base.len() {
                        stack.push(Frame::Base(i));
                    }
                    push(&mut stack, Some(place));
                    break;
                }
                if i == base.len() {
                    break;
                }
            },
            Frame::Run(r, from) => {
                let (id, data, gens) = (&runs[r].0, &runs[r].1, runs[r].2.as_deref());
                let run_len = data.len();
                let stop = stops[r].get(stops[r].partition_point(|s| *s < from)).copied();
                let to = stop.map_or(run_len, |s| s as usize + 1);
                let from_u = from as usize;
                match data {
                    RunData::Live(text, len) => {
                        let ascii = text.len() == *len as usize;
                        if !need.places && !need.order {
                            if from_u == 0 && to == run_len {
                                folded.text.push_str(text);
                            } else if ascii {
                                folded.text.push_str(&text[from_u..to]);
                            } else {
                                for c in text.chars().skip(from_u).take(to - from_u) {
                                    folded.text.push(c);
                                }
                            }
                        } else if ascii {
                            folded.text.push_str(&text[from_u..to]);
                            if need.places {
                                for index in from_u..to {
                                    folded.places.push(CharId { op: *id, index: index as u32 });
                                }
                            }
                            if need.order {
                                for index in from_u..to {
                                    let place = CharId { op: *id, index: index as u32 };
                                    folded.order.push((place, true));
                                }
                            }
                        } else {
                            for (offset, c) in text.chars().skip(from_u).take(to - from_u).enumerate() {
                                let place = CharId { op: *id, index: (from_u + offset) as u32 };
                                folded.text.push(c);
                                if need.places {
                                    folded.places.push(place);
                                }
                                if need.order {
                                    folded.order.push((place, true));
                                }
                            }
                        }
                    }
                    RunData::Emptied(_) => {
                        if need.order {
                            for pos in from_u..to {
                                folded.order.push((
                                    CharId {
                                        op: *id,
                                        index: run_char_index(gens, pos as u32),
                                    },
                                    false,
                                ));
                            }
                        }
                    }
                    RunData::Sparse(chars) => {
                        for (pos, c) in chars.iter().enumerate().take(to).skip(from_u) {
                            let place = CharId {
                                op: *id,
                                index: run_char_index(gens, pos as u32),
                            };
                            if need.order {
                                folded.order.push((place, c.is_some()));
                            }
                            if let Some(c) = c {
                                folded.text.push(*c);
                                if need.places {
                                    folded.places.push(place);
                                }
                            }
                        }
                    }
                }
                if let Some(s) = stop {
                    if (s as usize) + 1 < run_len {
                        stack.push(Frame::Run(r, s + 1));
                    }
                    push(
                        &mut stack,
                        Some(CharId {
                            op: *id,
                            index: run_char_index(gens, s),
                        }),
                    );
                }
            }
        }
    }
    Some(folded)
}

/// Apply just one judged step to the door's overlay. Reuse the same folds, lineage and
/// index moves as the single-line calls. Never take rows for the overlay from a caller.
pub fn import_step(
    view: &dyn View,
    cx: &WriteContext,
    step: core_rows::memory::ImportStep,
) -> Result<(core_rows::layout::DocumentCut, core_rows::store::Batch), Refusal> {
    use core_rows::layout::DocumentCut;
    use core_rows::memory::{ImportAction, ImportStep};
    let ImportStep { kind, into, action } = step;
    match action {
        ImportAction::Join { from, at } => {
            if into.entity != from.entity {
                return Err(missing());
            }
            if kind.document_layout.is_some() || at.layout.is_some() {
                return crate::layout_ops::import_cut(view, &kind, cx, into, from, &at);
            }
            let (text, wrote) =
                crate::moves::import_document(view, &kind, cx, into, from, &at.text)?;
            Ok((DocumentCut { text, layout: None }, wrote))
        }
        ImportAction::Edit { at, edits, source, written_from } => {
            let (cut, batch) = crate::layout_ops::edit_cut(
                view, &kind, cx, into, &at, edits, source, &written_from,
            )?;
            Ok((cut.after, batch))
        }
        ImportAction::Restore { before, after, source } => {
            crate::layout_ops::take_back(view, &kind, cx, into, &before, &after, source)
        }
    }
}

/// Read the result only on the completed overlay, once per destination, for byte commitments.
pub fn imported_text(
    view: &dyn View,
    into: BTreeSet<DocumentId>,
) -> Result<BTreeMap<DocumentId, String>, Refusal> {
    into.into_iter().map(|line| {
        let text = read_text_at(view, line, None).ok_or_else(missing)?;
        Ok((line, text))
    }).collect()
}

/// The text and the places of `document` at `at` (`None`: its line as it stands), through the view as given:
/// whether the reader is given the document whole is the caller's to judge first (`crate::read`). `None` where no
/// entity reads at its key (an erased path is missing, never an empty text).
pub fn read_at(view: &dyn View, document: DocumentId, at: Option<&Version>) -> Option<DocumentRead> {
    let (_, body) = entity_of(view, document)?;
    read_at_with_entity(view, document, at, &body, None)
}

/// [`read_at`] reusing an already-read entity body and an optional prior `memory.document` prefix scan.
pub fn read_at_with_entity(
    view: &dyn View,
    document: DocumentId,
    at: Option<&Version>,
    entity_body: &EntityBody,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
) -> Option<DocumentRead> {
    let doc = scan_document(view, document.entity, scanned);
    let named = entity_body.text_version.as_ref().and_then(Version::pin);
    Loaded::from_scanned(view, document.entity, doc, Some(named)).read(view, document, at)
}

/// Text-only variant of [`read_at_with_entity`]: folds only the document text (`places` and `order` are skipped),
/// returning `None` when the line or version is missing (preserving erased-head semantics).
pub fn read_text_at_with_entity(
    view: &dyn View,
    document: DocumentId,
    at: Option<&Version>,
    entity_body: &EntityBody,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
) -> Option<String> {
    let doc = scan_document(view, document.entity, scanned);
    let named = entity_body.text_version.as_ref().and_then(Version::pin);
    Loaded::from_scanned(view, document.entity, doc, Some(named)).read_text(view, document, at)
}

/// Text-only variant of [`read_at`]: skips building `places` and `order`.
pub fn read_text_at(view: &dyn View, document: DocumentId, at: Option<&Version>) -> Option<String> {
    let (_, body) = entity_of(view, document)?;
    read_text_at_with_entity(view, document, at, &body, None)
}

/// [`crate::moves::document_edited`] reusing an optional prior `memory.document` prefix scan without decoding
/// text-operation or layout-operation bodies.
pub fn document_edited_scanned(
    view: &dyn View,
    entity: EntityId,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
) -> Option<(Moment, Id)> {
    let rows = scanned.unwrap_or_else(|| view.scan(&TABLE_DOCUMENT, &entity.0.to_stored()));
    let mut newest: Option<(Moment, Id)> = None;
    for (k, row) in rows {
        let key = RowKey::new(TABLE_DOCUMENT, k);
        let is_doc_row = op_of_key(&key).is_some()
            || crate::layout_ops::layout_op_of_key(&key).is_some()
            || (crate::keys::document_key_parts(&key).is_some()
                && row.body::<DocumentEdit>().is_some());
        if is_doc_row && newest.is_none_or(|(best, _)| row.stamp.when >= best) {
            newest = Some((row.stamp.when, row.stamp.who));
        }
    }
    newest
}

/// Row m3-notes-reads-flat-in-old-vault (q111): the version the head of `entity`'s document stands at, as [`read_at`]
/// gives it, and the moment and the actor of its newest row, as [`crate::moves::document_edited`] gives them, through
/// the view as given and over ONE scan of the document's rows: the two reads, each row read once (a list gives each
/// note with both). Whether the reader is given the document whole is the caller's to judge first, as for the two.
pub fn head_edited(view: &dyn View, entity: EntityId) -> (Option<Version>, Option<(Moment, Id)>) {
    head_edited_scanned(view, entity, None)
}

/// [`head_edited`] where the caller already scanned the document's rows through this same `view`
/// (`view.scan(&TABLE_DOCUMENT, &entity.0.to_stored())`, as a judge of whether the reader is given the document
/// whole does): those rows serve both reads and the view is not scanned for them again (`None`: scanned here, once).
/// Computes only the standing head version and newest row stamp without folding document characters.
pub fn head_edited_scanned(
    view: &dyn View,
    entity: EntityId,
    scanned: Option<Vec<(Vec<u8>, Row)>>,
) -> (Option<Version>, Option<(Moment, Id)>) {
    let doc = scan_document_with(
        view,
        entity,
        scanned,
        |key, row, id| head_op(view, key, row, entity, id),
        edit_metadata,
    );
    head_from_scan(view, entity, doc)
}

/// For index upkeep, report any rejected operation as well as the standing head.
/// A rejected operation can still have the newest stamp; never certify that prefix.
pub(crate) fn checked_head(
    view: &dyn View,
    entity: EntityId,
    rows: Vec<(Vec<u8>, Row)>,
) -> (Option<Version>, Option<(Moment, Id)>, bool) {
    let mut bound = true;
    let doc = scan_document_with(
        view,
        entity,
        Some(rows),
        |key, row, id| {
            let op = bound_op(view, key, row, entity, id);
            bound &= op.is_some();
            op
        },
        edit_metadata,
    );
    let (version, edited) = head_from_scan(view, entity, doc);
    (version, edited, bound)
}

fn head_from_scan(
    view: &dyn View,
    entity: EntityId,
    mut doc: ScannedDocument,
) -> (Option<Version>, Option<(Moment, Id)>) {
    let newest = doc.newest;
    let Some((_, body)) = crate::read_entity(view, &entity) else {
        return (None, newest);
    };
    let named = body.text_version.and_then(|v| v.pin());
    let (_edits, links, births) = legacy_edits_from(view, entity, doc.edits);
    doc.wholes
        .extend(births.into_iter().map(|id| (id, (0, Moment::default()))));
    for (id, before) in links {
        let link = DocumentOp {
            document: DocumentId::head(entity),
            cause: Version::of(before),
            after: None,
            insert: String::new(),
            delete: Vec::new(),
            emptied: 0,
            opens_fork: false,
        };
        doc.ops.entry(id).or_insert(link);
    }
    let version = standing(view, &doc.ops, &doc.wholes, named, DocumentId::head(entity))
        .map(|(version, _)| version);
    (version, newest)
}

/// Row hole-long-document-edit-returns-in-time: `view` with the rows of `entity`'s document scanned once and that scan
/// given again to every read of them, for the reads of ONE act (an edit's body reads the document several times: the
/// head as it stood, the text at its pin, the write, the head written). Every other read goes to `view` as asked.
pub fn scanned_once(view: &dyn View, entity: EntityId) -> impl View + '_ {
    ScannedOnce { view, prefix: entity.0.to_stored().to_vec(), rows: std::cell::OnceCell::new() }
}

/// A view that scans one document's rows once and gives that scan again to every read of them; every other read
/// goes to the view under it as asked.
struct ScannedOnce<'a> {
    view: &'a dyn View,
    prefix: Vec<u8>,
    rows: std::cell::OnceCell<Vec<(Vec<u8>, Row)>>,
}

impl View for ScannedOnce<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.view.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if *table == TABLE_DOCUMENT && prefix == self.prefix.as_slice() {
            return self.rows.get_or_init(|| self.view.scan(table, prefix)).clone();
        }
        self.view.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn callers_value(&self, key: &RowKey) -> Option<core_rows::scope::ScopeValue> {
        self.view.callers_value(key)
    }
    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.view.kind_of(kind)
    }
    fn document_admitted(&self, entity: EntityId) -> bool {
        self.view.document_admitted(entity)
    }
    fn document_admitted_over(&self, staged: &dyn StagedView, entity: EntityId) -> Option<bool> {
        self.view.document_admitted_over(staged, entity)
    }
    fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
        self.view.row_admitted_for_all_holders(key)
    }
    fn row_admitted_for_all_holders_over(
        &self,
        staged: &dyn StagedView,
        key: &RowKey,
    ) -> Option<bool> {
        self.view.row_admitted_for_all_holders_over(staged, key)
    }
    fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
        is_search_index_table(&key.table)
            .then(|| self.view.probe_search_index_get(key))
            .flatten()
    }
    fn probe_search_index_get_over(
        &self,
        staged: &dyn StagedView,
        key: &RowKey,
    ) -> Option<Option<Row>> {
        if !is_search_index_table(&key.table) {
            return Some(None);
        }
        self.view.probe_search_index_get_over(staged, key)
    }
    fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if !is_search_index_table(table) {
            return Vec::new();
        }
        self.view.probe_search_index_scan(table, prefix)
    }
    fn probe_search_index_scan_over(
        &self,
        staged: &dyn StagedView,
        table: &Name,
        prefix: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !is_search_index_table(table) {
            return Some(Vec::new());
        }
        self.view.probe_search_index_scan_over(staged, table, prefix)
    }
    fn probe_search_index_scan_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        if !is_search_index_table(table) {
            return true;
        }
        self.view.probe_search_index_scan_in_time(table, prefix, each)
    }
    fn probe_search_index_scan_in_time_over(
        &self,
        staged: &dyn StagedView,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> Option<bool> {
        if !is_search_index_table(table) {
            return Some(true);
        }
        self.view
            .probe_search_index_scan_in_time_over(staged, table, prefix, each)
    }
    fn probe_search_index_scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if !is_search_index_table(table) || limit == 0 {
            return Vec::new();
        }
        self.view.probe_search_index_scan_range(table, from, to, limit)
    }
    fn probe_search_index_scan_range_over(
        &self,
        staged: &dyn StagedView,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !is_search_index_table(table) {
            return Some(Vec::new());
        }
        self.view
            .probe_search_index_scan_range_over(staged, table, from, to, limit)
    }
    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        self.view.kept(what)
    }
    fn keep(&self, what: &[u8], sum: &[u8]) {
        self.view.keep(what, sum)
    }
    fn scan_range(&self, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize) -> Vec<(Vec<u8>, Row)> {
        self.view.scan_range(table, from, to, limit)
    }
}

/// The pin of a write: the version the head of `entity`'s document stands at once `batch` is written over `view`.
/// Read from the keys and the bodies of the rows the batch puts (the fold reads no stamp). `None` where the line is
/// missing.
pub fn version_written(view: &dyn View, batch: &core_rows::store::Batch, entity: EntityId) -> Option<Version> {
    let written = Written::over(view, batch, entity);
    Loaded::of(&written, entity).line_now(&written, DocumentId::head(entity))
}

/// The head of `entity`'s document as it reads once `batch` is written over `view`: its text at the version
/// [`version_written`] gives, and that version (row hole-doc-replace: a write answers the length of the whole text at
/// its pin). `None` where the line is missing.
pub fn read_written(view: &dyn View, batch: &core_rows::store::Batch, entity: EntityId) -> Option<DocumentRead> {
    let written = Written::over(view, batch, entity);
    let version = Loaded::of(&written, entity).line_now(&written, DocumentId::head(entity))?;
    read_at(&written, DocumentId::head(entity), Some(&version))
}

/// A view with the rows a batch puts or deletes written over it, each put stamped alike (the fold reads no stamp).
pub(crate) struct Written<'a> {
    view: &'a dyn View,
    rows: BTreeMap<RowKey, Option<Row>>,
}

impl<'a> Written<'a> {
    pub(crate) fn over(
        view: &'a dyn View,
        batch: &core_rows::store::Batch,
        entity: EntityId,
    ) -> Written<'a> {
        Written::stamped(view, batch, entity.0, Moment::default())
    }

    /// [`Written::over`], each row stamped by the writer and at the moment the act will stamp it with: for a move that
    /// reads an entity it puts itself as that entity will stand.
    pub(crate) fn stamped(
        view: &'a dyn View,
        batch: &core_rows::store::Batch,
        who: Id,
        when: Moment,
    ) -> Written<'a> {
        let stamp = core_rows::store::Stamp {
            who,
            when,
            basis: who,
            machine: who,
        };
        let mut rows = BTreeMap::new();
        for want in &batch.wants {
            match want {
                core_rows::store::Want::Put(draft) => {
                    let (key, row) = draft.clone().stamped(&stamp);
                    rows.insert(key, Some(row));
                }
                core_rows::store::Want::Delete(key) => {
                    rows.insert(key.clone(), None);
                }
                core_rows::store::Want::Owe { .. } => {}
            }
        }
        Written { view, rows }
    }
}

impl View for Written<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.rows.get(key) {
            Some(row) => row.clone(),
            None => self.view.get(key),
        }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> =
            self.view.scan(table, prefix).into_iter().collect();
        let from = RowKey::new(table.clone(), prefix);
        let own = |at: &RowKey| at.table == *table && at.key.starts_with(prefix);
        for (at, row) in self.rows.range(from..).take_while(|(at, _)| own(at)) {
            match row {
                Some(row) => {
                    merged.insert(at.key.clone(), row.clone());
                }
                None => {
                    merged.remove(&at.key);
                }
            }
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn ahead(&self, keys: &[RowKey]) {
        self.view.ahead(keys);
    }
    fn past_deadline(&self) -> bool {
        self.view.past_deadline()
    }
    fn has_time_for(&self, looked: usize) -> bool {
        self.view.has_time_for(looked)
    }
    fn weighs(&self, begins: bool) -> bool {
        self.view.weighs(begins)
    }
    fn returns(&self, key: &RowKey) {
        self.view.returns(key);
    }
    fn fault(&self) -> Option<Refusal> {
        self.view.fault()
    }
    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.view.kind_of(kind)
    }
    fn document_admitted(&self, entity: EntityId) -> bool {
        let staged = StagedPuts {
            rows: &self.rows,
            above: None,
        };
        self.view
            .document_admitted_over(&staged, entity)
            .unwrap_or_else(|| {
                let ekey = crate::entity_key(entity);
                match self.rows.get(&ekey) {
                    Some(None) => false,
                    Some(Some(_)) if self.view.get(&ekey).is_none() => true,
                    _ => self.view.document_admitted(entity),
                }
            })
    }
    fn document_admitted_over(&self, above: &dyn StagedView, entity: EntityId) -> Option<bool> {
        let combined = StagedPuts {
            rows: &self.rows,
            above: Some(above),
        };
        self.view.document_admitted_over(&combined, entity)
    }
    fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
        let staged = StagedPuts {
            rows: &self.rows,
            above: None,
        };
        if let Some(admitted) = self.view.row_admitted_for_all_holders_over(&staged, key) {
            return Some(admitted);
        }
        match self.rows.get(key) {
            Some(None) => Some(false),
            Some(Some(_)) => None,
            None => self.view.row_admitted_for_all_holders(key),
        }
    }
    fn row_admitted_for_all_holders_over(
        &self,
        above: &dyn StagedView,
        key: &RowKey,
    ) -> Option<bool> {
        let combined = StagedPuts {
            rows: &self.rows,
            above: Some(above),
        };
        if let Some(admitted) = self.view.row_admitted_for_all_holders_over(&combined, key) {
            return Some(admitted);
        }
        match combined.staged_get(key) {
            Some(StagedEntry::Delete) => Some(false),
            Some(StagedEntry::Put(_)) | None => None,
        }
    }
    fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
        if !is_search_index_table(&key.table) {
            return None;
        }
        let staged = StagedPuts {
            rows: &self.rows,
            above: None,
        };
        if let Some(res) = self.view.probe_search_index_get_over(&staged, key) {
            return res;
        }
        match self.rows.get(key) {
            Some(row) => row.clone(),
            None => self.view.probe_search_index_get(key),
        }
    }
    fn probe_search_index_get_over(
        &self,
        above: &dyn StagedView,
        key: &RowKey,
    ) -> Option<Option<Row>> {
        if !is_search_index_table(&key.table) {
            return Some(None);
        }
        let combined = StagedPuts {
            rows: &self.rows,
            above: Some(above),
        };
        self.view.probe_search_index_get_over(&combined, key)
    }
    fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if !is_search_index_table(table) {
            return Vec::new();
        }
        let staged = StagedPuts {
            rows: &self.rows,
            above: None,
        };
        if let Some(rows) = self.view.probe_search_index_scan_over(&staged, table, prefix) {
            return rows;
        }
        let mut merged: BTreeMap<Vec<u8>, Row> = self
            .view
            .probe_search_index_scan(table, prefix)
            .into_iter()
            .collect();
        let from = RowKey::new(table.clone(), prefix);
        let own = |at: &RowKey| at.table == *table && at.key.starts_with(prefix);
        for (at, row) in self.rows.range(from..).take_while(|(at, _)| own(at)) {
            match row {
                Some(row) => merged.insert(at.key.clone(), row.clone()),
                None => merged.remove(&at.key),
            };
        }
        merged.into_iter().collect()
    }
    fn probe_search_index_scan_over(
        &self,
        above: &dyn StagedView,
        table: &Name,
        prefix: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !is_search_index_table(table) {
            return Some(Vec::new());
        }
        let combined = StagedPuts {
            rows: &self.rows,
            above: Some(above),
        };
        self.view
            .probe_search_index_scan_over(&combined, table, prefix)
    }
    fn probe_search_index_scan_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        if !is_search_index_table(table) {
            return true;
        }
        let staged = StagedPuts {
            rows: &self.rows,
            above: None,
        };
        if let Some(whole) = self
            .view
            .probe_search_index_scan_in_time_over(&staged, table, prefix, each)
        {
            return whole;
        }
        for (at, (_, row)) in self
            .probe_search_index_scan(table, prefix)
            .into_iter()
            .enumerate()
        {
            if at.is_multiple_of(ROWS_A_LOOK) && self.past_deadline() {
                return false;
            }
            each(row);
        }
        true
    }
    fn probe_search_index_scan_in_time_over(
        &self,
        above: &dyn StagedView,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> Option<bool> {
        if !is_search_index_table(table) {
            return Some(true);
        }
        let combined = StagedPuts {
            rows: &self.rows,
            above: Some(above),
        };
        self.view
            .probe_search_index_scan_in_time_over(&combined, table, prefix, each)
    }
    fn probe_search_index_scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if !is_search_index_table(table) || limit == 0 {
            return Vec::new();
        }
        let staged = StagedPuts {
            rows: &self.rows,
            above: None,
        };
        if let Some(rows) = self
            .view
            .probe_search_index_scan_range_over(&staged, table, from, to, limit)
        {
            return rows;
        }
        let start = RowKey::new(table.clone(), from);
        let staged_in_range: BTreeMap<Vec<u8>, Option<Row>> = self
            .rows
            .range(start..)
            .take_while(|(at, _)| {
                at.table == *table && to.is_none_or(|hi| at.key.as_slice() < hi)
            })
            .map(|(at, row)| (at.key.clone(), row.clone()))
            .collect();
        let mut staged_puts = staged_in_range
            .iter()
            .filter_map(|(k, r)| r.as_ref().map(|row| (k.clone(), row.clone())))
            .peekable();
        let mut out = Vec::new();
        let mut cursor = from.to_vec();
        let mut window = limit;
        while out.len() < limit {
            let take = window.min(ROWS_A_LOOK);
            let rows = self
                .view
                .probe_search_index_scan_range(table, &cursor, to, take);
            let Some((last, _)) = rows.last() else {
                break;
            };
            if last < &cursor {
                break;
            }
            cursor.clone_from(last);
            cursor.push(0);
            let ended = rows.len() < take;
            for (bk, brow) in rows {
                while let Some((sk, _)) = staged_puts.peek() {
                    if sk.as_slice() < bk.as_slice() {
                        out.push(staged_puts.next().unwrap());
                        if out.len() == limit {
                            return out;
                        }
                    } else {
                        break;
                    }
                }
                if staged_in_range.contains_key(&bk) {
                    if staged_puts.peek().is_some_and(|(sk, _)| sk == &bk) {
                        out.push(staged_puts.next().unwrap());
                        if out.len() == limit {
                            return out;
                        }
                    }
                } else {
                    out.push((bk, brow));
                    if out.len() == limit {
                        return out;
                    }
                }
            }
            if ended || to.is_some_and(|hi| cursor.as_slice() >= hi) {
                break;
            }
            window = window.saturating_mul(2);
        }
        for item in staged_puts {
            if out.len() == limit {
                break;
            }
            out.push(item);
        }
        out
    }
    fn probe_search_index_scan_range_over(
        &self,
        above: &dyn StagedView,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !is_search_index_table(table) {
            return Some(Vec::new());
        }
        let combined = StagedPuts {
            rows: &self.rows,
            above: Some(above),
        };
        self.view
            .probe_search_index_scan_range_over(&combined, table, from, to, limit)
    }
}

struct StagedPuts<'a> {
    rows: &'a BTreeMap<RowKey, Option<Row>>,
    above: Option<&'a dyn StagedView>,
}

impl StagedView for StagedPuts<'_> {
    fn staged_get(&self, key: &RowKey) -> Option<StagedEntry> {
        if let Some(above) = self.above
            && let Some(entry) = above.staged_get(key)
        {
            return Some(entry);
        }
        self.rows.get(key).map(|row| match row {
            Some(row) => StagedEntry::Put(row.clone()),
            None => StagedEntry::Delete,
        })
    }
    fn staged_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, StagedEntry)> {
        let mut merged: BTreeMap<Vec<u8>, StagedEntry> = BTreeMap::new();
        let from = RowKey::new(table.clone(), prefix);
        let own = |at: &RowKey| at.table == *table && at.key.starts_with(prefix);
        for (at, row) in self.rows.range(from..).take_while(|(at, _)| own(at)) {
            let entry = match row {
                Some(row) => StagedEntry::Put(row.clone()),
                None => StagedEntry::Delete,
            };
            merged.insert(at.key.clone(), entry);
        }
        if let Some(above) = self.above {
            merged.extend(above.staged_scan(table, prefix));
        }
        merged.into_iter().collect()
    }
}

/// The text of an entity's document at its head: the one text every read of it gives.
pub fn head_text(view: &dyn View, entity: EntityId) -> String {
    Loaded::of(view, entity).head_text_with(view, entity, &[])
}


/// One document's rows read once for a move: its operations (each row scanned and its hash checked once) and the
/// old door's edits and base. Every question a move asks of the document is asked of this, so one edit scans the
/// entity's operation rows once, not once per question.
pub struct Loaded {
    ops: BTreeMap<OpId, DocumentOp>,
    redaction_splits: HashMap<OpId, Vec<u32>>,
    /// The operations of `ops` that are of a text put whole, the edits an entity was born with among them.
    wholes: Wholes,
    /// The text the entity's row names (`EntityBody::text_version`).
    named: Option<OpId>,
    edits: Vec<(OpId, DocumentEdit)>,
    base: Vec<(CharId, Option<char>)>,
    /// The places of the base the operations of `ops` anchor on ([`anchors`]): the hidden ones `base` keeps.
    anchored: BTreeSet<CharId>,
}

impl Loaded {
    /// The document of `entity` as the view gives it. Each edit of the old door stands among the operations as a
    /// LINK of the head's line: no text of its own, caused by its writer's edit before it. So a version names the old door's
    /// edits it was read on, and a read at it folds the base of those edits alone: a pinned version's text never
    /// changes when an edit of the old door arrives after its pin (the second reading of run 2, its HALF line).
    pub fn of(view: &dyn View, entity: EntityId) -> Loaded {
        let doc = scan_document(view, entity, None);
        Loaded::from_scanned(view, entity, doc, None)
    }

    /// The document of `entity` when an operation stands for it (a row [`op_rows`] reads as one, not any row at an
    /// operation's key, and not a link): then the document is the fold, and the old door writes one. `None` (and the
    /// old door's base not read) when not.
    pub fn of_if_ops(view: &dyn View, entity: EntityId) -> Option<Loaded> {
        let doc = scan_document(view, entity, None);
        (!doc.ops.is_empty()).then(|| Loaded::from_scanned(view, entity, doc, None))
    }

    fn from_scanned(
        view: &dyn View,
        entity: EntityId,
        doc: ScannedDocument,
        named_override: Option<Option<OpId>>,
    ) -> Loaded {
        let ScannedDocument { mut ops, redaction_splits, mut wholes, edits, .. } = doc;
        let (edits, links, births) = legacy_edits_from(view, entity, edits);
        wholes.extend(births.into_iter().map(|id| (id, (0, Moment::default()))));
        let named = match named_override {
            Some(named) => named,
            None => crate::read_entity(view, &entity).and_then(|(_, body)| body.text_version?.pin()),
        };
        let (anchored, base) = if edits.is_empty() {
            (BTreeSet::new(), Vec::new())
        } else {
            let anchored = anchors(&ops);
            let base = base_of(&edits, &anchored);
            (anchored, base)
        };
        for (id, before) in links {
            let link = DocumentOp { document: DocumentId::head(entity), cause: Version::of(before), after: None, insert: String::new(), delete: Vec::new(), emptied: 0, opens_fork: false };
            ops.entry(id).or_insert(link);
        }
        Loaded { ops, redaction_splits, wholes, named, edits, base, anchored }
    }

    /// The fold of `set` of `ops` (the loaded operations and any made beside them) on the base of the old door's
    /// edits `set` holds (each a link), with every hidden place an operation of `ops` anchors on: an operation made
    /// on a place the loaded base dropped is placed, never skipped. `kept`: see [`fold_places`].
    fn fold(
        &self,
        ops: &BTreeMap<OpId, DocumentOp>,
        redaction_splits: &HashMap<OpId, Vec<u32>>,
        set: &BTreeSet<OpId>,
        kept: Option<&BTreeSet<OpId>>,
    ) -> Option<Folded> {
        self.fold_need(ops, redaction_splits, set, kept, FoldNeed::ALL)
    }

    fn fold_need(
        &self,
        ops: &BTreeMap<OpId, DocumentOp>,
        redaction_splits: &HashMap<OpId, Vec<u32>>,
        set: &BTreeSet<OpId>,
        kept: Option<&BTreeSet<OpId>>,
        need: FoldNeed,
    ) -> Option<Folded> {
        if self.edits.is_empty() {
            return fold_places_need(&self.base, ops, redaction_splits, set, kept, need);
        }
        let held = || self.edits.iter().filter(|(id, _)| set.contains(id));
        let anchored = anchors(ops);
        // A place of an old-door edit (not of an operation) that the loaded base left out.
        let dropped = |place: &CharId| self.edits.iter().any(|(id, _)| *id == place.op) && !self.base.iter().any(|(p, _)| p == place);
        if held().count() == self.edits.len() && !anchored.difference(&self.anchored).any(dropped) {
            return fold_places_need(&self.base, ops, redaction_splits, set, kept, need);
        }
        fold_places_need(&base_of(held(), &anchored), ops, redaction_splits, set, kept, need)
    }

    /// The number of places of the old door's base: its live characters and the hidden ones an operation names.
    pub fn base_places(&self) -> usize {
        self.base.len()
    }

    /// The text of `document` at `at` (`None`: its line as it stands), as [`read_at`] gives it.
    fn read(
        &self,
        view: &dyn View,
        document: DocumentId,
        at: Option<&Version>,
    ) -> Option<DocumentRead> {
        let (version, waiting) = match at {
            Some(at) => (at.clone(), Vec::new()),
            None => standing(view, &self.ops, &self.wholes, self.named, document)?,
        };
        let set = closure(&self.ops, &version)?;
        let folded = self.fold_need(
            &self.ops,
            &self.redaction_splits,
            &set,
            Some(&BTreeSet::new()),
            FoldNeed::READ,
        )?;
        Some(DocumentRead {
            waiting,
            ..folded.into_read(version)
        })
    }

    /// Text-only variant of [`Loaded::read`]: avoids allocating `places` and `order`.
    fn read_text(
        &self,
        view: &dyn View,
        document: DocumentId,
        at: Option<&Version>,
    ) -> Option<String> {
        let version = match at {
            Some(at) => at.clone(),
            None => standing(view, &self.ops, &self.wholes, self.named, document)?.0,
        };
        let set = closure(&self.ops, &version)?;
        let folded = self.fold_need(
            &self.ops,
            &self.redaction_splits,
            &set,
            Some(&BTreeSet::new()),
            FoldNeed::TEXT,
        )?;
        Some(folded.text)
    }

    /// [`Loaded::read`], and nothing where `at` is no version of `document`'s own line: what a pin of both bodies of a
    /// line reads its text by, so that no version of another line is read as this one's.
    pub(crate) fn read_on_line(
        &self,
        view: &dyn View,
        document: DocumentId,
        at: Option<&Version>,
    ) -> Option<DocumentRead> {
        if let Some(at) = at {
            let line = closure(&self.ops, &line_now(view, &self.ops, document)?)?;
            if !at.heads.iter().all(|head| line.contains(head)) {
                return None;
            }
        }
        self.read(view, document, at)
    }

    /// The text at `at` once `made` is written beside the operations the view gives.
    pub(crate) fn read_written(
        &self,
        made: &[(OpId, OpRow)],
        at: &Version,
    ) -> Option<DocumentRead> {
        let ops = self.with(made);
        let splits = self.with_splits(made);
        let set = closure(&ops, at)?;
        let folded = self.fold_need(
            &ops,
            splits.as_ref(),
            &set,
            Some(&BTreeSet::new()),
            FoldNeed::READ,
        )?;
        Some(folded.into_read(at.clone()))
    }

    /// Every operation whose causes are all here, with the line it was written on.
    pub(crate) fn lines_of_complete(&self) -> BTreeMap<OpId, DocumentId> {
        let whole = complete(&self.ops).into_iter();
        whole.map(|id| (id, line_of(id, &self.ops[&id]))).collect()
    }

    /// The text that the operations `heads` and everything they were made on make by themselves, with the frontier
    /// they stand at: a block's, whose line starts empty, on no edit of the old door. `named`: the operations a
    /// write's cursors name, kept in the fold (see [`fold_places`]). `None` where one of them is not here.
    pub(crate) fn folded_alone(
        &self,
        heads: &Version,
        named: &BTreeSet<OpId>,
    ) -> Option<(Version, Folded)> {
        let set = closure(&self.ops, heads)?;
        let folded = fold_places(&[], &self.ops, &self.redaction_splits, &set, Some(named))?;
        Some((frontier(&self.ops, &set), folded))
    }

    fn with(&self, made: &[(OpId, OpRow)]) -> BTreeMap<OpId, DocumentOp> {
        let mut ops = self.ops.clone();
        ops.extend(made.iter().map(|(id, row)| (*id, row.op.clone())));
        ops
    }

    fn with_splits(&self, made: &[(OpId, OpRow)]) -> std::borrow::Cow<'_, HashMap<OpId, Vec<u32>>> {
        if !made.iter().any(|(id, row)| {
            !row.redaction_splits.is_empty() || self.redaction_splits.contains_key(id)
        })
        {
            return std::borrow::Cow::Borrowed(&self.redaction_splits);
        }
        let mut splits = self.redaction_splits.clone();
        for (id, row) in made {
            if row.redaction_splits.is_empty() {
                splits.remove(id);
            } else {
                splits.insert(*id, row.redaction_splits.clone());
            }
        }
        std::borrow::Cow::Owned(splits)
    }

    /// The version `document` reads at now, judged on the view (see [`standing`]).
    pub fn line_now(&self, view: &dyn View, document: DocumentId) -> Option<Version> {
        standing(view, &self.ops, &self.wholes, self.named, document).map(|(version, _)| version)
    }

    /// [`Loaded::line_now`] once `made` is written: the operations `ops` hold ([`Loaded::with`]).
    fn line_with(&self, view: &dyn View, document: DocumentId, ops: &BTreeMap<OpId, DocumentOp>, made: &[(OpId, OpRow)]) -> Option<Version> {
        let mut wholes = self.wholes.clone();
        wholes.extend(wholes_of(made.iter().map(|(id, row)| (*id, row))));
        standing(view, ops, &wholes, self.named, document).map(|(version, _)| version)
    }

    /// The head's text once `made` is written beside the operations the view gives.
    pub fn head_text_with(&self, view: &dyn View, entity: EntityId, made: &[(OpId, OpRow)]) -> String {
        let nothing = BTreeSet::new();
        if made.is_empty() {
            let head = standing(view, &self.ops, &self.wholes, self.named, DocumentId::head(entity))
                .map(|(version, _)| version);
            let folded = head.and_then(|at| {
                self.fold_need(
                    &self.ops,
                    &self.redaction_splits,
                    &closure(&self.ops, &at)?,
                    Some(&nothing),
                    FoldNeed::TEXT,
                )
            });
            return folded.map(|f| f.text).unwrap_or_default();
        }
        let ops = self.with(made);
        let splits = self.with_splits(made);
        let head = self.line_with(view, DocumentId::head(entity), &ops, made);
        let folded = head.and_then(|at| {
            self.fold_need(
                &ops,
                splits.as_ref(),
                &closure(&ops, &at)?,
                Some(&nothing),
                FoldNeed::TEXT,
            )
        });
        folded.map(|f| f.text).unwrap_or_default()
    }

    /// The version of `document` once `made` is written: its line's operations, the new ones among them. An edit made at
    /// the version of a text that does not stand ([`standing`]) is no part of what the head reads: the version it made.
    /// (`made` may hold operations of another line too: the words of a block.)
    pub fn version_after(&self, view: &dyn View, document: DocumentId, made: &[(OpId, OpRow)]) -> Option<Version> {
        let version = self.line_with(view, document, &self.with(made), made)?;
        let own = made.iter().rfind(|(id, row)| line_of(*id, &row.op) == document);
        let apart = own.map(|(id, _)| *id).filter(|last| !version.heads.contains(last));
        Some(apart.map_or(version, |last| Version::of([last])))
    }

    /// The fold of `at` for a write on the line `document`: refused as missing where `at` is not a version of that
    /// line (every operation of it reached from the line as it stands: an edit of the head at a fork's version would
    /// join the fork without an import's check) or is not here whole.
    pub fn folded_at(&self, view: &dyn View, document: DocumentId, at: &Version) -> Result<Folded, Refusal> {
        self.folded(view, document, at, None)
    }

    /// [`Loaded::folded_at`] for a write of `changes`: an operation hidden whole that no run hangs on and no cursor of
    /// the changes names is left out (see [`fold_places`]), so the write costs what can still show.
    pub fn folded_for(&self, view: &dyn View, document: DocumentId, at: &Version, changes: &[TextChange]) -> Result<Folded, Refusal> {
        let named: BTreeSet<OpId> = changes.iter().flat_map(|c| [c.from.after, c.to.after]).flatten().map(|place| place.op).collect();
        self.folded(view, document, at, Some(&named))
    }

    fn folded(&self, view: &dyn View, document: DocumentId, at: &Version, kept: Option<&BTreeSet<OpId>>) -> Result<Folded, Refusal> {
        let ops = &self.ops;
        let line = closure(ops, &line_now(view, ops, document).ok_or_else(missing)?).ok_or_else(missing)?;
        if !at.heads.iter().all(|head| line.contains(head)) {
            return Err(missing());
        }
        let set = closure(ops, at).ok_or_else(missing)?;
        self.fold(ops, &self.redaction_splits, &set, kept).ok_or_else(missing)
    }

    /// The operation that brings `at` of the line `from` into the line `into`: refused where `from` is another
    /// entity's line, `at` is no version of `from` this view holds whole, or `into` is not open.
    pub fn import_op(&self, view: &dyn View, into: DocumentId, from: DocumentId, at: &Version, cx: &WriteContext) -> Result<(OpId, OpRow), Refusal> {
        if into.entity != from.entity {
            return Err(missing());
        }
        let ops = &self.ops;
        let source_now = line_now(view, ops, from).ok_or_else(missing)?;
        let source_held = closure(ops, &source_now).ok_or_else(missing)?;
        if !at.heads.iter().all(|h| source_held.contains(h)) || closure(ops, at).is_none() {
            return Err(missing());
        }
        let target = self.line_now(view, into).ok_or_else(missing)?;
        let cause = Version::of(target.heads.iter().chain(&at.heads).copied());
        let op = DocumentOp { document: into, cause, after: None, insert: String::new(), delete: Vec::new(), emptied: 0, opens_fork: false };
        let (writer, source, at) = (cx.writer, Source::UserStated, cx.at);
        let row = OpRow {
            op,
            writer,
            source,
            at,
            whole: None,
            redaction_splits: Vec::new(),
        };
        Ok((op_id(&row), row))
    }

    /// The old door's splice as operations at the head: `edit`'s offset and length, read on the head as it stands.
    /// `whole`: the splice puts the text whole, and its operations say so.
    pub fn ops_for_splice(&self, view: &dyn View, edit: &DocumentEdit, cx: &WriteContext, whole: bool) -> Result<Vec<(OpId, OpRow)>, Refusal> {
        let head = DocumentId::head(edit.entity);
        let at = self.line_now(view, head).ok_or_else(no_such_row)?;
        let folded = self.folded(view, head, &at, Some(&BTreeSet::new()))?;
        let read = DocumentRead { text: folded.text.clone(), version: at.clone(), places: folded.places.clone(), skipped: folded.skipped.clone(), waiting: Vec::new() };
        let change = TextChange { from: read.cursor(edit.offset), to: read.cursor(edit.offset.saturating_add(edit.remove)), insert: edit.insert.clone() };
        ops_made(head, &at, &folded, &[change], cx, edit.source, whole)
    }
}

/// The position of a cursor among every character of a fold, deleted ones included: the index just after its
/// character (`None`: the start). `None` when its character is not one of the fold's.
fn position(folded: &Folded, cursor: &TextCursor) -> Option<usize> {
    match cursor.after {
        None => Some(0),
        Some(at) => folded.order.iter().position(|(p, _)| *p == at).map(|i| i + 1),
    }
}

/// Need G37 (the lead's line DOCED-CURSOR): the offset, in the text of `document` at `at` (`None`: its line as it
/// stands), where `cursor` stands: just after its character, or, where that character was deleted, where it stood among
/// the characters that remain. `None` where the version is missing or the character is none of the version's (of a
/// later operation, or an old-door character an old-door edit took out, whose place is not kept).
pub fn cursor_offset(view: &dyn View, document: DocumentId, at: Option<&Version>, cursor: &TextCursor) -> Option<usize> {
    entity_of(view, document)?;
    let loaded = Loaded::of(view, document.entity);
    let version = match at {
        Some(at) => at.clone(),
        None => loaded.line_now(view, document)?,
    };
    let folded = loaded.fold(
        &loaded.ops,
        &loaded.redaction_splits,
        &closure(&loaded.ops, &version)?,
        None,
    )?;
    let stands = position(&folded, cursor)?;
    Some(folded.order[..stands].iter().filter(|(_, shown)| *shown).count())
}

/// The refusal of a version, a cursor or a document the reader is not given (`memory.not_shown`, as
/// `MemoryCalls::edit` names it).
pub(crate) fn missing() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "no such version of this document is given to this reader")
}

/// The operations that make `changes`, each made at the read `folded` of `at`: one per change, each caused by the
/// one before (the first by `at`), so the changes land in order as one edit.
pub fn ops_for(document: DocumentId, at: &Version, folded: &Folded, changes: &[TextChange], cx: &WriteContext, source: Source) -> Result<Vec<(OpId, OpRow)>, Refusal> {
    ops_made(document, at, folded, changes, cx, source, false)
}

/// [`ops_for`], where with `whole` the operations of a change say that they put the text whole ([`OperationRow::whole`]).
fn ops_made(document: DocumentId, at: &Version, folded: &Folded, changes: &[TextChange], cx: &WriteContext, source: Source, whole: bool) -> Result<Vec<(OpId, OpRow)>, Refusal> {
    let mut made = Vec::new();
    let mut cause = at.clone();
    for change in changes {
        let from = position(folded, &change.from).ok_or_else(missing)?;
        let to = position(folded, &change.to).ok_or_else(missing)?.max(from);
        let mut delete: Vec<CharSpan> = Vec::new();
        for (place, shown) in &folded.order[from..to] {
            if !shown {
                continue;
            }
            match delete.last_mut() {
                Some(span) if span.op == place.op && span.to == place.index => span.to += 1,
                _ => delete.push(CharSpan { op: place.op, from: place.index, to: place.index + 1 }),
            }
        }
        // An insert longer than one operation holds goes as a chain: each piece just after the last of the one before.
        let text: Vec<char> = change.insert.chars().collect();
        let mut pieces: Vec<String> = text.chunks(MOST_CHARS_OF_ONE_OP as usize).map(|piece| piece.iter().collect()).collect();
        if pieces.is_empty() {
            pieces.push(String::new());
        }
        let (mut after, mut delete) = (change.from.after, Some(delete));
        let mut left = pieces.len() as u64;
        for insert in pieces {
            left -= 1;
            let last = (insert.chars().count() as u32).checked_sub(1);
            let op = DocumentOp { document, cause: cause.clone(), after, insert, delete: delete.take().unwrap_or_default(), emptied: 0, opens_fork: false };
            let whole = whole.then_some(left);
            let row = OpRow {
                op,
                writer: cx.writer,
                source,
                at: cx.at,
                whole,
                redaction_splits: Vec::new(),
            };
            let id = op_id(&row);
            cause = Version::of([id]);
            after = last.map(|index| CharId { op: id, index });
            made.push((id, row));
        }
    }
    Ok(made)
}

/// The operation that opens a fork of `document` at `at`, and the fork's id.
pub fn fork_op(document: DocumentId, at: &Version, cx: &WriteContext) -> (DocumentId, OpId, OpRow) {
    let op = DocumentOp { document, cause: at.clone(), after: None, insert: String::new(), delete: Vec::new(), emptied: 0, opens_fork: true };
    let row = OpRow {
        op,
        writer: cx.writer,
        source: Source::UserStated,
        at: cx.at,
        whole: None,
        redaction_splits: Vec::new(),
    };
    let id = op_id(&row);
    (DocumentId { entity: document.entity, fork: Some(id) }, id, row)
}

/// The stored rows the operations `ops` of `entity`'s document stand in, whatever line they are of: an operation's
/// under its own key, an edit of the old door under that edit's. What a copy of their words names as its sources.
pub(crate) fn rows_of_ops(
    view: &dyn View,
    entity: EntityId,
    ops: &BTreeSet<OpId>,
) -> BTreeSet<RowKey> {
    let keys = edit_keys(view, entity).into_iter();
    let edits: BTreeMap<OpId, Vec<u8>> = keys.map(|key| (link_id(&key), key)).collect();
    let row_of = |op: &OpId| match edits.get(op) {
        Some(edit) => RowKey::new(TABLE_DOCUMENT, edit.clone()),
        None => op_key(entity, *op),
    };
    ops.iter().map(row_of).collect()
}

/// The entity of a document, read as the view gives it.
pub fn entity_of(view: &dyn View, document: DocumentId) -> Option<(Row, EntityBody)> {
    crate::read_entity(view, &document.entity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};
    use core_rows::memory::{NewEntity, Writer, WriterClass};
    use core_rows::scope::{Axis, Place, ScopeValue, Sight, Window, level};
    use core_rows::store::{Batch, Change, DocumentForm, KindDecl, Shape, Stamp};
    use core_store::Store;

    const TEST_PURPOSE: Purpose = Purpose::new("memory.test.written_narrowed_hold");

    fn test_id(label: &str) -> Id {
        Id::of(TEST_PURPOSE, &[label.as_bytes()])
    }

    struct MissingRejectingView<'a> {
        inner: &'a dyn View,
        denied: BTreeSet<EntityId>,
    }

    impl View for MissingRejectingView<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.inner.get(key)
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.inner.scan(table, prefix)
        }
        fn seq(&self) -> u64 {
            self.inner.seq()
        }
        fn document_admitted(&self, entity: EntityId) -> bool {
            if self.denied.contains(&entity) {
                return false;
            }
            self.inner.get(&crate::entity_key(entity)).is_some()
        }
    }

    struct OverlayAwarePlaceView<'a> {
        inner: &'a dyn View,
        excluded: Place,
    }

    impl View for OverlayAwarePlaceView<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.inner.get(key)
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.inner.scan(table, prefix)
        }
        fn seq(&self) -> u64 {
            self.inner.seq()
        }
        fn document_admitted(&self, entity: EntityId) -> bool {
            self.inner
                .get(&crate::entity_key(entity))
                .is_some_and(|row| !row.place.is_inside(&self.excluded))
        }
        fn document_admitted_over(
            &self,
            staged: &dyn StagedView,
            entity: EntityId,
        ) -> Option<bool> {
            let ekey = crate::entity_key(entity);
            let erow = match staged.staged_get(&ekey) {
                Some(StagedEntry::Put(row)) => Some(row),
                Some(StagedEntry::Delete) => None,
                None => self.inner.get(&ekey),
            };
            Some(erow.is_some_and(|row| !row.place.is_inside(&self.excluded)))
        }
    }

    #[test]
    fn narrowed_hold_written_staged_new_entity_document_reads_under_narrowed_view() {
        let w_a = Place::whole_world(test_id("world-a"));
        let proj_a = Place { project: Axis::One(test_id("proj-a")), ..w_a };
        let proj_b = Place { project: Axis::One(test_id("proj-b")), ..w_a };
        let kind = KindDecl::new(
            Name::new("notes.page"),
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity { document: Some(DocumentForm::Text) },
        );
        let cx = WriteContext {
            writer: Writer { id: test_id("owner"), class: WriterClass::Human },
            at: Moment(10),
        };
        let stamp = Stamp {
            who: test_id("owner"),
            when: Moment(10),
            basis: test_id("receipt"),
            machine: test_id("machine"),
        };
        let scope = ScopeValue {
            reader: test_id("bob"),
            at: Moment(100),
            sights: vec![Sight {
                place: w_a,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };

        let (store, mut write) = Store::open_in_memory();
        let (e_denied, b_denied) = crate::put_entity_with_document(
            &store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"existing-denied".to_vec(),
                place: proj_a,
                label: "denied".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("existing hidden".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("existing denied entity");
        write
            .apply(Change::from_batch(b_denied, &stamp))
            .expect("existing denied entity lands");
        let snap = store.snapshot();

        // Newly staged entity at admitted Project A.
        let (e_new, b_new) = crate::put_entity_with_document(
            &snap,
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"staged-new".to_vec(),
                place: proj_a,
                label: "new".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("staged written body".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("staged new entity");

        let view = MissingRejectingView {
            inner: &snap,
            denied: BTreeSet::from([e_denied]),
        };
        assert!(!view.document_admitted(e_new));
        let written_new = Written::over(&view, &b_new, e_new);
        assert!(written_new.document_admitted(e_new));
        assert_eq!(
            crate::read_document(&written_new, &scope, e_new).as_deref(),
            Some("staged written body")
        );
        assert_eq!(
            crate::read_document_at(&written_new, &scope, DocumentId::head(e_new), None)
                .map(|d| d.text)
                .as_deref(),
            Some("staged written body")
        );

        // Existing denied entity remains denied both untouched and with a staged edit.
        let empty = Batch::new();
        let written_denied = Written::over(&view, &empty, e_denied);
        assert!(!written_denied.document_admitted(e_denied));
        assert_eq!(crate::read_document(&written_denied, &scope, e_denied), None);
        assert_eq!(
            crate::read_document_at(&written_denied, &scope, DocumentId::head(e_denied), None),
            None
        );

        let b_edit = crate::edit_document(
            &snap,
            &kind,
            &cx,
            e_denied,
            crate::DocumentChange {
                offset: 0,
                remove: 0,
                insert: "extra ".into(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit on denied entity");
        let written_denied_edit = Written::over(&view, &b_edit, e_denied);
        assert!(!written_denied_edit.document_admitted(e_denied));
        assert_eq!(crate::read_document(&written_denied_edit, &scope, e_denied), None);

        // Overlay-aware view rejects a newly staged entity placed in an excluded sub-place.
        let (e_excl, b_excl) = crate::put_entity_with_document(
            &snap,
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"staged-excl".to_vec(),
                place: proj_b,
                label: "excl".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("secret staged".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("staged excl entity");
        let aware = OverlayAwarePlaceView { inner: &snap, excluded: proj_b };
        let written_ok = Written::over(&aware, &b_new, e_new);
        assert!(written_ok.document_admitted(e_new));
        assert_eq!(
            crate::read_document(&written_ok, &scope, e_new).as_deref(),
            Some("staged written body")
        );
        let written_excl = Written::over(&aware, &b_excl, e_excl);
        assert!(!written_excl.document_admitted(e_excl));
        assert_eq!(crate::read_document(&written_excl, &scope, e_excl), None);
    }

    #[test]
    fn written_tombstone_delete_does_not_resurrect_from_base_or_inner() {
        let w_a = Place::whole_world(test_id("tomb-world-a"));
        let proj_a = Place {
            project: Axis::One(test_id("tomb-proj-a")),
            ..w_a
        };
        let proj_b = Place {
            project: Axis::One(test_id("tomb-proj-b")),
            ..w_a
        };
        let kind = KindDecl::new(
            Name::new("notes.page"),
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        let cx = WriteContext {
            writer: Writer {
                id: test_id("owner"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let stamp = Stamp {
            who: test_id("owner"),
            when: Moment(10),
            basis: test_id("receipt"),
            machine: test_id("machine"),
        };

        let (store, mut write) = Store::open_in_memory();
        let (e_base, b_base) = crate::put_entity_with_document(
            &store.snapshot(),
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-base".to_vec(),
                place: proj_a,
                label: "base".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("base doc".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("base entity");
        write
            .apply(Change::from_batch(b_base, &stamp))
            .expect("base entity lands");
        let snap = store.snapshot();
        let aware = OverlayAwarePlaceView {
            inner: &snap,
            excluded: proj_b,
        };

        let ekey = crate::entity_key(e_base);
        let del_batch = Batch::new().delete(ekey.clone());
        let deleted = Written::over(&aware, &del_batch, e_base);
        assert!(deleted.get(&ekey).is_none());
        assert!(!deleted.document_admitted(e_base));

        // Nested Written: inner puts a new entity, outer deletes it -> denied.
        let (e_new, b_new) = crate::put_entity_with_document(
            &snap,
            &|_: &RowKey| true,
            &kind,
            &cx,
            NewEntity {
                origin: b"tomb-nested".to_vec(),
                place: proj_a,
                label: "nested".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                document: Some("nested doc".into()),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("new entity");
        let inner = Written::over(&aware, &b_new, e_new);
        assert!(inner.document_admitted(e_new));
        let outer_del = Written::over(
            &inner,
            &Batch::new().delete(crate::entity_key(e_new)),
            e_new,
        );
        assert!(!outer_del.document_admitted(e_new));

        // Nested Written: inner deletes base entity, outer re-puts it at excluded place -> denied.
        let mut repl_row = snap.get(&ekey).expect("base row");
        repl_row.place = proj_b;
        let outer_put = Written::over(
            &deleted,
            &Batch::new().put(core_rows::store::Draft::new(
                ekey,
                repl_row.kind,
                repl_row.place,
                repl_row.body,
            )),
            e_base,
        );
        assert!(!outer_put.document_admitted(e_base));
    }

    #[test]
    fn search_served_hold_meso_nested_written_put_over_delete_on_snapshot() {
        let (store, mut write) = Store::open_in_memory();
        let w = Place::whole_world(test_id("meso-written-world"));
        let stamp = core_rows::store::Stamp {
            who: test_id("alice"),
            when: Moment(10),
            basis: test_id("meso-written-basis"),
            machine: test_id("meso-written-machine"),
        };
        let mut kind = KindDecl::new(
            crate::shapes::KIND_RECORD,
            core_rows::memory::TABLE_RECORD,
            core_rows::store::Shape::Record,
        );
        kind.indexed.words = true;
        let cx = WriteContext {
            writer: Writer {
                id: test_id("alice"),
                class: WriterClass::Human,
            },
            at: Moment(10),
        };
        let (rid, batch) = crate::put_record(
            &store.snapshot(),
            &kind,
            &cx,
            crate::NewRecord {
                place: w,
                text: "onyx nested written put over delete".into(),
                fields: BTreeMap::new(),
                source: Source::Observed,
                level: level::PUBLIC,
                written_from: Vec::new(),
                origin: b"meso-written-origin".to_vec(),
                occurred: None,
            },
        )
        .expect("put_record succeeds");
        let rk = crate::record_key(rid);
        write
            .apply(Change::from_batch(batch, &stamp))
            .expect("base record lands");

        let snap = store.snapshot();
        let base_row = snap.get(&rk).expect("base row");

        // Inner Written stages Delete(rk) over bare Snapshot.
        let inner = Written::stamped(
            &snap,
            &Batch::new().delete(rk.clone()),
            test_id("alice"),
            Moment(11),
        );
        assert_eq!(inner.row_admitted_for_all_holders(&rk), Some(false));

        // Outer Written stages Put(rk) over inner Delete(rk).
        let outer = Written::stamped(
            &inner,
            &Batch::new().put(core_rows::store::Draft::new(
                rk.clone(),
                base_row.kind,
                base_row.place,
                base_row.body,
            )),
            test_id("alice"),
            Moment(12),
        );
        assert_ne!(
            outer.row_admitted_for_all_holders(&rk),
            Some(false),
            "outer Written Put over inner Delete on bare Snapshot must not shadow with Some(false)"
        );
        assert_eq!(outer.row_admitted_for_all_holders(&rk), None);

        // 3-deep nested Written untouched at top layer still sees outer Put.
        let outer_top = Written::stamped(&outer, &Batch::new(), test_id("alice"), Moment(13));
        assert_eq!(outer_top.row_admitted_for_all_holders(&rk), None);

        let scope = core_rows::scope::ScopeValue {
            reader: test_id("alice"),
            at: Moment(20),
            sights: vec![core_rows::scope::Sight {
                place: w,
                window: core_rows::scope::Window::ALWAYS,
                floor: level::PUBLIC,
            }],
        };
        assert!(
            crate::read_row(&outer, &scope, &rk).is_some(),
            "read_row sees live re-put row through nested Written"
        );
        assert!(
            crate::read_row(&outer_top, &scope, &rk).is_some(),
            "read_row sees live re-put row through 3-deep nested Written"
        );
        assert_eq!(
            outer.probe_search_index_get(&rk),
            None,
            "Written::probe_search_index_get must fail closed on content table"
        );
    }
}

