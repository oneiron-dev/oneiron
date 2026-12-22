//! Need CHID-N8: a put again of a plain row that names its sources REPLACES the sources it had. An earlier source
//! stays one neither through a put again nor through a bare delete and a put at the same key; a put again that
//! names no source leaves the row with none.

use super::body_moves::{Vault, human, whole};
use core_memory::*;
use core_rows::memory::SourcesOf;
use core_rows::store::{Draft, KindDecl, RowKey};

fn put(v: &mut Vault, at: u64, kind: &KindDecl, key: &RowKey, from: &[RowKey]) {
    let all = |_: &RowKey| true;
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, kind, &human(at), Draft::of(key.clone(), kind.name.clone(), whole(), &format!("bytes at {at}")), from).expect("the row");
    v.apply(&human(at), batch);
}
fn sources(v: &Vault, key: &RowKey) -> Option<Vec<RowKey>> {
    sources_of(SideRows(&v.view()), &|_| true, key).map(|SourcesOf { shown, .. }| shown)
}
fn written_from(v: &Vault, source: &RowKey) -> Vec<RowKey> {
    rows_written_from(SideRows(&v.view()), &|_| true, &|_| true, source)
}
