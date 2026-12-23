//! The law of Memory's doors that give a stored vector, over every band, a place the reader sees and one she does not, a
//! row that stands and one archived: a door gives the vector of exactly the rows it gives.

use super::*;
use crate::narrowed::{NarrowedMemory, ScopedMemory};
use crate::shapes::{KIND_RECORD, Source, WriteContext, Writer, WriterClass, record_key};
use crate::{NewRecord, ReaderScope, ScopeSeal, archive, kinds, put_record};
use core_rows::memory::MemoryCalls;
use core_rows::scope::level;

/// Every band, from the lowest up.
const BANDS: [u8; 5] = [
    level::PUBLIC,
    level::PRIVATE,
    level::SENSITIVE,
    level::RESTRICTED,
    level::SEALED,
];

#[test]
fn a_stored_vector_is_given_exactly_where_its_row_is() {
    let (store, mut w) = Store::open_in_memory();
    let mut kinds = kinds().into_iter();
    let kind = kinds
        .find(|kind| kind.name == KIND_RECORD)
        .expect("Memory's record kind");
    let class = WriterClass::Human;
    let writer = Writer { id: id("w"), class };
    let by = WriteContext {
        writer,
        at: Moment(1),
    };
    // The first has no vector.
    let mut cases = vec![(room("a"), level::PUBLIC, false, None)];
    for place in [room("a"), room("b")] {
        for band in BANDS {
            for archived in [false, true] {
                let vector = (vec![cases.len() as f32], id("a space"));
                cases.push((place, band, archived, Some(vector)));
            }
        }
    }
    let mut rows = Vec::new();
    for (n, (place, level, archived, kept)) in (0_u8..).zip(cases) {
        let text = "a heron by the weir";
        let new = NewRecord {
            place,
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level,
            written_from: Vec::new(),
            origin: vec![n],
            occurred: None,
        };
        let (record, batch) = put_record(&store.snapshot(), &kind, &by, new).expect("it is put");
        apply(&mut w, batch).expect("the record applies");
        let row = record_key(record);
        if archived {
            let batch = archive(&store.snapshot(), &by, &row).expect("it is archived");
            apply(&mut w, batch).expect("the mark applies");
        }
        // After the mark, which takes the entries of the row out of the index: a fill that comes late.
        if let Some((vector, space)) = kept.clone() {
            let of = IndexedRow {
                row: row.clone(),
                place,
                written: by.at,
                level,
                sources: Vec::new(),
            };
            let text = text_fingerprint(text);
            let entry = VectorEntry {
                of,
                vector,
                text,
                space,
            };
            let key = vector_key(&encode_row_key(&row));
            let entry = crate::stored::draft(key, TABLE_VECTOR, place, &entry);
            apply(&mut w, Batch::new().put(entry)).expect("the vector applies");
        }
        rows.push((row, kept));
    }

    let view = store.snapshot();
    let vectors_given = |memory: &dyn MemoryCalls| {
        let given = rows.iter().filter_map(|(row, kept)| {
            let of_the_row = memory.read_row(&view, row).and(kept.clone());
            assert_eq!(memory.stored_vector(&view, row), of_the_row, "{row:?}");
            of_the_row
        });
        given.count()
    };
    for (floor, vectors) in BANDS.into_iter().zip(1..=4) {
        let scope = reader(vec![sight(room("a"), None, floor)]);
        let memory = ScopedMemory::for_reader(ReaderScope::sealed(scope));
        assert_eq!(vectors_given(&memory), vectors, "up to band {floor}");
    }
    // This door trusts its view, and the whole store's gives every row that is not archived.
    assert_eq!(vectors_given(&NarrowedMemory), 10);
}
