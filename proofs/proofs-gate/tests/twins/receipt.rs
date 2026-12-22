//! Card T21: a receipt names rows by id and place and holds no content; its id is minted and made from no commit
//! number; a reader is shown the head if it may read the act's place and each line it may read, and the other
//! lines are neither shown nor counted.

use core_gate::core_body::part_a::memory::{self as memory_verbs, SeenRow, TableSelection};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{decode, encode};

/// The card: a reader reads the receipts of its place, and a hidden write adds no line and no count to them.
#[test]
#[ignore = "card T21: no read shows a reader a receipt (memory.read_by_place over gate.receipt gives a reader no row); the receipt is stored as a head at the act's place and a line at each row's place, and the join that is missing is a read verb of the core that gives a caller the heads and the lines its reach covers"]
fn t21_a_reader_reads_the_same_receipts_with_a_hidden_write_woven_in() {
    let scene = Scene::weave(ReaderOf::OnePlace);
    let asked = scene.twins.ask(&memory_verbs::READ_BY_PLACE, encode(&TableSelection { table: core_gate::kinds::TABLE_RECEIPT, limit: 0 }), scene.garden);
    assert!(asked.plain.applied, "the reader reads the receipts of its place");
    let shown: Vec<SeenRow> = decode(&asked.plain.answer[b"applied:".len()..]);
    assert!(!shown.is_empty(), "the Owner's two writes in the garden left receipts the reader may read");
    assert_eq!(asked.leak().map(|l| l.to_string()), None, "the receipts tell the reader of a hidden write");
}
