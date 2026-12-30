//! A whole count of a moment ([`Snapshot::whole_count`]). Its law: what the walk tells of each table is what the rows
//! say as they were written, with the newest in memory, while a compaction writes them, after it, after an erase and
//! after the store is opened again; and where the walk could not read, no number is told.

use crate::tests::read_group::KeptFolder;
use crate::tests::*;
use crate::*;
use core_base::fingerprint::{Id, file_hash};
use core_base::register::{Name, Refusal};
use core_rows::readers::Readers;
use core_secret::FileKey;
use proofs_harness::fold_stored::{self, KeptView};
use proofs_harness::proptest::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const TABLES: [Name; 3] = [
    Name::new("test.a"),
    Name::new("test.b"),
    Name::new("test.c"),
];
/// A kind whose rows stay on the machine that wrote them. Those of [`K`] travel.
const HERE: Name = Name::new("test.here");

fn key_of(table: usize, n: u32) -> RowKey {
    RowKey::new(TABLES[table].clone(), n.to_be_bytes())
}

fn row(body: &[u8]) -> Row {
    Row::new(K, place(), stamp(), body.to_vec())
}

fn put_at(table: usize, n: u32, row: Row) -> Op {
    let key = key_of(table, n);
    Op::Put { key, row }
}

fn erase_at(table: usize, n: u32) -> Op {
    let key = key_of(table, n);
    Op::Delete { key }
}

/// A store, and its rows as they were written: what a count must tell is worked out from these alone.
struct Bench {
    open: Box<dyn Fn() -> (Store, WriteHandle)>,
    store: Store,
    w: WriteHandle,
    ground: BTreeMap<RowKey, Row>,
}

impl Bench {
    fn on(open: impl Fn() -> (Store, WriteHandle) + 'static) -> Bench {
        let (store, w) = open();
        Bench {
            open: Box::new(open),
            store,
            w,
            ground: BTreeMap::new(),
        }
    }

    /// The store's folder kept in memory: no flush to wait for.
    fn new() -> Bench {
        let (folder, fk) = (KeptFolder::default(), Arc::new(FileKey::generate()));
        Bench::on(move || folder.open(&fk).unwrap())
    }

    /// The store's folder on the disk, read as a host reads it.
    fn at(dir: &Path) -> Bench {
        let (dir, fk) = (dir.to_path_buf(), Arc::new(FileKey::generate()));
        Bench::on(move || {
            let files = Arc::new(FolderFiles::new(&dir));
            (JOURNAL.open_on)(files, fk.clone(), BUILD).unwrap()
        })
    }

    /// Three tables over many pages of one file, and no row in memory.
    fn filled(mut self) -> Bench {
        for (table, rows) in [(0, 600), (1, 500), (2, 400)] {
            let rows = (0..rows).map(|n| put_at(table, n, row(&[n as u8; 900])));
            self.write(rows.collect());
        }
        self.w.compact().unwrap();
        self
    }

    fn reopened(self) -> Bench {
        let Bench {
            open,
            store,
            w,
            ground,
        } = self;
        drop((store, w));
        let (store, w) = open();
        Bench {
            open,
            store,
            w,
            ground,
        }
    }

    /// One commit, in the store and in the rows beside it.
    fn write(&mut self, steps: Vec<Op>) {
        for step in &steps {
            match step {
                Op::Put { key, row } => drop(self.ground.insert(key.clone(), row.clone())),
                Op::Delete { key } => drop(self.ground.remove(key)),
                other => unreachable!("no step of these tests: {other:?}"),
            }
        }
        ops(&mut self.w, steps).unwrap();
    }

    /// What the walk tells now.
    fn told(&self) -> WholeCount {
        whole(&self.store.snapshot())
    }

