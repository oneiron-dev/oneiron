//! The moves that write both bodies of a document line, its text and its layout, as ONE (row
//! document-fork-keeps-the-tree): a save, a fork with its first save, an import, and the mark of a version kept frozen.
//!
//! Each makes one batch: the operations of both bodies under one lineage, and one rewrite of the entity's index entry
//! from the head as it will read, or nothing at all. A cut ([`DocumentCut`]) names the version of each body the move is
//! made on. The text operations are the ones the text-only moves make (`crate::moves`), byte for byte.

use super::block_text::{BlockText, named_by};
use super::line::Lines;
use super::{Folding, KIND_LAYOUT_OP, LayoutOpRow, declared, fits, layout_op_id, layout_op_key};
use crate::belief::source_fits_writer;
use crate::indexing::entity_text;
use crate::lineage::{Lineage, lineage_for};
use crate::moves::{
    document_entity, entry_with_document_rows, no_such_row, with_op_rows, with_ops,
};
use crate::shapes::{Source, WriteContext};
use crate::text_ops::{Loaded, OpRow, Written, entity_of, fork_op, missing, ops_for, scanned_once};
use crate::words::FREEZE_NOT_DECLARED;
use crate::{EntityBody, EntityId};
use core_base::register::Refusal;
use core_rows::document::{CharId, DocumentId, OpId, TextChange, Version};
use core_rows::layout::{
    CellValue, ChildPlace, ContainerId, CutWritten, DocumentCut, DocumentEdits, LayoutChange,
    LayoutOp, LayoutStep, change_of_this_call,
};
use core_rows::store::{Batch, KindDecl, Row, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// The operations one move makes, of both bodies, in the order they are made.
#[derive(Default)]
pub(super) struct Made {
    pub text: Vec<(OpId, OpRow)>,
    pub layout: Vec<(OpId, LayoutOpRow)>,
}

impl Made {
    pub(super) fn join(&mut self, more: Made) {
        self.text.extend(more.text);
        self.layout.extend(more.layout);
    }
}

/// The operations of a line's layout in the making, each caused by the one before.
pub(super) struct Making<'a> {
    lines: &'a Lines,
    cx: &'a WriteContext,
    source: Source,
    document: DocumentId,
    cause: Version,
    /// What the first operation's cause holds.
    held: BTreeSet<OpId>,
    made: Made,
}

