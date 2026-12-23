//! The short numbers that arrive (row home-issues-vault-ids-at-tick): a machine takes those of the one machine that
//! gives them, and no other's.
//!
//! The stamp of an arriving row is only what its sender says. So a row of the numbers counts when the machine that
//! gives them hands it over, when a machine that gave them hands over its own, or when the receipt it names as its
//! basis says so: signed by the machine of the stamp, and naming every row of that numbering. What does not count is
//! passed over as a row known already: the full id serves until the number comes from where it may.
//!
//! The later stamp decides nothing here. A row that never counted gives way to one that does. Of two that count the
//! one given first stands ([`model_numbers::outranks`]), and a high water only rises. So a home whose store was put
//! back to an older state takes its own numbers back from its peers, and every copy ends with the same rows.

use crate::Gate;
use crate::commit::{ReceiptJudged, read_receipt, receipt_verdict};
use crate::kinds::model_numbers;
use crate::tick::model_ids::Issuers;
use crate::types::{Receipt, ReceiptId};
use core_machine::MachineId;
use core_replica::{Outcome, Taken, Unit};
use core_rows::store::{Expected, Op, Row, RowKey, Stamp, View};
use core_secret::SignatureVerdict;
use std::cell::RefCell;
use std::collections::BTreeMap;

/// True for a unit that carries a row of the numbers. Such units are judged after the others of a receive: the
/// receipts that prove them, and a hand-over that says whose they are, may come with them.
pub(super) fn carries_a_number(unit: &Unit) -> bool {
    matches!(unit, Unit::Row(c) if model_numbers::tables().contains(&c.key.table))
}

/// The receipts that rows of the numbers name as their basis, each read and judged once in a run of a receive, however
/// many numbers its commit gave; `None` for one that proves nothing. A run comes to its numbers last, so no row it lays
/// after the first of them is one of a receipt, and what was judged holds until the run ends.
#[derive(Default)]
pub(super) struct Judged(RefCell<BTreeMap<ReceiptId, Option<Receipt>>>);

/// False for a row of the numbers that `from` hands over and that does not count, or changes nothing here.
pub(super) fn counts(
    gate: &Gate,
    view: &dyn View,
    judged: &Judged,
    unit: &Unit,
    from: MachineId,
) -> bool {
    let Unit::Row(c) = unit else { return true };
    if !carries_a_number(unit) {
        return true;
    }
    let Some(issuers) = Issuers::of(view, &gate.folded.machine) else {
        return false;
    };
    let Some(numbering) = model_numbers::written_with(&c.key, &c.row) else {
        return false;
    };
    let stands = |held: Row| issuers.wrote(&held.stamp) && !model_numbers::outranks(&c.row, &held);
    if view.get(&c.key).is_some_and(stands) {
        return false;
    }
    let stamp = &c.row.stamp;
    let its_own = from.0 == stamp.machine || judged.signed(gate, view, stamp, &numbering);
    from == issuers.now || (issuers.wrote(stamp) && its_own)
}

impl Judged {
    /// True when the receipt `stamp` names as its basis is the one of the commit that wrote all of `numbering`, by the
    /// signature of the machine `stamp` names.
    fn signed(&self, gate: &Gate, view: &dyn View, stamp: &Stamp, numbering: &[RowKey]) -> bool {
        let id = ReceiptId(stamp.basis);
        let mut judged = self.0.borrow_mut();
        let receipt = judged.entry(id).or_insert_with(|| proved(gate, view, &id));
        receipt.as_ref().is_some_and(|receipt| {
            let named = |key| receipt.changed.binary_search(key).is_ok();
            (receipt.machine, receipt.at) == (stamp.machine, stamp.when)
                && numbering.iter().all(named)
        })
    }
}

/// The receipt `id` where the machine it names signed it. Of what changed it names the rows of the numbers alone, in
/// key order.
fn proved(gate: &Gate, view: &dyn View, id: &ReceiptId) -> Option<Receipt> {
    let mut receipt = read_receipt(view, id)?;
    let by_its_machine = gate.with_mldsa87(|| {
        matches!(
            receipt_verdict(view, &gate.folded, &receipt),
            ReceiptJudged::By(SignatureVerdict::Dual(_))
                | ReceiptJudged::PlacesNotHere(SignatureVerdict::Dual(_))
        )
    });
    let numbers = model_numbers::tables();
    receipt.changed.retain(|key| numbers.contains(&key.table));
    by_its_machine.then_some(receipt)
}

/// Replica's answer for a row of the numbers that counts: it lands over the row held, whichever stamp is later.
pub(super) fn landing(view: &dyn View, unit: &Unit, mut taken: Taken) -> Taken {
    let Unit::Row(c) = unit else { return taken };
    let Some(held) = view.get(&c.key) else {
        return taken;
    };
    if !carries_a_number(unit) || taken.outcome != Outcome::Unchanged || held == c.row {
        return taken;
    }
    let held = Expected::Version(held.version());
    taken.batch = std::mem::take(&mut taken.batch).expect(c.key.clone(), held);
    let (key, row) = (c.key.clone(), c.row.clone());
    taken.carried.push(Op::Put { key, row });
    taken.outcome = Outcome::Applied;
    taken
}

