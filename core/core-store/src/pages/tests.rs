//! Tests of the files of pages, of the cache over them, of the merge of them and of the list.

use super::cache::{Cache, Memory};
use super::file::{
    self, Entry, FileName, Held, Packing, PageFile, Slot, TOGETHER, Unread, Written, put_in_place,
    write_run,
};
use super::merge::{Merge, Run};
use super::stand::PassBodies;
use super::{List, PART_MARKERS, PART_ROWS, entries_at, entry_at};
use crate::files::{FolderFiles, StoreFiles};
use crate::journal::paged::ListHead;
use crate::state::over::row_slot;
use crate::tests::{JOURNAL, K, StepFiles, T, commit, key, place, stamp};
use crate::{Batch, CopyPacking, Draft, PackCodec, Row, RowIndex, RowKey, View};
use core_base::fingerprint::file_hash;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_secret::{FileKey, Keystore, SealPurpose};
use proofs_harness::proptest::prelude::*;
use proofs_harness::recording::holds;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A folder whose files write, with a key for them.
struct Folder {
    files: FolderFiles,
    _lock: Box<dyn Send + Sync>,
    key: FileKey,
    _dir: tempfile::TempDir,
}

fn folder() -> Folder {
    let dir = tempfile::tempdir().unwrap();
    let files = FolderFiles::new(dir.path());
    let lock = files.lock_writer().unwrap();
    Folder {
        files,
        _lock: lock,
        key: FileKey::generate(),
        _dir: dir,
    }
}

/// A name drawn for one file.
fn fresh() -> FileName {
    FileName(Keystore::random(16).try_into().unwrap())
}

fn slot(k: u32) -> Slot {
    Slot {
        part: PART_ROWS,
        table: T,
        key: format!("k{k:06}").into_bytes(),
    }
}

/// A row of commit `seq` whose body says `text`.
fn row(seq: u64, text: &str) -> Entry {
    Entry {
        seq,
        held: Held::Row(Row::new(K, place(), stamp(), text.as_bytes().to_vec())),
    }
}

/// The row at `slot(k)`: a body of some two hundred bytes that names it.
fn long(k: u32) -> (Slot, Entry) {
    (
        slot(k),
        row(
            u64::from(k) + 1,
            &format!("the row {k} {}", "of a long turn ".repeat(14)),
        ),
    )
}

/// The run as a file in place, opened.
fn written(folder: &Folder, run: Vec<(Slot, Entry)>) -> PageFile {
    written_as(folder, run, Packing::of(true))
}

fn written_as(folder: &Folder, run: Vec<(Slot, Entry)>, packing: Packing) -> PageFile {
    let mut run = run.into_iter().map(Ok);
    let file = write_run(
        &folder.files,
        &folder.key,
        fresh(),
        packing,
        false,
        &mut run,
    )
    .unwrap();
    put_in_place(&folder.files, &file).unwrap();
    PageFile::open(&folder.files, &folder.key, file.name).unwrap()
}

/// The id of an act: thirty-two bytes that nothing else holds, the same at every run.
fn act_id(act: u32) -> [u8; 32] {
    file_hash(format!("the act {act}").as_bytes())
}

/// Forty rows of each of a hundred acts, but those of the act `without`. Every row names the id of its act,
/// and the rows of one act lie a hundred slots apart: each in another page than the others.
fn acts(without: Option<u32>) -> Vec<(Slot, Entry)> {
    let row_of = |k: u32| {
        let mut body = b"a step of the act ".to_vec();
        body.extend(act_id(k % 100));
        body.extend(" of a long turn".repeat(10).bytes());
        let held = Held::Row(Row::new(K, place(), stamp(), body));
        let seq = u64::from(k) + 1;
        (slot(k), Entry { seq, held })
    };
    let kept = (0..4000).filter(|k| Some(k % 100) != without);
    kept.map(row_of).collect()
}

/// The plain bytes of every piece of the file: its head, its index, its dictionary, then its pages.
fn pieces(folder: &Folder, file: &PageFile) -> Vec<Vec<u8>> {
    let opened = file.plain_pieces(&folder.files, &folder.key).into_iter();
    opened
        .map(|piece| piece.expect("the piece opens").0)
        .collect()
}

fn ahead(folder: &Folder, file: &PageFile, from: Option<&Slot>) -> Vec<(Slot, Entry)> {
    file.ahead(&folder.files, &folder.key, from)
        .map(Result::unwrap)
        .collect()
}

/// Changes one bit of each of the pages `numbers` of the file: whoever reads one of them is told.
fn spoil(files: &dyn StoreFiles, file: &PageFile, numbers: impl IntoIterator<Item = u32>) {
    let name = file.name().on_disk();
    let mut bytes = files.read(&name).unwrap().unwrap();
    for number in numbers {
        let (at, _) = file.place_of(number).unwrap();
        bytes[at as usize + 20] ^= 1;
    }
    files.write_new(&name, &bytes).unwrap();
}