impl<'a> Making<'a> {
    pub(super) fn new(
        lines: &'a Lines,
        cx: &'a WriteContext,
        source: Source,
        document: DocumentId,
        (cause, held): (Version, BTreeSet<OpId>),
    ) -> Making<'a> {
        let made = Made::default();
        Making {
            lines,
            cx,
            source,
            document,
            cause,
            held,
            made,
        }
    }

    /// One more operation; its id.
    pub(super) fn step(&mut self, change: LayoutChange) -> OpId {
        self.step_from(change, self.source)
    }

    fn step_from(&mut self, change: LayoutChange, source: Source) -> OpId {
        let op = LayoutOp {
            document: self.document,
            layout: self.lines.layout(),
            cause: std::mem::take(&mut self.cause),
            change,
        };
        let row = LayoutOpRow {
            op,
            writer: self.cx.writer,
            source,
            at: self.cx.at,
            whole: None,
            redaction_splits: Vec::new(),
        };
        let id = layout_op_id(&row);
        self.cause = Version::of([id]);
        self.made.layout.push((id, row));
        id
    }

    /// `changes` of the text of `block`, made on `text`: characters on the block's own line, and the one step of the
    /// layout that names them. Nothing changed writes nothing.
    pub(super) fn write_block(
        &mut self,
        block: ContainerId,
        text: &BlockText,
        changes: &[TextChange],
    ) -> Result<(), Refusal> {
        let line = block.text_line(self.document);
        let ops = text.ops(line, changes, self.cx, self.source)?;
        let Some((last, _)) = ops.last() else {
            return Ok(());
        };
        let version = Version::of([*last]);
        self.made.text.extend(ops);
        self.step(LayoutChange::Step(LayoutStep::Wrote { block, version }));
        Ok(())
    }

    /// `changes` as they are asked of the line, in order; for each, the container it made. A change that names what an
    /// earlier one of the call makes names it by its stand-in ([`change_of_this_call`]), and the true id is written.
    /// Every change of one block's text is made together on the text it had before the call. `shown`: the characters a
    /// mark may be put over. Refused: a change the layout does not hold, or one only Memory writes
    /// (`memory.layout_mismatch`); a mark over a character not shown, a text change of a block that does not stand
    /// (`memory.not_shown`).
    pub(super) fn changes(
        &mut self,
        changes: Vec<LayoutChange>,
        shown: &dyn Fn() -> Option<Vec<CharId>>,
    ) -> Result<Vec<Option<ContainerId>>, Refusal> {
        let layout = self.lines.layout();
        let asked = |change: &LayoutChange| !matches!(change, LayoutChange::Step(_));
        if !changes.iter().all(|c| asked(c) && fits(layout, c)) {
            return Err(super::mismatch("a change the kind's layout does not hold"));
        }
        marks_fit(&changes, shown)?;
        let mut texts: BTreeMap<ContainerId, Vec<TextChange>> = BTreeMap::new();
        for change in &changes {
            if let LayoutChange::Text { block, change } = change {
                texts.entry(*block).or_default().push(change.clone());
            }
        }
        let root = ContainerId::root(self.document.entity);
        let lines = self.lines;
        // The containers as each change finds them: asked only where a text is changed.
        let mut state: Option<Folding<'_>> = match texts.is_empty() {
            true => None,
            false => Some(lines.state(&self.held).ok_or_else(missing)?),
        };
        let (mut stand_ins, mut made) = (StandIns::default(), Vec::new());
        for (n, change) in changes.into_iter().enumerate() {
            if let LayoutChange::Text { block, .. } = change {
                made.push(None);
                let Some(changes) = texts.remove(&block) else {
                    continue;
                };
                let block = stand_ins.container(block);
                let edits = state.as_ref().and_then(|state| state.edits_of(block));
                let edits = edits.ok_or_else(missing)?;
                let text = lines.block_text(&edits, &named_by(&changes));
                self.write_block(block, &text.ok_or_else(missing)?, &changes)?;
                continue;
            }
            let change = stand_ins.named(change);
            let id = self.step(change.clone());
            if let Some(state) = &mut state {
                // Made on everything before it, so it knows every operation folded so far.
                state.change(layout, root, id, &change, &|_| true);
            }
            made.push(stand_ins.made(n, id, &change));
        }
        Ok(made)
    }

    /// The version the last operation makes (`at` where none was made), and the operations.
    pub(super) fn finish(self, at: &Version) -> (Version, Made) {
        match self.made.layout.is_empty() {
            true => (at.clone(), self.made),
            false => (self.cause, self.made),
        }
    }
}

/// Refused (`memory.not_shown`) where one of `changes` marks a character that is not `shown`.
fn marks_fit(
    changes: &[LayoutChange],
    shown: &dyn Fn() -> Option<Vec<CharId>>,
) -> Result<(), Refusal> {
    let spans = changes.iter().filter_map(|change| match change {
        LayoutChange::Mark { chars, .. } => Some(chars),
        _ => None,
    });
    let mut spans = spans.flatten().peekable();
    if spans.peek().is_none() {
        return Ok(());
    }
    let text: BTreeSet<CharId> = shown().ok_or_else(missing)?.into_iter().collect();
    let mut given = spans.map(|span| {
        let char_at = |index| CharId { op: span.op, index };
        let fits = span.from < span.to && (span.to - span.from) as usize <= text.len();
        fits && (span.from..span.to).all(|index| text.contains(&char_at(index)))
    });
    given.all(|given| given).then_some(()).ok_or_else(missing)
}