#[cfg(test)]
mod tests {
    use super::{Judged, counts};
    use crate::kinds::TABLE_RECEIPT_LINE;
    use crate::kinds::model_numbers::{outranks, tables};
    use crate::receive::tests::{fixture, me, t, world, write};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_grant::Reach;
    use core_replica::{CarriedRow, MergeRule, Unit};
    use core_rows::scope::Moment;
    use core_rows::store::{Batch, Draft, Row, RowKey, Stamp, View};
    use core_store::Snapshot;
    use proofs_harness::proptest::collection::vec;
    use proofs_harness::proptest::prelude::{Just, Strategy, any};
    use proofs_harness::{Held, claim, hold};
    use std::cell::Cell;

    /// What one commit wrote at a key, a high water or half of a pair, under the stamp of that commit alone.
    fn row(high_water: bool, (number, when, nth): (u64, u64, u8)) -> Row {
        let parts = [&number.to_le_bytes()[..], &when.to_le_bytes(), &[nth]];
        let id = Id::of(Purpose::new("test.gate.model_ids"), &parts);
        let when = Moment(when);
        let [high, _, short] = tables();
        let place = crate::open::vault_place();
        let draft = if high_water {
            Draft::in_form(RowKey::new(high.clone(), "rc"), high, place, &number)
        } else {
            let word = format!("rc{number}");
            Draft::in_form(RowKey::new(short.clone(), "a thing"), short, place, &word)
        };
        let (who, basis, machine) = (id, id, id);
        let stamp = Stamp {
            who,
            when,
            basis,
            machine,
        };
        draft.expect("a row encodes").stamped(&stamp).1
    }

    /// The rows some commits wrote at one key, all of them such as count, come to two copies in two orders. The same
    /// row stands on both in the end, and of high waters it is the highest.
    fn two_orders_end_with_the_same_row() -> Held {
        let commits = (any::<bool>(), vec((1..4u64, 0..4u64, 0..3u8), 1..6));
        let cases = commits.prop_flat_map(|(high_water, commits)| {
            let other = Just(commits.clone()).prop_shuffle();
            (Just(high_water), Just(commits), other)
        });
        hold("H2 two copies", cases, |(high_water, one, other)| {
            let stands = |commits: &[_]| {
                let rows = commits.iter().map(|commit| row(high_water, *commit));
                rows.reduce(|held, row| if outranks(&row, &held) { row } else { held })
            };
            let held = stands(&one);
            claim(held == stands(&other), "two orders end with two rows")?;
            let number = held.and_then(|row| row.read_in_form::<u64>().ok());
            let highest = one.iter().map(|(number, ..)| *number).max();
            claim(!high_water || number == highest, "a high water went down")
        })
    }

    proofs_harness::join!(h2_the_numbers_that_count_converge: two_orders_end_with_the_same_row());

    /// The store of the machine that gave the numbers of a commit, as another holds it before they come: without them.
    /// It counts how often the lines of a receipt are read.
    struct BeforeTheNumbers {
        rows: Snapshot,
        lines_read: Cell<usize>,
    }

    impl View for BeforeTheNumbers {
        fn get(&self, key: &RowKey) -> Option<Row> {
            let to_come = tables().contains(&key.table);
            self.rows.get(key).filter(|_| !to_come)
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            let of_a_receipt = usize::from(*table == TABLE_RECEIPT_LINE);
            self.lines_read.set(self.lines_read.get() + of_a_receipt);
            self.rows.scan(table, prefix)
        }
        fn seq(&self) -> u64 {
            self.rows.seq()
        }
    }

    /// A commit gives many numbers under one receipt. A run that takes them from a machine that never gave any judges
    /// that receipt once. Judged for each number, a commit of many rows would cost the square of them.
    #[test]
    fn the_receipt_of_many_numbers_is_judged_once() {
        let mut f = fixture(true, Reach::Vault);
        let stated = f.a.state_this_machines_keys(t(40));
        stated.unwrap_or_else(|r| panic!("A states its keys: {r}"));
        let note = Name::new("notes.note");
        let notes = (0..20u8).fold(Batch::new(), |notes, n| {
            let key = RowKey::new(note.clone(), [n]);
            let place = world(&format!("world {n}"));
            notes.put(Draft::of(key, note.clone(), place, &"a note"))
        });
        let receipt = write(&mut f.a, &f.o, "notes in twenty worlds", notes, 50).receipt;
        let view = BeforeTheNumbers {
            rows: f.a.store.snapshot(),
            lines_read: Cell::new(0),
        };
        let numbers = receipt.changed.iter();
        let numbers = numbers.filter(|key| tables().contains(&key.table));
        let as_sent = |key: &RowKey| {
            let row = view.rows.get(key).expect("the commit put the row");
            let row = CarriedRow::new(key.clone(), row, MergeRule::LaterStamp, Vec::new());
            Unit::Row(row)
        };
        let units: Vec<Unit> = numbers.map(as_sent).collect();
        assert!(units.len() > 40, "two rows for each world, and more");

        let (run, sender) = (Judged::default(), me(&f.b));
        let count = |unit: &Unit| counts(&f.a, &view, &run, unit, sender);
        assert!(count(&units[0]), "the receipt proves the first number");
        let once = view.lines_read.get();
        assert!(units.iter().all(count), "it proves every number it names");
        let again = view.lines_read.get() - once;
        assert!(once > 0 && again == 0, "it is read {again} times more");
    }
}
