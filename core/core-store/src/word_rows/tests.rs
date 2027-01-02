//! The rows that follow from a list are given as if each were kept: what the Store reads of the three word tables, with
//! the commits and the counts, is what the same writes leave on plain rows. It is so live, after the journal is read
//! again, from an image, and in a vault of before the lists held the words.

use super::{Header, ListBody, bytes_of, encoded};
use crate::files::FORMAT_FILE;
use crate::tests::read_group::KeptFolder;
use crate::tests::*;
use crate::*;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::words::{
    ByChannel, Corpus, Counted, Impact, TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING, partition_key,
};
use core_secret::FileKey;
use proofs_harness::fold_stored::{self, KeptView};
use proofs_harness::proptest::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const TABLES: [Name; 3] = [TABLE_LIST, TABLE_DOCUMENT, TABLE_POSTING];
/// How often each of three terms stands in each of three rows. The last row has a text without a word.
const WORDS: [[u32; 3]; 3] = [[2, 1, 0], [0, 3, 1], [0, 0, 0]];

// ---------------------------------------------------------------------------------------------
// The rows, as Memory writes them
// ---------------------------------------------------------------------------------------------

/// What every index row of `row` begins with.
fn of(row: u8) -> Header {
    (key(&row.to_string()), place(), Moment(1), 0, vec![])
}

fn term(n: u8) -> Id {
    Id::of(P, &[&[n]])
}

fn put_row((key, row): (RowKey, Row)) -> Op {
    Op::Put { key, row }
}

fn index_row(table: Name, key: Vec<u8>, body: &impl serde::Serialize) -> (RowKey, Row) {
    Draft::of(RowKey::new(table.clone(), key), table, place(), body).stamped(&stamp())
}

fn posting(of: &Header, term: Id, frequency: ByChannel, length: ByChannel) -> (RowKey, Row) {
    let key = [&term.to_stored()[..], &encoded(&of.0)].concat();
    index_row(TABLE_POSTING, key, &(of, frequency, length))
}

fn document(of: &Header, length: ByChannel) -> (RowKey, Row) {
    let key = [partition_key(&T, &of.1, 0, None), encoded(&of.0)].concat();
    index_row(TABLE_DOCUMENT, key, &(of, length))
}

/// The list of `row`: with the words, each term as often as `words` says; `None`: of a row indexed without them.
fn list(row: u8, words: Option<[u32; 3]>) -> (RowKey, Row) {
    let there = (0..).zip(words.unwrap_or_default()).filter(|(_, n)| *n > 0);
    let (terms, frequency) = there.map(|(t, n)| (term(t), [n, 0, 0, 0])).unzip();
    let sum = words.map(|words| words.iter().sum());
    let counted = sum.map(|sum| Counted {
        length: [sum, 0, 0, 0],
        frequency,
    });
    let body: ListBody = (of(row), terms, sum, vec![], true, counted);
    index_row(TABLE_LIST, encoded(&body.0.0), &body)
}

/// The body of a list; one of before ends where the words begin.
fn read(list: &Row) -> ListBody {
    let of_before = [&list.body[..], &[0]].concat();
    let body = list
        .read()
        .or_else(|| postcard::from_bytes(&of_before).ok());
    body.expect("a list reads")
}

/// `list` without the words.
fn bare(list: &Row) -> Row {
    let (of, terms, sum, edges, text, _) = read(list);
    let body: ListBody = (of, terms, sum, edges, text, None);
    Row {
        body: bytes_of(&body),
        ..list.clone()
    }
}

/// The rows that follow from a list with the words: a posting for each of its terms, its word document.
fn following(list: &Row) -> Vec<(RowKey, Row)> {
    let (of, terms, _, _, _, counted) = read(list);
    let Counted { length, frequency } = counted.expect("a list with the words");
    let each = terms.iter().zip(frequency);
    let postings = each.map(|(term, times)| posting(&of, *term, times, length));
    postings.chain([document(&of, length)]).collect()
}

/// The steps the build before wrote for a list: each row that follows from it, and the list, which ended where the
/// words begin.
fn before((key, list): (RowKey, Row)) -> Vec<Op> {
    let mut old = bare(&list);
    old.body.pop();
    let rows = following(&list).into_iter().chain([(key, old)]);
    rows.map(put_row).collect()
}