    /// What the rows as they were written say, by the words of [`TableCount::digest`].
    fn said(&self) -> WholeCount {
        let field = |bytes: &[u8]| [&(bytes.len() as u64).to_le_bytes()[..], bytes].concat();
        let mut said: BTreeMap<Name, (u64, u64, Vec<u8>)> = BTreeMap::new();
        for (key, row) in &self.ground {
            let (rows, stay, bytes) = said.entry(key.table.clone()).or_default();
            *rows += 1;
            *stay += u64::from(row.kind == HERE);
            for plain in [&key.key[..], row.kind.as_str().as_bytes(), &row.body] {
                bytes.extend(field(plain));
            }
            match &row.readers {
                Some(readers) => bytes.extend([vec![1], field(&readers.to_bytes())].concat()),
                None => bytes.push(0),
            }
        }
        let count = |(table, (rows, stay, bytes)): (Name, (u64, u64, Vec<u8>))| {
            let digest = file_hash(&bytes);
            (table, Ok(TableCount { rows, stay, digest }))
        };
        WholeCount {
            commit: self.store.snapshot().seq(),
            tables: said.into_iter().map(count).collect(),
            made_again: BTreeMap::new(),
            unread: vec![],
        }
    }

    /// The numbers of a count that agrees with the rows as they were written, table by table.
    #[track_caller]
    fn rows(&self, when: &str) -> Vec<u64> {
        let told = self.told();
        assert_eq!(told, self.said(), "{when}");
        assert!(told.is_whole(), "{when}");
        told.tables.values().flatten().map(|t| t.rows).collect()
    }
}

fn whole(moment: &Snapshot) -> WholeCount {
    moment.whole_count(&|| true).expect("nobody stops the walk")
}

/// One write or one compaction, for the harness.
#[derive(Clone, Debug)]
enum Act {
    Put(usize, u32, Row),
    Erase(usize, u32),
    Compact,
    /// A compaction begun beside the writer: its rows are neither the newest nor in a file yet.
    Beside,
    /// The compaction of an erase: the files are written again and the old ones removed at once.
    LetGo,
}

/// The whole count under H5 (fold equals stored): what is told is the walk's count, the fold is worked out from the
/// rows as they were written, and the way back in is the store opened again.
struct Counted;

impl KeptView for Counted {
    type State = Bench;
    type Kept = WholeCount;
    type Act = Act;
    fn start() -> Bench {
        let mut bench = Bench::new();
        let here = KindDecl::new(HERE, T, Shape::Table).stays_on_one_machine("a test's");
        let kinds = table_of(vec![KindDecl::new(K, T, Shape::Table), here]);
        bench.w.set_kinds(&kinds).unwrap();
        // Room for two opened pages, one, or none: the pages asked for together follow it.
        bench.w.hold_pages_under(Some(40_000));
        bench
    }
    fn acts() -> BoxedStrategy<Act> {
        let kind = prop::sample::select(vec![K, HERE]);
        // A body of 9,000 bytes fills a page with one other.
        let body = (prop::sample::select(vec![0, 1, 40, 9_000]), any::<u8>());
        let readers = prop::option::of(0u8..3);
        let row = (kind, body, readers).prop_map(|(kind, (len, byte), readers)| {
            let readers = readers.map(|n| Readers::named((0..n).map(|n| Id::of(P, &[&[n]]))));
            let body = vec![byte; len];
            Row::new(kind, place(), stamp(), body).with_readers(readers)
        });
        prop_oneof![
            8 => (0usize..3, 0u32..6, row).prop_map(|(table, n, row)| Act::Put(table, n, row)),
            3 => (0usize..3, 0u32..6).prop_map(|(table, n)| Act::Erase(table, n)),
            1 => Just(Act::Compact),
            1 => Just(Act::Beside),
            1 => Just(Act::LetGo),
        ]
        .boxed()
    }
    fn apply(bench: &mut Bench, act: &Act) {
        match act {
            Act::Put(table, n, row) => bench.write(vec![put_at(*table, *n, row.clone())]),
            Act::Erase(table, n) => bench.write(vec![erase_at(*table, *n)]),
            Act::Compact => drop(bench.w.compact().unwrap()),
            Act::Beside => drop(bench.w.compact_past_image_beside(0).unwrap()),
            Act::LetGo => drop(bench.w.compact_erasing(0).unwrap()),
        }
    }
    fn stored(bench: &Bench) -> WholeCount {
        bench.told()
    }
    fn fold(bench: &Bench) -> WholeCount {
        bench.said()
    }
    fn back_in(bench: Bench) -> Bench {
        bench.reopened()
    }
}

