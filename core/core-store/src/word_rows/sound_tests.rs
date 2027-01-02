//! What the file of the words must never do: hold on to anything of a document that went, be read as less than it
//! holds, or be carried over where its parts do not agree. Each file here is either one page that does not open, or
//! one whose pages all open and say something that another part of it denies.

use super::paged::{
    CHUNK, Meta, PAGED, PAGED_V2, PAGED_V3, ToldPlain, columns_plain, columns_read,
};
use super::paged_tests::*;
use super::*;
use crate::pages::file::{Entry, FileName, Held, Slot};
use crate::pages::{
    PART_ROWS, PART_WORD_BY_ROW, PART_WORD_COLS, PART_WORD_DOC, PART_WORD_KINDS, PART_WORD_LOTS,
    PART_WORD_META,
};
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
    let counted = Counted {
        length,
        frequency: vec![[1, 0, 0, 0]; 2],
    };
    let (key, terms) = (
        encoded(&header.0),
        vec![term(0), Id::of(P, &[b"own", &n.to_le_bytes()])],
    );
    let body: ListBody = (
        header,
        terms,
        Some(total(length)),
        vec![],
        true,
        Some(counted),
    );
    Op::Put {
        key: RowKey::new(TABLE_LIST, key),
        row: Row::new(TABLE_LIST, place(), stamp(), bytes_of(&body)),
    }
}

fn gone(n: u64) -> Op {
    Op::Delete {
        key: RowKey::new(TABLE_LIST, encoded(&of_row(n))),
    }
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

    fn named(self) -> (FileName, Bench) {
        (self.name(), self)
    }

    /// The file of the words is written again in place as `make` leaves it, and the store is opened on it.
    fn rewrite(&mut self, make: impl Fn(&Slot, &mut Entry) -> bool) {
        self.rewrite_file(self.name(), make);
    }

    fn rewrite_file(&mut self, name: FileName, make: impl Fn(&Slot, &mut Entry) -> bool) {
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
        assert_eq!(
            self.w()
                .compact_erasing(0)
                .expect_err("it does not agree")
                .word,
            words::DAMAGED
        );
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
    let at = |page: &Page| {
        (
            page.facet[number % PAGE],
            page.length[number % PAGE],
            page.scored_as[number % PAGE],
        )
    };
    let now = bench.store().now();
    let stand = now.stand().unwrap();
    let file = &stand.words.as_ref().expect("a file of the words").file;
    let slot = own(PART_WORD_COLS, (number as u32 / PAGE as u32).to_be_bytes());
    let all = file
        .ahead(stand.files.as_ref(), &stand.key, None)
        .map(Result::unwrap);
    let (_, mut entry) = all
        .into_iter()
        .find(|(of, _)| *of == slot)
        .expect("its page of the columns");
    let view = bench.store().snapshot();
    let pages = view.word_index().unwrap().pages();
    [
        at(&columns_read(bytes(&mut entry)).unwrap()),
        at(pages[number / PAGE]),
    ]
}

const GONE: ByChannel = [7, 11, 13, 17];
const UNKNOWN: ByChannel = [5, 6, 7, 8];
const NOTHING: AtPlace = (NO_FACET, [0; 4], 0);

/// Document 0 stays; 1 is the one that goes; 2 is of an unknown source: it counts in no facet, and stands.
fn three() -> Vec<Op> {
    vec![
        list_of(0, [3, 0, 0, 0], vec![]),
        list_of(1, GONE, vec![]),
        list_of(2, UNKNOWN, vec![Mark::Unknown]),
    ]
}

fn nothing_is_left(bench: &mut Bench, when: &str) {
    for when in [when.to_string(), format!("{when}, opened again")] {
        assert_eq!(places(bench, 1), [NOTHING; 2], "{when}");
        assert_eq!(
            places(bench, 2),
            [(NO_FACET, UNKNOWN, 2); 2],
            "{when}: a document that stands"
        );
        assert_eq!(
            places(bench, 0).map(|(_, length, first)| (length, first)),
            [([3, 0, 0, 0], 0); 2],
            "{when}"
        );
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
    assert_eq!(
        places(&bench, 1).map(|(_, length, first)| (length, first)),
        [(GONE, 1); 2],
        "it was there"
    );
    bench.write(vec![gone(1)]).unwrap();
    bench.erase();
    nothing_is_left(&mut bench, "erased from the file");

    let mut bench = Bench::compacted(three());
    bench.write(vec![list_of(1, [1, 0, 0, 0], vec![])]).unwrap();
    bench.erase();
    assert_eq!(
        places(&bench, 3).map(|(_, length, _)| length),
        [[1, 0, 0, 0]; 2]
    );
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
    assert!(
        now.stand().unwrap().words.is_none(),
        "no word, no file of them"
    );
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
        assert_eq!(
            told.made_again[&table].as_ref().unwrap_err().word,
            words::DAMAGED,
            "{table:?}"
        );
    }
    assert!(!whole.tables.is_empty());
    assert_eq!(
        told.tables, whole.tables,
        "the tables of no word keep their numbers"
    );
    assert!(
        view.fault().is_none() && bench.store().unread_since(mark).is_none(),
        "told here alone"
    );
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
        assert_eq!(
            view.whole_count(&|| asked() < most),
            None,
            "stopped at look {most} of {all}"
        );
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
        let none = told.made_again.values().all(|count| {
            count
                .as_ref()
                .is_err_and(|why| why.word == words::MOMENT_GONE)
        });
        assert!(none && !told.is_whole(), "erased at look {at}: {told:?}");
        assert!(
            told.unread
                .iter()
                .any(|tables| tables.from.is_none() && tables.to.is_none())
        );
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
    let key = [
        partition_key(&TABLE_RECORD, &place(), 0, None),
        encoded(&header.0),
    ]
    .concat();
    (
        RowKey::new(TABLE_DOCUMENT, key),
        Row::new(
            TABLE_DOCUMENT,
            place(),
            stamp(),
            bytes_of(&(&header, length)),
        ),
    )
}

#[test]
fn a_kept_word_document_whose_count_does_not_read_is_refused_and_no_count_goes_below_nought() {
    let row = 9_000;
    let steps = || {
        let (key, row) = document_of(row, [4, 0, 0, 0]);
        [lists(0, 3_000), vec![Op::Put { key, row }]].concat()
    };
    let (by_row, doc) = (
        own(PART_WORD_BY_ROW, encoded(&of_row(row))),
        doc_slot(3_000),
    );
    let refused = |bench: &mut Bench, when: &str| {
        assert_eq!(bench.store().now().rows.words.unusable, 0);
        let (key, again) = document_of(row, [5, 0, 0, 0]);
        let steps = [
            Op::Put {
                key: key.clone(),
                row: again,
            },
            Op::Delete { key },
        ];
        for step in steps {
            assert_eq!(
                bench.write(vec![step]).expect_err(when).word,
                words::DAMAGED,
                "{when}"
            );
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
    bench
        .write(vec![Op::Delete {
            key: document_of(row, [0; 4]).0,
        }])
        .unwrap();
}

// ---------------------------------------------------------------------------------------------
// Parts of the file that do not agree
// ---------------------------------------------------------------------------------------------

/// Deletes of row 5 are refused, and no file is written of such words.
fn refused_to_write(bench: &mut Bench) {
    assert_eq!(
        bench
            .write(vec![gone(5)])
            .expect_err("it is not all there")
            .word,
        words::DAMAGED
    );
    assert_eq!(
        bench
            .write(lists(5, 1))
            .expect_err("it is not all there")
            .word,
        words::DAMAGED
    );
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
    let (key, list) = (
        encoded(&of_row(5)),
        RowKey::new(TABLE_LIST, encoded(&of_row(5))),
    );
    let list_slot = Slot {
        part: PART_ROWS,
        table: TABLE_LIST,
        key: key.clone(),
    };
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
        index
            .facets()
            .map(|(_, counts)| counts.runs(&term(0)).len())
            .sum::<usize>()
    }));
    assert!(
        !bench
            .store()
            .snapshot()
            .whole_count(&|| true)
            .unwrap()
            .is_whole()
    );
    // What was never there is no damage.
    let quiet = bench.fault_of(|view| {
        assert!(
            view.get(&RowKey::new(TABLE_LIST, encoded(&of_row(999))))
                .is_none()
        );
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
    let (key, row) = (
        RowKey::new(TABLE_POSTING, key),
        Row::new(TABLE_POSTING, place(), stamp(), body),
    );
    let mut bench = Bench::compacted(
        [
            lists(100, 40),
            vec![Op::Put {
                key: key.clone(),
                row,
            }],
        ]
        .concat(),
    );
    let by_row = own(PART_WORD_BY_ROW, encoded(&of_row(5)));
    bench.rewrite(|slot, _| *slot != by_row);
    damaged_by(bench.fault_of(|view| view.get(&key)));
    assert_eq!(
        bench
            .write(vec![Op::Delete { key }])
            .expect_err("it stands")
            .word,
        words::DAMAGED
    );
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
            let slot = if slot == doc_slot(39) {
                own(PART_WORD_DOC, &number)
            } else {
                slot
            };
            Some((slot, entry))
        });
        let (_store, mut w) = open_at(dir.path(), &fk);
        assert_eq!(
            w.compact_erasing(0).expect_err("no such number").word,
            words::DAMAGED
        );
    }
}

