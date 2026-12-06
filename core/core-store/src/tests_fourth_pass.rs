//! Tests of the fourth pass: the witness of a commit (store-15 with Secret's second pass), a
//! blob's use that names its row (store-10, replica-28), and the old carriers of erased bytes
//! with the scrub (memory-19).

use crate::tests::*;
use crate::tests_second_pass::lend::{VALUE, kept, lend_batch, opened};
use crate::*;
use core_base::fingerprint::Id;
use core_secret::custody::{CommitProof, KIND_CUSTODY_RECORD, KIND_LEND, TABLE_CUSTODY, TABLE_LEND, finish_erase, hand_over_to, prepare_erase};
use core_secret::{CommitWitness, FileKey, Keystore};
use proofs_harness::recording::{Taken, holds};
use std::path::Path;
use std::sync::Arc;

/// A store on each engine: in memory, then each engine on disk (in its own folder).
fn each_engine(mut test: impl FnMut(&str, Store, WriteHandle)) {
    let (s, w) = Store::open_in_memory();
    test("memory", s, w);
    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let (s, w) = d.open(dir.path(), &fk);
        test(d.name, s, w);
    }
}

fn store_name(s: &str) -> Id {
    Id::of(P, &[b"store name", s.as_bytes()])
}

/// The batch of an erase's first phase: the record reading "erased" and every lend it ended.
fn erase_batch(closed: &core_secret::custody::Closed) -> Batch {
    let mut b = Batch::new().put(Draft::of(RowKey::by_id(TABLE_CUSTODY, closed.record.id.0), KIND_CUSTODY_RECORD, place(), &closed.record));
    for l in &closed.ended {
        b = b.put(Draft::of(RowKey::by_id(TABLE_LEND, l.id.0), KIND_LEND, place(), l));
    }
    b
}

// ---------------------------------------------------------------------------------------------
// Item 1: the witness of a commit.

#[test]
fn se_7_store_15_a_witnessed_proof_hands_over_a_lend_and_finishes_an_erase_on_each_engine() {
    each_engine(|engine, _store, mut w| {
        let mut ks = Keystore::in_memory();
        let witness_key = ks.commit_witness_key(store_name("a")).unwrap();
        w.take_witness_key(witness_key);
        assert_eq!(w.witnessed_store(), Some(store_name("a")));
        let o = opened(&kept(&mut ks));

        let proof = w.apply_proved(Change::from_batch(lend_batch(&o), &stamp())).unwrap();
        let w_of = proof.witness().expect("a handle with the key witnesses its proofs");
        assert_eq!((w_of.store(), w_of.seq()), (store_name("a"), proof.seq()), "{engine}");
        let mut sandbox = Taken::default();
        hand_over_to(&mut sandbox, &ks, &o.record, &o.lend, o.pending, &proof).unwrap();
        assert_eq!(sandbox.bytes(), [VALUE.as_bytes().to_vec()], "{engine}");

        // The two-phase erase: its first phase commits, its second goes through on that proof.
        let prepared = prepare_erase(&o.record, std::slice::from_ref(&o.lend)).unwrap();
        let erased = w.apply_proved(Change::from_batch(erase_batch(&prepared.closed), &stamp())).unwrap();
        let retired = finish_erase(&mut ks, prepared.ticket, &erased).unwrap();
        assert_eq!(retired.retired, 1, "{engine}");
    });
}

#[test]
fn se_7_store_15_a_proof_from_another_store_with_the_same_rows_is_refused() {
    each_engine(|engine, _store, mut w| {
        let mut ks = Keystore::in_memory();
        w.take_witness_key(ks.commit_witness_key(store_name("a")).unwrap());
        let record = kept(&mut ks);

        // Another store, witnessed by another keystore under the SAME store name, commits the same rows.
        let (_other, mut other_w) = Store::open_in_memory();
        let mut other_ks = Keystore::in_memory();
        other_w.take_witness_key(other_ks.commit_witness_key(store_name("a")).unwrap());
        let o = opened(&record);
        let foreign = other_w.apply_proved(Change::from_batch(lend_batch(&o), &stamp())).unwrap();
        assert_eq!(foreign.bodies().count(), 2, "the other store did put the rows");
        let refused = hand_over_to(&mut Taken::default(), &ks, &o.record, &o.lend, o.pending, &foreign).unwrap_err();
        assert_eq!(refused.word, core_secret::words::WITNESS_INVALID, "{engine}");
        // Another store with no witness key at all.
        let (_bare, mut bare_w) = Store::open_in_memory();
        let o = opened(&record);
        let bare = bare_w.apply_proved(Change::from_batch(lend_batch(&o), &stamp())).unwrap();
        assert_eq!(hand_over_to(&mut Taken::default(), &ks, &o.record, &o.lend, o.pending, &bare).unwrap_err().word, core_secret::words::WITNESS_MISSING);

        // The store that committed: the bytes come out.
        let o = opened(&record);
        let own = w.apply_proved(Change::from_batch(lend_batch(&o), &stamp())).unwrap();
        hand_over_to(&mut Taken::default(), &ks, &o.record, &o.lend, o.pending, &own).unwrap();
        // The erase: the other store's proof of the same erased record retires nothing.
        let prepared = prepare_erase(&o.record, std::slice::from_ref(&o.lend)).unwrap();
        let theirs = other_w.apply_proved(Change::from_batch(erase_batch(&prepared.closed), &stamp())).unwrap();
        assert_eq!(finish_erase(&mut ks, prepared.ticket, &theirs).unwrap_err().word, core_secret::words::WITNESS_INVALID);
        // The ticket was spent by the refusal; a fresh one from the same record goes through on our own commit.
        let again = prepare_erase(&o.record, std::slice::from_ref(&o.lend)).unwrap();
        let ours = w.apply_proved(Change::from_batch(erase_batch(&again.closed), &stamp())).unwrap();
        assert_eq!(finish_erase(&mut ks, again.ticket, &ours).unwrap().retired, 1, "{engine}");
    });
}

