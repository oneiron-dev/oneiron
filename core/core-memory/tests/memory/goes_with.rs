//! A pack's row that goes with the erase of the PERSON it is about (the fan-out's need SLATE-CR-2): the pack's kind
//! declares `goes_with(&[people.person])` and keys its row by the person; the core's kind names no pack's kind.
//! The reach is `erased_with`'s, asked from the other side: only rows of the declaring kind, only under the
//! erased row's own key.

use super::body_moves::{Vault, human, whole};
use super::erased_with::{PERSON, register};
use core_base::register::Name;
use core_memory::*;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};

/// A plain table of the pack "charters", keyed by the person its row is about, declared as going with a person.
const CHARTER: Name = Name::new("charters.charter");
/// A plain table of the same pack that declares nothing.
const DRAFT: Name = Name::new("charters.draft");

fn in_force() -> Vec<KindDecl> {
    let person = KindDecl::new(PERSON, TABLE_ENTITY, Shape::Entity { document: None });
    let charter = KindDecl::new(CHARTER, CHARTER, Shape::Table).goes_with(&[PERSON]);
    kinds().into_iter().chain([person, charter, KindDecl::new(DRAFT, DRAFT, Shape::Table)]).collect()
}

/// Two persons, each with a charter and a draft keyed by the person.
fn vault() -> (Vault, [RowKey; 2], [RowKey; 2], [RowKey; 2]) {
    let mut v = Vault::new();
    let person_kind = in_force().into_iter().find(|kind| kind.name == PERSON).unwrap();
    let persons = ["act-1/ann", "act-1/bo"].map(|origin| {
        let id = entity_id(&PERSON, origin.as_bytes());
        let batch = put_entity(&v.view(), &person_kind, &human(10), id, whole(), &EntityBody::new(PERSON, "a person"), &[]).expect("a person");
        v.apply(&human(10), batch);
        entity_key(id)
    });
    let under = |table: Name, person: &RowKey| RowKey::new(table, [person.key.as_slice(), b"/own"].concat());
    let charters = [under(CHARTER, &persons[0]), under(CHARTER, &persons[1])];
    let drafts = [under(DRAFT, &persons[0]), under(DRAFT, &persons[1])];
    let mut batch = Batch::new();
    for (key, kind) in charters.iter().map(|key| (key, CHARTER)).chain(drafts.iter().map(|key| (key, DRAFT))) {
        batch = batch.put(Draft::of(key.clone(), kind, whole(), &"bytes of the pack's own".to_string()));
    }
    v.apply(&human(11), batch);
    (v, persons, charters, drafts)
}

/// The promise "an erase of a person takes what was kept about that person": the erase and the delete of a person
/// reach the row of a kind that declares it goes with a person, under that person's key, and nothing else: not the
/// other person's row, not a row of a kind that declares nothing. With the declaration out of force nothing goes.
#[test]
fn a_row_of_a_kind_that_goes_with_a_person_is_reached_by_the_erase_and_the_delete_of_that_person_alone() {
    let (mut v, persons, charters, drafts) = vault();
    let kinds = register(in_force());
    let (erased, batch) = erase_taken_with(&v.view(), &kinds, &human(20), &persons[0]).expect("the first person is erased");
    assert_eq!(erased.keys(), [persons[0].clone(), charters[0].clone()], "the person, then the charter kept under the person's key");
    v.apply(&human(20), batch);
    assert!(v.view().get(&charters[0]).is_none(), "the charter went with its person");
    assert!(v.view().get(&charters[1]).is_some() && v.view().get(&drafts[0]).is_some(), "the other person's charter stands, and so does a row of a kind that declares nothing");

    // The twin: a delete follows the same declaration.
    let (deleted, _) = delete_with(&v.view(), &kinds, &human(30), &persons[1], DeleteCause::Asked).expect("the second person is deleted");
    assert_eq!(deleted.keys(), [persons[1].clone(), charters[1].clone()]);
    // A register in which the pack's kind is not in force takes nothing of it.
    let without = register(in_force().into_iter().filter(|kind| kind.name != CHARTER).collect());
    let (alone, _) = delete_with(&v.view(), &without, &human(30), &persons[1], DeleteCause::Asked).expect("the delete");
    assert_eq!(alone.keys(), [persons[1].clone()], "a kind that is not in force declares nothing");
}
