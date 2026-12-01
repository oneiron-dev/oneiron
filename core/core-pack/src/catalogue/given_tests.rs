//! PK1 at the door: liveness is a fact the Gate computes on the whole moment and hands in. A body's narrowed view that
//! shows no row of a kind does not make the removal or the replace drop the bytes those rows are read by.
use super::{grant_counts, install, live_held_for, read_body, remove, remove_given, replace, replace_given, row_key, signed_give_came_with};
use crate::declaration::{BodyForm, Declaration};
use crate::tests::{apply, notes, place, store_with_core};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::store::{Batch, Draft, RowKey, Want};

fn coded() -> Declaration {
    let mut d = notes();
    d.body = BodyForm::Compiled;
    d
}

fn written_row(batch: &Batch, pack: &Name) -> Option<super::CatalogueRow> {
    batch.wants.iter().find_map(|w| match w {
        Want::Put(d) if d.key == row_key(pack) => read_body(&d.body),
        _ => None,
    })
}

#[test]
fn pk1_the_removal_and_the_replace_judge_liveness_on_the_facts_handed_in_not_on_a_narrowed_view() {
    let (store, mut w) = store_with_core();
    let first = coded();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    // The narrowed view: the catalogue row, and no row of the pack's kind in sight.
    let narrowed = store.snapshot();
    let note = RowKey::new(Name::new("notes.note"), b"n1".to_vec());
    apply(&mut w, Batch::new().put(Draft::of(note, Name::new("notes.note"), place(), &"imported".to_string())));
    let facts = live_held_for(&store.snapshot(), &first.name).expect("the whole moment reads");
    assert!(facts.contains(&first.content_hash()));
    // The removal on the facts keeps a removed row with the bytes; on the narrowed view alone it would delete them.
    let kept = remove_given(&narrowed, &first.name, &facts, place()).expect("removes");
    let row = written_row(&kept.batch, &first.name).expect("the removed row stays");
    assert!(row.held.contains_key(&first.content_hash()));
    assert!(written_row(&remove(&narrowed, &first.name, place()).expect("removes"), &first.name).is_none());
    // The replace on the facts keeps the replaced bytes.
    let mut second = first.clone();
    second.words.error_words.push(Name::new("notes.other"));
    let (row, _) = replace_given(&narrowed, &second, &facts, place()).expect("replaces");
    assert!(row.held.contains_key(&first.content_hash()));
    assert!(!replace(&narrowed, &second, place()).expect("replaces").0.held.contains_key(&first.content_hash()));
}

/// Card T13: the Grant a signed give made is recorded, after signing, in the same batch, against the hash the row has
/// chosen; it counts only once that hash is in force.
#[test]
fn t13_the_signed_give_is_recorded_against_the_chosen_hash_in_the_same_batch() {
    let (store, _) = store_with_core();
    let decl = coded();
    let grant = Id::of(Purpose::new("test.world"), &[b"give"]);
    let (_, batch) = install(&store.snapshot(), &decl, place()).expect("installs");
    let row = written_row(&signed_give_came_with(batch, &decl.name, grant), &decl.name).expect("the row is written");
    assert_eq!(row.came_with.get(&grant), Some(&decl.content_hash()));
    assert!(!grant_counts(&row, grant), "a candidate's Grant is inert");
    assert_eq!(signed_give_came_with(Batch::new(), &decl.name, grant), Batch::new(), "a batch with no row is as it was");
}