fn runs<'a>(folder: &'a Folder, newest_first: &[&'a PageFile]) -> Vec<Run<'a>> {
    let run =
        |file: &&'a PageFile| Box::new(file.ahead(&folder.files, &folder.key, None)) as Run<'a>;
    newest_first.iter().map(run).collect()
}

#[test]
fn a_run_written_reads_the_same_at_every_key_and_ahead() {
    let folder = folder();
    let entry = |k: u32| match k % 7 {
        0 => (
            slot(k),
            Entry {
                seq: 9,
                held: Held::Gone,
            },
        ),
        1 => (
            slot(k),
            Entry {
                seq: 9,
                held: Held::Bytes(vec![k as u8; 40]),
            },
        ),
        _ => long(k),
    };
    let run: Vec<(Slot, Entry)> = (0..1500).map(entry).collect();
    let file = written(&folder, run.clone());
    assert!(
        file.pages() > TOGETHER as u32,
        "the run fills more pages than are asked together"
    );
    assert_eq!(file.entries(), 1500);
    let cache = Cache::new(Memory::Free);
    for (slot, entry) in &run {
        let read = entry_at(&folder.files, &folder.key, &cache, &file, slot).unwrap();
        assert_eq!(read.as_ref(), Some(entry));
    }
    let slots: Vec<Slot> = (0..1500).rev().step_by(11).map(slot).collect();
    let many = entries_at(
        &folder.files,
        &folder.key,
        &Cache::new(Memory::Free),
        &file,
        &slots,
    );
    let one_by_one: Vec<Option<Entry>> = slots
        .iter()
        .map(|slot| {
            run.iter()
                .find(|(at, _)| at == slot)
                .map(|(_, e)| e.clone())
        })
        .collect();
    assert_eq!(
        many.unwrap(),
        one_by_one,
        "many keys asked together read as each alone"
    );
    assert_eq!(ahead(&folder, &file, None), run);
    assert_eq!(ahead(&folder, &file, Some(&slot(701))), run[701..]);
}

#[test]
fn a_file_read_whole_by_threads_gives_what_a_read_ahead_gives() {
    let folder = folder();
    for size in [0, 1, 900, 9_000, 30_000] {
        let file = written(&folder, (0..size).map(long).collect());
        if size == 30_000 {
            assert!(file.pages() > 300);
        }
        let mut read = Vec::new();
        file.each_page(&folder.files, &folder.key, Ok, |page| {
            read.extend(page);
            Ok(())
        })
        .unwrap();
        assert_eq!(read, ahead(&folder, &file, None), "{size} entries");
    }
}

#[test]
fn a_file_read_whole_by_threads_ends_at_its_first_bad_page() {
    let folder = folder();
    // One entry per page, enough lots to fill all the waiting channels.
    let packing = Packing {
        piece_bytes: 128,
        ..Packing::of(false)
    };
    let file = written_as(&folder, (0..1_029).map(long).collect(), packing);
    assert_eq!(file.pages(), 1_029);
    let check = |bad_make: &[u32], bad_take: Option<u32>, first: u32, expected: Unread| {
        let mut taken = Vec::new();
        let result = file.each_page(
            &folder.files,
            &folder.key,
            |page| {
                let number = file.page_of(&page[0].0).unwrap();
                if bad_make.contains(&number) {
                    return Err(Unread::Damaged(format!("make {number}")));
                }
                Ok(number)
            },
            |number| {
                if Some(number) == bad_take {
                    return Err(Unread::Damaged(format!("take {number}")));
                }
                taken.push(number);
                Ok(())
            },
        );
        assert_eq!(result, Err(expected));
        assert_eq!(taken, (0..first).collect::<Vec<_>>());
    };
    check(&[203, 514], None, 203, Unread::Damaged("make 203".into()));
    check(&[203], Some(199), 199, Unread::Damaged("take 199".into()));
    check(&[], Some(1), 1, Unread::Damaged("take 1".into()));

    let last = file.pages() - 2;
    spoil(&folder.files, &file, [200, last]);
    for first in [200, last] {
        let error = file
            .ahead(&folder.files, &folder.key, None)
            .find_map(Result::err)
            .expect("a flipped bit is damage");
        assert_eq!(
            error,
            file.read_page(&folder.files, &folder.key, first)
                .unwrap_err()
        );
        check(&[], None, first, error);
        spoil(&folder.files, &file, [first]);
    }
}

#[test]
fn a_page_says_a_table_a_kind_a_place_and_a_stamp_once() {
    let folder = folder();
    let run: Vec<(Slot, Entry)> = (0..400).map(|k| (slot(k), row(3, "short"))).collect();
    let as_stored = |(_, entry): &(Slot, Entry)| match &entry.held {
        Held::Row(row) => core_rows::form::encode(row).unwrap().len() as u64,
        _ => 0,
    };
    let each_alone: u64 = run.iter().map(as_stored).sum();
    let mut run = run.into_iter().map(Ok);
    let file = write_run(
        &folder.files,
        &folder.key,
        fresh(),
        Packing::of(false),
        false,
        &mut run,
    )
    .unwrap();
    assert!(
        file.plain_bytes * 3 < each_alone,
        "400 rows of one act take {} plain bytes in pages and {each_alone} each in its stored form",
        file.plain_bytes
    );
}

#[test]
fn a_piece_opens_under_its_own_files_name_and_its_own_number_alone() {
    let folder = folder();
    let run: Vec<(Slot, Entry)> = (0..300).map(long).collect();
    let (a, b) = (written(&folder, run.clone()), written(&folder, run));
    assert_ne!(a.name(), b.name(), "a file begun again has another name");
    let (at, len) = a.place_of(0).unwrap();
    let sealed = folder
        .files
        .read_at(&a.name().on_disk(), at, len)
        .unwrap()
        .unwrap();
    let opens = |name: FileName, number: u64| {
        folder
            .key
            .open_for(SealPurpose::Image, &file::bound(&name, number), &sealed)
            .is_some()
    };
    assert!(opens(a.name(), 0));
    assert!(
        !opens(a.name(), 1),
        "the page of one number does not open under another"
    );
    assert!(
        !opens(b.name(), 0),
        "nor under the same number of another file"
    );
}

#[test]
fn a_page_that_does_not_open_is_never_not_here() {
    let folder = folder();
    let file = written(&folder, (0..300).map(long).collect());
    let name = file.name().on_disk();
    let in_page_1 = (0..300)
        .map(slot)
        .find(|slot| file.page_of(slot) == Some(1))
        .unwrap();
    let read = |cache: &Cache| entry_at(&folder.files, &folder.key, cache, &file, &in_page_1);
    assert!(matches!(read(&Cache::new(Memory::Free)), Ok(Some(_))));

    let mut bytes = folder.files.read(&name).unwrap().unwrap();
    let (at, _) = file.place_of(1).unwrap();
    bytes[at as usize + 20] ^= 1;
    folder.files.write_new(&name, &bytes).unwrap();
    assert!(
        matches!(read(&Cache::new(Memory::Free)), Err(Unread::Damaged(_))),
        "one bit changed"
    );
    let passed = file.ahead(&folder.files, &folder.key, None).last();
    assert!(
        matches!(passed, Some(Err(Unread::Damaged(_)))),
        "a pass ends in the fault, not short"
    );

    // A write torn in the middle of a file: nothing of it is taken for a file.
    folder
        .files
        .write_new(&name, &bytes[..bytes.len() / 2])
        .unwrap();
    let torn = PageFile::open(&folder.files, &folder.key, file.name());
    assert!(matches!(torn, Err(Unread::Damaged(_))));

    // A file removed under a reader that holds it open: its next read says so.
    folder.files.remove(&name).unwrap();
    assert_eq!(
        read(&Cache::new(Memory::Free)),
        Err(Unread::Gone(file.name()))
    );
    assert_eq!(
        PageFile::open(&folder.files, &folder.key, file.name()).err(),
        Some(Unread::Gone(file.name()))
    );
}

#[test]
fn a_file_answers_not_here_from_its_filter_for_nearly_all_it_does_not_hold() {
    let folder = folder();
    let file = written(
        &folder,
        (0..2000).map(|k| (slot(2 * k), row(1, "even"))).collect(),
    );
    assert!(
        (0..2000).all(|k| file.page_of(&slot(2 * k)).is_some()),
        "never for a slot it holds"
    );
    // `page_of` is handed no files: what it answers, it answers with no read.
    let passed = (0..2000)
        .filter(|k| file.page_of(&slot(2 * k + 1)).is_some())
        .count();
    assert!(
        passed < 100,
        "{passed} of 2,000 slots between its keys passed the filter"
    );
}

#[test]
fn the_pages_held_never_pass_the_number_and_every_read_answers_the_same() {
    let folder = folder();
    let run: Vec<(Slot, Entry)> = (0..2400).map(long).collect();
    let file = written(&folder, run);
    let (first_keys, filter) = file.held_bytes();
    let a_page = file
        .read_page(&folder.files, &folder.key, 0)
        .unwrap()
        .held_bytes() as u64;
    assert!(
        u64::from(file.pages()) * a_page > 8 * 3 * a_page,
        "the file is many times the number"
    );
    let dictionary = file.dictionary_bytes();
    let number = first_keys + filter + dictionary + 3 * a_page + a_page / 2;
    let (small, free) = (Cache::new(Memory::Most(number)), Cache::new(Memory::Free));
    small.hold_file(file.name(), [first_keys, filter, dictionary]);
    free.hold_file(file.name(), [first_keys, filter, dictionary]);
    for n in 0..3000u32 {
        let slot = slot(n.wrapping_mul(7919) % 2500);
        let under = entry_at(&folder.files, &folder.key, &small, &file, &slot).unwrap();
        let held = entry_at(&folder.files, &folder.key, &free, &file, &slot).unwrap();
        assert_eq!(under, held, "read {n}");
        assert!(
            small.counted().held() <= number,
            "read {n} held {:?}",
            small.counted()
        );
    }
    let (under, held) = (small.counted(), free.counted());
    assert!(
        under.most_held <= number && under.pages >= 2 && under.let_go > 0,
        "{under:?}"
    );
    assert_eq!(
        (held.pages, held.let_go),
        (u64::from(file.pages()), 0),
        "free keeps every page read"
    );

    // A smaller number takes pages away at once; one smaller than the first keys holds no page.
    small.set_memory(Memory::Most(
        first_keys + filter + dictionary + a_page + a_page / 2,
    ));
    assert_eq!(small.counted().pages, 1);
    small.set_memory(Memory::Most(1));
    let slot = slot(1200);
    let read = entry_at(&folder.files, &folder.key, &small, &file, &slot).unwrap();
    assert_eq!(
        read,
        entry_at(&folder.files, &folder.key, &free, &file, &slot).unwrap()
    );
    assert_eq!(small.counted().pages, 0);
}

/// A cache with room for any two of the first three pages of `file`, and not for the three.
fn room_for_two(folder: &Folder, file: &PageFile) -> Cache {
    let page = |n: u32| {
        file.read_page(&folder.files, &folder.key, n)
            .unwrap()
            .held_bytes() as u64
    };
    let mut sizes = [page(0), page(1), page(2)];
    sizes.sort_unstable();
    Cache::new(Memory::Most(sizes[1] + sizes[2]))
}

#[test]
fn the_page_used_longest_ago_goes_first_and_a_pass_is_no_use() {
    let folder = folder();
    let file = written(&folder, (0..300).map(long).collect());
    let name = file.name();
    let ask = |cache: &Cache, n: u32| {
        cache
            .page(name, n, || file.read_page(&folder.files, &folder.key, n))
            .unwrap();
    };
    let held = |cache: &Cache| [0, 1, 2].map(|n| cache.passing(name, n).is_some());

    let cache = room_for_two(&folder, &file);
    ask(&cache, 0);
    ask(&cache, 1);
    ask(&cache, 0);
    ask(&cache, 2);
    assert_eq!(
        held(&cache),
        [true, false, true],
        "page 1 was used longest ago"
    );

    let cache = room_for_two(&folder, &file);
    ask(&cache, 0);
    ask(&cache, 1);
    assert!(
        cache.passing(name, 0).is_some(),
        "a pass finds the page the cache holds"
    );
    ask(&cache, 2);
    assert_eq!(
        held(&cache),
        [false, true, true],
        "and its look did not count as a use of page 0"
    );
    assert_eq!(
        cache.counted().opened,
        3,
        "a pass opened no page into the cache"
    );
}

#[test]
fn imposing_a_limit_keeps_the_last_pages_used_by_concurrent_readers() {
    let folder = folder();
    let file = written(&folder, (0..300).map(long).collect());
    let name = file.name();
    let cache = Cache::new(Memory::Free);
    cache
        .pages(name, &[0, 1, 2], |all| {
            file.read_pages(&folder.files, &folder.key, all)
        })
        .unwrap();
    std::thread::scope(|scope| {
        for number in [0, 1] {
            let cache = &cache;
            scope.spawn(move || {
                cache.page(name, number, || panic!("already held")).unwrap();
            });
        }
    });
    cache.set_memory(Memory::Most(room_for_two(&folder, &file).most()));
    assert_eq!([0, 1, 2].map(|n| cache.holds(name, n)), [true, true, false]);
    cache.set_memory(Memory::Most(0));
    assert_eq!(cache.counted().pages, 0, "each hit needs its own LRU stamp");
}

#[test]
fn the_pages_of_a_removed_file_leave_the_cache_at_once() {
    let folder = folder();
    let (gone, stays) = (
        written(&folder, (0..300).map(long).collect()),
        written(&folder, vec![long(1)]),
    );
    let cache = Cache::new(Memory::Free);
    for file in [&gone, &stays] {
        let (first_keys, filter) = file.held_bytes();
        cache.hold_file(file.name(), [first_keys, filter, file.dictionary_bytes()]);
        let numbers: Vec<u32> = (0..file.pages()).collect();
        cache
            .pages(file.name(), &numbers, |all| {
                file.read_pages(&folder.files, &folder.key, all)
            })
            .unwrap();
    }
    cache.forget(gone.name());
    let (first_keys, filter) = stays.held_bytes();
    let left = cache.counted();
    assert_eq!(
        (left.pages, left.first_key_bytes, left.filter_bytes),
        (1, first_keys, filter)
    );
    assert!(cache.passing(gone.name(), 0).is_none());
}

#[test]
fn a_merge_gives_the_newest_of_each_slot_and_drops_what_is_gone_with_the_oldest_file() {
    let folder = folder();
    let old: Vec<(Slot, Entry)> = (0..100).map(long).collect();
    let change = |k: u32| match k % 3 {
        0 => (
            slot(k),
            Entry {
                seq: 1000,
                held: Held::Gone,
            },
        ),
        _ => (slot(k), row(1000, "written again")),
    };
    let new: Vec<(Slot, Entry)> = (50..150).map(change).collect();
    let (older, newer) = (written(&folder, old.clone()), written(&folder, new.clone()));
    let mut newest: BTreeMap<Slot, Entry> = old.into_iter().collect();
    newest.extend(new);

    let beside_an_older_file = Merge::new(runs(&folder, &[&newer, &older]), true);
    let kept: Vec<(Slot, Entry)> = beside_an_older_file.map(Result::unwrap).collect();
    assert_eq!(kept, newest.clone().into_iter().collect::<Vec<_>>());

    let with_the_oldest = Merge::new(runs(&folder, &[&newer, &older]), false);
    let left: Vec<(Slot, Entry)> = with_the_oldest.map(Result::unwrap).collect();
    newest.retain(|_, entry| entry.held != Held::Gone);
    assert_eq!(left, newest.into_iter().collect::<Vec<_>>());
}

#[test]
fn a_merge_of_a_run_that_cannot_be_read_ends_in_the_fault() {
    let folder = folder();
    let (older, newer) = (
        written(&folder, (0..300).map(long).collect()),
        written(&folder, vec![long(7)]),
    );
    folder.files.remove(&older.name().on_disk()).unwrap();
    let merged: Vec<_> = Merge::new(runs(&folder, &[&newer, &older]), false).collect();
    assert_eq!(
        merged,
        vec![Err(Unread::Gone(older.name()))],
        "nothing is given beside the fault"
    );
}

#[test]
fn a_file_written_again_for_an_erase_holds_no_older_version() {
    let folder = folder();
    let word = "a word of the erased turn";
    let mut run: Vec<(Slot, Entry)> = (0..300).map(long).collect();
    run[7].1 = row(8, &format!("the turn says: {word}"));
    let old = written(&folder, run);
    // The row at slot 7 was deleted in commit 400: its version in this file is an older one.
    let erased = slot(7);
    let rest = old
        .ahead(&folder.files, &folder.key, None)
        .filter(|r| !matches!(r, Ok((at, e)) if *at == erased && e.seq < 400));
    let mut rest = rest.map(|next| next.map_err(|unread| unread.to_a_writer()));
    let again = write_run(
        &folder.files,
        &folder.key,
        fresh(),
        Packing::of(true),
        false,
        &mut rest,
    )
    .unwrap();
    put_in_place(&folder.files, &again).unwrap();
    folder.files.remove(&old.name().on_disk()).unwrap();

    // Every file of pages left in the folder, opened with the key and unpacked.
    let mut entries = 0;
    for name in folder
        .files
        .list("")
        .unwrap()
        .iter()
        .filter_map(|name| FileName::of_file(name))
    {
        let file = PageFile::open(&folder.files, &folder.key, name).unwrap();
        for (_, entry) in ahead(&folder, &file, None) {
            let bytes = match &entry.held {
                Held::Row(row) => row.body.as_slice(),
                Held::Bytes(bytes) => bytes.as_slice(),
                Held::Gone => &[],
            };
            assert!(!holds(bytes, word.as_bytes()));
            entries += 1;
        }
    }
    assert_eq!(entries, 299, "every other row is in the file written again");
}

#[test]
fn a_list_names_its_files_newest_first_and_a_merge_takes_their_place() {
    let file = |n: u8, entries: u64| Written {
        name: FileName([n; 16]),
        made_from_rows: n == 9,
        bytes: 100 * entries,
        plain_bytes: 300 * entries,
        pages: 1,
        entries,
        oldest: u64::from(n),
        newest: u64::from(n) + entries,
    };
    let (first, second, third) = (file(1, 10), file(2, 20), file(3, 30));
    let list = List::default()
        .with_newest(&first)
        .with_newest(&second)
        .with_newest(&third);
    let names = |list: &List| {
        list.files()
            .iter()
            .map(|file| file.name.0[0])
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&list), [3, 2, 1]);
    assert_eq!(list.bytes(), 6000);
    let head = ListHead {
        generation: 1,
        first_record: 1,
        seq: third.newest,
        pruned_through: 0,
        cursors: Vec::new(),
        kinds: None,
        rows: list.clone(),
        made: List::default(),
        words: None,
        large: Vec::new(),
        indexes: Vec::new(),
        superseded: true,
    };
    let plain = head.plain();
    assert_eq!(
        ListHead::read(&plain),
        Some(head),
        "the list reads as it was written"
    );
    assert_eq!(ListHead::read(&plain[1..]), None);

    let merged = list
        .with_merged(&[second.name, first.name], Some(&file(9, 25)))
        .unwrap();
    assert_eq!(
        names(&merged),
        [3, 9],
        "the merged file stands where the two stood"
    );
    assert!(merged.files()[1].made_from_rows && !merged.names(&first.name));
    assert_eq!(
        names(&list.with_merged(&[third.name], None).unwrap()),
        [2, 1]
    );
    assert_eq!(
        list.with_merged(&[third.name, first.name], Some(&file(9, 1))),
        None,
        "not side by side"
    );
}

