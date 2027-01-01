//! What the file of the words must never do: hold on to anything of a document that went, be read as less than it
//! holds, or be carried over where its parts do not agree. Each file here is either one page that does not open, or
//! one whose pages all open and say something that another part of it denies.

use super::paged::{CHUNK, Meta, columns_plain, columns_read};
use super::paged_tests::*;
use super::*;
use crate::pages::file::{Entry, FileName, Held, Slot};
use crate::pages::{PART_ROWS, PART_WORD_BY_ROW, PART_WORD_COLS, PART_WORD_DOC, PART_WORD_LOTS, PART_WORD_META};
use crate::tests::*;
use crate::*;
use core_base::register::Refusal;
use core_rows::words::Counted;
use core_secret::FileKey;
use std::cell::{Cell, RefCell};
use std::path::Path;
use tempfile::TempDir;

/// A list of row `n` whose text is as long as `length`, with the terms of [`lists`].
fn list_of(n: u64, length: ByChannel, marks: Vec<Mark>) -> Op {
    let header: Header = (of_row(n), place(), Moment(n), 0, marks);
    let counted = Counted { length, frequency: vec![[1, 0, 0, 0]; 2] };
    let (key, terms) = (encoded(&header.0), vec![term(0), Id::of(P, &[b"own", &n.to_le_bytes()])]);
    let body: ListBody = (header, terms, Some(total(length)), vec![], true, Some(counted));
    Op::Put { key: RowKey::new(TABLE_LIST, key), row: Row::new(TABLE_LIST, place(), stamp(), bytes_of(&body)) }
}

fn gone(n: u64) -> Op {
    Op::Delete { key: RowKey::new(TABLE_LIST, encoded(&of_row(n))) }
}

struct Bench {
    dir: TempDir,
    fk: Arc<FileKey>,
    open: Option<(Store, WriteHandle)>,
}

impl Bench {
    fn new(steps: Vec<Op>) -> Bench {
        let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
        let open = Some(open_at(dir.path(), &fk));
        let mut bench = Bench { dir, fk, open };
        bench.write(steps).unwrap();
        bench
    }

    fn compacted(steps: Vec<Op>) -> Bench {
        let mut bench = Bench::new(steps);
        bench.w().compact().unwrap();
        bench
    }

    fn store(&self) -> &Store {
        &self.open.as_ref().unwrap().0
    }

    fn w(&mut self) -> &mut WriteHandle {
        &mut self.open.as_mut().unwrap().1
    }

    fn write(&mut self, steps: Vec<Op>) -> Result<Committed, Refusal> {
        ops(self.w(), steps)
    }

    fn erase(&mut self) {
        let since = self.store().snapshot().seq();
        self.w().compact_erasing(since).unwrap();
    }

    fn reopen(&mut self) {
        self.open = None;
        self.open = Some(open_at(self.dir.path(), &self.fk));
    }

    fn name(&self) -> FileName {
        words_file(self.store())
    }

    /// The file of the words is written again in place as `make` leaves it, and the store is opened on it.
    fn rewrite(&mut self, make: impl Fn(&Slot, &mut Entry) -> bool) {
        let name = self.name();
        self.open = None;
        rewritten(self.dir.path(), &self.fk, name, make);
        self.open = Some(open_at(self.dir.path(), &self.fk));
    }

    /// One bit of the page that holds `slot` of the file of the words turns, and the store is opened on it.
    fn damage(&mut self, slot: &Slot) {
        let (name, now) = (self.name(), self.store().now());
        let file = &now.stand().unwrap().words.as_ref().unwrap().file;
        let (at, len) = file.place_of(file.page_from(slot)).unwrap();
        drop(now);
        self.open = None;
        flip(&self.dir.path().join(name.on_disk()), at as usize + len / 2);
        self.open = Some(open_at(self.dir.path(), &self.fk));
    }

    /// What a read of a new moment notes.
    fn fault_of<T>(&self, read: impl Fn(&Snapshot) -> T) -> Option<Refusal> {
        let view = self.store().snapshot();
        assert!(view.fault().is_none());
        read(&view);
        view.fault()
    }

