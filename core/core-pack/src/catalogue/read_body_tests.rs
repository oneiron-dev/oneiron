//! The catalogue row's reader reads every byte: a row of before (ending two empty maps early) and a row of now read; a
//! row with bytes appended or a partial tail is unreadable, and so refused, never read as something else.
use super::{install, read_body, row_key};
use crate::tests::{notes, place, store_with_core};
use core_rows::store::Want;

#[test]
fn a_catalogue_row_reads_whole_or_not_at_all() {
    let (store, _) = store_with_core();
    let decl = notes();
    let (row, batch) = install(&store.snapshot(), &decl, place()).expect("installs");
    let body = batch
        .wants
        .iter()
        .find_map(|w| match w {
            Want::Put(d) if d.key == row_key(&decl.name) => Some(d.body.clone()),
            _ => None,
        })
        .expect("the install writes the row");
    assert_eq!(read_body(&body), Some(row.clone()));
    assert!(body.ends_with(&[0, 0]), "a new row ends in its two empty maps");
    assert_eq!(read_body(&body[..body.len() - 2]), Some(row), "a row of before the two maps reads");
    assert_eq!(read_body(&[body.as_slice(), &[7]].concat()), None, "a byte appended");
    assert_eq!(read_body(&[body.as_slice(), &[0, 0]].concat()), None, "two zero bytes appended");
    assert_eq!(read_body(&body[..body.len() - 1]), None, "a partial tail");
}
