//! The four tests every pack owes (the guide, part 6).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::ActInput;
use pack_code_verification::forms::{ListArgs, RaiseArgs, Rung, StatementRef, encode};
use pack_code_verification::{PACK, body, declaration, verbs, words};
use proofs_host::{Build, Vault, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("pack_code_verification.tests");

fn repository_project() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a repository's project"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another project"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// Every verb of this pack reads its place from the input's frame: the frame names the repository's project.
fn at<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: encode(args), ..ActInput::default() }
}

fn list_args() -> ListArgs {
    ListArgs { repository: Id::of(TEST, &[b"repository"]), tree: Some(Id::of(TEST, &[b"tree"])) }
}

fn raise_args(from: Rung) -> RaiseArgs {
    let statement = StatementRef { file: "src/merge.rs".into(), line: 3, symbol: "merge_rows_commute".into(), text_digest: [1; 32] };
    RaiseArgs { repository: Id::of(TEST, &[b"repository"]), statement, from, cap: "stand-in cap of one hour".into() }
}

/// Rows of this pack's own in the store: none, ever (it keeps no kind).
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("verification.") || row.kind.as_str().starts_with("verification.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    rows
}

/// Installed with the core's verb and one tick, nothing by hand; its verbs answer through the Gate. With no
/// `merge-queue` and no `tasks` in this build, the list says the tree is not checked here, a raise from a proof is
/// refused by the ladder, and a raise from a test is refused at its nested `tasks.create`: nothing is written.
#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = installed();
    let place = repository_project();
    let listed = refused(vault.owner_frame(verbs::LIST, at(&list_args(), place), place));
    assert_eq!(listed.word, words::NOT_CHECKED_HERE, "{listed:?}");
    let top = refused(vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Proof), place), place));
    assert_eq!(top.word, words::NOT_ONE_RUNG_UP);
    let up = refused(vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Test), place), place));
    assert_eq!(up.word.as_str(), "gate.no_such_verb", "the ladder lets it through; the nested call is what refuses: {up:?}");
    assert!(up.why.contains("tasks.create"), "{up:?}");
    let mut lean = raise_args(Rung::Specification);
    lean.statement.file = "proofs/Merge.lean".into();
    assert_eq!(refused(vault.owner_frame(verbs::RAISE, at(&lean, place), place)).word, words::NO_ADAPTER, "no adapter of this build reads a Lean file");
    assert!(rows_of_the_pack(&mut vault).is_empty());
}

/// Closed, reopened and ticked: the same answers, once, and no row of the pack's own.
#[test]
fn close_reopen_and_tick_give_the_same_answers_once() {
    let mut vault = installed();
    let place = repository_project();
    let before = refused(vault.owner_frame(verbs::LIST, at(&list_args(), place), place)).word;
    vault.reopen();
    let receipts = vault.ticks(3);
    assert!(receipts.iter().all(|r| !r.verb.as_str().starts_with("verification.")), "nothing of the pack runs by itself: {receipts:?}");
    let after = refused(vault.owner_frame(verbs::LIST, at(&list_args(), place), place)).word;
    assert_eq!(before, after);
    assert!(rows_of_the_pack(&mut vault).is_empty());
}

/// A person with no Grant is refused at the repository's project; a member whose reach is another project, who holds
/// the pack's powers there, is refused at the repository's project. Neither gets a word of a statement.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = installed();
    let place = repository_project();
    let gus = vault.let_in("Gus", None).key;
    let no_grant = refused(vault.call(Some(gus), verbs::LIST, at(&list_args(), place), place));
    assert_eq!(no_grant.word, core_grant::words::MISSING_POWER);
    let mia = vault.let_in("Mia", Some(elsewhere())).key;
    let other_place = refused(vault.call(Some(mia), verbs::LIST, at(&list_args(), place), place));
    assert_eq!(other_place.word, core_grant::words::MISSING_POWER, "her reach is not the repository's project");
    let raise = refused(vault.call(Some(mia), verbs::RAISE, at(&raise_args(Rung::Test), place), place));
    assert_eq!(raise.word, core_grant::words::MISSING_POWER);
}

/// The pack keeps no row, so an erase has nothing of its own to reach: with the body switched off, the store holds no
/// row of a table or kind of this pack's, and no row holds the words of a statement the pack was handed.
#[test]
fn an_erase_reaches_everything_with_the_body_switched_off() {
    let mut vault = installed();
    let place = repository_project();
    let _ = vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Test), place), place);
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    assert!(rows_of_the_pack(&mut vault).is_empty());
    let held = vault.tables_holding(b"merge_rows_commute");
    assert!(held.is_empty(), "tables that hold the statement's name: {held:?}");
}
