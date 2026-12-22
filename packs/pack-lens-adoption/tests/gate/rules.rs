//! The rules a second reading asked for, one test each: the intent (its place, its bounds, its erase, also while a
//! fill is held), the proposer that lasts and the one lens names, a clear's undo, the whole file compared, the
//! actions compared, and a generator for each slot.

use super::*;

#[test]
fn a_generated_file_with_the_same_reads_and_layout_and_other_words_is_offered_and_the_same_file_is_unchanged() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    let Regenerated::Offered { version: base, .. } = regen(&mut vault, line, "the base view") else { panic!("offered") };
    let base = offered(&mut vault, base);
    selected_by(&mut vault, &other, &base, None);
    assert_eq!(regen(&mut vault, line, "the base view"), Regenerated::Unchanged { version: base.version, generator: generator::PACK }, "the whole file again");
    let Regenerated::Offered { version: edit, layout_only: true, added: 0, removed: 0, .. } = regen(&mut vault, line, "a copy edit") else { panic!("other words in the same layout are a new version") };
    assert_ne!(edit, base.version);
}
