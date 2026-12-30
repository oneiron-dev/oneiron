//! Deterministic unit tests for Wave 2 Core Security Track 2 hardening
//! (F-T2-01, F-T2-04, F-T2-05, F-T2-06, F-T2-07, F-T2-08).

use super::*;
use crate::files::FORMAT_FILE;
use crate::journal::{ENGINE_FORMAT, JOURNAL_FILE};
use crate::pages::cache::{Cache, Memory};
use crate::pages::file::{
    Entry, FileName, Held, Packing, PageFile, Slot, Unread, put_in_place, write_run,
};
use crate::pages::stand::{Fault, Open, Unreads};
use crate::pages::{Listed, PART_ROWS};
use crate::tests::{BUILD, K, P, T, WORK, commit, draft, key, ops, place, put, stamp};
use crate::word_rows::{Header, encoded};
use crate::{Draft, PackCodec};
use core_rows::words::{Counted, TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING};
use std::sync::atomic::Ordering;

fn word_list_op(target: &RowKey, terms: Vec<Id>) -> Op {
    let total = terms.len() as u32;
    let frequency = vec![[1, 0, 0, 0]; terms.len()];
    let hdr: Header = (target.clone(), place(), Moment(1), 0, Vec::new());
    let counted = Counted {
        length: [total, 0, 0, 0],
        frequency,
    };
    let body = (
        hdr,
        terms,
        Some(total),
        Vec::<(Id, Id)>::new(),
        true,
        Some(counted),
    );
    let (list_key, list_row) = Draft::of(
        RowKey::new(TABLE_LIST, encoded(target)),
        TABLE_LIST,
        place(),
        &body,
    )
    .stamped(&stamp());
    Op::Put {
        key: list_key,
        row: list_row,
    }
}

