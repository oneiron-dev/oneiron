//! Row `a-vault-is-larger-than-its-memory`: on the journal a moment is its newest changes in
//! memory over a short list of sorted files of pages, read through one number of memory.
//!
//! On stores in a folder:
//! - a vault whose rows are eight times the number answers a few thousand reads, scans, ranges,
//!   index reads, feed pages and whole passes with the bytes a store that holds every page gives,
//!   and never holds more than the number; opened again it reads no page until it is asked;
//! - stopped after every named step of a compaction and of a merge, the half-written file torn,
//!   the next open holds every committed row, and a file begun again has another name;
//! - a write that would pass the room is refused by name with nothing written, an erase runs at
//!   the full place, a merge with no room does not begin, and with room the same act lands;
//! - a page that cannot be read is never "no such row";
//! - an erase leaves no file with what it erased, and a reader of before lets go.

use core_base::fingerprint::{Id, Purpose, file_hash};
use core_base::register::Name;
use core_rows::form::encode;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Op, Row, RowIndex};
use core_secret::FileKey;
use core_store::{
    Change, Compacted, FolderFiles, RowKey, Stamp, StepFiles, StopAfter, Store, View, WriteHandle,
    unpack, words,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use tempfile::tempdir;

const TEST: Purpose = Purpose::new("test.a_vault_larger_than_its_memory");
const BUILD: &str = "test-build";
const NOTE: Name = Name::new("notes.note");
const TURN: Name = Name::new("talk.turn");
const BY_TAG: Name = Name::new("notes.by_tag");
const READER: &[u8] = b"a reader";
const LATE_READER: &[u8] = b"a late reader";

/// The same numbers at every run (splitmix64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        let words = std::iter::repeat_with(|| self.next().to_le_bytes());
        words.take(len.div_ceil(8)).flatten().take(len).collect()
    }
}

fn id() -> Id {
    Id::of(TEST, &[b"the vault"])
}

fn stamp(when: u64) -> Stamp {
    Stamp {
        who: id(),
        when: Moment(when),
        basis: id(),
        machine: id(),
    }
}

fn row_key(table: &Name, n: u64) -> RowKey {
    RowKey::new(table.clone(), n.to_be_bytes().to_vec())
}

/// A row of `len` bytes that no codec makes smaller; its first byte is its tag.
fn row(table: &Name, random: &mut Random, len: usize, when: u64) -> Row {
    Row::new(
        table.clone(),
        Place::whole_world(id()),
        stamp(when),
        random.bytes(len),
    )
}

fn put(table: &Name, n: u64, row: Row) -> Op {
    Op::Put {
        key: row_key(table, n),
        row,
    }
}

fn apply(w: &mut WriteHandle, ops: Vec<Op>) -> u64 {
    w.apply(Change {
        expects: Vec::new(),
        ops,
    })
    .expect("the change lands")
    .seq
}

/// Files a note under the low four bits of its first byte.
fn by_tag() -> RowIndex {
    fn keys(row: &Row) -> BTreeSet<Vec<u8>> {
        row.body
            .first()
            .map(|tag| vec![tag & 15])
            .into_iter()
            .collect()
    }
    RowIndex {
        name: BY_TAG,
        table: NOTE,
        keys,
    }
}

fn open(dir: &Path, key: &Arc<FileKey>) -> (Store, WriteHandle) {
    Store::open(dir, key.clone(), BUILD).expect("the store opens")
}

fn files_of_pages(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap());
    let names = entries.map(|entry| entry.file_name().into_string().unwrap());
    let mut names: Vec<String> = names
        .filter(|name| name.starts_with("oneiron.pages."))
        .collect();
    names.sort();
    names
}

