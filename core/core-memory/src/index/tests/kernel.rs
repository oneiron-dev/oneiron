//! The rules of the index kernels that came from the old engine: the word score is one saturation over the
//! weighted channels of the analyzer (BM25F), and a vector is compared only inside its embedding space.

use super::*;

fn words(text: &str) -> Query {
    Query { words: Some(text.into()), limit: 10, ..Query::default() }
}

/// ME26: the score a search gives is the score recomputed from the postings and word documents the store holds,
/// by the old engine's rule (`crates/oneiron/src/bm25/scoring.rs`): per term one sum over the channels, each
/// frequency by its channel's weight over that channel's own length normalisation, then one saturation.
#[test]
fn me_26_the_word_score_is_one_saturation_over_the_weighted_channels_recomputed_from_the_stored_postings() {
    let (store, mut w) = Store::open_in_memory();
    let texts = ["the river runs north of the mill", "rivers", "a mill by the running river, the river of rivers", "\u{6771}\u{4eac}\u{90fd}\u{306e}\u{5ddd}"];
    for (i, text) in texts.iter().enumerate() {
        index(&store, &mut w, &doc(&key(&NOTE, &format!("r{i}")), room("a"), 100 + i as u64, 0, text, &[]));
    }
    let view = store.snapshot();
    let documents: Vec<WordDocument> = view.scan(&TABLE_DOCUMENT, &[]).into_iter().filter_map(|(_, r)| r.read()).collect();
    let mean: Vec<f64> = (0..4)
        .map(|c| {
            let with = documents.iter().filter(|d| d.length[c] > 0).count();
            if with == 0 { 0.0 } else { documents.iter().map(|d| f64::from(d.length[c])).sum::<f64>() / with as f64 }
        })
        .collect();
    for asked in ["river", "rivers running", "\u{6771}\u{4eac}"] {
        let mut expected: BTreeMap<RowKey, f64> = BTreeMap::new();
        for term in channel_terms(asked).0.keys() {
            let postings: Vec<Posting> = view.scan(&TABLE_POSTING, &term_id(term).to_stored()).into_iter().filter_map(|(_, r)| r.read()).collect();
            let (n, df) = (documents.len() as f64, postings.len() as f64);
            let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
            for p in postings {
                let x: f64 = (0..4)
                    .map(|c| {
                        let norm = CHANNELS[c].b.filter(|_| mean[c] > 0.0).map_or(1.0, |b| 1.0 - b + b * f64::from(p.length[c]) / mean[c]);
                        CHANNELS[c].weight * f64::from(p.frequency[c]) / norm
                    })
                    .sum();
                *expected.entry(p.of.row).or_default() += idf * (BM25_K1 + 1.0) * x / (BM25_K1 + x);
            }
        }
        let hits = search(&view, &sees_all(), &words(asked));
        assert!(!hits.is_empty(), "{asked:?} is found");
        assert_eq!(hits.len(), expected.len(), "{asked:?}: every row with a posting is a hit");
        for hit in &hits {
            assert_eq!(hit.score, expected[&hit.row] as f32, "{asked:?} in {:?}", hit.row);
        }
    }
    // A term that stands in more than one channel of a row is one posting with a count in each, and a channel
    // weighs less than the surface form: the same count scores lower in any other channel.
    assert!(CHANNELS[1..].iter().all(|rule| rule.weight < CHANNELS[0].weight));
    let stem_only: Vec<String> = channel_terms("running rivers").0.into_iter().filter(|(_, n)| n[0] == 0 && n[1] > 0).map(|(t, _)| t).collect();
    for term in stem_only {
        let by_stem = search(&view, &sees_all(), &words(&term));
        assert!(by_stem.iter().any(|h| h.row == key(&NOTE, "r1") || h.row == key(&NOTE, "r2")), "a row is found by the stem {term:?} of a word it holds");
    }
}

/// RT22, the guard's last case: every word document is gone and the postings stay; a hit stays a hit.
#[test]
fn rt_22_a_term_whose_every_word_document_is_lost_still_scores_above_zero() {
    let (store, mut w) = Store::open_in_memory();
    let a = key(&NOTE, "a");
    let first = doc(&a, room("a"), 100, 0, "river stones", &[]);
    index(&store, &mut w, &first);
    apply(&mut w, Batch::new().delete(document_key(&IndexedRow::of(&first), &encode_row_key(&a)))).expect("the word document is lost");
    let hits = search(&store.snapshot(), &sees_all(), &words("river"));
    assert_eq!(hits.len(), 1);
    assert!(hits[0].score > 0.0);
}

/// ME29: a query is scored only against vectors of its own embedding space. A vector of another space with the
/// same length is not compared at all, whatever its numbers.
#[test]
fn me_29_a_query_is_scored_only_against_vectors_of_its_own_embedding_space() {
    struct Other;
    impl Embedder for Other {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            Letters.embed(text)
        }
        fn space(&self) -> Id {
            id("another model")
        }
    }
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "abc", &[]));
    drain_vectors(&store, &mut w, &Letters);
    let asked = |space: Option<Id>| Query { vector: Letters.embed("abc"), vector_space: space, limit: 10, ..Query::default() };
    let found = |store: &Store, space: Option<Id>| search(&store.snapshot(), &sees_all(), &asked(space)).len();
    assert_eq!(found(&store, None), 1, "a query that names no space is of the space of an embedder that names none");
    assert_eq!(found(&store, Some(unnamed_space())), 1);
    assert_eq!(found(&store, Some(id("another model"))), 0, "the same numbers in another space find nothing");
    assert_eq!((vectors_owed_in(&store.snapshot(), unnamed_space()), vectors_owed_in(&store.snapshot(), id("another model"))), (0, 1));
    apply(&mut w, owe_vectors_again(&store.snapshot())).expect("the move of a change of space applies");
    assert_eq!(found(&store, None), 1, "until the backfill is whole the old space still answers");
    assert_eq!(vectors_owed_in(&store.snapshot(), id("another model")), 1, "and the new space says what it is still owed");
    drain_vectors(&store, &mut w, &Other);
    assert_eq!(vectors_owed_in(&store.snapshot(), id("another model")), 0, "the backfill is whole: the host may serve the new space");
    assert_eq!(found(&store, Some(id("another model"))), 1, "after the move the row is found in the new space");
    assert_eq!(found(&store, None), 0, "and no longer in the old one");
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
