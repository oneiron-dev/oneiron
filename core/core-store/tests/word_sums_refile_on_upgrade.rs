//! A declaration-only change of a kind's reader rule (`WriteHandle::set_kinds`) refiles the word
//! entries of the rows already indexed in the moment that takes the new table of kinds: no
//! record, word row or side row is written again for it. Opened again, from the journal (its
//! `Record::Kinds` replayed) or from a compacted image, the store groups them the same way.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Register, RegisterBuilder};
use core_rows::memory::{Holders, KIND_HOLDERS, TABLE_HOLDERS, TABLE_RECORD};
use core_rows::scope::{Moment, Place};
use core_rows::words::{Corpus, Counts, Facet, TABLE_DOCUMENT, TABLE_LINEAGE, TABLE_POSTING};
use core_secret::FileKey;
use core_store::{
    Batch, Change, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, Store, View, WriteHandle,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const BUILD: &str = "trial-build-1";
/// The kind whose reader rule turns.
const NOTE: Name = Name::new("test.note");
/// A kind whose reader rule stays open.
const OPEN: Name = Name::new("test.open");

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.word_sums_upgrade"), &[s.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

fn writer() -> Id {
    id("writer")
}

fn term() -> Id {
    id("alder")
}

/// The table of kinds with `NOTE` read by `rule`, and `OPEN` by anyone in the place.
fn kinds(rule: ReaderRule) -> Register<KindDecl> {
    let mut table = RegisterBuilder::new("kind");
    for (name, readers) in [(NOTE, rule), (OPEN, ReaderRule::AnyoneInThePlace)] {
        let decl = KindDecl::new(name.clone(), TABLE_RECORD, Shape::Record).read_by(readers);
        table.declare(&Name::new("test"), name, decl).unwrap();
    }
    table.close()
}

fn apply(store: &mut WriteHandle, batch: Batch) {
    let stamp = Stamp {
        who: writer(),
        when: Moment(5),
        basis: id("receipt"),
        machine: id("machine"),
    };
    store.apply(Change::from_batch(batch, &stamp)).unwrap();
}

/// A record of `kind` and its words as Memory's index files them: one document row and one
/// posting of the term, each body beginning with what Memory's `IndexedRow` holds, read by
/// position (the row, its place, when it was written, its level, its source marks). The
/// record is written from no other row, so its entries carry no source mark.
fn record(name: &str, kind: Name, written: u64) -> (RowKey, Batch) {
    let row = RowKey::by_id(TABLE_RECORD, id(name));
    let of = (row.clone(), place(), Moment(written), 0u8, Vec::<()>::new());
    let length: [u32; 4] = [3, 0, 0, 0];
    let mut posting = term().to_stored().to_vec();
    posting.extend(row.table.as_str().as_bytes());
    posting.push(0);
    posting.extend(&row.key);
    let document = RowKey::new(TABLE_DOCUMENT, postcard::to_allocvec(&row).unwrap());
    let batch = Batch::new()
        .put(Draft::of(row.clone(), kind, place(), &name.to_string()))
        .put(Draft::of(document, TABLE_DOCUMENT, place(), &(&of, length)))
        .put(Draft::of(
            RowKey::new(TABLE_POSTING, posting),
            TABLE_POSTING,
            place(),
            &(&of, [1u32, 0, 0, 0], length),
        ));
    (row, batch)
}

/// The holders list Memory writes beside a held row, naming its writer.
fn listed(row: &RowKey) -> Batch {
    let key = RowKey::new(TABLE_HOLDERS, postcard::to_allocvec(row).unwrap());
    Batch::new().put(Draft::of(
        key,
        KIND_HOLDERS,
        place(),
        &Holders::of_writer(writer()),
    ))
}

/// Each facet of the word sums: its corpus, the term's document frequency, the rows its runs
/// of the term name.
type Grouping = BTreeMap<Facet, (Corpus, u64, Vec<RowKey>)>;

fn grouping(view: &dyn View) -> Grouping {
    let index = view
        .word_index()
        .expect("a whole snapshot has its word sums");
    let filed = |facet: &Facet, counts: &dyn Counts| {
        let runs = counts.runs(&term());
        let rows = runs
            .into_iter()
            .flat_map(|run| run.rows.map(|(_, row)| row.clone()));
        let sums = (
            counts.corpus().clone(),
            counts.frequency(&term()),
            rows.collect::<Vec<_>>(),
        );
        (facet.clone(), sums)
    };
    index
        .facets()
        .map(|(facet, counts)| filed(facet, counts))
        .collect()
}

/// Documents, the term's document frequency and the rows named, summed over the open facets
/// (held by no one, nothing individual), then over every other facet.
fn open_and_held(grouping: &Grouping) -> [(u64, u64, Vec<RowKey>); 2] {
    let mut sides: [(u64, u64, Vec<RowKey>); 2] = Default::default();
    for (facet, (corpus, frequency, rows)) in grouping {
        let side = &mut sides[usize::from(facet.held_by.is_some() || facet.individual)];
        side.0 += corpus.documents;
        side.1 += frequency;
        side.2.extend(rows.iter().cloned());
        side.2.sort();
    }
    sides
}

/// What one side holds when each of `rows` has one document holding the term.
fn side(rows: &[&RowKey]) -> (u64, u64, Vec<RowKey>) {
    let mut rows: Vec<RowKey> = rows.iter().map(|row| (*row).clone()).collect();
    rows.sort();
    (rows.len() as u64, rows.len() as u64, rows)
}

/// Every row of the record, word and side tables the view holds.
fn written(view: &dyn View) -> Vec<(Vec<u8>, Row)> {
    let tables = [
        TABLE_RECORD,
        TABLE_DOCUMENT,
        TABLE_POSTING,
        TABLE_HOLDERS,
        TABLE_LINEAGE,
    ];
    tables
        .iter()
        .flat_map(|table| view.scan(table, &[]))
        .collect()
}

fn open_on(dir: &Path, key: &Arc<FileKey>) -> (Store, WriteHandle) {
    Store::open(dir, key.clone(), BUILD).unwrap()
}

#[test]
fn a_kind_turning_holders_refiles_its_words_in_the_same_moment_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let (store, mut write) = open_on(dir.path(), &key);
    write
        .set_kinds(&kinds(ReaderRule::AnyoneInThePlace))
        .unwrap();
    let (stays, a) = record("stays open", OPEN, 10);
    let (turns, b) = record("turns", NOTE, 20);
    let (named, c) = record("named", NOTE, 30);
    apply(&mut write, a.and(b).and(c).and(listed(&named)));

    let before = store.snapshot();
    let open = grouping(&before);
    let rows = written(&before);
    // Indexed while its kind is open, the record counts in the open facet; the listed one never.
    assert_eq!(
        open_and_held(&open),
        [side(&[&stays, &turns]), side(&[&named])]
    );

    write.set_kinds(&kinds(ReaderRule::Holders)).unwrap();
    let upgraded = store.snapshot();
    assert_eq!(
        upgraded.seq(),
        before.seq(),
        "the table of kinds takes no commit"
    );
    assert_eq!(
        written(&upgraded),
        rows,
        "no record, word row or side row is written again"
    );
    let held = grouping(&upgraded);
    // The open facet lost that record's document and posting; they are held now.
    assert_eq!(
        open_and_held(&held),
        [side(&[&stays]), side(&[&turns, &named])]
    );
    assert_eq!(
        grouping(&before),
        open,
        "a reader of the moment before keeps its sums"
    );

    // Closed and opened again: the journal's `Record::Kinds` is replayed.
    drop((store, write));
    let (store, mut write) = open_on(dir.path(), &key);
    assert_eq!(grouping(&store.snapshot()), held);
    // Compacted, closed and opened again: the moment is read from its image.
    write.compact().unwrap();
    drop((store, write));
    let (store, mut write) = open_on(dir.path(), &key);
    assert_eq!(grouping(&store.snapshot()), held);
    assert_eq!(written(&store.snapshot()), rows);

    // Back to a rule that is not `Holders`: the record is open again, the listed one is not.
    write
        .set_kinds(&kinds(ReaderRule::AnyoneInThePlace))
        .unwrap();
    assert_eq!(grouping(&store.snapshot()), open);
    drop((store, write));
    let (store, mut write) = open_on(dir.path(), &key);
    assert_eq!(grouping(&store.snapshot()), open);
    write.compact().unwrap();
    drop((store, write));
    let (store, _write) = open_on(dir.path(), &key);
    assert_eq!(grouping(&store.snapshot()), open);
    assert_eq!(written(&store.snapshot()), rows);
}

#[test]
fn a_kind_first_declared_holders_after_its_words_refiles_them() {
    let (store, mut write) = Store::open_in_memory();
    let (turns, batch) = record("turns", NOTE, 20);
    apply(&mut write, batch);
    // No table of kinds yet: no kind is known, and the record counts in the open facet.
    assert_eq!(
        open_and_held(&grouping(&store.snapshot())),
        [side(&[&turns]), side(&[])]
    );
    write.set_kinds(&kinds(ReaderRule::Holders)).unwrap();
    assert_eq!(
        open_and_held(&grouping(&store.snapshot())),
        [side(&[]), side(&[&turns])]
    );
}
