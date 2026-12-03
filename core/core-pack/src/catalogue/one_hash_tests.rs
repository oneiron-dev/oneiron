//! CF-13 at every door that brings a hash under a name and version (install, replace, upgrade, accept of an upgrade),
//! and the order of the test runs a row owes (card T13, PK-2): the hash in force first.
use super::{PackState, Verdict, accept_upgrade_given, install_given, pins_owed_a_test_run, read_row, record_verdict, remove, replace, upgrade};
use crate::declaration::{Declaration, Version};
use crate::tests::{apply, mail, place, refused_with, store_with_core};
use crate::words;
use core_base::register::Name;

fn changed(d: &Declaration) -> Declaration {
    let mut d = d.clone();
    d.words.receipt_words.push(Name::new("mail.changed"));
    d
}

/// The reading's replace path: 1.0.0 A in force, removed, installed again as a candidate with the hold on; a replace
/// by 1.0.0 B is refused, so B never comes into force where A was. A candidate that never stood stays free to change.
#[test]
fn cf_13_a_replace_after_a_reinstall_into_a_candidate_keeps_the_hash_of_the_version() {
    let (store, mut w) = store_with_core();
    let a = mail(Version::new(1, 0, 0));
    apply(&mut w, install_given(&store.snapshot(), &a, false, place()).unwrap().1);
    apply(&mut w, remove(&store.snapshot(), &a.name, place()).unwrap());
    let (row, batch) = install_given(&store.snapshot(), &a, true, place()).unwrap();
    assert_eq!(row.state, PackState::Candidate);
    apply(&mut w, batch);
    refused_with(replace(&store.snapshot(), &changed(&a), place()), words::ALREADY_INSTALLED);
    let mut newer = changed(&a);
    newer.version = Version::new(1, 0, 1);
    let (row, batch) = replace(&store.snapshot(), &newer, place()).expect("another version replaces it");
    apply(&mut w, batch);
    assert_eq!(row.choice.pin, newer.pin());
    let mut other = newer.clone();
    other.words.error_words.push(Name::new("mail.other"));
    let (row, _) = replace(&store.snapshot(), &other, place()).expect("a candidate that never stood is free to change");
    assert_eq!(row.state, PackState::Candidate);
}

/// The reading's upgrade path: 1.0.0 A, removed, 1.0.1 C, removed, 1.0.0 A again; an upgrade to 1.0.1 D is refused;
/// C itself comes back as the upgrade and is accepted.
#[test]
fn cf_13_an_upgrade_to_a_version_that_stood_for_another_hash_is_refused() {
    let (store, mut w) = store_with_core();
    let (a, c) = (mail(Version::new(1, 0, 0)), mail(Version::new(1, 0, 1)));
    for d in [&a, &c] {
        apply(&mut w, install_given(&store.snapshot(), d, false, place()).unwrap().1);
        apply(&mut w, remove(&store.snapshot(), &d.name, place()).unwrap());
    }
    apply(&mut w, install_given(&store.snapshot(), &a, false, place()).unwrap().1);
    refused_with(upgrade(&store.snapshot(), &changed(&c), place()), words::ALREADY_INSTALLED);
    apply(&mut w, upgrade(&store.snapshot(), &c, place()).expect("the hash 1.0.1 stood for comes back").1);
    apply(&mut w, accept_upgrade_given(&store.snapshot(), &a.name, true, false, place()).expect("accepted"));
    assert_eq!(read_row(&store.snapshot(), &a.name).unwrap().unwrap().1.pin_in_force(), Some(c.pin()));
}

/// Card T13, PK-2: code in force with the hold off and upgraded before its first tick owes two runs, the hash in force
/// first; its verdict leaves the upgrade's run owed, and the upgrade's leaves none.
#[test]
fn the_code_in_force_owes_its_test_run_before_the_upgrade_beside_it() {
    let (store, mut w) = store_with_core();
    let (m1, m2) = (mail(Version::new(1, 0, 0)), mail(Version::new(1, 1, 0)));
    apply(&mut w, install_given(&store.snapshot(), &m1, false, place()).unwrap().1);
    apply(&mut w, upgrade(&store.snapshot(), &m2, place()).unwrap().1);
    let owed = || pins_owed_a_test_run(&read_row(&store.snapshot(), &m1.name).unwrap().unwrap().1);
    assert_eq!(owed(), vec![m1.pin(), m2.pin()]);
    apply(&mut w, record_verdict(&store.snapshot(), &m1.name, Verdict { hash: m1.content_hash(), passed: false }, place()).unwrap());
    assert_eq!(owed(), vec![m2.pin()], "a failed verdict is a verdict: the code in force owes no second run");
    apply(&mut w, record_verdict(&store.snapshot(), &m1.name, Verdict { hash: m2.content_hash(), passed: true }, place()).unwrap());
    assert_eq!(owed(), Vec::new());
}