#[test]
fn postings_without_a_stretch_or_behind_their_end_are_damage() {
    let chunk = |n: u32| {
        own(
            PART_WORD_LOTS,
            [&term(0).to_stored()[..], &n.to_be_bytes()].concat(),
        )
    };
    let many = || {
        let mut bench = Bench::compacted(lists(0, 2 * CHUNK as u64 + 100));
        // One goes, so the term is written again and not carried over.
        bench.write(vec![gone(7)]).unwrap();
        bench
    };
    for lacks in 0..3 {
        for changed in [false, true] {
            let mut bench = if changed {
                many()
            } else {
                Bench::compacted(lists(0, 2 * CHUNK as u64 + 100))
            };
            bench.rewrite(|slot, _| *slot != chunk(lacks));
            damaged_by(bench.fault_of(|view| view.word_index().unwrap().lots(&term(0)).len()));
            damaged_by(bench.fault_of(|view| view.scan(&TABLE_POSTING, &term(0).to_stored())));
            bench.compaction_refused();
        }
    }
    // One with others behind it says it is the last, or the last says that another follows.
    for (wrong, more) in [(0, 0), (1, 0), (2, 1)] {
        for changed in [false, true] {
            let mut bench = if changed {
                many()
            } else {
                Bench::compacted(lists(0, 2 * CHUNK as u64 + 100))
            };
            bench.rewrite(|slot, entry| {
                if *slot == chunk(wrong) {
                    bytes(entry)[0] = more;
                }
                true
            });
            damaged_by(bench.fault_of(|view| view.word_index().unwrap().lots(&term(0)).len()));
            damaged_by(bench.fault_of(|view| view.scan(&TABLE_POSTING, &term(0).to_stored())));
            bench.compaction_refused();
        }
    }
}

/// What the file says of document `number`, edited.
fn edited_document(slot: &Slot, entry: &mut Entry, number: u32, edit: impl Fn(&mut ToldPlain)) {
    if *slot == doc_slot(number) {
        let mut told: ToldPlain = postcard::from_bytes(bytes(entry)).unwrap();
        edit(&mut told);
        *bytes(entry) = bytes_of(&told);
    }
}

/// A posting of `term(1)` in row `n` that comes as a row of its own.
fn posting_of(n: u64, length: u32) -> (RowKey, Row) {
    let header: Header = (of_row(n), place(), Moment(n), 0, vec![]);
    let key = [&term(1).to_stored()[..], &encoded(&header.0)].concat();
    let body = bytes_of(&(&header, [1u32, 0, 0, 0], [length, 0, 0, 0]));
    (
        RowKey::new(TABLE_POSTING, key),
        Row::new(TABLE_POSTING, place(), stamp(), body),
    )
}

fn own_term(n: u64) -> Id {
    Id::of(P, &[b"own", &n.to_le_bytes()])
}

