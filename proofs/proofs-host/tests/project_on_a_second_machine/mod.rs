//! The door of a project on a paired machine (need LANE-N4): a project's state in force (`project.in_force`) is a
//! row each machine folds from the revisions it holds, and it never travels. A machine that holds a full copy folds
//! it when the revisions arrive, so a verb at the project's place answers there as on the first machine: for a
//! project started before the copy and for one started after it.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use proofs_test_client::forms::PutArgs;
use proofs_host::{Build, Vault};

fn put(vault: &mut Vault, key: &KeyHandle, text: &str, place: Place) -> CallAnswer {
    vault.call_as(key, proofs_test_client::verbs::PUT, &PutArgs { text: text.into() }, place)
}

/// The rows of `table` as stored (the scan closes the vault), and the vault opened again.
fn rows_of(vault: &mut Vault, table: &str) -> usize {
    let table = Name::parse(table).expect("a table's name");
    let n = vault.stored_rows().iter().filter(|(key, _)| key.table == table).count();
    vault.reopen();
    n
}

fn is_done(answer: &CallAnswer) -> bool {
    matches!(answer, CallAnswer::Done { .. })
}

#[test]
fn a_member_puts_at_a_project_on_a_paired_machine_with_a_full_copy_as_on_the_first() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    let world = Id::of(Purpose::new("proofs.host_test"), &[b"the world of two machines"]);
    let beds = vault.start_project("beds", world);
    let mia = vault.let_in("Mia", Some(beds));
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    assert_eq!(rows_of(&mut second, "project.in_force"), rows_of(&mut vault, "project.in_force"), "each machine folded every project it holds");
    let here = put(&mut vault, &mia.key, "water the beds", beds);
    assert!(is_done(&here), "her put on the first machine: {here:?}");
    let there = put(&mut second, &mia.key, "water the beds", beds);
    assert!(is_done(&there), "her put at the project's place on the second machine: {there:?}");

    // A project started on the first machine after the copy reaches the second the same way, with no reopen.
    let seeds = vault.start_project("seeds", world);
    let ben = vault.let_in("Ben", Some(seeds));
    vault.exchange_with(&mut second);
    let there = put(&mut second, &ben.key, "sow the seeds", seeds);
    assert!(is_done(&there), "his put at the later project's place on the second machine: {there:?}");
}


/// GRANT-ROW: a Grant at a project's place, given before the second machine held that place, stands in its fold at
/// the joining (the log is folded again once the project is in force there) and has its row (`grant.grant`, a view
/// of the fold that stays on one machine) as a Grant that reaches the whole vault has: at the joining and after an
/// open, not only at the next change of the Grant part.
#[test]
fn a_grant_at_a_projects_place_has_its_row_on_a_paired_machine_with_a_full_copy() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    let world = Id::of(Purpose::new("proofs.host_test"), &[b"the world of two machines"]);
    let beds = vault.start_project("beds", world);
    let mia = vault.let_in("Mia", Some(beds));
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let there = put(&mut second, &mia.key, "water the beds", beds);
    assert!(is_done(&there), "her put at the project's place on the second machine, with no open between: {there:?}");
    let first = rows_of(&mut vault, "grant.grant");
    assert_eq!(rows_of(&mut second, "grant.grant"), first, "at the joining, one row for each Grant the first machine holds");
    second.reopen();
    assert_eq!(rows_of(&mut second, "grant.grant"), first, "and after an open");
}
