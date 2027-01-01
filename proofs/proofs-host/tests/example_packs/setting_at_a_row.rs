//! A Setting at a row (need G80), from a pack's seat: the `library` pack's key takes a value at one shelf.

use super::home;
use super::library::{BareArgs, KEY_LOAN_DAYS, LOAN_DAYS_DEFAULT, kinds, verbs};
use super::memory_from_a_body::vault;
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use proofs_host::{done, refused};

#[test]
fn a_persons_own_value_at_a_row_is_read_through_a_body_by_that_person_and_by_nobody_else() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let key = b"north".to_vec();
    let shelf = BareArgs {
        key: key.clone(),
        note: "the north shelf".into(),
    };
    let () = vault.owner(verbs::PUT_SHELF, &shelf, home());
    let bob = vault.let_in("Bob", Some(home()));
    vault.give(Holder::person(bob.person), None, &[SET], Reach::At(home()));
    let dan = vault.let_in("Dan", Some(home()));
    let at = RowSlot {
        key: KEY_LOAN_DAYS,
        kind: kinds::SHELF,
        row: RowKey::new(kinds::SHELF, key.clone()),
        person: Some(bob.person.0),
    };
    let own = RowSlotValue {
        at,
        value: Value::Int(7),
    };
    done(
        vault.call_as(&bob.key, SET_AT_ROW, &own, home()),
        &SET_AT_ROW,
    );
    let asked = (key.clone(), bob.person.0);
    let his: i64 = vault.done_by(Some(bob.key), verbs::LOAN_DAYS_OF_PERSON, &asked, home());
    assert_eq!(his, 7, "his own value, read by his own act");
    let by_another = refused(vault.call_as(&dan.key, verbs::LOAN_DAYS_OF_PERSON, &asked, home()));
    assert_eq!(
        by_another.word.as_str(),
        "gate.outside_the_place",
        "another person's own value is not answered to Dan's act: {}",
        by_another.why
    );
    let shelf_wide: i64 = vault.done_by(Some(dan.key), verbs::LOAN_DAYS, &key, home());
    assert_eq!(
        shelf_wide, LOAN_DAYS_DEFAULT,
        "the shelf's own value stays readable by everyone who reaches the shelf"
    );
}
