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

/// A member sets the pack's key at a row they reach with the core's verb; the pack's body reads it back; another
/// shelf keeps the default. The change is a stored row of this machine: no act is signed for it in a rooted vault.
/// Someone whose reach does not hold the row is refused, by the core's verb and through the pack's body, in the
/// word for a row that is not there.
#[test]
fn a_member_sets_a_packs_key_at_a_row_they_reach_and_the_body_reads_it_back_and_a_stranger_to_the_row_is_refused() {
    let mut vault = vault();
    // The power to set is given by name, with no role: such a Grant starts at "always ask". The Owner's row lets
    // reversible work go, so the member's set is done at once.
    vault.never_ask_for_reversible_work();
    put_shelf(&mut vault, "north");
    put_shelf(&mut vault, "south");
    let bob = vault.let_in("Bob", Some(home()));
    vault.give(Holder::person(bob.person), None, &[SET], Reach::At(home()));
    let carol = vault.let_in("Carol", Some(elsewhere()));
    vault.give(Holder::person(carol.person), None, &[SET], Reach::At(elsewhere()));

    let before: i64 = vault.done_by(Some(bob.key), verbs::LOAN_DAYS, &b"north".to_vec(), home());
    assert_eq!(before, LOAN_DAYS_DEFAULT, "nothing is set at the shelf: the key's default");
    let (output, receipt) = done(vault.call_as(&bob.key, SET_AT_ROW, &days("north", 30), home()), &SET_AT_ROW);
    assert!(!decode::<Change>(&output).signed && receipt.acts.is_empty(), "a value at a pack's row is a stored row: nothing is signed");
    let after: i64 = vault.done_by(Some(bob.key), verbs::LOAN_DAYS, &b"north".to_vec(), home());
    assert_eq!((after, loan_days(&mut vault, "south")), (30, LOAN_DAYS_DEFAULT), "the body reads the value at its row, and the other shelf's is the default");
    let read: ValueInForce = vault.done_by(Some(bob.key), READ_AT_ROW, &at("north"), home());
    assert_eq!(read.value, Value::Int(30), "the core's own read at the row gives it too");

    let by_the_verb = refused(vault.call_as(&carol.key, SET_AT_ROW, &days("north", 1), elsewhere()));
    assert_eq!(by_the_verb.word.as_str(), "setting.no_row_there", "a row beyond the caller's reach is not there");
    let through_the_body = refused(vault.call_as(&carol.key, verbs::LOAN_DAYS, &b"north".to_vec(), elsewhere()));
    assert_eq!(through_the_body.word.as_str(), "setting.no_row_there", "nor is it given to her act through the pack's body");
    // The Owner is shown every row of a world he acts in, and still writes a value at a row only from an act made at
    // the row's OWN place: not from a place that holds it. From another world the row is not there for his act.
    let nook = Place { relationship: Axis::One(Id::of(Purpose::new("proofs.example_packs"), &[b"a nook"])), ..home() };
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: b"nook".to_vec(), note: "the shelf in the nook".into() }, nook);
    let from_the_place_around_it = refused(vault.owner_answer(SET_AT_ROW, &days("nook", 5), home()));
    assert_eq!(from_the_place_around_it.word.as_str(), "gate.outside_the_place", "a write at a row from an act at a place that holds the row's");
    done(vault.owner_answer(SET_AT_ROW, &days("nook", 5), nook), &SET_AT_ROW);
    let from_another_world = refused(vault.owner_answer(SET_AT_ROW, &days("north", 5), elsewhere()));
    assert_eq!(from_another_world.word.as_str(), "setting.no_row_there", "a write at a row from an act in another world");
    assert_eq!(loan_days(&mut vault, "north"), 30, "the refused set changed nothing");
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

