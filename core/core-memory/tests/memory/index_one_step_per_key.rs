//! Need CASE-INDEX-STRIKE: a move of Memory's answers ONE step at each key. A claim indexed by words, withdrawn,
//! is indexed again at the same keys; its batch held a delete and a put at each of them, which the Gate reads as a
//! step beside the move and refuses. The Store keeps the later step, so the one step left lands the same rows.

use super::body_moves::{Vault};
use core_base::register::Name;
use core_memory::index::{Posting, TABLE_DOCUMENT, TABLE_POSTING, WordDocument};
use core_memory::shapes::KIND_CLAIM;
use core_memory::*;
use core_rows::scope::{Moment};
use core_rows::store::{Batch, KindDecl, Row, RowKey, View, Want};
use std::collections::BTreeSet;

fn claim_kind() -> KindDecl {
    kinds().into_iter().find(|k| k.name == KIND_CLAIM).expect("Memory's claim kind, indexed by words")
}
/// The keys a batch steps at more than once.
fn twice(batch: &Batch) -> Vec<RowKey> {
    let mut seen = BTreeSet::new();
    batch.wants.iter().filter_map(|want| match want {
        Want::Put(d) => Some(d.key.clone()),
        Want::Delete(key) => Some(key.clone()),
        Want::Owe { .. } => None,
    }).filter(|key| !seen.insert(key.clone())).collect()
}
/// The index's rows, each with what it says of the indexed row, the moment of that row's own write apart (a withdraw
/// writes the claim again): an entry put back with other marks, another frequency or another length differs.
fn index_rows(v: &Vault) -> BTreeSet<(RowKey, String)> {
    let said = |table: &Name, row: &Row| match *table == TABLE_POSTING {
        true => row.read::<Posting>().map(|mut posting| { posting.of.written = Moment(0); format!("{posting:?}") }),
        false => row.read::<WordDocument>().map(|mut document| { document.of.written = Moment(0); format!("{document:?}") }),
    };
    [TABLE_POSTING, TABLE_DOCUMENT].into_iter().flat_map(|table| v.view().scan(&table, b"").into_iter().map(move |(key, row)| (RowKey::new(table.clone(), key), said(&table, &row).expect("an index entry reads")))).collect()
}