/// The files of rows that the journal's head names.
fn listed_of_rows(dir: &Path, key: &FileKey) -> usize {
    let unpacked = unpack(&FolderFiles::new(dir), key).unwrap();
    assert_eq!(unpacked.unopened, 0, "every piece opens under the key");
    let of_rows = |file: &&core_store::UnpackedFile| !file.made_from_rows && !file.of_words;
    unpacked.listed.iter().filter(of_rows).count()
}

// ---------------------------------------------------------------------------------------------
// The one number
// ---------------------------------------------------------------------------------------------

const NOTES: u64 = 4_000;
const TURNS: u64 = 1_500;
const ROW_BYTES: usize = 300;
/// An eighth of the rows' bytes.
const MEMORY: u64 = (NOTES + TURNS) * ROW_BYTES as u64 / 8;

/// The same vault at every call: rows put, put again and deleted over many commits, compacted
/// now and then so that its files are several and some were merged, and a tail of commits that
/// no file holds yet. `number`: the Setting `store.memory_bytes`, handed in before the first row.
fn fill(w: &mut WriteHandle, number: Option<u64>) {
    w.hold_pages_under(number);
    w.keep_index(by_tag());
    let mut random = Random(11);
    let at = Moment(1);
    apply(
        w,
        vec![Op::Resync {
            reader: READER.to_vec(),
            through: 0,
            at,
        }],
    );
    let mut seq = 0;
    for batch in 0..110u64 {
        let mut ops = Vec::new();
        for n in 0..50 {
            let n = batch * 50 + n;
            let (table, n) = if n < NOTES {
                (&NOTE, n)
            } else {
                (&TURN, n - NOTES)
            };
            ops.push(put(table, n, row(table, &mut random, ROW_BYTES, batch)));
        }
        // Rows of before written again, and some deleted: the files hold older versions and
        // marks of rows gone.
        for _ in 0..4 {
            let n = random.below((batch * 50).clamp(1, NOTES));
            ops.push(put(&NOTE, n, row(&NOTE, &mut random, ROW_BYTES, batch)));
        }
        if batch % 3 == 2 {
            ops.push(Op::Delete {
                key: row_key(&NOTE, random.below(batch * 50)),
            });
        }
        seq = apply(w, ops);
        if batch == 60 {
            let through = seq - 20;
            apply(
                w,
                vec![Op::Resync {
                    reader: LATE_READER.to_vec(),
                    through,
                    at,
                }],
            );
        }
        if batch % 9 == 8 {
            w.compact().expect("it compacts");
        }
    }
    assert!(w.log_bytes() > 0 && seq > 100, "a tail that no file holds");
}

fn hashed(out: &mut Vec<[u8; 32]>, rows: impl Iterator<Item = (Vec<u8>, Row)>) {
    let mut all = Vec::new();
    for (key, row) in rows {
        all.extend(key);
        all.extend(encode(&row).unwrap());
    }
    out.push(file_hash(&all));
}

/// A few thousand reads of every sort, each answer by its hash: the same asks at every call.
fn read(store: &Store) -> Vec<[u8; 32]> {
    let mut random = Random(5);
    let mut out = Vec::new();
    let mut snapshot = store.snapshot();
    for ask in 0..3_000u64 {
        if ask % 64 == 0 {
            snapshot = store.snapshot();
        }
        let (table, most) = if random.below(4) == 0 {
            (&TURN, TURNS)
        } else {
            (&NOTE, NOTES)
        };
        let n = random.below(most + 20);
        match random.below(10) {
            0..=4 => {
                let row = snapshot.get(&row_key(table, n));
                hashed(&mut out, row.into_iter().map(|row| (Vec::new(), row)));
            }
            5 => {
                // The keys are eight bytes: seven of them hold 256 rows.
                let prefix = &n.to_be_bytes()[..7];
                hashed(&mut out, snapshot.scan(table, prefix).into_iter());
            }
            6 | 7 => {
                let (from, to) = (n.to_be_bytes(), (n + random.below(300)).to_be_bytes());
                let to = (random.below(3) > 0).then_some(&to[..]);
                hashed(
                    &mut out,
                    snapshot.scan_range(table, &from, to, 40).into_iter(),
                );
            }
            8 => {
                let tag = [random.below(16) as u8];
                let filed = snapshot
                    .indexed(&by_tag(), &tag)
                    .expect("the index is kept");
                hashed(&mut out, filed.into_iter());
            }
            _ => {
                let reader = if random.below(2) == 0 {
                    READER
                } else {
                    LATE_READER
                };
                let page = store
                    .read_feed(reader, 1 + random.below(60) as usize)
                    .unwrap();
                out.push(file_hash(&encode(&(page.items, page.through)).unwrap()));
            }
        }
        if ask % 1_000 == 999 {
            hashed(
                &mut out,
                snapshot.raw_rows().map(|(key, row)| (key.key, row)),
            );
        }
        assert!(snapshot.fault().is_none(), "every page reads");
    }
    out
}