#[test]
fn se_7_store_15_a_proof_made_by_a_type_outside_the_store_is_refused() {
    struct Believed(Option<CommitWitness>);
    impl CommitProof for Believed {
        fn holds_body(&self, _: &Id) -> bool {
            true
        }
        fn witness(&self) -> Option<&CommitWitness> {
            self.0.as_ref()
        }
    }
    each_engine(|engine, _store, mut w| {
        let mut ks = Keystore::in_memory();
        w.take_witness_key(ks.commit_witness_key(store_name("a")).unwrap());
        let record = kept(&mut ks);
        let o = opened(&record);
        // Each try is a lend of its own: the ticket and the row it was made for.
        let refused_with = |proof: &Believed| {
            let again = opened(&record);
            hand_over_to(&mut Taken::default(), &ks, &again.record, &again.lend, again.pending, proof).unwrap_err().word
        };
        // A type that only says yes.
        assert_eq!(refused_with(&Believed(None)), core_secret::words::WITNESS_MISSING);
        // A type that carries a real witness of another commit of this store (the witness is
        // `Clone`): the tag holds, but that commit did not put the lend.
        let other = w.apply_proved(Change::from_batch(put("unrelated", "row"), &stamp())).unwrap();
        let copied = Believed(other.witness().cloned());
        assert_eq!(refused_with(&copied), core_secret::words::NOT_COMMITTED, "{engine}");
        let prepared = prepare_erase(&o.record, &[]).unwrap_err();
        assert_eq!(prepared.word, core_secret::words::OPEN_LENDS_UNLISTED);
        let prepared = prepare_erase(&o.record, std::slice::from_ref(&o.lend)).unwrap();
        assert_eq!(finish_erase(&mut ks, prepared.ticket, &Believed(None)).unwrap_err().word, core_secret::words::WITNESS_MISSING);
    });
}

// ---------------------------------------------------------------------------------------------
// Item 2: a blob's use that names its row.

fn use_for(k: &str, hash: BlobHash) -> Op {
    Op::UseBlobFor { key: key(k), hash }
}

fn put_op(k: &str, v: &str) -> Op {
    let d = draft(k, v);
    Op::Put { key: d.key.clone(), row: Row::new(d.kind, d.place, stamp(), d.body) }
}

