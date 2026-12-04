//! Need G48: the declared layout of a document (`core_rows::layout`), and the ONE fold that makes its containers.
//!
//! A layout operation ([`LayoutOp`]) is a row of `memory.document` beside the text operations (no second document
//! store), under its entity's id, its own id and the part `/layout` ([`layout_op_key`]); its id is a hash of its whole
//! row ([`layout_op_id`]), and a row whose id does not match is no operation. Every row is read under the kind's ONE
//! layout: a row that does not read as a layout operation (a layout this build does not know) or that was written
//! under another layout REFUSES the read ([`crate::words::LAYOUT_MISMATCH`]), never reads as a weaker form. The fold
//! ([`fold`]) applies a set of operations closed under cause in causal order, two of one depth in the order of their
//! ids, so two machines that hold the same rows read the same document whatever order the rows came in; Replica
//! carries the rows as it carries every row. A cell's value is replaced whole; nothing here merges text inside a cell,
//! and nothing made from other values (a formula's result) is stored (need G127: made again on each machine).
//!
//! The layout of a fork is not built yet: a layout operation is of the head's line only.

use crate::belief::source_fits_writer;
use crate::keys::ID_LEN;
use crate::lineage::lineage_for;
use crate::shapes::{Source, TABLE_DOCUMENT, WriteContext, Writer};
use crate::stored::Body;
use crate::text_ops::{Caused, closure, complete, depths, frontier};
use crate::words::{LAYOUT_MISMATCH, LAYOUT_NOT_DECLARED};
use crate::EntityId;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::document::{CharId, CharSpan, DocumentId, DocumentRead, OpId, Version};
use core_rows::layout::{CellValue, ChildPlace, ContainerId, ContainerRead, DocumentLayout, LayoutChange, LayoutOp, LayoutRead, MarkRun};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Expected, KindDecl, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The kind of a layout operation's row, in `memory.document` beside the text operations.
pub const KIND_LAYOUT_OP: Name = Name::new("memory.layout_op");

/// The free part that ends a layout operation's key (after the entity's id and the operation's).
const LAYOUT_PART: &[u8] = b"/layout";

/// The stored body of a layout operation's row: the operation, who wrote it, where it came from, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutOpRow {
    pub op: LayoutOp,
    pub writer: Writer,
    pub source: Source,
    pub at: Moment,
}

impl Caused for LayoutOp {
    fn causes(&self) -> &[OpId] {
        &self.cause.heads
    }
}

/// The id of a layout operation: a hash of its whole row.
pub fn layout_op_id(row: &LayoutOpRow) -> OpId {
    OpId::of(&[b"layout", &crate::stored::bytes(row)])
}

/// The key of a layout operation's row: its entity's id, its own, then `/layout`.
pub fn layout_op_key(entity: EntityId, op: OpId) -> RowKey {
    let mut k = entity.0.to_stored().to_vec();
    k.extend_from_slice(&op.0.to_stored());
    k.extend_from_slice(LAYOUT_PART);
    RowKey::new(TABLE_DOCUMENT, k)
}

/// The entity and the operation of a layout operation's key: the inverse of [`layout_op_key`].
pub fn layout_op_of_key(key: &RowKey) -> Option<(EntityId, OpId)> {
    if key.table != TABLE_DOCUMENT || key.key.len() != 2 * ID_LEN + LAYOUT_PART.len() {
        return None;
    }
    let entity = EntityId(Id::from_stored(&key.key[..ID_LEN])?);
    let op = OpId(Id::from_stored(&key.key[ID_LEN..2 * ID_LEN])?);
    (layout_op_key(entity, op) == *key).then_some((entity, op))
}

/// True when `layout` holds `change`: a marked text only marks; a map only sets cells; a list and a tree put, move
/// and take out children, and set their cells.
pub fn fits(layout: DocumentLayout, change: &LayoutChange) -> bool {
    match (layout, change) {
        (DocumentLayout::MarkedText, change) => matches!(change, LayoutChange::Mark { .. }),
        (_, LayoutChange::Mark { .. }) => false,
        (DocumentLayout::Map, change) => matches!(change, LayoutChange::Set { .. }),
        (DocumentLayout::MovableList | DocumentLayout::Tree, _) => true,
    }
}

