//! The rules of the index kernels that came from the old engine: the word score is one saturation over the
//! weighted channels of the analyzer (BM25F), and a vector is compared only inside its embedding space.

use super::*;

fn words(text: &str) -> Query {
    Query { words: Some(text.into()), limit: 10, ..Query::default() }
}

/// ME10 at the index: a row whose lineage stopped reading after it was indexed keeps entries with the marks of
/// its write. The search judges it by the lineage as it stands: not found, and counted in no other row's score.
#[test]
fn me_10_a_row_whose_lineage_stopped_reading_after_it_was_indexed_is_not_found_and_moves_no_score() {
    let alone = {
        let (store, mut w) = Store::open_in_memory();
        index(&store, &mut w, &doc(&key(&NOTE, "kept"), room("a"), 100, 0, "river stones", &[("n1", "n2", 1.0)]));
        search(&store.snapshot(), &sees_all(), &words("river"))
    };
    let (store, mut w) = Store::open_in_memory();
    let damaged = key(&NOTE, "damaged");
    index(&store, &mut w, &doc(&key(&NOTE, "kept"), room("a"), 100, 0, "river stones", &[("n1", "n2", 1.0)]));
    index(&store, &mut w, &doc(&damaged, room("a"), 101, 0, "river reeds abc", &[("n2", "n3", 1.0)]));
    drain_vectors(&store, &mut w, &Letters);
    let both = search(&store.snapshot(), &sees_all(), &words("river"));
    assert_eq!(both.len(), 2, "before the damage both rows are found");
    let unreadable = core_rows::store::Draft { key: crate::lineage::lineage_key(&damaged), kind: core_rows::memory::KIND_LINEAGE, place: room("a"), body: vec![0xff; 3], readers: None };
    apply(&mut w, Batch::new().put(unreadable)).expect("a lineage row that does not read is written");
    let view = store.snapshot();
    assert!(view.get(&vector_key(&encode_row_key(&damaged))).is_some(), "the entries written before the damage are still there");
    assert_eq!(search(&view, &sees_all(), &words("river")), alone, "the other row scores as if the damaged row did not exist");
    let by_vector = Query { vector: Letters.embed("abc"), limit: 10, ..Query::default() };
    assert!(search(&view, &sees_all(), &by_vector).iter().all(|h| h.row != damaged), "nor is it found by its vector");
    assert!(graph_walk(&view, &sees_all(), &[id("n2")], 4).iter().all(|(node, _)| *node != id("n3")), "nor walked over its edge");
}
