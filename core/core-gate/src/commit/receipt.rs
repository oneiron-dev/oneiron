//! The receipt row (DESIGN.md 3.10: "who, when, on what basis, what changed"; GA-1): its id, its
//! row, and the list of keys it names.

use crate::kinds::{KIND_RECEIPT, KIND_RECEIPT_OF_ARRIVAL, TABLE_RECEIPT, TABLE_RECEIPT_OF_ARRIVAL};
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

/// The id of a receipt (card T21, its last pass): minted from the machine that writes it, the call, how
/// it ended, and which receipt of that call with that end it is on this machine. Nothing a reader may
/// not see is in it: not the Store's commit number, so two vaults that differ by a hidden write give
/// the same ids. Receipts travel: two machines that make the same core commit write two receipts, and
/// neither meets the other's as a row that is "no longer as expected".
// TRIAL[gate-g5-3]: a retried refusal and a second intent of one call end alike; they are told apart by their number among the receipts of that call and end that `before` holds, where the trial used the commit's number.
pub(super) fn receipt_id(before: &dyn View, machine: &core_base::fingerprint::Id, call: &CallId, end: ReceiptEnd) -> ReceiptId {
    let nth = |n: u32| ReceiptId::of(&[&machine.to_stored(), &call.0.to_stored(), &[end_tag(end)], &n.to_le_bytes()]);
    let mut n = 0;
    while before.get(&key_for(&nth(n), end)).is_some() {
        n += 1;
    }
    nth(n)
}

/// The key of a receipt that travels (every end but `Received`).
pub fn receipt_key(id: &ReceiptId) -> RowKey {
    RowKey::by_id(TABLE_RECEIPT, id.0)
}

/// Where a receipt with this end is kept: the receipt of an arrival has a kind and a table of its own, which
/// stay on this machine (card T21); every other receipt travels.
fn key_for(id: &ReceiptId, end: ReceiptEnd) -> RowKey {
    match end {
        ReceiptEnd::Received => RowKey::by_id(TABLE_RECEIPT_OF_ARRIVAL, id.0),
        _ => receipt_key(id),
    }
}

/// A receipt as stored, when the view holds it: one that travels, or this machine's receipt of an arrival.
pub fn read_receipt(view: &dyn View, id: &ReceiptId) -> Option<Receipt> {
    view.get(&receipt_key(id)).or_else(|| view.get(&key_for(id, ReceiptEnd::Received)))?.read()
}

/// Every receipt this machine holds: those that travel, then its own receipts of arrivals.
pub fn every_receipt(view: &dyn View) -> Vec<Receipt> {
    [TABLE_RECEIPT, TABLE_RECEIPT_OF_ARRIVAL].iter().flat_map(|table| view.scan(table, b"")).filter_map(|(_, row)| row.read()).collect()
}

/// The receipt's row, at the act's place, under the act's own stamp.
pub(super) fn row(receipt: &Receipt, stamp: &Stamp) -> (RowKey, Row) {
    let body = postcard::to_allocvec(receipt).expect("a receipt encodes: every field is plain data");
    let kind = if receipt.end == ReceiptEnd::Received { KIND_RECEIPT_OF_ARRIVAL } else { KIND_RECEIPT };
    (key_for(&receipt.id, receipt.end), Row { kind, place: receipt.place, stamp: *stamp, body })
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_rows::scope::{Moment, Place};

    /// A view that holds the receipts named and nothing else, at any commit number.
    struct Holding(Vec<ReceiptId>, u64);

    impl View for Holding {
        fn get(&self, key: &RowKey) -> Option<Row> {
            let id = Id::of(Purpose::new("test.gate.receipt"), &[b"x"]);
            let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
            self.0.iter().any(|r| &receipt_key(r) == key).then(|| Row { kind: KIND_RECEIPT, place: Place::whole_world(id), stamp, body: Vec::new() })
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            self.1
        }
    }

    /// Card T21: a receipt's id names nothing a reader may not see. The same call ending the same way on
    /// the same machine has the same id whatever the Store's commit number is; a second receipt of that
    /// call and end is told apart from the first; another machine's receipt of the same call is another id.
    #[test]
    fn t21_a_receipts_id_does_not_count_the_stores_commits() {
        let machine = Id::of(Purpose::new("test.gate.receipt"), &[b"a machine"]);
        let other = Id::of(Purpose::new("test.gate.receipt"), &[b"another machine"]);
        let call = CallId::of(&[b"a call"]);
        let first = receipt_id(&Holding(Vec::new(), 3), &machine, &call, ReceiptEnd::Refused);
        assert_eq!(first, receipt_id(&Holding(Vec::new(), 900), &machine, &call, ReceiptEnd::Refused), "a hidden commit changes no id");
        let second = receipt_id(&Holding(vec![first], 3), &machine, &call, ReceiptEnd::Refused);
        assert_ne!(first, second, "a retried refusal leaves a receipt of its own");
        assert_ne!(first, receipt_id(&Holding(Vec::new(), 3), &other, &call, ReceiptEnd::Refused), "two machines' receipts of one core commit do not meet");
        assert_ne!(first, receipt_id(&Holding(Vec::new(), 3), &machine, &call, ReceiptEnd::Applied));
    }

    /// Card T21: the receipt of an arrival is a row of the local kind `gate.receipt_of_arrival`, declared to stay
    /// on one machine; every other receipt is a row of the kind `gate.receipt`, which travels.
    #[test]
    fn t21_the_receipt_of_an_arrival_is_a_row_of_a_kind_that_stays_on_one_machine() {
        let id = Id::of(Purpose::new("test.gate.receipt"), &[b"x"]);
        let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
        let holder = core_decls::grant::Holder::person(core_people::PersonId(id));
        let receipt = |end| Receipt {
            id: ReceiptId(id),
            call: CallId::of(&[b"a call"]),
            verb: Name::new("gate.receive"),
            actor: holder,
            for_whom: holder,
            place: Place::whole_world(id),
            at: Moment(1),
            machine: id,
            under: Vec::new(),
            end,
            word: None,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: None,
        };
        let travels = |kind: &Name| crate::kinds::kinds().into_iter().find(|k| &k.name == kind).expect("the Gate declares the kind").travels();
        let (key, arrival) = row(&receipt(ReceiptEnd::Received), &stamp);
        assert_eq!((key.table.clone(), arrival.kind.clone()), (TABLE_RECEIPT_OF_ARRIVAL, KIND_RECEIPT_OF_ARRIVAL));
        assert!(!travels(&arrival.kind), "the receipt of an arrival stays on its machine");
        let (key, applied) = row(&receipt(ReceiptEnd::Applied), &stamp);
        assert_eq!((key.table.clone(), applied.kind.clone()), (TABLE_RECEIPT, KIND_RECEIPT));
        assert!(travels(&applied.kind), "a receipt travels");
    }
}
