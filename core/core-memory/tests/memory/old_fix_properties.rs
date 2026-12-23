//! Old-fix properties of Memory that had no test of their own: the erase walk's whole frontier, a
//! long text indexed whole, and the vector work that is owed row by row. Through a store in
//! memory, as the Gate would apply the batches and drain the markers.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::{self, Embedder, VectorFill};
use core_memory::shapes::KIND_RECORD;
use core_memory::*;
use core_rows::memory::{Query, TABLE_RECORD};
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{Batch, Change, KindDecl, Op, RowKey, Stamp, View};
use core_scope::{ScopeValue, Sight};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::BTreeSet;

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.old_fix"), &[s.as_bytes()])
}
fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) }
}
fn reader() -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(100_000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: 9 }] }
}
fn kind(name: Name) -> KindDecl {
    kinds().into_iter().find(|k| k.name == name).expect("a kind of Memory")
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn stamp(at: u64) -> Stamp {
        Stamp { who: id("writer-a"), when: Moment(at), basis: id("act"), machine: id("machine") }
    }
    fn apply(&mut self, at: u64, batch: Batch) {
        self.handle.apply(Change::from_batch(batch, &Vault::stamp(at))).expect("the batch applies");
    }
    fn record(&mut self, at: u64, text: &str, from: Vec<RowKey>) -> RowKey {
        let new = NewRecord {
            place: whole(),
            text: text.into(),
            fields: Default::default(),
            source: Source::Observed,
            level: 0,
            written_from: from,
            origin: format!("act-{at}/1").into_bytes(),
            occurred: None,
        };
        let (record, batch) = put_record(&self.view(), &kind(KIND_RECORD), &human(at), new).expect("the record is put");
        self.apply(at, batch);
        record_key(record)
    }
    /// The Gate's drain of the vector work: each marker once, filled and cleared, or kept.
    /// Gives how many were filled and how many were kept for a later tick.
    fn drain_vectors(&mut self, at: u64, embedder: &dyn Embedder) -> (usize, usize) {
        let (mut filled, mut kept) = (0, 0);
        for m in self.store.markers(&index::WORK_VECTOR) {
            let mut change = match index::vector_fill(&self.view(), &m.key, embedder) {
                VectorFill::Filled(b) => {
                    filled += 1;
                    Change::from_batch(b, &Vault::stamp(at))
                }
                VectorFill::NothingOwed => Change::default(),
                VectorFill::NoAnswer => {
                    kept += 1;
                    continue;
                }
            };
            change.ops.push(Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token });
            self.handle.apply(change).expect("a fill applies");
        }
        (filled, kept)
    }
}

/// ME19: the erase walk visits the whole frontier of what was built on the asked row, with no cut
/// by depth or by count, and names each row once however many ways lead to it.
#[test]
fn me19_the_erase_walk_reaches_a_chain_of_any_depth_and_names_a_row_two_ways_lead_to_once() {
    let mut v = Vault::new();
    let root = v.record(10, "the first memo", vec![]);
    let mut all = vec![root.clone()];
    let mut last = root.clone();
    for depth in 0..60u64 {
        last = v.record(100 + depth, &format!("a note built on note {depth}"), vec![last]);
        all.push(last.clone());
    }
    let left = v.record(500, "one reading of the memo", vec![root.clone()]);
    let right = v.record(501, "another reading of the memo", vec![root.clone()]);
    let both = v.record(502, "the two readings together", vec![left.clone(), right.clone(), root.clone()]);
    all.extend([left, right, both]);
    let untouched = v.record(600, "a letter about something else", vec![]);

    let statement = erase_statement(&v.view(), &root);
    let named: BTreeSet<RowKey> = statement.keys().into_iter().collect();
    assert_eq!(statement.reach.len(), all.len(), "every row built on the memo, at any depth, each once");
    assert_eq!(named, all.iter().cloned().collect::<BTreeSet<_>>());
    assert!(!named.contains(&untouched));

    let (_, taken) = erase_taken(&v.view(), &human(700), &root).expect("the erase is taken");
    v.apply(700, taken);
    let view = v.view();
    assert!(all.iter().all(|k| view.get(k).is_none()), "the sixty-fourth row is gone with the first");
    assert!(view.get(&untouched).is_some());
}

