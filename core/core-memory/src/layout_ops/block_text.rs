//! The text of a layout's blocks (row document-fork-keeps-the-tree): a text line of its own for each, edited by
//! characters.
//!
//! A block's text is no cell, replaced whole by its last writer, and nothing in the block points at one writer's
//! version of it: the block's id is the handle of its line (`ContainerId::text_line`), and the layout's history says,
//! step by step (`LayoutStep::Wrote`), which edits of the line a version of the layout holds. The text there is made
//! of ALL of them and of everything they were made on, by the one fold of text, so two edits made apart both stand once
//! the layouts that name them meet. A fork branches a block's text with the block: what is written on the fork goes on
//! a branch of the block's line, the fork's steps name it, and until then the two read the same operations. Nothing is
//! copied, and one edit made on two lines, alike to the moment, is two.

use super::line::Lines;
use super::{LayoutOpRow, layout_op_of_key};
use crate::EntityId;
use crate::shapes::{Source, TABLE_DOCUMENT, WriteContext};
use crate::stored::Body;
use crate::text_ops::{Folded, OpRow, ops_for};
use core_base::register::Refusal;
use core_rows::document::{DocumentId, DocumentRead, OpId, TextChange, Version};
use core_rows::layout::{ContainerId, DocumentLayout};
use core_rows::store::{RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// The text of one block at one version of its layout: where a change of it starts.
#[derive(Clone, Default)]
pub(super) struct BlockText {
    version: Version,
    folded: Folded,
}

impl BlockText {
    /// The text as a read gives it.
    pub(super) fn into_read(self) -> DocumentRead {
        self.folded.into_read(self.version)
    }

    /// The operations that make `changes` on this text, on the block's own `line`.
    pub(super) fn ops(
        &self,
        line: DocumentId,
        changes: &[TextChange],
        cx: &WriteContext,
        source: Source,
    ) -> Result<Vec<(OpId, OpRow)>, Refusal> {
        ops_for(line, &self.version, &self.folded, changes, cx, source)
    }
}

/// The operations the cursors of `changes` name: kept in the fold a write is made on, a character deleted since too.
pub(super) fn named_by(changes: &[TextChange]) -> BTreeSet<OpId> {
    let cursors = changes
        .iter()
        .flat_map(|change| [change.from.after, change.to.after]);
    cursors.flatten().map(|place| place.op).collect()
}

impl Lines {
    /// The text the `edits` of a block make together, with the places of the operations `named`; a block no edit
    /// wrote is empty. `None` where one of them is not here.
    pub(super) fn block_text(&self, edits: &Version, named: &BTreeSet<OpId>) -> Option<BlockText> {
        if edits.heads.is_empty() {
            return Some(BlockText::default());
        }
        let (version, folded) = self.texts()?.folded_alone(edits, named)?;
        Some(BlockText { version, folded })
    }

    /// The text of every block of `edits`, each from the edits named beside it.
    pub(super) fn block_texts(
        &self,
        edits: &BTreeMap<ContainerId, Version>,
    ) -> Option<BTreeMap<ContainerId, DocumentRead>> {
        let read = |edits| self.block_text(edits, &BTreeSet::new());
        let texts = edits
            .iter()
            .map(|(block, edits)| Some((*block, read(edits)?.into_read())));
        texts.collect()
    }
}

/// The layout the rows of `entity`'s document are written under, by the first that reads; `None` where it has none.
fn written_under(view: &dyn View, entity: EntityId) -> Option<DocumentLayout> {
    let mut rows = view
        .scan(&TABLE_DOCUMENT, &entity.0.to_stored())
        .into_iter();
    rows.find_map(|(key, row)| {
        layout_op_of_key(&RowKey::new(TABLE_DOCUMENT, key))?;
        row.body::<LayoutOpRow>().map(|row| row.op.layout)
    })
}

/// The text of every block of `entity`'s head: what the entity's index entry holds beside its own text, so a block is
/// found by its words. No fork's: a fork's text is not in the entity's words either. Empty where no block holds a
/// text, and where the layout does not read (a read of it is refused).
pub(crate) fn head_words(view: &dyn View, entity: EntityId) -> Vec<String> {
    let view = &crate::text_ops::scanned_once(view, entity);
    let words = || {
        let lines = Lines::of(view, entity, written_under(view, entity)?).ok()?;
        lines.texts()?;
        let now = lines.now(DocumentId::head(entity))?;
        let texts = lines.block_texts(&lines.fold(&now.held, None)?.texts)?;
        Some(texts.into_values().map(|read| read.text).collect())
    };
    words().unwrap_or_default()
}
