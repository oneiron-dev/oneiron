//! Receipts from old builds name the Owner's read records. Remove those lines first.
//! A record deletion writes no new line, so nothing appears behind the scan.

pub(crate) use super::upkeep::cleanup::Progress as StandingAccess;
use super::upkeep::cleanup::{PAGE, Phase};
use crate::commit::ReceiptLine;
use crate::kinds::{TABLE_RECEIPT_LINE_HERE, is_receipt_kind};
use core_rows::memory::TABLE_OWNER_ACCESS;
use core_rows::store::{Batch, FeedEntry, RowKey, View};

/// Counting internal maintenance as news would let an idle tick feed itself.
pub(super) fn is_own(change: &FeedEntry) -> bool {
    (change.deleted && change.key.table == TABLE_OWNER_ACCESS)
        || super::model_ids::keeps_numbers(&change.key)
        || is_receipt_kind(&change.kind)
        || crate::kinds::is_run_measure_kind(&change.kind)
        || crate::kinds::is_session_private_kind(&change.kind)
}

pub(super) fn page(view: &dyn View, from: Option<&[u8]>) -> (Batch, Option<Phase>) {
    let mut batch = Batch::new();
    let mut room = PAGE;
    if let Some(from) = from {
        let lines = view.scan_range(&TABLE_RECEIPT_LINE_HERE, from, None, PAGE);
        room -= lines.len();
        let next = lines
            .last()
            .filter(|_| room == 0)
            .map(|(last, _)| [last.as_slice(), &[0]].concat());
        for (key, row) in lines {
            if row
                .read::<ReceiptLine>()
                .is_some_and(|line| line.key.table == TABLE_OWNER_ACCESS)
            {
                batch = batch.delete(RowKey::new(TABLE_RECEIPT_LINE_HERE, key));
            }
        }
        if let Some(key) = next {
            return (batch, Some(Phase::Lines(key)));
        }
    }
    let records = view.scan_range(&TABLE_OWNER_ACCESS, &[], None, room + 1);
    let more = records.len() > room;
    for (key, _) in records.into_iter().take(room) {
        batch = batch.delete(RowKey::new(TABLE_OWNER_ACCESS, key));
    }
    (batch, more.then_some(Phase::Records))
}
