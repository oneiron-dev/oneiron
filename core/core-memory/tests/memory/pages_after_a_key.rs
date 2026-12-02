//! A page of one table's rows after a key and under a prefix of the key (the fan-out's needs TASK-READ-AFTER,
//! VIEWS-N5, BCACHE-N6): `MemoryCalls::read_rows_after`, by Memory's range read and by the contract's default body.

use super::body_moves::{Vault, everyone, record};
use core_base::register::Name;
use core_memory::narrowed::{NarrowedMemory, ScopedMemory};
use core_memory::*;
use core_rows::memory::{MemoryCalls, TABLE_RECORD};
use core_rows::store::{Row, RowKey, View};
use core_store::Snapshot;
use std::cell::Cell;

/// A view that counts the rows of the records' table that the store handed out.
struct Counted {
    view: Snapshot,
    read: Cell<usize>,
}

impl Counted {
    fn counted(&self, table: &Name, rows: Vec<(Vec<u8>, Row)>) -> Vec<(Vec<u8>, Row)> {
        if *table == TABLE_RECORD {
            self.read.set(self.read.get() + rows.len());
        }
        rows
    }
}

impl View for Counted {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.view.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.counted(table, self.view.scan(table, prefix))
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn scan_range(&self, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize) -> Vec<(Vec<u8>, Row)> {
        self.counted(table, self.view.scan_range(table, from, to, limit))
    }
}

/// The promise of the three needs: the pages of a listing, each asked after the last key of the one before, are the
/// whole listing in order, each row once; a prefix of the key narrows it; and a page reads only its own rows.
#[test]
fn the_pages_after_a_key_are_the_whole_listing_and_a_page_reads_no_row_past_itself() {
    let mut v = Vault::new();
    for n in 0..9u64 {
        record(&mut v, 10 + n, "a record", &format!("act-{n}/1"));
    }
    let view = Counted { view: v.view(), read: Cell::new(0) };
    let keys = |rows: Vec<Seen>| rows.into_iter().map(|seen| seen.key.key).collect::<Vec<_>>();
    let every = Filter::default();
    let all = keys(NarrowedMemory.read_rows(&view, &TABLE_RECORD, &every, 0));
    assert_eq!(all.len(), 9);
    let (mut pages, mut after): (Vec<Vec<u8>>, Option<Vec<u8>>) = (Vec::new(), None);
    loop {
        let page = keys(NarrowedMemory.read_rows_after(&view, &TABLE_RECORD, &every, b"", after.as_deref(), 2));
        let Some(last) = page.last() else { break };
        after = Some(last.clone());
        pages.extend(page);
    }
    assert_eq!(pages, all, "the pages of two are the whole listing, in order, each row once");
    let page = |filter: &Filter, prefix: &[u8], after: Option<&[u8]>, limit: usize| keys(NarrowedMemory.read_rows_after(&view, &TABLE_RECORD, filter, prefix, after, limit));
    assert_eq!(page(&every, &all[6], None, 0), [all[6].clone()], "under a prefix: the rows whose key starts with it");
    assert_eq!(page(&every, &all[6][..1], Some(&all[5]), 0), all.iter().filter(|key| key[0] == all[6][0] && **key > all[5]).cloned().collect::<Vec<_>>(), "under a prefix, after a key");
    assert_eq!(page(&every, &all[6], Some(&all[2]), 1), [all[6].clone()], "a key before the prefix starts the prefix");
    assert_eq!(page(&every, &all[2], Some(&all[6]), 0), Vec::<Vec<u8>>::new(), "a key past the prefix ends it");
    let of_no_kind = Filter { kinds: vec![Name::new("test.no_such_kind")], ..Filter::default() };
    assert_eq!(page(&of_no_kind, b"", None, 2), Vec::<Vec<u8>>::new(), "a filter that selects nothing ends at the end of the table");
    view.read.set(0);
    assert_eq!(page(&every, b"", Some(&all[1]), 2), all[2..4]);
    assert_eq!(view.read.get(), 2, "a page of two reads two of the nine rows");
}

/// The contract's default body (a Memory that does not replace it) answers what Memory's range read answers.
#[test]
fn the_default_body_of_the_contract_answers_as_the_range_read_does() {
    let mut v = Vault::new();
    for n in 0..5u64 {
        record(&mut v, 10 + n, "a record", &format!("act-{n}/1"));
    }
    let view = v.view();
    let by_default = ScopedMemory::for_reader(ReaderScope::sealed(everyone()));
    let keys = |rows: Vec<Seen>| rows.into_iter().map(|seen| seen.key).collect::<Vec<_>>();
    let all = keys(NarrowedMemory.read_rows(&view, &TABLE_RECORD, &Filter::default(), 0));
    assert_eq!(all.len(), 5);
    for (after, limit) in [(None, 0), (None, 2), (Some(all[1].key.as_slice()), 2), (Some(all[4].key.as_slice()), 2)] {
        let ranged = keys(NarrowedMemory.read_rows_after(&view, &TABLE_RECORD, &Filter::default(), b"", after, limit));
        assert_eq!(keys(by_default.read_rows_after(&view, &TABLE_RECORD, &Filter::default(), b"", after, limit)), ranged, "after {after:?}, limit {limit}");
        assert!(ranged.len() <= 5 && (limit == 0 || ranged.len() <= limit));
    }
}
