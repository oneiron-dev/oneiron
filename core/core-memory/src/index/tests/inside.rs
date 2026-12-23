//! The places a search names (`Query::inside`, row recall-and-search-narrow-inside-places-on-the-callers-word): by each
//! path of the one search it finds what it would in a store that holds the rows inside them and no other.

use super::*;

/// A store with those of its notes that stand inside one of `places` (none: all of them), each with its vector. The two
/// of room `b` hold more of the words asked for than any other.
fn holding(places: &[Place]) -> Snapshot {
    let notes = [
        ("a1", "a", "the river runs north past the mill"),
        ("a2", "a", "river mill road"),
        ("b1", "b", "river mill north"),
        ("b2", "b", "river river mill mill north"),
        ("c1", "c", "a quiet road by the mill"),
    ];
    let (store, mut w) = Store::open_in_memory();
    for (name, of_room, text) in notes {
        let note = doc(&key(&NOTE, name), room(of_room), 150, 0, text, &[]);
        if note.place.is_inside_one_of(places) {
            index(&store, &mut w, &note);
        }
    }
    drain_vectors(&store, &mut w, &Letters);
    store.snapshot()
}

#[test]
fn a_row_outside_the_places_named_adds_nothing_to_any_hit_score_or_cut() {
    let whole = holding(&[]);
    // The packed index counts each room by its sums for the first reader, and note by note for the second.
    let sees_from_1 = reader(vec![sight(world(), Some(1), u8::MAX)]);
    let words = Some("river mill north".to_string());
    let vector = Letters.embed("river mill");
    let questions = [
        (words.clone(), None),
        (None, vector.clone()),
        (words.clone(), vector),
    ];
    let named = [
        vec![room("a")],
        vec![room("a"), room("c")],
        vec![room("where nothing stands")],
    ];
    for inside in named {
        let only = holding(&inside);
        for ((words, vector), limit) in questions.iter().flat_map(|of| [(of, 10), (of, 1)]) {
            let everywhere = Query {
                words: words.clone(),
                vector: vector.clone(),
                limit,
                ..Query::default()
            };
            let narrowed = Query {
                inside: inside.clone(),
                ..everywhere.clone()
            };
            for scope in [&sees_all(), &sees_from_1] {
                let found = search(&whole, scope, &narrowed);
                assert_eq!(found, search(&only, scope, &everywhere), "{narrowed:?}");
                assert_ne!(found, search(&whole, scope, &everywhere), "{narrowed:?}");
            }
            let behind_a_view = search_narrowed(&whole, &narrowed);
            assert_eq!(behind_a_view, search_narrowed(&only, &everywhere));
        }
    }
    // The test can tell a count over every room: the same note then scores otherwise.
    let everywhere = Query {
        words,
        limit: 10,
        ..Query::default()
    };
    let score_of_a1 = |store: &Snapshot| {
        let mut hits = search(store, &sees_all(), &everywhere).into_iter();
        hits.find(|hit| hit.row == key(&NOTE, "a1"))
            .map(|hit| hit.score)
    };
    assert_ne!(score_of_a1(&whole), score_of_a1(&holding(&[room("a")])));
}