proofs_harness::join!(
    h5_a_whole_count_is_the_fold_of_the_rows_as_written: fold_stored::equals::<Counted>()
);

#[test]
fn each_tables_whole_count_is_the_rows_written_less_those_erased_where_memory_holds_fewer() {
    let mut bench = Bench::new().filled();
    let newer = (0..5).map(|n| put_at(0, 9_000 + n, row(b"new")));
    let again = (0..3).map(|n| put_at(1, n, row(b"put again")));
    let erased = (0..4).map(|n| erase_at(2, n));
    bench.write(newer.chain(again).chain(erased).collect());

    assert_eq!(bench.rows("the newest in memory"), [605, 500, 396]);
    let held = bench.store.held_by_holder().into_iter();
    let held = held.filter(|(holder, ..)| holder.starts_with("rows "));
    let held: u64 = held.map(|(_, entries, ..)| entries).sum();
    assert_eq!(held, 8, "memory holds the newest alone");
}

#[test]
fn a_replaced_row_counts_once_and_an_erased_row_not_at_all_after_compaction_and_reopening() {
    let mut bench = Bench::new();
    bench.write((0..40).map(|n| put_at(0, n, row(b"first"))).collect());
    bench.write(vec![put_at(0, 1, row(b"second")), erase_at(0, 2)]);
    assert_eq!(bench.rows("in memory"), [39]);
    bench.w.compact().unwrap();
    assert_eq!(bench.rows("in one file"), [39]);
    // The older versions lie in the file, under what the next commit and its file say.
    bench.write(vec![put_at(0, 1, row(b"third")), erase_at(0, 3)]);
    assert_eq!(bench.rows("over a file"), [38]);
    bench.w.compact().unwrap();
    assert_eq!(bench.rows("compacted again"), [38]);
    bench.write(vec![erase_at(0, 1)]);
    assert_eq!(bench.reopened().rows("opened again"), [37]);
}

/// A byte of a page that holds nothing but rows of `table`, as the page behind it does: the file it is in, its place.
fn byte_of_a_page_of(bench: &Bench, table: &Name) -> (String, usize) {
    let now = bench.store.now();
    let stand = now.stand().expect("the journal stands on files");
    let [open] = &stand.rows[..] else {
        panic!("one file of rows")
    };
    let of_table = |n: u32| {
        let page = open.file.read_page(stand.files.as_ref(), &stand.key, n);
        let page = page.expect("a page opens");
        page.entries().iter().all(|(slot, _)| slot.table == *table)
    };
    let mut pages = 0..open.file.pages() - 1;
    let n = pages.find(|n| of_table(*n) && of_table(*n + 1));
    let (at, len) = n.and_then(|n| open.file.place_of(n)).expect("a page");
    (open.file.name().on_disk(), at as usize + len / 2)
}

fn damage(dir: &Path, (file, at): (String, usize)) {
    let path = dir.join(file);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[at] ^= 1;
    std::fs::write(&path, bytes).unwrap();
}

