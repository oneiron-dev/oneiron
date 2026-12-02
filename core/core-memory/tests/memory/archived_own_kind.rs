//! A pack restores an archived row of its own kind, and a body reads an archived row and an archived entity's
//! document of its own kind (needs ENTRES-N5, LENS-N5): through the door made for one pack, judged over the whole
//! view as `read_row` and `read_document` judge a row that is shown, the archive mark alone ignored.

use super::body_moves::{Vault, everyone, human, id, page, page_kind, whole};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Axis, Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::View;

/// The door: an entity of the pack's kind with a document is archived. It is read by none of the reads of a row
/// that is shown, and by the archived reads; it is restored by its own pack for a reader who would be given it,
/// and is then shown again. A door of another pack, and a reader whose place the entity is not in, are answered
/// nothing and the one word; a row that is not archived (any more) is restored by no one.
#[test]
fn a_pack_reads_and_restores_an_archived_entity_of_its_own_kind_and_nothing_else() {
    let mut v = Vault::new();
    let (eid, batch) = put_entity_with_document(&v.view(), &|_| true, &page_kind(), &human(20), page("act-1/page", Some("the heron's notes"), vec![])).expect("the entity");
    v.apply(&human(20), batch);
    let key = entity_key(eid);
    let batch = archive(&v.view(), &human(21), &key).expect("the archive");
    v.apply(&human(21), batch);

    let vault = v.view();
    let elsewhere = ScopeValue { reader: id("outsider"), at: Moment(1000), sights: vec![Sight { place: Place { relationship: Axis::One(id("another room")), ..whole() }, window: Window::ALWAYS, floor: level::RESTRICTED }] };
    let door = |reader: ScopeValue, pack: &'static str| ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader), SideRows(&vault), Name::new(pack));
    let (own, other_pack, outsider) = (door(everyone(), "test"), door(everyone(), "other"), door(elsewhere, "test"));

    assert!(own.read_row(&vault, &key).is_none() && own.read_document(&vault, eid).is_none(), "an archived row is not read as shown");
    assert_eq!(own.read_archived_row(&vault, &key), vault.get(&key));
    assert_eq!(own.read_archived_document(&vault, eid).as_deref(), Some("the heron's notes"));
    for door in [&other_pack, &outsider] {
        assert!(door.read_archived_row(&vault, &key).is_none() && door.read_archived_document(&vault, eid).is_none());
        assert_eq!(door.restore(&vault, &human(30), &key).err().map(|refused| refused.word), Some(w::NOT_SHOWN));
    }

    let batch = own.restore(&vault, &human(30), &key).expect("the pack restores its own row");
    v.apply(&human(30), batch);
    let vault = v.view();
    let own = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(everyone()), SideRows(&vault), Name::new("test"));
    assert_eq!(own.read_document(&vault, eid).as_deref(), Some("the heron's notes"), "shown again");
    assert!(own.read_archived_row(&vault, &key).is_none(), "no longer archived");
    assert_eq!(own.restore(&vault, &human(31), &key).err().map(|refused| refused.word), Some(w::NOT_SHOWN));
}
