//! A Setting at a row (need G80), from a pack's seat: the `library` pack's key takes a value at one shelf.

use super::library::{self, BareArgs, KEY_LOAN_DAYS, LOAN_DAYS_DEFAULT, kinds, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use super::{home, vault_place};
use core_gate::core_body::part_a::setting::{Change, MOVE_MARK, MarkMove, READ_AT_ROW, RowSlot, RowSlotValue, SET, SET_AT_ROW, ValueInForce};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::SetBy;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use proofs_host::calling_pack::{self, Called, calling};
use proofs_host::{Build, Vault, decode, done, refused};

fn shelf(name: &str) -> RowKey {
    RowKey::new(kinds::SHELF, name.as_bytes().to_vec())
}

fn put_shelf(vault: &mut Vault, name: &str) {
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: name.as_bytes().to_vec(), note: format!("the {name} shelf") }, home());
}

fn at(name: &str) -> RowSlot {
    RowSlot { key: KEY_LOAN_DAYS, kind: kinds::SHELF, row: shelf(name), person: None }
}

fn days(name: &str, value: i64) -> RowSlotValue {
    RowSlotValue { at: at(name), value: Value::Int(value) }
}

/// The value in force at a shelf, read by the pack's body through the contract.
fn loan_days(vault: &mut Vault, name: &str) -> i64 {
    vault.owner(verbs::LOAN_DAYS, &name.as_bytes().to_vec(), home())
}

fn stored_values(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.iter().filter(|(key, row)| key.table == Name::new("setting.value") && proofs_host::holds(&row.body, KEY_LOAN_DAYS.as_str().as_bytes())).count()
}

/// The second reading's door: a person's OWN value at a row is answered through a pack's body to that person's act
/// and to nobody else's. Before the mend the contract's read answered Bob's own value to Dan's act.
#[test]
fn a_persons_own_value_at_a_row_is_read_through_a_body_by_that_person_and_by_nobody_else() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    put_shelf(&mut vault, "north");
    let bob = vault.let_in("Bob", Some(home()));
    vault.give(Holder::person(bob.person), None, &[SET], Reach::At(home()));
    let dan = vault.let_in("Dan", Some(home()));
    let own = RowSlotValue { at: RowSlot { person: Some(bob.person.0), ..at("north") }, value: Value::Int(7) };
    done(vault.call_as(&bob.key, SET_AT_ROW, &own, home()), &SET_AT_ROW);
    let asked = (b"north".to_vec(), bob.person.0);
    let his: i64 = vault.done_by(Some(bob.key), verbs::LOAN_DAYS_OF_PERSON, &asked, home());
    assert_eq!(his, 7, "his own value, read by his own act");
    let by_another = refused(vault.call_as(&dan.key, verbs::LOAN_DAYS_OF_PERSON, &asked, home()));
    assert_eq!(by_another.word.as_str(), "gate.outside_the_place", "another person's own value is not answered to Dan's act: {}", by_another.why);
    let shelf_wide: i64 = vault.done_by(Some(dan.key), verbs::LOAN_DAYS, &b"north".to_vec(), home());
    assert_eq!(shelf_wide, LOAN_DAYS_DEFAULT, "the shelf's own value stays readable by everyone who reaches the shelf");
}