    fn compaction_refused(&mut self) {
        assert_eq!(self.w().compact_erasing(0).expect_err("it does not agree").word, words::DAMAGED);
    }
}

fn flip(path: &Path, at: usize) {
    let mut bytes = std::fs::read(path).unwrap();
    bytes[at] ^= 1;
    std::fs::write(path, bytes).unwrap();
}

fn damaged_by(refused: Option<Refusal>) {
    assert_eq!(refused.expect("it is told").word, words::DAMAGED);
}

fn own(part: u8, key: impl AsRef<[u8]>) -> Slot {
    super::paged::own(part, key.as_ref().to_vec())
}

fn doc_slot(number: u32) -> Slot {
    own(PART_WORD_DOC, number.to_be_bytes())
}

fn bytes(entry: &mut Entry) -> &mut Vec<u8> {
    match &mut entry.held {
        Held::Bytes(bytes) => bytes,
        _ => panic!("an entry of bytes"),
    }
}

// ---------------------------------------------------------------------------------------------
// What went leaves nothing
// ---------------------------------------------------------------------------------------------

type AtPlace = (u32, ByChannel, u32);

/// The facet, the length and the first document at place `number`, as the file holds them and as the index gives them.
fn places(bench: &Bench, number: usize) -> [AtPlace; 2] {
    let at = |page: &Page| (page.facet[number % PAGE], page.length[number % PAGE], page.scored_as[number % PAGE]);
    let now = bench.store().now();
    let stand = now.stand().unwrap();
    let file = &stand.words.as_ref().expect("a file of the words").file;
    let slot = own(PART_WORD_COLS, (number as u32 / PAGE as u32).to_be_bytes());
    let all = file.ahead(stand.files.as_ref(), &stand.key, None).map(Result::unwrap);
    let (_, mut entry) = all.into_iter().find(|(of, _)| *of == slot).expect("its page of the columns");
    let view = bench.store().snapshot();
    let pages = view.word_index().unwrap().pages();
    [at(&columns_read(bytes(&mut entry)).unwrap()), at(pages[number / PAGE])]
}

const GONE: ByChannel = [7, 11, 13, 17];
const UNKNOWN: ByChannel = [5, 6, 7, 8];
const NOTHING: AtPlace = (NO_FACET, [0; 4], 0);

/// Document 0 stays; 1 is the one that goes; 2 is of an unknown source: it counts in no facet, and stands.
fn three() -> Vec<Op> {
    vec![list_of(0, [3, 0, 0, 0], vec![]), list_of(1, GONE, vec![]), list_of(2, UNKNOWN, vec![Mark::Unknown])]
}

fn nothing_is_left(bench: &mut Bench, when: &str) {
    for when in [when.to_string(), format!("{when}, opened again")] {
        assert_eq!(places(bench, 1), [NOTHING; 2], "{when}");
        assert_eq!(places(bench, 2), [(NO_FACET, UNKNOWN, 2); 2], "{when}: a document that stands");
        assert_eq!(places(bench, 0).map(|(_, length, first)| (length, first)), [([3, 0, 0, 0], 0); 2], "{when}");
        bench.reopen();
    }
}

#[test]
fn a_document_that_went_leaves_no_length_and_no_link_in_the_columns() {
    let mut bench = Bench::new(three());
    bench.write(vec![gone(1)]).unwrap();
    bench.erase();
    nothing_is_left(&mut bench, "erased from memory");

    let mut bench = Bench::compacted(three());
    assert_eq!(places(&bench, 1).map(|(_, length, first)| (length, first)), [(GONE, 1); 2], "it was there");
    bench.write(vec![gone(1)]).unwrap();
    bench.erase();
    nothing_is_left(&mut bench, "erased from the file");

    let mut bench = Bench::compacted(three());
    bench.write(vec![list_of(1, [1, 0, 0, 0], vec![])]).unwrap();
    bench.erase();
    assert_eq!(places(&bench, 3).map(|(_, length, _)| length), [[1, 0, 0, 0]; 2]);
    nothing_is_left(&mut bench, "another list in its place");

    let mut bench = Bench::compacted(three());
    bench.write(vec![gone(1)]).unwrap();
    bench.w().compact().unwrap();
    nothing_is_left(&mut bench, "after a compaction that erases nothing");
    bench.erase();
    nothing_is_left(&mut bench, "and then an erase");

    let mut bench = Bench::compacted(three());
    assert!(bench.w().compact_past_image_beside(0).unwrap().is_none());
    bench.write(vec![gone(1)]).unwrap();
    bench.w().finish_compaction().unwrap();
    bench.erase();
    nothing_is_left(&mut bench, "it went while a file was written");
}