#[test]
fn a_vault_eight_times_its_memory_reads_as_one_that_holds_every_page() {
    let key = Arc::new(FileKey::generate());
    let (whole, small) = (tempdir().unwrap(), tempdir().unwrap());
    let (store, mut w) = open(whole.path(), &key);
    fill(&mut w, None);
    let held_whole = read(&store);
    let all = store.pages_held().expect("the journal keeps pages");
    assert!(
        all.page_bytes > 4 * MEMORY,
        "the rows read are many times the number: {all:?}"
    );
    drop((store, w));

    let (store, mut w) = open(small.path(), &key);
    fill(&mut w, Some(MEMORY));
    assert!(
        listed_of_rows(small.path(), &key) > 1,
        "the vault lies in several files"
    );
    assert!(
        read(&store) == held_whole,
        "the same bytes as with every page held"
    );
    let held = store.pages_held().unwrap();
    assert!(
        held.most_held <= MEMORY,
        "never more than the number: {held:?}"
    );
    assert!(
        held.let_go > 0 && held.opened > all.opened,
        "pages left to stay under it: {held:?}"
    );
    // The last compaction leaves an empty tail: the next open then needs no row at all.
    w.compact().unwrap();
    let after_the_compaction = read(&store);
    drop((store, w));

    let (store, mut w) = open(small.path(), &key);
    let at_open = store.pages_held().unwrap();
    assert_eq!(
        (at_open.opened, at_open.pages),
        (0, 0),
        "the open read no page: {at_open:?}"
    );
    assert!(
        at_open.first_key_bytes > 0 && at_open.filter_bytes > 0,
        "it read the list"
    );
    w.hold_pages_under(Some(MEMORY));
    w.keep_index(by_tag());
    let kept = store.pages_held().unwrap();
    assert_eq!(
        kept.opened, 0,
        "the index the files hold is not made again: {kept:?}"
    );
    assert!(
        read(&store) == after_the_compaction,
        "the same after an open"
    );
    assert!(store.pages_held().unwrap().most_held <= MEMORY);

    // With a tail in the journal the open reads the pages of the rows the tail wrote over.
    let mut random = Random(3);
    apply(
        &mut w,
        vec![put(&NOTE, 7, row(&NOTE, &mut random, ROW_BYTES, 500))],
    );
    let with_a_tail = read(&store);
    drop((store, w));
    let (store, mut w) = open(small.path(), &key);
    let at_open = store.pages_held().unwrap();
    assert!(
        at_open.opened <= 4,
        "the page of the one row the tail wrote over: {at_open:?}"
    );
    w.hold_pages_under(Some(MEMORY));
    w.keep_index(by_tag());
    assert!(
        read(&store) == with_a_tail,
        "the same after an open with a tail"
    );
}

// ---------------------------------------------------------------------------------------------
// Stopped at every step
// ---------------------------------------------------------------------------------------------

type Model = BTreeMap<RowKey, Row>;