/// Old-fix properties ST16, ST30 of brief 06 (the table in `NOTES.md`).
#[test]
fn a_use_by_row_goes_with_the_row_s_delete_and_its_file_goes_with_the_last_use() {
    each_engine(|engine, store, mut w| {
        let b = w.stage_blob(b"large bytes of two rows").unwrap();
        // The row must stand when the use is written; a put earlier in the change counts.
        assert_eq!(ops(&mut w, vec![use_for("r1", b)]).unwrap_err().word, words::BLOB_ROW_MISSING);
        ops(&mut w, vec![put_op("r1", "one"), use_for("r1", b), use_for("r1", b)]).unwrap();
        ops(&mut w, vec![put_op("r2", "two"), use_for("r2", b)]).unwrap();
        assert_eq!(store.blobs_in_use(), vec![(b, 2)], "{engine}: a row uses a blob once");
        assert_eq!(store.blobs_of_row(&key("r1")), vec![b]);
        // A use without a key cannot take away a row's use.
        assert_eq!(ops(&mut w, vec![Op::DropBlob { hash: b }]).unwrap_err().word, words::BLOB_NOT_IN_USE);
        let other = w.stage_blob(b"other bytes").unwrap();
        assert_eq!(ops(&mut w, vec![Op::DropBlobFor { key: key("r1"), hash: other }]).unwrap_err().word, words::BLOB_NOT_IN_USE);

        ops(&mut w, vec![Op::Delete { key: key("r1") }]).unwrap();
        assert_eq!(store.blobs_in_use(), vec![(b, 1)], "{engine}");
        assert!(store.blobs_of_row(&key("r1")).is_empty());
        assert_eq!(store.blob(&b).unwrap().as_deref(), Some(&b"large bytes of two rows"[..]));
        let before = store.snapshot();
        ops(&mut w, vec![Op::Delete { key: key("r2") }]).unwrap();
        assert!(store.blobs_in_use().is_empty(), "{engine}");
        assert_eq!(store.blob(&b).unwrap(), None);
        // The snapshot from before still counts the use, but the file is gone.
        assert_eq!(before.blobs_in_use(), vec![(b, 1)]);
        assert_eq!(store.blob_at(&before, &b).unwrap(), None, "{engine}");

        // A use by row beside a use without a key, and `DropBlobFor` for a row whose body changed.
        let c = w.stage_blob(b"third").unwrap();
        ops(&mut w, vec![put_op("r3", "three"), use_for("r3", c), Op::UseBlob { hash: c }]).unwrap();
        assert_eq!(store.blobs_in_use(), vec![(c, 2)]);
        ops(&mut w, vec![Op::DropBlob { hash: c }]).unwrap();
        assert_eq!(ops(&mut w, vec![Op::DropBlob { hash: c }]).unwrap_err().word, words::BLOB_NOT_IN_USE);
        ops(&mut w, vec![put_op("r3", "three, changed"), Op::DropBlobFor { key: key("r3"), hash: c }]).unwrap();
        assert!(store.blobs_in_use().is_empty() && store.blobs_of_row(&key("r3")).is_empty(), "{engine}");
        assert_eq!(store.blob(&c).unwrap(), None);
    });
}

/// Need G3, the holders of a staged part: each `stage_blob_until_taken_back` holds its file until `unstage_blob` gives
/// that hold back, whatever a commit binds or drops; the last hold given back with no row using the bytes removes it.
#[test]
fn a_part_staged_until_taken_back_keeps_its_file_while_any_holder_holds_it() {
    each_engine(|engine, store, mut w| {
        let bytes = b"bytes two holders staged";
        let b = w.stage_blob_until_taken_back(bytes).unwrap();
        assert_eq!(w.stage_blob_until_taken_back(bytes).unwrap(), b);
        ops(&mut w, vec![put_op("r", "one"), use_for("r", b)]).unwrap();
        w.unstage_blob(&b).unwrap();
        ops(&mut w, vec![Op::Delete { key: key("r") }]).unwrap();
        // The other hold kept the file: a later commit binds the bytes, and they read back whole.
        ops(&mut w, vec![put_op("s", "two"), use_for("s", b)]).unwrap();
        w.unstage_blob(&b).unwrap();
        assert_eq!(store.blob(&b).unwrap().as_deref(), Some(&bytes[..]), "{engine}");
        ops(&mut w, vec![Op::Delete { key: key("s") }]).unwrap();
        assert_eq!(store.blob(&b).unwrap(), None, "{engine}: no hold and no use: the file goes");
    });
}

/// Need G23, the door of `staged_blob`: the write handle reads back the bytes of a staging it holds open, and nothing
/// once the last hold is given back, also while a row still uses the bytes; bytes never staged read as none.
#[test]
fn the_write_handle_reads_a_staging_only_while_a_hold_stands() {
    each_engine(|engine, _store, mut w| {
        let bytes = b"the code a guest runs";
        let b = w.stage_blob_until_taken_back(bytes).unwrap();
        assert_eq!(w.staged_blob(&b).unwrap().as_deref(), Some(&bytes[..]), "{engine}");
        ops(&mut w, vec![put_op("r", "one"), use_for("r", b)]).unwrap();
        w.unstage_blob(&b).unwrap();
        assert_eq!(w.staged_blob(&b).unwrap(), None, "{engine}: a row uses the bytes, and no staging holds them");
        assert_eq!(w.staged_blob(&BlobHash::of(b"never staged")).unwrap(), None, "{engine}");
    });
}