#[test]
fn what_an_older_build_left_in_the_columns_goes_with_the_next_file() {
    let mut bench = Bench::compacted(three());
    bench.write(vec![gone(1)]).unwrap();
    bench.w().compact().unwrap();
    bench.rewrite(|slot, entry| {
        if slot.part == PART_WORD_COLS {
            let mut page = columns_read(bytes(entry)).unwrap();
            (page.length[1], page.scored_as[1]) = (GONE, 1);
            *bytes(entry) = columns_plain(&page);
        }
        true
    });
    assert_eq!(places(&bench, 1), [(NO_FACET, GONE, 1); 2]);
    bench.erase();
    nothing_is_left(&mut bench, "no word changed since");
}

#[test]
fn when_the_last_document_went_its_numbers_begin_again() {
    let mut bench = Bench::compacted(three());
    bench.write((0..3).map(gone).collect()).unwrap();
    bench.erase();
    let now = bench.store().now();
    assert!(now.stand().unwrap().words.is_none(), "no word, no file of them");
    assert!(now.rows.words.next == 0 && now.rows.words.columns.iter().next().is_none());
    drop(now);
    bench.write(three()).unwrap();
    bench.write(vec![gone(1)]).unwrap();
    bench.erase();
    nothing_is_left(&mut bench, "written again");
}

// ---------------------------------------------------------------------------------------------
// A count is whole or says that it is not
// ---------------------------------------------------------------------------------------------

#[test]
fn a_whole_count_over_a_document_that_does_not_read_tells_no_number_of_the_words() {
    let mut bench = Bench::new(lists(0, 3_000));
    commit(bench.w(), put("a", "a row of no word"));
    bench.w().compact().unwrap();
    let whole = bench.store().snapshot().whole_count(&|| true).unwrap();
    assert!(whole.is_whole());
    assert_eq!(whole.made_again[&TABLE_LIST], Ok(3_000));
    assert_eq!(whole.made_again[&TABLE_POSTING], Ok(9_000));
    bench.damage(&doc_slot(2_500));

    let mark = bench.store().unread_so_far();
    let view = bench.store().snapshot();
    let told = view.whole_count(&|| true).unwrap();
    assert!(!told.is_whole());
    for table in [TABLE_LIST, TABLE_DOCUMENT, TABLE_POSTING] {
        assert_eq!(told.made_again[&table].as_ref().unwrap_err().word, words::DAMAGED, "{table:?}");
    }
    assert!(!whole.tables.is_empty());
    assert_eq!(told.tables, whole.tables, "the tables of no word keep their numbers");
    assert!(view.fault().is_none() && bench.store().unread_since(mark).is_none(), "told here alone");
}

#[test]
fn a_whole_count_stops_in_the_words_and_tells_nothing_of_a_moment_an_erase_let_go() {
    let bench = RefCell::new(Bench::compacted(lists(0, 5_000)));
    let view = bench.borrow().store().snapshot();
    let looks = Cell::new(0);
    let asked = || looks.replace(looks.get() + 1);
    assert!(view.whole_count(&|| asked() < 1_000).unwrap().is_whole());
    let all = looks.replace(0);
    assert!(all > 4, "it is asked while it walks the documents: {all}");
    for most in 0..all {
        looks.set(0);
        assert_eq!(view.whole_count(&|| asked() < most), None, "stopped at look {most} of {all}");
    }
    for at in [2, all - 1] {
        let view = bench.borrow().store().snapshot();
        looks.set(0);
        let told = view.whole_count(&|| {
            if asked() == at {
                bench.borrow_mut().erase();
            }
            true
        });
        let told = told.unwrap();
        let none = told.made_again.values().all(|count| count.as_ref().is_err_and(|why| why.word == words::MOMENT_GONE));
        assert!(none && !told.is_whole(), "erased at look {at}: {told:?}");
        assert!(told.unread.iter().any(|tables| tables.from.is_none() && tables.to.is_none()));
    }
}

