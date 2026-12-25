//! The time of an act is over while a hit of its question is handled (row
//! a-turn-of-hits-is-read-while-the-act-has-time). The turn reader (`core_memory::read::read_back`) looks at the time
//! before each hit it reads: no hit after that one reaches the sink, and the view knows it was cut; where no hit is left,
//! nothing was cut. The clock here moves as a hit is handled, by the test's hand, and never by a look at it.

use super::body_moves::{Vault, everyone, record};
use core_base::register::Name;
use core_memory::index::{search, sights_reach, walk_words, whole_sight};
use core_memory::{Found, narrow_hits, narrowed};
use core_rows::memory::{Hit, Query, TABLE_RECORD};
use core_rows::store::{Row, RowKey, View};
use core_rows::words::Facet;
use core_store::Snapshot;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

/// The hits of the one question: two turns of the turn reader, each of the 64 it reads together at most.
const HITS: usize = 128;

/// A snapshot read by an act whose time is over once `ends` hits were handled.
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
    /// A look was told that the time is over. The Gate's view of an act says so by this name, and its receipt as
    /// `partial`.
    fn reads_were_cut(&self) -> bool {
        self.cut.get()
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

/// A reader of a question's hits: those it hands on, in their order, of a question of so many (0: every one).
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

/// What `reader` hands on by an act whose time is over once `ends` hits were handled, and whether its view was cut.
fn handed(store: &Snapshot, reader: Reader, limit: usize, ends: usize) -> (Vec<RowKey>, bool) {
    let act = Act {
        store,
        handled: RefCell::default(),
        ends,
        into_a_list: Cell::new(false),
        cut: Cell::new(false),
    };
    let given = reader(&act, limit);
    (given, act.reads_were_cut())
}

/// The time is over at a hit of the first turn, and at one of the second.
fn stops_inside_its_sink(reader: Reader) {
    let store = herons();
    for (limit, last) in [(40, 30), (0, 70)] {
        let (whole, _) = handed(&store, reader, limit, usize::MAX);
        let (given, cut) = handed(&store, reader, limit, last);
        assert_eq!((given.len(), cut), (last, true), "limit {limit}");
        assert_eq!(given, whole[..last], "limit {limit}");
    }
}

fn is_whole_at_its_last_hit(reader: Reader) {
    let store = herons();
    for (limit, hits) in [(40, 40), (0, HITS)] {
        let (whole, _) = handed(&store, reader, limit, usize::MAX);
        assert_eq!(whole.len(), hits, "limit {limit}");
        let given = handed(&store, reader, limit, hits);
        assert_eq!(given, (whole, false), "limit {limit}");
    }
}

#[test]
fn the_walks_give_stops_at_a_deadline_passed_inside_its_sink() {
    stops_inside_its_sink(the_walks_give);
}

#[test]
fn the_walks_give_with_the_deadline_passed_at_its_last_hit_is_whole_and_not_cut() {
    is_whole_at_its_last_hit(the_walks_give);
}

#[test]
fn narrow_hits_stops_at_a_deadline_passed_inside_its_sink() {
    stops_inside_its_sink(hits_narrowed);
}

#[test]
fn narrow_hits_with_the_deadline_passed_at_its_last_hit_is_whole_and_not_cut() {
    is_whole_at_its_last_hit(hits_narrowed);
}

#[test]
fn plain_search_stops_at_a_deadline_passed_inside_its_sink() {
    stops_inside_its_sink(the_plain_search);
}

#[test]
fn plain_search_with_the_deadline_passed_at_its_last_hit_is_whole_and_not_cut() {
    is_whole_at_its_last_hit(the_plain_search);
}

#[test]
fn narrowed_search_each_stops_at_a_deadline_passed_inside_its_sink() {
    stops_inside_its_sink(the_search_hit_by_hit);
}

#[test]
fn narrowed_search_each_with_the_deadline_passed_at_its_last_hit_is_whole_and_not_cut() {
    is_whole_at_its_last_hit(the_search_hit_by_hit);
}
