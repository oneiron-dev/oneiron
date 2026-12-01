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
