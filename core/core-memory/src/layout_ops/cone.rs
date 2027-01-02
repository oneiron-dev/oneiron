//! The rows one cut of a document's line is made of, by their keys: for a reader who is given that cut and nothing that
//! was written beside it or after it.

use super::line::wrote;
use super::{LayoutOpRow, layout_op_id, layout_op_of_key};
use crate::shapes::TABLE_DOCUMENT;
use crate::stored::Body;
use crate::text_ops::{TextRows, closure};
use core_rows::document::{DocumentId, OpId, Version};
use core_rows::layout::{LayoutChange, LayoutOp, LayoutStep};
use core_rows::store::{RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// The rows of `memory.document` that the cut of `document` at `text` and `layout` is made of: the operations both
/// versions name, everything those were made on, and, since a block's text is written on a line of its own that the
/// text's version does not name, the edits of every block that a step of this layout brings.
///
/// `None`, failing closed: a version names an operation that is not of this line, or any operation reached is not here,
/// does not read, is not the one its key names, or was kept out by an erase or a delete, whether or not its row still
/// stands. That holds of the steps of the layout, the edits of the text and of the blocks, and the edits of the old door
/// alike. Who may read the rows is the caller's to judge.
pub fn rows_of_cut(
    view: &dyn View,
    document: DocumentId,
    text: &Version,
    layout: &Version,
) -> Option<BTreeSet<RowKey>> {
    let entity = document.entity;
    let rows = view.scan(&TABLE_DOCUMENT, &entity.0.to_stored());
    let mut steps: BTreeMap<OpId, (RowKey, LayoutOp)> = BTreeMap::new();
    for (key, row) in &rows {
        let key = RowKey::new(TABLE_DOCUMENT, key.clone());
        let Some((_, id)) = layout_op_of_key(&key) else {
            continue;
        };
        let out = crate::marks::mark_of(view, &key).is_some_and(|mark| mark.keeps_out());
        let step = row.body::<LayoutOpRow>().filter(|step| {
            // A mark of a frozen version is of no line, so no version is made of it.
            let is_mark = matches!(
                step.op.change,
                LayoutChange::Step(LayoutStep::Freezes { .. })
            );
            !out && !is_mark && step.op.document.entity == entity && layout_op_id(step) == id
        });
        if let Some(step) = step {
            steps.insert(id, (key, step.op));
        }
    }
    let ops: BTreeMap<OpId, &LayoutOp> = steps.iter().map(|(id, (_, op))| (*id, op)).collect();
    let of_line = |head: &OpId| ops.get(head).is_some_and(|op| op.document == document);
    if !layout.heads.iter().all(of_line) {
        return None;
    }
    let texts = TextRows::of(view, entity, rows);
    let mut edits = texts.on_line(document, text)?.to_vec();
    let mut held = BTreeSet::new();
    for id in closure(&ops, layout)? {
        let (key, step) = &steps[&id];
        held.insert(key.clone());
        if let Some((line, version)) = wrote(step) {
            edits.extend(texts.on_line(line, version)?);
        }
    }
    held.extend(texts.held(&Version::of(edits))?);
    Some(held)
}
