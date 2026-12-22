//! The layout half of the verbs (row document-fork-keeps-the-tree): what `edit` asks the core for, and what `read`
//! answers.
//!
//! No layout is kept or folded here. The core reads it (`MemoryCalls::read_layout`) and writes it, with the text, as
//! one move (`edit_cut`, `fork_at_cut`, `import_layout`, `take_back`), under the layout the entity's OWN kind declares and
//! only where that kind admits this pack's writers; this body turns the blocks and offsets a caller names into the
//! core's containers, slots and characters.

use super::edit::changes_to;
use super::forks::sources_of_words;
use super::{Act, done, not_shown};
use crate::forms::{
    Block, BlockSeen, EditAnswer, EditArgs, Edited, EditedLayout, ForkRow, LayoutEdit, LayoutSeen,
    MarkSeen, Span,
};
use crate::{receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{CharId, CharSpan, DocumentId, DocumentRead, OpId, Version};
use core_pack_api::layout::{
    CellValue, ChildPlace, ContainerId, DocumentCut, LayoutChange, LayoutRead, change_of_this_call,
};
use core_pack_api::rows::store::{KindDecl, RowKey};
use std::collections::{BTreeMap, BTreeSet};

/// The changes of a layout one call asks for, as the core takes them.
pub(super) struct Plan {
    /// The layout version they are made at.
    pub at: Version,
    pub changes: Vec<LayoutChange>,
    /// For each change the caller asked: the one of `changes` that makes a container for it, if one does.
    pub places: Vec<Option<usize>>,
    /// The rows the call's words are written from: those it names, and those of older words it writes again.
    pub sources: Vec<RowKey>,
}

/// The blocks one call names: those that stood where it was read, and those it makes or puts elsewhere itself.
struct Named<'a> {
    root: ContainerId,
    read: &'a LayoutRead,
    /// What each change so far made.
    made: Vec<Option<ContainerId>>,
    /// The blocks this call put in a place: under which parent, and their slot there.
    put: BTreeMap<ContainerId, (ContainerId, OpId)>,
    /// The blocks of the read this call dropped. What they held is gone, though a cell set to a map again makes the
    /// block of the same id.
    cleared: BTreeSet<ContainerId>,
}

impl Named<'_> {
    fn container(&self, block: &Block) -> Result<ContainerId, Refusal> {
        match block {
            Block::Root => Ok(self.root),
            Block::Of(id) => {
                let stands =
                    self.read.containers.contains_key(id) || self.made.contains(&Some(*id));
                stands.then_some(*id).ok_or_else(not_shown)
            }
            Block::New(change) => {
                let made = self.made.get(*change as usize).copied().flatten();
                let why = "a layout change names a block no earlier change of the call makes";
                made.ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, why))
            }
        }
    }

    /// The place under `under` just after its child `after`.
    fn place(&self, under: &Block, after: Option<&Block>) -> Result<ChildPlace, Refusal> {
        let parent = self.container(under)?;
        let Some(after) = after else {
            return Ok(ChildPlace {
                parent,
                after: None,
            });
        };
        let child = self.container(after)?;
        let slot = match self.put.get(&child) {
            Some((under, slot)) => Some(*slot).filter(|_| *under == parent),
            None => {
                let here = self.read.containers.get(&parent);
                let here = here.is_some_and(|here| here.children.contains(&child));
                self.read.slots.get(&child).copied().filter(|_| here)
            }
        };
        let why =
            "a layout change puts a block after one that is no child of the block it goes under";
        let slot = slot.ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, why))?;
        Ok(ChildPlace {
            parent,
            after: Some(slot),
        })
    }

    /// Drops `block` with every block the read gave in it, as the core drops them: the maps of its cells, and its
    /// children but those this call put elsewhere.
    fn clear(&mut self, block: ContainerId) {
        let mut todo = vec![block];
        while let Some(block) = todo.pop() {
            let Some(held) = self.read.containers.get(&block) else {
                continue;
            };
            if !self.cleared.insert(block) {
                continue;
            }
            let maps = held.cells.iter().filter(|(_, v)| **v == CellValue::Map);
            todo.extend(maps.map(|(name, _)| ContainerId::named(block, name)));
            let children = held.children.iter().copied();
            todo.extend(children.filter(|child| !self.put.contains_key(child)));
        }
    }

    /// The text a write of `block` is compared with: the one read, and none once this call dropped it.
    fn text(&self, block: ContainerId) -> Option<&DocumentRead> {
        let read = self.read.texts.get(&block);
        read.filter(|_| !self.cleared.contains(&block))
    }
}