/// A value at a row leaves with its row, in the commit by which the row leaves: after the pack's own delete a
/// shelf made again under the same key reads the default, and after the Owner's erase no stored value is left.
#[test]
fn a_value_at_a_row_leaves_with_its_row_and_a_row_made_again_reads_the_default() {
    let mut vault = vault();
    put_shelf(&mut vault, "north");
    done(vault.owner_answer(SET_AT_ROW, &days("north", 30), home()), &SET_AT_ROW);
    assert_eq!((loan_days(&mut vault, "north"), stored_values(&mut vault)), (30, 1));

    let () = vault.owner(verbs::DROP_SHELF, &BareArgs { key: b"north".to_vec(), note: String::new() }, home());
    assert_eq!(stored_values(&mut vault), 0, "the stored value left in the commit that deleted its row");
    put_shelf(&mut vault, "north");
    assert_eq!(loan_days(&mut vault, "north"), LOAN_DAYS_DEFAULT, "the shelf made again reads the default, not the old shelf's value");

    done(vault.owner_answer(SET_AT_ROW, &days("north", 21), home()), &SET_AT_ROW);
    assert_eq!(stored_values(&mut vault), 1);
    vault.erase(&shelf("north"), home());
    assert_eq!(stored_values(&mut vault), 0, "the erase of the row took the value at it");
}

/// A row of ANOTHER KIND put over the key of a row that holds a value takes that row away as a delete does: the
/// value leaves in that commit, and a shelf made again under the key (the crate dropped first) reads the default.
#[test]
fn a_value_at_a_row_leaves_when_a_row_of_another_kind_is_put_over_its_key() {
    let mut vault = vault();
    put_shelf(&mut vault, "north");
    done(vault.owner_answer(SET_AT_ROW, &days("north", 30), home()), &SET_AT_ROW);
    assert_eq!((loan_days(&mut vault, "north"), stored_values(&mut vault)), (30, 1));
    let () = vault.owner(verbs::CRATE_OVER_SHELF, &BareArgs { key: b"north".to_vec(), note: "a crate".into() }, home());
    assert_eq!(stored_values(&mut vault), 0, "the stored value left in the commit that put another kind over its row");
    let () = vault.owner(verbs::DROP_SHELF, &BareArgs { key: b"north".to_vec(), note: String::new() }, home());
    put_shelf(&mut vault, "north");
    assert_eq!(loan_days(&mut vault, "north"), LOAN_DAYS_DEFAULT, "the shelf made again reads the default, not the old shelf's value");
}

/// A risky Setting is changed by the Owner or under a Grant of the Owner's that names it, at a row as at every
/// place: a pack that calls the core's verb inside the Owner's own call is judged at the door as every holder on
/// the way is, and without such a Grant its change is refused. The Owner's own change goes.
#[test]
fn a_pack_on_the_way_does_not_change_a_risky_key_at_a_row_inside_the_owners_call() {
    let (caller, caller_body) = calling(SET_AT_ROW);
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(caller.clone(), caller_body));
    vault.install(&library::declaration());
    vault.install(&caller);
    // The calling pack holds the power to set and the read that shows it the shelf, so only the key's mark stands
    // in its way.
    vault.give(pack_holder(&calling_pack::PACK), None, &[SET, powers::READ], Reach::Vault);
    put_shelf(&mut vault, "north");
    let marked = vault.owner_answer(MOVE_MARK, &MarkMove { key: KEY_LOAN_DAYS, to: SetBy::Risky }, vault_place());
    vault.done_or_confirmed(marked, &MOVE_MARK);

    let own = vault.owner_answer(SET_AT_ROW, &days("north", 30), home());
    vault.done_or_confirmed(own, &SET_AT_ROW);
    assert_eq!(loan_days(&mut vault, "north"), 30, "the Owner's own change of the risky key at the row");
    let called: Called = vault.owner(calling_pack::CALL, &days("north", 5), home());
    assert_eq!(called.refused.as_deref(), Some("setting.risky_needs_owner"), "the pack's change inside the Owner's call: {called:?}");
    assert_eq!(loan_days(&mut vault, "north"), 30, "the refused change left the value");
}