// ---------------------------------------------------------------------------------------------
// The same writes on plain rows
// ---------------------------------------------------------------------------------------------

/// The three word tables as plain rows, each with its commit.
type Plain = BTreeMap<RowKey, (Row, u64)>;
/// What a search counts by: the corpus, the rows under each term, and each posting. All rows here are of one facet.
type Sums = (Corpus, [u64; 3], Vec<(u8, Impact, RowKey)>);

/// One step of the commit after `was`. A list with the words says every index row of its row: its put and its delete
/// take them all, and one of them written by itself leaves the list without the words.
fn step(plain: &mut Plain, was: &Snapshot, op: Op) {
    let (key, row) = match op {
        Op::Put { key, row } => (key, Some(row)),
        Op::Delete { key } => (key, None),
        other => unreachable!("no step of a word table: {other:?}"),
    };
    // The key of an index row ends with the key of the row it is of; those here are all of one length.
    let at = key.key.len() - encoded(&of(0).0).len();
    let listed = RowKey::new(TABLE_LIST, &key.key[at..]);
    let held = was.get(&listed).is_some_and(|list| read(&list).5.is_some());
    let seq = was.seq() + 1;
    if key.table == TABLE_LIST {
        let words = row.as_ref().filter(|list| read(list).5.is_some());
        if held || words.is_some() || row.is_none() {
            plain.retain(|other, _| !other.key.ends_with(&listed.key));
        }
        let rows = words.map(following).unwrap_or_default();
        plain.extend(rows.into_iter().map(|(key, row)| (key, (row, seq))));
    } else if held && (row.is_some() || plain.contains_key(&key)) {
        let (list, _) = plain.get_mut(&listed).expect("the list in view");
        *list = bare(list);
    }
    match row {
        Some(row) => plain.insert(key, (row, seq)),
        None => plain.remove(&key),
    };
}

fn counted(plain: &Plain) -> Vec<Sums> {
    let (mut corpus, mut under, mut postings) = (Corpus::default(), [0; 3], vec![]);
    for (key, (row, _)) in plain {
        if key.table == TABLE_DOCUMENT {
            let (_, length): (Header, ByChannel) = row.read().expect("a word document reads");
            corpus.documents += 1;
            for (c, n) in length.into_iter().enumerate() {
                corpus.with[c] += u64::from(n > 0);
                corpus.length[c] += u64::from(n);
            }
        } else if key.table == TABLE_POSTING {
            let body: (Header, ByChannel, ByChannel) = row.read().expect("a posting reads");
            let (of, frequency, length) = body;
            let mut terms = 0..3u8;
            let n = terms.find(|n| key.key.starts_with(&term(*n).to_stored()));
            let n = n.expect("one of the terms");
            under[usize::from(n)] += 1;
            postings.push((n, Impact { frequency, length }, of.0));
        }
    }
    postings.sort();
    let any = corpus.documents > 0 || !postings.is_empty();
    any.then_some((corpus, under, postings))
        .into_iter()
        .collect()
}

/// What the Store gives of the same: the rows with their commits, the counts.
fn seen(store: &Store) -> (Plain, Vec<Sums>) {
    let view = store.snapshot();
    let mut plain = Plain::new();
    for table in TABLES {
        for (key, row) in view.scan(&table, b"") {
            let key = RowKey::new(table.clone(), key);
            let seq = view.written_at(&key).expect("a commit put it");
            plain.insert(key, (row, seq));
        }
    }
    let index = view.word_index().expect("every index row reads");
    let mut counts = vec![];
    for (_, facet) in index.facets() {
        let mut postings = vec![];
        for n in 0..3 {
            for run in facet.runs(&term(n)) {
                let impact = run.impact;
                postings.extend(run.rows.map(|(_, row)| (n, impact, row)));
            }
        }
        postings.sort();
        let under = [0, 1, 2].map(|n| facet.frequency(&term(n)));
        counts.push((facet.corpus().clone(), under, postings));
    }
    (plain, counts)
}

// ---------------------------------------------------------------------------------------------
// The bench
// ---------------------------------------------------------------------------------------------