#[test]
fn a_write_for_one_row_never_takes_the_document_of_another() {
    let list = |n: u64| RowKey::new(TABLE_LIST, encoded(&of_row(n)));
    // The link of row 5 names the document of row 6; and then that of row 6 the document of row 5, so that every
    // document is named once.
    for named in [vec![(5, 6u32)], vec![(5, 6), (6, 5)]] {
        let mut bench = Bench::compacted(lists(0, 40));
        bench.rewrite(|slot, entry| {
            if let Some((_, number)) = named
                .iter()
                .find(|(row, _)| *slot == own(PART_WORD_BY_ROW, encoded(&of_row(*row))))
            {
                *bytes(entry) = number.to_le_bytes().to_vec();
            }
            true
        });
        let posting = RowKey::new(
            TABLE_POSTING,
            [&term(0).to_stored()[..], &encoded(&of_row(5))].concat(),
        );
        assert_eq!(
            bench
                .write(vec![Op::Delete { key: posting }])
                .expect_err("of another list")
                .word,
            words::DAMAGED
        );
        refused_to_write(&mut bench);
        let view = bench.store().snapshot();
        assert!(
            (0..40).all(|n| view.get(&list(n)).is_some()),
            "every list stands"
        );
        assert_eq!(view.scan(&TABLE_LIST, b"").len(), 40);
    }
}

#[test]
fn a_document_that_counts_its_words_wrong_makes_no_whole_count() {
    for edit in [(|told| told.2.0 = 2) as fn(&mut ToldPlain), |told| {
        told.2.0 = 4
    }] {
        let mut bench = Bench::compacted(lists(0, 40));
        bench.rewrite(|slot, entry| {
            edited_document(slot, entry, 5, edit);
            true
        });
        let count = bench.store().snapshot().whole_count(&|| true).unwrap();
        assert!(!count.is_whole());
        assert_eq!(
            count.made_again[&TABLE_POSTING].as_ref().unwrap_err().word,
            words::DAMAGED
        );
        bench.compaction_refused();
    }
    // Two that are wrong by as much: the count is right, and the file is not carried over all the same.
    let mut bench = Bench::compacted(lists(0, 40));
    bench.rewrite(|slot, entry| {
        edited_document(slot, entry, 5, |told| told.2.0 = 2);
        edited_document(slot, entry, 6, |told| told.2.0 = 4);
        true
    });
    assert_eq!(
        bench
            .store()
            .snapshot()
            .whole_count(&|| true)
            .unwrap()
            .made_again[&TABLE_POSTING],
        Ok(120)
    );
    bench.compaction_refused();
}

#[test]
fn a_posting_of_its_own_or_a_list_that_is_not_there_is_never_left_out_in_quiet() {
    let (key, row) = posting_of(5, 7);
    let steps = || {
        [
            lists(100, 40),
            vec![Op::Put {
                key: key.clone(),
                row: row.clone(),
            }],
        ]
        .concat()
    };
    let list = encoded(&of_row(120));
    for lacks in [
        Slot {
            part: PART_ROWS,
            table: TABLE_POSTING,
            key: key.key.clone(),
        },
        Slot {
            part: PART_ROWS,
            table: TABLE_LIST,
            key: list,
        },
    ] {
        let mut bench = Bench::compacted(steps());
        bench.rewrite(|slot, _| *slot != lacks);
        damaged_by(bench.fault_of(|view| view.raw_rows().count()));
        for prefix in [
            &b""[..],
            &term(1).to_stored()[..2],
            &term(0).to_stored()[..5],
        ] {
            damaged_by(bench.fault_of(|view| view.scan(&TABLE_POSTING, prefix)));
        }
        assert_eq!(
            bench.fault_of(|view| view.scan(&TABLE_LIST, b"")).is_some(),
            lacks.table == TABLE_LIST
        );
        bench.compaction_refused();
    }
    // Whole, and with a change over the file, a scan is no damage.
    let mut bench = Bench::compacted(steps());
    bench
        .write(vec![gone(103), list_of(104, [9, 0, 0, 0], vec![])])
        .unwrap();
    assert_eq!(
        bench.fault_of(|view| assert_eq!(view.scan(&TABLE_POSTING, b"").len(), 38 * 3 + 2 + 1)),
        None
    );
    bench.write(vec![Op::Delete { key: key.clone() }]).unwrap();
    assert_eq!(
        bench.fault_of(|view| assert_eq!(
            view.scan(&TABLE_POSTING, &term(1).to_stored()[..2]).len(),
            0
        )),
        None
    );
}

/// A list and a posting of its own in one facet, each four words long.
fn beside_each_other() -> Vec<Op> {
    let (key, row) = posting_of(5, 4);
    vec![list_of(1, [4, 0, 0, 0], vec![]), Op::Put { key, row }]
}

#[test]
fn a_length_or_a_count_that_a_mixed_facet_does_not_have_refuses_the_open() {
    let edits: [fn(&mut Meta); 5] = [
        |meta| meta.facets[0].2.corpus.length[0] = 1,
        |meta| meta.facets[0].2.corpus.length[0] = 8,
        |meta| meta.facets[0].2.corpus.documents = 0,
        |meta| meta.facets[0].2.corpus.with[0] = 0,
        |meta| meta.lists = 0,
    ];
    for edit in edits {
        refuses_the_open(Bench::compacted(beside_each_other()), |slot, entry| {
            if slot.part == PART_WORD_META {
                let mut meta: Meta = postcard::from_bytes(bytes(entry)).unwrap();
                assert_eq!(
                    (
                        meta.facets.len(),
                        meta.standing,
                        meta.lists,
                        meta.facets[0].2.corpus.length[0]
                    ),
                    (1, 2, 1, 4)
                );
                edit(&mut meta);
                *bytes(entry) = bytes_of(&meta);
            }
        });
    }
    for counts in [[false, false], [true, true]] {
        refuses_the_open(Bench::compacted(beside_each_other()), |slot, entry| {
            edited_page(slot, entry, |page| {
                (0..2).for_each(|at| page.set_counts(at, counts[at]))
            });
        });
    }
    // The one counts for the other: the sums agree, and what is read of either says no.
    let mut bench = Bench::compacted(beside_each_other());
    bench.rewrite(|slot, entry| {
        edited_page(slot, entry, |page| {
            (0..2).for_each(|at| page.set_counts(at, at == 1))
        });
        true
    });
    damaged_by(bench.fault_of(|view| view.word_index().unwrap().witness(0)));
    bench.compaction_refused();
}

