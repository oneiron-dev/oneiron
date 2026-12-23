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
//! A layout belongs to the same line of a document as the text (row document-fork-keeps-the-tree): [`line`] says which
//! operations a line holds (a fork's start at the exact version it was opened at), [`block_text`] keeps the text of
//! every block as character operations of a line of its own, [`cut`] makes the moves that write both bodies as one,
//! and [`undo`] takes a change back by new operations.

mod block_text;
mod cut;
mod in_batch;
mod line;
mod undo;

pub(crate) use block_text::head_words;
pub use cut::{edit_cut, fork_cut, freeze, import_cut, laid_out_at_birth, layout_now};
pub use in_batch::{InBatch, edit_layout_in_batch};
pub use undo::take_back;

use crate::belief::source_fits_writer;
use crate::lineage::lineage_for;
use crate::shapes::{Source, TABLE_DOCUMENT, WriteContext};
use crate::stored::Body;
use crate::text_ops::{Caused, closure, depths, scanned_once};
use crate::words::{LAYOUT_MISMATCH, LAYOUT_NOT_DECLARED};
use crate::EntityId;
use core_base::register::{Name, Refusal};
use core_rows::document::{CharId, DocumentId, DocumentRead, OpId, Version};
use core_rows::layout::{
    CellValue, ChildPlace, ContainerId, ContainerRead, DocumentLayout, LayoutChange, LayoutOp, LayoutRead, LayoutStep, MarkRun,
};
use core_rows::store::{Batch, KindDecl, RowKey, View};
use line::Lines;
use std::collections::{BTreeMap, BTreeSet};

/// The kind of a layout operation's row, in `memory.document` beside the text operations.
pub const KIND_LAYOUT_OP: Name = Name::new("memory.layout_op");

/// The free part that ends a layout operation's key (after the entity's id and the operation's).
const LAYOUT_PART: &[u8] = b"/layout";

/// The stored body of a layout operation's row (one form with a text operation's row).
pub type LayoutOpRow = crate::text_ops::OperationRow<LayoutOp>;

impl Caused for LayoutOp {
    fn causes(&self) -> &[OpId] {
        &self.cause.heads
    }
}

/// The id of a layout operation: a hash of its whole row.
pub fn layout_op_id(row: &LayoutOpRow) -> OpId {
    OpId::of(&[b"layout", &crate::stored::bytes(row)])
}

/// The key of a layout operation's row: a text operation's key (`crate::text_ops::op_key`), then `/layout`.
pub fn layout_op_key(entity: EntityId, op: OpId) -> RowKey {
    let mut key = crate::text_ops::op_key(entity, op);
    key.key.extend_from_slice(LAYOUT_PART);
    key
}

/// The entity and the operation of a layout operation's key: the inverse of [`layout_op_key`].
pub fn layout_op_of_key(key: &RowKey) -> Option<(EntityId, OpId)> {
    let op = key.key.strip_suffix(LAYOUT_PART)?;
    crate::text_ops::op_of_key(&RowKey::new(key.table.clone(), op.to_vec()))
}

/// True when `layout` holds `change`: a marked text only marks; a map only sets cells and the text of its blocks; a
/// list and a tree put, move and take out children, and set their cells and texts. The steps of a line are of every
/// layout, but the one that names a block's text is not a marked text's: its words are the entity's.
pub fn fits(layout: DocumentLayout, change: &LayoutChange) -> bool {
    let of_blocks = matches!(
        change,
        LayoutChange::Text { .. } | LayoutChange::Step(LayoutStep::Wrote { .. })
    );
    match (layout, change) {
        (_, LayoutChange::Step(_)) if !of_blocks => true,
        (DocumentLayout::MarkedText, change) => matches!(change, LayoutChange::Mark { .. }),
        (_, LayoutChange::Mark { .. }) => false,
        (DocumentLayout::Map, change) => of_blocks || matches!(change, LayoutChange::Set { .. }),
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

/// The layout operations of an entity the view gives, of every line of its document, by id, read under `layout`:
/// which of them a line holds is [`line`]'s. Refused (`memory.layout_mismatch`): a row under a layout key that does not
/// read as a layout operation (a layout this build does not know), or that was written under another layout, or whose
/// change its layout does not hold or no row does (a text change is asked, never stored). Left out: a row a mark keeps out (an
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
        let stored = !matches!(body.op.change, LayoutChange::Text { .. });
        if body.op.layout != layout || !stored || !fits(layout, &body.op.change) {
            return Err(mismatch("a layout operation written under another layout than the kind's"));
        }
        if of == entity && body.op.document.entity == entity {
            ops.insert(id, body.op);
        }
    }
    Ok(ops)
}