/// ME27: a text far longer than any page of the index is indexed whole: the write is not refused,
/// and the row is found by its last word as by its first.
#[test]
fn me27_a_long_text_is_indexed_whole_and_found_by_its_last_word() {
    let mut v = Vault::new();
    let letters = b"bcdfghjklmnpqrstvwxz";
    let filler = (0..4000usize).map(|i| {
        let l = |n: usize| char::from(letters[n % letters.len()]);
        format!("q{}{}{}a", l(i), l(i / 20), l(i / 400))
    });
    let text = std::iter::once("harbour".to_string()).chain(filler).chain(std::iter::once("zenith".to_string())).collect::<Vec<_>>().join(" ");
    let long = v.record(10, &text, vec![]);
    let short = v.record(11, "a short note", vec![]);
    let view = v.view();
    for word in ["harbour", "zenith", "qzzma"] {
        let found = plain_search(&view, &reader(), &Query { words: Some(word.into()), limit: 5, ..Query::default() });
        assert_eq!(found.iter().map(|f| f.hit.row.clone()).collect::<Vec<_>>(), [long.clone()], "found by {word}");
    }
    assert_eq!(count_rows(&view, &reader(), &TABLE_RECORD, &Filter::default()), 2);
    assert!(read_row(&view, &reader(), &short).is_some());
}

/// An embedder that gives no answer for a text it is told to wait on.
struct Waits(&'static str);
impl Embedder for Waits {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        (!text.contains(self.0)).then(|| vec![text.len() as f32, 1.0, text.split(' ').count() as f32])
    }
}

/// ME30: the vector work is owed row by row and every row is accounted for: a row the embedder
/// gives no answer for keeps its marker and holds up no other row, a very long text is embedded
/// like a short one, and the kept row is filled at a later tick.
#[test]
fn me30_a_row_the_embedder_cannot_answer_keeps_its_marker_and_holds_up_no_other_row() {
    let mut v = Vault::new();
    let long_text = vec!["harbour"; 20_000].join(" ");
    let rows = [v.record(10, "the blocked note", vec![]), v.record(11, &long_text, vec![]), v.record(12, "a plain note", vec![])];
    assert_eq!(v.store.markers(&index::WORK_VECTOR).len(), 3, "one marker for each row written");
    let space = index::unnamed_space();
    assert_eq!(index::vectors_owed_in(&v.view(), space), 3);

    assert_eq!(v.drain_vectors(20, &Waits("blocked")), (2, 1), "every marker is accounted for: filled or kept");
    let kept = v.store.markers(&index::WORK_VECTOR);
    assert_eq!(kept.iter().map(|m| index::decode_row_key(&m.key).unwrap()).collect::<Vec<_>>(), [rows[0].clone()], "only the row with no answer is still owed");
    assert_eq!(index::vectors_owed_in(&v.view(), space), 1);
    let by_vector = Query { vector: Some(vec![1.0, 1.0, 1.0]), limit: 0, ..Query::default() };
    let found: BTreeSet<RowKey> = plain_search(&v.view(), &reader(), &by_vector).into_iter().map(|f| f.hit.row).collect();
    assert_eq!(found, BTreeSet::from([rows[1].clone(), rows[2].clone()]), "the long text and the plain one have their vectors");

    assert_eq!(v.drain_vectors(30, &Waits("nothing")), (1, 0), "the kept row is filled when the embedder answers");
    assert!(v.store.markers(&index::WORK_VECTOR).is_empty());
    assert_eq!(index::vectors_owed_in(&v.view(), space), 0);
}