fn edited_page(slot: &Slot, entry: &mut Entry, edit: impl Fn(&mut Page)) {
    if slot.part == PART_WORD_COLS {
        let mut page = columns_read(bytes(entry)).unwrap();
        edit(&mut page);
        *bytes(entry) = columns_plain(&page);
    }
}

#[test]
fn a_document_scored_as_one_of_another_row_is_damage() {
    let to_another =
        |slot: &Slot, entry: &mut Entry| edited_page(slot, entry, |page| page.scored_as[3] = 4);
    // Where all are lists each is scored as itself, and the open says so.
    refuses_the_open(Bench::compacted(lists(0, 40)), to_another);
    let (key, row) = posting_of(50, 3);
    let mut bench = Bench::compacted([lists(0, 40), vec![Op::Put { key, row }]].concat());
    bench.rewrite(|slot, entry| {
        to_another(slot, entry);
        true
    });
    damaged_by(bench.fault_of(|view| view.word_index().unwrap().lots(&own_term(3)).len()));
    damaged_by(bench.fault_of(|view| view.word_index().unwrap().lots(&term(0)).len()));
    assert_eq!(
        bench.fault_of(|view| view.word_index().unwrap().lots(&own_term(4)).len()),
        None
    );
    assert_eq!(
        bench
            .write(vec![gone(3)])
            .expect_err("its row is another")
            .word,
        words::DAMAGED
    );
    bench.compaction_refused();
}

/// Every thing that a part says and another says too, said otherwise: no file is written over it.
#[test]
fn no_file_is_written_over_parts_that_deny_each_other() {
    let steps = || {
        [
            lists(0, 40),
            vec![Op::Put {
                key: posting_of(50, 7).0,
                row: posting_of(50, 7).1,
            }],
        ]
        .concat()
    };
    let refused = |what: &str, edit: &dyn Fn(&Slot, &mut Entry)| {
        let mut bench = Bench::compacted(steps());
        bench.rewrite(|slot, entry| {
            edit(slot, entry);
            true
        });
        let told = bench.w().compact_erasing(0).expect_err(what);
        assert_eq!(told.word, words::DAMAGED, "{what}");
    };
    refused("the commit of a document", &|slot, entry| {
        edited_document(slot, entry, 5, |told| told.0.3 += 1)
    });
    refused("its moment", &|slot, entry| {
        edited_document(slot, entry, 5, |told| told.0.0.2 = Moment(77))
    });
    refused("its level", &|slot, entry| {
        edited_document(slot, entry, 5, |told| told.0.0.3 = 1)
    });
    refused("its source", &|slot, entry| {
        edited_document(slot, entry, 5, |told| told.0.0.4 = vec![Mark::Unknown])
    });
    refused("its length", &|slot, entry| {
        edited_document(slot, entry, 5, |told| told.0.4 = [2, 0, 0, 0])
    });
    refused("its words", &|slot, entry| {
        edited_document(slot, entry, 5, |told| told.2.1 ^= 1)
    });
    refused("how often a word stands in a row", &|slot, entry| {
        if slot.part == PART_ROWS && slot.table == TABLE_POSTING {
            let Held::Row(row) = &mut entry.held else {
                panic!("a row")
            };
            *row = Row::new(TABLE_POSTING, place(), stamp(), {
                let (header, _, length) =
                    whole::<(Header, ByChannel, ByChannel)>(&row.body).unwrap();
                bytes_of(&(&header, [2u32, 0, 0, 0], length))
            });
        }
    });
    let stretch = |of: Id| {
        own(
            PART_WORD_LOTS,
            [&of.to_stored()[..], &0u32.to_be_bytes()].concat(),
        )
    };
    refused(
        "a posting under its term that is another document's",
        &|slot, entry| {
            if *slot == stretch(own_term(5)) {
                *bytes(entry) = super::paged::chunk_plain(&[6], &[1], false);
            }
        },
    );
    refused("how often it stands there", &|slot, entry| {
        if *slot == stretch(own_term(5)) {
            *bytes(entry) = super::paged::chunk_plain(&[5], &[2], false);
        }
    });
    let mut bench = Bench::compacted(steps());
    bench.rewrite(|_, _| true);
    bench.erase();
}

