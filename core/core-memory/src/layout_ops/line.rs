//! The lines of a document's layout: which operations each holds (row document-fork-keeps-the-tree).
//!
//! Every line of an entity's document, its head and every fork, keeps its layout operations in the one table; an
//! operation is of the line its `document` names. A line holds its own operations and everything they were made on:
//! what a fork took with it when it was opened, and what an import brought in. A fork's first operation
//! ([`LayoutStep::OpensFork`]) names the exact version it was opened at as its cause, the empty one too, so the fork is
//! bound to that version by its own id and never to where the other line has moved since. Every question here is
//! asked of ONE line: an operation of another line neither waits in it nor is one of its versions.

use super::{FoldedLayout, Folding, LayoutOpRow, fold, folding, layout_ops};
use crate::EntityId;
use crate::text_ops::{Loaded, closure, complete, frontier};
use core_base::register::Refusal;
use core_rows::document::{DocumentId, DocumentRead, OpId, Version};
use core_rows::layout::{DocumentLayout, LayoutChange, LayoutOp, LayoutStep};
use core_rows::store::View;
use std::collections::{BTreeMap, BTreeSet};

/// A line as it stands.
pub(crate) struct LineNow {
    pub version: Version,
    /// Every operation the version holds.
    pub held: BTreeSet<OpId>,
    /// The line's own operations that wait for a cause, or for a text they name, that is not here.
    pub waiting: Vec<OpId>,
}

/// Every line of one document's layout, its rows read once.
pub(crate) struct Lines {
    entity: EntityId,
    layout: DocumentLayout,
    /// The operations of every line, those of `unread` and `frozen` apart.
    ops: BTreeMap<OpId, LayoutOp>,
    /// Those whose causes are all here.
    complete: BTreeSet<OpId>,
    /// The steps that name a block's text of which not every operation is here: held by no line until it is.
    unread: BTreeMap<OpId, LayoutOp>,
    /// The marks of the versions kept frozen: of no line.
    frozen: Vec<LayoutOp>,
    /// The text operations of the document, read only where a step names some.
    texts: Option<Loaded>,
}

/// The step of a block's text that `op` is, if it is one: the line the text was written on, and the operations it
/// brings.
fn wrote(op: &LayoutOp) -> Option<(DocumentId, &Version)> {
    match &op.change {
        LayoutChange::Step(LayoutStep::Wrote { block, version }) => {
            Some((block.text_line(op.document), version))
        }
        _ => None,
    }
}

impl Lines {
    /// The lines of `entity`'s layout as the view gives them, read under `layout`; refused as [`layout_ops`] is.
    pub(crate) fn of(
        view: &dyn View,
        entity: EntityId,
        layout: DocumentLayout,
    ) -> Result<Lines, Refusal> {
        let is_mark =
            |op: &LayoutOp| matches!(op.change, LayoutChange::Step(LayoutStep::Freezes { .. }));
        let rows = layout_ops(view, entity, layout)?.into_iter();
        let (marks, ops): (BTreeMap<_, _>, BTreeMap<_, _>) = rows.partition(|(_, op)| is_mark(op));
        let writes = ops.values().any(|op| wrote(op).is_some());
        let texts = writes.then(|| Loaded::of(view, entity));
        let here = texts.as_ref().map(Loaded::lines_of_complete);
        let here = here.unwrap_or_default();
        let read = |op: &LayoutOp| {
            let named = |(line, version): (DocumentId, &Version)| {
                version.heads.iter().all(|id| here.get(id) == Some(&line))
            };
            wrote(op).is_none_or(named)
        };
        let (ops, unread): (BTreeMap<_, _>, BTreeMap<_, _>) =
            ops.into_iter().partition(|(_, op)| read(op));
        Ok(Lines {
            entity,
            layout,
            complete: complete(&ops),
            ops,
            unread,
            frozen: marks.into_values().collect(),
            texts,
        })
    }

    pub(crate) fn layout(&self) -> DocumentLayout {
        self.layout
    }

    /// The text operations the blocks' texts are made of; `None` where no block holds a text.
    pub(super) fn texts(&self) -> Option<&Loaded> {
        self.texts.as_ref()
    }

    /// The complete operations written on `document`'s own line.
    fn own(&self, document: DocumentId) -> impl Iterator<Item = (OpId, &LayoutOp)> {
        let complete = self.complete.iter().map(|id| (*id, &self.ops[id]));
        complete.filter(move |(_, op)| op.document == document)
    }

    /// The operations that opened `document`: none for a head, and for a fork no layout was opened for.
    fn openers(&self, document: DocumentId) -> Vec<OpId> {
        let opens = |op: &LayoutOp| op.change == LayoutChange::Step(LayoutStep::OpensFork);
        let own = self.own(document).filter(|(_, op)| opens(op));
        own.map(|(id, _)| id).collect()
    }

