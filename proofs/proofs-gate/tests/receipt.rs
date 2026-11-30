//! Card T21: a receipt names rows by id and place and holds no content; its id is minted and made from no commit
//! number; a reader is shown the head if it may read the act's place and each line it may read, and the other
//! lines are neither shown nor counted.

use core_gate::Receipt;
use core_gate::core_body::part_a::memory::{self as memory_verbs, SeenRow, TableSelection};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{decode, encode, receipt_fields_that_differ};

/// The receipt the Owner got for the write every twin made after the hidden acts: the plain vault's, the woven one's.
fn receipts_of_the_write_after(scene: &Scene) -> (Receipt, Receipt) {
    let receipt = |told: &proofs_gate::Told| told.receipt.clone().expect("an applied write hands back its receipt");
    (receipt(&scene.write_after.plain), receipt(&scene.write_after.woven))
}

// CHOICE[T21]: the card's decision (b) is the test: a receipt's id is made from no commit number, and a reader reads the lines it may read.
/// The lines of the receipt of one write, with hidden writes woven in before it: who, where, when, on what basis
/// and what changed are the same; only the id may differ while it is made from the commit number.
#[test]
fn t21_the_lines_of_a_receipt_are_the_same_with_a_hidden_write_woven_in() {
    let scene = Scene::weave(ReaderOf::OnePlace);
    assert_eq!(scene.write_after.not_made_twice(), None, "two vaults with the same acts give the same receipt");
    let (plain, woven) = receipts_of_the_write_after(&scene);
    let differ = receipt_fields_that_differ(&plain, &woven);
    println!("\ncard T21, the receipt of the same write with hidden writes woven in before it: the fields that differ: {differ:?}; it names {} changed keys", plain.changed.len());
    assert!(differ.iter().all(|field| *field == "id"), "more than the id differs: {differ:?}");
}

/// The card: the id tells nothing.
#[test]
#[ignore = "card T21: a receipt's id is made from the call, its end and the Store's commit number (core-gate, commit/receipt.rs, `receipt_id`); the join that is missing: the commit door mints the id and keeps it with the receipt"]
fn t21_the_id_of_a_receipt_is_the_same_with_a_hidden_write_woven_in() {
    let scene = Scene::weave(ReaderOf::OnePlace);
    let (plain, woven) = receipts_of_the_write_after(&scene);
    assert_eq!(plain.id, woven.id, "the id of the receipt counts the hidden commits");
}

/// The card: a reader reads the receipts of its place, and a hidden write adds no line and no count to them.
#[test]
#[ignore = "card T21: no read shows a reader a receipt (memory.read_by_place over gate.receipt gives a reader no row); the join that is missing: receipts read as rows, the head at the act's place and each line at its row's place"]
fn t21_a_reader_reads_the_same_receipts_with_a_hidden_write_woven_in() {
    let scene = Scene::weave(ReaderOf::OnePlace);
    let asked = scene.twins.ask(&memory_verbs::READ_BY_PLACE, encode(&TableSelection { table: core_gate::kinds::TABLE_RECEIPT, limit: 0 }), scene.garden);
    assert!(asked.plain.applied, "the reader reads the receipts of its place");
    let shown: Vec<SeenRow> = decode(&asked.plain.answer[b"applied:".len()..]);
    assert!(!shown.is_empty(), "the Owner's two writes in the garden left receipts the reader may read");
    assert_eq!(asked.leak().map(|l| l.to_string()), None, "the receipts tell the reader of a hidden write");
}
