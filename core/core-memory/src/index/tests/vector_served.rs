//! The vector leg of the one search has two paths, the graph of the embedding space and the scan
//! of its vectors: the same rows in the same order either way.

use super::*;
use crate::index::vector::{score_by_graph, score_by_scan};
use proptest::prelude::*;

/// An embedder whose vector is the numbers written in the text.
struct Written;
impl Embedder for Written {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        Some(text.split(' ').filter_map(|x| x.parse().ok()).collect())
    }
}

/// The rows by score, highest first, then by key: the order the search gives them in.
fn ranked(scores: BTreeMap<RowKey, f64>) -> Vec<(RowKey, u64)> {
    let mut rows: Vec<(RowKey, f64)> = scores.into_iter().collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows.into_iter().map(|(row, score)| (row, score.to_bits())).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// The ruling "retrieval has one executor", for a query with a vector: over a random small
    /// space, with rows the reader may not see and rows removed after they were linked, the graph
    /// gives the rows the scan gives, in the same order, with the same scores; and the graph holds
    /// one node for each vector and none for a removed row (ME25, ME26); a list names a node or a
    /// removed row (the lazy mend, cw4-1).
    #[test]
    fn the_graph_of_a_space_and_the_scan_of_its_vectors_give_the_same_rows_in_the_same_order(
        vectors in prop::collection::vec(prop::collection::vec(-8i8..8, 3), 2..36),
        hidden in prop::collection::vec(any::<bool>(), 36),
        removed in prop::collection::vec(0u8..4, 36),
        query in prop::collection::vec(-8i8..8, 3),
    ) {
        let (store, mut w) = Store::open_in_memory();
        let row = |i: usize| key(&NOTE, &format!("r{i:02}"));
        for (i, vector) in vectors.iter().enumerate() {
            let text = vector.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ");
            let place = if hidden[i] { room("hidden") } else { room("seen") };
            index(&store, &mut w, &doc(&row(i), place, 100, 0, &text, &[]));
        }
        drain_vectors(&store, &mut w, &Written);
        for i in (0..vectors.len()).filter(|i| removed[*i] == 0) {
            remove(&store, &mut w, &row(i));
        }
        let view = store.snapshot();
        let reader = reader(vec![sight(room("seen"), None, u8::MAX)]);
        let wanted: Vec<f32> = query.iter().map(|x| f32::from(*x)).collect();
        let (mut by_scan, mut by_graph) = (BTreeMap::new(), BTreeMap::new());
        score_by_scan(&view, Narrowing::Scope(&reader), &BTreeSet::new(), &wanted, unnamed_space(), &mut by_scan);
        score_by_graph(&view, Narrowing::Scope(&reader), &BTreeSet::new(), &wanted, unnamed_space(), &mut by_graph);
        prop_assert!(by_scan.keys().all(|k| (0..vectors.len()).any(|i| row(i) == *k && !hidden[i] && removed[i] != 0)));
        prop_assert_eq!(ranked(by_graph), ranked(by_scan));
        let nodes: Vec<Vec<u8>> = view.scan(&TABLE_VECTOR_NODE, &[]).into_iter().map(|(k, _)| k).collect();
        let of_vectors: Vec<Vec<u8>> = view.scan(&TABLE_VECTOR, &[]).into_iter().map(|(k, _)| node_key(&unnamed_space(), &k).key).collect();
        prop_assert_eq!(&nodes, &of_vectors);
        for (_, node) in view.scan(&TABLE_VECTOR_NODE, &[]) {
            let list = node.body::<NodeEntry>().expect("a node reads").neighbours;
            prop_assert!(
                list.iter().all(|n| nodes.contains(&node_key(&unnamed_space(), n).key) || (0..vectors.len()).any(|i| removed[i] == 0 && encode_row_key(&row(i)) == *n)),
                "a list names a node or a removed row"
            );
        }
    }
}

