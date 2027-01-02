//! A read whose act runs out of time on its way (row an-acts-deadline-cuts-the-cores-reads). Each read of the index is
//! cut here at EVERY look it takes at the clock, from its first on: each time it answers, with rows of the whole answer
//! and no other, and the first read that no look cuts answers with the whole.

use super::graph_selected::Written;
use super::*;
use crate::index::vector::score_by_graph;
use crate::index::vector_rows::SpaceGraph;
use core_rows::store::{LOOKED_AT_PAST_DEADLINE, ROWS_A_LOOK};
use std::cell::{Cell, RefCell};

/// More rows than a scan takes between two looks at the clock.
const ROWS: usize = ROWS_A_LOOK + 12;

/// A snapshot read by an act whose time is over once it has looked at the clock `left` times.
pub(super) struct Ends<'a> {
    store: &'a Snapshot,
    limit: usize,
    looks: Cell<usize>,
    kept: RefCell<Vec<Vec<u8>>>,
}
impl<'a> Ends<'a> {
    pub(super) fn new(store: &'a Snapshot, limit: usize) -> Self {
        Self {
            store,
            limit,
            looks: Cell::default(),
            kept: RefCell::default(),
        }
    }
    pub(super) fn cut(&self) -> bool {
        self.looks.get() > self.limit
    }
}
impl View for Ends<'_> {
    fn past_deadline(&self) -> bool {
        self.looks.set(self.looks.get() + 1);
        self.cut()
    }
    fn word_index(&self) -> Option<&dyn core_rows::words::WordIndex> {
        self.store.word_index()
    }
    fn keep(&self, _what: &[u8], sum: &[u8]) {
        self.kept.borrow_mut().push(sum.to_vec());
    }
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.store.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.store.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.store.seq()
    }
}

