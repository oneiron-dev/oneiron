//! PK1, the record of what a kind's rows were written under: a hash leaves the record of the pins in force with its
//! bytes, and the rows imported into a candidate that never came into force are read by that candidate.
use super::tests::{a_note, coded};
use super::{install, kept_kinds, lift_hold, live_held, live_held_for, read_row, remove, remove_given, replace, row_written};
use crate::declaration::Version;
use crate::tests::{apply, place, store_with_core};

/// The order of moves the sixth run's second reader found: a pin once in force is installed again as a candidate and
/// replaced while no row of its kinds exists. Its bytes go, and its hash goes from the record with them, so the row's
/// kinds read without asking for bytes the row no longer holds.
#[test]
fn pk1_a_hash_whose_bytes_a_replace_drops_leaves_the_record_in_force_with_them() {
    let (store, mut w) = store_with_core();
    let first = coded();
    let pack = first.name.clone();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs, as a candidate").1);
    apply(&mut w, lift_hold(&store.snapshot(), &pack, place()).expect("the hold is lifted"));
    apply(&mut w, remove(&store.snapshot(), &pack, place()).expect("removes"));
    let (again, batch) = install(&store.snapshot(), &first, place()).expect("installs again");
    assert_eq!(again.in_force, vec![first.content_hash()], "the reinstall carries the record");
    apply(&mut w, batch);
    let mut second = coded();
    second.version = Version::new(2, 0, 0);
    let (row, batch) = replace(&store.snapshot(), &second, place()).expect("replaces");
    assert!(!row.held.contains_key(&first.content_hash()), "no row of its kinds: the first hash's bytes go");
    assert!(row.in_force.is_empty() && row.was_in_force().is_empty(), "and its hash with them");
    apply(&mut w, batch);
    let row = read_row(&store.snapshot(), &pack).expect("reads").expect("a row").1;
    let live = live_held(&store.snapshot(), &row).expect("reads");
    assert_eq!(kept_kinds(&row, &live).expect("reads"), Vec::new(), "no rows, nothing in force: no kind is kept");
}

/// A candidate that never came into force, a row of its kind imported, then removed: the row stays and its note is read
/// by the candidate's declaration, the one it was written under.
#[test]
fn pk1_rows_imported_into_a_candidate_are_read_by_the_candidate_after_its_removal() {
    let (store, mut w) = store_with_core();
    let candidate = coded();
    let pack = candidate.name.clone();
    apply(&mut w, install(&store.snapshot(), &candidate, place()).expect("installs, as a candidate").1);
    apply(&mut w, a_note());
    let live = live_held_for(&store.snapshot(), &pack).expect("reads");
    let removal = remove_given(&store.snapshot(), &pack, &live, place()).expect("removes");
    let removed = row_written(&removal.batch, &pack).expect("the row stays while the note does");
    assert!(removed.was_in_force().is_empty(), "the candidate never came into force");
    assert_eq!(kept_kinds(&removed, &live).expect("reads"), candidate.kinds, "the note is read as it was written");
}
