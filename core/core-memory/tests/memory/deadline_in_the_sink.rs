use super::fixture::{Vault, everyone, record};
use core_base::register::Name;
use core_memory::index::{search, sights_reach, walk_words, whole_sight};
use core_memory::{Found, narrow_hits, narrowed};
use core_rows::memory::{Hit, Query, TABLE_RECORD};
use core_rows::store::{Row, RowKey, View};
use core_rows::words::Facet;
use core_store::Snapshot;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

const HITS: usize = 128;

struct Act<'a> {
    store: &'a Snapshot,
    /// The hits handled so far: how many they are is the time.
    handled: RefCell<BTreeSet<RowKey>>,
    ends: usize,
    /// The sink is a list Memory makes itself: a hit is handled as its row is read for the list.
    into_a_list: Cell<bool>,
    cut: Cell<bool>,
}

impl Act<'_> {
    fn handles(&self, hit: &RowKey) {
        self.handled.borrow_mut().insert(hit.clone());
    }
}

impl View for Act<'_> {
    fn past_deadline(&self) -> bool {
        if self.handled.borrow().len() >= self.ends {
            self.cut.set(true);
        }
        self.cut.get()
    }
    fn get(&self, key: &RowKey) -> Option<Row> {
        if self.into_a_list.get() && key.table == TABLE_RECORD {
            self.handles(key);
        }
        self.store.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.store.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.store.seq()
    }
}

type Reader = fn(&Act<'_>, usize) -> Vec<RowKey>;

fn question(limit: usize) -> Query {
    Query {
        words: Some("heron".into()),
        limit,
        ..Query::default()
    }
}

fn the_walks_give(act: &Act<'_>, limit: usize) -> Vec<RowKey> {
    let scope = everyone();
    let mut given = Vec::new();
    let mut each = |hit: Hit| {
        act.handles(&hit.row);
        given.push(hit.row);
        given.len() != limit
    };
    walk_words(
        act.store,
        act,
        &question(limit),
        Some(&scope),
        &sights_reach(&scope),
        &|facet: &Facet| whole_sight(&scope, facet),
        &mut each,
    )
    .expect("the store counts its words");
    given
}

fn rows_of(found: Vec<Found>) -> Vec<RowKey> {
    found.into_iter().map(|one| one.hit.row).collect()
}

fn hits_narrowed(act: &Act<'_>, limit: usize) -> Vec<RowKey> {
    act.into_a_list.set(true);
    let hits = search(act.store, &everyone(), &question(usize::MAX));
    rows_of(narrow_hits(act, &everyone(), hits, limit))
}

fn the_plain_search(act: &Act<'_>, limit: usize) -> Vec<RowKey> {
    act.into_a_list.set(true);
    rows_of(narrowed::plain_search(act, &question(limit)))
}

fn the_search_hit_by_hit(act: &Act<'_>, limit: usize) -> Vec<RowKey> {
    let mut given = Vec::new();
    narrowed::search_each(act, &question(limit), &mut |one| {
        act.handles(&one.hit.row);
        given.push(one.hit.row);
        true
    });
    given
}

fn herons() -> Snapshot {
    let mut v = Vault::new();
    for n in 0..HITS as u64 {
        let text = format!("a heron by the weir {n}");
        record(&mut v, 100 + n, &text, &format!("origin {n}"));
    }
    v.view()
}

fn handed(store: &Snapshot, reader: Reader, limit: usize, ends: usize) -> (Vec<RowKey>, bool) {
    let act = Act {
        store,
        handled: RefCell::default(),
        ends,
        into_a_list: Cell::new(false),
        cut: Cell::new(false),
    };
    let given = reader(&act, limit);
    (given, act.cut.get())
}

#[test]
fn search_stops_after_the_last_accepted_hit_without_cutting_a_complete_page() {
    let store = herons();
    let readers: [(&str, Reader); 4] = [
        ("walk_words", the_walks_give),
        ("narrow_hits", hits_narrowed),
        ("plain_search", the_plain_search),
        ("search_each", the_search_hit_by_hit),
    ];
    for (name, reader) in readers {
        for (limit, total, last) in [(40, 40, 30), (0, HITS, 70)] {
            let (whole, cut) = handed(&store, reader, limit, usize::MAX);
            assert_eq!((whole.len(), cut), (total, false), "{name}, limit {limit}");
            // A deadline cannot take away the best twenty hits.
            for stop in [1, 20, last, total - 1, total] {
                let (given, cut) = handed(&store, reader, limit, stop);
                assert_eq!(
                    given,
                    whole[..stop.max(20)],
                    "{name}, limit {limit}, stop {stop}"
                );
                assert_eq!(cut, stop < total, "{name}, limit {limit}, stop {stop}");
            }
        }
    }
}