#[test]
fn a_read_at_a_place_gives_that_stretch_and_no_other_byte() {
    let bytes: Vec<u8> = (0..1000u32).map(|n| (n % 251) as u8).collect();
    let folder = folder();
    let stepped_dir = tempfile::tempdir().unwrap();
    let stepped = StepFiles::new(stepped_dir.path());
    let _lock = stepped.lock_writer().unwrap();
    // The folder's own read, and the read every other files value gives by default.
    for files in [&folder.files as &dyn StoreFiles, &stepped] {
        files.write_new("a.file", &bytes).unwrap();
        assert_eq!(files.len_of("a.file").unwrap(), Some(1000));
        assert_eq!(
            files.read_at("a.file", 100, 50).unwrap().unwrap(),
            bytes[100..150]
        );
        let each = files
            .read_each_at("a.file", &[(990, 10), (0, 3), (500, 0)])
            .unwrap()
            .unwrap();
        assert_eq!(each, [&bytes[990..], &bytes[..3], &bytes[..0]]);
        let past = files.read_at("a.file", 990, 11).unwrap_err();
        assert_eq!(past.kind(), std::io::ErrorKind::UnexpectedEof);
        assert_eq!(files.read_at("no.file", 0, 1).unwrap(), None);
        assert_eq!(
            files.read_each_at("no.file", &[(0, 1), (1, 1)]).unwrap(),
            None
        );
        assert_eq!(files.len_of("no.file").unwrap(), None);
    }
}

