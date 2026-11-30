//! The node of a vector goes by its key, whatever the writer's view shows of the graph, and a list
//! that still names a removed row is mended by the next fill that rewrites it (the notes, cw4-1).

use super::*;
use crate::index::vector::{score_by_graph, score_by_scan};

/// An embedder whose vector is the numbers written in the text.
struct Written;
impl Embedder for Written {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        Some(text.split(' ').filter_map(|x| x.parse().ok()).collect())
    }
}

/// A pack's view: it shows the rows of the index and no node of the vector graph.
struct NodesHidden<'a>(&'a Snapshot);
impl View for NodesHidden<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if key.table == TABLE_VECTOR_NODE { None } else { self.0.get(key) }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if *table == TABLE_VECTOR_NODE { Vec::new() } else { self.0.scan(table, prefix) }
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

/// Every node of the unnamed space by its row, and the rows the graph's path and the scan answer
/// for `query` (they must be the same).
fn nodes_and_answers(store: &Store, query: &[f32]) -> (Vec<Vec<u8>>, Vec<RowKey>) {
    let view = store.snapshot();
    let nodes = view.scan(&TABLE_VECTOR_NODE, &[]).into_iter().map(|(k, _)| k[unnamed_space().to_stored().len()..].to_vec()).collect();
    let (mut by_scan, mut by_graph) = (BTreeMap::new(), BTreeMap::new());
    score_by_scan(&view, Narrowing::Scope(&sees_all()), &BTreeSet::new(), query, unnamed_space(), &mut by_scan);
    score_by_graph(&view, Narrowing::Scope(&sees_all()), &BTreeSet::new(), query, unnamed_space(), &mut by_graph);
    assert_eq!(by_graph.keys().collect::<Vec<_>>(), by_scan.keys().collect::<Vec<_>>(), "the two paths answer the same rows");
    (nodes, by_graph.into_keys().collect())
}

/// The second reader's HIGH on the upkeep: a pack's body sees its vector and not the vector's node.
/// Its removal of the row (the graph's entry, the first node by key) and its update of another
/// row's text still take each node out; the graph's entry is a node that is there, and no search
/// answers the removed row.
#[test]
fn a_removal_and_an_update_over_a_view_that_shows_no_node_take_the_node_out() {
    let (store, mut w) = Store::open_in_memory();
    let rows = [key(&NOTE, "r1"), key(&NOTE, "r2"), key(&NOTE, "r3"), key(&NOTE, "r4")];
    for (row, text) in rows.iter().zip(["1 0 0", "0 1 0", "0 0 1", "1 1 0"]) {
        index(&store, &mut w, &doc(row, room("a"), 100, 0, text, &[]));
    }
    drain_vectors(&store, &mut w, &Written);
    let (nodes, _) = nodes_and_answers(&store, &[1.0, 0.0, 0.0]);
    let entry = nodes[0].clone();
    let gone = rows.iter().find(|r| encode_row_key(r) == entry).expect("the entry is a row's node").clone();
    let changed = rows.iter().find(|r| **r != gone).expect("another row").clone();

    let snapshot = store.snapshot();
    let narrowed = NodesHidden(&snapshot);
    let mut upkeep = Upkeep::new(&narrowed);
    upkeep.remove(&gone).index(&doc(&changed, room("a"), 101, 0, "0 0 5", &[]), &ALL);
    let batch = upkeep.finish();
    assert!(batch.expects.iter().all(|e| e.key.table != TABLE_VECTOR_NODE), "the writer expects no node");
    apply(&mut w, batch).expect("the narrowed writer's batch applies");

    let (nodes, answers) = nodes_and_answers(&store, &[1.0, 0.0, 0.0]);
    assert!(!nodes.contains(&entry) && !nodes.contains(&encode_row_key(&changed)), "both nodes are out");
    assert!(!answers.contains(&gone), "no path answers the removed row");
    drain_vectors(&store, &mut w, &Written);
    let (nodes, answers) = nodes_and_answers(&store, &[0.0, 0.0, 1.0]);
    assert!(nodes.contains(&encode_row_key(&changed)), "the changed row's new vector is linked by its fill");
    assert!(answers.contains(&changed) && !answers.contains(&gone));
}

/// The bound of the lazy mend: a list that names a removed row loses the name the next time a fill
/// rewrites it, and meanwhile a search steps over the name.
#[test]
fn a_list_that_names_a_removed_row_loses_the_name_when_a_fill_rewrites_it() {
    let (store, mut w) = Store::open_in_memory();
    let rows = [key(&NOTE, "r1"), key(&NOTE, "r2"), key(&NOTE, "r3")];
    for (row, text) in rows.iter().zip(["1 0 0", "1 1 0", "0 1 0"]) {
        index(&store, &mut w, &doc(row, room("a"), 100, 0, text, &[]));
    }
    drain_vectors(&store, &mut w, &Written);
    remove(&store, &mut w, &rows[0]);
    let removed = encode_row_key(&rows[0]);
    let list_of = |row: &RowKey| -> Vec<Vec<u8>> {
        let node = store.snapshot().get(&node_key(&unnamed_space(), &encode_row_key(row))).expect("a node");
        node.body::<NodeEntry>().expect("a node reads").neighbours
    };
    assert!(list_of(&rows[1]).contains(&removed), "the list still names the removed row");
    let (_, answers) = nodes_and_answers(&store, &[1.0, 0.0, 0.0]);
    assert!(!answers.contains(&rows[0]), "the search steps over the name");
    index(&store, &mut w, &doc(&key(&NOTE, "r4"), room("a"), 100, 0, "1 2 0", &[]));
    drain_vectors(&store, &mut w, &Written);
    for row in &rows[1..] {
        assert!(!list_of(row).contains(&removed), "the fill that rewrote the list dropped the name");
    }
}
