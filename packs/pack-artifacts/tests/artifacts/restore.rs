//! The Owner's archive carries an uploaded file, and a restore on a new machine holds it again, bound to the rows
//! that used it: the pack's read of a version asks the Store for the bytes of that row.

use super::*;

#[test]
fn a_restore_from_the_archive_holds_the_uploaded_file_for_its_rows() {
    let mut v = vault();
    let payload = b"a page that has no other copy";
    let _: Uploaded = v.owner(verbs::UPLOAD, &text_file(None, std::str::from_utf8(payload).unwrap()), home());
    // The large bytes that hold the page, each named by the tables of the rows that use it and its hash.
    let held = v.large_bytes_holding(payload);
    v.reopen();
    assert!(held.len() == 1 && !held[0].starts_with("no row") && !held[0].starts_with(" ("), "the upload binds its bytes to a row: {held:?}");
    let archive = v.archive();
    let mut restored = v.restore_on_a_new_machine(archive);
    assert_eq!(restored.large_bytes_holding(payload), held);
}
