//! The one cursor of Memory's reads: pages of a narrowed listing, through a store in memory.

use core_base::fingerprint::{Id, Purpose};
use core_memory::read::{Cursor, read_page};
use core_memory::shapes::KIND_RECORD;
use core_memory::*;
use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD, record_key};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::store::{Change, RowKey, Stamp};
use core_scope::{ScopeValue, Sight};
use core_store::Store;

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.paging"), &[s.as_bytes()])
}
fn project(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..Place::whole_world(id("world")) }
}

/// RT5 for a listing in pages: the pages of a reader are its whole listing, in order, each row once; no page is
/// short because of rows the reader may not see, and no cursor names one.
#[test]
fn the_pages_of_a_listing_are_the_whole_narrowed_listing_and_no_hidden_row_shortens_a_page() {
    let (store, mut handle) = Store::open_in_memory();
    let kind = kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("the record kind");
    let mut put = |place: Place, text: &str, at: u64| -> RowKey {
        let cx = WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) };
        let new = NewRecord { place, text: text.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: Vec::new(), origin: format!("act-{at}/1").into_bytes() };
        let (record, batch) = put_record(&store.snapshot(), &kind, &cx, new).expect("a record is put");
        let stamp = Stamp { who: cx.writer.id, when: cx.at, basis: id("act"), machine: id("machine") };
        handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
        record_key(record)
    };
    let mut hidden = Vec::new();
    for n in 0..12u64 {
        let key = put(project(if n % 3 == 0 { "seen" } else { "hidden" }), &format!("note {n}"), 100 + n);
        if n % 3 != 0 {
            hidden.push(key);
        }
    }
    let view = store.snapshot();
    let reader = ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: project("seen"), window: Window::ALWAYS, floor: 9 }] };
    let whole = read_rows(&view, &reader, &TABLE_RECORD, &Filter::default(), 0);
    assert_eq!(whole.len(), 4, "four of the twelve rows are the reader's");

    let (mut pages, mut after): (Vec<Seen>, Option<Cursor>) = (Vec::new(), None);
    let mut sizes = Vec::new();
    loop {
        let (page, next) = read_page(&view, &reader, &TABLE_RECORD, &Filter::default(), after.as_ref(), 3);
        assert!(page.iter().all(|seen| !hidden.contains(&seen.key)));
        sizes.push(page.len());
        pages.extend(page);
        match next {
            Some(cursor) => after = Some(cursor),
            None => break,
        }
    }
    assert_eq!(sizes, [3, 1], "a full page first, though eight hidden rows lie between the reader's rows");
    assert_eq!(pages, whole, "the pages are the listing: every row once, in key order");
    let (_, cursor) = read_page(&view, &reader, &TABLE_RECORD, &Filter::default(), None, 3);
    assert_eq!(read_page(&view, &reader, &TABLE_CLAIM, &Filter::default(), cursor.as_ref(), 3), (Vec::new(), None), "a cursor of another table gives nothing");
    assert_eq!(read_page(&view, &reader, &TABLE_RECORD, &Filter::default(), None, 0), (whole, None), "no cut: one page, no cursor");
}
