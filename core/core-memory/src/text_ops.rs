//! Need G37: the text operations of a document, and the ONE fold that makes their text.
//!
//! An operation ([`DocumentOp`]) is a row of `memory.document` under its entity's id and its own id; its id is a
//! hash of its content, its cause, its writer and its moment ([`op_id`]), and a row whose id does not match is
//! read as no operation. The edits written before operations (`crate::shapes::DocumentEdit`, offset splices) are
//! the base every line starts from: their characters get places of their own ([`legacy_base`]), and once an
//! entity holds an operation the old door's splice is written as an operation at the head (`crate::moves`), so
//! the document has one head and one writer of it. [`fold`] is a pure function of a set of operations closed
//! under cause, so two machines that hold the same rows read the same text, whatever order the rows came in.

use crate::moves::{document_edits, no_such_row};
use crate::shapes::{DocumentEdit, Source, TABLE_DOCUMENT, WriteContext, Writer, entity_key};
use crate::stored::Body;
use crate::words;
use crate::{EntityBody, EntityId};
use crate::keys::ID_LEN;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::document::{CharId, CharSpan, Cursor, DocumentId, DocumentOp, DocumentRead, OpId, TextChange, Version};
use core_rows::scope::Moment;
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The kind of an operation's row, in `memory.document` beside the edits of the old door.
pub const KIND_DOCUMENT_OP: Name = Name::new("memory.document_op");

/// The stored body of an operation's row: the operation, who wrote it, where its words came from, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpRow {
    pub op: DocumentOp,
    pub writer: Writer,
    pub source: Source,
    pub at: Moment,
}

