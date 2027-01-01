//! Index guards use the same token when filling a vector and clearing its marker.

use crate::stored::Body;
use super::*;
use core_base::fingerprint::Purpose;
use core_base::register::Refusal;
use core_rows::scope::{Axis, Window};
use core_scope::Sight;
use core_rows::store::{Change, Committed, Op, Row, Stamp, words as store_words};
use core_store::{Snapshot, Store, WriteHandle};

mod vector_lazy;
mod graph_recall;
mod graph_selected;
mod graph_store_time;
/// Each read of the index cut at every look it takes at the clock.
mod deadline;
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

// Lazy repair (cw4-1) permits stale neighbours, but the set of graph
// nodes and all other index bodies must return to their original state.
fn index_rows(view: &Snapshot) -> BTreeMap<RowKey, Vec<u8>> {
    let mut rows = BTreeMap::new();
    for table in INDEX_TABLES {
        for (key, row) in view.scan(table, &[]) {
            let body = if *table == TABLE_VECTOR_NODE {
                Vec::new()
            } else {
                row.body
            };
            rows.insert(RowKey::new(table.clone(), key), body);
        }
    }
    rows
}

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
    assert_eq!(index_rows(&view), before);
    assert!(count_of(&view, &NOTE, room("b"), 1).is_none());
    let removed = [encode_row_key(&r3), encode_row_key(&r4)];
    for table in INDEX_TABLES {
        for (key, row) in view.scan(table, &[]) {
            for gone in &removed {
                assert!(
                    !key.windows(gone.len()).any(|part| part == gone.as_slice()),
                    "{table} retains a removed key"
                );
            }
            let key = RowKey::new(table.clone(), key);
            if *table == TABLE_VECTOR_NODE {
                for neighbour in row.body::<NodeEntry>().unwrap().neighbours {
                    let live = before.contains_key(&node_key(&unnamed_space(), &neighbour));
                    assert!(live || removed.contains(&neighbour));
                }
            } else if *table == TABLE_COUNT {
                row.body::<WordCount>().unwrap();
            } else {
                let of = entry_of(&key, &row).unwrap();
                assert!(of.row == r1 || of.row == r2);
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
    let cuts = deadline::cuts(&snap, &whole, |clock| {
        let view = WalkReads::new(clock);
        let reached = run(&view, filter);
        // Only one of b's two relations was fetched: keep a's discovery, not half of b's.
        if view.reads(&by) + view.reads(&bz) == 3 {
            mid_scan.set(true);
            assert_eq!(reached, first_only);
        }
        reached
    });
    assert_unit_mass(&whole);
    assert!(mid_scan.get());
    assert!(cuts.contains(&round_one));
    for cut in cuts {
        assert_unit_mass(&cut);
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
    assert_eq!(
        tokenise("The RIVER, the river's mill-2 Ärger"),
        ["the", "river", "the", "river's", "mill", "2", "ärger"]
    );
    assert!(tokenise(" ,.; ").is_empty());
    let latin = BTreeMap::from([("a".into(), [2, 0, 0, 0]), ("b".into(), [1, 0, 0, 0])]);
    assert_eq!(channel_terms("a b a"), (latin, [3, 0, 0, 0]));
    let (terms, length) = channel_terms("東京都 東京都");
    assert_eq!(terms["東"], [2, 0, 0, 0]);
    assert_eq!(terms["東京"], [0, 0, 0, 2]);
    assert_eq!(length, [6, 0, 0, 4]);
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
        let named = row.body::<Posting>().unwrap().of.row;
        let shown = visible.iter().any(|d| d.row == named);
        assert!(shown || named == hidden);
        assert_eq!(entry_admitted(&scope, &key, &row), shown);
    }
    let narrowed = Narrowed { inner: &with, scope: scope.clone() };
    let hits = search_narrowed(&narrowed, &query);
    assert!(!hits.is_empty() && hits.iter().all(|hit| hit.row != hidden), "no hit names a row the reader may not see: {hits:?}");
    assert_eq!(hits, search(&without, &scope, &query), "a hidden row adds nothing to hits or scores");
    assert_ne!(search(&with, &sees_all(), &query), search(&without, &sees_all(), &query), "the test can tell: a reader who sees the row gets other scores");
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
        let view = deadline::Ends::new(&snap, looks);
        let stats = word_corpus_stats(
            &snap, &view, &[], &[], &[term.into()], Some(&scope), &|_| true, &|_| true,
        )
        .unwrap();
        assert_eq!(stats.documents, 256);
        assert!(view.cut());
        assert!(stats.term_df.is_empty());
    }
}
