//! Tests of the index kernels. Each applies batches as the Gate would: `Change::from_batch` on a
//! store opened in memory, the vector markers drained with the clear of the token taken.

use crate::stored::Body;
use super::*;
use core_base::fingerprint::Purpose;
use core_base::register::Refusal;
use core_rows::scope::{Axis, Window};
use core_scope::Sight;
use core_rows::store::{Change, Committed, Op, Row, Stamp, words as store_words};
use core_store::{Snapshot, Store, WriteHandle};

/// The kernels' rules ported from the old engine: the word score over channels, the space of a vector.
mod kernel;
/// The two paths of the vector leg of the one search, compared over random small spaces.
mod vector_lazy;
mod graph_recall;
mod graph_selected;
mod graph_store_time;
/// Each read of the index cut at every look it takes at the clock.
mod deadline;
/// The places a search names: what it finds, and every number, is of the rows inside them alone.
mod inside;
mod stored_vector;
mod tagged_vectors;

const P: Purpose = Purpose::new("test.memory.index");
const NOTE: Name = Name::new("test.note");
const LETTER: Name = Name::new("test.letter");
const ALL: Indexed = Indexed { words: true, vector: true, graph: true };

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn world() -> Place {
    Place::whole_world(id("world"))
}
fn room(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..world() }
}
fn stamp(at: u64) -> Stamp {
    let x = id("gate");
    Stamp { who: x, when: Moment(at), basis: x, machine: x }
}
fn key(table: &Name, k: &str) -> RowKey {
    RowKey::new(table.clone(), k.as_bytes())
}
fn doc(row: &RowKey, place: Place, written: u64, level: u8, text: &str, edges: &[(&str, &str, f32)]) -> IndexDoc {
    IndexDoc {
        row: row.clone(),
        place,
        written: Moment(written),
        level,
        text: Some(text.to_string()),
        edges: edges.iter().map(|(a, b, w)| (id(a), id(b), *w)).collect(),
        sources: Vec::new(),
        edited: None,
        facets: Vec::new(),
    }
}
fn reader(sights: Vec<Sight>) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights }
}
fn sight(place: Place, from: Option<u64>, floor: u8) -> Sight {
    Sight { place, window: Window { from: from.map(Moment), until: None }, floor }
}
fn sees_all() -> ScopeValue {
    reader(vec![sight(world(), None, u8::MAX)])
}

fn apply(w: &mut WriteHandle, batch: Batch) -> Result<Committed, Refusal> {
    w.apply(Change::from_batch(batch, &stamp(1)))
}
fn index(store: &Store, w: &mut WriteHandle, d: &IndexDoc) {
    let batch = entries_for(&store.snapshot(), d, &ALL);
    apply(w, batch).expect("an index batch built on the latest moment applies");
}
fn remove(store: &Store, w: &mut WriteHandle, row: &RowKey) {
    let batch = remove_entries(&store.snapshot(), row);
    apply(w, batch).expect("a removal built on the latest moment applies");
}

/// A test embedder: counts of the letters a to e, and a little for every other character.
struct Letters;
impl Embedder for Letters {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        let mut v = vec![0f32; 6];
        for c in text.chars() {
            match c {
                'a'..='e' => v[(c as u8 - b'a') as usize] += 1.0,
                _ => v[5] += 0.1,
            }
        }
        Some(v)
    }
}
/// An empty port: no embedder answers.
struct Silent;
impl Embedder for Silent {
    fn embed(&self, _: &str) -> Option<Vec<f32>> {
        None
    }
}

/// The Gate's drain of the vector markers: take each, fill it, clear it with the token taken.
fn drain_vectors(store: &Store, w: &mut WriteHandle, embedder: &dyn Embedder) {
    for marker in store.markers(&WORK_VECTOR) {
        let mut change = match vector_fill(&store.snapshot(), &marker.key, embedder) {
            VectorFill::Filled(batch) => Change::from_batch(batch, &stamp(2)),
            VectorFill::NothingOwed => Change::default(),
            VectorFill::NoAnswer => continue,
        };
        change.ops.push(Op::Clear { work: marker.work.clone(), key: marker.key.clone(), token: marker.token });
        w.apply(change).expect("a fill built on the latest moment applies");
    }
}

/// Every row of every index table, key and body (the stamps left out).
fn index_rows(view: &Snapshot) -> BTreeMap<RowKey, Vec<u8>> {
    let mut out = BTreeMap::new();
    for table in INDEX_TABLES {
        for (k, row) in view.scan(table, &[]) {
            out.insert(RowKey::new(table.clone(), k), row.body);
        }
    }
    out
}

/// The indexed row that an index row names, read with its table's body type.
fn names(table: &Name, row: &Row) -> Option<RowKey> {
    if table == &TABLE_ROW {
        row.body::<RowEntries>().map(|e| e.of.row)
    } else if table == &TABLE_POSTING {
        row.body::<Posting>().map(|e| e.of.row)
    } else if table == &TABLE_DOCUMENT {
        row.body::<WordDocument>().map(|e| e.of.row)
    } else if table == &TABLE_EDGE {
        row.body::<EdgeEntry>().map(|e| e.of.row)
    } else if table == &TABLE_TEXT {
        row.body::<TextEntry>().map(|e| e.of.row)
    } else if table == &TABLE_VECTOR {
        read_vector_entry(row).map(|e| e.of.row)
    } else if table == &TABLE_VECTOR_NODE {
        // A node of the vector graph names its row by its key and other rows in its list: the
        // tests that ask "what names this row" look at both themselves.
        assert!(row.body::<NodeEntry>().is_some(), "a node reads as a list of neighbours");
        None
    } else {
        assert!(row.body::<WordCount>().is_some(), "every index table is named here");
        None
    }
}

/// A partition's counts, summed from its word documents (fourth pass: no shared count row).
fn count_of(view: &Snapshot, table: &Name, place: Place, level: u8) -> Option<WordCount> {
    let tables = BTreeSet::from([table.clone()]);
    counts_in(view, &tables).into_iter().find(|c| c.place == place && c.level == level && c.sources.is_empty())
}

#[test]
fn me_8_after_removal_no_index_row_names_the_row_and_the_counts_are_as_before() {
    let (store, mut w) = Store::open_in_memory();
    let (r1, r2, r3, r4) = (key(&NOTE, "r1"), key(&NOTE, "r2"), key(&NOTE, "r3"), key(&NOTE, "r4"));
    index(&store, &mut w, &doc(&r1, room("a"), 100, 0, "the river runs north", &[("n1", "n2", 1.0)]));
    index(&store, &mut w, &doc(&r2, room("a"), 100, 0, "a river and a road", &[("n2", "n3", 1.0)]));
    drain_vectors(&store, &mut w, &Letters);
    let before = index_rows(&store.snapshot());

    // r3 shares the partition of r1 and r2; r4 has a partition of its own.
    index(&store, &mut w, &doc(&r3, room("a"), 100, 0, "river stones", &[("n1", "n3", 2.0), ("n3", "n4", 1.0)]));
    index(&store, &mut w, &doc(&r4, room("b"), 100, 1, "stones by the road", &[("n4", "n1", 1.0)]));
    drain_vectors(&store, &mut w, &Letters);
    let view = store.snapshot();
    assert_eq!(count_of(&view, &NOTE, room("a"), 0).unwrap().documents, 3);
    assert!(view.get(&vector_key(&encode_row_key(&r3))).is_some(), "r3 had a vector before the removal");

    // One upkeep removes both, in one batch, from the row keys alone.
    let mut upkeep = Upkeep::new(&view);
    upkeep.remove(&r3).remove(&r4);
    apply(&mut w, upkeep.finish()).unwrap();

    let view = store.snapshot();
    // The lists of the vector graph are mended lazily (the notes, cw4-1): a node's list may still
    // name r3 or r4 until a fill rewrites it. Every other index row is as before, and so is the
    // set of nodes.
    let (now, then) = (index_rows(&view), before);
    let lists_left_out = |rows: &BTreeMap<RowKey, Vec<u8>>| rows.iter().filter(|(k, _)| k.table != TABLE_VECTOR_NODE).map(|(k, b)| (k.clone(), b.clone())).collect::<Vec<_>>();
    let nodes = |rows: &BTreeMap<RowKey, Vec<u8>>| rows.keys().filter(|k| k.table == TABLE_VECTOR_NODE).cloned().collect::<Vec<_>>();
    assert_eq!(lists_left_out(&now), lists_left_out(&then), "every index row, counts included, is as before r3 and r4");
    assert_eq!(nodes(&now), nodes(&then), "the nodes are the nodes before r3 and r4");
    let removed = [encode_row_key(&r3), encode_row_key(&r4)];
    for (_, node) in view.scan(&TABLE_VECTOR_NODE, &[]) {
        let list = node.body::<NodeEntry>().expect("a node reads").neighbours;
        assert!(list.iter().all(|n| removed.contains(n) || nodes(&now).contains(&node_key(&unnamed_space(), n))), "a list names a node or a removed row");
    }
    assert!(count_of(&view, &NOTE, room("b"), 1).is_none(), "the partition r4 alone made is gone");
    for table in INDEX_TABLES {
        for (k, row) in view.scan(table, &[]) {
            let named = names(table, &row);
            assert!(named != Some(r3.clone()) && named != Some(r4.clone()), "{table} still names a removed row");
            for gone in [&r3, &r4] {
                let encoded = encode_row_key(gone);
                assert!(!k.windows(encoded.len()).any(|w| w == encoded.as_slice()), "{table} keeps a key of a removed row");
            }
        }
    }
}

#[test]
fn fill_vector_gives_none_for_a_marker_whose_row_was_removed() {
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "a bed of reeds", &[]));
    let marker = store.markers(&WORK_VECTOR).pop().expect("a vector is owed");
    assert!(fill_vector(&store.snapshot(), &marker.key, &Letters).is_some(), "owed while the row is there");
    remove(&store, &mut w, &r);
    assert!(fill_vector(&store.snapshot(), &marker.key, &Letters).is_none());
    assert_eq!(vector_fill(&store.snapshot(), &marker.key, &Letters), VectorFill::NothingOwed);
    assert_eq!(vector_fill(&store.snapshot(), b"not a row key", &Letters), VectorFill::NothingOwed);
}