/// Row `a-vault-is-larger-than-its-memory`, attempt 6: what the pages of one file say again, each in another
/// page, is said once in the file's dictionary.
#[test]
fn a_file_of_many_pages_keeps_one_dictionary_and_a_file_written_again_trains_its_own() {
    let folder = folder();
    let run = acts(None);
    let file = written(&folder, run.clone());
    assert!(
        file.head().packing.dictionary.is_some() && file.dictionary_bytes() > 0,
        "a dictionary for {} pages",
        file.pages()
    );
    // Every page opens alone, given the file's dictionary, and the run reads back whole.
    let middle = file.pages() / 2;
    let page = file.read_page(&folder.files, &folder.key, middle).unwrap();
    assert!(!page.entries().is_empty() && page.entries().iter().all(|entry| run.contains(entry)));
    assert_eq!(ahead(&folder, &file, None), run);
    // The file is smaller than its pages each compressed alone, its dictionary, its index and every seal counted.
    let plain = pieces(&folder, &file);
    let alone = |page: &Vec<u8>| zstd::bulk::compress(page, 3).unwrap().len() as u64;
    let alone: u64 = plain[3..].iter().map(alone).sum();
    assert!(
        file.bytes() < alone,
        "{} bytes, {alone} with each page alone",
        file.bytes()
    );
    // What the pages repeat is in the dictionary: the id of an act.
    let names = |piece: &Vec<u8>, id: &[u8; 32]| piece.windows(32).any(|window| window == id);
    let erased = (0..100).find(|act| names(&plain[2], &act_id(*act)));
    let erased = erased.expect("the dictionary holds the id of an act");
    // Written again without the rows of that act (an erase), the file trains its own dictionary from what is
    // left: no piece of it holds the id.
    let rest = acts(Some(erased));
    let again = written(&folder, rest.clone());
    assert!(again.head().packing.dictionary.is_some());
    let left = pieces(&folder, &again);
    assert!(
        !left.iter().any(|piece| names(piece, &act_id(erased))),
        "a piece of the file written again holds the id of the erased act"
    );
    assert_eq!(ahead(&folder, &again, None), rest);
}