fn mismatch(why: &str) -> Refusal {
    Refusal::new(LAYOUT_MISMATCH, why)
}

/// The kind's layout, where it declares one that fits its shape.
fn declared(kind: &KindDecl) -> Result<DocumentLayout, Refusal> {
    kind.document_layout.filter(|_| kind.document_layout_fits()).ok_or_else(|| Refusal::new(LAYOUT_NOT_DECLARED, "the kind declares no document layout that fits its shape"))
}

/// The layout operations of an entity the view gives, by id, read under `layout`. Refused (`memory.layout_mismatch`):
/// a row under a layout key that does not read as a layout operation (a layout this build does not know), or that
/// was written under another layout, or whose change its layout does not hold. Left out: a row a mark keeps out (an
/// erase or a delete took it: a version that names it is missing), a row of another entity, a row whose id is not the
/// hash of its content (no operation).
pub fn layout_ops(view: &dyn View, entity: EntityId, layout: DocumentLayout) -> Result<BTreeMap<OpId, LayoutOp>, Refusal> {
    let mut ops = BTreeMap::new();
    for (k, row) in view.scan(&TABLE_DOCUMENT, &entity.0.to_stored()) {
        let key = RowKey::new(TABLE_DOCUMENT, k);
        let Some((of, id)) = layout_op_of_key(&key) else { continue };
        if crate::marks::mark_of(view, &key).is_some_and(|mark| mark.keeps_out()) {
            continue;
        }
        let body = row.body::<LayoutOpRow>().ok_or_else(|| mismatch("a layout operation of a layout this build does not read"))?;
        if layout_op_id(&body) != id {
            continue;
        }
        if body.op.layout != layout || !fits(layout, &body.op.change) {
            return Err(mismatch("a layout operation written under another layout than the kind's"));
        }
        if of == entity && body.op.document == DocumentId::head(entity) {
            ops.insert(id, body.op);
        }
    }
    Ok(ops)
}

/// The containers a fold makes, before the read walks them from the root.
#[derive(Default)]
struct Folding<'a> {
    /// The maps that stand, each with its cells.
    maps: BTreeMap<ContainerId, BTreeMap<String, CellValue>>,
    /// Every slot of a list or a tree: its parent and the slot it stands after.
    slots: BTreeMap<OpId, (ContainerId, Option<OpId>)>,
    /// Every child of a list or a tree: its slot and its parent now.
    children: BTreeMap<ContainerId, (OpId, ContainerId)>,
    /// The children taken out, for good, and everything that was in them.
    removed: BTreeSet<ContainerId>,
    /// The marks of a marked text: per text operation, its spans in the fold's order.
    marks: BTreeMap<OpId, Vec<(u32, u32, &'a Name, Option<&'a String>)>>,
}