/// Commits `rows` rows of `len` bytes from the row number `from` on, one commit each ten.
fn commit_rows(w: &mut WriteHandle, model: &mut Model, random: &mut Random, from: u64, rows: u64) {
    for first in (from..from + rows).step_by(10) {
        let mut ops = Vec::new();
        for n in first..(first + 10).min(from + rows) {
            let row = row(&NOTE, random, 120, n);
            model.insert(row_key(&NOTE, n), row.clone());
            ops.push(put(&NOTE, n, row));
        }
        apply(w, ops);
    }
}

fn holds_the_model(store: &Store, model: &Model, what: &str) {
    let snapshot = store.snapshot();
    let rows: Model = snapshot.raw_rows().collect();
    assert!(snapshot.fault().is_none(), "{what}");
    assert!(rows == *model, "{what}: every committed row, and no other");
}

/// A store with `files` files of rows and a tail, opened on files that stop at a named step.
fn stepped(dir: &Path, key: &Arc<FileKey>, model: &mut Model, files: u64) -> (Store, WriteHandle) {
    let step_files = Arc::new(StepFiles::new(dir));
    let (store, mut w) = Store::open_on(step_files, key.clone(), BUILD).unwrap();
    let mut random = Random(files);
    for file in 0..files {
        commit_rows(&mut w, model, &mut random, file * 40, 40);
        // A row of before written again and one deleted: the next file hides them.
        if file > 0 {
            let again = row(&NOTE, &mut random, 120, file);
            model.insert(row_key(&NOTE, 1), again.clone());
            model.remove(&row_key(&NOTE, file * 40 - 2));
            let gone = Op::Delete {
                key: row_key(&NOTE, file * 40 - 2),
            };
            apply(&mut w, vec![put(&NOTE, 1, again), gone]);
        }
        w.compact().unwrap();
    }
    commit_rows(&mut w, model, &mut random, files * 40, 40);
    (store, w)
}

/// A compaction (`files` under four: one new file) or a merge (four files: they go into the new
/// one) stopped after each of its named steps; at the second the file is torn mid-write.
fn stopped_at_every_step(files: u64, merges: bool) {
    let key = Arc::new(FileKey::generate());
    for n in 1..=WriteHandle::COMPACTION_STEPS {
        let what = format!("{files} files, stopped after step {n}");
        let dir = tempdir().unwrap();
        let mut model = Model::new();
        let (store, mut w) = stepped(dir.path(), &key, &mut model, files);
        let before = files_of_pages(dir.path());
        assert_eq!(listed_of_rows(dir.path(), &key) as u64, files, "{what}");
        assert!(w.stop_after_compaction_step(n));
        assert_eq!(w.compact().unwrap_err().word, words::STOPPED, "{what}");
        holds_the_model(&store, &model, &what);
        drop((store, w));
        let begun: Vec<String> = files_of_pages(dir.path());
        let begun: BTreeSet<&str> = begun
            .iter()
            .map(|name| name.trim_end_matches(".tmp"))
            .collect();

        let (store, mut w) = open(dir.path(), &key);
        holds_the_model(&store, &model, &what);
        let left = files_of_pages(dir.path());
        assert!(
            !left.iter().any(|name| name.ends_with(".tmp")),
            "{what}: {left:?}"
        );
        let switched = n >= 6;
        let named = listed_of_rows(dir.path(), &key) as u64;
        let after = if merges { 1 } else { files + 1 };
        assert_eq!(
            named,
            if switched { after } else { files },
            "{what}: the old list or the new"
        );
        assert_eq!(
            left.len() as u64,
            named,
            "{what}: no file that the list does not name"
        );
        if !switched {
            assert_eq!(left, before, "{what}: the files as they were");
        }
        // The store goes on: the compaction begun again writes under names no file had, so no
        // piece is sealed twice under one name and number with other bytes.
        let mut random = Random(n as u64);
        commit_rows(&mut w, &mut model, &mut random, 1_000, 20);
        w.compact().unwrap();
        let again = files_of_pages(dir.path());
        let new = again.iter().filter(|name| !left.contains(name));
        let taken_twice: Vec<&String> = new.filter(|name| begun.contains(name.as_str())).collect();
        assert!(
            taken_twice.is_empty(),
            "{what}: a name of the stopped write is taken again"
        );
        drop((store, w));
        holds_the_model(&open(dir.path(), &key).0, &model, &what);
    }
}

