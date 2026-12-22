//! A fill that lands after a removal's view: the removal expects the vector as it read it (here
//! absent), so it is refused as stale, and built again it takes the vector and its node out. No
//! node outlives its row (the second reader's MED on `index/upkeep.rs`, the notes cw5-3).
