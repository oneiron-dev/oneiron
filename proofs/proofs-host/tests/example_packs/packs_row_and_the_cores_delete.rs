//! A pack's rows are removed and archived by the pack's own verbs (the packs' need COMP-CC3): the core's
//! `memory.delete`, `memory.delete_own` and `memory.archive` leave a row of a pack's OWN TABLE alone, whoever
//! asks. A row in Memory's own content tables stays as it was. Through the base host in a rooted vault: install, call.

use super::library::{self, BareArgs, PageArgs, kinds, verbs};
use super::memory_from_a_body::vault;
use super::home;
use core_gate::core_body::part_a::memory::{DELETE, DELETE_OWN};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::{Vault, refused};

fn about(key: &RowKey) -> ActInput {
    ActInput { place: Some(home()), args: postcard::to_allocvec(key).expect("plain data"), ..ActInput::default() }
}

fn stands(vault: &mut Vault, key: &RowKey) -> bool {
    let stands = vault.stored_rows().into_iter().any(|(stored, row)| &stored == key && !row.body.is_empty());
    vault.reopen();
    stands
}

/// The door compliance met: a member who wrote a row of a pack's OWN TABLE through the pack's verb takes it out
/// with the core's "delete one's own", which the Member role holds. It is refused with a word that names the kind's
/// pack, for the member and for the Owner's `memory.delete` alike, and the row stands. The pack's own verb is the
/// way, and it removes the row.
#[test]
fn the_cores_delete_leaves_a_row_of_a_packs_own_table_alone_and_the_packs_verb_removes_it() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let _: () = vault.done_by(Some(bob.key), verbs::PUT_SHELF, &BareArgs { key: b"rule".to_vec(), note: "in force".into() }, home());
    let shelf = RowKey::new(kinds::SHELF, b"rule".to_vec());
    assert!(stands(&mut vault, &shelf), "the member's row of the pack's own table is there");

    let by_the_member = refused(vault.call(Some(bob.key.clone()), DELETE_OWN, about(&shelf), home()));
    assert_eq!(by_the_member.word.as_str(), "gate.row_of_a_packs_kind", "a member's delete of one's own: {by_the_member}");
    assert!(by_the_member.why.contains(library::PACK.as_str()), "the refusal names the pack whose verbs are the way: {by_the_member}");
    let by_the_owner = refused(vault.owner_frame(DELETE, about(&shelf), home()));
    assert_eq!(by_the_owner.word.as_str(), "gate.row_of_a_packs_kind", "the Owner's delete through the core's verb: {by_the_owner}");
    assert!(stands(&mut vault, &shelf), "the row stands");

    let _: () = vault.done_by(Some(bob.key), verbs::DROP_SHELF, &BareArgs { key: b"rule".to_vec(), note: String::new() }, home());
    assert!(!stands(&mut vault, &shelf), "the pack's own verb removes it");
}

/// The other side, "Memory's own content tables stay as they are": a member's page is a record of a kind the
/// pack declared, in Memory's own table. It is the member's content: their delete of one's own through the core's
/// verb removes it, as before.
#[test]
fn a_record_of_a_packs_kind_in_memorys_own_table_is_still_its_writers_to_delete() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let page: Id = vault.done_by(Some(bob.key), verbs::ADD_PAGE, &PageArgs { text: "the member's own page".into() }, home());
    let key = record_key(RecordId(page));
    assert!(stands(&mut vault, &key), "the page is there");
    let answer = vault.call(Some(bob.key.clone()), DELETE_OWN, about(&key), home());
    vault.done_or_confirmed(answer, &DELETE_OWN);
    assert!(!stands(&mut vault, &key), "the member's own page is deleted through the core's verb");
}

/// Need FOLD-OWN-ROW-DELETE: a pack's own verb takes a row of its own plain table away through Memory's move
/// (`MemoryCalls::delete_own_kind`). The move answers the delete with its delete mark, a row of Memory's table; the
/// Gate takes the mark as Memory's own making, as for Memory's delete of a content row, and the row is gone.
#[test]
fn a_packs_own_plain_row_goes_by_memorys_delete_with_its_mark() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let _: () = vault.done_by(Some(bob.key.clone()), verbs::PUT_SHELF, &BareArgs { key: b"rule".to_vec(), note: "in force".into() }, home());
    let shelf = RowKey::new(kinds::SHELF, b"rule".to_vec());
    assert!(stands(&mut vault, &shelf), "the member's row of the pack's own table is there");
    let _: () = vault.done_by(Some(bob.key), verbs::DROP_SHELF_BY_MEMORY, &BareArgs { key: b"rule".to_vec(), note: String::new() }, home());
    assert!(!stands(&mut vault, &shelf), "Memory's delete through the pack's verb removes it");
}
