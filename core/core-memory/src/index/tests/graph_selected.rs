//! The vector leg of the one search takes the graph from `GRAPH_FROM` nodes and the scan under it,
//! through the public door (the second reader's MED on `vector_served.rs`): a vector that has no
//! node and that no list names is found by the scan and never by the graph, so the answer shows the
//! path that gave it.

use super::*;

/// An embedder whose vector is the numbers written in the text.
pub(super) struct Written;
impl Embedder for Written {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        Some(text.split(' ').filter_map(|x| x.parse().ok()).collect())
    }
}

#[test]
#[ignore = "GRAPH_FROM fills through the store: about an hour in a release build; run with --release --ignored"]
fn the_search_takes_the_graph_from_its_threshold_of_nodes_and_the_scan_under_it() {
    let (store, mut w) = Store::open_in_memory();
    let rows: Vec<RowKey> = (0..GRAPH_FROM).map(|i| key(&NOTE, &format!("r{i:05}"))).collect();
    for (i, row) in rows.iter().enumerate() {
        let angle = i as f32 * 0.37;
        index(&store, &mut w, &doc(row, room("a"), 100, 0, &format!("{} {} 1", angle.cos(), angle.sin()), &[]));
    }
    drain_vectors(&store, &mut w, &Written);
    // A vector that arrived and is not linked yet: its own row, no node, named by no list.
    let lone = key(&NOTE, "lone");
    let text = "0 0 -1";
    let lone_doc = doc(&lone, room("a"), 100, 0, text, &[]);
    let entry = VectorEntry { of: IndexedRow::of(&lone_doc), vector: vec![0.0, 0.0, -1.0], text: text_fingerprint(text), space: unnamed_space() };
    let put = Batch::new().put(crate::stored::draft(vector_key(&encode_row_key(&lone)), TABLE_VECTOR, room("a"), &entry));
    apply(&mut w, put).expect("the vector lands");
    let query = Query { vector: Some(vec![0.0, 0.0, -1.0]), limit: 5, ..Query::default() };

    let by_graph = search(&store.snapshot(), &sees_all(), &query);
    assert!(by_graph.iter().all(|hit| hit.row != lone), "at {GRAPH_FROM} nodes the graph answers, and it holds no node of the lone vector");
    remove(&store, &mut w, &rows[0]);
    let by_scan = search(&store.snapshot(), &sees_all(), &query);
    assert_eq!(by_scan.first().map(|hit| hit.row.clone()), Some(lone), "under the threshold the scan answers, and the lone vector is nearest");
}