#[test]
fn a_compaction_stopped_at_any_step_or_torn_opens_with_every_committed_row() {
    stopped_at_every_step(2, false);
}

#[test]
fn a_merge_stopped_at_any_step_or_torn_opens_with_every_committed_row() {
    stopped_at_every_step(4, true);
}

// ---------------------------------------------------------------------------------------------
// The room
// ---------------------------------------------------------------------------------------------

const ROOM: u64 = 600 * 1024;

#[test]
fn a_write_past_the_room_is_refused_by_name_and_lands_when_there_is_room() {
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let (store, mut w) = open(dir.path(), &key);
    w.keep_within_room(Some(ROOM));
    let (mut model, mut random) = (Model::new(), Random(9));
    let mut refused = None;
    for n in 0..400 {
        let row = row(&NOTE, &mut random, 4_000, n);
        let change = Change {
            expects: Vec::new(),
            ops: vec![put(&NOTE, n, row.clone())],
        };
        let journal = w.log_bytes();
        match w.apply(change.clone()) {
            Ok(_) => drop(model.insert(key_of(n), row)),
            Err(refusal) => {
                assert_eq!(w.log_bytes(), journal, "nothing of it is in the journal");
                refused = Some((refusal, change, n, row));
                break;
            }
        }
        if n % 20 == 19 {
            w.compact().unwrap();
        }
    }
    let (refusal, change, n, row) = refused.expect("the room ends");
    assert_eq!(refusal.word, words::NO_ROOM);
    let said = refusal.to_string();
    let place = dir.path().display().to_string();
    assert!(said.contains(&format!("no room at {place}")), "{said}");
    assert!(
        said.contains("bytes asked") && said.contains("bytes free"),
        "{said}"
    );
    let on_disk = |dir: &Path| -> u64 {
        let kept = |name: &String| name == "oneiron.journal" || name.starts_with("oneiron.pages.");
        let entries = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap());
        let sized = entries.map(|entry| (entry.file_name().into_string().unwrap(), entry));
        sized
            .filter(|(name, _)| kept(name))
            .map(|(_, entry)| entry.metadata().unwrap().len())
            .sum()
    };
    assert!(
        on_disk(dir.path()) <= ROOM,
        "the store stayed within its room"
    );
    // What was written reads, and an erase runs at the full place, with no new open.
    holds_the_model(&store, &model, "at the full place");
    let since = store.snapshot().seq();
    model.remove(&key_of(3));
    apply(&mut w, vec![Op::Delete { key: key_of(3) }]);
    w.compact_erasing(since)
        .expect("the erase has the room kept back for it");
    assert!(
        on_disk(dir.path()) <= ROOM,
        "the erase stayed within the room too"
    );
    holds_the_model(&store, &model, "after the erase");
    // The same act lands once there is room.
    w.keep_within_room(Some(2 * ROOM));
    w.apply(change).expect("the same act lands");
    model.insert(key_of(n), row);
    drop((store, w));
    holds_the_model(&open(dir.path(), &key).0, &model, "after an open");
}

fn key_of(n: u64) -> RowKey {
    row_key(&NOTE, n)
}

