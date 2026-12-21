//! Process-wide Store read counts: keep the measurements in this binary serial.
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::{self, newest_rows, order_prefix};
use core_memory::{
    NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, entity_key,
    put_entity_with_document,
};
use core_rows::memory::Query;
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window};
use core_rows::store::{Change, DocumentForm, KindDecl, RowKey, Shape, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle, rows_read};
use std::sync::Mutex;

static SERIAL: Mutex<()> = Mutex::new(());

fn id(n: u64) -> Id {
    Id::of(Purpose::new("test.notes.index"), &[&n.to_be_bytes()])
}

fn worlds() -> Vec<Place> {
    let mut places: Vec<_> = (0..11).map(|n| Place::whole_world(id(n))).collect();
    places.sort_by_key(|p| order_prefix(p, false, ""));
    places
}

fn put(store: &Store, handle: &mut WriteHandle, place: Place, n: u64) -> RowKey {
    let mut kind = KindDecl::new(
        Name::new("test.note"),
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    kind.indexed.words = true;
    let cx = WriteContext {
        writer: Writer {
            id: id(100),
            class: WriterClass::Human,
        },
        at: Moment(n),
    };
    let new = NewEntity {
        origin: n.to_be_bytes().to_vec(),
        place,
        label: "amber".into(),
        fields: [("kind".into(), "research".into())].into(),
        level: 0,
        document: Some("cobalt jade".into()),
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    let (entity, batch) = put_entity_with_document(&store.snapshot(), &|_| true, &kind, &cx, new)
        .expect("note with an indexed document");
    let stamp = Stamp {
        who: cx.writer.id,
        when: cx.at,
        basis: id(101),
        machine: id(102),
    };
    handle.apply(Change::from_batch(batch, &stamp)).unwrap();
    entity_key(entity)
}

fn check_pages(view: &Snapshot, here: Place, newest: &[RowKey], edited: bool) {
    let page = |facet: &str, after: Option<&[u8]>, limit, expected: &[RowKey]| {
        let start = rows_read();
        let (rows, next) = newest_rows(
            view,
            &here,
            facet,
            edited,
            after,
            limit,
            &|_| true,
            &|key| view.get(key),
        );
        assert_eq!(rows_read() - start, 2 * expected.len() as u64);
        let keys: Vec<_> = rows.into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, expected);
        next
    };
    assert!(page("missing", None, 256, &[]).is_none());
    assert!(page("", None, 256, newest).is_none());
    let cursor = page("research", None, 8, &newest[..8]).unwrap();
    let end = page("research", Some(&cursor), 8, &newest[8..]).unwrap();
    assert!(page("research", Some(&end), 8, &[]).is_none());
    let start = rows_read();
    let (rows, next) = newest_rows(
        view,
        &here,
        "research",
        edited,
        None,
        16,
        &|of| of.written.0 % 2 == 0,
        &|key| view.get(key),
    );
    assert_eq!(rows_read() - start, 16 + 8);
    assert!(next.is_none());
    assert!(rows.iter().map(|(k, _)| k).eq(newest.iter().step_by(2)));
}

#[test]
fn newest_pages_stop_at_the_original_prefix_even_after_a_full_page() {
    let _guard = SERIAL.lock().unwrap();
    let (store, mut handle) = Store::open_in_memory();
    let places = worlds();
    let mut newest: Vec<_> = (1..=16)
        .map(|n| put(&store, &mut handle, places[0], n))
        .collect();
    newest.reverse();
    for (i, &place) in places.iter().enumerate() {
        if i > 0 {
            put(&store, &mut handle, place, 16 + i as u64);
        }
        if matches!(i, 0 | 1 | 10) {
            for edited in [false, true] {
                check_pages(&store.snapshot(), places[0], &newest, edited);
            }
        }
    }
}

fn measure(view: &Snapshot, here: Place, words: &str) -> (u64, Vec<(RowKey, u32)>) {
    let query = Query {
        words: Some(words.into()),
        tables: vec![TABLE_ENTITY],
        ..Query::default()
    };
    let mut hits = Vec::new();
    let start = rows_read();
    index::walk_words(
        view,
        view,
        &query,
        &|place| place.is_inside(&here),
        &|facet| facet.ground.1.is_inside(&here),
        &mut |hit| {
            hits.push((hit.row, hit.score.to_bits()));
            true
        },
    )
    .expect("the Store has its word projections");
    (rows_read() - start, hits)
}

#[test]
fn more_matching_terms_and_unreachable_grounds_cost_no_extra_reads() {
    let _guard = SERIAL.lock().unwrap();
    let (store, mut handle) = Store::open_in_memory();
    let places = worlds();
    let here = places[0];
    let key = put(&store, &mut handle, here, 1);
    let view = store.snapshot();
    let one = measure(&view, here, "amber absent");
    let many = measure(&view, here, "jade cobalt amber");
    assert_eq!(many.0, one.0);
    assert!(many.0 > 0);
    assert_eq!(many.1.len(), 1);
    assert_eq!(many.1[0].0, key);
    assert!(many.1[0].1 > one.1[0].1);
    for (i, &place) in places[1..].iter().enumerate() {
        put(&store, &mut handle, place, 2 + i as u64);
    }
    assert_eq!(measure(&store.snapshot(), here, "jade cobalt amber"), many);
    assert_eq!(measure(&store.snapshot(), here, "amber absent"), one);
}

#[test]
fn a_window_keeps_the_visible_part_of_one_ground() {
    let _guard = SERIAL.lock().unwrap();
    let (store, mut handle) = Store::open_in_memory();
    let here = worlds()[0];
    put(&store, &mut handle, here, 1);
    let query = Query {
        words: Some("amber jade".into()),
        tables: vec![TABLE_ENTITY],
        limit: 10,
        ..Query::default()
    };
    let expected = index::search_narrowed(&store.snapshot(), &query);
    assert_eq!(expected.len(), 1);
    put(&store, &mut handle, here, 2);
    let reader = ScopeValue {
        reader: id(200),
        at: Moment(3),
        sights: vec![Sight {
            place: here,
            window: Window {
                from: None,
                until: Some(Moment(2)),
            },
            floor: 9,
        }],
    };
    assert_eq!(index::search(&store.snapshot(), &reader, &query), expected);
}
