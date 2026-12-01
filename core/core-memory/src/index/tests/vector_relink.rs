//! A host with no embedder still links the node of a vector that arrived for the row's text: the
//! fill asks no embedder for it (the second reader's MED on the Gate's drain of vector markers).

use super::*;

#[test]
fn with_no_embedder_an_arrived_vector_of_the_text_is_linked_and_a_vector_still_to_make_waits() {
    let (store, mut w) = Store::open_in_memory();
    let (arrived, waiting) = (key(&NOTE, "arrived"), key(&NOTE, "waiting"));
    let arrived_doc = doc(&arrived, room("a"), 100, 0, "a bed of reeds", &[]);
    index(&store, &mut w, &arrived_doc);
    index(&store, &mut w, &doc(&waiting, room("a"), 100, 0, "a mill race", &[]));
    let space = id("a space of another machine");
    let entry = VectorEntry { of: IndexedRow::of(&arrived_doc), vector: vec![1.0, 0.0], text: text_fingerprint("a bed of reeds"), space };
    let encoded = encode_row_key(&arrived);
    apply(&mut w, Batch::new().put(crate::stored::draft(vector_key(&encoded), TABLE_VECTOR, room("a"), &entry))).expect("the vector lands");

    let VectorFill::Filled(batch) = vector_relink(&store.snapshot(), &encoded) else { panic!("the arrived vector's node is owed") };
    apply(&mut w, batch).expect("the link lands");
    assert!(store.snapshot().get(&node_key(&space, &encoded)).is_some(), "linked in the vector's own space");
    assert_eq!(vector_relink(&store.snapshot(), &encoded), VectorFill::NothingOwed, "linked once");
    assert_eq!(vector_relink(&store.snapshot(), &encode_row_key(&waiting)), VectorFill::NoAnswer, "a vector to make waits for an embedder");
    remove(&store, &mut w, &arrived);
    assert_eq!(vector_relink(&store.snapshot(), &encoded), VectorFill::NothingOwed, "a row that is gone owes nothing");
}