#[test]
fn mvcc_snapshot_let_go_epoch_invalidates_same_seq_erase_and_all_readers() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = Store::open(dir.path(), fk, BUILD).unwrap();

    let k1 = key("k1");
    let blob_hash = w.stage_blob(b"large-payload-for-mvcc-epoch").unwrap();
    let t0 = Id::of(P, &[b"mvcc-term-0"]);
    let d1 = draft("k1", "alpha-body");
    let d2 = draft("k2", "beta-body");
    ops(
        &mut w,
        vec![
            Op::Put {
                key: d1.key,
                row: Row::new(d1.kind, d1.place, stamp(), d1.body),
            },
            Op::Put {
                key: d2.key,
                row: Row::new(d2.kind, d2.place, stamp(), d2.body),
            },
            word_list_op(&k1, vec![t0]),
            Op::UseBlobFor {
                key: k1.clone(),
                hash: blob_hash,
            },
            Op::Owe {
                work: WORK,
                key: b"m1".to_vec(),
            },
        ],
    )
    .unwrap();
    w.compact().unwrap();

    // Snapshot taken at the current commit, before a same-seq erase.
    let snap = store.snapshot();
    let same_seq = snap.seq();
    assert!(!snap.let_go());
    assert!(snap.fault().is_none());
    assert_eq!(snap.blobs_in_use(), vec![(blob_hash, 1)]);
    assert_eq!(snap.blobs_of_row(&k1), vec![blob_hash]);
    assert_eq!(
        snap.rows_with_blobs(None, 10),
        vec![(k1.clone(), vec![blob_hash])]
    );
    assert!(!snap.texts_after(None, 10).is_empty());
    assert!(snap.text_kept(&k1).is_some());
    assert_eq!(snap.markers(&WORK).len(), 1);
    assert!(snap.owes(&WORK));
    assert!(snap.owes_for(&WORK, b"m1"));
    assert!(WholeView::written_at(&snap, &k1).is_some());
    assert!(snap.word_index().is_some());

    let mark = store.unread_so_far();
    let epoch_before = store.inner.erased.load(Ordering::SeqCst);
    w.compact_erasing(0).unwrap();

    assert_eq!(
        store.snapshot().seq(),
        same_seq,
        "erase ran at unchanged seq"
    );
    assert!(
        store.inner.erased.load(Ordering::SeqCst) > epoch_before,
        "same-seq erase must bump the monotonic erase epoch"
    );

    // Calling a previously unguarded reader triggers `let_go()` and notes `Unread::LetGo`.
    assert!(snap.blobs_in_use().is_empty());
    assert!(matches!(snap.lower.fault(), Some(Unread::LetGo)));
    assert_eq!(
        store.unread_since(mark).map(|r| r.word),
        Some(words::MOMENT_GONE)
    );
    assert!(snap.let_go());
    assert_eq!(snap.fault().map(|r| r.word), Some(words::MOMENT_GONE));
    assert!(snap.blobs_of_row(&k1).is_empty());
    assert!(snap.rows_with_blobs(None, 10).is_empty());
    assert!(snap.texts_after(None, 10).is_empty());
    assert!(snap.text_kept(&k1).is_none());
    assert!(snap.markers(&WORK).is_empty());
    assert!(!snap.owes(&WORK));
    assert!(!snap.owes_for(&WORK, b"m1"));
    assert!(WholeView::written_at(&snap, &k1).is_none());
    assert!(snap.word_index().is_none());

    // A fresh snapshot taken after the erase remains valid.
    let fresh = store.snapshot();
    assert!(!fresh.let_go());
    assert!(fresh.fault().is_none());
    assert_eq!(fresh.blobs_of_row(&k1), vec![blob_hash]);

    // Same-seq `scrub` also bumps the erase epoch, invalidates snapshots taken before it,
    // and clears `open_stagings` for removed unused blobs.
    let unused_blob = w.stage_blob(b"unused-blob-for-scrub").unwrap();
    assert!(w.open_stagings.contains_key(&unused_blob));
    commit(&mut w, put("k3", "gamma-body"));

    let before_scrub = store.snapshot();
    let scrub_seq = before_scrub.seq();
    let mark_scrub = store.unread_so_far();
    let epoch_scrub = store.inner.erased.load(Ordering::SeqCst);
    let scrubbed = w.scrub().unwrap();

    assert!(scrubbed.blob_files_removed.contains(&unused_blob));
    assert!(
        !w.open_stagings.contains_key(&unused_blob),
        "scrub must clear open_stagings for removed blobs"
    );
    assert_eq!(
        store.snapshot().seq(),
        scrub_seq,
        "scrub ran at unchanged seq"
    );
    assert!(store.inner.erased.load(Ordering::SeqCst) > epoch_scrub);

    assert!(before_scrub.text_kept(&k1).is_none());
    assert!(matches!(before_scrub.lower.fault(), Some(Unread::LetGo)));
    assert_eq!(
        store.unread_since(mark_scrub).map(|r| r.word),
        Some(words::MOMENT_GONE)
    );
    assert!(before_scrub.let_go());
    assert_eq!(
        before_scrub.fault().map(|r| r.word),
        Some(words::MOMENT_GONE)
    );
    assert!(before_scrub.blobs_in_use().is_empty());
    assert!(before_scrub.blobs_of_row(&k1).is_empty());
    assert!(before_scrub.rows_with_blobs(None, 10).is_empty());
    assert!(before_scrub.texts_after(None, 10).is_empty());
    assert!(before_scrub.markers(&WORK).is_empty());
    assert!(!before_scrub.owes(&WORK));
    assert!(!before_scrub.owes_for(&WORK, b"m1"));
    assert!(WholeView::written_at(&before_scrub, &k1).is_none());
    assert!(before_scrub.word_index().is_none());
}

