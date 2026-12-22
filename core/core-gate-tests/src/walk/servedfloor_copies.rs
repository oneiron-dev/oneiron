//! The served floor, run 1's short mend, through the real Gate: the copies of a row the first sweep missed keep the
//! row's readers. Here: a bring-in through the verb `replica.import` of an archive (version 2) that holds a row with
//! readers lands, and the row it keeps aside keeps its readers.

use super::bench::*;
use super::readers_on_two_machines::{held_contact, put_held, three_terms};
use core_rows::store::View;

/// A memory read's answer serves no row's readers (persons' ids, a roster's id) to its caller until the commit's judge
/// of run 2 says who may see them; the row in the store keeps them.
#[test]
fn servedfloor_a_memory_reads_answer_names_no_readers_of_a_held_row() {
    use crate::core_body::part_a::memory::{KindSelection, SeenRow};
    let f = Folders::new();
    let mut a = start_a(&f);
    let (key, draft) = held_contact();
    put_held(&mut a, draft, 4_000);
    let me = owner(&a);
    let one: Option<SeenRow> = done_as(call(&mut a, me, "read", "memory.read_row", &key, home(), at(5_000)));
    let one = one.expect("the Owner reads the row");
    assert_eq!((one.row.readers, one.row.kind), (None, core_memory::KIND_CONTACT));
    let by_kind: Vec<SeenRow> = done_as(call(&mut a, me, "by kind", "memory.read_by_kind", &KindSelection { kind: core_memory::KIND_CONTACT, limit: 0 }, home(), at(5_001)));
    assert!(!by_kind.is_empty() && by_kind.iter().all(|s| s.row.readers.is_none()), "no row of the answer names its readers");
    assert_eq!(a.store.snapshot().get(&key).and_then(|r| r.readers), Some(three_terms()), "the stored row keeps them");
}
