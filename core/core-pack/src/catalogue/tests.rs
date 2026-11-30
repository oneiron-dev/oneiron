//! PK12 and PK1 across replacement and replay: a pack's source rows stay readable and a replay lands nothing new.
use super::{install, read_row, replace};
use crate::declaration::{BodyForm, Declaration};
use crate::tests::{apply, notes, place, refused_with, store_with_core};
use crate::words;
use core_base::register::Name;
use core_rows::store::{Batch, Draft, RowKey};

fn coded() -> Declaration {
    let mut d = notes();
    d.body = BodyForm::Compiled;
    d
}

#[test]
fn pk12_a_replaced_declaration_stays_while_rows_of_its_kinds_remain_and_a_replay_lands_nothing_new() {
    let (store, mut w) = store_with_core();
    let first = coded();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    // A row of its kind lands (a test run, or an import of the pack's rows).
    let note = RowKey::new(Name::new("notes.note"), b"n1".to_vec());
    apply(&mut w, Batch::new().put(Draft::of(note, Name::new("notes.note"), place(), &"hello".to_string())));
    let mut second = first.clone();
    second.words.error_words.push(Name::new("notes.other"));
    apply(&mut w, replace(&store.snapshot(), &second, place()).expect("replaces").1);
    let (_, row) = read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row");
    assert_eq!(row.choice.pin, second.pin());
    assert!(row.held.contains_key(&first.content_hash()), "the bytes the row of notes.note is read by stay (PK1)");
    // A replay of the same replacement, or of the first install, lands nothing and rolls nothing back.
    assert_eq!(replace(&store.snapshot(), &second, place()).expect("a replay").1, Batch::new());
    refused_with(install(&store.snapshot(), &first, place()), words::ALREADY_INSTALLED);
    assert_eq!(install(&store.snapshot(), &second, place()).expect("a replay of the install in force").1, Batch::new());
}

#[test]
fn pk12_a_replaced_candidate_with_no_rows_of_its_kinds_is_not_kept() {
    let (store, mut w) = store_with_core();
    let first = coded();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    let mut second = first.clone();
    second.words.error_words.push(Name::new("notes.other"));
    apply(&mut w, replace(&store.snapshot(), &second, place()).expect("replaces").1);
    let (_, row) = read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row");
    assert_eq!(row.held.keys().collect::<Vec<_>>(), vec![&second.content_hash()]);
}

#[test]
fn fp4_a_row_that_files_a_declarations_bytes_under_another_hash_is_not_read_by_that_hash() {
    let (store, mut w) = store_with_core();
    let first = notes();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    let (_, mut row) = read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row");
    row.declaration(&first.content_hash()).expect("the bytes the pin was made of read");
    let mut other = first.clone();
    other.words.error_words.push(Name::new("notes.other"));
    row.held.insert(first.content_hash(), other.encode());
    refused_with(row.declaration(&first.content_hash()), words::DECLARATION_UNREADABLE);
}
