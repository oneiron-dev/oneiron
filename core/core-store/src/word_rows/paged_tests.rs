//! The words on a file of pages read as the words in memory do: the same writes on a store in memory, whose words are
//! all there, and on the journal, through compactions on the writer and beside it, erases and opens. And what only a
//! file can do: be of the form of before, be damaged, be taken away by an erase, be larger than the memory for it.

use super::paged::{CHUNK, PAGED, chunk_plain, chunk_read};
use super::*;
use crate::files::{FolderFiles, StoreFiles};
use crate::pages::file::{Entry, Packing, PageFile, Slot, put_in_place, write_run};
use crate::pages::{PART_ROWS, PART_WORD_DOC, PART_WORD_GUARD, PART_WORD_KINDS};
use crate::tests::*;
use crate::*;
use core_base::register::Register;
use core_rows::words::Counted;
use core_secret::FileKey;
use std::path::Path;

const ROWS: u64 = 24;
const TERMS: u8 = 30;
/// A kind whose reader rule turns in the middle of a walk.
const TURNS: Name = Name::new("test.turns");

pub(super) fn term(n: u8) -> Id {
    Id::of(P, &[&[n]])
}

pub(super) fn open_at(dir: &Path, fk: &Arc<FileKey>) -> (Store, WriteHandle) {
    (JOURNAL.open_on)(Arc::new(FolderFiles::new(dir)), fk.clone(), BUILD).unwrap()
}

fn kinds(holders: bool) -> Register<KindDecl> {
    let mut turns = KindDecl::new(TURNS, TABLE_RECORD, Shape::Table);
    if holders {
        turns.readers = ReaderRule::Holders;
    }
    table_of(vec![KindDecl::new(K, TABLE_RECORD, Shape::Table), turns])
}

pub(super) fn of_row(n: u64) -> RowKey {
    RowKey::new(TABLE_RECORD, format!("r{n:05}").into_bytes())
}

struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn header(&mut self, n: u64) -> Header {
        let seen = Mark::Seen {
            place: other_place(),
            written: Moment(5),
            level: 2,
        };
        let marks = match self.below(8) {
            0 => vec![Mark::Unknown],
            1 => vec![seen],
            _ => vec![],
        };
        (
            of_row(n),
            if self.below(4) == 0 {
                other_place()
            } else {
                place()
            },
            Moment(1 + self.below(3)),
            self.below(2) as u8,
            marks,
        )
    }

    fn frequency(&mut self) -> ByChannel {
        let large = if self.below(9) == 0 { 300 } else { 0 };
        [1 + self.below(4) as u32, large, 0, self.below(2) as u32]
    }

    /// A list as Memory writes it, with the words or without.
    fn list(&mut self, n: u64) -> Op {
        let header = self.header(n);
        let from = self.below(u64::from(TERMS)) as u8;
        let terms: Vec<Id> = (0..self.below(9) as u8)
            .map(|t| term((from + 3 * t) % TERMS))
            .collect();
        let frequency: Vec<ByChannel> = terms.iter().map(|_| self.frequency()).collect();
        let length = self.frequency();
        let edges = vec![(term(from), term(0)); self.below(2) as usize];
        let counted = (self.below(7) > 0).then_some(Counted { length, frequency });
        let key = encoded(&header.0);
        let readers = (self.below(6) == 0).then(|| Readers::level(1));
        let (at, sum) = (header.1, Some(total(length)));
        let body: ListBody = (header, terms, sum, edges, true, counted);
        let row = Row::new(TABLE_LIST, at, stamp(), bytes_of(&body)).with_readers(readers);
        Op::Put {
            key: RowKey::new(TABLE_LIST, key),
            row,
        }
    }

    fn posting(&mut self, n: u64) -> (RowKey, Row) {
        let header: Header = (of_row(n), place(), Moment(1 + self.below(4)), 0, vec![]);
        let key = [
            &term(self.below(u64::from(TERMS)) as u8).to_stored()[..],
            &encoded(&header.0),
        ]
        .concat();
        let body = bytes_of(&(&header, self.frequency(), [7u32, 0, 0, 0]));
        (
            RowKey::new(TABLE_POSTING, key),
            Row::new(TABLE_POSTING, place(), stamp(), body),
        )
    }

    fn document(&mut self, n: u64) -> (RowKey, Row) {
        let header: Header = (of_row(n), place(), Moment(1 + self.below(4)), 0, vec![]);
        let key = [
            partition_key(&TABLE_RECORD, &place(), 0, None),
            encoded(&header.0),
        ]
        .concat();
        let row = Row::new(
            TABLE_DOCUMENT,
            place(),
            stamp(),
            bytes_of(&(&header, self.frequency())),
        );
        (RowKey::new(TABLE_DOCUMENT, key), row)
    }

    /// The steps of one commit, of one row.
    fn steps(&mut self, view: &Snapshot) -> Vec<Op> {
        let n = self.below(ROWS);
        let put = |(key, row)| vec![Op::Put { key, row }];
        let delete = |key: RowKey| vec![Op::Delete { key }];
        // What a store makes of a list: one of its rows taken out by itself takes it apart.
        let made = |table: Name, at: u64| {
            let rows = view.scan(&table, b"");
            let found = rows
                .get(at as usize % rows.len().max(1))
                .map(|(key, _)| key.clone());
            found
                .map(|key| delete(RowKey::new(table, key)))
                .unwrap_or_default()
        };
        match self.below(24) {
            0..=9 => vec![self.list(n)],
            10 | 11 => delete(RowKey::new(TABLE_LIST, encoded(&of_row(n)))),
            12 | 13 => put(self.posting(n)),
            14 => put(self.document(n)),
            15 => made(TABLE_POSTING, self.below(1_000)),
            16 => made(TABLE_DOCUMENT, self.below(1_000)),
            17..=20 => {
                let kind = if self.below(2) == 0 { K } else { TURNS };
                put((of_row(n), Row::new(kind, place(), stamp(), vec![n as u8])))
            }
            21 => delete(of_row(n)),
            22 => put((
                RowKey::new(TABLE_HOLDERS, bytes_of(&of_row(n))),
                Row::new(K, place(), stamp(), vec![1]),
            )),
            _ => delete(RowKey::new(TABLE_HOLDERS, bytes_of(&of_row(n)))),
        }
    }
}

/// The document a posting is scored as: its row, when it was written, its length, its facet.
type First = (RowKey, Moment, ByChannel, Option<Facet>);
/// A posting as a search takes it: the row, when it was written, how often, in how long a text, in which facet, and
/// what it is scored as.
type Scored = (RowKey, Moment, ByChannel, ByChannel, Facet, First);

/// All that a reader sees of the words.
#[derive(Debug, PartialEq)]
struct Seen {
    rows: Vec<(RowKey, Row, Option<u64>)>,
    parts: Vec<Vec<(Vec<u8>, Row)>>,
    facets: BTreeMap<Facet, (Corpus, Vec<u64>, Vec<(u8, Impact, Newest)>)>,
    lots: Vec<Vec<Scored>>,
    witnesses: BTreeSet<(RowKey, bool)>,
    kinds: Vec<Vec<Name>>,
    walked: [(Name, u64); 3],
}

impl Seen {
    /// Told a part at a time: a whole one is too long to read.
    fn is(&self, other: &Seen, when: &str) {
        for (a, b) in self.rows.iter().zip(&other.rows) {
            assert_eq!(a, b, "{when}");
        }
        assert_eq!(self.rows.len(), other.rows.len(), "{when}");
        assert_eq!(self.parts, other.parts, "{when}");
        assert_eq!(self.facets, other.facets, "{when}");
        assert_eq!(self.lots, other.lots, "{when}");
        // Any posting of a document that has no word document stands for it: the form of before kept no order of them.
        let witnesses = |seen: &Seen| -> BTreeSet<(Vec<u8>, bool)> {
            let of = |(key, counts): &(RowKey, bool)| {
                (key.key[if *counts { 0 } else { TERM }..].to_vec(), *counts)
            };
            seen.witnesses.iter().map(of).collect()
        };
        assert_eq!(witnesses(self), witnesses(other), "{when}");
        assert_eq!(
            (&self.kinds, &self.walked),
            (&other.kinds, &other.walked),
            "{when}"
        );
    }
}