/// Which of `asked`, by number, write the text a block is left with: of one block's writes the last. A block is told by
/// its container, for a cell's map has more names than one: its id, and every change that sets its cell to a map.
fn last_writes(root: ContainerId, asked: &[LayoutEdit]) -> BTreeSet<usize> {
    let mut made: Vec<Option<ContainerId>> = Vec::new();
    let mut last: BTreeMap<ContainerId, usize> = BTreeMap::new();
    for (n, edit) in asked.iter().enumerate() {
        let container = |block: &Block| match block {
            Block::Root => Some(root),
            Block::Of(id) => Some(*id),
            Block::New(change) => made.get(*change as usize).copied().flatten(),
        };
        let makes = match edit {
            // The child has no id yet: this one is no block's, and only tells it from the others here.
            LayoutEdit::Insert { .. } => Some(ContainerId::of(&[b"asked", &n.to_be_bytes()])),
            LayoutEdit::Set {
                block,
                name,
                value: Some(CellValue::Map),
            } => container(block).map(|map| ContainerId::named(map, name)),
            LayoutEdit::Write { block, .. } => {
                last.extend(container(block).map(|block| (block, n)));
                None
            }
            _ => None,
        };
        made.push(makes);
    }
    last.into_values().collect()
}

/// The changes `asked` of `document`'s layout, made at the layout version `at` with a mark's characters counted in the
/// text at `text_at` (each `None`: as the line stands). The text of a block is compared with its text at `at`, so only
/// the characters that differ are written; where the call dropped that text before, all of the new one is.
pub(super) fn planned(
    act: &Act,
    kind: &KindDecl,
    document: DocumentId,
    (at, text_at): (Option<&Version>, Option<&Version>),
    asked: &[LayoutEdit],
    mut sources: Vec<RowKey>,
) -> Result<Plan, Refusal> {
    let read = act.memory.read_layout(act.view, kind, document, at, None)?;
    let marks = asked
        .iter()
        .any(|edit| matches!(edit, LayoutEdit::Mark { .. }));
    let marked = marks.then(|| act.text(document, text_at)).transpose()?;
    let marked = marked.unwrap_or_default();
    let mut named = Named {
        root: ContainerId::root(document.entity),
        read: &read,
        made: Vec::new(),
        put: BTreeMap::new(),
        cleared: BTreeSet::new(),
    };
    let last = last_writes(named.root, asked);
    let (mut changes, mut places) = (Vec::new(), Vec::new());
    for (n, edit) in asked.iter().enumerate() {
        let next = changes.len();
        let this = change_of_this_call(next);
        let mut made = None;
        match edit {
            LayoutEdit::Insert { under, after } => {
                let at = named.place(under, after.as_ref())?;
                let child = ContainerId::made_by(this);
                named.put.insert(child, (at.parent, this));
                made = Some(child);
                changes.push(LayoutChange::Insert { at });
            }
            LayoutEdit::Move {
                block,
                under,
                after,
            } => {
                let child = named.container(block)?;
                let at = named.place(under, after.as_ref())?;
                named.put.insert(child, (at.parent, this));
                changes.push(LayoutChange::Move { child, at });
            }
            LayoutEdit::Remove { block } => {
                let child = named.container(block)?;
                // The core takes out children alone: it leaves out a change that names the root or a cell's map.
                if read.slots.contains_key(&child) {
                    named.clear(child);
                }
                changes.push(LayoutChange::Remove { child });
            }
            LayoutEdit::Set { block, name, value } => {
                let map = named.container(block)?;
                let cell = ContainerId::named(map, name);
                // A map set to a map stands as it is, words and all; any other value drops it.
                if *value == Some(CellValue::Map) {
                    made = Some(cell);
                } else {
                    named.clear(cell);
                }
                let (name, value) = (name.clone(), value.clone());
                changes.push(LayoutChange::Set { map, name, value });
            }
            LayoutEdit::Write { block, text } => {
                let block_id = named.container(block)?;
                // A later write of the same block says its whole text: this one would leave nothing.
                if last.contains(&n) {
                    let none = DocumentRead::default();
                    let now = named.text(block_id).unwrap_or(&none);
                    let (runs, copied) = changes_to(now, text);
                    if let Some((start, end)) = copied {
                        let words = &now.places[start..end];
                        sources.extend(sources_of_words(act, document.entity, words)?);
                    }
                    let block = block_id;
                    let runs = runs.into_iter();
                    changes.extend(runs.map(|change| LayoutChange::Text { block, change }));
                }
            }
            LayoutEdit::Mark {
                start,
                end,
                mark,
                value,
            } => {
                let chars = spans(&marked, *start, *end)?;
                let (mark, value) = (mark.clone(), value.clone());
                changes.push(LayoutChange::Mark { chars, mark, value });
            }
        }
        places.push(made.map(|_| next));
        named.made.push(made);
    }
    sources.sort();
    sources.dedup();
    Ok(Plan {
        at: read.version,
        changes,
        places,
        sources,
    })
}

