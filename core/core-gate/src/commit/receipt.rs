//! The receipt row (DESIGN.md 3.10: "who, when, on what basis, what changed"; GA-1): its id, its
//! row, and the list of keys it names.

use crate::kinds::{KIND_RECEIPT, TABLE_RECEIPT};
use crate::types::{CallId, Receipt, ReceiptEnd, ReceiptId};
use core_rows::store::{Op, Row, RowKey, Stamp, View};
use std::collections::BTreeSet;

fn end_tag(end: ReceiptEnd) -> u8 {
    match end {
        ReceiptEnd::Applied => 1,
        ReceiptEnd::Refused => 2,
        ReceiptEnd::Held => 3,
        ReceiptEnd::Dropped => 4,
        ReceiptEnd::IntentWritten => 5,
        ReceiptEnd::OutcomeRecorded => 6,
        ReceiptEnd::FirstCommit => 7,
        ReceiptEnd::Received => 8,
    }
}

/// The id of a receipt, minted over the machine that writes it and the number of its commit there
/// (card T21), with the call and how it ended. Receipts travel: two machines that make the same core
/// commit at the same commit number (the answer to one due row, the test run of one pack) write two
/// receipts, and neither meets the other's as a row that is "no longer as expected".
// TRIAL[gate-g5-3]: the brief makes the id from the call and the end; a retried refusal and a second intent of one call end alike, so the commit's number is added to keep every receipt.
pub(super) fn receipt_id(machine: &core_base::fingerprint::Id, call: &CallId, end: ReceiptEnd, seq: u64) -> ReceiptId {
    ReceiptId::of(&[&machine.to_stored(), &call.0.to_stored(), &[end_tag(end)], &seq.to_le_bytes()])
}

pub fn receipt_key(id: &ReceiptId) -> RowKey {
    RowKey::by_id(TABLE_RECEIPT, id.0)
}

/// A receipt as stored, when the view holds it.
pub fn read_receipt(view: &dyn View, id: &ReceiptId) -> Option<Receipt> {
    view.get(&receipt_key(id))?.read()
}

/// The receipt's row, at the act's place, under the act's own stamp.
pub(super) fn row(receipt: &Receipt, stamp: &Stamp) -> (RowKey, Row) {
    let body = postcard::to_allocvec(receipt).expect("a receipt encodes: every field is plain data");
    (receipt_key(&receipt.id), Row { kind: KIND_RECEIPT, place: receipt.place, stamp: *stamp, body })
}

/// The keys a change puts or deletes, in key order, once each. A delete of a row that is not there
/// changes nothing and is not named. Entries of Memory's indexes are left out: they are made again
/// on each machine from the row they index, and a posting's key is the hash of a word of the text.
// TRIAL[gate-g5-4]: a receipt travels and names keys of rows at other places and of rows that stay on one machine; the fixed Receipt keeps no place per key, so a reader of receipts cannot be narrowed by them.
pub(super) fn changed_keys(before: &dyn View, ops: &[Op]) -> Vec<RowKey> {
    let index = core_memory::index::INDEX_PREFIX;
    let mut present: BTreeSet<RowKey> = BTreeSet::new();
    let mut gone: BTreeSet<RowKey> = BTreeSet::new();
    let mut changed = BTreeSet::new();
    for op in ops {
        match op {
            Op::Put { key, .. } => {
                present.insert(key.clone());
                gone.remove(key);
                if !key.table.is_under(&index) {
                    changed.insert(key.clone());
                }
            }
            Op::Delete { key } => {
                let there = present.contains(key) || (!gone.contains(key) && before.get(key).is_some());
                present.remove(key);
                gone.insert(key.clone());
                if there && !key.table.is_under(&index) {
                    changed.insert(key.clone());
                }
            }
            _ => {}
        }
    }
    changed.into_iter().collect()
}
