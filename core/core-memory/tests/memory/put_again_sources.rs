//! Need CHID-N8: a put again of a plain row that names its sources REPLACES the sources it had. An earlier source
//! stays one neither through a put again nor through a bare delete and a put at the same key; a put again that
//! names no source leaves the row with none.

use super::body_moves::{Vault, card_kind, human, record, whole};
use core_base::register::Name;
use core_memory::*;
use core_rows::memory::SourcesOf;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};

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

#[test]
fn a_put_again_replaces_the_sources_and_an_earlier_source_names_the_row_no_more() {
    let mut v = Vault::new();
    let (a, b) = (record(&mut v, 1, "the first address", "act-1/a"), record(&mut v, 2, "the address now", "act-1/b"));
    let card = RowKey::new(card_kind().table, b"by a text".to_vec());
    put(&mut v, 10, &card_kind(), &card, &[a.clone()]);
    put(&mut v, 11, &card_kind(), &card, &[b.clone()]);
    assert_eq!(sources(&v, &card), Some(vec![b.clone()]));
    assert_eq!((written_from(&v, &a), written_from(&v, &b)), (vec![], vec![card.clone()]));
    // The erase of the earlier source does not reach the row any more.
    let (statement, _) = erase_taken(&v.view(), &human(12), &a).expect("the erase");
    assert!(!statement.keys().contains(&card));
}

#[test]
fn a_put_again_that_names_no_source_and_a_put_after_a_bare_delete_keep_no_earlier_source() {
    let mut v = Vault::new();
    let (a, c) = (record(&mut v, 1, "a source", "act-1/a"), record(&mut v, 2, "a later source", "act-1/c"));
    let plain = KindDecl::new(Name::new("test.plain"), Name::new("test.plain"), Shape::Table);
    let row = RowKey::new(plain.table.clone(), b"one".to_vec());
    put(&mut v, 10, &plain, &row, &[a.clone()]);
    put(&mut v, 11, &plain, &row, &[]);
    assert_eq!((sources(&v, &row), written_from(&v, &a)), (None, vec![]), "ground truth now");
    put(&mut v, 12, &plain, &row, &[a.clone()]);
    v.apply(&human(13), Batch::new().delete(row.clone()));
    assert!(v.view().get(&row).is_none());
    put(&mut v, 14, &plain, &row, &[c.clone()]);
    assert_eq!(sources(&v, &row), Some(vec![c]), "the row made again names only its own source");
    assert_eq!(written_from(&v, &a), Vec::<RowKey>::new());
}