fn seen(store: &Store) -> Seen {
    let view = store.snapshot();
    let mut rows = Vec::new();
    for table in [TABLE_LIST, TABLE_DOCUMENT, TABLE_POSTING] {
        for (key, row) in view.scan(&table, b"") {
            let key = RowKey::new(table.clone(), key);
            assert_eq!(view.get(&key).as_ref(), Some(&row), "{key:?}");
            let seq = view.written_at(&key);
            rows.push((key, row, seq));
        }
    }
    let some = term(1).to_stored();
    let mut parts = vec![
        view.scan(&TABLE_POSTING, &some),
        view.scan(&TABLE_POSTING, &some[..2]),
    ];
    parts.push(view.scan(&TABLE_POSTING, &[&some[..], &encoded(&of_row(1))].concat()));
    parts.push(view.scan(&TABLE_LIST, &encoded(&of_row(1))[..18]));
    for at in [place(), other_place()] {
        parts.push(view.scan(&TABLE_DOCUMENT, &partition_key(&TABLE_RECORD, &at, 0, None)));
    }
    let index = view.word_index().expect("every index row reads");
    let (mut facets, mut lots, mut witnesses) = (BTreeMap::new(), Vec::new(), BTreeSet::new());
    for (facet, counts) in index.facets() {
        let (mut under, mut runs) = (Vec::new(), Vec::new());
        for n in 0..TERMS {
            under.push(counts.frequency(&term(n)));
            for run in counts.runs(&term(n)) {
                runs.extend(run.rows.map(|newest| (n, run.impact, newest)));
            }
        }
        facets.insert(facet.clone(), (counts.corpus().clone(), under, runs));
    }
    let (numbered, pages) = (index.numbered(), index.pages());
    let facet_of = |number: u32| {
        numbered
            .iter()
            .find(|(n, ..)| *n == number)
            .map(|(_, facet, _)| (*facet).clone())
    };
    for n in 0..TERMS {
        let (mut of_term, mut before) = (Vec::new(), None);
        for lot in index.lots(&term(n)) {
            for (document, packed) in lot.documents.iter().zip(lot.frequency.iter()) {
                assert!(before < Some(*document), "in the order of their documents");
                before = Some(*document);
                let (page, at) = (pages[*document as usize / PAGE], *document as usize % PAGE);
                let Some(facet) = facet_of(page.facet[at]) else {
                    continue;
                };
                let (row, written) = index.named(*document).expect("a document that stands");
                let frequency = if *packed == LARGE {
                    index.frequency_in(*document, &term(n))
                } else {
                    unpacked(*packed)
                };
                assert_eq!(frequency, index.frequency_in(*document, &term(n)));
                witnesses.insert(index.witness(*document).expect("a row stands for it"));
                let first = page.scored_as[at];
                let (of, when) = index
                    .named(first)
                    .expect("the document it is scored as stands");
                let (page_of, place_of) = (pages[first as usize / PAGE], first as usize % PAGE);
                let first = (
                    of,
                    when,
                    page_of.length[place_of],
                    facet_of(page_of.facet[place_of]),
                );
                of_term.push((row, written, frequency, page.length[at], facet, first));
            }
        }
        of_term.sort();
        lots.push(of_term);
    }
    let kinds = [place(), other_place()].map(|at| {
        index
            .kinds_at(&TABLE_RECORD, at)
            .into_iter()
            .cloned()
            .collect()
    });
    let words = store.now().rows.words;
    let walked = words.walked();
    assert!(words.unread().is_none());
    for (number, (page, at)) in (0..).zip(
        pages
            .iter()
            .flat_map(|page| (0..PAGE).map(move |at| (page, at))),
    ) {
        let stands = index.named(number).is_some();
        let empty = (page.facet[at], page.length[at], page.scored_as[at]) == (NO_FACET, [0; 4], 0);
        assert!(
            stands || empty,
            "nothing of document {number}, which has gone, is left"
        );
    }
    assert_eq!(
        walked.iter().map(|(_, n)| *n as usize).sum::<usize>(),
        words.rows()
    );
    assert!(view.fault().is_none(), "{:?}", view.fault());
    Seen {
        rows,
        parts,
        facets,
        lots,
        witnesses,
        kinds: kinds.into(),
        walked,
    }
}