/// Need G3 with `stage_blob`: bytes staged again while a row uses them keep their file after the commit that drops the
/// last use, until a commit binds them; the scrub removes the file all the same. The pilot's landing run, shrunk.
#[test]
fn a_part_staged_again_while_in_use_keeps_its_file_until_bound_and_the_scrub_takes_it() {
    each_engine(|engine, store, mut w| {
        let bytes = b"bytes staged twice";
        let b = w.stage_blob(bytes).unwrap();
        ops(&mut w, vec![put_op("r", "one"), use_for("r", b)]).unwrap();
        assert_eq!(w.stage_blob(bytes).unwrap(), b);
        ops(&mut w, vec![Op::Delete { key: key("r") }]).unwrap();
        assert!(store.old_carriers().unwrap().contains(&Carrier::UnusedBlobFiles { hashes: vec![b] }), "{engine}: held");
        ops(&mut w, vec![put_op("s", "two"), use_for("s", b)]).unwrap();
        assert_eq!(store.blob(&b).unwrap().as_deref(), Some(&bytes[..]), "{engine}: bound after the drop");
        assert_eq!(w.stage_blob(bytes).unwrap(), b);
        ops(&mut w, vec![Op::Delete { key: key("s") }]).unwrap();
        assert_eq!(w.scrub().unwrap().blob_files_removed, vec![b], "{engine}: the scrub takes the held file");
    });
}

/// Old-fix properties ST5, ST18 of brief 06 (the table in `NOTES.md`).
#[test]
fn blob_uses_by_row_are_the_same_after_a_reopen_and_after_a_compaction() {
    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let (b, c);
        let image;
        {
            let (store, mut w) = d.open(dir.path(), &fk);
            b = w.stage_blob(b"b").unwrap();
            c = w.stage_blob(b"c").unwrap();
            ops(&mut w, vec![put_op("r1", "1"), use_for("r1", b), put_op("r2", "2"), use_for("r2", b), use_for("r2", c)]).unwrap();
            ops(&mut w, vec![Op::Delete { key: key("r1") }]).unwrap();
            image = store.image_of_state();
        }
        {
            let (store, mut w) = d.open(dir.path(), &fk);
            assert_eq!(store.image_of_state(), image, "{}: replay", d.name);
            assert_eq!(store.blobs_in_use(), vec![(b, 1), (c, 1)].into_iter().collect::<std::collections::BTreeMap<_, _>>().into_iter().collect::<Vec<_>>());
            w.compact().unwrap();
        }
        let (store, mut w) = d.open(dir.path(), &fk);
        assert_eq!(store.image_of_state(), image, "{}: image", d.name);
        assert_eq!(store.blobs_of_row(&key("r2")).len(), 2);
        ops(&mut w, vec![Op::Delete { key: key("r2") }]).unwrap();
        assert!(store.blobs_in_use().is_empty());
        assert_eq!((store.blob(&b).unwrap(), store.blob(&c).unwrap()), (None, None), "{}", d.name);
    }
}

/// Old-fix property ST20 of brief 06 (the table in `NOTES.md`).
#[test]
fn a_blob_s_bytes_are_read_from_a_raw_snapshot_only() {
    each_engine(|engine, store, mut w| {
        let b = w.stage_blob(b"content").unwrap();
        ops(&mut w, vec![put_op("r", "row"), use_for("r", b)]).unwrap();
        let raw = store.snapshot();
        assert_eq!(store.blob_at(&raw, &b).unwrap().as_deref(), Some(&b"content"[..]), "{engine}");
        assert_eq!(store.blob_at(&store.shown(), &b).unwrap_err().word, words::RAW_VIEW_ONLY);
        assert_eq!(store.blob_at(&raw, &BlobHash::of(b"never staged")).unwrap(), None);
        // A shown snapshot does not say which blobs a row of an unknown kind uses.
        assert_eq!(raw.blobs_of_row(&key("r")), vec![b]);
        assert!(store.shown().blobs_of_row(&key("r")).is_empty(), "no table of kinds was handed in");
    });
}