#[test]
fn a_copy_with_a_cell_of_its_own_reads_the_words_again_and_is_told_too() {
    let mut bench = Bench::compacted(lists(0, 3_000));
    bench.damage(&doc_slot(2_500));
    let view = bench.store().snapshot();
    let some = view.raw_rows().count();
    damaged_by(view.fault());
    let copy = view.with_isolated_fault();
    assert!(copy.fault().is_none(), "nothing was read from it yet");
    assert_eq!(copy.raw_rows().count(), some);
    damaged_by(copy.fault());
}

// ---------------------------------------------------------------------------------------------
// A write over what does not read
// ---------------------------------------------------------------------------------------------

/// A word document of row `n` that comes as a row of its own.
fn document_of(n: u64, length: ByChannel) -> (RowKey, Row) {
    let header: Header = (of_row(n), place(), Moment(n), 0, vec![]);
    let key = [partition_key(&TABLE_RECORD, &place(), 0, None), encoded(&header.0)].concat();
    (RowKey::new(TABLE_DOCUMENT, key), Row::new(TABLE_DOCUMENT, place(), stamp(), bytes_of(&(&header, length))))
}

#[test]
fn a_kept_word_document_whose_count_does_not_read_is_refused_and_no_count_goes_below_nought() {
    let row = 9_000;
    let steps = || {
        let (key, row) = document_of(row, [4, 0, 0, 0]);
        [lists(0, 3_000), vec![Op::Put { key, row }]].concat()
    };
    let (by_row, doc) = (own(PART_WORD_BY_ROW, encoded(&of_row(row))), doc_slot(3_000));
    let refused = |bench: &mut Bench, when: &str| {
        assert_eq!(bench.store().now().rows.words.unusable, 0);
        let (key, again) = document_of(row, [5, 0, 0, 0]);
        let steps = [Op::Put { key: key.clone(), row: again }, Op::Delete { key }];
        for step in steps {
            assert_eq!(bench.write(vec![step]).expect_err(when).word, words::DAMAGED, "{when}");
        }
        assert_eq!(bench.store().now().rows.words.unusable, 0, "{when}");
    };
    for slot in [&by_row, &doc] {
        let mut bench = Bench::compacted(steps());
        bench.damage(slot);
        refused(&mut bench, "its page does not open");
        let mut bench = Bench::compacted(steps());
        bench.rewrite(|of, _| of != slot);
        refused(&mut bench, "its entry is not there");
    }
    let mut bench = Bench::compacted(steps());
    bench.write(vec![Op::Delete { key: document_of(row, [0; 4]).0 }]).unwrap();
}

// ---------------------------------------------------------------------------------------------
// Parts of the file that do not agree
// ---------------------------------------------------------------------------------------------

/// Deletes of row 5 are refused, and no file is written of such words.
fn refused_to_write(bench: &mut Bench) {
    assert_eq!(bench.write(vec![gone(5)]).expect_err("it is not all there").word, words::DAMAGED);
    assert_eq!(bench.write(lists(5, 1)).expect_err("it is not all there").word, words::DAMAGED);
    bench.compaction_refused();
}

#[test]
fn documents_of_a_row_named_twice_or_past_the_last_are_damage() {
    let slot = own(PART_WORD_BY_ROW, encoded(&of_row(5)));
    for numbers in [vec![5u32, 5], vec![6, 5], vec![5, 40], vec![]] {
        let mut bench = Bench::compacted(lists(0, 40));
        bench.rewrite(|of, entry| {
            if *of == slot {
                *bytes(entry) = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
            }
            true
        });
        refused_to_write(&mut bench);
    }
}

