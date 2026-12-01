//! A pack's row that goes with the erase of the PERSON it is about (the fan-out's need SLATE-CR-2), through the
//! Gate: the pack's kind declares `goes_with(&[people.person])` and keys its row by the person's id. The Owner
//! erases the person with the core's own verb; nothing by hand.

use super::library::{self, BareArgs, kinds, verbs};
use super::{home, vault_place};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use proofs_host::{Build, Vault};

/// The promise "an erase of a person takes what was kept about that person": two members each have a shelf kept
/// under their id, and one shelf is about no one. After the Owner's erase of the first member the Store holds no
/// shelf under that member's id; the other member's shelf and the shelf about no one stand.
#[test]
fn a_packs_row_kept_under_a_persons_id_goes_with_the_erase_of_that_person_and_no_other_row_does() {
    let mut declaration = library::declaration();
    for kind in declaration.kinds.iter_mut().filter(|kind| kind.name == kinds::SHELF) {
        kind.goes_with = vec![Name::new("people.person")];
    }
    let mut vault = Vault::open(Build::default().with_pack(declaration.clone(), library::body_of(declaration.clone())));
    vault.install(&declaration);
    let (bob, ann) = (vault.let_in("Bob", Some(home())).person.0, vault.let_in("Ann", Some(home())).person.0);
    let shelf_of = |person: Id| [person.to_stored().as_slice(), b"/shelf"].concat();
    let about_no_one = b"a shelf about no one".to_vec();
    for key in [shelf_of(bob), shelf_of(ann), about_no_one.clone()] {
        let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key, note: "a shelf".into() }, home());
    }
    let shelves = |vault: &mut Vault| -> Vec<Vec<u8>> {
        let keys = vault.stored_rows().into_iter().filter(|(key, row)| key.table == kinds::SHELF && !row.body.is_empty()).map(|(key, _)| key.key).collect();
        vault.reopen();
        keys
    };
    assert_eq!(shelves(&mut vault).len(), 3);

    vault.erase(&RowKey::by_id(TABLE_ENTITY, bob), vault_place());
    let left = shelves(&mut vault);
    assert!(!left.contains(&shelf_of(bob)), "the shelf kept under the erased member's id went with the member");
    assert!(left.contains(&shelf_of(ann)) && left.contains(&about_no_one), "the other member's shelf and the shelf about no one stand");
}
