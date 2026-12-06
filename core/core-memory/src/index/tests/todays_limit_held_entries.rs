//! TODAY'S LIMIT, for the served floor's run 4 (design of record D11): the index fill copies a held row's words into
//! entries (postings, the word document, the text entry) that name NO readers. Run 4 gives each entry the readers of
//! the row it read; this test then changes to its new condition.

use super::*;
use core_rows::readers::Readers;
use core_rows::store::Want;

#[test]
fn todays_limit_run_4_an_index_entry_of_a_held_row_names_no_readers() {
    let (store, mut w) = Store::open_in_memory();
    let row = key(&NOTE, "held");
    let held = core_rows::store::Draft::of(row.clone(), NOTE, world(), &"the heron nests by the marsh".to_string()).with_readers(Some(Readers::named([id("member-a")])));
    apply(&mut w, Batch::new().put(held)).expect("the held row lands");
    let batch = entries_for(&store.snapshot(), &doc(&row, world(), 1, 0, "the heron nests by the marsh", &[]), &ALL);
    let entries: Vec<_> = batch.wants.iter().filter_map(|w| match w {
        Want::Put(d) => Some(d),
        _ => None,
    }).collect();
    assert!(!entries.is_empty(), "the fill writes entries that hold the row's words");
    assert!(entries.iter().all(|d| d.readers.is_none()), "today: no entry names the held row's readers (run 4 sets them)");
}