#[test]
fn a_merge_that_has_no_room_does_not_begin() {
    let key = Arc::new(FileKey::generate());
    let rows_files_after = |room: Option<u64>| {
        let dir = tempdir().unwrap();
        let (store, mut w) = open(dir.path(), &key);
        let (mut model, mut random) = (Model::new(), Random(2));
        for file in 0..4 {
            commit_rows(&mut w, &mut model, &mut random, file * 300, 300);
            w.compact().unwrap();
        }
        assert_eq!(listed_of_rows(dir.path(), &key), 4);
        commit_rows(&mut w, &mut model, &mut random, 1_200, 300);
        w.keep_within_room(room);
        let done: Compacted = w.compact().expect("the compaction itself has room");
        holds_the_model(&store, &model, "after the compaction");
        (listed_of_rows(dir.path(), &key), done.image_bytes)
    };
    let (merged, wrote_merged) = rows_files_after(None);
    assert_eq!(merged, 1, "with room the four files go into the new one");
    // Room for the five files and what an erase needs, and not for the four written once more.
    let (not_merged, wrote_alone) = rows_files_after(Some(wrote_merged + wrote_merged / 2));
    assert_eq!(
        not_merged, 5,
        "without room the new file stands beside the four"
    );
    assert!(
        wrote_alone * 3 < wrote_merged,
        "{wrote_alone} bytes written, {wrote_merged} merged"
    );
}

// ---------------------------------------------------------------------------------------------
// What must not go wrong quietly
// ---------------------------------------------------------------------------------------------

#[test]
fn a_page_that_cannot_be_read_is_never_no_such_row() {
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let (store, mut w) = open(dir.path(), &key);
    let (mut model, mut random) = (Model::new(), Random(4));
    commit_rows(&mut w, &mut model, &mut random, 0, 600);
    w.compact().unwrap();
    drop((store, w));
    // One byte of a page in the middle of the file is another: its head and index are whole.
    let name = files_of_pages(dir.path()).into_iter().next().unwrap();
    let path = dir.path().join(name);
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 0x10;
    std::fs::write(&path, &bytes).unwrap();

    let (store, mut w) = open(dir.path(), &key);
    let snapshot = store.snapshot();
    let read: Vec<Option<Row>> = (0..600).map(|n| snapshot.get(&key_of(n))).collect();
    let missing: Vec<u64> = (0..600).filter(|n| read[*n as usize].is_none()).collect();
    assert!(
        !missing.is_empty() && missing.len() < 600,
        "one page of several: {missing:?}"
    );
    let fault = snapshot
        .fault()
        .expect("the snapshot remembers the read that failed");
    assert_eq!(fault.word, words::DAMAGED, "{fault}");
    assert!(
        store.snapshot().fault().is_none(),
        "a snapshot that read nothing has no fault"
    );
    // A change that reads the page to apply ends the same way, and nothing is written.
    let journal = w.log_bytes();
    let delete = Change {
        expects: Vec::new(),
        ops: vec![Op::Delete {
            key: key_of(missing[0]),
        }],
    };
    assert_eq!(w.apply(delete).unwrap_err().word, words::DAMAGED);
    assert_eq!(w.log_bytes(), journal, "nothing is written");
    let other = (0..600).find(|n| !missing.contains(n)).unwrap();
    assert_eq!(
        store.snapshot().get(&key_of(other)),
        model.get(&key_of(other)).cloned()
    );
}

// ---------------------------------------------------------------------------------------------
// The erase
// ---------------------------------------------------------------------------------------------

