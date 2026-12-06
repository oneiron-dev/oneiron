//! The catalogue row's reader reads every byte or none: a body cut anywhere, or with bytes appended, is unreadable, and
//! so refused, never read as another row.
use super::{install, read_body, row_key};
use crate::tests::{notes, place, store_with_core};
use core_rows::store::Want;

#[test]
fn a_catalogue_row_reads_whole_or_not_at_all() {
    let (store, _) = store_with_core();
    // An active row: it records its pin in force, so its body ends in that hash.
    let decl = notes();
    let (row, batch) = install(&store.snapshot(), &decl, place()).expect("installs");
    assert_eq!(row.in_force, vec![decl.content_hash()], "the active row records its pin in force");
    let body = batch
        .wants
        .iter()
        .find_map(|w| match w {
            Want::Put(d) if d.key == row_key(&decl.name) => Some(d.body.clone()),
            _ => None,
        })
        .expect("the install writes the row");
    assert_eq!(read_body(&body), Some(row));
    for cut in [1, 2, 3] {
        assert_eq!(read_body(&body[..body.len() - cut]), None, "a body cut by {cut}");
    }
    for end in 0..body.len() {
        assert_eq!(read_body(&body[..end]), None, "a body cut at {end} of {}", body.len());
    }
    assert_eq!(read_body(&[body.as_slice(), &[7]].concat()), None, "a byte appended");
    assert_eq!(read_body(&[body.as_slice(), &[0, 0]].concat()), None, "two zero bytes appended");
}

/// F18: a catalogue row is the row of the pack its slot names. The body of the row of "notes", put at the slot of
/// "mail", is refused by the point read of "mail" and named among the unreadable by the list, never read as either.
#[test]
fn a_misfiled_catalogue_row_is_unreadable_at_its_slot() {
    use super::{KIND_CATALOGUE, read_catalogue, read_row};
    use crate::tests::{apply, refused_with};
    use crate::words;
    use core_base::register::Name;
    use core_rows::store::{Batch, Draft, Expected};
    let (store, mut w) = store_with_core();
    let decl = notes();
    let (row, _) = install(&store.snapshot(), &decl, place()).expect("installs");
    let mail = Name::new("mail");
    let slot = row_key(&mail);
    apply(&mut w, Batch::new().expect(slot.clone(), Expected::Absent).put(Draft::of(slot.clone(), KIND_CATALOGUE, place(), &row)));
    let view = store.snapshot();
    refused_with(read_row(&view, &mail), words::ROW_UNREADABLE);
    assert_eq!(read_row(&view, &decl.name).expect("reads"), None, "no row stands at the slot of notes");
    let (rows, unreadable) = read_catalogue(&view);
    assert_eq!(unreadable, vec![slot], "the misfiled row is named among the unreadable");
    assert!(rows.iter().all(|r| r.name() != &decl.name && r.name() != &mail), "nor is it listed under either name");
}

/// F17: a catalogue row that arrives is proved by the hashes the install acts folded on the receiving machine named for
/// its pack: the pin it chooses, with its bytes. A hash no act named, or the row at another pack's slot, proves nothing.
#[test]
fn an_arriving_catalogue_row_is_proved_by_the_pins_of_the_install_acts() {
    use super::proved_by_installs;
    use crate::tests::apply;
    use core_base::register::Name;
    use core_rows::store::View;
    use std::collections::BTreeSet;
    let (store, mut w) = store_with_core();
    let decl = notes();
    let (_, batch) = install(&store.snapshot(), &decl, place()).expect("installs");
    apply(&mut w, batch);
    let key = row_key(&decl.name);
    let row = store.snapshot().get(&key).expect("the install wrote the row");
    let named = BTreeSet::from([decl.content_hash().0]);
    assert!(proved_by_installs(&key, &row, &named), "the pin the install act named proves the row");
    assert!(!proved_by_installs(&key, &row, &BTreeSet::from([[9; 32]])), "a pin no act named proves nothing");
    assert!(!proved_by_installs(&row_key(&Name::new("mail")), &row, &named), "nor does the row prove itself at another pack's slot");
}
