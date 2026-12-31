//! Compare the range reads with a whole-table read on the same Store snapshot.

use super::*;
use crate::{entity_draft, narrowed};
use core_base::fingerprint::Purpose;
use core_rows::scope::{Sight, level};
use core_rows::store::{Batch, Change, RowIndex, Stamp};
use core_store::{Snapshot, Store};
use std::cell::Cell;

struct Counted<'a> {
    view: &'a dyn View,
    scans: Cell<usize>,
    ranges: Cell<usize>,
    indexed: Cell<usize>,
    checks: Cell<usize>,
    cut: usize,
    largest: Cell<usize>,
    rows: Cell<usize>,
}

impl<'a> Counted<'a> {
    fn new(view: &'a dyn View) -> Self {
        Self {
            view,
            scans: Cell::new(0),
            ranges: Cell::new(0),
            indexed: Cell::new(0),
            checks: Cell::new(0),
            cut: usize::MAX,
            largest: Cell::new(0),
            rows: Cell::new(0),
        }
    }
}

impl View for Counted<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.view.get(key)?;
        self.rows.set(self.rows.get() + 1);
        Some(row)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.scans.set(self.scans.get() + 1);
        let rows = self.view.scan(table, prefix);
        self.rows.set(self.rows.get() + rows.len());
        rows
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.ranges.set(self.ranges.get() + 1);
        self.largest.set(self.largest.get().max(limit));
        let rows = self.view.scan_range(table, from, to, limit);
        self.rows.set(self.rows.get() + rows.len());
        rows
    }

    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        self.indexed.set(self.indexed.get() + 1);
        self.view.indexed_entries(index, from, to, limit)
    }

    fn past_deadline(&self) -> bool {
        let check = self.checks.get();
        self.checks.set(check + 1);
        check >= self.cut
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

// Eight withheld at either end. In between, each four in key order are private, filtered
// out by kind, archived, and visible respectively. The last page of five is exactly full.
fn listing() -> (Snapshot, ScopeValue, Filter) {
    let ids = (0..=255u8).map(|n| EntityId::of(&[&[n]])).collect();
    listing_with(ids, None)
}

fn listing_with(mut ids: Vec<EntityId>, index: Option<RowIndex>) -> (Snapshot, ScopeValue, Filter) {
    let id = |s: &str| Id::of(Purpose::new("test.memory.pages"), &[s.as_bytes()]);
    let place = Place::whole_world(id("world"));
    let stamp = Stamp {
        who: id("writer"),
        when: Moment(1),
        basis: id("act"),
        machine: id("machine"),
    };
    let note = Name::new("test.note");
    ids.sort();
    let mut batch = Batch::new();
    for (i, entity) in ids.into_iter().enumerate() {
        let kind = if i % 4 == 1 {
            Name::new("test.other")
        } else {
            note.clone()
        };
        let mut body = EntityBody::new(kind, format!("row {i}"));
        if !(8..248).contains(&i) || i % 4 == 0 {
            body.level = level::PRIVATE;
        }
        let draft = entity_draft(entity, place, &body);
        if i % 4 == 2 {
            batch = batch.put(crate::marks::archive_draft(&draft.key, place, stamp.when));
        }
        batch = batch.put(draft);
    }
    let (store, mut handle) = Store::open_in_memory();
    if let Some(index) = index {
        handle.keep_index(index);
    }
    handle.apply(Change::from_batch(batch, &stamp)).unwrap();
    let scope = ScopeValue {
        reader: id("reader"),
        at: Moment(2),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: level::PUBLIC,
        }],
    };
    let filter = Filter {
        kinds: vec![note],
        ..Filter::default()
    };
    (store.snapshot(), scope, filter)
}

#[test]
fn read_page_uses_bounded_scan_range_and_matches_full_scan_with_withheld_rows() {
    let (snapshot, scope, filter) = listing();
    let full: Vec<_> = snapshot
        .scan(&TABLE_ENTITY, b"")
        .into_iter()
        .filter(|(_, row)| filter.selects(row))
        .filter_map(|(bytes, row)| {
            let key = RowKey::new(TABLE_ENTITY, bytes);
            read_row(&snapshot, &scope, &key).map(|_| Seen { key, row })
        })
        .collect();
    assert_eq!(full.len(), 60);
    for limit in [5, 7, 0, full.len()] {
        let size = if limit == 0 { full.len() } else { limit };
        let mut pages = full.chunks(size).peekable();
        let mut after = None;
        while let Some(expected) = pages.next() {
            let view = Counted::new(&snapshot);
            let (page, next) =
                read_page(&view, &scope, &TABLE_ENTITY, &filter, after.as_ref(), limit);
            assert_eq!(page, expected);
            let cursor = pages.peek().map(|_| Cursor {
                table: TABLE_ENTITY,
                after: expected.last().unwrap().key.key.clone(),
            });
            assert_eq!(next, cursor);
            assert_eq!(view.scans.get(), 0);
            assert!(view.ranges.get() > 0);
            assert!(view.largest.get() <= ROWS_A_LOOK);
            if limit == 5 {
                // Include the lookahead, the hidden ends, and up to two point reads per row.
                assert!(view.rows.get() <= 3 * (8 + 4 * (limit + 1)));
            }
            after = next;
        }
    }
    let none = ScopeValue::nothing(scope.reader, scope.at);
    let empty = read_page(&snapshot, &none, &TABLE_ENTITY, &filter, None, 5);
    assert_eq!(empty, (vec![], None));
}