#[test]
fn entries_for_twice_for_a_changed_row_leaves_one_set_of_entries() {
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "alpha beta beta", &[("n1", "n2", 1.0)]));
    drain_vectors(&store, &mut w, &Letters);
    index(&store, &mut w, &doc(&r, room("b"), 120, 1, "gamma", &[("n2", "n3", 1.0)]));
    let view = store.snapshot();

    let postings: Vec<Posting> = view.scan(&TABLE_POSTING, &[]).into_iter().filter_map(|(_, r)| r.read()).collect();
    assert_eq!(postings.len(), 1);
    assert_eq!((postings[0].frequency[0], postings[0].length[0], postings[0].of.place), (1, 1, room("b")), "counted in the surface channel");
    let (terms, length) = channel_terms("gamma");
    assert_eq!((postings[0].frequency, postings[0].length), (terms["gamma"], length), "every channel's count and length is the new text's, none of the old one's");
    assert_eq!(view.scan(&TABLE_DOCUMENT, &[]).len(), 1);
    assert!(view.scan(&TABLE_COUNT, &[]).is_empty(), "no shared count row is written (fourth pass)");
    let counts = counts_in(&view, &BTreeSet::new());
    assert_eq!(counts.len(), 1);
    assert_eq!((counts[0].documents, counts[0].length, counts[0].place, counts[0].level), (1, 1, room("b"), 1));
    let edges: Vec<EdgeEntry> = view.scan(&TABLE_EDGE, &[]).into_iter().filter_map(|(_, r)| r.read()).collect();
    assert_eq!(edges.len(), 2);
    assert!(edges.iter().all(|e| [id("n2"), id("n3")].contains(&e.node) && e.of.place == room("b")));
    let lists: Vec<RowEntries> = view.scan(&TABLE_ROW, &[]).into_iter().filter_map(|(_, r)| r.read()).collect();
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].terms, [term_id("gamma")]);
    let text: TextEntry = view.get(&text_key(&encode_row_key(&r))).unwrap().read().unwrap();
    assert_eq!(text.text, "gamma");
    assert!(view.get(&vector_key(&encode_row_key(&r))).is_none(), "the old text's vector is gone; a new one is owed");
    assert_eq!(store.markers(&WORK_VECTOR).len(), 1);

    let words = |w: &str| Query { words: Some(w.to_string()), limit: 10, ..Query::default() };
    assert!(search(&view, &sees_all(), &words("alpha")).is_empty());
    assert_eq!(search(&view, &sees_all(), &words("gamma"))[0].row, r);
}

#[test]
fn a_rewrite_with_the_same_text_keeps_the_vector_and_owes_no_fill() {
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "same words", &[]));
    drain_vectors(&store, &mut w, &Letters);
    index(&store, &mut w, &doc(&r, room("b"), 130, 2, "same words", &[]));
    assert!(store.markers(&WORK_VECTOR).is_empty());
    let row = store.snapshot().get(&vector_key(&encode_row_key(&r))).unwrap();
    let vector = read_vector_entry(&row).unwrap();
    assert_eq!((vector.of.place, vector.of.written, vector.of.level), (room("b"), Moment(130), 2), "it carries the new version's place");
}

/// The token rule of the old engine's pending-embedding marker (ME29, ST-4): a vector is kept
/// only in the embedding space it was made in. A fill by an embedder of the same space owes
/// nothing; after the move of a change of space every row's vector is made again in the new one.
#[test]
fn me_29_a_vector_is_kept_only_in_the_embedding_space_it_was_made_in() {
    struct Doubled;
    impl Embedder for Doubled {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            Letters.embed(text).map(|v| v.into_iter().map(|x| x * 2.0 + 1.0).collect())
        }
        fn space(&self) -> Id {
            id("another model")
        }
    }
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "abc", &[]));
    drain_vectors(&store, &mut w, &Letters);
    let entry = |store: &Store| {
        let row = store.snapshot().get(&vector_key(&encode_row_key(&r))).unwrap();
        read_vector_entry(&row).unwrap()
    };
    let first = entry(&store);
    assert_eq!(first.space, unnamed_space());
    let marker_key = encode_row_key(&r);
    assert_eq!(vector_fill(&store.snapshot(), &marker_key, &Letters), VectorFill::NothingOwed, "the same space owes nothing");
    assert!(matches!(vector_fill(&store.snapshot(), &marker_key, &Doubled), VectorFill::Filled(_)), "another space owes the vector again");
    apply(&mut w, owe_vectors_again(&store.snapshot())).expect("the move of a change of space applies");
    assert_eq!(store.markers(&WORK_VECTOR).len(), 1, "every row with text is owed again");
    drain_vectors(&store, &mut w, &Doubled);
    let second = entry(&store);
    assert_eq!(second.space, id("another model"));
    assert_ne!(second.vector, first.vector, "the vector of the old space is replaced");
    assert!(store.markers(&WORK_VECTOR).is_empty());
}

/// The guard of the old score (`crates/oneiron/src/bm25/scoring.rs`, RT22): a term found in more
/// rows than the corpus counts (a word document was lost) still scores above zero, so a damaged
/// count never turns a hit into no hit.
#[test]
fn rt_22_a_term_found_in_more_rows_than_the_corpus_counts_still_scores_above_zero() {
    let (store, mut w) = Store::open_in_memory();
    let (a, b) = (key(&NOTE, "a"), key(&NOTE, "b"));
    let first = doc(&a, room("a"), 100, 0, "river stones", &[]);
    index(&store, &mut w, &first);
    index(&store, &mut w, &doc(&b, room("a"), 101, 0, "river reeds", &[]));
    apply(&mut w, Batch::new().delete(document_key(&IndexedRow::of(&first), &encode_row_key(&a)))).expect("a word document is lost");
    let hits = search(&store.snapshot(), &sees_all(), &Query { words: Some("river".into()), limit: 10, ..Query::default() });
    assert_eq!(hits.len(), 2, "both rows are still found");
    assert!(hits.iter().all(|h| h.score > 0.0 && h.score.is_finite()));
}

/// The word rule on the analyzer (ME28, RT22): text written without spaces is cut into terms, so
/// a word inside a Japanese sentence finds its row; text with spaces is cut as before.
#[test]
fn me_28_text_written_without_spaces_is_cut_into_terms_and_found_by_a_word_of_it() {
    assert_eq!(tokenise("The River, rose-2 times"), ["the", "river", "rose", "2", "times"]);
    assert!(tokenise("今日は川へ行きました").len() > 3, "a sentence without spaces is more than one term");
    let (store, mut w) = Store::open_in_memory();
    let (a, b) = (key(&NOTE, "a"), key(&NOTE, "b"));
    index(&store, &mut w, &doc(&a, room("a"), 100, 0, "今日は川へ行きました", &[]));
    index(&store, &mut w, &doc(&b, room("a"), 101, 0, "明日は山に登ります", &[]));
    let found = |words: &str| search(&store.snapshot(), &sees_all(), &Query { words: Some(words.into()), limit: 10, ..Query::default() }).into_iter().map(|h| h.row).collect::<Vec<_>>();
    assert_eq!(found("行きました").first(), Some(&a), "the row that holds the words ranks first");
    assert_eq!(found("登ります").first(), Some(&b));
    assert!(found("海").is_empty(), "a word in neither row finds nothing");
}

#[test]
fn the_walk_is_the_same_on_two_runs_and_heaviest_first() {
    let (store, mut w) = Store::open_in_memory();
    let edges = [("n1", "n2", 1.0), ("n2", "n3", 1.0), ("n1", "n4", 3.0), ("n4", "n5", 1.0)];
    for (n, e) in edges.iter().enumerate() {
        let mut d = doc(&key(&NOTE, &format!("e{n}")), room("a"), 100, 0, "", &[*e]);
        d.text = None;
        index(&store, &mut w, &d);
    }
    let view = store.snapshot();
    let first = graph_walk(&view, &sees_all(), &[id("n1")], 16);
    assert_eq!(first, graph_walk(&view, &sees_all(), &[id("n1")], 16));
    assert_eq!(first.len(), 5);
    assert!(first.windows(2).all(|p| p[0].1 >= p[1].1), "heaviest first");
    assert_eq!(first[0].0, id("n1"), "the seed holds the most");
    let rank = |n: &str| first.iter().position(|(x, _)| *x == id(n)).unwrap();
    assert!(rank("n4") < rank("n2"), "the heavier edge carries more");
    assert!(first.iter().all(|(_, m)| m.is_finite() && *m > 0.0), "positive finite weights");
    assert_unit_mass(&first);
    let one_round = graph_walk(&view, &sees_all(), &[id("n1")], 1);
    let weight = |n: &str| one_round.iter().find(|(x, _)| *x == id(n)).map(|(_, m)| *m).unwrap();
    assert!((weight("n4") - 0.85 * 0.75).abs() < 1e-6 && (weight("n2") - 0.85 * 0.25).abs() < 1e-6, "one round sends 1 - RESTART along the edges, by weight");
    assert!((weight("n1") - 0.15).abs() < 1e-6, "only the restart returns in the first round");
    assert_unit_mass(&one_round);
    assert_unit_mass(&graph_walk(&view, &sees_all(), &[id("n1")], 2));
    assert!(graph_walk(&view, &sees_all(), &[], 5).is_empty());
    assert_eq!(graph_walk(&view, &sees_all(), &[id("n1")], 0), [(id("n1"), 1.0)]);
    assert_eq!(graph_walk(&view, &reader(vec![]), &[id("n1")], 4), [(id("n1"), 1.0)]);
}

fn assert_unit_mass(walk: &[(Id, f32)]) {
    let total: f64 = walk.iter().map(|(_, mass)| f64::from(*mass)).sum();
    assert!((total - 1.0).abs() < 1e-5, "walk mass was {total}");
}

fn mass_at(walk: &[(Id, f32)], node: Id) -> f32 {
    walk.iter().find(|(id, _)| *id == node).map_or(0.0, |&(_, m)| m)
}