/// Row `p0-store-bounded-pass-body-reads-and-early-size-store`: an index made over a table opens each page of its
/// rows' bodies for all the rows it holds, no page of another table, and leaves the cache as it found it.
#[test]
fn pass_body_with_index_does_not_pollute_page_cache_or_read_other_tables() {
    const BEFORE: Name = Name::new("test.other");
    const AFTER: Name = Name::new("test.thing_after");
    let at = |table: &Name, k: u32| RowKey::new(table.clone(), format!("k{k:06}").into_bytes());
    let says = |table: &Name, k: u32, times: usize| {
        let body = format!(
            "g{} is of row {k}{}",
            k % 7,
            " of a long turn".repeat(times)
        );
        Draft::new(at(table, k), K, place(), body.into_bytes())
    };
    let thing = |k: u32| says(&T, k, 80);
    let all = |rows: Vec<Draft>| rows.into_iter().fold(Batch::new(), Batch::put);

    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    let mut rows: Vec<Draft> = (0..120).map(thing).collect();
    rows.extend((0..60).map(|k| says(&BEFORE, k, 80)));
    rows.extend((0..800).map(|k| says(&AFTER, k, 1)));
    commit(&mut w, all(rows));
    // The bodies of neighbours in the table lie in ten files: more than a pass has pages at hand.
    let packed = [CopyPacking::new(PackCodec::Zstd, 1, 4096, false).unwrap()];
    for tenth in 0..10 {
        let keys: Vec<RowKey> = (tenth..120).step_by(10).map(|k| at(&T, k)).collect();
        w.move_texts_to(&keys, &packed, Moment(1)).unwrap();
    }
    let keys: Vec<RowKey> = (0..800).map(|k| at(&AFTER, k)).collect();
    w.move_texts_to(&keys, &packed, Moment(1)).unwrap();
    drop((store, w));

    // Opened again, with rows of the table newer than its files: forty came, one changed, one is gone.
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    let changed = Draft::new(at(&T, 0), K, place(), b"g1 is said now".to_vec());
    let mut newer: Vec<Draft> = (120..160).map(thing).collect();
    newer.extend([changed.clone(), says(&BEFORE, 60, 1), says(&AFTER, 800, 1)]);
    commit(&mut w, all(newer).delete(at(&T, 1)));
    // The cache holds nothing, and from here on it would keep every page that comes in.
    w.hold_pages_under(Some(0));
    w.hold_pages_under(None);
    let held = || store.pages_held().unwrap();
    assert_eq!(store.snapshot().rows_kept().count(), 159 + 61 + 801);
    assert!(store.snapshot().whole_count(&|| true).unwrap().is_whole());
    assert_eq!(
        held().pages,
        0,
        "a pass over the whole vault brings no page into the cache"
    );

    // Every page that can hold no row of the table and no body of one is damaged from here on.
    let now = store.now();
    let stand = now.stand().unwrap();
    let ([after, of_table @ ..], [rows]) = (&stand.bodies[..], &stand.rows[..]) else {
        panic!("one file of rows, and a file of bodies for each move");
    };
    let page_of = |key: &[u8]| {
        rows.file
            .page_from(&row_slot(&RowKey::new(T, key.to_vec())))
    };
    let of_rows = page_of(b"")..=page_of(b"\xff");
    let last = rows.file.pages() - 1;
    assert!(
        !of_rows.contains(&0) && !of_rows.contains(&last),
        "{of_rows:?} of {last}"
    );
    let others = (0..=last).filter(|number| !of_rows.contains(number));
    spoil(stand.files.as_ref(), &rows.file, others);
    spoil(stand.files.as_ref(), &after.file, 0..after.file.pages());

    let index = |name: &'static str| RowIndex {
        name: Name::new(name),
        table: T,
        keys: |row| BTreeSet::from([row.body[..2].to_vec()]),
    };
    let files_every_row = |index: &RowIndex| {
        let view = store.snapshot();
        for n in 0..7 {
            let word = format!("g{n}").into_bytes();
            let given = view.indexed(index, &word).expect("the index is kept");
            let given: Vec<_> = given
                .into_iter()
                .map(|(key, row)| (key, row.body))
                .collect();
            let rows = std::iter::once(changed.clone()).chain((2..160).map(thing));
            let of_word = rows.filter(|row| row.body.starts_with(&word));
            let of_word: Vec<_> = of_word.map(|row| (row.key.key, row.body)).collect();
            assert_eq!(given, of_word);
        }
    };
    let (before, unread) = (held(), store.unread_so_far());
    w.keep_index(index("test.by_word"));
    let after_it = held();
    assert_eq!(
        (after_it.pages, after_it.page_bytes),
        (0, 0),
        "the cache took a page in"
    );
    assert_eq!(
        store.unread_so_far(),
        unread,
        "a page of another table was read"
    );
    let pages: u32 = of_table.iter().map(|open| open.file.pages()).sum();
    let opened = after_it.body_pieces_opened - before.body_pieces_opened;
    let asks = after_it.body_asks - before.body_asks;
    assert!(
        opened < 2 * u64::from(pages),
        "{opened} opened of {pages} pages for 118 rows"
    );
    assert!(asks < opened, "{asks} asks for {opened} pages");
    files_every_row(&index("test.by_word"));

    // Readers brought those bodies into the cache by now: a pass finds them there, opens no page of bodies (also
    // none of the table after it), and no look of it counts as a use.
    let of_readers = held();
    assert!(of_readers.pages >= u64::from(pages));
    w.keep_index(index("test.by_word_again"));
    assert_eq!(held(), of_readers);
    assert_eq!(store.unread_so_far(), unread);
    files_every_row(&index("test.by_word_again"));
}

