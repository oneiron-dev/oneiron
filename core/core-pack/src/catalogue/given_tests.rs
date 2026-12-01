//! PK1 at the door: liveness is a fact the Gate computes on the whole moment and hands in. A body's narrowed view that
//! shows no row of a kind does not make the removal, the replace or an upgrade's going drop the bytes those rows are
//! read by. Card T13 after signing: the Grant a signed give made is recorded against the hash the give was carried for.
use super::{
    accept_upgrade, carry_give, drop_upgrade, drop_upgrade_given, grant_counts, install, live_held_for, remove, remove_given, replace,
    replace_given, replace_judged, row_written, signed_give_came_with, upgrade, upgrade_given, upgrade_judged,
};
use core_base::register::Refusal;
use crate::declaration::{BodyForm, Declaration, Version};
use crate::tests::{apply, notes, place, store_with_core};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_rows::store::{Batch, Draft, RowKey};

fn coded() -> Declaration {
    let mut d = notes();
    d.body = BodyForm::Compiled;
    d
}

fn notes_at(major: u32) -> Declaration {
    let mut d = notes();
    d.version = Version::new(major, 0, 0);
    d
}

fn asking(mut d: Declaration) -> Declaration {
    d.grant_asked.powers.insert(Name::new("notes.read"));
    d
}

fn installer() -> Holder {
    Holder::person(Id::of(Purpose::new("test.pack.give"), &[b"installer"]))
}

fn a_note() -> Batch {
    let note = RowKey::new(Name::new("notes.note"), b"n1".to_vec());
    Batch::new().put(Draft::of(note, Name::new("notes.note"), place(), &"imported".to_string()))
}

#[test]
fn pk1_the_removal_and_the_replace_judge_liveness_on_the_facts_handed_in_not_on_a_narrowed_view() {
    let (store, mut w) = store_with_core();
    let first = coded();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    // The narrowed view: the catalogue row, and no row of the pack's kind in sight.
    let narrowed = store.snapshot();
    apply(&mut w, a_note());
    let facts = live_held_for(&store.snapshot(), &first.name).expect("the whole moment reads");
    assert!(facts.contains(&first.content_hash()));
    // The removal on the facts keeps a removed row with the bytes; on the narrowed view alone it would delete them.
    let kept = remove_given(&narrowed, &first.name, &facts, place()).expect("removes");
    let row = row_written(&kept.batch, &first.name).expect("the removed row stays");
    assert!(row.held.contains_key(&first.content_hash()));
    assert!(row_written(&remove(&narrowed, &first.name, place()).expect("removes"), &first.name).is_none());
    // The replace on the facts keeps the replaced bytes.
    let mut second = first.clone();
    second.words.error_words.push(Name::new("notes.other"));
    let (row, _) = replace_given(&narrowed, &second, &facts, place()).expect("replaces");
    assert!(row.held.contains_key(&first.content_hash()));
    assert!(!replace(&narrowed, &second, place()).expect("replaces").0.held.contains_key(&first.content_hash()));
}

/// PK1: an upgrade that goes, superseded by a newer one or dropped, keeps its bytes on the facts handed in, whatever the
/// narrowed view shows; on a view with no row of its kinds the same going gives its bytes up.
#[test]
fn pk1_an_upgrade_that_goes_judges_liveness_on_the_facts_handed_in_and_with_no_rows_gives_its_bytes_up() {
    let (store, mut w) = store_with_core();
    let (first, staged, newer) = (notes_at(1), notes_at(2), notes_at(3));
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    apply(&mut w, upgrade(&store.snapshot(), &staged, place()).expect("stages").1);
    let narrowed = store.snapshot();
    apply(&mut w, a_note());
    let facts = live_held_for(&store.snapshot(), &first.name).expect("the whole moment reads");
    assert!(facts.contains(&staged.content_hash()));
    let held_after = |batch: &Batch| row_written(batch, &first.name).expect("the row is written").held;
    // Superseded by a newer upgrade.
    assert!(held_after(&upgrade_given(&narrowed, &newer, &facts, place()).expect("supersedes").1).contains_key(&staged.content_hash()));
    assert!(!held_after(&upgrade(&narrowed, &newer, place()).expect("supersedes").1).contains_key(&staged.content_hash()));
    // Dropped.
    assert!(held_after(&drop_upgrade_given(&narrowed, &first.name, &facts, place()).expect("drops")).contains_key(&staged.content_hash()));
    let gone = held_after(&drop_upgrade(&narrowed, &first.name, place()).expect("drops"));
    assert!(!gone.contains_key(&staged.content_hash()), "an upgrade with no row of its kinds takes its bytes with it");
    assert!(gone.contains_key(&first.content_hash()), "the pin's bytes stay");
}

