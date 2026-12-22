//! The keys whose default the vault accepted, on two machines that open under different builds apart (the read of
//! the whole core before the fan-out, finding H10).

use super::*;
use core_rows::store::{Row, RowKey};

/// The table of keys of a build that declares `more` beside the test keys.
fn build_with(more: &[(&'static str, i64)]) -> KeyTable {
    build_adding(more.iter().map(|(name, default)| KeyDecl::new(Name::new(name), Value::Int(*default), Value::Int(0), CompareRule::SmallerIsStricter)).collect())
}

/// Lands on a machine the rows of Setting's two tables that travel, each where it is the later one: what Replica's
/// merge of a row of a table does when two machines meet.
fn land(store: &Store, w: &mut WriteHandle, rows: Vec<(Name, Vec<u8>, Row)>) {
    for (table, key, row) in rows {
        let key = RowKey::new(table, key);
        if store.snapshot().get(&key).is_none_or(|held| row.stamp.when > held.stamp.when) {
            w.apply(Change::from_batch(Batch::new().put(Draft::new(key, row.kind, row.place, row.body)), &row.stamp)).expect("the row lands");
        }
    }
}