#[test]
fn a_row_or_a_document_that_another_part_names_and_that_is_not_there_is_damage() {
    let (key, list) = (encoded(&of_row(5)), RowKey::new(TABLE_LIST, encoded(&of_row(5))));
    let list_slot = Slot { part: PART_ROWS, table: TABLE_LIST, key: key.clone() };
    for lacks in [doc_slot(5), own(PART_WORD_BY_ROW, &key), list_slot.clone()] {
        let mut bench = Bench::compacted(lists(0, 40));
        bench.rewrite(|slot, _| *slot != lacks);
        if lacks != list_slot {
            refused_to_write(&mut bench);
        } else {
            bench.compaction_refused();
        }
    }
    let mut bench = Bench::compacted(lists(0, 40));
    bench.rewrite(|slot, _| *slot != doc_slot(5));
    damaged_by(bench.fault_of(|view| view.scan(&TABLE_DOCUMENT, b"")));
    damaged_by(bench.fault_of(|view| view.scan(&TABLE_POSTING, &term(0).to_stored())));
    damaged_by(bench.fault_of(|view| view.word_index().unwrap().named(5)));
    damaged_by(bench.fault_of(|view| {
        let index = view.word_index().unwrap();
        index.facets().map(|(_, counts)| counts.runs(&term(0)).len()).sum::<usize>()
    }));
    assert!(!bench.store().snapshot().whole_count(&|| true).unwrap().is_whole());
    // What was never there is no damage.
    let quiet = bench.fault_of(|view| {
        assert!(view.get(&RowKey::new(TABLE_LIST, encoded(&of_row(999)))).is_none());
        assert!(view.word_index().unwrap().named(1_000).is_none());
        assert!(view.get(&list).is_some());
    });
    assert_eq!(quiet, None);

    // A list that another row's key names is not given as that row's.
    let mut bench = Bench::compacted(lists(0, 40));
    bench.rewrite(|slot, entry| {
        if let (true, Held::Row(row)) = (*slot == list_slot, &mut entry.held) {
            row.body.pop();
        }
        true
    });
    damaged_by(bench.fault_of(|view| view.get(&list)));
    damaged_by(bench.fault_of(|view| view.scan(&TABLE_LIST, b"")));
}

#[test]
fn a_posting_of_its_own_that_no_document_names_is_damage() {
    let header: Header = (of_row(5), place(), Moment(1), 0, vec![]);
    let key = [&term(1).to_stored()[..], &encoded(&header.0)].concat();
    let body = bytes_of(&(&header, [1u32, 0, 0, 0], [7u32, 0, 0, 0]));
    let (key, row) = (RowKey::new(TABLE_POSTING, key), Row::new(TABLE_POSTING, place(), stamp(), body));
    let mut bench = Bench::compacted([lists(100, 40), vec![Op::Put { key: key.clone(), row }]].concat());
    let by_row = own(PART_WORD_BY_ROW, encoded(&of_row(5)));
    bench.rewrite(|slot, _| *slot != by_row);
    damaged_by(bench.fault_of(|view| view.get(&key)));
    assert_eq!(bench.write(vec![Op::Delete { key }]).expect_err("it stands").word, words::DAMAGED);
    bench.compaction_refused();
}

#[test]
fn a_number_that_does_not_read_is_not_carried_over() {
    for number in [vec![0, 0, 0, 39, 0], 40u32.to_be_bytes().to_vec()] {
        let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
        let (store, mut w) = open_at(dir.path(), &fk);
        ops(&mut w, lists(0, 40)).unwrap();
        w.compact().unwrap();
        let name = words_file(&store);
        drop((store, w));
        rewritten_as(dir.path(), &fk, name, |slot, entry| {
            let slot = if slot == doc_slot(39) { own(PART_WORD_DOC, &number) } else { slot };
            Some((slot, entry))
        });
        let (_store, mut w) = open_at(dir.path(), &fk);
        assert_eq!(w.compact_erasing(0).expect_err("no such number").word, words::DAMAGED);
    }
}