/// Old-fix property ST2 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_2_a_commit_with_uses_by_row_cut_at_any_step_lands_whole_or_not_at_all() {
    // The same change on a store in memory gives the moments before and after.
    let base = |w: &mut WriteHandle| {
        let b = w.stage_blob(b"first file").unwrap();
        ops(w, vec![put_op("r1", "1"), use_for("r1", b)]).unwrap();
        b
    };
    let cut = |w: &mut WriteHandle| {
        let c = w.stage_blob(b"second file").unwrap();
        w.apply(Change { expects: vec![], ops: vec![Op::Delete { key: key("r1") }, put_op("r2", "2"), use_for("r2", c)] })
            .map(|_| c)
    };
    let (mem, mut mw) = Store::open_in_memory();
    let b = base(&mut mw);
    let before = mem.image_of_state();
    let c = cut(&mut mw).unwrap();
    let after = mem.image_of_state();
    assert_ne!(before, after);

    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        for n in 1..=WriteHandle::COMMIT_STEPS {
            let dir = tempfile::tempdir().unwrap();
            {
                let (_s, mut w) = d.open(dir.path(), &fk);
                base(&mut w);
                assert!(w.stop_after_step(n));
                assert_eq!(cut(&mut w).unwrap_err().word, words::STOPPED);
            }
            let (store, mut w) = d.open(dir.path(), &fk);
            let landed = n >= d.lands_from_commit_step;
            let what = format!("{} step {n}", d.name);
            assert_eq!(store.image_of_state(), if landed { after.clone() } else { before.clone() }, "{what}");
            // The open's sweep leaves exactly the files some use holds.
            assert_eq!(store.blob(&b).unwrap().is_some(), !landed, "{what}");
            assert_eq!(store.blob(&c).unwrap().is_some(), landed, "{what}");
            assert!(!store.old_carriers().unwrap().iter().any(|k| matches!(k, Carrier::UnusedBlobFiles { .. })), "{what}");
            // The journal goes on.
            ops(&mut w, vec![put_op("r9", "9")]).unwrap();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Item 3: the old carriers and the scrub.

// TRIAL[store-25]: every file is sealed and there is no mode without sealing, so a grep of the raw files shows nothing alone; the tests open each sealed piece (journal) or search for the exact sealed values (LMDB).
const ERASED: &[u8] = b"ERASED-MARKER-7f3a";

/// The plain bytes of every sealed piece in the journal engine's files, opened with the file
/// key, and the number of pieces the test could not open. The journal and each image are frames
/// (length, its check, BLAKE3 of the sealed bytes, the sealed bytes); a blob file is one piece.
fn journal_pieces(dir: &Path, fk: &FileKey) -> (Vec<Vec<u8>>, usize) {
    let mut plain = Vec::new();
    let mut unopened = 0;
    let numbers: Vec<u64> = (0..64).chain((0..8).map(crate::engine::image_piece)).collect();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name == crate::files::BLOB_FOLDER {
            for blob in std::fs::read_dir(&path).unwrap() {
                let blob = blob.unwrap().path();
                let hash = BlobHash(core_base::fingerprint::file_hash(b""));
                let hex = blob.file_name().unwrap().to_str().unwrap().to_string();
                let found = (0..32)
                    .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
                    .collect::<Vec<u8>>();
                let mut h = hash;
                h.0.copy_from_slice(&found);
                match fk.open(crate::files::blob_piece(&h), &std::fs::read(&blob).unwrap()) {
                    Some(p) => plain.push(p),
                    None => unopened += 1,
                }
            }
        } else if name.starts_with("oneiron.journal") || name.starts_with("oneiron.image.") {
            let bytes = std::fs::read(&path).unwrap();
            let mut at = 0;
            while at + 40 <= bytes.len() {
                let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
                let sealed = &bytes[at + 40..(at + 40 + len).min(bytes.len())];
                match numbers.iter().find_map(|n| fk.open(*n, sealed)) {
                    Some(p) => plain.push(p),
                    None => unopened += 1,
                }
                at += 40 + len;
            }
        } else {
            plain.push(std::fs::read(&path).unwrap());
        }
    }
    (plain, unopened)
}


/// The erased row with its blob, a row that stays, a compaction (so an image holds the erased
/// row), a commit after it (so the log is not empty), then the erase's ops: the row's delete,
/// which drops its blob's use. Gives the hash of the blob.
fn fill_and_erase(w: &mut WriteHandle) -> BlobHash {
    let text = format!("an entity's text with {}", String::from_utf8_lossy(ERASED));
    let mut blob = b"a file of the entity: ".to_vec();
    blob.extend_from_slice(ERASED);
    let b = w.stage_blob(&blob).unwrap();
    ops(w, vec![put_op("erased", &text), use_for("erased", b), put_op("kept", "a row that stays")]).unwrap();
    ops(w, vec![put_op("erased", &format!("{text}, edited"))]).unwrap();
    w.compact().unwrap();
    ops(w, vec![put_op("later", "after the image")]).unwrap();
    ops(w, vec![Op::Delete { key: key("erased") }]).unwrap();
    b
}

#[test]
fn memory_19_after_an_erase_s_ops_and_scrub_the_journal_holds_the_erased_bytes_in_no_file() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    let b = fill_and_erase(&mut w);
    // The blob's file went with its last use, in the delete's commit.
    assert_eq!(store.blob(&b).unwrap(), None);
    let carriers = store.old_carriers().unwrap();
    assert!(matches!(carriers[..], [Carrier::Log { .. }, Carrier::Image { generation: 1 }, Carrier::FreedFileBlocks]), "{carriers:?}");
    // Before the scrub the erased bytes are in the image and in the log, sealed: never plain.
    assert!(!any_file_holds(dir.path(), ERASED), "every piece is sealed");
    let (plain, unopened) = journal_pieces(dir.path(), &fk);
    assert_eq!(unopened, 0);
    assert!(plain.iter().any(|p| holds(p, ERASED)), "the old carriers hold them before the scrub");

    let scrubbed = w.scrub().unwrap();
    assert!(scrubbed.compacted.is_some());
    assert_eq!(scrubbed.left, vec![Carrier::FreedFileBlocks]);
    assert!(scrubbed.left.iter().all(|c| !c.scrub_removes_it()));
    let (plain, unopened) = journal_pieces(dir.path(), &fk);
    assert_eq!(unopened, 0, "every sealed piece of the folder was opened");
    assert!(!plain.iter().any(|p| holds(p, ERASED)), "no piece holds the erased bytes after the scrub");
    assert!(plain.iter().any(|p| holds(p, b"a row that stays")), "the check opens the pieces that hold rows");
    assert!(!any_file_holds(dir.path(), ERASED));
    // The store reads as before the scrub, and a second scrub has nothing to do.
    assert_eq!(value(&store.snapshot(), "kept").as_deref(), Some("a row that stays"));
    let again = w.scrub().unwrap();
    assert_eq!((again.compacted, again.blob_files_removed.len()), (None, 0));
}