/// The id of an operation: a hash of its line, cause, place, text and deletes, its writer and its moment.
pub fn op_id(row: &OpRow) -> OpId {
    let o = &row.op;
    let content = crate::stored::bytes(&(&o.document, &o.cause, &o.after, &o.insert, &o.delete, o.opens_fork));
    OpId::of(&[&content, &row.writer.id.to_stored(), &row.at.0.to_be_bytes()])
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

/// Every operation row of an entity the view gives, by id. A row whose body does not read as an operation, or
/// whose id is not the hash of its content, is left out: a version that names it is missing. An emptied
/// operation (no words, its length kept) can no longer prove its id, so it is taken only under a mark that
/// keeps its key out (an erase or a delete): no row of another machine's making hides words or deletes by it.
pub fn op_rows(view: &dyn View, entity: EntityId) -> BTreeMap<OpId, (RowKey, Row, OpRow)> {
    let mut ops = BTreeMap::new();
    for (k, row) in view.scan(&TABLE_DOCUMENT, &entity.0.to_stored()) {
        let key = RowKey::new(TABLE_DOCUMENT, k);
        let Some((of, id)) = op_of_key(&key) else { continue };
        let Some(body) = row.body::<OpRow>() else { continue };
        let bound = if body.op.emptied > 0 {
            body.op.insert.is_empty() && crate::marks::mark_of(view, &key).is_some_and(|mark| mark.keeps_out())
        } else {
            op_id(&body) == id
        };
        if of == entity && body.op.document.entity == entity && bound {
            ops.insert(id, (key, row, body));
        }
    }
    ops
}

/// The ops of an entity, by id, as the fold takes them.
fn ops_of(view: &dyn View, entity: EntityId) -> BTreeMap<OpId, DocumentOp> {
    op_rows(view, entity).into_iter().map(|(id, (_, _, row))| (id, row.op)).collect()
}

/// True when an operation stands for the entity: then the document is the fold, and the old door writes one.
pub fn has_ops(view: &dyn View, entity: EntityId) -> bool {
    view.scan(&TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().any(|(k, _)| op_of_key(&RowKey::new(TABLE_DOCUMENT, k)).is_some())
}

/// The characters of the edits of the old door, folded in their order, each with a place of its own: the
/// operation id of an edit is a hash of its key, and a character's index is its index in that edit's text.
pub fn legacy_base(view: &dyn View, entity: EntityId) -> Vec<(CharId, char)> {
    let mut seq: Vec<(CharId, char)> = Vec::new();
    for (key, _, edit) in document_edits(view, entity) {
        let op = OpId::of(&[b"legacy", &key.key]);
        let start = edit.offset.min(seq.len());
        let end = start.saturating_add(edit.remove).min(seq.len());
        let new = edit.insert.chars().enumerate().map(|(i, c)| (CharId { op, index: i as u32 }, c));
        seq.splice(start..end, new);
    }
    seq
}

/// Which line an operation is of: the fork it opens, or the line it was written on.
fn line_of(id: OpId, op: &DocumentOp) -> DocumentId {
    if op.opens_fork { DocumentId { entity: op.document.entity, fork: Some(id) } } else { op.document }
}

/// The operations a version holds: its frontier and every operation their causes reach. `None` when one of them
/// is not among `ops` (erased, not shown, or of another entity): the version is missing, never read in part.
pub fn closure(ops: &BTreeMap<OpId, DocumentOp>, version: &Version) -> Option<BTreeSet<OpId>> {
    let mut held = BTreeSet::new();
    let mut todo: Vec<OpId> = version.heads.clone();
    while let Some(id) = todo.pop() {
        if held.insert(id) {
            todo.extend(ops.get(&id)?.cause.heads.iter().copied());
        }
    }
    Some(held)
}

/// The frontier of a set of operations: those no other of the set names as its cause.
fn frontier(ops: &BTreeMap<OpId, DocumentOp>, set: &BTreeSet<OpId>) -> Version {
    let named: BTreeSet<OpId> = set.iter().flat_map(|id| ops[id].cause.heads.iter().copied()).collect();
    Version::of(set.iter().copied().filter(|id| !named.contains(id)))
}

/// The version a line stands at now: its operations and what they reach. `None` for a fork no operation opened.
pub fn line_version(ops: &BTreeMap<OpId, DocumentOp>, document: DocumentId) -> Option<Version> {
    if let Some(fork) = document.fork {
        ops.get(&fork).filter(|op| op.opens_fork && op.document.entity == document.entity)?;
    }
    let own: BTreeSet<OpId> = ops.iter().filter(|(id, op)| line_of(**id, op) == document).map(|(id, _)| *id).collect();
    let all = closure(ops, &Version::of(own))?;
    Some(frontier(ops, &all))
}

/// A document folded: its text, the place of each character shown, and every character in order with whether
/// it shows (a deleted one stands where it stood, so a cursor on it still has a place).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folded {
    pub text: String,
    pub places: Vec<CharId>,
    pub order: Vec<(CharId, bool)>,
}

/// The causal depth of each operation: one more than the deepest of its causes. `None` for a ring or a cause that
/// is not among `ops`.
fn depths(ops: &BTreeMap<OpId, &DocumentOp>) -> Option<BTreeMap<OpId, u64>> {
    let mut depth: BTreeMap<OpId, u64> = BTreeMap::new();
    let mut open: BTreeSet<OpId> = BTreeSet::new();
    for start in ops.keys() {
        let mut stack = vec![(*start, false)];
        while let Some((id, expanded)) = stack.pop() {
            let op = ops.get(&id)?;
            if expanded {
                let d = 1 + op.cause.heads.iter().map(|c| depth[c]).max().unwrap_or(0);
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
            for cause in &op.cause.heads {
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

/// THE fold of a text document: the base characters of the old door, then every operation of `set`, which must be
/// closed under cause (see [`closure`]). A run of inserted characters goes just after its anchor, before every run
/// anchored there by a shallower operation, and two runs of one depth go in the order of their ids, highest first:
/// so the text is the same whatever order the operations came in. `None` when an operation's anchor is not a
/// character of the fold (it cannot be placed), or the set is not closed.
pub fn fold(base: &[(CharId, char)], ops: &BTreeMap<OpId, DocumentOp>, set: &BTreeSet<OpId>) -> Option<Folded> {
    let chosen: BTreeMap<OpId, &DocumentOp> = set.iter().map(|id| ops.get(id).map(|op| (*id, op))).collect::<Option<_>>()?;
    let depth = depths(&chosen)?;
    // Each character: its anchor's place, its own (depth, op) priority, and its char when shown.
    let mut chars: BTreeMap<CharId, Option<char>> = BTreeMap::new();
    let mut children: BTreeMap<Option<CharId>, Vec<(u64, OpId, CharId)>> = BTreeMap::new();
    let mut previous = None;
    for (place, c) in base {
        chars.insert(*place, Some(*c));
        children.entry(previous).or_default().push((0, place.op, *place));
        previous = Some(*place);
    }
    for (id, op) in &chosen {
        let len = if op.emptied > 0 { op.emptied } else { op.insert.chars().count() as u32 };
        let mut anchor = op.after;
        let mut text = op.insert.chars();
        for index in 0..len {
            let place = CharId { op: *id, index };
            chars.insert(place, if op.emptied > 0 { None } else { text.next() });
            children.entry(anchor).or_default().push((depth[id], *id, place));
            anchor = Some(place);
        }
    }
    for op in chosen.values() {
        if let Some(after) = op.after {
            if !chars.contains_key(&after) {
                return None;
            }
        }
        for span in &op.delete {
            for index in span.from..span.to {
                chars.entry(CharId { op: span.op, index }).and_modify(|c| *c = None);
            }
        }
    }
    let mut folded = Folded::default();
    let mut stack: Vec<CharId> = Vec::new();
    let push = |stack: &mut Vec<CharId>, at: Option<CharId>| {
        if let Some(kids) = children.get(&at) {
            let mut kids = kids.clone();
            kids.sort();
            stack.extend(kids.into_iter().map(|(_, _, place)| place));
        }
    };
    push(&mut stack, None);
    while let Some(place) = stack.pop() {
        let shown = chars[&place];
        folded.order.push((place, shown.is_some()));
        if let Some(c) = shown {
            folded.text.push(c);
            folded.places.push(place);
        }
        push(&mut stack, Some(place));
    }
    Some(folded)
}

/// The text and the places of `document` at `at` (`None`: its line as it stands), through the view as given:
/// whether the reader is given the document whole is the caller's to judge first (`crate::read`). `None` where no
/// entity reads at its key (an erased path is missing, never an empty text).
pub fn read_at(view: &dyn View, document: DocumentId, at: Option<&Version>) -> Option<DocumentRead> {
    entity_of(view, document)?;
    let ops = ops_of(view, document.entity);
    let version = match at {
        Some(at) => at.clone(),
        None => line_version(&ops, document)?,
    };
    let set = closure(&ops, &version)?;
    let folded = fold(&legacy_base(view, document.entity), &ops, &set)?;
    Some(DocumentRead { text: folded.text, version, places: folded.places })
}

/// The text of an entity's document at its head: the one text every read of it gives.
pub fn head_text(view: &dyn View, entity: EntityId) -> String {
    head_text_with(view, entity, &[])
}

/// The head's text once `made` is written beside the operations the view gives.
pub fn head_text_with(view: &dyn View, entity: EntityId, made: &[(OpId, OpRow)]) -> String {
    let mut ops = ops_of(view, entity);
    ops.extend(made.iter().map(|(id, row)| (*id, row.op.clone())));
    let folded = line_version(&ops, DocumentId::head(entity)).and_then(|at| fold(&legacy_base(view, entity), &ops, &closure(&ops, &at)?));
    folded.map(|f| f.text).unwrap_or_default()
}

/// The position of a cursor among every character of a fold, deleted ones included: the index just after its
/// character (`None`: the start). `None` when its character is not one of the fold's.
fn position(folded: &Folded, cursor: &Cursor) -> Option<usize> {
    match cursor.after {
        None => Some(0),
        Some(at) => folded.order.iter().position(|(p, _)| *p == at).map(|i| i + 1),
    }
}

fn missing() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "no such version of this document is given to this reader")
}

/// The operations that make `changes`, each made at the read `folded` of `at`: one per change, each caused by the
/// one before (the first by `at`), so the changes land in order as one edit.
pub fn ops_for(document: DocumentId, at: &Version, folded: &Folded, changes: &[TextChange], cx: &WriteContext, source: Source) -> Result<Vec<(OpId, OpRow)>, Refusal> {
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
        let op = DocumentOp { document, cause: cause.clone(), after: change.from.after, insert: change.insert.clone(), delete, emptied: 0, opens_fork: false };
        let row = OpRow { op, writer: cx.writer, source, at: cx.at };
        let id = op_id(&row);
        cause = Version::of([id]);
        made.push((id, row));
    }
    Ok(made)
}

/// The operation that opens a fork of `document` at `at`, and the fork's id.
pub fn fork_op(document: DocumentId, at: &Version, cx: &WriteContext) -> (DocumentId, OpId, OpRow) {
    let op = DocumentOp { document, cause: at.clone(), after: None, insert: String::new(), delete: Vec::new(), emptied: 0, opens_fork: true };
    let row = OpRow { op, writer: cx.writer, source: Source::UserStated, at: cx.at };
    let id = op_id(&row);
    (DocumentId { entity: document.entity, fork: Some(id) }, id, row)
}

/// The operation that brings `at` of the line `from` into the line `into`: refused where `from` is another
/// entity's line, `at` is no version of `from` this view holds whole, or `into` is not open.
pub fn import_op(view: &dyn View, into: DocumentId, from: DocumentId, at: &Version, cx: &WriteContext) -> Result<(OpId, OpRow), Refusal> {
    if into.entity != from.entity {
        return Err(missing());
    }
    let ops = ops_of(view, into.entity);
    let source_now = line_version(&ops, from).ok_or_else(missing)?;
    let source_held = closure(&ops, &source_now).ok_or_else(missing)?;
    if !at.heads.iter().all(|h| source_held.contains(h)) || closure(&ops, at).is_none() {
        return Err(missing());
    }
    let target = line_version(&ops, into).ok_or_else(missing)?;
    let cause = Version::of(target.heads.iter().chain(&at.heads).copied());
    let op = DocumentOp { document: into, cause, after: None, insert: String::new(), delete: Vec::new(), emptied: 0, opens_fork: false };
    let row = OpRow { op, writer: cx.writer, source: Source::UserStated, at: cx.at };
    Ok((op_id(&row), row))
}

/// The version of `document` once `made` is written: its line's operations, the new ones among them.
pub fn version_after(view: &dyn View, document: DocumentId, made: &[(OpId, OpRow)]) -> Option<Version> {
    let mut ops = ops_of(view, document.entity);
    ops.extend(made.iter().map(|(id, row)| (*id, row.op.clone())));
    line_version(&ops, document)
}

/// The fold of `at` for a write on the line `document`: refused as missing where `at` is not a version of that line
/// (every operation of it reached from the line as it stands: an edit of the head at a fork's version would join the
/// fork without an import's check) or is not here whole.
pub fn folded_at(view: &dyn View, document: DocumentId, at: &Version) -> Result<Folded, Refusal> {
    let ops = ops_of(view, document.entity);
    let line = closure(&ops, &line_version(&ops, document).ok_or_else(missing)?).ok_or_else(missing)?;
    if !at.heads.iter().all(|head| line.contains(head)) {
        return Err(missing());
    }
    let set = closure(&ops, at).ok_or_else(missing)?;
    fold(&legacy_base(view, document.entity), &ops, &set).ok_or_else(missing)
}

/// The old door's splice as operations at the head: `edit`'s offset and length, read on the head as it stands.
pub fn ops_for_splice(view: &dyn View, edit: &DocumentEdit, cx: &WriteContext) -> Result<Vec<(OpId, OpRow)>, Refusal> {
    let head = DocumentId::head(edit.entity);
    let ops = ops_of(view, edit.entity);
    let at = line_version(&ops, head).ok_or_else(no_such_row)?;
    let folded = folded_at(view, head, &at)?;
    let read = DocumentRead { text: folded.text.clone(), version: at.clone(), places: folded.places.clone() };
    let change = TextChange { from: read.cursor(edit.offset), to: read.cursor(edit.offset.saturating_add(edit.remove)), insert: edit.insert.clone() };
    ops_for(head, &at, &folded, &[change], cx, edit.source)
}

/// The entity of a document, read as the view gives it.
pub fn entity_of(view: &dyn View, document: DocumentId) -> Option<(Row, EntityBody)> {
    let row = view.get(&entity_key(document.entity))?;
    let body = row.body::<EntityBody>()?;
    Some((row, body))
}
