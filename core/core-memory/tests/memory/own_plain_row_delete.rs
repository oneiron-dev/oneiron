//! Need FOLD-OWN-ROW-DELETE: `delete_of_own_kind` (the move behind `MemoryCalls::delete_own_kind`) of a row of the
//! pack's OWN plain table written with sources takes the row AND its lineage row in one batch, and writes in Memory's
//! tables nothing but rows keyed by that row (its lineage, its mark, its index entries): rows the Gate lets a pack's
//! batch hold for a row of its own kind.
