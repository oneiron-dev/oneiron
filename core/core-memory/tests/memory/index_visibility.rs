use super::fixture::{Letters, Vault, human, id, new_record};
use super::rosters::owner;
use super::vectors::{all, doc, note, room};
use core_memory::index::*;
use core_memory::narrowed::{NarrowedMemory, ScopedMemory};
use core_memory::{ReaderScope, ScopeSeal, Source, archive, lineage_key, stored};
use core_rows::memory::{KIND_LINEAGE, MemoryCalls};
use core_rows::scope::{Moment, Place, Sight, Window, level};
use core_rows::store::{Batch, Draft, View};
use core_scope::reader::{Proved, reader_scope};
use core_store::Snapshot;

#[test]
fn stored_vectors_follow_record_visibility_even_when_filled_after_archive() {
    let mut v = Vault::new();
    let cx = human(1);
    let text = "a heron by the weir";
    let bands = [
        level::PUBLIC,
        level::PRIVATE,
        level::SENSITIVE,
        level::RESTRICTED,
        level::SEALED,
    ];
    let bare = v.put(&cx, new_record(room("a"), text, vec![], "never embedded"));
    let mut rows = vec![(bare, None)];
    for place in [room("a"), room("b")] {
        for level in bands {
            for archived in [false, true] {
                let n = rows.len();
                let mut new = new_record(place, text, vec![], &format!("note {n}"));
                new.source = Source::UserStated;
                new.level = level;
                let row = v.put(&cx, new);
                if archived {
                    v.apply(&cx, archive(&v.view(), &cx, &row).unwrap());
                }
                let of = IndexedRow::of(&IndexDoc::new(row.clone(), place, cx.at, level));
                let entry = VectorEntry {
                    of,
                    vector: vec![n as f32],
                    space: id("space"),
                    text: text_fingerprint(text),
                };
                let key = vector_key(&encode_row_key(&row));
                v.apply(
                    &cx,
                    Batch::new().put(stored::draft(key, TABLE_VECTOR, place, &entry)),
                );
                rows.push((row, Some((entry.vector, entry.space))));
            }
        }
    }
    let view = v.view();
    let count = |memory: &dyn MemoryCalls| {
        rows.iter()
            .filter_map(|(row, vector)| {
                let expected = memory.read_row(&view, row).and(vector.clone());
                assert_eq!(memory.stored_vector(&view, row), expected, "{row:?}");
                expected
            })
            .count()
    };
    for (floor, n) in bands.into_iter().zip([1, 2, 3, 4, 4]) {
        let sight = Sight {
            place: room("a"),
            window: Window::ALWAYS,
            floor,
        };
        let scope = reader_scope(id("guest"), Moment(1000), Proved::Sights(&[sight]));
        let scoped = ScopedMemory::for_reader(ReaderScope::sealed(scope));
        assert_eq!(count(&scoped), n);
    }
    assert_eq!(
        count(&ScopedMemory::for_reader(ReaderScope::sealed(owner()))),
        10
    );
    assert_eq!(count(&NarrowedMemory), 10);
}

#[test]
fn unreadable_lineage_cannot_contribute_to_vectors_words_or_edges() {
    let mut v = Vault::new();
    let words = Query {
        words: Some("river".into()),
        limit: 10,
        ..Default::default()
    };
    let mut kept = doc("kept", room("a"), "river stones");
    kept.written = Moment(100);
    let mut hidden = doc("damaged", room("a"), "river reeds abc");
    hidden.written = Moment(101);
    let [a, b, c] = ["n1", "n2", "n3"].map(id);
    kept.edges.push((a, b, 1.));
    hidden.edges.push((b, c, 1.));
    v.store_index(&kept);
    let alone = search(&v.view(), &all(), &words);
    v.store_index(&hidden);
    v.drain_vectors(2, &Letters);
    let both = v.view();
    let vector = Query {
        vector: Letters.embed("abc"),
        limit: 10,
        ..Default::default()
    };
    let includes = |view: &Snapshot| {
        search(view, &all(), &vector)
            .iter()
            .any(|h| h.row == hidden.row)
    };
    let reaches = |view: &Snapshot| {
        graph_walk(view, &all(), &[b], 4)
            .iter()
            .any(|(n, _)| *n == c)
    };
    assert_eq!(search(&both, &all(), &words).len(), 2);
    assert!(includes(&both) && reaches(&both));
    let damaged = Draft::new(
        lineage_key(&hidden.row),
        KIND_LINEAGE,
        hidden.place,
        vec![0xff; 3],
    );
    v.apply(&human(3), Batch::new().put(damaged));
    let view = v.view();
    assert!(
        view.get(&vector_key(&encode_row_key(&hidden.row)))
            .is_some()
    );
    assert_eq!(search(&view, &all(), &words), alone);
    assert!(!includes(&view) && !reaches(&view));
}

fn holding(places: &[Place]) -> Snapshot {
    let mut v = Vault::new();
    for (name, site, text) in [
        ("a1", "a", "the river runs north past the mill"),
        ("a2", "a", "river mill road"),
        ("b1", "b", "river mill north"),
        ("b2", "b", "river river mill mill north"),
        ("c1", "c", "a quiet road by the mill"),
    ] {
        let mut row = doc(name, room(site), text);
        if row.place.is_inside_one_of(places) {
            row.written = Moment(150);
            v.store_index(&row);
        }
    }
    v.drain_vectors(2, &Letters);
    v.view()
}

#[test]
fn restricting_search_matches_a_store_with_no_rows_outside_the_requested_places() {
    let all_places = holding(&[]);
    let mut recent = all();
    recent.sights[0].window.from = Some(Moment(1));
    let text = Some("river mill north".to_owned());
    let vector = Letters.embed("river mill");
    let score = |view: &Snapshot| {
        let q = Query {
            words: text.clone(),
            limit: 10,
            ..Default::default()
        };
        search(view, &all(), &q)
            .into_iter()
            .find(|h| h.row == note("a1"))
            .unwrap()
            .score
    };
    assert_ne!(score(&all_places), score(&holding(&[room("a")])));
    for inside in [
        vec![room("a")],
        vec![room("a"), room("c")],
        vec![room("empty")],
    ] {
        let only = holding(&inside);
        for (words, vector) in [
            (text.clone(), None),
            (None, vector.clone()),
            (text.clone(), vector.clone()),
        ] {
            for limit in [10, 1] {
                let q = Query {
                    words: words.clone(),
                    vector: vector.clone(),
                    limit,
                    ..Default::default()
                };
                let narrowed = Query {
                    inside: inside.clone(),
                    ..q.clone()
                };
                for scope in [&all(), &recent] {
                    let found = search(&all_places, scope, &narrowed);
                    assert_eq!(found, search(&only, scope, &q));
                    assert_ne!(found, search(&all_places, scope, &q));
                }
                assert_eq!(
                    search_narrowed(&all_places, &narrowed),
                    search_narrowed(&only, &q)
                );
            }
        }
    }
}