/// The characters `start..end` of `text`, by the operations that wrote them.
fn spans(text: &DocumentRead, start: u32, end: u32) -> Result<Vec<CharSpan>, Refusal> {
    let over = text.places.get(start as usize..end as usize);
    let why = "the span to mark is empty, or ends past the text";
    let over = over
        .filter(|over| !over.is_empty())
        .ok_or_else(|| Refusal::new(words::SPAN_OUT_OF_BOUNDS, why))?;
    let mut spans: Vec<CharSpan> = Vec::new();
    for place in over {
        match spans.last_mut() {
            Some(span) if span.op == place.op && span.to == place.index => span.to += 1,
            _ => spans.push(CharSpan {
                op: place.op,
                from: place.index,
                to: place.index + 1,
            }),
        }
    }
    Ok(spans)
}

/// `documents.edit` with `EditLayout::TakeBack`: what changed the line between the two cuts is taken back by new
/// operations of the core's, in one move. The rows it is written from are the document's own, which the core names.
pub(super) fn take_back(
    act: &Act,
    kind: &KindDecl,
    args: &EditArgs,
    before: &DocumentCut,
    after: &DocumentCut,
) -> Result<Answer, Refusal> {
    if !args.edits.is_empty() || !args.sources.is_empty() {
        let why = "a call that takes a change back names no other edit and no source";
        return Err(Refusal::new(words::INPUT_UNREADABLE, why));
    }
    let (writer, source) = (act.writer(), act.source());
    let line = args.document;
    let (now, batch) = act
        .memory
        .take_back(act.view, kind, &writer, line, before, after, source)?;
    let made = |after: Version, before: &Version| EditedLayout {
        before: before.clone(),
        after,
        made: Vec::new(),
    };
    let layout = now.layout.zip(after.layout.as_ref());
    let answer = EditAnswer {
        plain: Edited {
            document: line,
            before: after.text.clone(),
            after: now.text,
            taken_out: Vec::new(),
            said_new: Vec::new(),
            landed: Vec::new(),
        },
        layout: layout.map(|(now, before)| made(now, before)),
    };
    done(&answer, batch, Some(receipts::EDITED))
}

/// `documents.read` of a line's layout: the blocks from the root down, each with its text, and the pin of both bodies.
pub(super) fn seen(
    act: &Act,
    kind: &KindDecl,
    row: Option<ForkRow>,
    document: DocumentId,
    (at, text_at): (Option<&Version>, Option<&Version>),
) -> Result<LayoutSeen, Refusal> {
    let mut read = act
        .memory
        .read_layout(act.view, kind, document, at, text_at)?;
    let text = match read.text.take() {
        Some(text) => text,
        None => act.text(document, text_at)?,
    };
    let root = ContainerId::root(document.entity);
    let (mut blocks, mut todo) = (Vec::new(), vec![root]);
    while let Some(block) = todo.pop() {
        let Some(held) = read.containers.remove(&block) else {
            continue;
        };
        let maps = held.cells.iter().filter(|(_, v)| **v == CellValue::Map);
        let maps = maps.map(|(name, _)| ContainerId::named(block, name));
        let mut below: Vec<ContainerId> = held.children.iter().copied().chain(maps).collect();
        below.reverse();
        todo.extend(below);
        let words = read.texts.remove(&block);
        blocks.push(BlockSeen {
            block,
            cells: held.cells,
            children: held.children,
            text: words.map(|words| words.text).unwrap_or_default(),
        });
    }
    let places: BTreeMap<CharId, u32> = text.places.iter().copied().zip(0..).collect();
    let marks = read.marks.into_iter().filter_map(|run| {
        let (start, last) = (*places.get(&run.from)?, *places.get(&run.to)?);
        let over = Span {
            start,
            end: last + 1,
        };
        Some(MarkSeen {
            over,
            marks: run.marks,
        })
    });
    let base = row.and_then(|row| {
        Some(DocumentCut {
            layout: Some(row.layout_base?),
            text: row.base,
        })
    });
    Ok(LayoutSeen {
        document,
        at: DocumentCut {
            text: text.version,
            layout: Some(read.version),
        },
        base,
        root,
        blocks,
        marks: marks.collect(),
        frozen: read.frozen,
        skipped: read.skipped.len() as u32,
        waiting: read.waiting.len() as u32,
    })
}
