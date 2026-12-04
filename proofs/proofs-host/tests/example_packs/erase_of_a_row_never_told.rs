//! An ERASE is told to a pack that hears the row's kind whether or not the pack was told of the row before (the
//! packs' need VOL-HEARD-ERASE), from a pack's seat: a note from before the pack's install, erased after it. A
//! plain delete of such a row stays untold.

use super::heard_change::{build, heard_in, put};
use super::library::{self, BareArgs, verbs};
use super::{home, labels, shelf_watch};
use core_pack_api::decls::grant::HolderKind;
use proofs_host::{Build, Vault};

/// The promise "a pack that hears a kind is told of every erase of a row of it": two notes are written before the
/// hearing pack is installed, so it is told of neither. The Owner erases one: the pack's entry runs once for it
/// (a row that is gone is told with its key alone), not again, and no told mark of the row is left.
#[test]
fn the_erase_of_a_note_from_before_the_hearing_packs_install_is_told_to_it_once() {
    let mut vault = Vault::open(build());
    vault.install(&proofs_test_client::declaration());
    let (older, _stays) = (put(&mut vault, None, "an older note"), put(&mut vault, None, "another older note"));
    vault.install(&labels::declaration());
    assert_eq!(heard_in(&vault.ticks(8)), 0, "the pack is told nothing of the rows from before its install");
    let receipts = vault.erase(&older, home());
    assert_eq!(heard_in(&receipts), 1, "the erase of a note the pack was never told of is told to it: {receipts:?}");
    assert_eq!(heard_in(&vault.ticks(8)), 0, "and told once");
    let marks = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "gate.heard").count();
    assert_eq!(marks, 0, "no told mark of the erased row is left");
}

/// What stays as it is: a plain delete of a row the pack was never told of is not told to it.
#[test]
fn a_plain_delete_of_a_shelf_from_before_the_hearing_packs_install_is_not_told() {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(shelf_watch::declaration(), shelf_watch::body()));
    vault.install(&library::declaration());
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: b"old".to_vec(), note: "books".into() }, home());
    vault.install(&shelf_watch::declaration());
    vault.ticks(8);
    let () = vault.owner(verbs::DROP_SHELF, &BareArgs { key: b"old".to_vec(), note: String::new() }, home());
    let receipts = vault.ticks(8);
    assert!(!receipts.iter().any(|r| r.verb == shelf_watch::HEARD && r.actor.kind == HolderKind::Pack), "a plain delete of a row never told is not told: {receipts:?}");
}