/// A vector that is there without a node (it arrived from another machine, or its graph is being
/// made again) owes its node: the landing takes the held vector's node out and owes the work
/// (`vector_arrived`), the fill of the marker links the node and writes no vector again, and a
/// second fill owes nothing.
#[test]
fn a_vector_that_is_there_without_a_node_is_linked_by_the_fill_of_its_marker() {
    let (store, mut w) = Store::open_in_memory();
    let rows = [key(&NOTE, "r1"), key(&NOTE, "r2")];
    for (row, text) in rows.iter().zip(["1 0 0", "0 1 0"]) {
        index(&store, &mut w, &doc(row, room("a"), 100, 0, text, &[]));
    }
    drain_vectors(&store, &mut w, &Written);
    let encoded = encode_row_key(&rows[1]);
    let node = node_key(&unnamed_space(), &encoded);
    let vector_before = store.snapshot().get(&vector_key(&encoded)).expect("the vector").version();
    // As the landing of an arrived vector row would: what Memory says the landing owes.
    let landing = vector_arrived(&store.snapshot(), &encoded);
    apply(&mut w, landing).expect("the landing's batch applies");
    let view = store.snapshot();
    assert!(view.get(&node).is_none() && store.markers(&WORK_VECTOR).len() == 1, "the held vector's node is out and the work is owed");
    let other: NodeEntry = view.get(&node_key(&unnamed_space(), &encode_row_key(&rows[0]))).expect("the other node").body().expect("a node reads");
    assert!(other.neighbours.iter().all(|n| *n == encoded), "the other list names at most the node that went (mended lazily, cw4-1)");
    drain_vectors(&store, &mut w, &Silent);
    let view = store.snapshot();
    assert!(view.get(&node).is_some(), "the node is linked again, with no embedder asked");
    assert_eq!(view.get(&vector_key(&encoded)).expect("the vector").version(), vector_before, "the vector is not written again");
    assert!(store.markers(&WORK_VECTOR).is_empty());
    assert_eq!(vector_fill(&view, &encoded, &Silent), VectorFill::NothingOwed);
    let first: NodeEntry = view.get(&node_key(&unnamed_space(), &encode_row_key(&rows[0]))).expect("the other node").body().expect("a node reads");
    assert_eq!(first.neighbours, [encoded], "and its neighbour links back");
}

/// Two changes built on one moment that touch different rows do not refuse each other (cw4-1):
/// of two removals of rows whose nodes are linked, both apply, one node is left, and neither path
/// of the vector leg answers a removed row.
#[test]
fn of_two_removals_built_on_one_moment_both_apply_and_no_search_answers_a_removed_row() {
    let (store, mut w) = Store::open_in_memory();
    let rows = [key(&NOTE, "r1"), key(&NOTE, "r2"), key(&NOTE, "r3")];
    for (row, text) in rows.iter().zip(["1 0 0", "0 1 0", "0 0 1"]) {
        index(&store, &mut w, &doc(row, room("a"), 100, 0, text, &[]));
    }
    drain_vectors(&store, &mut w, &Written);
    let moment = store.snapshot();
    let (first, second) = (remove_entries(&moment, &rows[0]), remove_entries(&moment, &rows[1]));
    apply(&mut w, first).expect("the first removal applies");
    apply(&mut w, second).expect("the second removal, built on the same moment, applies");
    let view = store.snapshot();
    let nodes = view.scan(&TABLE_VECTOR_NODE, &[]);
    assert_eq!(nodes.len(), 1, "one node is left, of the row that stayed");
    for query in [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]] {
        let (mut by_scan, mut by_graph) = (BTreeMap::new(), BTreeMap::new());
        score_by_scan(&view, Narrowing::Scope(&sees_all()), &BTreeSet::new(), &query, unnamed_space(), &mut by_scan);
        score_by_graph(&view, Narrowing::Scope(&sees_all()), &BTreeSet::new(), &query, unnamed_space(), &mut by_graph);
        assert!(by_graph.keys().chain(by_scan.keys()).all(|k| *k == rows[2]), "no path answers a removed row");
        assert_eq!(ranked(by_graph), ranked(by_scan));
    }
}