/// One write of the word tables, of one of three rows. A count of 0 takes out what it names.
#[derive(Clone, Debug)]
enum Act {
    /// The list, as Memory writes it: how often each term stands in the row; `None`: indexed without its words.
    List(u8, Option<[u32; 3]>),
    Unlist(u8),
    /// One posting, one word document, by itself.
    Posting(u8, u8, u32),
    Document(u8, u32),
    /// The image is written and the store goes on.
    Compact,
}

/// What Memory takes out one by one beside the list at `key`: where the list does not hold the words, it names them.
fn named(view: &Snapshot, key: &RowKey) -> Vec<Op> {
    let list = view.get(key).map(|list| read(&list));
    let Some((of, terms, sum, _, _, None)) = list else {
        return vec![];
    };
    let postings = terms
        .iter()
        .map(|term| posting(&of, *term, [0; 4], [0; 4]).0);
    let words = sum.map(|_| document(&of, [0; 4]).0);
    postings
        .chain(words)
        .map(|key| Op::Delete { key })
        .collect()
}

fn steps(view: &Snapshot, act: &Act) -> Vec<Op> {
    let one = |n: u32, row: (RowKey, Row)| match n {
        0 => vec![Op::Delete { key: row.0 }],
        _ => vec![put_row(row)],
    };
    match *act {
        Act::List(row, words) => {
            let list = list(row, words);
            let mut steps = named(view, &list.0);
            steps.push(put_row(list));
            steps
        }
        Act::Unlist(row) => {
            let (key, _) = list(row, None);
            let mut steps = named(view, &key);
            steps.extend(view.get(&key).map(|_| Op::Delete { key }));
            steps
        }
        Act::Posting(row, t, n) => one(n, posting(&of(row), term(t), [n, 0, 0, 0], [n, 0, 0, 0])),
        Act::Document(row, n) => one(n, document(&of(row), [n, 0, 0, 0])),
        Act::Compact => vec![],
    }
}

/// A vault in memory, what opens it again, and the plain rows its word tables must read as.
struct Bench {
    folder: KeptFolder,
    fk: Arc<FileKey>,
    store: Store,
    w: WriteHandle,
    plain: Plain,
    of_before: bool,
}

impl Bench {
    /// The rows of [`WORDS`]. `of_before`: written by the build before, the first in its image and the others in its
    /// log, and opened by this one.
    fn new(of_before: bool) -> Bench {
        let (folder, fk) = (KeptFolder::default(), Arc::new(FileKey::generate()));
        let (store, w) = folder.open(&fk).unwrap();
        let plain = Plain::new();
        let mut bench = Bench {
            folder,
            fk,
            store,
            w,
            plain,
            of_before,
        };
        for (row, words) in (0..).zip(WORDS) {
            let was = bench.store.snapshot();
            let list = list(row, Some(words));
            let whole = put_row(list.clone());
            step(&mut bench.plain, &was, whole.clone());
            let steps = if of_before { before(list) } else { vec![whole] };
            ops(&mut bench.w, steps).unwrap();
            if of_before && row == 0 {
                bench.w.compact().unwrap();
            }
        }
        if of_before { bench.reopened() } else { bench }
    }

    /// The vault closed and opened again: its image, then the records after it.
    fn reopened(self) -> Bench {
        let Bench {
            folder,
            fk,
            store,
            w,
            plain,
            of_before,
        } = self;
        drop((store, w));
        let (store, w) = folder.open(&fk).unwrap();
        Bench {
            folder,
            fk,
            store,
            w,
            plain,
            of_before,
        }
    }

    /// Applies `act` to the vault and to the plain rows. A table that reads otherwise after it is marked as changed.
    fn apply(&mut self, act: &Act) {
        if matches!(act, Act::Compact) {
            self.w.compact().unwrap();
        }
        let was = self.store.snapshot();
        let steps = steps(&was, act);
        if steps.is_empty() {
            return;
        }
        for op in steps.clone() {
            step(&mut self.plain, &was, op);
        }
        ops(&mut self.w, steps).unwrap();
        let now = self.store.snapshot();
        for table in TABLES {
            let same = was.scan(&table, b"") == now.scan(&table, b"");
            let marked = was.changed(&table) < now.changed(&table);
            assert!(same || marked, "{act:?} changed {table:?} unmarked");
        }
    }

