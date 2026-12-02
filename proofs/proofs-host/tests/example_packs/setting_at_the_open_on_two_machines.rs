//! Setting's rows at the open (`core_setting::projection_at_open`, called in the open's upkeep), through two base
//! hosts of one rooted vault: a machine whose build learns a pack's key after the Owner's signed value of it arrived.

use super::library::{self, body_of};
use core_gate::core_body::part_a::setting::{READ, ValueInForce};
use core_setting::{SettingPlace, ValueRow, value_row_key};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::Version;
use proofs_host::{Build, Vault};

/// A key a later build of the `library` pack declares: a cap whose default is 4, kept at the vault and travelling.
const RENEWALS: Name = Name::new("library.renewals_cap");

/// The `library` pack of a later build: the same pack with one more key, at a later version.
fn later_library() -> Build {
    let mut d = library::declaration();
    d.version = Version::new(0, 2, 0);
    d.keys.push(KeyDecl::new(RENEWALS, Value::Int(4), Value::Int(0), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault]));
    Build::default().with_pack(d.clone(), body_of(d))
}

/// The value in force at the vault, read by the Owner with `setting.read` on the vault's first machine.
fn in_force(vault: &mut Vault) -> Value {
    let read: ValueInForce = vault.owner(READ, &RENEWALS, core_vault::log::log_place());
    read.value
}

/// The stored row of the key at the vault on a machine, as Setting reads it there (a second machine's own calls
/// are its machine's, which holds no Grant to read). The vault is closed for the look and opened again.
fn row_at_vault(vault: &mut Vault) -> Option<ValueRow> {
    let key = value_row_key(&RENEWALS, &SettingPlace::Vault);
    let row = vault.stored_rows().into_iter().find(|(k, _)| *k == key).map(|(_, row)| row.read().expect("a row of setting.value reads"));
    vault.reopen();
    row
}

/// The door: `Gate::open` of the second machine of a vault, under a build that learned a pack's key. The promise
/// (SG-1, Setting's rows at the open): the Owner's signed value of that key, set on the first machine and taken in
/// by the second while its build did not know the key, is in force on the second from its first open under the
/// build that declares it, as on the first, and the open's one commit writes nothing more at a second open.
#[test]
fn a_signed_value_of_a_key_the_second_machines_build_learns_later_is_in_force_there_from_its_next_open() {
    let mut first = super::memory_from_a_body::vault();
    let mut second = first.pair_a_second_machine();
    first.build = later_library();
    first.reopen();
    let set = first.set_signed(None, RENEWALS, Value::Int(2));
    first.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
    assert_eq!(in_force(&mut first), Value::Int(2), "on the machine where the Owner set it");
    let set_there = row_at_vault(&mut first).expect("the first machine holds the row of the signed value");
    first.exchange_with(&mut second);
    second.build = later_library();
    second.reopen();
    assert_eq!(row_at_vault(&mut second), Some(set_there), "on the second machine, from its first open under the later build");
    let rows = second.stored_rows();
    second.reopen();
    assert_eq!(second.stored_rows(), rows, "a later open under the same build writes nothing more");
}