pub(super) fn cuts<T: std::fmt::Debug + PartialEq>(
    store: &Snapshot,
    whole: &T,
    run: impl Fn(&Ends<'_>) -> T,
) -> Vec<T> {
    let clock = Ends::new(store, usize::MAX);
    assert_eq!(run(&clock), *whole);
    let mut cuts = Vec::new();
    for limit in 0..=clock.looks.get() {
        let view = Ends::new(store, limit);
        let found = run(&view);
        assert_eq!(view.cut(), limit < clock.looks.get());
        if view.cut() {
            cuts.push(found)
        } else {
            assert_eq!(found, *whole);
        }
    }
    cuts
}

type Found = Vec<(Vec<u8>, f32)>;

fn rows_of(hits: Vec<Hit>) -> Found {
    let row = |hit: Hit| (encode_row_key(&hit.row), hit.score);
    hits.into_iter().map(row).collect()
}

/// What `read` finds when its time is over at its first look at the clock, at its second, and so on, up to the last look
/// it takes.
fn cut_at_every_look(
    store: &Snapshot,
    whole: &Found,
    read: impl Fn(&Ends<'_>) -> Found,
) -> Vec<Found> {
    let given: BTreeSet<&Vec<u8>> = whole.iter().map(|(row, _)| row).collect();
    let cut = cuts(store, whole, read);
    for (look, found) in cut.iter().enumerate() {
        assert!(
            found.iter().all(|(key, _)| given.contains(key)),
            "unknown result at cutoff {look}"
        );
    }
    cut
}

fn finds_a_part(cut: &[Found], whole: &Found) -> bool {
    cut.iter()
        .any(|some| !some.is_empty() && some.len() < whole.len())
}

/// `rows` notes: the words of the question in each, a vector of its own, and two links that lead on from one node.
fn notes(rows: usize) -> Snapshot {
    let (store, mut w) = Store::open_in_memory();
    for n in 0..rows {
        let (near, far) = (format!("near {n}"), format!("far {n}"));
        let (near, far) = (near.as_str(), far.as_str());
        let links = [("seed", near, 1.0), (near, far, 1.0)];
        let text = format!("heron river 1 {n}");
        let row = key(&NOTE, &format!("r{n}"));
        index(
            &store,
            &mut w,
            &doc(&row, room("a"), 100 + n as u64, 0, &text, &links),
        );
    }
    drain_vectors(&store, &mut w, &Written);
    store.snapshot()
}

/// By the packed index and by the index rows. The sum of the documents a search counted is handed over to be kept only
/// where it counted all of them: a part of it would score the searches after this one.
#[test]
fn a_word_search_is_cut_at_any_look_and_keeps_no_sum_of_a_part() {
    let store = notes(ROWS);
    let words = Some("heron river".to_string());
    let query = Query {
        words,
        limit: usize::MAX,
        ..Query::default()
    };
    // A sight with a window sees nothing whole, so the packed index asks for each document it counts.
    let scope = reader(vec![sight(world(), Some(1), u8::MAX)]);
    let whole = rows_of(search(&store, &scope, &query));
    assert_eq!(whole.len(), ROWS);

    let packed = cut_at_every_look(&store, &whole, |view| rows_of(search(view, &scope, &query)));
    let sums = RefCell::new(BTreeSet::new());
    let by_rows = cut_at_every_look(&store, &whole, |view| {
        let found = rows_of(search_narrowed(view, &query));
        sums.borrow_mut().extend(view.kept.take());
        found
    });
    for cut in [packed, by_rows] {
        assert!(
            cut[0].is_empty(),
            "with no time at all it finds nothing, and says so"
        );
        assert!(finds_a_part(&cut, &whole));
    }
    assert_eq!(
        sums.borrow().len(),
        1,
        "the one sum handed over is the whole one"
    );
}

/// By the scan and by the graph, whose beam ends with the nearest it met. The nodes that choose between the two are
/// counted a few at a time, and none is counted twice or left out.
#[test]
fn a_vector_search_is_cut_at_any_look_on_either_path() {
    let store = notes(ROWS);
    let wanted = vec![1.0, 0.0];
    let query = Query {
        vector: Some(wanted.clone()),
        limit: usize::MAX,
        ..Query::default()
    };
    let whole = rows_of(search_narrowed(&store, &query));
    assert_eq!(whole.len(), ROWS);
    let by_scan = cut_at_every_look(&store, &whole, |view| {
        rows_of(search_narrowed(view, &query))
    });
    assert!(by_scan[0].is_empty() && finds_a_part(&by_scan, &whole));
    let graph = SpaceGraph::new(&store, unnamed_space());
    let counted = [100, ROWS_A_LOOK, GRAPH_FROM].map(|most| graph.nodes_up_to(most));
    assert_eq!(counted, [100, ROWS_A_LOOK, ROWS]);

    // Fewer nodes than a beam holds: the whole answer is every one of them.
    let few = notes(40);
    let near = |view: &dyn View| -> Found {
        let (scope, mut scores) = (sees_all(), BTreeMap::new());
        let narrowing = Narrowing::Scope(&scope);
        let space = unnamed_space();
        score_by_graph(
            view,
            narrowing,
            &BTreeSet::new(),
            &wanted,
            space,
            &mut scores,
        );
        let row = |(row, score): (RowKey, f64)| (encode_row_key(&row), score as f32);
        scores.into_iter().map(row).collect()
    };
    let whole = near(&few);
    assert_eq!(whole.len(), 40);
    let by_graph = cut_at_every_look(&few, &whole, |view| near(view));
    assert!(finds_a_part(&by_graph, &whole));
}

#[test]
fn a_walk_is_cut_at_any_look_and_gives_the_nodes_it_had_reached() {
    let store = notes(ROWS);
    let walk = |view: &dyn View| -> Found {
        let reached = graph_walk(view, &sees_all(), &[id("seed")], 2);
        let node = |(node, weight): (Id, f32)| (node.to_stored().to_vec(), weight);
        reached.into_iter().map(node).collect()
    };
    let whole = walk(&store);
    assert_eq!(
        whole.len(),
        1 + 2 * ROWS,
        "the seed, and two links on from it"
    );
    let cut = cut_at_every_look(&store, &whole, |view| walk(view));
    assert_eq!(cut[0].len(), 1, "with no time at all it stands on its seed");
    assert!(finds_a_part(&cut[1..], &whole));
}

/// The first entries of a page are read whatever the time, so a list read page by page always goes on, and what the cut
/// page left out is what the next one begins with.
#[test]
fn a_page_of_the_newest_is_cut_at_any_look_and_the_next_page_goes_on_from_there() {
    let (store, mut w) = Store::open_in_memory();
    for n in 0..ROWS {
        let row = crate::entity_key(crate::EntityId(id(&format!("e{n}"))));
        index(
            &store,
            &mut w,
            &doc(&row, room("a"), 100 + n as u64, 0, "a page", &[]),
        );
    }
    let store = store.snapshot();
    let read = |row: &RowKey| store.get(&text_key(&encode_row_key(row)));
    let page = |view: &dyn View, after: Option<&[u8]>| {
        let any = |_: &IndexedRow| true;
        let most = usize::MAX;
        let (rows, last) = newest_rows(view, &room("a"), "", false, None, after, most, &any, &read);
        let row = |(row, _): (RowKey, Row)| (encode_row_key(&row), 0.0);
        (rows.into_iter().map(row).collect::<Found>(), last)
    };
    let whole = page(&store, None).0;
    assert_eq!(whole.len(), ROWS);
    let cut = cut_at_every_look(&store, &whole, |view| {
        let (first, last) = page(view, None);
        let rest = last.map(|last| page(&store, Some(&last)).0);
        assert_eq!([first.clone(), rest.unwrap_or_default()].concat(), whole);
        first
    });
    let lengths: Vec<usize> = cut.iter().map(Vec::len).collect();
    assert_eq!(lengths, (LOOKED_AT_PAST_DEADLINE..ROWS).collect::<Vec<_>>());
}

/// The scores look at the clock once for each part of the postings as they stand, for a part of which none counts too:
/// here 128 postings of another table come first, and the time is over at the fourth look, before the one that counts.
#[test]
fn a_part_of_which_no_posting_counts_is_a_look_at_the_clock_too() {
    let (store, mut w) = Store::open_in_memory();
    for n in 0..128 {
        let row = key(&LETTER, &format!("r{n}"));
        index(&store, &mut w, &doc(&row, room("a"), 100, 0, "heron", &[]));
    }
    let row = key(&NOTE, "last");
    index(&store, &mut w, &doc(&row, room("a"), 100, 0, "heron", &[]));
    let store = store.snapshot();
    let query = Query {
        words: Some("heron".into()),
        tables: vec![NOTE],
        limit: 10,
        ..Query::default()
    };
    let scope = sees_all();
    let index = store.word_index().unwrap();
    let whole = |_: &core_rows::words::Facet| true;
    let found_in = |looks: usize| {
        let view = Ends::new(&store, looks);
        let mut hits = Vec::new();
        let inside = |_: &Place| true;
        crate::index::impact::walk_words(
            &store,
            &view,
            &query,
            Some(&scope),
            &inside,
            &whole,
            &mut |hit| {
                hits.push(hit);
                true
            },
        );
        (hits.len(), view.looks.get())
    };
    let term = crate::index::words::query_terms("heron").next().unwrap();
    let parts: Vec<usize> = index
        .lots(&term)
        .iter()
        .map(|lot| lot.documents.len())
        .collect();
    assert_eq!(parts, [129]);
    assert_eq!(
        found_in(3),
        (0, 4),
        "two looks for the frequency, and one for the part that counts nothing"
    );
    assert_eq!(found_in(usize::MAX - 1).0, 1);
}
