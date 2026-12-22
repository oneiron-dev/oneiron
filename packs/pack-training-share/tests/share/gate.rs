//! The parts of the brief's section 6 that can pass on the core as it is, through the base host and the real Gate.
//! Each test is named as what it proves; a sentence that needs more is NOT PASSED in `NOTES.md`, with its need.

use crate::harness::*;
use pack_training_share::declaration::defaults::LOOK_MS;
use pack_training_share::forms::{Assembled};
use pack_training_share::{verbs, words};

/// Sentence 8, its first half: with `share.on` on and no filter there (the pack `model` is not installed), the job
/// runs, assembles nothing, and its receipt ends in `share.withheld_no_filter` (`Answer::ending_in`).
#[test]
fn with_no_filter_there_nothing_is_assembled() {
    let mut vault = vault();
    owner_turns_it_on(&mut vault);
    let report = vault.tick_after(LOOK_MS);
    assert_eq!(job_words(&report), vec![Some(words::WITHHELD_NO_FILTER)], "{report:?}");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let withheld: Assembled = vault.owner(verbs::ASSEMBLE, &(), home());
    assert_eq!((withheld.batch, withheld.word), (None, words::WITHHELD_NO_FILTER));
    assert_eq!(pack_rows(&mut vault), 0);
}