#[test]
fn pass_body_ahead_table_skips_files_without_table_and_stops_at_table_end() {
    let folder = folder();
    let [before, table, after] = ["test.a", "test.b", "test.c"].map(Name::new);
    let rows = |part: u8, table: &Name| -> Vec<(Slot, Entry)> {
        let of_table = |(at, entry): (Slot, Entry)| {
            let table = table.clone();
            (Slot { part, table, ..at }, entry)
        };
        (0..60).map(long).map(of_table).collect()
    };
    let small = Packing {
        piece_bytes: 1024,
        ..Packing::of(true)
    };
    let read = |file: &PageFile| -> Result<Vec<(Slot, Entry)>, Unread> {
        let ahead = file.ahead_table(&folder.files, &folder.key, PART_ROWS, &table);
        ahead.collect()
    };
    // Every slot lies before the table, or after it: no page is asked for, and each of them is damaged.
    for others in [
        rows(PART_ROWS, &before),
        rows(PART_ROWS, &after),
        rows(PART_MARKERS, &table),
    ] {
        let file = written_as(&folder, others, small);
        spoil(&folder.files, &file, 0..file.pages());
        assert_eq!(read(&file), Ok(Vec::new()));
    }

    // Of a file of all three tables only the pages that may hold a row of the table are asked for.
    let all = [&before, &table, &after].map(|table| rows(PART_ROWS, table));
    let file = written_as(&folder, all.concat(), small);
    let first = Slot {
        part: PART_ROWS,
        table: table.clone(),
        key: Vec::new(),
    };
    let last = Slot {
        key: b"\xff".to_vec(),
        ..first.clone()
    };
    let of_table = file.page_from(&first)..=file.page_from(&last);
    assert!(
        of_table.clone().count() > TOGETHER,
        "the table fills more pages than are asked together"
    );
    let others = (0..file.pages()).filter(|number| !of_table.contains(number));
    spoil(&folder.files, &file, others);
    assert_eq!(read(&file), Ok(rows(PART_ROWS, &table)));
    let mut on = file.ahead(&folder.files, &folder.key, Some(&first));
    assert!(
        on.any(|next| next.is_err()),
        "a read that goes on past the table meets the pages after it"
    );
}