#[test]
fn an_erase_leaves_no_file_with_the_row_and_a_reader_of_before_lets_go() {
    const ERASED: &[u8] = b"WORDS-OF-THE-ERASED-ROW-41c7";
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let (store, mut w) = open(dir.path(), &key);
    let (mut model, mut random) = (Model::new(), Random(6));
    let erased = |version: u8| {
        let body = [ERASED, &[version]].concat();
        Row::new(NOTE, Place::whole_world(id()), stamp(1), body)
    };
    // The row is written, compacted, written again, and merged with files around it.
    for file in 0..5u64 {
        commit_rows(&mut w, &mut model, &mut random, 10 + file * 40, 40);
        apply(&mut w, vec![put(&NOTE, 5, erased(file as u8))]);
        w.compact().unwrap();
    }
    commit_rows(&mut w, &mut model, &mut random, 400, 40);
    let holds = |dir: &Path| {
        let unpacked = unpack(&FolderFiles::new(dir), &key).unwrap();
        assert_eq!(
            unpacked.unopened, 0,
            "every piece of the folder opens under the key"
        );
        (
            unpacked.holds(ERASED),
            unpacked.holds(&model[&key_of(12)].body),
        )
    };
    assert_eq!(
        holds(dir.path()),
        (true, true),
        "the files hold the row before the erase"
    );
    let reader = store.snapshot();
    assert_eq!(
        reader.get(&key_of(5)),
        Some(erased(4)),
        "the reader keeps the moment"
    );

    let since = store.snapshot().seq();
    apply(&mut w, vec![Op::Delete { key: key_of(5) }]);
    w.compact_erasing(since).expect("the erase is done");
    assert_eq!(
        holds(dir.path()),
        (false, true),
        "no page, journal or feed holds a word of it"
    );
    holds_the_model(&store, &model, "after the erase");
    // The reader's next read ends by name: the erase did not wait for it.
    assert_eq!(reader.get(&key_of(5)), None);
    assert_eq!(reader.fault().expect("it let go").word, words::MOMENT_GONE);
    drop((store, w, reader));
    holds_the_model(&open(dir.path(), &key).0, &model, "after an open");
    assert_eq!(holds(dir.path()), (false, true));
}

/// The sweep after what one table held: a file that holds an older row of it is written again
/// without it. One that holds none stays as it is, though another row in it is old by then.
#[test]
fn a_sweep_of_one_table_writes_only_the_files_that_hold_an_older_row_of_it() {
    const WENT: &[u8] = b"WORDS-OF-THE-TURN-THAT-WENT-9b10";
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let (store, mut w) = open(dir.path(), &key);
    let (mut model, mut random) = (Model::new(), Random(8));
    let rows_files = || {
        let unpacked = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
        assert_eq!(unpacked.unopened, 0, "every piece opens under the key");
        let holds = unpacked.holds(WENT);
        let of_rows = unpacked.listed.into_iter().filter(|file| !file.of_words);
        let names: Vec<String> = of_rows.map(|file| file.name).collect();
        (names, holds)
    };
    commit_rows(&mut w, &mut model, &mut random, 0, 300);
    w.compact().unwrap();
    let (notes, _) = rows_files();
    let turn = Row::new(TURN, Place::whole_world(id()), stamp(1), WENT.to_vec());
    apply(&mut w, vec![put(&TURN, 5, turn)]);
    w.compact().unwrap();
    let (both, held) = rows_files();
    assert_eq!((notes.len(), both.len(), held), (1, 2, true));

    // The turn goes and a note changes: each of the two files holds a row that is old.
    let again = row(&NOTE, &mut random, 120, 2);
    model.insert(key_of(3), again.clone());
    let gone = Op::Delete {
        key: row_key(&TURN, 5),
    };
    apply(&mut w, vec![gone, put(&NOTE, 3, again)]);
    w.compact_leaving_no_older_of(&[TURN])
        .expect("the sweep is done");
    let (left, held) = rows_files();
    assert!(!held, "no page and no record holds a word of the turn");
    assert!(left.contains(&notes[0]), "the notes' file as it was");
    holds_the_model(&store, &model, "after the sweep");
    // The sweep of everything takes the older note out of it.
    w.compact_leaving_no_older().expect("the sweep is done");
    assert!(!rows_files().0.contains(&notes[0]));
    holds_the_model(&store, &model, "after the sweep of everything");
    drop((store, w));
    holds_the_model(&open(dir.path(), &key).0, &model, "after an open");
}