#[test]
fn cache_forget_blocks_inflight_reinsertion_and_unreads_prioritize_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let files: Arc<dyn StoreFiles> = Arc::new(FolderFiles::new(dir.path()));
    let _lock = files.lock_writer().unwrap();
    let fk = FileKey::generate();
    let cache = Arc::new(Cache::new(Memory::Free));

    let slot = Slot {
        part: PART_ROWS,
        table: T,
        key: b"slot-0".to_vec(),
    };
    let entry = Entry {
        seq: 1,
        held: Held::Row(Row::new(K, place(), stamp(), b"replica-body".to_vec())),
    };
    let write_copy = |seed: u8| {
        let name = FileName([seed; 16]);
        let mut run = std::iter::once(Ok((slot.clone(), entry.clone())));
        let written = write_run(
            files.as_ref(),
            &fk,
            name,
            Packing::of(false),
            false,
            &mut run,
        )
        .unwrap();
        put_in_place(files.as_ref(), &written).unwrap();
        written
    };

    // (1) `Cache::forget` blocks in-flight and post-forget re-insertion for `page` and `pages`.
    let w_a = write_copy(1);
    let pf_a = PageFile::open(files.as_ref(), &fk, w_a.name).unwrap();
    cache.hold_file(w_a.name, [16, 16, 0]);
    let in_flight = cache
        .page(w_a.name, 0, || {
            let page = pf_a.read_page(files.as_ref(), &fk, 0)?;
            cache.forget(w_a.name);
            Ok(page)
        })
        .unwrap();
    assert_eq!(in_flight.get(&slot), Some(&entry));
    assert!(
        !cache.holds(w_a.name, 0),
        "in-flight page read must not re-insert after forget"
    );
    assert_eq!(cache.counted().pages, 0);

    let post_forget = cache
        .page(w_a.name, 0, || pf_a.read_page(files.as_ref(), &fk, 0))
        .unwrap();
    assert_eq!(post_forget.get(&slot), Some(&entry));
    assert!(
        !cache.holds(w_a.name, 0),
        "post-forget read must not insert erased pages into cache"
    );
    assert_eq!(cache.counted().pages, 0);

    let w_b = write_copy(2);
    let pf_b = PageFile::open(files.as_ref(), &fk, w_b.name).unwrap();
    cache.hold_file(w_b.name, [16, 16, 0]);
    let in_flight_batch = cache
        .pages(w_b.name, &[0], |nums| {
            let pages = pf_b.read_pages(files.as_ref(), &fk, nums)?;
            cache.forget(w_b.name);
            Ok(pages)
        })
        .unwrap();
    assert_eq!(in_flight_batch.len(), 1);
    assert!(
        !cache.holds(w_b.name, 0),
        "in-flight batch read must not re-insert after forget"
    );
    assert_eq!(cache.counted().pages, 0);

    // (2) `Unreads::since` and `Fault` preserve fatal `Unread::Damaged` over transient unreads.
    let unreads = Arc::new(Unreads::default());
    let fault = Fault::telling(&unreads);
    let mark0 = unreads.so_far();
    fault.note(Unread::LetGo);
    fault.note(Unread::Damaged("corrupt-page-0".to_string()));
    fault.note(Unread::BeingMade);
    fault.note(Unread::Gone(FileName([9; 16])));
    assert!(
        matches!(fault.seen(), Some(Unread::Damaged(ref msg)) if msg == "corrupt-page-0"),
        "Fault must upgrade and preserve fatal Damaged over transient events"
    );
    assert!(
        matches!(unreads.since(mark0), Some(Unread::Damaged(ref msg)) if msg == "corrupt-page-0"),
        "Unreads::since must prioritize Damaged over later transient events"
    );

    let mark1 = unreads.so_far();
    let fault2 = Fault::telling(&unreads);
    fault2.note(Unread::LetGo);
    assert!(matches!(unreads.since(mark1), Some(Unread::LetGo)));
    fault2.note(Unread::Damaged("corrupt-page-1".to_string()));
    fault2.note(Unread::Damaged("corrupt-page-2".to_string()));
    assert!(
        matches!(fault2.seen(), Some(Unread::Damaged(ref msg)) if msg == "corrupt-page-1"),
        "first fatal Damaged stays preserved on Fault"
    );
    assert!(unreads.since(unreads.so_far()).is_none());

    // (3) Deferred `Lying::doom` still permits replica failover unlike `Lying::remove_now`.
    let packing = CopyPacking::new(PackCodec::Plain, 0, 0, false).unwrap();
    let c1 = write_copy(11);
    let c2 = write_copy(12);
    let listed_doomed = Listed::of_copies(&[(c1, packing, 0), (c2, packing, 0)]).unwrap();
    let open_doomed = Open::open(&files, &fk, &cache, listed_doomed).unwrap();
    let (at1, _) = open_doomed.file.place_of(0).unwrap();
    let path1 = dir.path().join(open_doomed.file.name().on_disk());
    let mut raw1 = std::fs::read(&path1).unwrap();
    raw1[at1 as usize] ^= 0xff;
    std::fs::write(&path1, &raw1).unwrap();

    open_doomed.lying.doom();
    assert!(open_doomed.lying.is_doomed());
    assert!(!open_doomed.lying.is_removed_now());
    let recovered = open_doomed
        .entry_of(files.as_ref(), &fk, &cache, &slot)
        .expect("deferred doom must still permit failover to healthy replica");
    assert_eq!(recovered, Some(entry.clone()));
    assert!(cache.counts_missing(&open_doomed.file.name()));

    let c3 = write_copy(13);
    let c4 = write_copy(14);
    let listed_removed = Listed::of_copies(&[(c3, packing, 0), (c4, packing, 0)]).unwrap();
    let open_removed = Open::open(&files, &fk, &cache, listed_removed).unwrap();
    open_removed.lying.remove_now().unwrap();
    assert!(open_removed.lying.is_removed_now());
    let removed_err = open_removed
        .entry_of(files.as_ref(), &fk, &cache, &slot)
        .expect_err("immediate remove_now must fail closed without replica failover");
    assert!(matches!(removed_err, Unread::Gone(_)));
    assert!(
        !cache.counts_missing(&open_removed.file.name()),
        "remove_now must return immediately without marking missing or failing over"
    );
}

