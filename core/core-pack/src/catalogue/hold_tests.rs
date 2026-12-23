//! The hold of code until its own tests pass, as the Owner's Setting (PK-2, PK-3), and CF-13 at install: one name and
//! version stand for one hash.
use super::{PackState, Verdict, WORK_REBUILD_VERB_TABLE, carry_give, install_given, read_row, record_verdict};
use crate::declaration::{Version};
use crate::tests::{apply, installer, mail, notes, place, refused_with, store_with_core};
use crate::words;
use core_base::register::Name;
use core_rows::store::{Batch, Want};

fn owed(batch: &Batch) -> Vec<Name> {
    batch.wants.iter().filter_map(|w| match w { Want::Owe { work, .. } => Some(work.clone()), _ => None }).collect()
}

/// The verdict of the test run on code already in force is recorded and read as on a candidate (PK-2); a failed one
/// switches nothing off, and the pack keeps what its install gave it. A verdict on another hash is refused.
#[test]
fn a_verdict_on_code_in_force_is_recorded_and_a_failed_one_switches_nothing_off() {
    let (store, mut w) = store_with_core();
    let m = mail(Version::new(1, 0, 0));
    let (_, batch) = install_given(&store.snapshot(), &m, false, place()).unwrap();
    apply(&mut w, carry_give(batch, &m, installer(), true));
    let other = Verdict { hash: notes().content_hash(), passed: false };
    refused_with(record_verdict(&store.snapshot(), &m.name, other, place()), words::VERDICT_FOR_OTHER_HASH);
    let failed = Verdict { hash: m.content_hash(), passed: false };
    let batch = record_verdict(&store.snapshot(), &m.name, failed, place()).expect("the verdict is recorded");
    assert!(!owed(&batch).contains(&WORK_REBUILD_VERB_TABLE), "nothing in force changes");
    apply(&mut w, batch);
    let (_, row) = read_row(&store.snapshot(), &m.name).unwrap().unwrap();
    assert_eq!((row.state, row.verdict), (PackState::Active, Some(failed)));
    assert!(row.gives.contains_key(&m.content_hash()), "the give its install carried stays");
    let passed = Verdict { passed: true, ..failed };
    apply(&mut w, record_verdict(&store.snapshot(), &m.name, passed, place()).unwrap());
    assert_eq!(read_row(&store.snapshot(), &m.name).unwrap().unwrap().1.verdict, Some(passed));
}