/// The liveness, a scan of every kind's table, is asked only when something goes: a replay of a replace and an upgrade
/// with no upgrade beside the pin to supersede answer without it.
#[test]
fn the_liveness_is_asked_only_when_a_declaration_goes() {
    let (store, mut w) = store_with_core();
    let unasked = |_: &super::CatalogueRow| -> Result<_, Refusal> { panic!("the liveness was asked") };
    let first = coded();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    let (_, replay) = replace_judged(&store.snapshot(), &first, unasked, place()).expect("a replay");
    assert_eq!(replay, Batch::new());
    let (store, mut w) = store_with_core();
    apply(&mut w, install(&store.snapshot(), &notes_at(1), place()).expect("installs").1);
    upgrade_judged(&store.snapshot(), &notes_at(2), unasked, place()).expect("stages with nothing to supersede");
}

/// Card T13: the Grant a signed give made is recorded, after signing, in the same batch, against the hash the give was
/// carried for; it counts only once that hash is in force. An install's and a replace's give is for the chosen hash;
/// an upgrade's is for the upgrade beside the pin, never the pin in force.
#[test]
fn t13_the_signed_give_is_recorded_against_the_chosen_hash_in_the_same_batch() {
    let (store, mut w) = store_with_core();
    let decl = coded();
    let grant = Id::of(Purpose::new("test.world"), &[b"give"]);
    let (_, batch) = install(&store.snapshot(), &decl, place()).expect("installs");
    let row = row_written(&signed_give_came_with(batch.clone(), &decl.name, grant), &decl.name).expect("the row is written");
    assert_eq!(row.came_with.get(&grant), Some(&decl.content_hash()));
    assert!(!grant_counts(&row, grant), "a candidate's Grant is inert");
    assert_eq!(signed_give_came_with(Batch::new(), &decl.name, grant), Batch::new(), "a batch with no row is as it was");
    // A replace: the replacement's hash.
    apply(&mut w, batch);
    let second = asking({
        let mut d = coded();
        d.words.error_words.push(Name::new("notes.other"));
        d
    });
    let (_, batch) = replace(&store.snapshot(), &second, place()).expect("replaces");
    let batch = carry_give(batch, &second, installer());
    let row = row_written(&signed_give_came_with(batch, &second.name, grant), &second.name).expect("the row is written");
    assert_eq!(row.came_with.get(&grant), Some(&second.content_hash()));

    // An upgrade: the upgrade's hash, inert until it is accepted, then in force.
    let (store, mut w) = store_with_core();
    let (first, staged) = (notes_at(1), asking(notes_at(2)));
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    let (_, batch) = upgrade(&store.snapshot(), &staged, place()).expect("stages");
    let batch = signed_give_came_with(carry_give(batch, &staged, installer()), &staged.name, grant);
    let row = row_written(&batch, &staged.name).expect("the row is written");
    assert_eq!(row.came_with.get(&grant), Some(&staged.content_hash()), "never the pin in force");
    assert!(!grant_counts(&row, grant), "an upgrade's Grant is inert while the old pin is in force");
    apply(&mut w, batch);
    let accepted = accept_upgrade(&store.snapshot(), &staged.name, true, place()).expect("accepts");
    assert!(grant_counts(&row_written(&accepted, &staged.name).expect("the row is written"), grant), "in force once accepted");
}