/// The characters `from..to` of one text operation under a mark, its value (`None`: taken off), and the layout
/// operation that said so.
struct Marked<'a> {
    from: u32,
    to: u32,
    mark: &'a Name,
    value: Option<&'a String>,
    by: OpId,
}

/// The containers a fold makes, before the read walks them from the root.
#[derive(Default)]
struct Folding<'a> {
    /// The maps that stand, each with its cells, and the operation that set each cell.
    maps: BTreeMap<ContainerId, BTreeMap<String, (OpId, CellValue)>>,
    /// Every slot of a list or a tree: its parent and the slot it stands after.
    slots: BTreeMap<OpId, (ContainerId, Option<OpId>)>,
    /// Every child of a list or a tree: its slot and its parent now.
    children: BTreeMap<ContainerId, (OpId, ContainerId)>,
    /// The children taken out, for good, and everything that was in them.
    removed: BTreeSet<ContainerId>,
    /// The edits of each block's text: every one the version holds, never the last alone.
    texts: BTreeMap<ContainerId, BTreeSet<OpId>>,
    /// The maps a cell held and lost, each with the operation that made it again, if one did.
    replaced: BTreeMap<ContainerId, Option<OpId>>,
    /// The marks of a marked text: per text operation, its spans in the fold's order.
    marks: BTreeMap<OpId, Vec<Marked<'a>>>,
    /// The causal depth of each operation folded.
    depth: BTreeMap<OpId, u64>,
}