/// The same commits on the store in memory and on the journal at `dir`; `acts` of them.
fn walk(seed: u64, acts: u64) {
    let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
    let mut draw = Draw(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let (whole, mut whole_w) = Store::open_in_memory();
    let (mut store, mut w) = open_at(dir.path(), &fk);
    let mut holders = false;
    for handle in [&mut whole_w, &mut w] {
        handle.set_kinds(&kinds(holders)).unwrap();
    }
    let (mut away, mut erased_at) = (false, 0);
    for act in 0..acts {
        let steps = draw.steps(&whole.snapshot());
        if !steps.is_empty() {
            ops(&mut whole_w, steps.clone()).unwrap();
            ops(&mut w, steps).unwrap();
        }
        match draw.below(40) {
            0 | 1 => drop(w.compact().unwrap()),
            // Commits go on while it is written; one of the next acts takes what it made.
            2..=6 => drop(w.compact_past_image_beside(0).unwrap()),
            7 | 8 => drop(w.finish_compaction().unwrap()),
            9 => {
                w.compact_erasing(erased_at).unwrap();
                erased_at = store.snapshot().seq();
            }
            10 | 11 => {
                drop((store, w));
                (store, w) = open_at(dir.path(), &fk);
                away = false;
            }
            12 => {
                holders = !holders;
                for handle in [&mut whole_w, &mut w] {
                    handle.set_kinds(&kinds(holders)).unwrap();
                }
            }
            13 if !away => away = w.let_go_of_word_index(1 << 20).is_ok(),
            14 if away => {
                w.make_word_index_again().unwrap();
                away = false;
            }
            15 => w.hold_pages_under([None, Some(0), Some(200_000)][draw.below(3) as usize]),
            _ => {}
        }
        if act % 5 == 0 {
            seen(&store).is(&seen(&whole), &format!("seed {seed} act {act}"));
        }
    }
    w.finish_compaction().unwrap();
    seen(&store).is(&seen(&whole), &format!("seed {seed} at the end"));
    drop((store, w));
    let (store, _w) = open_at(dir.path(), &fk);
    seen(&store).is(&seen(&whole), &format!("seed {seed} opened again"));
}

#[test]
fn words_on_a_file_read_as_the_words_in_memory_do() {
    std::thread::scope(|scope| {
        for seed in 0..6 {
            scope.spawn(move || walk(seed, 250));
        }
    });
}

/// `count` lists of rows from `first` on, each with the one term all share and two of its own.
pub(super) fn lists(first: u64, count: u64) -> Vec<Op> {
    let list = |n: u64| {
        let header: Header = (of_row(n), place(), Moment(n), 0, vec![]);
        let terms = vec![
            term(0),
            Id::of(P, &[b"own", &n.to_le_bytes()]),
            Id::of(P, &[b"some", &(n % 97).to_le_bytes()]),
        ];
        let counted = Counted {
            length: [3, 0, 0, 0],
            frequency: vec![[1, 0, 0, 0]; 3],
        };
        let key = encoded(&header.0);
        let body: ListBody = (header, terms, Some(3), vec![], true, Some(counted));
        Op::Put {
            key: RowKey::new(TABLE_LIST, key),
            row: Row::new(TABLE_LIST, place(), stamp(), bytes_of(&body)),
        }
    };
    (first..first + count).map(list).collect()
}

pub(super) fn words_file(store: &Store) -> crate::pages::file::FileName {
    store
        .now()
        .stand()
        .unwrap()
        .words
        .as_ref()
        .expect("a file of the words")
        .file
        .name()
}

#[test]
fn an_open_reads_no_document_and_a_term_of_many_stretches_is_whole() {
    let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
    let many = 2 * CHUNK as u64 + 100;
    let (store, mut w) = open_at(dir.path(), &fk);
    ops(&mut w, lists(0, many)).unwrap();
    w.compact().unwrap();
    assert_eq!(
        store.now().rows.words.docs().count(),
        0,
        "the documents written leave memory"
    );
    drop((store, w));
    let (store, mut w) = open_at(dir.path(), &fk);
    let now = store.now();
    assert!(now.rows.words.docs().next().is_none() && now.rows.words.dictionary.len() == 0);
    let (opened, pages) = (
        store.pages_held().unwrap().opened,
        now.stand().unwrap().words.as_ref().unwrap().file.pages(),
    );
    assert!(
        opened <= 2 && pages > 8,
        "the page of the sums alone: {opened} of {pages}"
    );
    let under = |store: &Store| {
        store
            .snapshot()
            .word_index()
            .unwrap()
            .lots(&term(0))
            .iter()
            .map(|lot| lot.documents.len() as u64)
            .sum::<u64>()
    };
    assert_eq!(under(&store), many);
    // One goes from each stretch, and some come: the next file holds neither hole nor double.
    let gone = [1, CHUNK as u64 + 1, many - 1].map(|n| Op::Delete {
        key: RowKey::new(TABLE_LIST, encoded(&of_row(n))),
    });
    ops(&mut w, gone.into()).unwrap();
    ops(&mut w, lists(many, 50)).unwrap();
    w.compact().unwrap();
    assert_eq!(under(&store), many - 3 + 50);
    assert_eq!(
        store
            .snapshot()
            .scan(&TABLE_POSTING, &term(0).to_stored())
            .len() as u64,
        many - 3 + 50
    );
}

#[test]
fn a_compaction_writes_the_words_again_only_when_they_changed_or_for_an_erase() {
    let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
    let (store, mut w) = open_at(dir.path(), &fk);
    ops(&mut w, lists(0, 40)).unwrap();
    w.compact().unwrap();
    let first = words_file(&store);
    commit(&mut w, put("a", "no word of it"));
    w.compact().unwrap();
    assert_eq!(words_file(&store), first);
    // What is written beside the writer stands over the file that stayed.
    commit(&mut w, put("b", "nor of this"));
    assert!(w.compact_past_image_beside(0).unwrap().is_none());
    ops(&mut w, lists(40, 1)).unwrap();
    w.finish_compaction().unwrap();
    assert_eq!(words_file(&store), first);
    assert_eq!(store.snapshot().scan(&TABLE_LIST, b"").len(), 41);
    w.compact().unwrap();
    let second = words_file(&store);
    assert_ne!(second, first);
    w.compact_erasing(store.snapshot().seq()).unwrap();
    assert_ne!(words_file(&store), second);
    assert!(!dir.path().join(second.on_disk()).exists());
}

/// The file of the words written again in place as `make` leaves its entries.
pub(super) fn rewritten(
    dir: &Path,
    fk: &Arc<FileKey>,
    name: crate::pages::file::FileName,
    make: impl Fn(&Slot, &mut Entry) -> bool,
) {
    rewritten_as(dir, fk, name, |slot, mut entry| {
        make(&slot, &mut entry).then_some((slot, entry))
    });
}

/// [`rewritten`], with each entry under the slot `make` gives it.
pub(super) fn rewritten_as(
    dir: &Path,
    fk: &Arc<FileKey>,
    name: crate::pages::file::FileName,
    make: impl Fn(Slot, Entry) -> Option<(Slot, Entry)>,
) {
    let files = FolderFiles::new(dir);
    let _lock = files.lock_writer().unwrap();
    let file = PageFile::open(&files, fk, name).unwrap();
    let entries: Vec<(Slot, Entry)> = file.ahead(&files, fk, None).map(Result::unwrap).collect();
    let mut entries = entries
        .into_iter()
        .filter_map(|(slot, entry)| make(slot, entry).map(Ok));
    let written = write_run(&files, fk, name, Packing::of(false), false, &mut entries).unwrap();
    put_in_place(&files, &written).unwrap();
}

#[test]
fn a_file_of_the_words_in_the_form_of_before_is_read_whole_and_written_in_pages_once() {
    for beside in [false, true] {
        let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
        let (whole, mut whole_w) = Store::open_in_memory();
        let (store, mut w) = open_at(dir.path(), &fk);
        let mut draw = Draw(77);
        for handle in [&mut whole_w, &mut w] {
            handle.set_kinds(&kinds(false)).unwrap();
        }
        let mut both = |w: &mut WriteHandle, n: u64| {
            for _ in 0..n {
                let steps = draw.steps(&whole.snapshot());
                if !steps.is_empty() {
                    ops(&mut whole_w, steps.clone()).unwrap();
                    ops(w, steps).unwrap();
                }
            }
        };
        both(&mut w, 200);
        w.compact().unwrap();
        let name = words_file(&store);
        drop((store, w));
        rewritten(dir.path(), &fk, name, |slot, _| {
            let of_before = [PART_ROWS, PART_WORD_GUARD, PART_WORD_KINDS].contains(&slot.part);
            of_before && slot.key != PAGED
        });

        let (store, mut w) = open_at(dir.path(), &fk);
        assert!(store.now().rows.words.base.is_none());
        seen(&store).is(&seen(&whole), "as it was");
        let done = if beside {
            assert!(w.compact_past_image_beside(u64::MAX).unwrap().is_none());
            both(&mut w, 60);
            w.finish_compaction().unwrap()
        } else {
            w.compact_past_image(u64::MAX).unwrap()
        };
        assert!(done.is_some(), "the next tick writes it");
        assert!(store.now().rows.words.base.is_some());
        seen(&store).is(&seen(&whole), "written again");
        assert!(w.compact_past_image(u64::MAX).unwrap().is_none(), "once");
        both(&mut w, 30);
        drop((store, w));
        let (store, _w) = open_at(dir.path(), &fk);
        assert!(store.now().rows.words.base.is_some());
        seen(&store).is(&seen(&whole), "opened again");
    }
}

#[test]
fn a_damaged_page_of_the_words_is_a_refusal_and_never_a_row_less() {
    for (part, table) in [(PART_ROWS, TABLE_LIST), (PART_WORD_DOC, TABLE_DOCUMENT)] {
        let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
        let (store, mut w) = open_at(dir.path(), &fk);
        ops(&mut w, lists(0, 3_000)).unwrap();
        w.compact().unwrap();
        let (name, now) = (words_file(&store), store.now());
        let file = &now.stand().unwrap().words.as_ref().unwrap().file;
        let at = file.place_of(file.page_from_part(part) + 1).unwrap().0;
        drop((now, store, w));
        let path = dir.path().join(name.on_disk());
        let flip = || {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes[at as usize + 40] ^= 1;
            std::fs::write(&path, bytes).unwrap();
        };
        flip();
        let (store, mut w) = open_at(dir.path(), &fk);
        let view = store.snapshot();
        assert!(view.scan(&table, b"").len() < 3_000);
        assert_eq!(view.fault().expect("the read is told").word, words::DAMAGED);
        // A write over documents that do not read is refused; one that reads none of them lands.
        if part == PART_WORD_DOC {
            assert_eq!(
                ops(&mut w, lists(0, 3_000)).unwrap_err().word,
                words::DAMAGED
            );
        }
        ops(&mut w, lists(3_000, 1)).unwrap();
        // And no file is written from what does not read.
        assert_eq!(
            w.compact_erasing(0)
                .expect_err("the words do not read")
                .word,
            words::DAMAGED
        );
        drop((view, store, w));
        flip();
        let (store, _w) = open_at(dir.path(), &fk);
        assert_eq!(store.snapshot().scan(&table, b"").len(), 3_001);
        assert!(store.snapshot().fault().is_none());
    }
}

#[test]
fn sums_that_do_not_read_refuse_the_open() {
    for part in [crate::pages::PART_WORD_META, crate::pages::PART_WORD_COLS] {
        let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
        let (store, mut w) = open_at(dir.path(), &fk);
        ops(&mut w, lists(0, 300)).unwrap();
        w.compact().unwrap();
        let name = words_file(&store);
        drop((store, w));
        rewritten(dir.path(), &fk, name, |slot, _| slot.part != part);
        let files = Arc::new(FolderFiles::new(dir.path()));
        let refused = (JOURNAL.open_on)(files, fk.clone(), BUILD)
            .err()
            .expect("no count is made up");
        assert_eq!(refused.word, words::DAMAGED);
    }
}

#[test]
fn a_reader_of_the_words_before_an_erase_is_told_that_its_moment_went() {
    let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
    let (store, mut w) = open_at(dir.path(), &fk);
    ops(&mut w, lists(0, 500)).unwrap();
    w.compact().unwrap();
    let reader = store.now().rows;
    let since = store.snapshot().seq();
    let erased = Id::of(P, &[b"own", &7u64.to_le_bytes()]);
    ops(
        &mut w,
        vec![Op::Delete {
            key: RowKey::new(TABLE_LIST, encoded(&of_row(7))),
        }],
    )
    .unwrap();
    w.compact_erasing(since).unwrap();
    assert!(reader.words.lots_of(&erased).is_empty());
    let why = reader
        .words
        .unread()
        .expect("the file is gone")
        .to_a_reader();
    assert_eq!(why.word, words::MOMENT_GONE);
    let now = store.snapshot();
    assert!(now.word_index().unwrap().lots(&erased).is_empty() && now.fault().is_none());
    let files = FolderFiles::new(dir.path());
    let unpacked = unpack(&files, &fk).unwrap();
    assert!(
        !unpacked.holds(&erased.to_stored()),
        "no file holds the erased term"
    );
}

#[test]
fn the_pages_of_the_words_held_never_pass_the_number() {
    let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
    let (store, mut w) = open_at(dir.path(), &fk);
    ops(&mut w, lists(0, 6_000)).unwrap();
    w.compact().unwrap();
    let most = 1 << 20;
    w.hold_pages_under(Some(most));
    let ask = || {
        let view = store.snapshot();
        let index = view.word_index().unwrap();
        for n in 0..97u64 {
            let lots = index.lots(&Id::of(P, &[b"some", &n.to_le_bytes()]));
            let rows: BTreeSet<RowKey> = lots
                .iter()
                .flat_map(|lot| lot.documents.iter())
                .map(|n| index.named(*n).unwrap().0)
                .collect();
            assert_eq!(
                rows,
                (0..6_000).filter(|row| row % 97 == n).map(of_row).collect()
            );
        }
        assert!(view.fault().is_none());
    };
    ask();
    let held = store.pages_held().unwrap();
    assert!(held.held() <= most && held.let_go > 0, "{held:?}");
}

#[test]
fn a_stretch_of_postings_reads_as_it_was_written_or_not_at_all() {
    let (documents, frequency) = (
        vec![3, 4, 400, u32::MAX - 1],
        vec![1, LARGE, 0x0102_0304, 0],
    );
    let plain = chunk_plain(&documents, &frequency, true);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    assert_eq!(chunk_read(&plain, &mut a, &mut b), Ok(true));
    assert_eq!((&a, &b), (&documents, &frequency));
    assert!(
        chunk_read(&plain, &mut a, &mut b).is_err(),
        "numbers that do not grow"
    );
    for cut in 0..plain.len() {
        assert!(chunk_read(&plain[..cut], &mut Vec::new(), &mut Vec::new()).is_err());
    }
}
