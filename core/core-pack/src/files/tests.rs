//! PK15: what an act made from a pack's file rests on the pin it read; the read set carries the observed revision.
use super::file_in_force;
use crate::catalogue::{install, read_row, switch_off};
use crate::declaration::FileDecl;
use crate::tests::{apply, notes, place, stamp, store_with_core};
use core_base::register::Name;
use core_rows::store::{Batch, Change, Draft, RowKey};

#[test]
fn pk15_an_act_made_from_a_packs_file_commits_only_while_the_pin_it_read_is_in_force() {
    let (store, mut w) = store_with_core();
    let mut v1 = notes();
    v1.files = vec![FileDecl::of("skills/notes/SKILL.md", b"# Notes v1\n")];
    apply(&mut w, install(&store.snapshot(), &v1, place()).expect("installs").1);
    let notes_name = Name::new("notes");
    let file = file_in_force(&notes_name, read_row(&store.snapshot(), &notes_name).expect("reads").as_ref(), "skills/notes/SKILL.md")
        .expect("declared at the pin in force");
    let (key, expected) = file.read_set();
    let made_from_it = |id: &[u8]| {
        Batch::new()
            .expect(key.clone(), expected.clone())
            .put(Draft::of(RowKey::new(Name::new("notes.note"), id.to_vec()), Name::new("notes.note"), place(), &"made from the file".to_string()))
    };
    assert!(w.apply(Change::from_batch(made_from_it(b"first"), &stamp())).is_ok(), "the row it read is the row in the vault");
    // The pack is switched off between the read and the commit: the act's read set no longer holds.
    apply(&mut w, switch_off(&store.snapshot(), &notes_name, place()).expect("switches off"));
    assert!(w.apply(Change::from_batch(made_from_it(b"second"), &stamp())).is_err(), "a file of a pin no longer in force");
}

/// PK15: the file of one pack is never served from another pack's catalogue row, even one that declares the same path.
#[test]
fn pk15_a_file_asked_of_one_pack_is_refused_on_the_catalogue_row_of_another() {
    let (store, mut w) = store_with_core();
    let mut other = notes();
    other.files = vec![FileDecl::of("skills/notes/SKILL.md", b"# Notes\n")];
    apply(&mut w, install(&store.snapshot(), &other, place()).expect("installs").1);
    let read = read_row(&store.snapshot(), &Name::new("notes")).expect("reads");
    let refused = file_in_force(&Name::new("mail"), read.as_ref(), "skills/notes/SKILL.md").expect_err("another pack's row");
    assert_eq!(refused.word, crate::words::NOT_INSTALLED);
}