impl<'a> Folding<'a> {
    /// Takes a map out and every map named in its cells, so a cell set to a map again starts empty. One walk with a
    /// list of maps to take, so a map nested as deep as one writer likes ends no reader's fold.
    fn drop_map(&mut self, map: ContainerId) {
        let mut todo = vec![map];
        while let Some(map) = todo.pop() {
            let Some(cells) = self.maps.remove(&map) else { continue };
            todo.extend(cells.into_iter().filter(|(_, value)| *value == CellValue::Map).map(|(name, _)| ContainerId::named(map, &name)));
        }
    }
    /// True when `node` stands under `under` (or is it), by the parents as they are now.
    fn inside(&self, mut node: ContainerId, under: ContainerId) -> bool {
        let mut steps = 0;
        loop {
            if node == under {
                return true;
            }
            match self.children.get(&node) {
                Some((_, parent)) if steps <= self.children.len() => (node, steps) = (*parent, steps + 1),
                _ => return false,
            }
        }
    }
    /// A child put or moved to `at` by the operation `slot`; false where `at` is no place for it.
    fn place(&mut self, layout: DocumentLayout, root: ContainerId, slot: OpId, child: ContainerId, at: &ChildPlace) -> bool {
        let parent_stands = at.parent == root || (layout == DocumentLayout::Tree && self.children.contains_key(&at.parent));
        let after_fits = at.after.is_none_or(|after| self.slots.get(&after).is_some_and(|(parent, _)| *parent == at.parent));
        if !parent_stands || !after_fits || self.removed.contains(&at.parent) || self.removed.contains(&child) || self.inside(at.parent, child) {
            return false;
        }
        self.slots.insert(slot, (at.parent, at.after));
        self.children.insert(child, (slot, at.parent));
        self.maps.entry(child).or_default();
        true
    }
    /// One operation applied; false where it changes nothing it may change.
    fn apply(&mut self, layout: DocumentLayout, root: ContainerId, id: OpId, op: &'a LayoutOp) -> bool {
        match &op.change {
            LayoutChange::Mark { chars, mark, value } => {
                for span in chars {
                    self.marks.entry(span.op).or_default().push((span.from, span.to, mark, value.as_ref()));
                }
                true
            }
            LayoutChange::Set { map, name, value } => {
                let Some(was) = self.maps.get(map).map(|cells| cells.get(name).cloned()) else { return false };
                if self.removed.contains(map) {
                    return false;
                }
                let cell = ContainerId::named(*map, name);
                if was == Some(CellValue::Map) && *value != Some(CellValue::Map) {
                    self.drop_map(cell);
                }
                if *value == Some(CellValue::Map) {
                    self.maps.entry(cell).or_default();
                }
                let cells = self.maps.get_mut(map).expect("the map stands");
                match value {
                    Some(value) => cells.insert(name.clone(), value.clone()),
                    None => cells.remove(name),
                };
                true
            }
            LayoutChange::Insert { at } => self.place(layout, root, id, ContainerId::made_by(id), at),
            LayoutChange::Move { child, at } => self.children.contains_key(child) && self.place(layout, root, id, *child, at),
            LayoutChange::Remove { child } => {
                if !self.children.contains_key(child) || self.removed.contains(child) {
                    return false;
                }
                let gone: Vec<ContainerId> = self.children.keys().filter(|node| self.inside(**node, *child)).copied().collect();
                self.removed.extend(gone);
                true
            }
        }
    }
    /// The children of every parent that stand, in order, from ONE walk of the slots: a parent's slots make a tree
    /// of "after", each slot's later slots (by depth, then id) first, and a slot is shown where it is its child's
    /// slot now and the child is not taken out.
    fn children_in_order(&self, depth: &BTreeMap<OpId, u64>) -> BTreeMap<ContainerId, Vec<ContainerId>> {
        let mut after: BTreeMap<(ContainerId, Option<OpId>), Vec<OpId>> = BTreeMap::new();
        for (slot, (parent, anchor)) in &self.slots {
            after.entry((*parent, *anchor)).or_default().push(*slot);
        }
        for slots in after.values_mut() {
            slots.sort_by_key(|slot| std::cmp::Reverse((depth[slot], *slot)));
        }
        let now: BTreeMap<OpId, ContainerId> = self.children.iter().filter(|(child, _)| !self.removed.contains(*child)).map(|(child, (slot, _))| (*slot, *child)).collect();
        let parents: BTreeSet<ContainerId> = self.slots.values().map(|(parent, _)| *parent).collect();
        let mut out = BTreeMap::new();
        for parent in parents {
            let (mut order, mut todo) = (Vec::new(), vec![None]);
            while let Some(anchor) = todo.pop() {
                if let Some(child) = anchor.and_then(|slot| now.get(&slot)) {
                    order.push(*child);
                }
                todo.extend(after.get(&(parent, anchor)).into_iter().flatten().rev().map(|slot| Some(*slot)));
            }
            out.insert(parent, order);
        }
        out
    }
    /// The marks of the text `text`, run by run: each character's marks are those the last span over it (in the
    /// fold's order) set; a run is characters in a row with the same marks, none empty.
    fn mark_runs(&self, text: &DocumentRead) -> Vec<MarkRun> {
        let (mut runs, mut open): (Vec<MarkRun>, bool) = (Vec::new(), false);
        for place in &text.places {
            let mut marks: BTreeMap<Name, String> = BTreeMap::new();
            for (from, to, name, value) in self.marks.get(&place.op).into_iter().flatten() {
                if (*from..*to).contains(&place.index) {
                    match value {
                        Some(value) => marks.insert((*name).clone(), (*value).clone()),
                        None => marks.remove(*name),
                    };
                }
            }
            if marks.is_empty() {
                open = false;
                continue;
            }
            match runs.last_mut() {
                Some(run) if open && run.marks == marks => run.to = *place,
                _ => runs.push(MarkRun { from: *place, to: *place, marks }),
            }
            open = true;
        }
        runs
    }
}

