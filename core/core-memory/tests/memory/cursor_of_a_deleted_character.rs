//! Need G37, the lead's line DOCED-CURSOR: a cursor whose character was deleted still has a place. `DocumentRead::offset`
//! answers `None` for it; `MemoryCalls::cursor_offset` gives the offset where it stands among the characters that remain.

use super::body_moves::everyone;
use super::text_ops::{a_page, edit, read, replace};
use core_memory::narrowed::{ReaderScope, ScopedMemory};
use core_memory::*;
use core_rows::memory::MemoryCalls;

#[test]
fn a_cursor_whose_character_was_deleted_stands_where_it_stood() {
    let mut v = super::body_moves::Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the grey heron stands");
    let r = read(&v, doc, None);
    edit(&mut v, 20, doc, &r.version, vec![replace(&r, 0, 0, "see ")]);
    let r = read(&v, doc, None);
    let on_grey = r.cursor(12); // just after "grey" (offset 12 in "see the grey heron stands")
    edit(&mut v, 21, doc, &r.version, vec![replace(&r, 8, 13, "")]);
    let now = read(&v, doc, None);
    assert_eq!(now.text, "see the heron stands");
    assert_eq!(now.offset(&on_grey), None, "the read alone cannot place it");
    let door = ScopedMemory::for_reader(ReaderScope::sealed(everyone()));
    assert_eq!(door.cursor_offset(&v.view(), doc, None, &on_grey), Some(8), "it stands where the deleted word stood");
    assert_eq!(door.cursor_offset(&v.view(), doc, Some(&r.version), &on_grey), Some(12), "at the version it was made on, just after its character");
    assert_eq!(door.cursor_offset(&v.view(), doc, None, &now.cursor(4)), Some(4), "a cursor whose character stands is where offset puts it");
}