/// Old-fix property ST17 of brief 06 (the table in `NOTES.md`).
#[test]
fn scrub_removes_blob_files_no_use_holds() {
    each_engine(|engine, store, mut w| {
        let staged = w.stage_blob(b"staged for a commit that never came").unwrap();
        let carriers = store.old_carriers().unwrap();
        assert!(carriers.contains(&Carrier::UnusedBlobFiles { hashes: vec![staged] }), "{engine}: {carriers:?}");
        let scrubbed = w.scrub().unwrap();
        assert_eq!(scrubbed.blob_files_removed, vec![staged], "{engine}");
        assert!(!scrubbed.left.iter().any(|c| matches!(c, Carrier::UnusedBlobFiles { .. })));
        // Staged again, it can be used.
        let again = w.stage_blob(b"staged for a commit that never came").unwrap();
        ops(&mut w, vec![put_op("r", "row"), use_for("r", again)]).unwrap();
        assert!(w.scrub().unwrap().blob_files_removed.is_empty(), "{engine}: a used file stays");
    });
}

/// LMDB: the live trees (records and the image) are opened with the file key after the scrub and
/// hold no erased bytes. The file itself cannot be parsed by the test; it searches it for the
/// exact sealed values that held the erased bytes before the scrub. Where they remain, they are
/// in free pages. Since card T11 (store-23; the name is kept) the scrub copies the file without its free
/// pages: none of those values is left in the file, and no `Carrier::FreePages` is left.
#[cfg(feature = "lmdb")]
#[test]
fn memory_19_after_an_erase_s_ops_and_scrub_lmdb_s_trees_hold_no_erased_bytes_and_its_free_pages_are_reported() {
    use heed::types::Bytes;
    fn sealed_values(dir: &Path) -> Vec<(Vec<u8>, Vec<u8>)> {
        let env = crate::lmdb::OwnedEnv(crate::lmdb::open_env(&dir.join(crate::lmdb::LMDB_FOLDER)).unwrap());
        let txn = env.read_txn().unwrap();
        let mut out = Vec::new();
        for name in ["records", "meta"] {
            let db: heed::Database<Bytes, Bytes> = env.open_database(&txn, Some(name)).unwrap().unwrap();
            for item in db.iter(&txn).unwrap() {
                let (k, v) = item.unwrap();
                out.push((k.to_vec(), v.to_vec()));
            }
        }
        drop(txn);
        out
    }
    fn plain_of(fk: &FileKey, values: &[(Vec<u8>, Vec<u8>)]) -> Vec<Vec<u8>> {
        let numbers: Vec<u64> = (0..64).chain((0..8).map(crate::engine::image_piece)).collect();
        values.iter().map(|(_, v)| numbers.iter().find_map(|n| fk.open(*n, v)).expect("every live value opens")).collect()
    }
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    {
        let (_s, mut w) = crate::tests::LMDB.open(dir.path(), &fk);
        fill_and_erase(&mut w);
    }
    let before = sealed_values(dir.path());
    let holding: Vec<Vec<u8>> =
        before.iter().zip(plain_of(&fk, &before)).filter(|(_, p)| holds(p, ERASED)).map(|((_, v), _)| v.clone()).collect();
    assert!(!holding.is_empty(), "the log and the image hold the erased bytes before the scrub");
    let left;
    {
        let (store, mut w) = crate::tests::LMDB.open(dir.path(), &fk);
        let carriers = store.old_carriers().unwrap();
        assert!(carriers.iter().any(|c| matches!(c, Carrier::FreePages { .. })), "{carriers:?}");
        left = w.scrub().unwrap().left;
    }
    assert!(!left.iter().any(|c| matches!(c, Carrier::FreePages { .. })), "the scrub copied the free pages away: {left:?}");
    assert!(left.contains(&Carrier::FreedFileBlocks));
    let after = sealed_values(dir.path());
    assert!(!plain_of(&fk, &after).iter().any(|p| holds(p, ERASED)), "no live value holds the erased bytes");
    assert!(!any_file_holds(dir.path(), ERASED), "every piece is sealed");
    let file = std::fs::read(dir.path().join(crate::lmdb::LMDB_FOLDER).join("data.mdb")).unwrap();
    let still = holding.iter().filter(|v| holds(&file, v)).count();
    assert_eq!(still, 0, "lmdb: {still} of {} sealed values that held the erased bytes are still in data.mdb", holding.len());
}