/// What the changes of one call made, by the stand-ins the later ones name it by.
#[derive(Default)]
struct StandIns {
    ops: BTreeMap<OpId, OpId>,
    containers: BTreeMap<ContainerId, ContainerId>,
    /// The map the last change was asked to set a cell of, as it was named.
    asked: Option<ContainerId>,
}

impl StandIns {
    fn container(&self, asked: ContainerId) -> ContainerId {
        self.containers.get(&asked).copied().unwrap_or(asked)
    }

    fn place(&self, at: ChildPlace) -> ChildPlace {
        let after = at
            .after
            .map(|slot| self.ops.get(&slot).copied().unwrap_or(slot));
        ChildPlace {
            parent: self.container(at.parent),
            after,
        }
    }

    /// `change` with the true id in place of every stand-in it names.
    fn named(&mut self, change: LayoutChange) -> LayoutChange {
        self.asked = match &change {
            LayoutChange::Set { map, .. } => Some(*map),
            _ => None,
        };
        match change {
            LayoutChange::Set { map, name, value } => {
                let map = self.container(map);
                LayoutChange::Set { map, name, value }
            }
            LayoutChange::Insert { at } => LayoutChange::Insert { at: self.place(at) },
            LayoutChange::Move { child, at } => LayoutChange::Move {
                child: self.container(child),
                at: self.place(at),
            },
            LayoutChange::Remove { child } => LayoutChange::Remove {
                child: self.container(child),
            },
            other => other,
        }
    }

    /// The container that `change`, the call's `n`th, made as the operation `id`; its stand-in names it from now on.
    fn made(&mut self, n: usize, id: OpId, change: &LayoutChange) -> Option<ContainerId> {
        let stand_in = change_of_this_call(n);
        self.ops.insert(stand_in, id);
        let (asked, made) = match change {
            LayoutChange::Insert { .. } => {
                (ContainerId::made_by(stand_in), ContainerId::made_by(id))
            }
            LayoutChange::Set {
                map,
                name,
                value: Some(CellValue::Map),
            } => {
                let asked = ContainerId::named(self.asked.unwrap_or(*map), name);
                (asked, ContainerId::named(*map, name))
            }
            _ => return None,
        };
        self.containers.insert(asked, made);
        Some(made)
    }
}

/// The operations of one move in ONE batch: every row under its own key, expected absent, with the move's `lineage`,
/// and one rewrite of the entity's index entry with the words of its head as it will read: its text and the text of
/// every block. A move that made nothing writes nothing.
#[allow(clippy::too_many_arguments)]
pub(super) fn written(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    entity: EntityId,
    (row, body): (&Row, &EntityBody),
    lines: Option<&Lines>,
    made: &Made,
    lineage: &Lineage,
) -> Batch {
    if made.text.is_empty() && made.layout.is_empty() {
        return Batch::new();
    }
    let batch = with_ops(Batch::new(), entity, row.place, &made.text, lineage);
    let rows = made.layout.iter();
    let rows = rows.map(|(id, op)| (layout_op_key(entity, *id), op));
    let batch = with_op_rows(batch, &KIND_LAYOUT_OP, row.place, rows, lineage);
    let blocks = lines.is_some_and(|lines| lines.texts().is_some());
    let words = if made.text.is_empty() && !blocks {
        // No text changed and no block holds one: the head reads as the view gives it.
        entity_text(view, entity, body, None, false)
    } else {
        let after = Written::over(view, &batch, entity);
        entity_text(&scanned_once(&after, entity), entity, body, None, true)
    };
    // The new rows are sources of the entity's entry as every row of its document is (`crate::indexing::entity_sources`):
    // a reader not given their sources finds the entity by no word, as a read withholds the document from them.
    let index =
        entry_with_document_rows(view, kind, cx, entity, (row, body), words, lineage, &batch);
    batch.and(index)
}