#[test]
fn ppr_walk_conserves_unit_mass_over_10_rounds_on_bidirectional_graph() {
    let (store, mut w) = Store::open_in_memory();
    let mut links = doc(&key(&NOTE, "links"), room("a"), 100, 0, "", &[]);
    let [seed, near, other, bridge, hub] = ["seed", "near", "other", "bridge", "hub"].map(id);
    let mut pair = |a, b, weight| {
        links.edges.push((a, b, weight));
        links.edges.push((b, a, weight));
    };
    pair(seed, near, 2.0);
    pair(seed, other, 2.0);
    pair(near, bridge, 0.05);
    pair(bridge, hub, 1.0);
    for n in 0..115 {
        pair(hub, id(&format!("leaf {n}")), 1.0);
    }
    index(&store, &mut w, &links);
    let view = store.snapshot();
    let walk = |steps| graph_walk(&view, &sees_all(), &[seed], steps);
    for steps in [1, 2, 4, 10, 16] {
        let reached = walk(steps);
        assert_unit_mass(&reached);
        assert_eq!(reached, walk(steps));
        if steps >= 4 {
            assert!(mass_at(&reached, hub) > 0.0);
        }
        for local in [near, other] {
            assert!(mass_at(&reached, local) > mass_at(&reached, hub));
        }
    }
}

#[test]
fn ppr_walk_returns_dangling_node_mass_to_seeds() {
    let (store, mut w) = Store::open_in_memory();
    let edge = [("root", "sink", 1.0)];
    index(&store, &mut w, &doc(&key(&NOTE, "edge"), world(), 1, 0, "", &edge));
    let view = store.snapshot();
    let [alone, root, sink] = ["alone", "root", "sink"].map(id);
    for steps in 1..=16 {
        assert_eq!(graph_walk(&view, &sees_all(), &[alone], steps), [(alone, 1.0)]);
        let reached = graph_walk(&view, &sees_all(), &[root], steps);
        assert_unit_mass(&reached);
        assert!(mass_at(&reached, sink) > 0.0);
        if steps == 2 {
            assert!((mass_at(&reached, root) - (0.15 + 0.85 * 0.85)).abs() < 1e-6);
        }
        let mixed = graph_walk_with(
            &view,
            &sees_all(),
            &[(alone, 1.0), (root, 3.0)],
            steps,
            WalkOptions::default(),
        );
        assert_unit_mass(&mixed);
        if steps == 1 {
            // The isolated quarter goes back to both seeds, not just to itself.
            let returned = 0.25 + 0.75 * 0.15;
            assert!((mass_at(&mixed, alone) - returned * 0.25).abs() < 1e-6);
            assert!((mass_at(&mixed, root) - returned * 0.75).abs() < 1e-6);
        }
    }
}

#[test]
fn ppr_walk_respects_custom_restart_weighted_seeds_pruning_and_degree_cap() {
    let (store, mut w) = Store::open_in_memory();
    let edges = [
        ("a", "heavy", 3.0),
        ("heavy", "a", 3.0),
        ("a", "left", 5.0),
        ("right", "a", 5.0),
        ("a", "one", 1.0),
        ("a", "two", 1.0),
        ("a", "three", 1.0),
        ("a", "four", 1.0),
        ("a", "five", 1.0),
        ("a", "six", 1.0),
        ("a", "tiny", 0.001),
        ("tiny", "beyond", 1.0),
    ];
    index(&store, &mut w, &doc(&key(&NOTE, "star"), world(), 1, 0, "", &edges));
    let view = store.snapshot();
    let (a, b) = (id("a"), id("b"));
    let walk = |seeds: &[(Id, f64)], steps, options| {
        let reached = graph_walk_with(&view, &sees_all(), seeds, steps, options);
        assert_unit_mass(&reached);
        reached
    };
    let defaults = WalkOptions::default();
    let weighted = [(a, 3.0), (b, 1.0)];
    let start = walk(&weighted, 0, defaults);
    assert_eq!(start, [(a, 0.75), (b, 0.25)]);
    let split = [(a, 1.0), (a, 2.0), (b, 1.0), (b, -1.0), (b, f64::NAN)];
    assert_eq!(walk(&split, 0, defaults), start);
    let large = [(a, f64::MAX), (a, f64::MAX), (a, f64::MAX), (b, f64::MAX)];
    assert_eq!(walk(&large, 0, defaults), start);
    let equal = graph_walk(&view, &sees_all(), &[a, a, b], 0);
    assert_eq!(mass_at(&equal, a), 0.5);
    let biased = walk(&weighted, 4, defaults);
    assert!(mass_at(&biased, a) > mass_at(&biased, b));
    assert_eq!(walk(&weighted, 4, WalkOptions { restart: 1.0, ..defaults }), start);
    assert_eq!(walk(&weighted, 4, WalkOptions { max_neighbours: 0, ..defaults }), start);

    let seed = [(a, 1.0)];
    let usual = walk(&seed, 1, defaults);
    let half = walk(&seed, 1, WalkOptions { restart: 0.5, ..defaults });
    assert!(mass_at(&half, a) > mass_at(&usual, a));
    assert_eq!(mass_at(&half, a), 0.5);

    let capped = walk(&seed, 1, WalkOptions { max_neighbours: 2, ..defaults });
    assert_eq!(capped.len(), 3);
    let tie = id("left").min(id("right"));
    assert!((mass_at(&capped, id("heavy")) - 0.85 * 6.0 / 11.0).abs() < 1e-6);
    assert!((mass_at(&capped, tie) - 0.85 * 5.0 / 11.0).abs() < 1e-6);

    let full = walk(&seed, 2, WalkOptions { prune_eps: 0.0, ..defaults });
    let pruned = walk(&seed, 2, WalkOptions { prune_eps: 1e-3, ..defaults });
    let tail = mass_at(&full, id("beyond"));
    assert!(tail > 0.0);
    assert_eq!(mass_at(&pruned, id("beyond")), 0.0);
    assert!((mass_at(&pruned, a) - mass_at(&full, a) - tail).abs() < 1e-6);
}

#[test]
fn ppr_walk_preserves_reader_isolation_bit_for_bit() {
    use crate::{EntityBody, EntityId, entity_draft, entity_key};

    let (store, mut w) = Store::open_in_memory();
    let here = room("here");
    let away = room("away");
    let entity = |name| EntityId(id(name));
    let draft = |name, place| entity_draft(entity(name), place, &EntityBody::new(NOTE, name));
    let mut rows = Batch::new();
    for name in ["a", "b", "c"] {
        rows = rows.put(draft(name, here));
    }
    apply(&mut w, rows).unwrap();
    let links = |name, place, edges: &[(&str, &str, f32)]| {
        doc(&entity_key(entity(name)), place, 1, 0, "", edges)
    };
    let visible = [("a", "b", 1.0), ("c", "a", 3.0)];
    index(&store, &mut w, &links("a", here, &visible));
    let without = store.snapshot();
    let scope = reader(vec![sight(here, None, u8::MAX)]);
    let seeds = [(id("a"), 1.0), (id("hidden"), 100.0)];
    let options = WalkOptions { max_neighbours: 2, ..WalkOptions::default() };
    let expected = graph_walk_shown_with(&without, &scope, &[], &seeds, 8, options);
    assert_eq!(expected.len(), 3);

    // An outside row between visible nodes, then an inside row leading to an outside node.
    apply(&mut w, Batch::new().put(draft("hidden", away))).unwrap();
    index(&store, &mut w, &links("hidden", away, &[("b", "a", 100.0)]));
    let only_edge = store.snapshot();
    assert_eq!(graph_walk(&only_edge, &scope, &[id("a")], 8), expected);
    index(&store, &mut w, &links("b", here, &[("a", "hidden", 100.0)]));
    let with = store.snapshot();
    assert_eq!(graph_walk_shown_with(&with, &scope, &[], &seeds, 8, options), expected);
    assert_eq!(graph_walk_narrowed_with(&with, &[here], &seeds, 8, options), expected);
    // Even a scan that offers every candidate must not give the outside row any weight.
    let candidates = graph_walk_narrowed_by_with(&with, &[here], &seeds, 8, options, &|n, each| {
        graph::scan_edges(&with, Narrowing::View, n, each);
    });
    assert_eq!(candidates, expected);
    assert_ne!(graph_walk_shown_with(&with, &sees_all(), &[], &seeds, 8, options), expected);
}

struct WalkDeadline<'a> {
    store: &'a Snapshot,
    left: std::cell::Cell<usize>,
    cut: std::cell::Cell<bool>,
}

