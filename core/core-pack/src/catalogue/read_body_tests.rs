//! The catalogue row's reader reads every byte: a row of before (ending its three last fields early, or the last one) and
//! a row of now read; a
//! row with bytes appended or a partial tail is unreadable, and so refused, never read as something else.
use super::{install, read_body, row_key};
use super::tests::coded;
use crate::tests::{place, store_with_core};
use core_rows::store::Want;

#[test]
fn a_catalogue_row_reads_whole_or_not_at_all() {
    let (store, _) = store_with_core();
    // A candidate: its three last fields are empty, so a row of before is the row of now cut short.
    let decl = coded();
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
    assert!(body.ends_with(&[0, 0, 0]), "a new candidate's row ends in its three empty fields");
    assert_eq!(read_body(&body[..body.len() - 1]), Some(row.clone()), "a row of before `in_force` reads");
    assert_eq!(read_body(&body[..body.len() - 3]), Some(row), "a row of before the two maps reads");
    assert_eq!(read_body(&[body.as_slice(), &[7]].concat()), None, "a byte appended");
    assert_eq!(read_body(&[body.as_slice(), &[0, 0]].concat()), None, "two zero bytes appended");
    assert_eq!(read_body(&body[..body.len() - 2]), None, "a partial tail");
}