    fn stored(&self) -> (Plain, Vec<Sums>) {
        let (rows, counts) = seen(&self.store);
        (self.compared(rows), counts)
    }

    fn fold(&self) -> (Plain, Vec<Sums>) {
        (self.compared(self.plain.clone()), counted(&self.plain))
    }

    /// An open of a vault of before packs each list whose rows are what Memory wrote with it, until an image is
    /// written: whether a list holds the words, or the rows beside it do, is not compared there.
    fn compared(&self, mut rows: Plain) -> Plain {
        if self.of_before {
            for (_, (list, _)) in rows.iter_mut().filter(|(key, _)| key.table == TABLE_LIST) {
                *list = bare(list);
            }
        }
        rows
    }
}

/// The word rows under H5 (fold equals stored): the copy kept is the packed lists, read as rows and counts; the fold is
/// the same writes on plain rows; the way back in is the vault opened again.
struct WordRows<const OF_BEFORE: bool>;

impl<const OF_BEFORE: bool> KeptView for WordRows<OF_BEFORE> {
    type State = Bench;
    type Kept = (Plain, Vec<Sums>);
    type Act = Act;
    fn start() -> Bench {
        Bench::new(OF_BEFORE)
    }
    fn acts() -> BoxedStrategy<Act> {
        // 300 in one channel is more than a packed frequency holds.
        let times = prop::sample::select(vec![0, 1, 2, 300]);
        let words = prop::option::of(prop::array::uniform3(times.clone()));
        let posting = (0u8..3, 0u8..3, times.clone());
        prop_oneof![
            2 => (0u8..3, words).prop_map(|(row, words)| Act::List(row, words)),
            1 => (0u8..3).prop_map(Act::Unlist),
            4 => posting.prop_map(|(row, t, n)| Act::Posting(row, t, n)),
            2 => (0u8..3, times).prop_map(|(row, n)| Act::Document(row, n)),
            1 => Just(Act::Compact),
        ]
        .boxed()
    }
    fn apply(bench: &mut Bench, act: &Act) {
        bench.apply(act);
    }
    fn stored(bench: &Bench) -> Self::Kept {
        bench.stored()
    }
    fn fold(bench: &Bench) -> Self::Kept {
        bench.fold()
    }
    fn back_in(bench: Bench) -> Bench {
        bench.reopened()
    }
}

proofs_harness::join!(
    h5_the_packed_word_rows_are_the_fold_of_their_writes: fold_stored::equals::<WordRows<false>>()
);
proofs_harness::join!(
    h5_the_word_rows_of_a_vault_of_before_are_too: fold_stored::equals::<WordRows<true>>()
);

// ---------------------------------------------------------------------------------------------
// One write on the packed words of a row
// ---------------------------------------------------------------------------------------------

/// After `act` on the first row, `documents` word documents count and each term stands in as many rows as `under`
/// says: live, after the journal is read again, and from the image written next.
fn counts_after(act: &Act, documents: u64, under: [u64; 3]) {
    for of_before in [false, true] {
        let same = |bench: &Bench, when: &str| {
            let seen = bench.stored();
            assert_eq!(seen, bench.fold(), "{act:?} {when}, of before: {of_before}");
            let (corpus, found, _) = &seen.1[0];
            let counts = (corpus.documents, *found);
            assert_eq!(
                counts,
                (documents, under),
                "{act:?} {when}, of before: {of_before}"
            );
        };
        let mut bench = Bench::new(of_before);
        bench.apply(act);
        same(&bench, "live");
        bench = bench.reopened();
        same(&bench, "from the journal");
        bench.w.compact().unwrap();
        same(&bench.reopened(), "from the image");
    }
}