impl core_rows::store::View for WalkDeadline<'_> {
    fn past_deadline(&self) -> bool {
        match self.left.get() {
            0 => self.cut.set(true),
            left => self.left.set(left - 1),
        }
        self.cut.get()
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

fn walk_cut_at_every_look(
    store: &Snapshot,
    whole: &[(Id, f32)],
    run: impl Fn(&WalkDeadline<'_>) -> Vec<(Id, f32)>,
) -> Vec<Vec<(Id, f32)>> {
    let mut cuts = Vec::new();
    loop {
        let view = WalkDeadline {
            store,
            left: std::cell::Cell::new(cuts.len()),
            cut: std::cell::Cell::new(false),
        };
        let reached = run(&view);
        assert_unit_mass(&reached);
        if !view.cut.get() {
            assert_eq!(reached, whole);
            return cuts;
        }
        cuts.push(reached);
    }
}

#[test]
fn ppr_walk_deadline_minimal_star_preserves_round_one_on_round_two_cut() {
    let (store, mut w) = Store::open_in_memory();
    let mut pair = [id("a"), id("z")];
    pair.sort();
    let [a, z] = pair;
    assert!(a < z);

    let mut links = doc(&key(&NOTE, "z-a"), room("a"), 100, 0, "", &[]);
    links.edges.push((z, a, 1.0));
    index(&store, &mut w, &links);
    let snap = store.snapshot();

    let round_one = graph_walk(&snap, &sees_all(), &[z], 1);
    let whole = graph_walk(&snap, &sees_all(), &[z], 2);
    let cuts = walk_cut_at_every_look(&snap, &whole, |view| {
        graph_walk(view, &sees_all(), &[z], 2)
    });

    // Looks 0..=2 cut round 0 (before, inside, or after scanning z); looks 3..=6 cut round 1,
    // including look 6 after `a` expanded and before `z` expanded.
    assert_eq!(cuts.len(), 7);
    assert_eq!(cuts[0], [(z, 1.0)]);
    assert_eq!(cuts[1], [(z, 1.0)]);
    assert_eq!(cuts[2], [(z, 1.0)]);
    for (look, reached) in cuts.iter().enumerate().skip(3) {
        assert_eq!(
            reached, &round_one,
            "mid-round-2 cut at look {look} must return round-1 distribution"
        );
        assert!(
            (mass_at(reached, a) - 0.85).abs() < 1e-6,
            "cut at look {look} dropped or altered `a`: {reached:?}"
        );
        assert!(
            (mass_at(reached, z) - 0.15).abs() < 1e-6,
            "cut at look {look} altered `z`: {reached:?}"
        );
    }
}

#[test]
fn ppr_walk_deadline_multi_leaf_star_never_drops_round_zero_leaves() {
    let (store, mut w) = Store::open_in_memory();
    let mut nodes: Vec<Id> = (0..9).map(|n| id(&format!("star-node-{n}"))).collect();
    nodes.sort();
    let seed = nodes.pop().unwrap();
    let leaves = nodes;
    assert_eq!(leaves.len(), 8);
    assert!(leaves.iter().all(|&leaf| leaf < seed));

    let mut links = doc(&key(&NOTE, "star"), room("a"), 100, 0, "", &[]);
    for &leaf in &leaves {
        links.edges.push((seed, leaf, 1.0));
    }
    index(&store, &mut w, &links);
    let snap = store.snapshot();

    let round_one = graph_walk(&snap, &sees_all(), &[seed], 1);
    let round_two = graph_walk(&snap, &sees_all(), &[seed], 2);
    let whole = graph_walk(&snap, &sees_all(), &[seed], 3);
    let cuts = walk_cut_at_every_look(&snap, &whole, |view| {
        graph_walk(view, &sees_all(), &[seed], 3)
    });

    // Looks 0..=2 cut round 0; looks 3..=27 cut round 1; looks 28..=36 cut round 2.
    assert_eq!(cuts.len(), 37);
    let mut saw_round_one = 0;
    let mut saw_round_two = 0;
    for (look, reached) in cuts.iter().enumerate() {
        if look < 3 {
            assert_eq!(reached, &[(seed, 1.0)]);
            continue;
        }
        assert!(
            mass_at(reached, seed) > 0.0,
            "cut at look {look} dropped seed"
        );
        for &leaf in &leaves {
            assert!(
                mass_at(reached, leaf) > 0.0,
                "cut at look {look} dropped leaf {leaf:?} discovered in round 0"
            );
        }
        if reached == &round_one {
            saw_round_one += 1;
        } else if reached == &round_two {
            saw_round_two += 1;
        } else {
            panic!("cut at look {look} returned unexpected distribution: {reached:?}");
        }
    }
    assert_eq!(saw_round_one, 25);
    assert_eq!(saw_round_two, 9);
}

#[test]
fn ppr_walk_deadline_multi_seed_partial_round_zero_preserves_mass_and_discoveries() {
    let mut nodes = [
        id("hop-first"),
        id("hop-second"),
        id("seed-first"),
        id("seed-second"),
    ];
    nodes.sort();
    let orderings = [
        ("hops < seeds", nodes[2], nodes[3], nodes[0], nodes[1]),
        ("seeds < hops", nodes[0], nodes[1], nodes[2], nodes[3]),
    ];
    let options = WalkOptions::default();
    let returned = 0.75 * RESTART;

    for (label, first_seed, second_seed, first_hop, second_hop) in orderings {
        assert!(first_seed < second_seed);
        assert!(first_hop < second_hop);
        let (store, mut w) = Store::open_in_memory();
        let mut links = doc(&key(&NOTE, "two-seeds"), room("a"), 100, 0, "", &[]);
        links.edges.push((first_seed, first_hop, 1.0));
        links.edges.push((second_seed, second_hop, 1.0));
        index(&store, &mut w, &links);
        let snap = store.snapshot();

        let seeds = [(first_seed, 3.0), (second_seed, 1.0)];
        let round_one = graph_walk_with(&snap, &sees_all(), &seeds, 1, options);
        let whole = graph_walk_with(&snap, &sees_all(), &seeds, 2, options);
        let cuts = walk_cut_at_every_look(&snap, &whole, |view| {
            graph_walk_with(view, &sees_all(), &seeds, 2, options)
        });

        // Round 0: 3 looks per uncached seed (before, scan_in_time, after neighbours).
        // Round 1: 8 looks (3 per uncached hop + 1 per cached seed) for both ID orderings.
        assert_eq!(cuts.len(), 14, "{label}: unexpected cut count");
        for (look, reached) in cuts.iter().enumerate() {
            match look {
                0..=2 => {
                    assert_eq!(
                        reached,
                        &[(first_seed, 0.75), (second_seed, 0.25)],
                        "{label}: first_seed cut at look {look} leaked mass: {reached:?}"
                    );
                }
                3..=5 => {
                    assert!(
                        (mass_at(reached, first_hop) - (0.75 * (1.0 - RESTART)) as f32).abs()
                            < 1e-6,
                        "{label}: mid-round-0 cut at look {look} lost first_hop: {reached:?}"
                    );
                    assert!(
                        (mass_at(reached, second_seed) - (0.25 + returned * 0.25) as f32).abs()
                            < 1e-6,
                        "{label}: mid-round-0 cut at look {look} lost second_seed: {reached:?}"
                    );
                    assert!(
                        (mass_at(reached, first_seed) - (returned * 0.75) as f32).abs() < 1e-6,
                        "{label}: mid-round-0 cut at look {look} altered first_seed: {reached:?}"
                    );
                    assert_eq!(
                        mass_at(reached, second_hop),
                        0.0,
                        "{label}: mid-round-0 cut at look {look} expanded second_seed"
                    );
                    assert_eq!(
                        reached.len(),
                        3,
                        "{label}: mid-round-0 cut at look {look} had extra nodes: {reached:?}"
                    );
                }
                6..=13 => {
                    assert_eq!(
                        reached, &round_one,
                        "{label}: round-1 cut at look {look} altered round-1 distribution"
                    );
                }
                _ => unreachable!("cuts.len() was asserted to be 14"),
            }
        }
    }
}

#[test]
fn ppr_walk_deadline_uncached_last_node_preserves_completed_round() {
    let (store, mut w) = Store::open_in_memory();
    let mut pair = [id("uncached-last-z"), id("uncached-last-a")];
    pair.sort();
    let [z, a] = pair;
    let b = id("uncached-last-b");
    assert!(z < a && b != z && b != a);

    let mut links = doc(&key(&NOTE, "z-a-b"), room("a"), 100, 0, "", &[]);
    links.edges.push((z, a, 1.0));
    links.edges.push((a, b, 1.0));
    index(&store, &mut w, &links);
    let snap = store.snapshot();

    let cases = [
        ("default restart", WalkOptions::default(), 7usize),
        (
            "zero restart",
            WalkOptions {
                restart: 0.0,
                ..WalkOptions::default()
            },
            6usize,
        ),
    ];
    for (label, options, expected_cuts) in cases {
        let seeds = [(z, 1.0)];
        let round_zero = graph_walk_with(&snap, &sees_all(), &seeds, 0, options);
        let round_one = graph_walk_with(&snap, &sees_all(), &seeds, 1, options);
        let whole = graph_walk_with(&snap, &sees_all(), &seeds, 2, options);
        let cuts = walk_cut_at_every_look(&snap, &whole, |view| {
            graph_walk_with(view, &sees_all(), &seeds, 2, options)
        });

        assert_eq!(cuts.len(), expected_cuts, "{label}: unexpected cut count");
        for (look, reached) in cuts.iter().enumerate() {
            if look < 3 {
                assert_eq!(
                    reached, &round_zero,
                    "{label}: round-0 cut at look {look} must return seed distribution"
                );
            } else {
                assert_eq!(
                    reached, &round_one,
                    "{label}: round-1 cut at look {look} must preserve round-1 distribution"
                );
                assert_eq!(
                    mass_at(reached, b),
                    0.0,
                    "{label}: round-1 cut at look {look} leaked 2-hop node b"
                );
                if options.restart == 0.0 {
                    assert_eq!(
                        reached,
                        &[(a, 1.0)],
                        "{label}: round-1 cut at look {look} dropped `a`: {reached:?}"
                    );
                } else {
                    assert!(
                        (mass_at(reached, a) - 0.85).abs() < 1e-6,
                        "{label}: round-1 cut at look {look} altered `a`: {reached:?}"
                    );
                    assert!(
                        (mass_at(reached, z) - 0.15).abs() < 1e-6,
                        "{label}: round-1 cut at look {look} altered `z`: {reached:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn ppr_walk_deadline_mid_scan_after_rows_a_look_discards_partial_adjacency() {
    use core_rows::store::ROWS_A_LOOK;

    let (store, mut w) = Store::open_in_memory();
    let mut pair = [id("mid-scan-z"), id("mid-scan-a")];
    pair.sort();
    let [z, a] = pair;
    assert!(z < a);

    let fanout = ROWS_A_LOOK + 12;
    let mut links = doc(&key(&NOTE, "mid-scan"), room("a"), 100, 0, "", &[]);
    links.edges.push((z, a, 1.0));
    for n in 0..fanout {
        links.edges.push((a, id(&format!("mid-scan-leaf-{n}")), 1.0));
    }
    index(&store, &mut w, &links);
    let snap = store.snapshot();

    // Round 1: `a` is last in frontier, uncached, and has `1 + fanout > ROWS_A_LOOK` edges.
    // Look 6 fires inside `scan_in_time(a)` right after the first `ROWS_A_LOOK` edges.
    let round_one = graph_walk(&snap, &sees_all(), &[z], 1);
    let whole = graph_walk(&snap, &sees_all(), &[z], 2);
    assert_eq!(whole.len(), 2 + fanout);
    let cuts = walk_cut_at_every_look(&snap, &whole, |view| {
        graph_walk(view, &sees_all(), &[z], 2)
    });
    assert_eq!(cuts.len(), 8);
    for (look, reached) in cuts.iter().enumerate() {
        if look < 3 {
            assert_eq!(
                reached,
                &[(z, 1.0)],
                "round-0 cut at look {look} must keep seed distribution"
            );
        } else {
            assert_eq!(
                reached, &round_one,
                "mid-scan round-1 cut at look {look} must discard partial edges and keep round 1"
            );
            assert_eq!(
                reached.len(),
                2,
                "round-1 cut at look {look} leaked partial leaf scan: {reached:?}"
            );
        }
    }

    // Round 0: seed `a` itself has `> ROWS_A_LOOK` edges; look 2 cuts mid-scan after
    // `ROWS_A_LOOK` edges and must discard the partial adjacency list and stop before round 1.
    let seed_whole = graph_walk(&snap, &sees_all(), &[a], 1);
    assert_eq!(seed_whole.len(), 2 + fanout);
    let seed_cuts = walk_cut_at_every_look(&snap, &seed_whole, |view| {
        graph_walk(view, &sees_all(), &[a], 1)
    });
    assert_eq!(seed_cuts.len(), 4);
    for (look, reached) in seed_cuts.iter().enumerate() {
        assert_eq!(
            reached,
            &[(a, 1.0)],
            "round-0 mid-scan cut at look {look} must discard partial adjacency"
        );
    }
    for look in 0..4 {
        let view = WalkDeadline {
            store: &snap,
            left: std::cell::Cell::new(look),
            cut: std::cell::Cell::new(false),
        };
        let reached = graph_walk(&view, &sees_all(), &[a], 2);
        assert!(view.cut.get(), "look {look} must trigger a round-0 cut");
        assert_unit_mass(&reached);
        assert_eq!(
            reached,
            [(a, 1.0)],
            "round-0 cut at look {look} with steps=2 must stop before round 1"
        );
    }
}

const DEPENDS_ON: Name = Name::new("lean.depends_on");
const MENTIONS: Name = Name::new("notes.mentions");

/// Index the same document that Memory would rebuild from a stored edge.
fn index_edge(
    store: &Store,
    w: &mut WriteHandle,
    place: Place,
    (from, to): (Id, Id),
    relation: Name,
    weight: f32,
    level: u8,
) -> RowKey {
    use crate::{EdgeBody, EntityId, Writer, WriterClass};

    let edge = EdgeBody {
        from: EntityId(from),
        to: EntityId(to),
        relation,
        weight,
        level,
        writer: Writer { id: stamp(1).who, class: WriterClass::Human },
    };
    let key = crate::edge_key(edge.from, edge.to, &edge.relation);
    let draft = crate::stored::draft(key.clone(), crate::shapes::KIND_EDGE, place, &edge);
    apply(w, Batch::new().put(draft)).unwrap();
    let (_, doc, _) = crate::indexing::stored_doc(&store.snapshot(), &key).unwrap();
    index(store, w, &doc);
    key
}

/// Count edge reads, including admission, and catch reads outside the walk's weighing scope.
struct WalkReads<'a> {
    inner: &'a dyn View,
    weighing: std::cell::Cell<bool>,
    edges: std::cell::RefCell<BTreeMap<RowKey, usize>>,
}

impl<'a> WalkReads<'a> {
    fn new(inner: &'a dyn View) -> Self {
        Self { inner, weighing: Default::default(), edges: Default::default() }
    }

    fn reads(&self, key: &RowKey) -> usize {
        self.edges.borrow().get(key).copied().unwrap_or_default()
    }
}

impl View for WalkReads<'_> {
    fn weighs(&self, begins: bool) -> bool {
        assert_ne!(self.weighing.replace(begins), begins);
        self.inner.weighs(begins)
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        assert!(self.weighing.get());
        if key.table == core_rows::memory::TABLE_EDGE {
            *self.edges.borrow_mut().entry(key.clone()).or_default() += 1;
        }
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        assert!(self.weighing.get());
        self.inner.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn past_deadline(&self) -> bool {
        self.inner.past_deadline()
    }
}

#[test]
fn ppr_walk_edge_direction_filter_outward_inward_and_both() {
    use WalkDirection::{Both, Inward, Outward};

    let (store, mut w) = Store::open_in_memory();
    let chain = [("a", "b", 1.0), ("b", "c", 1.0)];
    index(&store, &mut w, &doc(&key(&NOTE, "chain"), world(), 1, 0, "", &chain));
    let view = store.snapshot();
    let [a, b, c] = ["a", "b", "c"].map(id);
    let options = WalkOptions::default();
    let walk = |seed, direction| {
        let filter = WalkEdgeFilter { direction, ..Default::default() };
        let reached = graph_walk_filtered(&view, &sees_all(), &[(seed, 1.0)], 2, options, filter);
        assert_unit_mass(&reached);
        reached
    };
    for (start, direction, end) in [(a, Outward, c), (c, Inward, a)] {
        let reached = walk(start, direction);
        assert!(mass_at(&reached, b) > 0.0);
        assert_eq!(mass_at(&reached, end), (1.0 - RESTART).powi(2) as f32);
    }
    assert_eq!(walk(a, Inward), [(a, 1.0)]);
    assert_eq!(walk(c, Outward), [(c, 1.0)]);
    assert_eq!(walk(a, Both), graph_walk_with(&view, &sees_all(), &[(a, 1.0)], 2, options));
}

#[test]
fn ppr_walk_edge_relation_allowlist_and_empty_filter() {
    let (store, mut w) = Store::open_in_memory();
    let [a, b, c, d] = ["a", "b", "c", "d"].map(id);
    for (other, relation) in [(b, DEPENDS_ON), (c, MENTIONS), (d, Name::new("claims.supports"))] {
        index_edge(&store, &mut w, world(), (a, other), relation, 1.0, 0);
    }
    let note = key(&NOTE, "synthetic");
    let draft = core_rows::store::Draft::new(note.clone(), NOTE, world(), b"note".to_vec());
    apply(&mut w, Batch::new().put(draft)).unwrap();
    for (row, other) in [(note, "synthetic"), (key(&NOTE, "absent"), "missing")] {
        index(&store, &mut w, &doc(&row, world(), 1, 0, "", &[("a", other, 1.0)]));
    }
    let view = store.snapshot();
    let options = WalkOptions { restart: 0.0, ..Default::default() };
    let walk = |seeds: &[(Id, f64)], filter| {
        let reached = graph_walk_filtered(&view, &sees_all(), seeds, 1, options, filter);
        assert_unit_mass(&reached);
        reached
    };
    let seed = [(a, 1.0)];
    let allowed = [DEPENDS_ON];
    let only = WalkEdgeFilter { relations: Some(&allowed), ..Default::default() };
    assert_eq!(walk(&seed, only), [(b, 1.0)]);
    let none = WalkEdgeFilter { relations: Some(&[]), ..only };
    assert_eq!(walk(&[(a, 1.0), (b, 3.0)], none), [(b, 0.75), (a, 0.25)]);

    let weights = [(DEPENDS_ON, 2.0)];
    let all = WalkEdgeFilter { relation_weights: &weights, ..Default::default() };
    let reached = walk(&seed, all);
    assert_eq!(mass_at(&reached, b), 2.0 / 6.0);
    for other in [c, d, id("synthetic"), id("missing")] {
        assert_eq!(mass_at(&reached, other), 1.0 / 6.0);
    }
}

#[test]
fn ppr_walk_edge_relation_weights_scale_prioritize_and_exclude_nonpositive() {
    let (store, mut w) = Store::open_in_memory();
    let [a, b, c] = ["a", "b", "c"].map(id);
    index_edge(&store, &mut w, world(), (a, b), DEPENDS_ON, 1.0, 0);
    index_edge(&store, &mut w, world(), (a, c), MENTIONS, 3.0, 0);
    // A second row in the other direction shares b's slot but not its multiplier.
    index_edge(&store, &mut w, world(), (b, a), Name::new("claims.supports"), 1.0, 0);
    let view = store.snapshot();
    let walk = |relation_weights: &[(Name, f64)], max_neighbours| {
        let options = WalkOptions { restart: 0.0, max_neighbours, ..Default::default() };
        let filter = WalkEdgeFilter { relation_weights, ..Default::default() };
        let reached = graph_walk_filtered(&view, &sees_all(), &[(a, 1.0)], 1, options, filter);
        assert_unit_mass(&reached);
        reached
    };
    assert_eq!(walk(&[], 1), [(c, 1.0)]);
    let boost = [(DEPENDS_ON, 0.0), (DEPENDS_ON, 5.0)];
    let scaled = walk(&boost, 2);
    assert_eq!(mass_at(&scaled, b), 2.0 / 3.0);
    assert_eq!(mass_at(&scaled, c), 1.0 / 3.0);
    assert_eq!(walk(&boost, 1), [(b, 1.0)]);
    assert_eq!(walk(&[(DEPENDS_ON, 2.5)], 1), [(b, 1.0)], "merge before capping");
    // A finite factor can also overflow when multiplied by the edge weight.
    for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MAX] {
        let weights = [(MENTIONS, 2.0), (MENTIONS, invalid)];
        assert_eq!(walk(&weights, 1), [(b, 1.0)]);
    }
}

#[test]
fn ppr_walk_edge_filter_preserves_reader_isolation_and_zero_last_use() {
    use crate::{EntityBody, EntityId, Lineage, SealCause, entity_draft, lineage_draft};
    use core_rows::store::TABLE_LAST_USE;

    let (store, mut w) = Store::open_in_memory();
    let (here, away) = (room("here"), room("away"));
    let [a, b, c, d] = ["a", "b", "c", "d"].map(id);
    let mut rows = Batch::new();
    for (node, place) in [(a, here), (b, here), (c, here), (d, away)] {
        rows = rows.put(entity_draft(EntityId(node), place, &EntityBody::new(NOTE, "node")));
    }
    apply(&mut w, rows).unwrap();
    let visible = index_edge(&store, &mut w, here, (a, b), DEPENDS_ON, 1.0, 0);
    index_edge(&store, &mut w, here, (a, c), DEPENDS_ON, 3.0, 0);
    let scope = reader(vec![sight(world(), None, 1)]);
    let seeds = [(a, 1.0), (d, 100.0)];
    let options = WalkOptions { max_neighbours: 2, ..Default::default() };
    let allowed = [DEPENDS_ON];
    let filter = WalkEdgeFilter { relations: Some(&allowed), ..Default::default() };
    let shown = |view: &dyn View| {
        graph_walk_shown_filtered(view, &scope, &[here], &seeds, 8, options, filter)
    };
    let expected = shown(&store.snapshot());
    assert_eq!(expected.len(), 3);
    assert!(mass_at(&expected, c) > mass_at(&expected, b));

    index_edge(&store, &mut w, here, (a, b), MENTIONS, 100.0, 0);
    let hidden = index_edge(&store, &mut w, here, (b, c), DEPENDS_ON, 100.0, 2);
    let outside = index_edge(&store, &mut w, away, (c, a), DEPENDS_ON, 100.0, 0);
    let far_end = index_edge(&store, &mut w, here, (a, d), DEPENDS_ON, 100.0, 0);
    let sealed = index_edge(&store, &mut w, here, (b, a), DEPENDS_ON, 100.0, 0);
    let lineage = Lineage { sealed: Some(SealCause::SourceErased), ..Default::default() };
    apply(&mut w, Batch::new().put(lineage_draft(&sealed, here, &lineage))).unwrap();
    let with = store.snapshot();
    let before = with.scan(&TABLE_LAST_USE, &[]);
    let watched = WalkReads::new(&with);
    assert_eq!(shown(&watched), expected);
    assert!(!watched.weighing.get());

    let narrowed = Narrowed { inner: &with, scope: scope.clone() };
    let view = WalkReads::new(&narrowed);
    let reached = graph_walk_narrowed_filtered(&view, &[here], &seeds, 8, options, filter);
    assert_eq!(reached, expected);
    assert_eq!(view.reads(&hidden), 0);
    assert_eq!(view.reads(&outside), 0);
    assert_eq!(view.reads(&sealed), 1, "admission only");
    assert_eq!(view.reads(&far_end), 1, "no relation read for a withheld endpoint");
    assert_eq!(view.reads(&visible), 2, "one admission and one relation for both ends");
    assert!(!view.weighing.get());

    // Even if a scan offers the outside row, the walk must judge it before its relation.
    let candidates = |node: &Id, each: &mut dyn FnMut(&RowKey, Id, bool, f32)| {
        graph::scan_edges(&view, Narrowing::View, node, each);
    };
    let by =
        graph_walk_narrowed_by_filtered(&view, &[here], &seeds, 8, options, filter, &candidates);
    assert_eq!(by, expected);
    assert_eq!(view.reads(&outside), 1);
    assert!(!view.weighing.get());
    assert_eq!(store.snapshot().scan(&TABLE_LAST_USE, &[]), before);
}

#[test]
fn ppr_walk_edge_filter_deadline_and_default_filter_parity() {
    let (store, mut w) = Store::open_in_memory();
    let mut starts = [id("first"), id("second")];
    starts.sort();
    let [a, b] = starts;
    let [x, y, z] = ["x", "y", "z"].map(id);
    let ax = index_edge(&store, &mut w, world(), (a, x), DEPENDS_ON, 1.0, 0);
    let by = index_edge(&store, &mut w, world(), (b, y), DEPENDS_ON, 1.0, 0);
    let bz = index_edge(&store, &mut w, world(), (b, z), DEPENDS_ON, 1.0, 0);
    index_edge(&store, &mut w, world(), (y, id("next")), DEPENDS_ON, 1.0, 0);
    let snap = store.snapshot();
    let seeds = [(a, 3.0), (b, 1.0)];
    let options = WalkOptions { restart: 0.0, ..Default::default() };
    let scope = sees_all();
    let usual = |steps| graph_walk_with(&snap, &scope, &seeds, steps, options);
    let run = |view: &dyn View, filter| {
        graph_walk_filtered(view, &scope, &seeds, 2, options, filter)
    };
    let whole = usual(2);
    let view = WalkReads::new(&snap);
    assert_eq!(run(&view, WalkEdgeFilter::default()), whole);
    // Scope checks row.readers once per index entry. No additional fetch for the relation.
    for edge in [&ax, &by, &bz] {
        assert_eq!(view.reads(edge), 2);
    }

    let allowed = [DEPENDS_ON];
    let filter = WalkEdgeFilter { relations: Some(&allowed), ..Default::default() };
    let initial = usual(0);
    let first_only = vec![(x, 0.75), (b, 0.25)];
    let round_one = usual(1);
    let mid_scan = std::cell::Cell::new(false);
    let cuts = walk_cut_at_every_look(&snap, &whole, |clock| {
        let view = WalkReads::new(clock);
        let reached = run(&view, filter);
        // Only one of b's two relations was fetched: keep a's discovery, not half of b's.
        if view.reads(&by) + view.reads(&bz) == 3 {
            mid_scan.set(true);
            assert_eq!(reached, first_only);
        }
        reached
    });
    assert!(mid_scan.get());
    assert!(cuts.contains(&round_one));
    for cut in cuts {
        assert!(cut == initial || cut == first_only || cut == round_one);
    }
}

#[test]
fn st_3_a_vector_made_for_an_older_version_is_not_written() {
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    let encoded = encode_row_key(&r);
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "abc", &[]));
    let taken = store.markers(&WORK_VECTOR).pop().unwrap();
    let VectorFill::Filled(old_fill) = vector_fill(&store.snapshot(), &taken.key, &Letters) else { panic!("owed") };

    // The row changes before the old fill lands: the marker is owed again, with a new token.
    index(&store, &mut w, &doc(&r, room("a"), 110, 0, "ddd", &[]));
    let mut change = Change::from_batch(old_fill.clone(), &stamp(2));
    change.ops.push(Op::Clear { work: WORK_VECTOR, key: taken.key.clone(), token: taken.token });
    assert_eq!(w.apply(change).unwrap_err().word, store_words::STALE);
    // Each guard refuses alone: the clear of the old token, and the fill's expectation.
    let clear_only = Change { expects: Vec::new(), ops: vec![Op::Clear { work: WORK_VECTOR, key: taken.key.clone(), token: taken.token }] };
    assert_eq!(w.apply(clear_only).unwrap_err().word, store_words::MARKER_NOT_YOURS);
    assert_eq!(apply(&mut w, old_fill).unwrap_err().word, store_words::STALE);
    assert!(store.snapshot().get(&vector_key(&encoded)).is_none());

    // Same text, another place: no new text, but the place changed. The fill made before it is refused.
    let second = store.markers(&WORK_VECTOR).pop().unwrap();
    let VectorFill::Filled(second_fill) = vector_fill(&store.snapshot(), &second.key, &Letters) else { panic!("owed") };
    index(&store, &mut w, &doc(&r, room("b"), 120, 0, "ddd", &[]));
    assert_eq!(apply(&mut w, second_fill).unwrap_err().word, store_words::STALE);

    drain_vectors(&store, &mut w, &Letters);
    let row = store.snapshot().get(&vector_key(&encoded)).unwrap();
    let vector = read_vector_entry(&row).unwrap();
    assert_eq!((vector.of.place, vector.text), (room("b"), text_fingerprint("ddd")));
    assert!(store.markers(&WORK_VECTOR).is_empty());
}

/// ME30 (with `me30_a_row_the_embedder_cannot_answer_keeps_its_marker_and_holds_up_no_other_row`): work the
/// embedder cannot answer stays owed and nothing waits on it.
#[test]
fn with_no_embedder_answer_the_marker_stays_and_the_words_and_the_walk_still_answer() {
    let (store, mut w) = Store::open_in_memory();
    let r = key(&NOTE, "r");
    index(&store, &mut w, &doc(&r, room("a"), 100, 0, "river", &[("n1", "n2", 1.0)]));
    let marker = store.markers(&WORK_VECTOR).pop().unwrap();
    assert_eq!(vector_fill(&store.snapshot(), &marker.key, &Silent), VectorFill::NoAnswer);
    assert!(fill_vector(&store.snapshot(), &marker.key, &Silent).is_none());
    drain_vectors(&store, &mut w, &Silent);
    assert_eq!(store.markers(&WORK_VECTOR).len(), 1, "kept for a later tick");
    let view = store.snapshot();
    let words = Query { words: Some("river".to_string()), limit: 5, ..Query::default() };
    assert_eq!(search(&view, &sees_all(), &words)[0].row, r);
    let vector = Query { vector: Some(vec![1.0; 6]), limit: 5, ..Query::default() };
    assert!(search(&view, &sees_all(), &vector).is_empty());
    assert_eq!(graph_walk(&view, &sees_all(), &[id("n1")], 3).len(), 2);
}

/// TRIAL[memory-index-1], mended by the fourth pass (memory-25): the fixed per-row `entries_for`,
/// called twice on one view and joined in one batch, counted one row of two while the partition
/// had one shared count; each row's word document is its count now, so both are counted.
#[test]
fn memory_25_two_entries_for_on_one_view_joined_in_one_batch_count_both_rows() {
    let (store, mut w) = Store::open_in_memory();
    let d1 = doc(&key(&NOTE, "r1"), room("a"), 100, 0, "one two", &[]);
    let d2 = doc(&key(&NOTE, "r2"), room("a"), 100, 0, "three", &[]);
    let view = store.snapshot();
    let joined = entries_for(&view, &d1, &ALL).and(entries_for(&view, &d2, &ALL));
    apply(&mut w, joined).unwrap();
    assert_eq!(count_of(&store.snapshot(), &NOTE, room("a"), 0).unwrap().documents, 2);
}

#[test]
fn bm25_ranks_the_row_with_more_of_the_query_first_and_the_tables_narrow() {
    let (store, mut w) = Store::open_in_memory();
    let (r1, r2, r3, l1) = (key(&NOTE, "r1"), key(&NOTE, "r2"), key(&NOTE, "r3"), key(&LETTER, "l1"));
    for (r, text) in [(&r1, "river mill"), (&r2, "river road"), (&r3, "river"), (&l1, "river mill")] {
        index(&store, &mut w, &doc(r, room("a"), 100, 0, text, &[]));
    }
    let view = store.snapshot();
    let q = |words: &str, tables: &[Name], limit: usize| Query {
        words: Some(words.to_string()),
        vector: None,
        vector_space: None,
        tables: tables.to_vec(),
        limit,
        inside: Vec::new(),
    };
    let rows = |hits: Vec<Hit>| hits.into_iter().map(|h| h.row).collect::<Vec<_>>();
    assert_eq!(rows(search(&view, &sees_all(), &q("mill", &[NOTE], 10))), std::slice::from_ref(&r1));
    assert_eq!(rows(search(&view, &sees_all(), &q("mill", &[LETTER], 10))), std::slice::from_ref(&l1));
    assert_eq!(rows(search(&view, &sees_all(), &q("river mill", &[NOTE], 1))), std::slice::from_ref(&r1));
    let all = search(&view, &sees_all(), &q("river mill", &[], 10));
    assert_eq!(rows(all.clone()), [l1, r1, r3, r2], "both terms first (a tie goes by row key), then the shorter row");
    assert!(all[0].score == all[1].score && all[1].score > all[2].score && all[2].score > all[3].score);
    assert!(search(&view, &sees_all(), &q("river", &[], 0)).is_empty(), "a limit of 0 gives none");
    assert!(search(&view, &reader(vec![]), &q("river", &[], 10)).is_empty());
}

#[test]
fn the_word_rule_lowercases_and_cuts_at_what_is_not_a_letter_or_a_digit() {
    // The condition changed with the word rule's version 2 (the analyzer of `leaf-analyzer`, which brief 08 names as
    // Memory's analyzer): a word with an apostrophe inside stays one term, as in the old engine's index.
    assert_eq!(tokenise("The RIVER, the river's mill-2 Ärger"), ["the", "river", "the", "river's", "mill", "2", "ärger"]);
    assert!(tokenise(" ,.; ").is_empty());
    let f = channel_terms("a b a").0;
    assert_eq!((f["a"][0], f["b"][0]), (2, 1), "how often a term stands in the surface channel");
    assert_eq!(channel_terms("a b a"), (BTreeMap::from([("a".to_string(), [2, 0, 0, 0]), ("b".to_string(), [1, 0, 0, 0])]), [3, 0, 0, 0]), "and in no other channel");
    let (cjk, length) = channel_terms("\u{6771}\u{4eac}\u{90fd} \u{6771}\u{4eac}\u{90fd}");
    assert_eq!((cjk["\u{6771}"], cjk["\u{6771}\u{4eac}"], length), ([2, 0, 0, 0], [0, 0, 0, 2], [6, 0, 0, 4]), "a character counts in the surface channel and a pair in the n-gram channel, each apart");
}

#[test]
fn a_row_key_reads_back_from_its_stored_form_and_index_rows_are_not_indexed() {
    let row = RowKey::new(NOTE, vec![0u8, 7, 0, 1]);
    assert_eq!(decode_row_key(&encode_row_key(&row)), Some(row));
    assert_eq!(decode_row_key(b"no zero byte"), None);
    let (store, _) = Store::open_in_memory();
    let inner = doc(&RowKey::new(TABLE_POSTING, b"x".to_vec()), room("a"), 1, 0, "words", &[]);
    assert!(entries_for(&store.snapshot(), &inner, &ALL).is_empty());
}

#[test]
fn every_index_table_has_its_kind_and_only_vectors_travel() {
    let kinds = index_kinds();
    assert_eq!(kinds.len(), INDEX_TABLES.len());
    for k in &kinds {
        assert!(k.table.is_under(&INDEX_PREFIX) && k.name == k.table);
        assert_eq!(k.travels(), k.table == TABLE_VECTOR);
        assert_eq!(k.over_live, OverLive::NotImaged);
    }
    assert!(WORK_VECTOR.is_under(&INDEX_PREFIX));
    core_base::fingerprint::check_purposes_distinct(&[("memory", PURPOSE_TERM), ("memory", PURPOSE_TEXT)]).unwrap();
}

/// Second pass, item 1: a derived row whose source the reader may not see adds nothing to any
/// hit, count or score, though its own place, moment and level are admitted. Its source is
/// hidden by place, by level, by window, or is unknown.
#[test]
fn a_derived_entry_whose_source_the_reader_may_not_see_adds_nothing_to_any_hit_count_or_score() {
    use crate::lineage::SourceMark;
    let visible = [
        doc(&key(&NOTE, "r1"), room("a"), 150, 0, "the river runs north past the mill", &[("n1", "n2", 1.0)]),
        doc(&key(&NOTE, "r2"), room("a"), 160, 0, "river mill road", &[("n2", "n3", 2.0)]),
        doc(&key(&NOTE, "r3"), room("a"), 170, 0, "a quiet road by the mill", &[("n1", "n3", 0.5)]),
    ];
    let d = key(&NOTE, "derived");
    let derived = |source: SourceMark| {
        let mut x = doc(&d, room("a"), 150, 0, "river river mill north", &[("n1", "n4", 5.0), ("n2", "n4", 5.0)]);
        x.sources = vec![source];
        x
    };
    let seen = |place: Place, written: u64, level: u8| SourceMark::Seen { place, written: Moment(written), level };
    let always = reader(vec![sight(room("a"), None, 1)]);
    let from_100 = reader(vec![sight(room("a"), Some(100), 1)]);
    let cases = [
        (&always, derived(seen(room("z"), 120, 0))),
        (&always, derived(seen(room("a"), 120, 3))),
        (&always, derived(SourceMark::Unknown)),
        (&from_100, derived(seen(room("a"), 50, 0))),
        (&from_100, derived(seen(room("z"), 120, 0))),
    ];
    let query = Query {
        words: Some("river mill north".to_string()),
        vector: Letters.embed("river mill"),
        vector_space: None,
        tables: Vec::new(),
        limit: 10,
        inside: Vec::new(),
    };
    let build = |extra: Option<&IndexDoc>| {
        let (store, mut w) = Store::open_in_memory();
        for x in visible.iter().chain(extra) {
            index(&store, &mut w, x);
        }
        drain_vectors(&store, &mut w, &Letters);
        store.snapshot()
    };
    let without = build(None);
    for (scope, hidden) in &cases {
        let with = build(Some(hidden));
        let hits = search(&with, scope, &query);
        assert!(!hits.is_empty() && hits.iter().all(|h| h.row != d));
        assert_eq!(hits, search(&without, scope, &query), "same hits and same scores, bit for bit");
        let cut = Query { limit: 1, ..query.clone() };
        assert_eq!(search(&with, scope, &cut), search(&without, scope, &cut), "the cut comes after the narrowing");
        assert_eq!(graph_walk(&with, scope, &[id("n1")], 8), graph_walk(&without, scope, &[id("n1")], 8));
        // The test can tell: a reader who sees the source gets other numbers.
        let all = sees_all();
        if hidden.sources != [SourceMark::Unknown] {
            assert_ne!(search(&with, &all, &query), search(&without, &all, &query));
        }
    }
    // A derived row's word document is counted in a partition of its own, beside the ground truth
    // of the same table, place and level.
    let with = build(Some(&cases[0].1));
    let counts = counts_in(&with, &BTreeSet::new());
    assert_eq!(counts.len(), 2);
    assert_eq!(counts.iter().map(|c| c.documents).sum::<u64>(), 4);
}

/// A view narrowed as the Gate narrows a body's view: an index row only where its entry admits the reader.
struct Narrowed<'a> {
    inner: &'a Snapshot,
    scope: ScopeValue,
}
impl Narrowed<'_> {
    fn gives(&self, key: &RowKey, row: &Row) -> bool {
        !key.table.is_under(&INDEX_PREFIX) || entry_admitted(&self.scope, key, row)
    }
}
impl core_rows::store::View for Narrowed<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key).filter(|r| self.gives(key, r))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.inner.scan(table, prefix).into_iter().filter(|(k, r)| self.gives(&RowKey::new(table.clone(), k.clone()), r)).collect()
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