#[test]
fn pass_body_in_a_pass_falls_back_to_second_copy_on_damaged_first_copy_and_respects_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
    let body = b"of a long turn ".repeat(40);
    let draft = Draft::new(key("a"), K, place(), body.clone());
    commit(&mut w, Batch::new().put(draft));
    let copies = [(PackCodec::Plain, 0), (PackCodec::Zstd, 1)]
        .map(|(codec, level)| CopyPacking::new(codec, level, 1024, true).unwrap());
    w.move_texts_to(&[key("a")], &copies, Moment(1)).unwrap();
    let now = store.now();
    let stand = now.stand().unwrap();
    let [open] = &stand.bodies[..] else {
        panic!("one file of bodies");
    };
    let (first, second, cache) = (&open.file, &open.others[0], &stand.cache);
    let slot = row_slot(&key("a"));
    let entry = stand.get(&slot).unwrap().unwrap();
    let (_, at) = entry.held.left(&slot).unwrap();
    let whole = row(entry.seq, std::str::from_utf8(&body).unwrap());
    cache.reads_at(7);

    // The page of the first copy is damaged. What is asked ahead judges no copy; the read of the body goes to the
    // second, and marks both as a reader's does.
    spoil(stand.files.as_ref(), first, [0]);
    let mut pass = PassBodies::default();
    stand.prefetch_bodies_in_a_pass(&mut pass, std::slice::from_ref(&slot));
    assert!(!cache.counts_missing(&first.name()));
    let read = stand.whole_in_a_pass_with(&mut pass, &slot, entry.clone());
    assert_eq!(read, Ok(whole.clone()));
    let marks = |copy: &PageFile| {
        let name = copy.name();
        (cache.counts_missing(&name), cache.last_read_good(&name))
    };
    assert_eq!([marks(first), marks(second)], [(true, 0), (false, 7)]);

    // The pass has that page at hand and the cache does not, whichever way a pass takes the row; no unit wakes.
    let asked = cache.counted();
    let again = stand.body_in_a_pass(&mut pass, &slot, entry.seq, &at);
    assert_eq!((again, cache.counted()), (Ok(body), asked));
    assert_eq!(stand.whole_in_a_pass(&slot, entry.clone()), Ok(whole));
    assert_eq!(cache.counted().pages, asked.pages);
    assert!(!cache.holds(second.name(), 0) && cache.waking().is_empty());

    // With no good copy left it is damage, never "no body".
    spoil(stand.files.as_ref(), second, [0]);
    let none = stand.whole_in_a_pass(&slot, entry.clone());
    assert!(matches!(none, Err(Unread::Damaged(_))), "{none:?}");

    // A look into the cache is no use of a page, and gives none of a file the cache was told to forget.
    let (rows, looked) = (stand.rows[0].file.name(), cache.counted());
    assert!(cache.peek(rows, 0).is_some() && cache.peek(rows, 1).is_none());
    assert_eq!(cache.counted(), looked);
    cache.forget(rows);
    assert!(cache.peek(rows, 0).is_none());

    // Nor does a pass give what an erase took since it opened the page.
    open.lying.remove_now().unwrap();
    let erased = stand.body_in_a_pass(&mut pass, &slot, entry.seq, &at);
    assert_eq!(erased, Err(Unread::Gone(first.name())));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Files of small pages, newest first, read through a cache of any number: a slot reads as
    /// the newest file that holds it says, the pages held never pass the number, and the merge of
    /// all the files is the newest of each slot without what is gone.
    #[test]
    fn files_under_any_number_read_as_the_newest_of_each_slot(
        changes in prop::collection::vec(
            prop::collection::btree_map(0u32..120, prop::option::of(any::<u8>()), 0..60),
            1..4,
        ),
        number in 0u64..60_000,
        asked in prop::collection::vec(0u32..130, 1..80),
    ) {
        let folder = folder();
        let packing = Packing { piece_bytes: 256, ..Packing::of(true) };
        let mut newest: BTreeMap<Slot, Entry> = BTreeMap::new();
        let mut files = Vec::new();
        for (commit, change) in changes.iter().enumerate() {
            let seq = commit as u64 + 1;
            let entry = |(k, body): (&u32, &Option<u8>)| match body {
                Some(body) => (slot(*k), row(seq, &format!("{body} of commit {seq}"))),
                None => (slot(*k), Entry { seq, held: Held::Gone }),
            };
            let run: Vec<(Slot, Entry)> = change.iter().map(entry).collect();
            newest.extend(run.clone());
            files.insert(0, written_as(&folder, run, packing));
        }
        let cache = Cache::new(Memory::Most(number));
        for k in asked {
            let slot = slot(k);
            let read = |file: &PageFile| {
                entry_at(&folder.files, &folder.key, &cache, file, &slot).unwrap()
            };
            prop_assert_eq!(files.iter().find_map(read), newest.get(&slot).cloned());
            prop_assert!(cache.counted().held() <= number);
        }
        let newest_first: Vec<&PageFile> = files.iter().collect();
        let merged = Merge::new(runs(&folder, &newest_first), false).map(Result::unwrap);
        newest.retain(|_, entry| entry.held != Held::Gone);
        prop_assert_eq!(merged.collect::<Vec<_>>(), newest.into_iter().collect::<Vec<_>>());
    }
}
