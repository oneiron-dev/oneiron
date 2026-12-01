//! PK1: the kinds a removed pack's rows are read by are taken by rule, the pin in force first, never by hash order: a
//! pending upgrade that declares a kind otherwise and stays held for the rows of that kind is not what reads them.
use super::{install, kept_kinds, live_held_for, remove_given, row_written, upgrade};
use crate::declaration::{Declaration, Version};
use crate::tests::{apply, notes, place, store_with_core};
use core_base::register::Name;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape};

/// Version 2 of the notes pack, declaring its one kind as records, at a patch that puts its hash before `first`'s.
fn upgrade_declaring_the_kind_otherwise(first: &Declaration) -> Declaration {
    (0..64)
        .map(|patch| {
            let mut d = notes();
            d.version = Version::new(2, 0, patch);
            d.kinds = vec![KindDecl::new(Name::new("notes.note"), Name::new("notes.note"), Shape::Record)];
            d
        })
        .find(|d| d.content_hash() < first.content_hash())
        .expect("some patch puts the hash first")
}

#[test]
fn pk1_a_removed_packs_kinds_are_the_pin_in_forces_not_a_pending_upgrades_that_declares_them_otherwise() {
    let (store, mut w) = store_with_core();
    let first = notes();
    let staged = upgrade_declaring_the_kind_otherwise(&first);
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    apply(&mut w, upgrade(&store.snapshot(), &staged, place()).expect("stages").1);
    let note = RowKey::new(Name::new("notes.note"), b"n1".to_vec());
    apply(&mut w, Batch::new().put(Draft::of(note, Name::new("notes.note"), place(), &"a note".to_string())));
    let live = live_held_for(&store.snapshot(), &first.name).expect("reads");
    assert!(live.contains(&first.content_hash()) && live.contains(&staged.content_hash()), "both are held for the rows of the kind");
    let removal = remove_given(&store.snapshot(), &first.name, &live, place()).expect("removes");
    let removed = row_written(&removal.batch, &first.name).expect("the removed row stays");
    assert!(removed.held.contains_key(&staged.content_hash()), "the upgrade stays held while rows of a kind it names remain");
    // In hash order the upgrade's records would come first; by rule the pin in force reads the rows.
    assert_eq!(kept_kinds(&removed, &live).expect("reads"), first.kinds);
}