// A narrowed search must count and score only rows its reader may see.
#[test]
fn a_narrowed_search_counts_only_rows_the_reader_may_see() {
    let visible = [
        doc(&key(&NOTE, "r1"), room("a"), 150, 0, "the river runs north past the mill", &[("n1", "n2", 1.0)]),
        doc(&key(&NOTE, "r2"), room("a"), 160, 0, "river mill road", &[("n2", "n3", 2.0)]),
    ];
    let hidden = key(&NOTE, "hidden");
    let hidden_doc = doc(&hidden, room("z"), 150, 0, "river river mill north", &[("n1", "n4", 5.0)]);
    let scope = reader(vec![sight(room("a"), None, 1)]);
    let query = Query { words: Some("river mill north".to_string()), limit: 10, ..Query::default() };
    let build = |extra: Option<&IndexDoc>| {
        let (store, mut w) = Store::open_in_memory();
        for d in visible.iter().chain(extra) {
            index(&store, &mut w, d);
        }
        store.snapshot()
    };
    let without = build(None);
    let with = build(Some(&hidden_doc));
    for (k, row) in with.scan(&TABLE_POSTING, &[]) {
        let key = RowKey::new(TABLE_POSTING.clone(), k);
        match names(&TABLE_POSTING, &row) {
            Some(r) if r == hidden => assert!(!entry_admitted(&scope, &key, &row), "an entry of a row the reader may not see is not given to the reader"),
            Some(r) if r == visible[0].row || r == visible[1].row => assert!(entry_admitted(&scope, &key, &row), "an entry of a row the reader may see is given to the reader"),
            _ => {}
        }
    }
    let narrowed = Narrowed { inner: &with, scope: scope.clone() };
    let hits = search_narrowed(&narrowed, &query);
    assert!(!hits.is_empty() && hits.iter().all(|hit| hit.row != hidden), "no hit names a row the reader may not see: {hits:?}");
    assert_eq!(hits, search(&without, &scope, &query), "a hidden row adds nothing to hits or scores");
    assert_ne!(search(&with, &sees_all(), &query), search(&without, &sees_all(), &query), "the test can tell: a reader who sees the row gets other scores");
}

