//! A receipt read on ANOTHER machine is judged by trusted pins (the owner's ruling ENC-SWITCH-SIGNATURES; the
//! outside reading of the signatures' second run, its first line): the signature travels with the receipt's head,
//! and the reader takes the signer's keys from its own fold, never from the signature row.

use super::bench::*;
use super::item_04_machines::bench_b::*;
use crate::commit::{ReceiptJudged, every_receipt, receipt_verdict};
use crate::Gate;
use core_machine::MachineId;
use core_secret::{DualSuite, SignatureVerdict};

/// What `reader` learns of the receipts that `signer` made and signed.
fn judged(reader: &Gate, signer: MachineId) -> Vec<ReceiptJudged> {
    let view = reader.store.snapshot();
    let signed = every_receipt(&view).into_iter().filter(|receipt| receipt.machine == signer.0).map(|receipt| receipt_verdict(&view, &reader.folded, &receipt));
    signed.filter(|judged| *judged != ReceiptJudged::NotSigned).collect()
}

/// The promise: a receipt travels WITH its signature, and the machine that reads it judges it by the pin the
/// signing machine stated in a signed act of its own key: `Dual` (Ed25519 + ML-DSA-87) in both directions once
/// each machine pinned its key. Before a machine pinned, its receipts are shown as "no trusted pin", never as
/// verified. The doors: a signature under another receipt's head, and pins without the pinned key, are no `Dual`.
#[test]
fn a_receipt_that_travels_is_judged_on_the_other_machine_by_the_signers_trusted_pins() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    let dual = SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87);

    // Nobody pinned yet: A's receipts reached B signed, and B shows none of them as verified.
    let unpinned = judged(&b.gate, here);
    assert!(!unpinned.is_empty() && unpinned.iter().all(|judged| *judged == ReceiptJudged::NoTrustedPin), "{unpinned:?}");

    // Each machine pins its own key; the pins travel as signed acts.
    a.state_this_machines_keys(at(4_000)).unwrap_or_else(|r| panic!("A states its keys: {r}"));
    b.gate.state_this_machines_keys(at(4_010)).unwrap_or_else(|r| panic!("B states its keys: {r}"));
    in_step(&mut a, &mut b.gate, 4_100);
    let of_a_on_b = judged(&b.gate, here);
    assert!(of_a_on_b.len() > unpinned.len() && of_a_on_b.iter().all(|judged| *judged == ReceiptJudged::By(dual)), "A's receipts on B: {of_a_on_b:?}");
    let of_b_on_a = judged(&a, m);
    assert!(!of_b_on_a.is_empty() && of_b_on_a.iter().all(|judged| *judged == ReceiptJudged::By(dual)), "B's receipts on A: {of_b_on_a:?}");

    // Stated a second time, the same keys change nothing: the same pin and the same receiving key stand on A, and
    // nothing either machine sends is refused (`in_step` asserts it).
    let (pin_before, key_before) = (a.folded.machine.signing_keys_of(&m), a.folded.machine.active_receiving_key(&m).ok());
    b.gate.state_this_machines_keys(at(4_200)).unwrap_or_else(|r| panic!("B states the same keys again: {r}"));
    in_step(&mut a, &mut b.gate, 4_300);
    assert!(pin_before.is_some() && key_before.is_some());
    assert_eq!((a.folded.machine.signing_keys_of(&m), a.folded.machine.active_receiving_key(&m).ok()), (pin_before, key_before));

    // The doors, on A, with B's trusted pins.
    let view = a.store.snapshot();
    let receipts: Vec<_> = every_receipt(&view).into_iter().filter(|receipt| receipt.machine == m.0 && crate::commit::read_receipt_signature(&view, &receipt.id).is_some()).collect();
    let signed = crate::commit::read_receipt_signature(&view, &receipts[0].id).expect("signed");
    let pins = a.folded.machine.signing_keys_of(&m).expect("B's pin counts on A");
    assert_eq!(crate::commit::verify_receipt(&receipts[0], &signed, &pins), dual);
    assert_ne!(crate::commit::verify_receipt(&receipts[0], &signed, &core_secret::SignerKeys::classical_only(pins.classical)), dual, "without the pinned key: never Dual");
    let other = every_receipt(&view).into_iter().find(|receipt| receipt.id != receipts[0].id).expect("another receipt");
    assert_eq!(crate::commit::verify_receipt(&other, &signed, &pins), SignatureVerdict::Refused, "another receipt's head");

    // The door of the lines (the second readings of the switch's join 2, MED receipt.rs:62): the keys of the lines
    // that travel are signed with the head, so a reader that holds one line fewer is told the lines are not proved.
    let travelling = |id: &crate::types::ReceiptId| core_rows::store::View::scan(&view, &crate::kinds::TABLE_RECEIPT_LINE, &id.0.to_stored());
    let with_a_line = receipts.iter().find(|receipt| !travelling(&receipt.id).is_empty()).expect("a receipt of B's with a line that travels");
    let (dropped, _) = travelling(&with_a_line.id).remove(0);
    let one_line_fewer = WithOneRowAltered { view: &view, table: crate::kinds::TABLE_RECEIPT_LINE, key: dropped.clone(), instead: None };
    assert_eq!(receipt_verdict(&view, &a.folded, with_a_line), ReceiptJudged::By(dual), "every line here");
    assert_eq!(receipt_verdict(&one_line_fewer, &a.folded, with_a_line), ReceiptJudged::LinesNotProved(dual), "a line dropped on the way");
    // The lines' kind and read class are signed too (the second readings of the switch's join 3, MED receipt.rs:72):
    // a line whose read class was changed on the way, which would narrow what a reader is shown, is not proved.
    let row = core_rows::store::View::get(&view, &core_rows::store::RowKey::new(crate::kinds::TABLE_RECEIPT_LINE, dropped.clone())).expect("the line");
    let mut line: crate::commit::ReceiptLine = row.read().expect("a line");
    line.read_class = Some(line.read_class.map_or(1, |class| class.wrapping_add(1)));
    let instead = core_rows::store::Row { body: postcard::to_allocvec(&line).expect("a line encodes"), ..row };
    let reclassed = WithOneRowAltered { view: &view, table: crate::kinds::TABLE_RECEIPT_LINE, key: dropped, instead: Some(instead) };
    assert_eq!(receipt_verdict(&reclassed, &a.folded, with_a_line), ReceiptJudged::LinesNotProved(dual), "a line's read class changed on the way");
}

/// A view with one row of one table left out (`instead` none), as a line dropped on the way would leave it, or
/// given as another row, as a line changed on the way would be.
struct WithOneRowAltered<'a> {
    view: &'a dyn core_rows::store::View,
    table: core_base::register::Name,
    key: Vec<u8>,
    instead: Option<core_rows::store::Row>,
}

impl core_rows::store::View for WithOneRowAltered<'_> {
    fn get(&self, key: &core_rows::store::RowKey) -> Option<core_rows::store::Row> {
        if key.table == self.table && key.key == self.key { self.instead.clone() } else { self.view.get(key) }
    }
    fn scan(&self, table: &core_base::register::Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        let altered = |(key, row): (Vec<u8>, core_rows::store::Row)| if *table == self.table && key == self.key { self.instead.clone().map(|row| (key, row)) } else { Some((key, row)) };
        self.view.scan(table, prefix).into_iter().filter_map(altered).collect()
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
}
