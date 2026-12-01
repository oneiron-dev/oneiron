//! A fill that lands after a removal's view: the removal expects the vector as it read it (here
//! absent), so it is refused as stale, and built again it takes the vector and its node out. No
//! node outlives its row (the second reader's MED on `index/upkeep.rs`, the notes cw5-3).

use super::*;

#[test]
fn a_removal_built_before_a_fill_landed_is_refused_as_stale_and_no_node_outlives_its_row() {
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    let encoded = encode_row_key(&r);
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "a bed of reeds", &[]));
    let removal = remove_entries(&store.snapshot(), &r);
    drain_vectors(&store, &mut w, &Letters);
    let node = node_key(&unnamed_space(), &encoded);
    assert!(store.snapshot().get(&node).is_some(), "the fill wrote the vector and linked its node");
    assert_eq!(apply(&mut w, removal).unwrap_err().word, store_words::STALE, "the vector the removal read as absent is there now");
    remove(&store, &mut w, &r);
    let view = store.snapshot();
    assert!(view.get(&vector_key(&encoded)).is_none(), "the removal built again takes the vector out");
    assert!(view.get(&node).is_none(), "and its node");
}