#[test]
fn a_table_whose_page_cannot_be_read_is_told_as_not_counted_and_the_others_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let mut bench = Bench::at(dir.path()).filled();
    // The newest row of the table is in memory: reading it alone would tell a small number.
    bench.write(vec![put_at(1, 9_000, row(b"new"))]);
    let before = bench.told();
    damage(dir.path(), byte_of_a_page_of(&bench, &TABLES[1]));
    let told = bench.told();
    let why = told.tables[&TABLES[1]].clone().unwrap_err();
    assert_eq!(why.word, words::DAMAGED);
    for table in [&TABLES[0], &TABLES[2]] {
        assert!(told.tables[table].is_ok() && told.tables[table] == before.tables[table]);
    }
    let of_it = Some(TABLES[1].clone());
    let (from, to) = (of_it.clone(), of_it);
    assert_eq!(told.unread, [UnreadTables { from, to, why }]);
    assert!(!told.is_whole());
    // An act that runs meanwhile did not read the page, and is not refused for it.
    assert_eq!(bench.store.unread_so_far(), 0);

    // Three tables in one page: the walk learns of the two behind the first no more than that they may be there.
    let dir = tempfile::tempdir().unwrap();
    let mut bench = Bench::at(dir.path());
    bench.write(
        (0..3)
            .map(|table| put_at(table, 1, row(b"small")))
            .collect(),
    );
    bench.w.compact().unwrap();
    let now = bench.store.now();
    let file = &now.stand().expect("the journal stands on files").rows[0].file;
    let (at, _) = file.place_of(0).expect("its one page");
    damage(dir.path(), (file.name().on_disk(), at as usize));
    let told = bench.told();
    assert_eq!(told.tables.keys().collect::<Vec<_>>(), [&TABLES[0]]);
    assert!(told.tables[&TABLES[0]].is_err() && !told.is_whole());
    let within = |tables: &UnreadTables| (tables.from.clone(), tables.to.clone());
    let unread: Vec<_> = told.unread.iter().map(within).collect();
    assert_eq!(unread, [(Some(TABLES[0].clone()), None)]);
}

#[test]
fn a_let_go_moment_is_told_as_not_counted_never_as_fewer_rows() {
    let none = |told: &WholeCount, when: &str| {
        let mut tables = told.tables.values();
        let gone = |why: &Refusal| why.word == words::MOMENT_GONE;
        assert!(
            tables.all(|table| table.as_ref().is_err_and(gone)),
            "{when}"
        );
        let all = |tables: &UnreadTables| tables.to.is_none() && gone(&tables.why);
        assert!(told.unread.iter().any(all), "{when}: {:?}", told.unread);
    };
    let erase = |bench: &mut Bench| {
        let since = bench.store.snapshot().seq();
        bench.write(vec![erase_at(0, 5)]);
        bench.w.compact_erasing(since).unwrap();
    };
    let mut bench = Bench::new().filled();
    let before = bench.store.snapshot();
    bench.write(vec![erase_at(0, 4)]);
    let at_its_commit = bench.store.snapshot();
    bench.w.compact_erasing(before.seq()).unwrap();
    none(&whole(&before), "an erase came before the walk");
    // This moment was taken before the same-seq erase: the monotonic erase epoch already let it go.
    assert_eq!(
        at_its_commit
            .fault()
            .expect("same-seq erase bumped erase epoch")
            .word,
        words::MOMENT_GONE
    );
    none(&whole(&at_its_commit), "the erase of its own commit");
    assert_eq!(bench.rows("the newest moment"), [599, 500, 400]);

    let bench = RefCell::new(bench);
    let moment = bench.borrow().store.snapshot();
    let looks = Cell::new(0);
    let told = moment.whole_count(&|| {
        looks.set(looks.get() + 1);
        if looks.get() == 2 {
            erase(&mut bench.borrow_mut());
        }
        true
    });
    let told = told.expect("nobody stops the walk");
    assert!(told.tables.contains_key(&TABLES[0]), "it had read rows");
    none(&told, "an erase came in the middle of the walk");
}

#[test]
fn a_count_in_pieces_is_whole_only_when_every_piece_names_one_commit() {
    let bench = RefCell::new(Bench::new().filled());
    let (moment, said) = (bench.borrow().store.snapshot(), bench.borrow().said());
    // The count is one piece. Each look of its walk finds one more commit, the second a compaction of them too.
    let looks = Cell::new(0);
    let told = moment.whole_count(&|| {
        let n = looks.replace(looks.get() + 1);
        let mut bench = bench.borrow_mut();
        bench.write(vec![put_at(2, 9_000 + n, row(b"new")), erase_at(2, n)]);
        if n == 1 {
            bench.w.compact().unwrap();
        }
        true
    });
    assert!(looks.get() > 1, "commits came in while it walked");
    assert_eq!(told, Some(said), "all of it at the commit it names");
    // Asked across a commit, two counts name two commits; and a walk that is stopped tells nothing.
    let bench = bench.into_inner();
    assert_eq!(bench.told(), bench.said());
    assert_eq!(bench.told().commit, moment.seq() + u64::from(looks.get()));
    assert_eq!(moment.whole_count(&|| looks.replace(0) > 0), None);
}