#[test]
fn postings_without_a_stretch_or_behind_their_end_are_damage() {
    let chunk = |n: u32| own(PART_WORD_LOTS, [&term(0).to_stored()[..], &n.to_be_bytes()].concat());
    let many = || {
        let mut bench = Bench::compacted(lists(0, 2 * CHUNK as u64 + 100));
        // One goes, so the term is written again and not carried over.
        bench.write(vec![gone(7)]).unwrap();
        bench
    };
    for (lacks, reads) in [(0, true), (1, false), (2, false)] {
        for changed in [false, true] {
            let mut bench = if changed { many() } else { Bench::compacted(lists(0, 2 * CHUNK as u64 + 100)) };
            bench.rewrite(|slot, _| *slot != chunk(lacks));
            let told = bench.fault_of(|view| view.word_index().unwrap().lots(&term(0)).len());
            // A term whose first stretch is not there reads as one that no row holds; no file is written of it.
            assert_eq!(told.is_none(), reads, "without stretch {lacks}");
            bench.compaction_refused();
        }
    }
    // The stretch in the middle says it is the last.
    let mut bench = many();
    bench.rewrite(|slot, entry| {
        if *slot == chunk(1) {
            bytes(entry)[0] = 0;
        }
        true
    });
    bench.compaction_refused();
}

#[test]
fn sums_and_columns_that_do_not_agree_refuse_the_open() {
    let edited_meta = |edit: &dyn Fn(&mut Meta)| {
        let bench = Bench::compacted(lists(0, 300));
        refuses_the_open(bench, |slot, entry| {
            if slot.part == PART_WORD_META {
                let mut meta: Meta = postcard::from_bytes(bytes(entry)).unwrap();
                edit(&mut meta);
                *bytes(entry) = bytes_of(&meta);
            }
        });
    };
    edited_meta(&|meta| {
        let (number, facet, sum) = &meta.facets[0];
        let again = (*number, facet.clone(), sum.clone());
        meta.facets.push(again);
    });
    edited_meta(&|meta| {
        let (number, facet, sum) = &meta.facets[0];
        let again = (*number + 1, facet.clone(), sum.clone());
        meta.facets.push(again);
        meta.next_facet += 1;
    });
    edited_meta(&|meta| meta.next_facet = 0);
    edited_meta(&|meta| meta.facets[0].2.docs -= 1);
    edited_meta(&|meta| meta.facets[0].2.corpus.length[0] += 1);
    edited_meta(&|meta| meta.standing = 301);
    edited_meta(&|meta| meta.lists = 301);

    let edited_columns = |edit: &dyn Fn(&mut Page)| {
        let bench = Bench::compacted(lists(0, 300));
        refuses_the_open(bench, |slot, entry| {
            if slot.part == PART_WORD_COLS && slot.key == 1u32.to_be_bytes() {
                let mut page = columns_read(bytes(entry)).unwrap();
                edit(&mut page);
                *bytes(entry) = columns_plain(&page);
            }
        });
    };
    edited_columns(&|page| page.facet[3] = 77);
    edited_columns(&|page| page.facet[3] = NO_FACET);
    edited_columns(&|page| page.length[3] = [4, 0, 0, 0]);
    edited_columns(&|page| page.scored_as[3] = 300);
    edited_columns(&|page| page.scored_as[3] = u32::MAX);
    edited_columns(&|page| (page.scored_as[3], page.scored_as[4]) = (260, 259));
    edited_columns(&|page| page.length[200] = [1, 0, 0, 0]);
}

fn refuses_the_open(bench: Bench, edit: impl Fn(&Slot, &mut Entry)) {
    let (name, Bench { dir, fk, open }) = (bench.name(), bench);
    drop(open);
    rewritten(dir.path(), &fk, name, |slot, entry| {
        edit(slot, entry);
        true
    });
    let files = Arc::new(FolderFiles::new(dir.path()));
    let refused = (JOURNAL.open_on)(files, fk, BUILD).err().expect("they do not agree");
    assert_eq!(refused.word, words::DAMAGED);
}

// ---------------------------------------------------------------------------------------------
// The memory a write takes
// ---------------------------------------------------------------------------------------------