/// The fast path can consult individual witnesses, but never a document or posting scan.
struct PackedWords<'a>(&'a Snapshot);

impl View for PackedWords<'_> {
    fn word_index(&self) -> Option<&dyn core_rows::words::WordIndex> {
        self.0.word_index()
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.0.kind_of(kind)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        assert!(*table != TABLE_DOCUMENT && *table != TABLE_POSTING);
        self.0.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

#[test]
fn corpus_stats_by_facet_match_the_scan_and_ignore_hidden_and_removed_rows() {
    use core_rows::memory::{Holders, KIND_HOLDERS, TABLE_RECORD};
    use core_rows::readers::Readers;
    use core_rows::store::Draft;

    let (store, mut w) = Store::open_in_memory();
    let a = room("a");
    let b = room("b");
    for (table, label, place, at, text) in [
        (NOTE, "one", a, 30, "river mill"),
        (NOTE, "two", b, 10, "river upstream"),
        (LETTER, "three", a, 40, "river"),
        (LETTER, "four", b, 50, "mill"),
    ] {
        index(&store, &mut w, &doc(&key(&table, label), place, at, 0, text, &[]));
    }
    let terms = [" River ", "river", "  ", "!!!", "river mill", "mill mill", "upstream", "secret"]
        .map(String::from);
    let full = sees_all();
    let recent = reader(vec![sight(world(), Some(20), 1)]);
    let public = store.snapshot();
    assert!(public.word_index().is_some());
    let visible = corpus_stats(&PackedWords(&public), &full, &[], &[], &terms);
    assert_eq!(visible.documents, 4);
    assert_eq!(visible.term_df["river mill"], 1);

    let restricted = key(&NOTE, "restricted");
    let held = key(&NOTE, "held");
    for row in [&restricted, &held] {
        index(&store, &mut w, &doc(row, a, 30, 0, "secret river mill", &[]));
    }
    let guarded = Draft::new(restricted, NOTE, a, vec![])
        .with_readers(Some(Readers::named([id("alice")])));
    let holders = Draft::of(
        crate::holders_key(&held),
        KIND_HOLDERS,
        a,
        &Holders::of_writer(id("bob")),
    );
    apply(&mut w, Batch::new().put(guarded).put(holders)).unwrap();

    let mut kind = KindDecl::new(NOTE, TABLE_RECORD, Shape::Record);
    kind.indexed.words = true;
    let cx = crate::WriteContext {
        writer: crate::Writer { id: stamp(1).who, class: crate::WriterClass::Human },
        at: Moment(1),
    };
    for origin in ["archive", "delete"] {
        let new = crate::NewRecord {
            place: a,
            text: "secret river mill".into(),
            fields: Default::default(),
            source: crate::Source::UserStated,
            level: 0,
            written_from: vec![],
            origin: origin.as_bytes().to_vec(),
            occurred: None,
        };
        let (rid, batch) = crate::put_record(&store.snapshot(), &kind, &cx, new).unwrap();
        apply(&mut w, batch).unwrap();
        let row = crate::record_key(rid);
        let snap = store.snapshot();
        let remove = if origin == "archive" {
            crate::archive(&snap, &cx, &row)
        } else {
            crate::delete(&snap, &cx, &row, crate::DeleteCause::Asked)
        };
        apply(&mut w, remove.unwrap()).unwrap();
    }

    let snap = store.snapshot();
    for scope in [&full, &recent] {
        for tables in [vec![], vec![NOTE], vec![LETTER]] {
            let selected = tables.iter().cloned().collect();
            for inside in [vec![], vec![a], vec![b]] {
                let got = corpus_stats(&PackedWords(&snap), scope, &tables, &inside, &terms);
                let oracle = |view: &Snapshot| {
                    words::corpus_stats(view, Narrowing::Scope(scope), &selected, &inside, &terms)
                };
                assert_eq!(got, oracle(&snap));
                assert_eq!(got, oracle(&public));
                assert_eq!(got.term_df["secret"], 0);
            }
        }
    }
    assert_eq!(corpus_stats(&PackedWords(&snap), &full, &[], &[], &terms), visible);
}

#[test]
fn corpus_stats_drop_a_term_cut_between_packed_posting_chunks() {
    let (store, mut w) = Store::open_in_memory();
    let before = store.snapshot();
    let mut batch = Batch::new();
    for i in 0..256 {
        let row = key(&NOTE, &i.to_string());
        let d = doc(&row, world(), 1, 0, "river mill", &[]);
        batch = batch.and(entries_for(&before, &d, &ALL));
    }
    apply(&mut w, batch).unwrap();
    let snap = store.snapshot();
    let scope = sees_all();
    for (term, looks) in [("river", 2), ("river mill", 6)] {
        let view = WalkDeadline { store: &snap, left: looks.into(), cut: false.into() };
        let stats = word_corpus_stats(
            &snap, &view, &[], &[], &[term.into()], Some(&scope), &|_| true, &|_| true,
        )
        .unwrap();
        assert_eq!(stats.documents, 256);
        assert!(view.cut.get());
        assert!(stats.term_df.is_empty());
    }
}

#[test]
fn index_admitted_now_excludes_row_with_row_readers_field() {
    use crate::lineage::{Lineage, lineage_draft};
    use core_rows::readers::Readers;
    use core_rows::store::Draft;

    let (store, mut w) = Store::open_in_memory();
    let place = room("a");
    let scope = sees_all();

    let plain_key = key(&NOTE, "plain");
    let restricted_key = key(&NOTE, "restricted");
    let derived_plain_key = key(&NOTE, "derived-plain");
    let derived_restricted_key = key(&NOTE, "derived-restricted");

    let mut derived_plain_lineage = Lineage::default();
    derived_plain_lineage.written_from.insert(plain_key.clone());
    derived_plain_lineage.sources.insert(
        plain_key.clone(),
        SourceMark::Seen {
            place,
            written: Moment(10),
            level: 0,
        },
    );

    let mut derived_restricted_lineage = Lineage::default();
    derived_restricted_lineage
        .written_from
        .insert(restricted_key.clone());
    derived_restricted_lineage.sources.insert(
        restricted_key.clone(),
        SourceMark::Seen {
            place,
            written: Moment(10),
            level: 0,
        },
    );

    let batch = Batch::new()
        .put(Draft::new(
            plain_key.clone(),
            NOTE,
            place,
            b"plain".to_vec(),
        ))
        .put(
            Draft::new(
                restricted_key.clone(),
                NOTE,
                place,
                b"restricted".to_vec(),
            )
            .with_readers(Some(Readers::named([id("alice")]))),
        )
        .put(Draft::new(
            derived_plain_key.clone(),
            NOTE,
            place,
            b"derived plain".to_vec(),
        ))
        .put(lineage_draft(
            &derived_plain_key,
            place,
            &derived_plain_lineage,
        ))
        .put(Draft::new(
            derived_restricted_key.clone(),
            NOTE,
            place,
            b"derived restricted".to_vec(),
        ))
        .put(lineage_draft(
            &derived_restricted_key,
            place,
            &derived_restricted_lineage,
        ));
    apply(&mut w, batch).expect("fixture rows land");

    let plain_doc = doc(&plain_key, place, 10, 0, "lantern harbour", &[]);
    let restricted_doc = doc(&restricted_key, place, 10, 0, "lantern harbour", &[]);
    let mut derived_plain_doc = doc(&derived_plain_key, place, 20, 0, "lantern harbour", &[]);
    derived_plain_doc.sources = derived_plain_lineage.marks();
    let mut derived_restricted_doc =
        doc(&derived_restricted_key, place, 20, 0, "lantern harbour", &[]);
    derived_restricted_doc.sources = derived_restricted_lineage.marks();

    index(&store, &mut w, &plain_doc);
    index(&store, &mut w, &restricted_doc);
    index(&store, &mut w, &derived_plain_doc);
    index(&store, &mut w, &derived_restricted_doc);

    let snap = store.snapshot();
    assert!(!crate::is_held(&snap, &plain_key));
    assert!(!crate::is_held(&snap, &restricted_key));
    assert!(!crate::is_held(&snap, &derived_plain_key));
    assert!(!crate::is_held(&snap, &derived_restricted_key));

    let plain_of = IndexedRow::of(&plain_doc);
    let restricted_of = IndexedRow::of(&restricted_doc);
    let derived_plain_of = IndexedRow::of(&derived_plain_doc);
    let derived_restricted_of = IndexedRow::of(&derived_restricted_doc);

    assert!(
        admitted_now(&snap, Narrowing::Scope(&scope), &plain_of),
        "non-held indexed row with row.readers == None must be admitted"
    );
    assert!(
        admitted_now(&snap, Narrowing::Scope(&scope), &derived_plain_of),
        "derived row with unrestricted lineage source must be admitted"
    );
    assert!(
        !admitted_now(&snap, Narrowing::Scope(&scope), &restricted_of),
        "indexed row with row.readers == Some(...) must be rejected"
    );
    assert!(
        !admitted_now(&snap, Narrowing::Scope(&scope), &derived_restricted_of),
        "indexed row whose lineage source carries row.readers == Some(...) must be rejected"
    );

    let query = Query {
        words: Some("lantern harbour".to_string()),
        limit: 10,
        ..Query::default()
    };
    let hit_rows: BTreeSet<RowKey> = search(&snap, &scope, &query)
        .into_iter()
        .map(|h| h.row)
        .collect();
    assert_eq!(
        hit_rows,
        BTreeSet::from([plain_key, derived_plain_key]),
        "scoped search must exclude rows carrying or derived from row.readers"
    );
}