/// The lines of the kind's layout. `None` for a kind that declares none, where the call asks nothing of one (`asked`).
fn lines_of(
    view: &dyn View,
    kind: &KindDecl,
    entity: EntityId,
    asked: bool,
) -> Result<Option<Lines>, Refusal> {
    match declared(kind) {
        Ok(layout) => Lines::of(view, entity, layout).map(Some),
        Err(refusal) if asked => Err(refusal),
        Err(_) => Ok(None),
    }
}

/// The cut `at` of `document`'s layout and what it holds. `None` where the line has no layout and the call asks nothing
/// of one (`asked`; else refused as missing).
fn layout_cut(
    lines: Option<&Lines>,
    document: DocumentId,
    at: Option<&Version>,
    asked: bool,
) -> Result<Option<(Version, BTreeSet<OpId>)>, Refusal> {
    match lines.and_then(|lines| lines.cut(document, at)) {
        None if asked => Err(missing()),
        cut => Ok(cut),
    }
}

/// The cut `document` stands at once `made` is written on it.
pub(super) fn cut_after(
    view: &dyn View,
    document: DocumentId,
    text: &Loaded,
    lines: Option<&Lines>,
    made: &Made,
) -> Result<DocumentCut, Refusal> {
    let version = text.version_after(view, document, &made.text);
    let layout = lines.and_then(|lines| lines.after(document, &made.layout));
    Ok(DocumentCut {
        text: version.ok_or_else(no_such_row)?,
        layout,
    })
}

/// ONE save of `document` (see `MemoryCalls::edit_cut`): `edits` of its text and of its layout made at the cut `at`, in
/// one batch with one rewrite of the entity's index entry. Through the view as given: whether the reader is given the
/// document whole is the door's to judge first.
#[allow(clippy::too_many_arguments)]
pub fn edit_cut(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    document: DocumentId,
    at: &DocumentCut,
    edits: DocumentEdits,
    source: Source,
    written_from: &[RowKey],
) -> Result<(CutWritten, Batch), Refusal> {
    source_fits_writer(cx.writer.class, source)?;
    let entity = document.entity;
    let (row, body) = document_entity(view, kind, entity)?;
    let view = &scanned_once(view, entity);
    let text = Loaded::of(view, entity);
    text.line_now(view, document).ok_or_else(no_such_row)?;
    let folded = text.folded_for(view, document, &at.text, &edits.text)?;
    let mut made = Made {
        text: ops_for(document, &at.text, &folded, &edits.text, cx, source)?,
        layout: Vec::new(),
    };
    let asked = at.layout.is_some() || !edits.layout.is_empty();
    let lines = lines_of(view, kind, entity, asked)?;
    let base = layout_cut(lines.as_ref(), document, at.layout.as_ref(), asked)?;
    let base = base.map(|(version, _)| version);
    let mut containers = Vec::new();
    if let (Some(lines), Some(base)) = (&lines, &base) {
        let start = lines.start(document, base).ok_or_else(missing)?;
        let mut making = Making::new(lines, cx, source, document, start);
        let shown = || Some(text.read_on_line(view, document, None)?.places);
        containers = making.changes(edits.layout, &shown)?;
        made.join(making.finish(base).1);
    }
    let lineage = lineage_for(view, written_from)?;
    let (of, lines) = ((&row, &body), lines.as_ref());
    let batch = written(view, kind, cx, entity, of, lines, &made, &lineage);
    let answer = CutWritten {
        before: DocumentCut {
            text: at.text.clone(),
            layout: base,
        },
        after: cut_after(view, document, &text, lines, &made)?,
        made: containers,
    };
    Ok((answer, batch))
}

