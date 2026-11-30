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
    #![proptest_config(ProptestConfig::with_cases(40))]

    /// The ruling "retrieval has one executor", for a query with a vector: over a random small
    /// space, with rows the reader may not see and rows removed after they were linked, the graph
    /// gives the rows the scan gives, in the same order, with the same scores; and the graph holds
    /// one node for each vector and none for a removed row (ME25, ME26).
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
            prop_assert!(list.iter().all(|n| nodes.contains(&node_key(&unnamed_space(), n).key)), "no list names a row that has no node");
        }
    }
}