impl<'a> Folding<'a> {
    /// Takes a map out and every map named in its cells, with their texts, so a cell set to a map again starts empty.
    /// One walk with a list of maps to take, so a map nested as deep as one writer likes ends no reader's fold.
    fn drop_map(&mut self, map: ContainerId) {
        let mut todo = vec![map];
        while let Some(map) = todo.pop() {
            let Some(cells) = self.maps.remove(&map) else { continue };
            self.texts.remove(&map);
            self.replaced.insert(map, None);
            let maps = cells.into_iter().filter(|(_, (_, value))| *value == CellValue::Map);
            todo.extend(maps.map(|(name, _)| ContainerId::named(map, &name)));
        }
    }
    /// True when `block` is a map that stands, so its text is one of the document's.
    fn stands(&self, block: ContainerId) -> bool {
        self.maps.contains_key(&block) && !self.removed.contains(&block)
    }
    /// Every edit of the text of `block` so far; `None` where no such block stands.
    fn edits_of(&self, block: ContainerId) -> Option<Version> {
        let edits = self.texts.get(&block).into_iter().flatten().copied();
        self.stands(block).then(|| Version::of(edits))
    }
    /// An edit of the text of `block`, beside every other the version holds. Left out: of a block that does not stand,
    /// and of a map that was replaced and made again, one made without knowing (`knows`) the new map: it would bring
    /// the old map's words back.
    fn wrote(&mut self, block: ContainerId, version: &Version, knows: &dyn Fn(OpId) -> bool) -> bool {
        let again = self.replaced.get(&block).copied().flatten();
        if !self.stands(block) || again.is_some_and(|by| !knows(by)) {
            return false;
        }
        let edits = self.texts.entry(block).or_default();
        edits.extend(version.heads.iter().copied());
        true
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
    /// One operation applied; false where it changes nothing it may change. `knows`: whether it was made on a version
    /// that holds the operation asked of.
    fn apply(&mut self, layout: DocumentLayout, root: ContainerId, id: OpId, op: &'a LayoutOp, knows: &dyn Fn(OpId) -> bool) -> bool {
        let LayoutChange::Mark { chars, mark, value } = &op.change else {
            return self.change(layout, root, id, &op.change, knows);
        };
        for span in chars {
            let (from, to, value) = (span.from, span.to, value.as_ref());
            let marked = Marked { from, to, mark, value, by: id };
            self.marks.entry(span.op).or_default().push(marked);
        }
        true
    }
    /// The cell `name` of `map` set by the operation `id`; false where no such map stands.
    fn set(&mut self, id: OpId, map: ContainerId, name: &str, value: Option<&CellValue>) -> bool {
        let Some(cells) = self.maps.get(&map) else { return false };
        if self.removed.contains(&map) {
            return false;
        }
        let was_map = cells.get(name).is_some_and(|(_, was)| *was == CellValue::Map);
        let cell = ContainerId::named(map, name);
        let is_map = value == Some(&CellValue::Map);
        if was_map && !is_map {
            self.drop_map(cell);
        }
        if is_map {
            self.maps.entry(cell).or_default();
            if let Some(again @ None) = self.replaced.get_mut(&cell) {
                *again = Some(id);
            }
        }
        let cells = self.maps.get_mut(&map).expect("the map stands");
        match value {
            Some(value) => cells.insert(name.to_string(), (id, value.clone())),
            None => cells.remove(name),
        };
        true
    }
    /// One operation on the containers applied, as [`Folding::apply`]; a mark is of the text, not of these.
    fn change(&mut self, layout: DocumentLayout, root: ContainerId, id: OpId, change: &LayoutChange, knows: &dyn Fn(OpId) -> bool) -> bool {
        match change {
            LayoutChange::Mark { .. } | LayoutChange::Text { .. } => false,
            LayoutChange::Step(LayoutStep::Wrote { block, version }) => self.wrote(*block, version, knows),
            // A step of the line itself says where it starts and what it joins; it changes no container.
            LayoutChange::Step(_) => true,
            LayoutChange::Set { map, name, value } => self.set(id, *map, name, value.as_ref()),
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
    fn children_in_order(&self) -> BTreeMap<ContainerId, Vec<ContainerId>> {
        let mut after: BTreeMap<(ContainerId, Option<OpId>), Vec<OpId>> = BTreeMap::new();
        for (slot, (parent, anchor)) in &self.slots {
            after.entry((*parent, *anchor)).or_default().push(*slot);
        }
        for slots in after.values_mut() {
            slots.sort_by_key(|slot| std::cmp::Reverse((self.depth[slot], *slot)));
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
    /// The marks the character `place` bears, those the last span over it (in the fold's order) set, each with its
    /// value and the operation that set it.
    fn marks_of(&self, place: &CharId) -> BTreeMap<&'a Name, (&'a String, OpId)> {
        let mut marks = BTreeMap::new();
        for span in self.marks.get(&place.op).into_iter().flatten() {
            if (span.from..span.to).contains(&place.index) {
                match span.value {
                    Some(value) => marks.insert(span.mark, (value, span.by)),
                    None => marks.remove(span.mark),
                };
            }
        }
        marks
    }
    /// The marks of the text `text`, run by run ([`Folding::marks_of`]): a run is characters in a row with the same
    /// marks, none empty.
    fn mark_runs(&self, text: &DocumentRead) -> Vec<MarkRun> {
        let (mut runs, mut open): (Vec<MarkRun>, bool) = (Vec::new(), false);
        for place in &text.places {
            let marks = self.marks_of(place);
            if marks.is_empty() {
                open = false;
                continue;
            }
            let alike = |run: &BTreeMap<Name, String>| {
                let mut each = marks.iter();
                run.len() == marks.len() && each.all(|(name, (value, _))| run.get(*name) == Some(*value))
            };
            match runs.last_mut() {
                Some(run) if open && alike(&run.marks) => run.to = *place,
                _ => {
                    let borne = marks.iter();
                    let borne = borne.map(|(name, (value, _))| ((*name).clone(), (*value).clone()));
                    let marks = borne.collect();
                    runs.push(MarkRun { from: *place, to: *place, marks });
                }
            }
            open = true;
        }
        runs
    }
    /// What a read gives of these containers: those reached from the root, and the marks over `text`.
    fn read_out(&self, root: ContainerId, text: Option<&DocumentRead>) -> FoldedLayout {
        let mut in_order = self.children_in_order();
        let mut read = FoldedLayout::default();
        let mut todo = vec![root];
        while let Some(at) = todo.pop() {
            if read.containers.contains_key(&at) {
                continue;
            }
            let held = self.maps.get(&at).into_iter().flatten();
            let held = held.map(|(name, (_, value))| (name.clone(), value.clone()));
            let cells: BTreeMap<String, CellValue> = held.collect();
            let children = in_order.remove(&at).unwrap_or_default();
            let maps = cells.iter().filter(|(_, value)| **value == CellValue::Map);
            todo.extend(maps.map(|(name, _)| ContainerId::named(at, name)));
            todo.extend(children.iter().copied());
            read.slots.extend(self.children.get(&at).map(|(slot, _)| (at, *slot)));
            if self.texts.contains_key(&at) {
                read.texts.extend(self.edits_of(at).map(|edits| (at, edits)));
            }
            read.containers.insert(at, ContainerRead { cells, children });
        }
        read.marks = text.map(|text| self.mark_runs(text)).unwrap_or_default();
        read
    }
}

/// What the fold of a set of operations gives: the containers reached from the root, the slot of each child among
/// them, the edits of each block's text, the marks of a marked text, and the operations left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoldedLayout {
    pub containers: BTreeMap<ContainerId, ContainerRead>,
    pub slots: BTreeMap<ContainerId, OpId>,
    /// For each block with a text: every edit of it the set holds, by the heads each brought.
    pub texts: BTreeMap<ContainerId, Version>,
    pub marks: Vec<MarkRun>,
    pub skipped: Vec<OpId>,
}

/// The containers that the operations `set` make, each operation applied in causal order, two of one depth in the order
/// of their ids; and those that change nothing they may change. `None` only when the set is not closed.
fn folding<'a>(entity: EntityId, layout: DocumentLayout, ops: &'a BTreeMap<OpId, LayoutOp>, set: &BTreeSet<OpId>) -> Option<(Folding<'a>, Vec<OpId>)> {
    let chosen = set.iter().map(|id| ops.get(id).map(|op| (*id, op)));
    let chosen: BTreeMap<OpId, &'a LayoutOp> = chosen.collect::<Option<_>>()?;
    let depth = depths(&chosen)?;
    let mut order: Vec<(u64, OpId)> = chosen.keys().map(|id| (depth[id], *id)).collect();
    order.sort();
    let root = ContainerId::root(entity);
    let (mut folding, mut skipped) = (Folding { depth, ..Folding::default() }, Vec::new());
    if layout == DocumentLayout::Map {
        folding.maps.insert(root, BTreeMap::new());
    }
    for (_, id) in order {
        let op = chosen[&id];
        let made_on = || closure(&chosen, &op.cause);
        let knows = |by: OpId| made_on().is_some_and(|held| held.contains(&by));
        if !folding.apply(layout, root, id, op, &knows) {
            skipped.push(id);
        }
    }
    Some((folding, skipped))
}

/// THE fold of a document's layout: the containers that the operations `set` (closed under cause, see
/// [`closure`]) make, reached from the root, and the marks of a marked text over `text`. Operations are applied in
/// causal order, two of one depth in the order of their ids; an operation that changes nothing it may change is left
/// out whole and named. A child taken out stays out, with everything that was in it: no move or edit made at the same
/// time brings it back. `None` only when the set is not closed.
pub fn fold(entity: EntityId, layout: DocumentLayout, ops: &BTreeMap<OpId, LayoutOp>, set: &BTreeSet<OpId>, text: Option<&DocumentRead>) -> Option<FoldedLayout> {
    let (folding, skipped) = folding(entity, layout, ops, set)?;
    let read = folding.read_out(ContainerId::root(entity), text);
    Some(FoldedLayout { skipped, ..read })
}

/// Need G48: the layout of the line `document`, a head or a fork, at the layout version `at` (`None`: as the line
/// stands), with the text of every block, and for a marked text the text at `text_at` (`None`: the line's as it stands)
/// with the marks over it; for every layout, whether exactly this cut of both is kept frozen.
/// Refused: a kind that declares no layout fitting its shape (`memory.layout_not_declared`); an
/// entity of another kind, a row of another layout or of one this build does not read (`memory.layout_mismatch`); an
/// entity that is not there or not shown, a fork no layout was opened for, a version that is not one of this line's,
/// and one of whose operations is not given (erased, or never of this document): `memory.not_shown`, one answer, never
/// a read without the operation. It reads through the view as given: whether the reader is given the document whole is
/// the door's to judge first.
pub fn read_layout(view: &dyn View, kind: &KindDecl, document: DocumentId, at: Option<&Version>, text_at: Option<&Version>) -> Result<LayoutRead, Refusal> {
    use crate::text_ops::{Loaded, entity_of, missing};
    let layout = declared(kind)?;
    let (_, body) = entity_of(view, document).ok_or_else(missing)?;
    if body.kind != kind.name {
        return Err(mismatch("the entity is not of this kind"));
    }
    let view = &scanned_once(view, document.entity);
    let lines = Lines::of(view, document.entity, layout)?;
    let (version, held, waiting) = match at {
        Some(at) => (at.clone(), lines.held(document, at).ok_or_else(missing)?, Vec::new()),
        None => {
            let now = lines.now(document).ok_or_else(missing)?;
            (now.version, now.held, now.waiting)
        }
    };
    let text = match layout {
        DocumentLayout::MarkedText => {
            let words = Loaded::of(view, document.entity);
            Some(words.read_on_line(view, document, text_at).ok_or_else(missing)?)
        }
        _ => None,
    };
    let folded = lines.fold(&held, text.as_ref()).ok_or_else(missing)?;
    let FoldedLayout { containers, slots, texts, marks, skipped } = folded;
    let texts = lines.block_texts(&texts).ok_or_else(missing)?;
    let text_version = || match (&text, text_at) {
        (Some(read), _) => Some(read.version.clone()),
        (None, Some(at)) => Some(at.clone()),
        (None, None) => Loaded::of(view, document.entity).line_now(view, document),
    };
    let frozen = lines.frozen_at(document, &version, text_version);
    Ok(LayoutRead { version, containers, marks, text, texts, slots, frozen, skipped, waiting })
}

/// Need G48: `changes` made at the layout version `at` of the line `document`, each one operation caused by the one
/// before (the first by `at`; on a fork, by its opening too), in ONE batch with their lineage and one rewrite of the
/// entity's index entry. A change of a block's text goes in as character operations of that block's own line, with the
/// step that names them. Refused as [`read_layout`] is, and: a change its layout does not hold
/// (`memory.layout_mismatch`); a mark over a character the line's text does not give, a text change of a block that does
/// not stand (`memory.not_shown`). It can NOT reach another entity's document, another line's version, a row of another
/// kind than `kind`, or a word an erase emptied. It reads through the view as given: whether the reader is given the
/// document whole is the door's to judge first.
#[allow(clippy::too_many_arguments)]
pub fn edit_layout(view: &dyn View, kind: &KindDecl, cx: &WriteContext, document: DocumentId, at: &Version, changes: Vec<LayoutChange>, source: Source, written_from: &[RowKey]) -> Result<(Version, Batch), Refusal> {
    source_fits_writer(cx.writer.class, source)?;
    let layout = declared(kind)?;
    let (row, body) = crate::moves::document_entity(view, kind, document.entity)?;
    let view = &scanned_once(view, document.entity);
    let lines = Lines::of(view, document.entity, layout)?;
    let start = lines.start(document, at).ok_or_else(crate::text_ops::missing)?;
    let lineage = lineage_for(view, written_from)?;
    let mut making = cut::Making::new(&lines, cx, source, document, start);
    let shown = || crate::text_ops::read_at(view, document, None).map(|text| text.places);
    making.changes(changes, &shown)?;
    let (version, made) = making.finish(at);
    let of = (&row, &body);
    let batch = cut::written(view, kind, cx, document.entity, of, Some(&lines), &made, &lineage);
    Ok((version, batch))
}
