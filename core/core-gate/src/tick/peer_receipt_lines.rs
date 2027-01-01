//! Older builds kept a local receipt line for each row of every receipt that arrived
//! from another machine. The receipt and all lines about other kinds must survive.

pub(crate) use super::upkeep::cleanup::Progress as PeerReceiptLines;
use super::upkeep::cleanup::{PAGE, Phase};
use super::{CoreCommit, land};
use crate::Gate;
use crate::commit::ReceiptLine;
use crate::kinds::{TABLE_RECEIPT_LINE_HERE, WORK_PEER_RECEIPT_LINES, is_receipt_kind};
use core_rows::store::{Batch, RowKey, View};

pub(super) fn page(view: &dyn View, from: &[u8]) -> (Batch, Option<Phase>) {
    let mut lines = view.scan_range(&TABLE_RECEIPT_LINE_HERE, from, None, PAGE + 1);
    let next = if lines.len() > PAGE {
        lines.pop().map(|(key, _)| Phase::Lines(key))
    } else {
        None
    };
    let mut batch = Batch::new();
    for (key, row) in lines {
        if row
            .read::<ReceiptLine>()
            .is_some_and(|line| is_receipt_kind(&line.kind) || is_receipt_kind(&line.key.table))
        {
            batch = batch.delete(RowKey::new(TABLE_RECEIPT_LINE_HERE, key));
        }
    }
    (batch, next)
}

/// Scrubs travelling `TABLE_RECEIPT_LINE` (demoting erased lines into local-only
/// `TABLE_RECEIPT_LINE_HERE` with original stamps intact), `TABLE_RECEIPT_PLACE_OPENING`, and
/// legacy embedded `TABLE_RECEIPT_SIGNATURE` derivatives bound to `erased` rows, keeping
/// non-erased v2 receipt proofs intact while persisting erased places.
pub(crate) fn scrub_erased_derivatives(
    gate: &mut Gate,
    erased: &[RowKey],
    times: crate::types::Times,
) -> Result<usize, core_base::register::Refusal> {
    if erased.is_empty() {
        return Ok(0);
    }
    let view = gate.store.snapshot();
    let (batch, preserved_local_lines, affected_places) =
        crate::commit::scrub_erased_receipt_openings(&view, erased);
    drop(view);

    let scrubbed = batch.wants.len();
    if scrubbed > 0 || !preserved_local_lines.is_empty() {
        let mut commit =
            CoreCommit::new(gate, WORK_PEER_RECEIPT_LINES, b"scrub_erased").batch(batch);
        commit.arrived = preserved_local_lines;
        land(gate, commit, times)?;
    }
    if !affected_places.is_empty() {
        gate.record_erased_receipt_places(&affected_places);
    }
    Ok(scrubbed)
}
