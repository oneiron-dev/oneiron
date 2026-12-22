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
use crate::types::ReceiptId;
use core_machine::MachineId;
use core_replica::{Outcome, Taken, Unit};
use core_rows::store::{Expected, Op, Row, RowKey, Stamp, View};
use core_secret::SignatureVerdict;

/// True for a unit that carries a row of the numbers. Such units are judged after the others of a receive: the
/// receipts that prove them, and a hand-over that says whose they are, may come with them.
pub(super) fn carries_a_number(unit: &Unit) -> bool {
    matches!(unit, Unit::Row(c) if model_numbers::tables().contains(&c.key.table))
}

/// False for a row of the numbers that `from` hands over and that does not count, or changes nothing here.
pub(super) fn counts(gate: &Gate, view: &dyn View, unit: &Unit, from: MachineId) -> bool {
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
    let its_own = from.0 == c.row.stamp.machine || signed(gate, view, &c.row.stamp, &numbering);
    from == issuers.now || (issuers.wrote(&c.row.stamp) && its_own)
}

/// True when the receipt `stamp` names as its basis is the one of the commit that wrote all of `numbering`, by the
/// signature of the machine `stamp` names.
fn signed(gate: &Gate, view: &dyn View, stamp: &Stamp, numbering: &[RowKey]) -> bool {
    let Some(receipt) = read_receipt(view, &ReceiptId(stamp.basis)) else {
        return false;
    };
    let same = (receipt.machine, receipt.at) == (stamp.machine, stamp.when);
    same && numbering.iter().all(|key| receipt.changed.contains(key))
        && matches!(
            receipt_verdict(view, &gate.folded, &receipt),
            ReceiptJudged::By(SignatureVerdict::Dual(_))
                | ReceiptJudged::PlacesNotHere(SignatureVerdict::Dual(_))
        )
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
    use crate::kinds::model_numbers::{outranks, tables};
    use core_base::fingerprint::{Id, Purpose};
    use core_rows::scope::Moment;
    use core_rows::store::{Draft, Row, RowKey, Stamp};
    use proofs_harness::proptest::collection::vec;
    use proofs_harness::proptest::prelude::{Just, Strategy, any};
    use proofs_harness::{Held, claim, hold};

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
}