#[test]
fn two_stores_with_the_same_rows_give_the_same_counts_and_digests() {
    let rows = |table, rows: std::ops::Range<u32>| {
        rows.map(move |n| put_at(table, n, row(&[table as u8, n as u8])))
    };
    let mut one = Bench::new();
    one.write(rows(0, 0..50).collect());
    one.w.compact().unwrap();
    one.write(rows(1, 0..50).chain(rows(2, 0..50)).collect());

    let mut other = Bench::new();
    other.write(rows(2, 0..90).rev().collect());
    other.write((0..50).map(|n| put_at(0, n, row(b"another"))).collect());
    other.w.compact().unwrap();
    other.write((50..90).map(|n| erase_at(2, n)).collect());
    other.write(rows(1, 20..50).chain(rows(0, 0..50)).collect());
    other.w.compact().unwrap();
    other.write(rows(1, 0..20).collect());
    let other = other.reopened();

    // An engine that keeps no file of pages.
    let (in_memory, mut w) = Store::open_in_memory();
    ops(
        &mut w,
        (0..3).flat_map(|table| rows(table, 0..50)).collect(),
    )
    .unwrap();

    assert_eq!(one.rows("one"), [50, 50, 50]);
    assert_eq!(one.told().tables, other.told().tables);
    assert_eq!(one.told().tables, whole(&in_memory.snapshot()).tables);
}

#[test]
fn one_changed_byte_of_one_body_changes_that_tables_digest_and_not_its_count() {
    let mut bench = Bench::new();
    let first = row(b"one body");
    let tables = (0..2).flat_map(|table| (0..9).map(move |n| (table, n)));
    bench.write(
        tables
            .map(|(table, n)| put_at(table, n, first.clone()))
            .collect(),
    );
    let counted = |bench: &Bench| {
        let told = bench.told();
        [0, 1].map(|table| told.tables[&TABLES[table]].clone().unwrap())
    };
    let [changed, other] = counted(&bench);
    // The body by one byte, and the kind and the readers, which the digest covers too.
    let kind = Row {
        kind: HERE,
        ..first.clone()
    };
    let nobody = Some(Readers::named([]));
    for row in [row(b"one bodY"), kind, first.with_readers(nobody)] {
        bench.write(vec![put_at(0, 4, row)]);
        let [now, beside] = counted(&bench);
        assert_eq!((now.rows, beside), (9, other));
        assert_ne!(now.digest, changed.digest);
    }
}

#[test]
fn the_whole_count_writes_nothing_to_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let mut bench = Bench::at(dir.path()).filled();
    bench.write(vec![put_at(0, 9_000, row(b"new"))]);
    // The cache is full, so that a page more would push another out.
    bench.w.hold_pages_under(Some(200_000));
    let read = bench.store.snapshot();
    (0..600).for_each(|n| drop(read.get(&key_of(0, n))));
    let state = || {
        let files = FolderFiles::new(dir.path()).list("").unwrap().into_iter();
        let files = files.map(|name| (std::fs::read(dir.path().join(&name)).unwrap(), name));
        let (log, pages) = (bench.w.log_bytes(), bench.store.pages_held());
        let moment = bench.store.snapshot().seq();
        (files.collect::<Vec<_>>(), log, pages, moment)
    };
    let before = state();
    assert!(before.2.expect("the journal keeps pages").let_go > 0);
    assert!(bench.told().is_whole());
    assert!(
        state() == before,
        "a file, the log, the pages held or the commit changed"
    );
}