#[test]
fn a_long_file_of_words_opens_as_it_was_written() {
    let mut bench = Bench::new(false);
    let shared: Vec<_> = (0..19).map(term).collect();
    let long_list = |n: u32| {
        let row = key(&format!("r{n:04}"));
        let at = encoded(&row);
        let header = (row, place(), Moment(1), 0, vec![]);
        let mut ids = shared.clone();
        ids.insert(1, Id::of(P, &[&n.to_be_bytes()]));
        let large = 300 + n;
        let mut frequency = vec![[1, 0, 0, 0]; ids.len()];
        frequency[2] = [0, large, 0, 0];
        let counted = Counted {
            length: [19, large, 0, 0],
            frequency,
        };
        let body: ListBody = (header, ids, Some(19 + large), vec![], true, Some(counted));
        put_row(index_row(TABLE_LIST, at, &body))
    };
    for first in (0..3_072).step_by(256) {
        let batch = (first..first + 256).map(long_list).collect();
        ops(&mut bench.w, batch).unwrap();
    }
    // Two postings of one header, but of different commits, beside the lists.
    for n in [0, 1] {
        let one = posting(&of(9), term(n), [1, 0, 0, 0], [2, 0, 0, 0]);
        ops(&mut bench.w, vec![put_row(one)]).unwrap();
    }
    bench.w.compact().unwrap();
    {
        let now = bench.store.now();
        let file = &now.stand().unwrap().words.as_ref().unwrap().lying.listed;
        assert!(file.bytes > 2 * 1024 * 1024);
        assert!(file.entries >= 3_072);
    }

    ops(&mut bench.w, vec![put_row(list(0, Some([3, 0, 700])))]).unwrap();
    ops(&mut bench.w, vec![long_list(3_072)]).unwrap();
    let before = seen(&bench.store);
    let ids = bench.store.now().rows.words.dictionary.read().ids.clone();
    let bench = bench.reopened();
    let after = seen(&bench.store);
    assert_eq!(before.0.len(), after.0.len());
    for (key, written) in &before.0 {
        assert_eq!(after.0.get(key), Some(written), "{key:?}");
    }
    assert_eq!(before.1, after.1);

    let words = bench.store.now().rows.words;
    assert_eq!(words.dictionary.read().ids, ids);
    let stretches = [(0, 512), (512, 1_024), (1_024, 2_048), (2_048, words.next)];
    let together = words.segments_of(&stretches);
    assert_eq!(together.len(), stretches.len());
    for (segment, stretch) in together.iter().zip(stretches) {
        let alone = words.segments_of(&[stretch]);
        for term in 0..ids.len() as u32 {
            assert_eq!(
                segment.lot(term).map(|lot| (lot.documents, lot.frequency)),
                alone[0].lot(term).map(|lot| (lot.documents, lot.frequency)),
                "{stretch:?} term {term}"
            );
        }
    }
}

#[test]
fn a_word_document_deleted_by_itself_leaves_the_count_and_stays_out() {
    counts_after(&Act::Document(0, 0), 2, [1, 2, 1]);
}

#[test]
fn a_posting_deleted_by_itself_stays_out_and_the_others_count_once() {
    counts_after(&Act::Posting(0, 1, 0), 3, [1, 1, 1]);
}

#[test]
fn a_posting_or_a_word_document_put_by_itself_counts_once() {
    counts_after(&Act::Posting(0, 1, 9), 3, [1, 2, 1]);
    counts_after(&Act::Posting(0, 2, 9), 3, [1, 2, 2]);
    counts_after(&Act::Document(0, 9), 3, [1, 2, 1]);
}

#[test]
fn a_list_put_without_words_takes_those_of_the_one_before_it_along() {
    counts_after(&Act::List(0, None), 2, [0, 1, 1]);
}

/// Memory writes a list and none of the rows that follow from it: a sum kept over those must end with it.
#[test]
fn a_list_put_or_deleted_marks_the_tables_that_follow_from_it() {
    let (store, mut w) = Store::open_in_memory();
    let marks = || [TABLE_DOCUMENT, TABLE_POSTING].map(|table| store.snapshot().changed(&table));
    let none = marks();
    let list = list(0, Some(WORDS[0]));
    ops(&mut w, vec![put_row(list.clone())]).unwrap();
    let there = marks();
    ops(&mut w, vec![Op::Delete { key: list.0 }]).unwrap();
    let gone = marks();
    let grew = (0..2).all(|n| none[n] < there[n] && there[n] < gone[n]);
    assert!(grew, "{none:?}, {there:?}, {gone:?}");
}

// ---------------------------------------------------------------------------------------------
// What a whole count tells of them
// ---------------------------------------------------------------------------------------------