fn body_key(row: &Row) -> BTreeSet<Vec<u8>> {
    row.read::<String>()
        .map(|s| [s.into_bytes()].into())
        .unwrap_or_default()
}

const BY_BODY: RowIndex = RowIndex {
    name: Name::new("test.t2_by_body"),
    table: T,
    keys: body_key,
};

#[test]
fn store_compaction_pending_room_preflight_duplicate_terms_and_format_order() {
    let fk = Arc::new(FileKey::generate());

    // (1) `has_unflushed_index` triggers flush in `move_texts`, `standing_on` clears
    // `pending`/`unfiled`, and `holds_old_rows_of` sweeps old `made_from_rows` index files.
    {
        let dir = tempfile::tempdir().unwrap();
        let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        commit(&mut w, put("k1", "ALPHA-T2-TOKEN"));
        commit(&mut w, put("k2", "BETA-T2-UNIQUE-TOKEN"));
        w.compact().unwrap();

        assert_eq!(w.log_bytes(), 0);
        assert!(!store.now().has_unflushed_index());
        w.keep_index(BY_BODY);
        assert!(
            store.now().has_unflushed_index(),
            "newly registered index has unflushed entries in memory"
        );

        let plain = CopyPacking::new(PackCodec::Plain, 0, 0, false).unwrap();
        w.move_texts(&[key("k1")], Some(plain), Moment(1)).unwrap();
        assert!(
            !store.now().has_unflushed_index(),
            "move_texts must flush unflushed index entries before switching head"
        );
        drop((store, w));

        // Reopen: `BY_BODY` is pending in files. Mutate `k1`, compact (`standing_on`), then register.
        let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        assert!(
            !store.now().pending.is_empty(),
            "reopened store starts with pending index from head"
        );
        commit(&mut w, put("k1", "GAMMA-T2-TOKEN"));
        assert!(
            store.now().unfiled.len() > 0,
            "row update before keep_index marks row unfiled"
        );
        w.compact().unwrap();
        assert!(
            store.now().pending.is_empty(),
            "standing_on must clear pending after compaction"
        );
        assert!(
            store.now().unfiled.len() == 0,
            "standing_on must clear unfiled after compaction"
        );
        w.keep_index(BY_BODY);
        let snap = store.snapshot();
        assert!(
            snap.indexed(&BY_BODY, b"ALPHA-T2-TOKEN")
                .unwrap()
                .is_empty()
        );
        assert_eq!(snap.indexed(&BY_BODY, b"GAMMA-T2-TOKEN").unwrap().len(), 1);
        assert_eq!(
            snap.indexed(&BY_BODY, b"BETA-T2-UNIQUE-TOKEN")
                .unwrap()
                .len(),
            1
        );

        // Delete `k2` and sweep table `T`: old `made_from_rows` index entry must be erased too.
        w.compact().unwrap();
        ops(&mut w, vec![Op::Delete { key: key("k2") }]).unwrap();
        w.compact_leaving_no_older_of(&[T]).unwrap();
        let unpacked = crate::unpack(&FolderFiles::new(dir.path()), &fk).unwrap();
        assert_eq!(unpacked.unopened, 0);
        assert!(
            !unpacked.holds(b"BETA-T2-UNIQUE-TOKEN"),
            "holds_old_rows_of must rewrite old made_from_rows index files"
        );
    }

    // (2) Duplicate terms in word list rows are rejected by `list_read`.
    {
        let (store, mut w) = Store::open_in_memory();
        let t0 = Id::of(P, &[b"dup-term-0"]);
        let t1 = Id::of(P, &[b"dup-term-1"]);
        ops(&mut w, vec![word_list_op(&key("dup"), vec![t0, t0])]).unwrap();
        let snap = store.snapshot();
        assert!(
            snap.scan(&TABLE_POSTING, b"").is_empty(),
            "duplicate terms must not be packed into postings"
        );
        assert!(
            snap.scan(&TABLE_DOCUMENT, b"").is_empty(),
            "duplicate terms must not produce a word document"
        );

        let mut many_dup: Vec<Id> = (0u8..20).map(|i| Id::of(P, &[b"dup-many", &[i]])).collect();
        many_dup.push(many_dup[3]);
        ops(&mut w, vec![word_list_op(&key("dup-many"), many_dup)]).unwrap();
        let snap = store.snapshot();
        assert!(
            snap.scan(&TABLE_POSTING, b"").is_empty(),
            "large list with duplicate terms must not be packed into postings"
        );

        ops(&mut w, vec![word_list_op(&key("ok"), vec![t0, t1])]).unwrap();
        let snap = store.snapshot();
        assert_eq!(snap.scan(&TABLE_POSTING, b"").len(), 2);
        assert_eq!(snap.scan(&TABLE_DOCUMENT, b"").len(), 1);
    }

    // (3) `check_room_for` rejects with `store.no_room` BEFORE persisting phantom `ERASE_DEBT`.
    {
        let dir = tempfile::tempdir().unwrap();
        let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        let blob = w.stage_blob(b"erase-debt-preflight-payload").unwrap();
        let del = draft("del", "owned-row");
        ops(
            &mut w,
            vec![
                Op::Put {
                    key: del.key,
                    row: Row::new(del.kind, del.place, stamp(), del.body),
                },
                Op::UseBlobFor {
                    key: key("del"),
                    hash: blob,
                },
            ],
        )
        .unwrap();
        w.compact().unwrap();
        assert!(!dir.path().join("folders/erase-debt").exists());
        assert!(!w.folder_bytes.erased_owed.owes(&blob));

        w.keep_within_room(Some(1));
        let grow = Draft::new(key("grow"), K, place(), vec![0x78u8; 256]);
        let refused = ops(
            &mut w,
            vec![
                Op::Delete { key: key("del") },
                Op::Put {
                    key: grow.key,
                    row: Row::new(grow.kind, grow.place, stamp(), grow.body),
                },
            ],
        )
        .expect_err("ordinary mixed change must fail with store.no_room");
        assert_eq!(refused.word, words::NO_ROOM);
        assert!(
            !w.folder_bytes.erased_owed.owes(&blob),
            "rejected change must not record in-memory erase debt"
        );
        assert!(
            !dir.path().join("folders/erase-debt").exists(),
            "rejected change must not persist phantom ERASE_DEBT on disk"
        );
        assert!(store.snapshot().get(&key("del")).is_some());
    }

    // (4) Format stamp is validated read-only BEFORE recovery, and written ONLY AFTER recovery succeeds.
    {
        // (4a) Mismatched format stamp fails BEFORE recovery can touch/truncate `oneiron.journal`.
        let dir1 = tempfile::tempdir().unwrap();
        {
            let (_store, mut w) = Store::open(dir1.path(), fk.clone(), BUILD).unwrap();
            commit(&mut w, put("a", "v1"));
        }
        let journal_path = dir1.path().join(JOURNAL_FILE);
        let mut journal_bytes = std::fs::read(&journal_path).unwrap();
        journal_bytes.extend_from_slice(b"partial");
        std::fs::write(&journal_path, &journal_bytes).unwrap();
        std::fs::write(
            dir1.path().join(FORMAT_FILE),
            format!("{ENGINE_FORMAT}\nbuild wrong-build\n"),
        )
        .unwrap();

        let err = Store::open(dir1.path(), fk.clone(), BUILD)
            .err()
            .expect("wrong format stamp must refuse open");
        assert_eq!(err.word, words::FORMAT_MISMATCH);
        assert_eq!(
            std::fs::read(&journal_path).unwrap(),
            journal_bytes,
            "journal must remain untouched when format stamp fails before recovery"
        );

        // (4b) Old format stamp in `FORMATS_BEFORE` stays unchanged when recovery fails,
        // and upgrades to `ENGINE_FORMAT` only after recovery succeeds.
        let dir2 = tempfile::tempdir().unwrap();
        {
            let (_store, mut w) = Store::open(dir2.path(), fk.clone(), BUILD).unwrap();
            commit(&mut w, put("a", "v1"));
        }
        let old_stamp = format!("core-store journal 10\nbuild {BUILD}\n");
        std::fs::write(dir2.path().join(FORMAT_FILE), &old_stamp).unwrap();

        let wrong_key = Arc::new(FileKey::generate());
        let err = Store::open(dir2.path(), wrong_key, BUILD)
            .err()
            .expect("wrong key must fail journal recovery");
        assert_eq!(err.word, words::KEY_MISMATCH);
        assert_eq!(
            std::fs::read_to_string(dir2.path().join(FORMAT_FILE)).unwrap(),
            old_stamp,
            "format stamp must not be upgraded when recovery fails"
        );

        let (_store, _w) = Store::open(dir2.path(), fk, BUILD).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir2.path().join(FORMAT_FILE)).unwrap(),
            format!("{ENGINE_FORMAT}\nbuild {BUILD}\n"),
            "format stamp must be written once recovery succeeds"
        );
    }
}