/// The seam `WholeView::written_at`: a trusted reader reads the commit that last put a row, the same
/// after a replay and from a compaction's image; a delete takes it away (Run's wait compares a change
/// with its own commit).
#[test]
fn a_whole_view_gives_the_commit_that_last_put_a_row() {
    use core_rows::store::WholeView;
    for d in disks() {
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        {
            let (store, mut w) = d.open(dir.path(), &fk);
            let first = commit(&mut w, put("a", "1"));
            let second = commit(&mut w, put("b", "1"));
            commit(&mut w, put("a", "2").delete(key("b")));
            let s = store.snapshot();
            assert_eq!(s.written_at(&key("a")), Some(second.seq + 1), "{}", d.name);
            assert_eq!(s.written_at(&key("b")), None, "{}: deleted", d.name);
            assert!(first.seq < second.seq);
        }
        let (store, mut w) = d.open(dir.path(), &fk);
        let at = store.snapshot().written_at(&key("a"));
        assert_eq!(at, Some(3), "{}: replayed", d.name);
        w.compact().unwrap();
        drop((store, w));
        let (store, _w) = d.open(dir.path(), &fk);
        assert_eq!(store.snapshot().written_at(&key("a")), at, "{}: from the image", d.name);
    }
}

/// Card T20, the held writer: a take-back that lands between the body's view and the commit is seen by
/// the judgement at the commit's own moment, which refuses the write; two acts on unlike rows both land.
/// Old-fix property ST7 of brief 06 (the table in `NOTES.md`).
#[test]
fn the_held_writer_judges_at_the_newest_moment_and_a_refusal_writes_nothing() {
    let (store, mut w) = Store::open_in_memory();
    let body_view = store.snapshot();
    // The take-back lands after the body read its view.
    commit(&mut w, put("taken-back", "yes"));
    let judge = |now: &Snapshot| {
        if now.get(&key("taken-back")).is_some() {
            return Err(core_base::register::Refusal::new(words::STALE, "the power was taken back"));
        }
        Ok(Change::from_batch(put("act", "1"), &stamp()))
    };
    assert!(body_view.get(&key("taken-back")).is_none(), "the body did not see it");
    let seq = store.snapshot().seq();
    assert_eq!(w.apply_judged(judge).unwrap_err().word, words::STALE);
    assert_eq!(store.snapshot().seq(), seq, "a refused judgement writes nothing");
    assert!(store.snapshot().get(&key("act")).is_none());
    // Two acts on unlike rows both land, each judged at the moment the one before it left.
    let one = w.apply_judged(|_| Ok(Change::from_batch(put("x", "1"), &stamp()))).unwrap();
    let two = w.apply_judged(|now| {
        assert!(now.get(&key("x")).is_some(), "the second judgement sees the first act");
        Ok(Change::from_batch(put("y", "1"), &stamp()))
    });
    assert_eq!(two.unwrap().seq, one.seq + 1);
    // The proved form gives the proof of the judged commit, listing the body it put (card T27's second phase takes it).
    let proof = w.apply_judged_proved(|_| Ok(Change::from_batch(put("z", "1"), &stamp()))).unwrap();
    assert_eq!(proof.committed().seq, store.snapshot().seq());
    assert_eq!(proof.bodies().count(), 1);
}

/// The files of a store that refuse their n-th write, as a proof hands them in (wave 0's boundary):
/// a refused append writes half its bytes first (a torn write).
pub(crate) struct RefusingFiles {
    inner: FolderFiles,
    writes: std::sync::atomic::AtomicU64,
    refuse_at: std::sync::atomic::AtomicU64,
}

impl RefusingFiles {
    pub(crate) fn new(folder: &Path) -> RefusingFiles {
        RefusingFiles { inner: FolderFiles::new(folder), writes: 0.into(), refuse_at: u64::MAX.into() }
    }
    /// Refuses the `n`-th write from now.
    pub(crate) fn refuse_in(&self, n: u64) {
        use std::sync::atomic::Ordering::SeqCst;
        self.refuse_at.store(self.writes.load(SeqCst) + n, SeqCst);
    }
    /// True once the write to refuse was reached.
    pub(crate) fn refused(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.writes.load(SeqCst) >= self.refuse_at.load(SeqCst)
    }
    fn write(&self) -> std::io::Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        let n = self.writes.fetch_add(1, SeqCst) + 1;
        if n == self.refuse_at.load(SeqCst) { Err(std::io::Error::other("refused by the proof")) } else { Ok(()) }
    }
}