/// A file whose mark is that of a form before this one is read whole, and nothing of its pages is believed but the sums.
#[test]
fn a_file_of_the_pages_of_before_is_read_whole_and_written_again() {
    let (dir, fk) = (tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
    let (key, row) = posting_of(50, 7);
    let (store, mut w) = open_at(dir.path(), &fk);
    ops(&mut w, [lists(0, 300), vec![Op::Put { key, row }]].concat()).unwrap();
    w.compact().unwrap();
    let all = |store: &Store| {
        [TABLE_LIST, TABLE_DOCUMENT, TABLE_POSTING].map(|table| store.snapshot().scan(&table, b""))
    };
    let (name, had) = (words_file(&store), all(&store));
    drop((store, w));
    rewritten_as(dir.path(), &fk, name, |mut slot, mut entry| {
        if slot.key == PAGED {
            slot.key = PAGED_V2.to_vec();
        } else if [PART_WORD_COLS, PART_WORD_DOC].contains(&slot.part) {
            *bytes(&mut entry) = vec![1];
        }
        Some((slot, entry))
    });
    for _ in 0..2 {
        let (store, mut w) = open_at(dir.path(), &fk);
        assert_eq!(all(&store), had);
        assert!(store.snapshot().fault().is_none());
        w.compact_past_image(u64::MAX).unwrap();
        assert!(store.now().rows.words.base.is_some());
    }
}

/// What makes an open read a file whole: the mark of a form before, no mark at all, or most numbers being of documents
/// that have gone.
const READ_WHOLE: [Option<&[u8]>; 4] = [Some(PAGED_V2), Some(PAGED_V3), Some(b""), None];

/// `entry` as such a file holds it; `None`: it is left out.
fn read_whole(form: Option<&[u8]>, mut slot: Slot, mut entry: Entry) -> Option<(Slot, Entry)> {
    match form {
        Some(b"") if slot.key == PAGED => return None,
        Some(form) if slot.key == PAGED => slot.key = form.to_vec(),
        None if slot.part == PART_WORD_META => edited_meta(&mut entry, |meta| meta.next = 70_000),
        _ => {}
    }
    Some((slot, entry))
}

fn edited_meta(entry: &mut Entry, edit: impl Fn(&mut Meta)) {
    let mut meta: Meta = postcard::from_bytes(bytes(entry)).unwrap();
    edit(&mut meta);
    *bytes(entry) = bytes_of(&meta);
}

/// A file that is read whole comes to what its sums say, or the open is refused: a list, a posting or a word document
/// that is not there is never left out in quiet, and no file is written without it.
#[test]
fn a_file_read_whole_that_lacks_a_row_its_sums_count_refuses_the_open() {
    let (key, row) = posting_of(5, 7);
    let steps = || {
        let (document, of_it) = document_of(70, [4, 0, 0, 0]);
        [
            lists(100, 40),
            vec![
                Op::Put {
                    key: key.clone(),
                    row: row.clone(),
                },
                Op::Put {
                    key: document,
                    row: of_it,
                },
            ],
        ]
        .concat()
    };
    let posting = Slot {
        part: PART_ROWS,
        table: TABLE_POSTING,
        key: key.key.clone(),
    };
    let list = Slot {
        part: PART_ROWS,
        table: TABLE_LIST,
        key: encoded(&of_row(120)),
    };
    let meta = own(PART_WORD_META, super::paged::META);
    let kept = own(PART_WORD_KINDS, super::image::KEPT_AS_ROWS);
    let opened = |form: Option<&[u8]>, edit: &dyn Fn(&Slot, &mut Entry) -> bool| {
        let (name, Bench { dir, fk, open }) = Bench::compacted(steps()).named();
        drop(open);
        rewritten_as(dir.path(), &fk, name, |slot, mut entry| {
            edit(&slot, &mut entry)
                .then(|| read_whole(form, slot, entry))
                .flatten()
        });
        let open = (JOURNAL.open_on)(Arc::new(FolderFiles::new(dir.path())), fk.clone(), BUILD);
        open.map(|open| Bench {
            dir,
            fk,
            open: Some(open),
        })
    };
    for form in READ_WHOLE {
        let mut bench = opened(form, &|_, _| true).expect("it is all there");
        assert!(
            bench.store().now().rows.words.base.is_none(),
            "read whole: {form:?}"
        );
        let postings = |bench: &Bench| {
            bench
                .store()
                .snapshot()
                .raw_rows()
                .filter(|(key, _)| key.table == TABLE_POSTING)
                .count()
        };
        assert_eq!(postings(&bench), 121);
        bench.erase();
        bench.reopen();
        assert!(bench.store().now().rows.words.base.is_some());
        assert_eq!(postings(&bench), 121);

        for lacks in [&posting, &list, &meta, &kept] {
            damaged_by(opened(form, &|slot, _| slot != lacks).err());
        }
        if form.is_some() {
            let cut = opened(form, &|slot, entry| {
                if *slot == meta {
                    *bytes(entry) = vec![1];
                }
                true
            });
            damaged_by(cut.err());
        }
        let edits: [fn(&mut Meta); 4] = [
            |meta| meta.postings += 1,
            |meta| meta.lists -= 1,
            |meta| meta.kept_documents = 0,
            |meta| (meta.standing, meta.next) = (meta.standing + 1, meta.next + 1),
        ];
        for (n, edit) in edits.into_iter().enumerate() {
            let refused = opened(form, &|slot, entry| {
                if *slot == meta {
                    edited_meta(entry, edit);
                }
                true
            });
            // A build that wrote the second form held some documents apart that are one now.
            if n == 3 && form == Some(PAGED_V2) {
                assert!(refused.is_ok());
            } else {
                damaged_by(refused.err());
            }
        }
    }
}

/// The same with most numbers really gone, as erases and deletes leave them, and not by an edit of the sums.
#[test]
fn a_posting_that_is_not_there_refuses_the_open_that_numbers_the_documents_anew() {
    let (key, row) = posting_of(5, 7);
    let lacks = Slot {
        part: PART_ROWS,
        table: TABLE_POSTING,
        key: key.key.clone(),
    };
    let many = 66_000;
    for whole in [true, false] {
        let mut bench = Bench::compacted(lists(1_000, many));
        bench
            .write((1_000..1_000 + many).map(gone).collect())
            .unwrap();
        bench
            .write(
                [
                    lists(100, 40),
                    vec![Op::Put {
                        key: key.clone(),
                        row: row.clone(),
                    }],
                ]
                .concat(),
            )
            .unwrap();
        bench.erase();
        let (name, Bench { dir, fk, open }) = bench.named();
        drop(open);
        rewritten(dir.path(), &fk, name, |slot, _| whole || *slot != lacks);
        let open = (JOURNAL.open_on)(Arc::new(FolderFiles::new(dir.path())), fk.clone(), BUILD);
        if whole {
            let (store, _w) = open.unwrap();
            assert!(store.now().rows.words.base.is_none(), "numbered anew");
            assert_eq!(
                store
                    .snapshot()
                    .raw_rows()
                    .filter(|(key, _)| key.table == TABLE_POSTING)
                    .count(),
                121
            );
        } else {
            damaged_by(open.err());
        }
    }
}

/// A document that is the count of a kept word document names that row alone: no write for its row takes another.
#[test]
fn a_write_never_drops_a_kept_row_that_its_document_does_not_count() {
    let (of_5, other) = (document_of(5, [4, 0, 0, 0]), document_of(6, [4, 0, 0, 0]));
    let put = |(key, row): &(RowKey, Row)| Op::Put {
        key: key.clone(),
        row: row.clone(),
    };
    let list = RowKey::new(TABLE_LIST, encoded(&of_row(7)));
    let nowhere = RowKey::new(TABLE_DOCUMENT, [&of_5.0.key[..], b"x"].concat());
    let plain = RowKey::new(TABLE_RECORD, of_5.0.key.clone());
    for named in [other.0.clone(), list, nowhere, plain] {
        let mut bench = Bench::compacted([vec![put(&of_5), put(&other)], lists(7, 1)].concat());
        let number = {
            let now = bench.store().now();
            now.rows.words.docs_of(&encoded(&of_row(5)))[0]
        };
        bench.rewrite(|slot, entry| {
            edited_document(slot, entry, number, |told| {
                assert_eq!(told.1.1.as_ref(), Some(&of_5.0));
                told.1.1 = Some(named.clone());
            });
            true
        });
        for step in [
            lists(5, 1),
            vec![put(&of_5)],
            vec![Op::Delete {
                key: of_5.0.clone(),
            }],
        ] {
            assert_eq!(
                bench.write(step).expect_err("of another row").word,
                words::DAMAGED
            );
        }
        // Row 5 has no list: the delete of none takes nothing.
        bench.write(vec![gone(5)]).unwrap();
        let view = bench.store().snapshot();
        assert_eq!(
            (view.get(&of_5.0).as_ref(), view.get(&other.0).as_ref()),
            (Some(&of_5.1), Some(&other.1)),
            "both stand"
        );
        bench.compaction_refused();
    }

    // Where the row has a list, kept without the words, the delete of that list is refused too.
    let header: Header = (of_row(5), place(), Moment(5), 0, vec![]);
    let body: ListBody = (header, vec![term(0)], Some(4), vec![], true, None);
    let bare = (
        RowKey::new(TABLE_LIST, encoded(&of_row(5))),
        Row::new(TABLE_LIST, place(), stamp(), bytes_of(&body)),
    );
    for whole in [true, false] {
        let mut bench = Bench::compacted(vec![put(&bare), put(&of_5), put(&other)]);
        let number = bench.store().now().rows.words.docs_of(&encoded(&of_row(5)))[0];
        bench.rewrite(|slot, entry| {
            if !whole {
                edited_document(slot, entry, number, |told| told.1.1 = Some(other.0.clone()));
            }
            true
        });
        let written = bench.write(vec![gone(5)]);
        let view = bench.store().snapshot();
        assert_eq!(view.get(&other.0).as_ref(), Some(&other.1));
        assert_eq!(
            (view.get(&bare.0).is_some(), view.get(&of_5.0).is_some()),
            (!whole, !whole)
        );
        match whole {
            true => drop(written.unwrap()),
            false => damaged_by(written.err()),
        }
    }

    // The key is its own and the row kept there is not the one it counts.
    let edits: [fn(&mut ToldPlain); 4] = [
        |told| told.0.3 += 1,
        |told| told.0.0.2 = Moment(77),
        |told| told.0.1.when = Moment(77),
        |told| {
            assert_eq!(told.0.2, None);
            told.0.2 = Some(Readers::level(1));
        },
    ];
    for edit in edits {
        let mut bench = Bench::compacted(vec![put(&of_5), put(&other)]);
        let number = bench.store().now().rows.words.docs_of(&encoded(&of_row(5)))[0];
        bench.rewrite(|slot, entry| {
            edited_document(slot, entry, number, edit);
            true
        });
        assert_eq!(
            bench.write(lists(5, 1)).expect_err("another row").word,
            words::DAMAGED
        );
        assert_eq!(
            bench.store().snapshot().get(&of_5.0).as_ref(),
            Some(&of_5.1),
            "it stands"
        );
    }

    // The kept row lies in another place than its header says, all else of it the same.
    let kept = Slot {
        part: PART_ROWS,
        table: TABLE_DOCUMENT,
        key: of_5.0.key.clone(),
    };
    let elsewhere = other_place();
    assert_ne!(elsewhere, of_5.1.place);
    for step in [
        lists(5, 1),
        vec![put(&of_5)],
        vec![Op::Delete {
            key: of_5.0.clone(),
        }],
    ] {
        let mut bench = Bench::compacted(vec![put(&of_5), put(&other)]);
        let moved = Cell::new(0);
        let rows = bench.store().now().stand().unwrap().rows[0].file.name();
        bench.rewrite_file(rows, |slot, entry| {
            if let (true, Held::Row(row)) = (*slot == kept, &mut entry.held) {
                row.place = elsewhere;
                moved.set(moved.get() + 1);
            }
            true
        });
        assert_eq!(moved.get(), 1);
        assert_eq!(
            bench.write(step).expect_err("in another place").word,
            words::DAMAGED
        );
        let stands = Row {
            place: elsewhere,
            ..of_5.1.clone()
        };
        assert_eq!(
            bench.store().snapshot().get(&of_5.0),
            Some(stands),
            "it stands"
        );
    }

    // The same with an unrelated row that reads as none beside it: a write of row 5 never takes that row's mark away.
    let unread = (
        document_of(7, [4, 0, 0, 0]).0,
        Row::new(TABLE_DOCUMENT, place(), stamp(), vec![]),
    );
    let edits: [fn(&mut Row); 5] = [
        |row| row.place = other_place(),
        |row| row.body.clear(),
        |row| row.body = document_of(6, [4, 0, 0, 0]).1.body,
        |row| row.kind = TABLE_RECORD,
        |row| row.stamp.when = Moment(77),
    ];
    for (n, edit) in edits.into_iter().enumerate() {
        for step in [
            lists(5, 1),
            vec![put(&of_5)],
            vec![Op::Delete {
                key: of_5.0.clone(),
            }],
        ] {
            let mut bench = Bench::compacted(vec![put(&of_5), put(&other), put(&unread)]);
            let edited = Cell::new(0);
            let rows = bench.store().now().stand().unwrap().rows[0].file.name();
            bench.rewrite_file(rows, |slot, entry| {
                if let (true, Held::Row(row)) = (*slot == kept, &mut entry.held) {
                    edit(row);
                    edited.set(edited.get() + 1);
                }
                true
            });
            assert_eq!(edited.get(), 1);
            let marks = |bench: &Bench| bench.store().now().rows.words.unusable;
            assert_eq!(marks(&bench), 1);
            let refused = bench
                .write(step)
                .map(|_| ())
                .expect_err("not the row its count makes");
            assert_eq!(refused.word, words::DAMAGED, "edit {n}");
            assert_eq!(marks(&bench), 1, "edit {n}");
            let view = bench.store().snapshot();
            assert!(view.word_index().is_none(), "row 7 still reads as none");
            let mut stands = of_5.1.clone();
            edit(&mut stands);
            assert_eq!(view.get(&of_5.0), Some(stands), "it stands");
            assert_eq!(view.get(&unread.0).as_ref(), Some(&unread.1));
        }
    }

    // A row that reads as none and that no document counts goes, and its mark with it.
    let mut bench = Bench::compacted(vec![put(&of_5), put(&unread)]);
    assert!(bench.store().snapshot().word_index().is_none());
    bench
        .write(vec![Op::Delete {
            key: unread.0.clone(),
        }])
        .unwrap();
    assert!(bench.store().snapshot().word_index().is_some());
    assert_eq!(
        bench.store().snapshot().get(&of_5.0).as_ref(),
        Some(&of_5.1)
    );

    // Whole, the list takes its own word document out and no other.
    let mut bench = Bench::compacted(vec![put(&of_5), put(&other)]);
    bench.write(lists(5, 1)).unwrap();
    assert_eq!(
        bench.store().snapshot().get(&other.0).as_ref(),
        Some(&other.1)
    );
    bench.erase();
}

/// Every byte of a term counts where the parts are held against each other, and not its last alone.
#[test]
fn a_term_changed_in_any_byte_in_one_part_alone_is_not_written_over() {
    let changed = |of: Id, at: usize| {
        let mut stored = of.to_stored();
        stored[at] ^= 1;
        Id::from_stored(&stored).unwrap()
    };
    let list = Slot {
        part: PART_ROWS,
        table: TABLE_LIST,
        key: encoded(&of_row(5)),
    };
    let stretch = [&own_term(5).to_stored()[..], &0u32.to_be_bytes()].concat();
    for at in [1, 2, 12, 24, 32] {
        let mut bench = Bench::compacted(lists(0, 40));
        bench.rewrite(|slot, entry| {
            if let (true, Held::Row(row)) = (*slot == list, &mut entry.held) {
                let mut body: ListBody = postcard::from_bytes(&row.body).unwrap();
                assert_eq!(body.1[1], own_term(5));
                body.1[1] = changed(own_term(5), at);
                row.body = bytes_of(&body);
            }
            true
        });
        let posting = RowKey::new(
            TABLE_POSTING,
            [
                &changed(own_term(5), at).to_stored()[..],
                &encoded(&of_row(5)),
            ]
            .concat(),
        );
        damaged_by(bench.write(vec![Op::Delete { key: posting }]).err());
        // Last: a store whose compaction was refused takes no write any more.
        bench.compaction_refused();
    }
    // The same under the term: the byte is one that leaves it in its place among the others.
    for at in [12, 24, 32] {
        let (name, Bench { dir, fk, open }) = Bench::compacted(lists(0, 40)).named();
        drop(open);
        rewritten_as(dir.path(), &fk, name, |mut slot, entry| {
            if slot.part == PART_WORD_LOTS && slot.key == stretch {
                slot.key[at] ^= 1;
            }
            Some((slot, entry))
        });
        let mut bench = Bench {
            open: Some(open_at(dir.path(), &fk)),
            dir,
            fk,
        };
        bench.compaction_refused();
    }
    for at in 1..TERM {
        assert_ne!(
            super::paged::word_mark(&own_term(5), 1),
            super::paged::word_mark(&changed(own_term(5), at), 1)
        );
    }
}

/// The postings of one commit are one document, live and in a file that is read whole: taken out of the one that
/// another commit's postings were grouped with, they stay together.
#[test]
fn postings_of_one_commit_stay_one_document_when_a_file_is_read_whole() {
    let posting = |n: u8, at: u64, marks: Vec<Mark>| {
        let header: Header = (of_row(1), place(), Moment(at), 0, marks);
        let key = [&term(n).to_stored()[..], &encoded(&header.0)].concat();
        let body = bytes_of(&(&header, [1u32, 0, 0, 0], [4u32, 0, 0, 0]));
        Op::Put {
            key: RowKey::new(TABLE_POSTING, key),
            row: Row::new(TABLE_POSTING, place(), stamp(), body),
        }
    };
    let mut terms: Vec<u8> = (0..6).collect();
    terms.sort_by_key(|n| term(*n).to_stored());
    for alone in 0..5 {
        let mut bench = Bench::new(vec![posting(terms[alone], 2, vec![])]);
        bench
            .write(
                terms[..5]
                    .iter()
                    .filter(|n| **n != terms[alone])
                    .map(|n| posting(*n, 2, vec![]))
                    .collect(),
            )
            .unwrap();
        bench
            .write(vec![posting(terms[5], 1, vec![Mark::Unknown])])
            .unwrap();
        bench.w().compact().unwrap();
        let documents = |bench: &Bench| {
            let words = &bench.store().now().rows.words;
            let docs = words.docs_of(&encoded(&of_row(1))).into_owned();
            let mut held: Vec<(u64, usize)> = docs
                .iter()
                .map(|n| words.said(*n).unwrap())
                .map(|said| (said.doc.seq, said.terms))
                .collect();
            held.sort_unstable();
            held
        };
        let live = documents(&bench);
        assert_eq!(
            live.iter().map(|(_, terms)| *terms).collect::<Vec<_>>(),
            [1, 4, 1]
        );
        bench.rewrite(|slot, _| slot.key != PAGED);
        assert!(bench.store().now().rows.words.base.is_none(), "read whole");
        assert_eq!(documents(&bench), live);
        bench.w().compact().unwrap();
        bench.reopen();
        assert_eq!(documents(&bench), live);
    }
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
    let refused = (JOURNAL.open_on)(files, fk, BUILD)
        .err()
        .expect("they do not agree");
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
    bench
        .write((0..many).filter(|n| lost(*n)).map(gone).collect())
        .unwrap();
    bench.write(lists(many, CHUNK as u64 + 500)).unwrap();
    let words = bench.store().now().rows.words.to_write();
    assert!(
        words.written().capacity() < 2 * CHUNK,
        "room for the lists in memory and not for all there are"
    );

    let (mut run, mut documents, mut frequency, mut stretches) =
        (words.lots(), Vec::new(), Vec::new(), 0);
    while let Some(next) = run.next() {
        assert!(run.held() <= 2 * CHUNK, "{} postings held", run.held());
        let (slot, mut entry) = next.unwrap();
        if slot.key.starts_with(&term(0).to_stored()) {
            let more = super::paged::chunk_read(bytes(&mut entry), &mut documents, &mut frequency)
                .unwrap();
            stretches += 1;
            let left = many - 1 - CHUNK as u64 + CHUNK as u64 + 500;
            assert_eq!(more, (documents.len() as u64) < left);
            assert!(
                !more || documents.len().is_multiple_of(CHUNK),
                "every stretch but the last is full"
            );
        }
    }
    let stand: Vec<u32> = (0..(many + CHUNK as u64 + 500) as u32)
        .filter(|n| !lost(u64::from(*n)))
        .collect();
    assert_eq!(
        (documents, stretches),
        (stand.clone(), stand.len().div_ceil(CHUNK))
    );
    assert!(words.unread().is_none());
    bench.erase();
    let view = bench.store().snapshot();
    let under: usize = view
        .word_index()
        .unwrap()
        .lots(&term(0))
        .iter()
        .map(|lot| lot.documents.len())
        .sum();
    assert_eq!(under, stand.len());
}

/// A list of row `n` with the term all share and `own` more that no other list holds.
fn list_with(n: u64, own: u64) -> Op {
    let header: Header = (of_row(n), place(), Moment(n), 0, vec![]);
    let of_it = (0..own).map(|t| Id::of(P, &[b"its", &n.to_le_bytes(), &t.to_le_bytes()]));
    let terms: Vec<Id> = [term(0)].into_iter().chain(of_it).collect();
    let counted = Counted {
        length: [9, 0, 0, 0],
        frequency: vec![[1 + (n % 3) as u32, 0, 0, 0]; terms.len()],
    };
    let key = encoded(&header.0);
    let body: ListBody = (header, terms, Some(9), vec![], true, Some(counted));
    Op::Put {
        key: RowKey::new(TABLE_LIST, key),
        row: Row::new(TABLE_LIST, place(), stamp(), bytes_of(&body)),
    }
}

/// The inverted index is let go, and every document is in memory and in no segment: a file is written of them without
/// one being made of them all.
#[test]
fn the_words_whose_index_was_let_go_are_written_with_a_bounded_part_of_it_in_memory() {
    const MANY: u64 = 2 * CHUNK as u64 + 900;
    const OWN: u64 = 17;
    assert!(
        MANY * OWN > super::write::WINDOW as u64,
        "more than one window of them"
    );
    for over_a_file in [false, true] {
        let first = if over_a_file { 3_000 } else { 0 };
        let mut bench = if over_a_file {
            Bench::compacted(lists(0, first))
        } else {
            Bench::new(vec![])
        };
        bench
            .write((first..first + MANY).map(|n| list_with(n, OWN)).collect())
            .unwrap();
        bench.write(vec![gone(first + 7)]).unwrap();
        let written =
            |words: &Words| -> Vec<(Slot, Entry)> { words.lots().map(Result::unwrap).collect() };
        let indexed = written(&bench.store().now().rows.words.to_write());
        bench.w().let_go_of_word_index(1 << 20).unwrap();
        let words = bench.store().now().rows.words.to_write();
        assert!(
            words.segments.is_empty() && words.next - words.through >= MANY as u32,
            "all of them are in none"
        );

        let (mut run, mut let_go, mut most) = (words.lots(), Vec::new(), (0, 0, 0));
        while let Some(next) = run.next() {
            let (of_term, of_all) = run.held_loose();
            most = (
                most.0.max(run.held() + of_term),
                most.1.max(of_all),
                most.2 + 1,
            );
            let_go.push(next.unwrap());
        }
        assert!(most.0 <= 2 * CHUNK, "{} postings of one term", most.0);
        assert!(
            most.1 <= super::write::WINDOW && most.1 > CHUNK,
            "{} postings of all",
            most.1
        );
        assert_eq!(let_go.len(), indexed.len());
        assert!(let_go == indexed, "the same postings, stretch for stretch");
        drop(run);
        bench.erase();
        bench.reopen();
        let view = bench.store().snapshot();
        let under = |term: &Id| {
            view.word_index()
                .unwrap()
                .lots(term)
                .iter()
                .map(|lot| lot.documents.len() as u64)
                .sum::<u64>()
        };
        assert_eq!(under(&term(0)), first + MANY - 1);
        assert!(view.fault().is_none());
    }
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
    let found = |view: &Snapshot, n: u64| {
        view.word_index()
            .map_or(0, |index| index.lots(&own_term(n)).len())
    };
    let (folder, key) = (bench.dir.path().to_path_buf(), bench.fk.clone());
    let beside = || {
        let files = Arc::new(FolderFiles::new(&folder));
        let relaxed = Relaxed {
            second_reader: true,
            ..Relaxed::default()
        };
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

    for (view, when) in [
        (&warm, "it had read the term"),
        (&cold, "it had read nothing"),
    ] {
        assert_eq!(found(view, 7), 0, "{when}");
        assert_eq!(view.fault().expect(when).word, words::MOMENT_GONE, "{when}");
    }
    // The bound, as it is: this open holds the page in its own cache.
    assert_eq!(found(&other, 7), 1);
    assert!(other.fault().is_none());
    let other = other_cold.snapshot();
    assert_eq!(found(&other, 7), 0);
    assert_eq!(
        other.fault().expect("the file went").word,
        words::MOMENT_GONE
    );
    drop((other_warm, other_cold));
    let again = beside().snapshot();
    assert_eq!((found(&again, 7), found(&again, 8)), (0, 1));
    assert!(again.fault().is_none());
}