/// THE fold of a document's layout: the containers that the operations `set` (closed under cause, see
/// [`closure`]) make, reached from the root, and the marks of a marked text over `text`. Operations are applied in
/// causal order, two of one depth in the order of their ids; an operation that changes nothing it may change is left
/// out whole and named. A child taken out stays out, with everything that was in it: no move or edit made at the same
/// time brings it back. `None` only when the set is not closed.
pub fn fold(entity: EntityId, layout: DocumentLayout, ops: &BTreeMap<OpId, LayoutOp>, set: &BTreeSet<OpId>, text: Option<&DocumentRead>) -> Option<(BTreeMap<ContainerId, ContainerRead>, Vec<MarkRun>, Vec<OpId>)> {
    let chosen: BTreeMap<OpId, &LayoutOp> = set.iter().map(|id| ops.get(id).map(|op| (*id, op))).collect::<Option<_>>()?;
    let depth = depths(&chosen)?;
    let mut order: Vec<(u64, OpId)> = chosen.keys().map(|id| (depth[id], *id)).collect();
    order.sort();
    let root = ContainerId::root(entity);
    let mut folding = Folding::default();
    if layout == DocumentLayout::Map {
        folding.maps.insert(root, BTreeMap::new());
    }
    let skipped: Vec<OpId> = order.into_iter().filter(|(_, id)| !folding.apply(layout, root, *id, chosen[id])).map(|(_, id)| id).collect();
    let mut in_order = folding.children_in_order(&depth);
    let mut containers = BTreeMap::new();
    let mut todo = vec![root];
    while let Some(at) = todo.pop() {
        if containers.contains_key(&at) {
            continue;
        }
        let cells = folding.maps.get(&at).cloned().unwrap_or_default();
        let children = in_order.remove(&at).unwrap_or_default();
        todo.extend(cells.iter().filter(|(_, value)| **value == CellValue::Map).map(|(name, _)| ContainerId::named(at, name)));
        todo.extend(children.iter().copied());
        containers.insert(at, ContainerRead { cells, children });
    }
    let marks = text.map(|text| folding.mark_runs(text)).unwrap_or_default();
    Some((containers, marks, skipped))
}

/// Need G48: the layout of `document` at the layout version `at` (`None`: its head as it stands), and for a marked
/// text the text at `text_at` (`None`: its head) with the marks over it. Refused: a kind that declares no layout
/// fitting its shape (`memory.layout_not_declared`); an entity of another kind, a row of another layout or of one
/// this build does not read (`memory.layout_mismatch`); an entity that is not there or not shown, a fork, and a version
/// one of whose operations is not given (erased, or never of this document): `memory.not_shown`, one answer, never a
/// read without the operation. It reads through the view as given: whether the reader is given the document whole is
/// the door's to judge first.
pub fn read_layout(view: &dyn View, kind: &KindDecl, document: DocumentId, at: Option<&Version>, text_at: Option<&Version>) -> Result<LayoutRead, Refusal> {
    let layout = declared(kind)?;
    let (_, body) = crate::text_ops::entity_of(view, document).ok_or_else(crate::text_ops::missing)?;
    if body.kind != kind.name {
        return Err(mismatch("the entity is not of this kind"));
    }
    if document.fork.is_some() {
        return Err(crate::text_ops::missing());
    }
    let ops = layout_ops(view, document.entity, layout)?;
    let (version, waiting) = match at {
        Some(at) => (at.clone(), Vec::new()),
        None => {
            let done = complete(&ops);
            let all = closure(&ops, &Version::of(done.iter().copied())).ok_or_else(crate::text_ops::missing)?;
            (frontier(&ops, &all), ops.keys().filter(|id| !done.contains(*id)).copied().collect())
        }
    };
    let set = closure(&ops, &version).ok_or_else(crate::text_ops::missing)?;
    let text = match layout {
        DocumentLayout::MarkedText => Some(crate::text_ops::read_at(view, document, text_at).ok_or_else(crate::text_ops::missing)?),
        _ => None,
    };
    let (containers, marks, skipped) = fold(document.entity, layout, &ops, &set, text.as_ref()).ok_or_else(crate::text_ops::missing)?;
    Ok(LayoutRead { version, containers, marks, text, skipped, waiting })
}