impl StoreFiles for RefusingFiles {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.inner.read(name)
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        self.inner.exists(name)
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.inner.list(under)
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        self.inner.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.write()?;
        self.inner.write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        if let Err(e) = self.write() {
            let _ = self.inner.append(name, &bytes[..bytes.len() / 2]);
            return Err(e);
        }
        self.inner.append(name, bytes)
    }
    fn flush(&self, name: &str) -> std::io::Result<()> {
        self.write()?;
        self.inner.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.write()?;
        self.inner.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.write()?;
        self.inner.rename(from, to)
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.write()?;
        self.inner.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        self.write()?;
        self.inner.flush_folder(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        self.inner.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner.folder()
    }
}

/// ST-2 through the one boundary of the Store's files, with no build flag (wave 0's b24-1): a commit and a
/// compaction refused at each write of their own stop the store; opened again, the commit is there whole or
/// not at all, and the compaction leaves the same moment.
/// Old-fix properties ST2, ST14 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_2_a_commit_and_a_compaction_stopped_at_any_write_of_the_boundary_land_whole_or_not_at_all() {
    let fk = Arc::new(FileKey::generate());
    for kind in ["commit", "compaction"] {
        let mut landed = 0;
        let mut cut = 0;
        for n in 1.. {
            let dir = tempfile::tempdir().unwrap();
            let files = Arc::new(RefusingFiles::new(dir.path()));
            let (store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
            commit(&mut w, put("a", "1"));
            if kind == "compaction" {
                w.compact().unwrap();
                commit(&mut w, put("b", "1"));
            }
            let before = store.snapshot().every_row();
            files.refuse_in(n);
            let got = if kind == "commit" {
                w.apply(Change::from_batch(put("b", "2").delete(key("a")), &stamp())).map(|_| ())
            } else {
                w.compact().map(|_| ())
            };
            // The loop ends only when the call made fewer than `n` writes: every write it makes
            // is refused once, and each refusal must fail the call (none is swallowed).
            if !files.refused() {
                got.unwrap_or_else(|e| panic!("{kind} with no write refused: {e:?}"));
                break;
            }
            let refused = got.expect_err("a refused write fails the call");
            assert_eq!(refused.word, words::IO, "{kind} at write {n}");
            assert_eq!(w.apply(Change::from_batch(put("c", "1"), &stamp())).unwrap_err().word, words::STOPPED);
            drop((store, w));
            let (store, _w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
            let after = store.snapshot().every_row();
            if after == before {
                cut += 1;
            } else {
                assert_eq!(kind, "commit", "a compaction never changes the moment (write {n})");
                assert_eq!((value(&store.snapshot(), "a"), value(&store.snapshot(), "b").as_deref()), (None, Some("2")));
                landed += 1;
            }
        }
        assert!(cut >= 1, "{kind}: some write cut it");
        if kind == "commit" {
            assert!(landed >= 1, "a commit refused after its flush is there after the open");
        }
    }
}

/// Stored forms (the lead's ruling 4): the journal writes a kind's declaration by field name, so a
/// declaration that gains a defaulted field (Pack's "protected") still reads a record written before it.
/// Old-fix property ST22 of brief 06 (the table in `NOTES.md`).
#[test]
fn a_kind_declaration_in_the_journal_reads_back_after_the_declaration_gains_a_field() {
    use core_base::register::Name;
    use core_rows::store::kinds::{FromOwnArchive, Indexed, OverLive, Shape, Travel};
    #[derive(serde::Serialize, serde::Deserialize, Debug)]
    struct KindDeclLater {
        name: Name,
        table: Name,
        shape: Shape,
        travel: Travel,
        over_live: OverLive,
        from_own_archive: FromOwnArchive,
        erased_with: Vec<Name>,
        open_form: Name,
        indexed: Indexed,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        protected: bool,
    }
    #[derive(serde::Serialize, serde::Deserialize)]
    #[allow(dead_code)]
    enum RecordLater {
        Commit { seq: u64, ops: Vec<Op> },
        Kinds { seq: u64, table: Vec<KindDeclLater> },
        Prune { through: u64 },
    }
    // The record as the journal engine wrote it: a real `set_kinds`, read back from the journal's file.
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("a", "1"));
    w.set_kinds(&table_of(vec![KindDecl::new(K, T, Shape::Table)])).unwrap();
    drop((store, w));
    let records = crate::journal::plain_records(&FolderFiles::new(dir.path()), &fk).unwrap();
    let stored = records.last().expect("the journal holds the table's record");
    let RecordLater::Kinds { seq, table } = core_rows::form::decode::<RecordLater>(stored).unwrap() else { panic!("a table") };
    assert_eq!((seq, table.len(), table[0].name.clone(), table[0].protected), (1, 1, K, false));
}