    /// `document`'s line as it stands. `None` for a fork no layout was opened for (one opened before layouts were
    /// forked, or whose first operation is not here).
    pub(crate) fn now(&self, document: DocumentId) -> Option<LineNow> {
        if document.fork.is_some() && self.openers(document).is_empty() {
            return None;
        }
        let own = self.own(document).map(|(id, _)| id);
        let held = closure(&self.ops, &Version::of(own))?;
        let waits = self
            .ops
            .iter()
            .filter(|(id, _)| !self.complete.contains(*id));
        let waits = waits
            .chain(&self.unread)
            .filter(|(_, op)| op.document == document);
        let waiting: BTreeSet<OpId> = waits.map(|(id, _)| *id).collect();
        Some(LineNow {
            version: frontier(&self.ops, &held),
            held,
            waiting: waiting.into_iter().collect(),
        })
    }

    /// What the version `at` of `document`'s line holds. `None` where `at` is no version of that line, as another
    /// line's is not, nor one written on the line this fork was opened from after it was; and where one of its
    /// operations is not here.
    pub(crate) fn held(&self, document: DocumentId, at: &Version) -> Option<BTreeSet<OpId>> {
        let line = self.now(document)?.held;
        let of_line = at.heads.iter().all(|head| line.contains(head));
        of_line.then(|| closure(&self.ops, at)).flatten()
    }

    /// The version `at` of `document` (`None`: as its line stands), with what it holds.
    pub(crate) fn cut(
        &self,
        document: DocumentId,
        at: Option<&Version>,
    ) -> Option<(Version, BTreeSet<OpId>)> {
        match at {
            Some(at) => Some((at.clone(), self.held(document, at)?)),
            None => self.now(document).map(|now| (now.version, now.held)),
        }
    }

    /// Where a write on `document` made at `at` starts: the cause of its first operation, and what that holds. On a
    /// head it is `at` as named. On a fork it always holds the operation that opened the fork, so what is written at
    /// the fork's base (the first child of an empty tree) is of that fork and of no other line.
    pub(crate) fn start(
        &self,
        document: DocumentId,
        at: &Version,
    ) -> Option<(Version, BTreeSet<OpId>)> {
        let held = self.held(document, at)?;
        let openers = self.openers(document);
        if openers.iter().all(|id| held.contains(id)) {
            return Some((at.clone(), held));
        }
        let heads = at.heads.iter().copied().chain(openers);
        let held = closure(&self.ops, &Version::of(heads))?;
        Some((frontier(&self.ops, &held), held))
    }

    /// The version `document` stands at once `made` is written on it; a fork `made` itself opens has nothing before.
    /// `None` where the line has no layout, before or by `made`.
    pub(crate) fn after(
        &self,
        document: DocumentId,
        made: &[(OpId, LayoutOpRow)],
    ) -> Option<Version> {
        let now = match self.now(document) {
            Some(now) => now.version,
            None if made.is_empty() => return None,
            None => Version::default(),
        };
        let here = self.ops.iter().map(|(id, op)| (*id, op));
        let here = here.chain(made.iter().map(|(id, row)| (*id, &row.op)));
        let ops: BTreeMap<OpId, &LayoutOp> = here.collect();
        let heads = now.heads.into_iter().chain(made.iter().map(|(id, _)| *id));
        let held = closure(&ops, &Version::of(heads))?;
        Some(frontier(&ops, &held))
    }

    /// True where exactly this cut of this line is marked as kept frozen: its layout at `at` with its text at `text`,
    /// which is asked only where a mark names that version of the layout.
    pub(crate) fn frozen_at(
        &self,
        document: DocumentId,
        at: &Version,
        text: impl FnOnce() -> Option<Version>,
    ) -> bool {
        let marks = self.frozen.iter();
        let marks = marks.filter(|op| op.document == document && op.cause == *at);
        let kept = marks.filter_map(|op| match &op.change {
            LayoutChange::Step(LayoutStep::Freezes { text }) => Some(text),
            _ => None,
        });
        let kept: BTreeSet<&Version> = kept.collect();
        !kept.is_empty() && text().is_some_and(|text| kept.contains(&text))
    }

    /// THE fold ([`fold`]) of the operations `held`.
    pub(crate) fn fold(
        &self,
        held: &BTreeSet<OpId>,
        text: Option<&DocumentRead>,
    ) -> Option<FoldedLayout> {
        fold(self.entity, self.layout, &self.ops, held, text)
    }

    /// The state the operations `held` make, for a write that asks what stands in it.
    pub(super) fn state(&self, held: &BTreeSet<OpId>) -> Option<Folding<'_>> {
        folding(self.entity, self.layout, &self.ops, held).map(|(state, _)| state)
    }
}