/// The layout of an entity that `put`, the batch of its own put, makes (see `MemoryCalls::put_entity_laid_out`): `put`
/// with the operations of `changes` on the empty layout beside its rows, under the lineage of `written_from`, and the
/// version of both bodies the document then stands at. No block of a new layout holds a text of its own, so the index
/// entry `put` made stays right.
#[allow(clippy::too_many_arguments)]
pub fn laid_out_at_birth(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    entity: EntityId,
    put: Batch,
    changes: Vec<LayoutChange>,
    source: Source,
    written_from: &[RowKey],
) -> Result<(DocumentCut, Batch), Refusal> {
    source_fits_writer(cx.writer.class, source)?;
    let layout = declared(kind)?;
    let after = Written::over(view, &put, entity);
    let (row, _) = document_entity(&after, kind, entity)?;
    let document = DocumentId::head(entity);
    let lines = Lines::of(&after, entity, layout)?;
    let empty = Version::default();
    let start = lines.start(document, &empty).ok_or_else(missing)?;
    let mut making = Making::new(&lines, cx, source, document, start);
    making.changes(changes, &|| None)?;
    let (version, made) = making.finish(&empty);
    let text = Loaded::of(&after, entity).line_now(&after, document);
    let rows = made.layout.iter();
    let rows = rows.map(|(id, op)| (layout_op_key(entity, *id), op));
    let lineage = lineage_for(view, written_from)?;
    let batch = with_op_rows(put, &KIND_LAYOUT_OP, row.place, rows, &lineage);
    let at = DocumentCut {
        text: text.ok_or_else(no_such_row)?,
        layout: Some(version),
    };
    Ok((at, batch))
}

/// A fork of `document` opened at the cut `at` of both bodies with `edits` made on it (see `MemoryCalls::fork_at_cut`),
/// in one batch. The fork's text opens as `crate::moves::fork_document` opens it; its layout opens by one step that names
/// the exact version taken, the empty one too, as its cause. Of a line that has no layout (a kind without one, a fork
/// opened before layouts were forked) the text alone is forked.
#[allow(clippy::too_many_arguments)]
pub fn fork_cut(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    document: DocumentId,
    at: &DocumentCut,
    edits: DocumentEdits,
    source: Source,
    written_from: &[RowKey],
) -> Result<(DocumentId, CutWritten, Batch), Refusal> {
    if !edits.is_empty() {
        source_fits_writer(cx.writer.class, source)?;
    }
    let entity = document.entity;
    let (row, body) = document_entity(view, kind, entity)?;
    let view = &scanned_once(view, entity);
    let text = Loaded::of(view, entity);
    text.line_now(view, document).ok_or_else(no_such_row)?;
    let folded = text.folded_for(view, document, &at.text, &edits.text)?;
    let (fork, id, opens) = fork_op(document, &at.text, cx);
    let mut made = Made {
        text: vec![(id, opens)],
        layout: Vec::new(),
    };
    let first = Version::of([id]);
    let ops = ops_for(fork, &first, &folded, &edits.text, cx, source)?;
    made.text.extend(ops);
    let asked = at.layout.is_some() || !edits.layout.is_empty();
    let lines = lines_of(view, kind, entity, asked)?;
    let base = layout_cut(lines.as_ref(), document, at.layout.as_ref(), asked)?;
    let layout = base.as_ref().map(|(version, _)| version.clone());
    let mut containers = Vec::new();
    if let (Some(lines), Some(base)) = (&lines, base) {
        let mut making = Making::new(lines, cx, source, fork, base);
        let opens = LayoutChange::Step(LayoutStep::OpensFork);
        making.step_from(opens, Source::UserStated);
        let shown = || Some(text.read_on_line(view, document, Some(&at.text))?.places);
        containers = making.changes(edits.layout, &shown)?;
        made.join(making.finish(&Version::default()).1);
    }
    let lineage = lineage_for(view, written_from)?;
    let (of, lines) = ((&row, &body), lines.as_ref());
    let batch = written(view, kind, cx, entity, of, lines, &made, &lineage);
    let answer = CutWritten {
        before: DocumentCut {
            text: at.text.clone(),
            layout,
        },
        after: cut_after(view, fork, &text, lines, &made)?,
        made: containers,
    };
    Ok((fork, answer, batch))
}