/// Two machines of one vault: one holds a row's words in its list, the other has them as rows of their own, some in a
/// file. Each makes them again from its lists, so they stand apart from the tables the two are compared by.
#[test]
fn the_rows_each_machine_makes_again_are_left_out_or_told_apart() {
    let (mut one, mut other) = (Bench::new(false), Bench::new(false));
    other.apply(&Act::Posting(0, 1, 1));
    other.w.compact().unwrap();
    let [one, other] = [&mut one, &mut other].map(|bench| {
        commit(&mut bench.w, put("a", "a row that travels"));
        let told = bench.store.snapshot().whole_count(&|| true).unwrap();
        for table in TABLES {
            let rows = bench.plain.keys().filter(|key| key.table == table).count();
            assert_eq!(told.made_again[&table], Ok(rows as u64), "{table:?}");
        }
        assert!(told.is_whole() && told.made_again.len() == TABLES.len());
        told.tables
    });
    assert_eq!(one.keys().collect::<Vec<_>>(), [&T]);
    assert_eq!(one, other);
}

// ---------------------------------------------------------------------------------------------
// The image a vault of before is due
// ---------------------------------------------------------------------------------------------

/// A vault of before closed right after a compaction: every row is in its image, its log is empty.
fn imaged_before(d: &Disk, dir: &Path, fk: &Arc<FileKey>) {
    let (store, mut w) = d.open(dir, fk);
    for (row, words) in (0..).zip(WORDS) {
        ops(&mut w, before(list(row, Some(words)))).unwrap();
    }
    w.compact().unwrap();
    drop((store, w));
    if d.name == JOURNAL.name {
        let stamp = format!("core-store journal 6\nbuild {BUILD}\n");
        std::fs::write(dir.join(FORMAT_FILE), stamp).unwrap();
    }
}

/// Opened on the folder itself, as a host does: the journal follows its own file while an image is written beside it.
fn opened(d: &Disk, dir: &Path, fk: &Arc<FileKey>) -> (Store, WriteHandle) {
    (d.open_on)(Arc::new(FolderFiles::new(dir)), fk.clone(), BUILD).unwrap()
}

/// Opened again, no image is due and the word rows read as they `were`.
fn imaged_now(d: &Disk, dir: &Path, fk: &Arc<FileKey>, were: &(Plain, Vec<Sums>)) {
    let (store, mut w) = opened(d, dir, fk);
    assert!(
        w.compact_past_image(0).unwrap().is_none(),
        "{}: no image is due",
        d.name
    );
    assert_eq!(seen(&store), *were, "{}", d.name);
}

#[test]
fn a_vault_of_before_with_an_empty_log_has_its_image_at_the_first_tick() {
    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        imaged_before(&d, dir.path(), &fk);
        let (store, mut w) = opened(&d, dir.path(), &fk);
        let were = seen(&store);
        let done = w.compact_past_image(u64::MAX).unwrap();
        let done = done.expect("the first call writes the image");
        assert_eq!(done.log_bytes_before, 0, "{}", d.name);
        assert!(
            w.compact_past_image(0).unwrap().is_none(),
            "{}: due once",
            d.name
        );
        drop((store, w));
        imaged_now(&d, dir.path(), &fk, &were);
    }
}

#[test]
fn the_first_tick_begins_that_image_beside_the_writer_too() {
    let fk = Arc::new(FileKey::generate());
    for (d, closed_at_once) in disks().into_iter().flat_map(|d| [(d, false), (d, true)]) {
        let dir = tempfile::tempdir().unwrap();
        imaged_before(&d, dir.path(), &fk);
        let (store, mut w) = opened(&d, dir.path(), &fk);
        let were = seen(&store);
        let mut done = w.compact_past_image_beside(u64::MAX).unwrap();
        // A handle closed now waits for the image the first call began; else a later call gives it.
        if !closed_at_once {
            for _ in 0..2_000 {
                if done.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
                done = w.compact_past_image_beside(u64::MAX).unwrap();
            }
            let done = done.expect("the first call begins the image");
            assert_eq!(done.log_bytes_before, 0, "{}", d.name);
            assert!(
                w.compact_past_image(0).unwrap().is_none(),
                "{}: due once",
                d.name
            );
        }
        drop((store, w));
        imaged_now(&d, dir.path(), &fk, &were);
    }
}