/// Need G48: `changes` made at the layout version `at` of `document`, each one operation caused by the one before
/// (the first by `at`), in ONE batch with their lineage. Refused as [`read_layout`] is, and: a change its layout does
/// not hold (`memory.layout_mismatch`); a mark over a character the text's head does not give (`memory.not_shown`). It can NOT reach another entity's document, a row of another kind than `kind`, or a word an
/// erase emptied. A mark is made only over characters the text's head gives now. It reads through the view as given: whether the reader is given the document whole is the door's to
/// judge first.
#[allow(clippy::too_many_arguments)]
pub fn edit_layout(view: &dyn View, kind: &KindDecl, cx: &WriteContext, document: DocumentId, at: &Version, changes: Vec<LayoutChange>, source: Source, written_from: &[RowKey]) -> Result<(Version, Batch), Refusal> {
    source_fits_writer(cx.writer.class, source)?;
    let layout = declared(kind)?;
    let (row, body) = crate::moves::document_entity(view, kind, document.entity)?;
    if document.fork.is_some() {
        return Err(crate::text_ops::missing());
    }
    let ops = layout_ops(view, document.entity, layout)?;
    closure(&ops, at).ok_or_else(crate::text_ops::missing)?;
    let text: BTreeSet<CharId> = match layout {
        DocumentLayout::MarkedText => crate::text_ops::read_at(view, document, None).ok_or_else(crate::text_ops::missing)?.places.into_iter().collect(),
        _ => BTreeSet::new(),
    };
    let lineage = lineage_for(view, written_from)?;
    let (mut batch, mut cause) = (Batch::new(), at.clone());
    for change in changes {
        if !fits(layout, &change) {
            return Err(mismatch("a change the kind's layout does not hold"));
        }
        if let LayoutChange::Mark { chars, .. } = &change {
            let shown = |span: &CharSpan| span.from < span.to && (span.to - span.from) as usize <= text.len() && (span.from..span.to).all(|index| text.contains(&CharId { op: span.op, index }));
            if !chars.iter().all(shown) {
                return Err(crate::text_ops::missing());
            }
        }
        let made = LayoutOpRow { op: LayoutOp { document, layout, cause, change }, writer: cx.writer, source, at: cx.at };
        let id = layout_op_id(&made);
        let key = layout_op_key(document.entity, id);
        batch = batch.expect(key.clone(), Expected::Absent).put(crate::stored::draft(key.clone(), KIND_LAYOUT_OP, row.place, &made));
        batch = crate::moves::with_lineage(batch, &key, row.place, &lineage);
        cause = Version::of([id]);
    }
    // The new rows are sources of the entity's entry as every row of its document is (`crate::indexing::entity_sources`):
    // a reader not given their sources finds the entity by no word, as `read_layout` withholds the document from them.
    if cause != *at {
        let words = crate::indexing::entity_text(view, document.entity, &body, None);
        batch = batch.and(crate::moves::entry_with_document_rows(view, kind, cx, document.entity, (&row, &body), words, &lineage));
    }
    Ok((cause, batch))
}