/// The cut `at` of the line `from` brought into the line `into` of the same entity, both bodies (see
/// `MemoryCalls::import_layout`): the text as `crate::moves::import_document` brings it, the layout by one operation
/// caused by `into`'s version now and the one brought in. Nothing is put in again, so every container keeps its id.
pub fn import_cut(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    into: DocumentId,
    from: DocumentId,
    at: &DocumentCut,
) -> Result<(DocumentCut, Batch), Refusal> {
    let layout = declared(kind)?;
    let entity = into.entity;
    let (row, body) = document_entity(view, kind, entity)?;
    let view = &scanned_once(view, entity);
    let text = Loaded::of(view, entity);
    text.folded_at(view, from, &at.text)?;
    let mut made = Made {
        text: vec![text.import_op(view, into, from, &at.text, cx)?],
        layout: Vec::new(),
    };
    let lines = Lines::of(view, entity, layout)?;
    let asked = at.layout.is_some();
    if let Some((source, held)) = layout_cut(Some(&lines), from, at.layout.as_ref(), asked)? {
        let now = lines.now(into).ok_or_else(missing)?;
        let heads = now.version.heads.into_iter().chain(source.heads);
        let start = (Version::of(heads), &now.held | &held);
        let mut making = Making::new(&lines, cx, Source::UserStated, into, start);
        making.step(LayoutChange::Step(LayoutStep::Joins));
        made.join(making.finish(&Version::default()).1);
    }
    let (of, none) = ((&row, &body), Lineage::default());
    let batch = written(view, kind, cx, entity, of, Some(&lines), &made, &none);
    let cut = cut_after(view, into, &text, Some(&lines), &made)?;
    Ok((cut, batch))
}

/// Marks exactly the cut `at` of `document` as kept frozen (see `MemoryCalls::freeze_cut`): one row beside the line's,
/// no part of any line, so nothing it marks moves by it. The answer is the cut with both halves named; a cut already
/// marked is answered again and nothing is written.
pub fn freeze(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    document: DocumentId,
    at: &DocumentCut,
) -> Result<(DocumentCut, Batch), Refusal> {
    if !kind.frozen_versions {
        let why = "the kind keeps no frozen versions of its documents";
        return Err(Refusal::new(FREEZE_NOT_DECLARED, why));
    }
    let layout = declared(kind)?;
    let entity = document.entity;
    let (row, body) = document_entity(view, kind, entity)?;
    let view = &scanned_once(view, entity);
    let text = Loaded::of(view, entity).read_on_line(view, document, Some(&at.text));
    text.ok_or_else(missing)?;
    let lines = Lines::of(view, entity, layout)?;
    let (version, held) = lines
        .cut(document, at.layout.as_ref())
        .ok_or_else(missing)?;
    let cut = DocumentCut {
        text: at.text.clone(),
        layout: Some(version.clone()),
    };
    if lines.frozen_at(document, &version, || Some(at.text.clone())) {
        return Ok((cut, Batch::new()));
    }
    let start = (version.clone(), held);
    let mut making = Making::new(&lines, cx, Source::UserStated, document, start);
    let text = at.text.clone();
    making.step(LayoutChange::Step(LayoutStep::Freezes { text }));
    let (_, made) = making.finish(&version);
    let (of, none) = ((&row, &body), Lineage::default());
    let batch = written(view, kind, cx, entity, of, Some(&lines), &made, &none);
    Ok((cut, batch))
}

/// The version `document`'s layout stands at (see `MemoryCalls::layout_now`): of a kind that declares no layout `None`,
/// and no row is read.
pub fn layout_now(
    view: &dyn View,
    kind: &KindDecl,
    document: DocumentId,
) -> Result<Option<Version>, Refusal> {
    let Ok(layout) = declared(kind) else {
        return Ok(None);
    };
    let (_, body) = entity_of(view, document).ok_or_else(missing)?;
    if body.kind != kind.name {
        return Err(super::mismatch("the entity is not of this kind"));
    }
    let lines = Lines::of(
        &scanned_once(view, document.entity),
        document.entity,
        layout,
    )?;
    Ok(lines.now(document).map(|now| now.version))
}