#[test]
fn narrowed_listing_replaces_filtered_and_archived_rows_without_reading_the_table() {
    let (snapshot, _, filter) = listing();
    let view = Counted::new(&snapshot);
    let expected: Vec<_> = snapshot
        .scan(&TABLE_ENTITY, b"")
        .into_iter()
        .filter(|(_, row)| filter.selects(row))
        .map(|(bytes, row)| Seen {
            key: RowKey::new(TABLE_ENTITY, bytes),
            row,
        })
        .filter(|seen| !crate::is_archived(&snapshot, &seen.key))
        .take(5)
        .collect();
    assert_eq!(
        narrowed::read_rows(&view, &TABLE_ENTITY, &filter, 5),
        expected
    );
    assert_eq!(view.scans.get(), 0);
    assert!(view.ranges.get() > 0);
    assert!(view.rows.get() <= 15);
}

#[test]
fn counts_narrow_the_whole_listing_in_bounded_ranges() {
    let (snapshot, scope, filter) = listing();
    let view = Counted::new(&snapshot);
    assert_eq!(count_rows(&view, &scope, &TABLE_ENTITY, &filter), 60);
    assert_eq!(view.scans.get(), 0);
    assert!(view.ranges.get() > 1);
    assert!(view.largest.get() <= ROWS_A_LOOK);
    let view = Counted::new(&snapshot);
    assert_eq!(narrowed::count_rows(&view, &TABLE_ENTITY, &filter), 128);
    assert_eq!(view.scans.get(), 0);
    assert!(view.ranges.get() > 1);
    assert!(view.largest.get() <= ROWS_A_LOOK);
}

// One in four rows is of the other kind, so even that walk must refill.
fn deadline_listing() -> (Snapshot, Filter, Vec<Seen>) {
    let ids = (0..4 * (ROWS_A_LOOK + 1))
        .map(|n| EntityId::of(&[&n.to_be_bytes()]))
        .collect();
    let (snapshot, _, mut filter) = listing_with(ids, Some(ENTITY_BY_KIND));
    filter.kinds.push(Name::new("test.other"));
    let whole = snapshot
        .scan(&TABLE_ENTITY, b"")
        .into_iter()
        .map(|(bytes, row)| Seen {
            key: RowKey::new(TABLE_ENTITY, bytes),
            row,
        })
        .collect();
    (snapshot, filter, whole)
}

#[test]
fn read_scan_deadline_scanned_table_stops_before_next_lot() {
    let (snapshot, mut filter, whole) = deadline_listing();
    filter.kinds.truncate(1);
    // The second row fails the kind filter. Only the first and last survive both tests.
    let shown = |key: &RowKey, _: &Row| key <= &whole[1].key || key == &whole.last().unwrap().key;
    let lots = whole.len().div_ceil(ROWS_A_LOOK);
    for cut in 0..=lots {
        let view = Counted {
            cut,
            ..Counted::new(&snapshot)
        };
        let got: Vec<_> =
            matching_rows_scanned(&view, &TABLE_ENTITY, &filter, b"", None, 0, shown).collect();
        let expected: Vec<_> = whole
            .iter()
            .take(cut * ROWS_A_LOOK)
            .filter(|seen| filter.selects(&seen.row) && shown(&seen.key, &seen.row))
            .cloned()
            .collect();
        assert_eq!(view.ranges.get(), cut);
        assert_eq!(view.checks.get(), (cut + 1).min(lots));
        assert_eq!(got, expected, "cut {cut}");
    }
}

#[test]
fn read_scan_deadline_by_kind_stops_without_falling_back_to_table_scan() {
    let (snapshot, filter, whole) = deadline_listing();
    let lots: usize = filter
        .kinds
        .iter()
        .map(|kind| whole.iter().filter(|seen| seen.row.kind == *kind).count() / ROWS_A_LOOK + 1)
        .sum();
    for cut in 0..=lots {
        let view = Counted {
            cut,
            ..Counted::new(&snapshot)
        };
        let table = TABLE_ENTITY;
        let mut rows = matching_rows(&view, &table, &filter, b"", None, 0, |_, _| true);
        let got: Vec<_> = rows.by_ref().collect();
        assert!(rows.next().is_none());
        assert_eq!(view.ranges.get(), 0);
        assert_eq!(view.indexed.get(), cut);
        assert_eq!(view.checks.get(), (cut + 1).min(lots));
        assert_eq!(got.is_empty(), cut < filter.kinds.len());
        assert_eq!(got.len() == whole.len(), cut == lots);
        assert_eq!(got, &whole[..got.len()], "cut {cut}");
    }
}

#[test]
fn read_scan_deadline_no_deadline_matches_full_scan_and_by_kind_identical() {
    let (snapshot, filter, whole) = deadline_listing();
    let view = Counted::new(&snapshot);
    let scanned: Vec<_> =
        matching_rows_scanned(&view, &TABLE_ENTITY, &filter, b"", None, 0, |_, _| true).collect();
    let by_kind: Vec<_> =
        matching_rows(&view, &TABLE_ENTITY, &filter, b"", None, 0, |_, _| true).collect();
    assert!(view.ranges.get() > 3);
    assert!(view.indexed.get() > 3);
    assert_eq!(scanned, whole);
    assert_eq!(by_kind, whole);
}