#[test]
fn a_term_of_every_document_is_written_again_with_two_stretches_of_it_in_memory() {
    let many = 5 * CHUNK as u64 + 10;
    let mut bench = Bench::compacted(lists(0, many));
    // One goes from the first stretch, a whole stretch goes, and as many as fill one and more come.
    let lost = |n: u64| n == 3 || (2 * CHUNK as u64..3 * CHUNK as u64).contains(&n);
    bench.write((0..many).filter(|n| lost(*n)).map(gone).collect()).unwrap();
    bench.write(lists(many, CHUNK as u64 + 500)).unwrap();
    let words = bench.store().now().rows.words.to_write();
    assert!(words.written().capacity() < 2 * CHUNK, "room for the lists in memory and not for all there are");

    let (mut run, mut documents, mut frequency, mut stretches) = (words.lots(), Vec::new(), Vec::new(), 0);
    while let Some(next) = run.next() {
        assert!(run.held() <= 2 * CHUNK, "{} postings held", run.held());
        let (slot, mut entry) = next.unwrap();
        if slot.key.starts_with(&term(0).to_stored()) {
            let more = super::paged::chunk_read(bytes(&mut entry), &mut documents, &mut frequency).unwrap();
            stretches += 1;
            let left = many - 1 - CHUNK as u64 + CHUNK as u64 + 500;
            assert_eq!(more, (documents.len() as u64) < left);
            assert!(!more || documents.len().is_multiple_of(CHUNK), "every stretch but the last is full");
        }
    }
    let stand: Vec<u32> = (0..(many + CHUNK as u64 + 500) as u32).filter(|n| !lost(u64::from(*n))).collect();
    assert_eq!((documents, stretches), (stand.clone(), stand.len().div_ceil(CHUNK)));
    assert!(words.unread().is_none());
    bench.erase();
    let view = bench.store().snapshot();
    let under: usize = view.word_index().unwrap().lots(&term(0)).iter().map(|lot| lot.documents.len()).sum();
    assert_eq!(under, stand.len());
}

// ---------------------------------------------------------------------------------------------
// How far an erase reaches
// ---------------------------------------------------------------------------------------------

/// The moments a store lent are let go by its erase, what they had read before it too. A store opened by itself
/// beside the writer has an epoch and a cache of its own: it is told when it next reads the file that went, and what
/// it holds in memory already it may still give, until it is opened again.
#[test]
fn an_erase_lets_go_every_moment_of_its_store_and_reaches_another_open_at_its_next_read() {
    let mut bench = Bench::compacted(lists(0, 500));
    let own_term = |n: u64| Id::of(P, &[b"own", &n.to_le_bytes()]);
    let found = |view: &Snapshot, n: u64| view.word_index().map_or(0, |index| index.lots(&own_term(n)).len());
    let (folder, key) = (bench.dir.path().to_path_buf(), bench.fk.clone());
    let beside = || {
        let files = Arc::new(FolderFiles::new(&folder));
        let relaxed = Relaxed { second_reader: true, ..Relaxed::default() };
        match Store::open_on_as(files, key.clone(), BUILD, relaxed).unwrap() {
            OpenedAs::Reader(store) => store,
            OpenedAs::Writer(..) => panic!("the writer is open"),
        }
    };
    let (warm, cold) = (bench.store().snapshot(), bench.store().snapshot());
    let (other_warm, other_cold) = (beside(), beside());
    let other = other_warm.snapshot();
    assert_eq!((found(&warm, 7), found(&other, 7)), (1, 1));
    bench.write(vec![gone(7)]).unwrap();
    bench.erase();

    for (view, when) in [(&warm, "it had read the term"), (&cold, "it had read nothing")] {
        assert_eq!(found(view, 7), 0, "{when}");
        assert_eq!(view.fault().expect(when).word, words::MOMENT_GONE, "{when}");
    }
    // The bound, as it is: this open holds the page in its own cache.
    assert_eq!(found(&other, 7), 1);
    assert!(other.fault().is_none());
    let other = other_cold.snapshot();
    assert_eq!(found(&other, 7), 0);
    assert_eq!(other.fault().expect("the file went").word, words::MOMENT_GONE);
    drop((other_warm, other_cold));
    let again = beside().snapshot();
    assert_eq!((found(&again, 7), found(&again, 8)), (0, 1));
    assert!(again.fault().is_none());
}
