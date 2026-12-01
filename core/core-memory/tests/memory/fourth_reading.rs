//! The doors the reading of the third mend found open, each proved shut.

use super::body_moves::human;
use super::erased_with::{PERSON, declared, register, vault};
use super::third_reading::{put, under};
use core_base::register::Name;
use core_memory::*;
use core_rows::store::View;

/// The door: an erase of a row that is GONE takes what the kind its mark KEPT declares. When the register in
/// force does not hold that kind (its pack removed, the kind renamed, a machine without the pack) nothing
/// declared was taken, and a row under the key outlived the erase. A kept kind the register does not hold
/// counts as no kind kept: what every kind of the row's table declares goes, too much rather than too little.
#[test]
fn an_erase_of_a_gone_row_takes_what_every_kind_of_its_table_declares_when_its_kept_kind_is_not_in_the_register() {
    let (mut v, r, _, _) = vault();
    let (_, batch) = delete_with(&v.view(), &register(declared()), &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    v.apply(&human(20), batch);
    assert!(matches!(mark_of(&v.view(), &r.person), Some(Mark::Deleted { kind: Some(kind), .. }) if kind == PERSON), "the mark keeps the kind");
    let late = under(&r.person, b"/late");
    put(&mut v, 21, &late);

    // The register in force when the erase is asked: the person's kind was renamed, and declares what it declared.
    let renamed = |mut kind: core_rows::store::KindDecl| {
        if kind.name == PERSON {
            kind.name = Name::new("people.human");
        }
        kind
    };
    let in_force = register(declared().into_iter().map(renamed).collect());
    assert!(in_force.get(&PERSON).is_none(), "the kept kind is not in the register");
    let (statement, batch) = erase_taken_with(&v.view(), &in_force, &human(30), &r.person).expect("the erase");
    assert!(statement.keys().contains(&late), "the row under the gone row's key is in the statement");
    v.apply(&human(30), batch);
    assert!(v.view().get(&late).is_none(), "no row under the key outlives the erase");
    assert!(v.view().get(&r.other_voiceprint).is_some(), "another person's row stays");
}
