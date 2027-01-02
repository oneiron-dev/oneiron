//! Large bytes that arrive a piece at a time, through the public Store door, on every engine.

use super::*;
use crate::tests::{BUILD, JOURNAL, ops};
use crate::tests_fourth_pass::RefusingFiles;
use crate::{BlobUploadFinished, Op, Store, WriteHandle};
use core_base::{Id, Purpose};
use sha2::{Digest, Sha256};

const KIB: usize = 1024;

fn upload_id(name: &str) -> Id {
    Id::of(Purpose::new("test.store.upload"), &[name.as_bytes()])
}

/// Bytes with no period a block or a piece could hide.
fn bytes_of(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as u8
    };
    std::iter::repeat_with(next).take(len).collect()
}

/// Uploads `plain` in pieces of the lengths given, over and over, and finishes it.
fn upload(w: &mut WriteHandle, name: &str, plain: &[u8], pieces: &[usize]) -> BlobUploadFinished {
    let id = upload_id(name);
    w.begin_blob_upload(id, 1).unwrap();
    let (mut at, mut lengths) = (0, pieces.iter().cycle());
    while at < plain.len() {
        let end = plain.len().min(at + lengths.next().unwrap());
        assert_eq!(
            w.append_blob_upload(id, at as u64, &plain[at..end], 1)
                .unwrap(),
            end as u64
        );
        assert_eq!(w.blob_upload_offset(id), Some(end as u64));
        at = end;
    }
    let done = w.finish_blob_upload_until_taken_back(id).unwrap();
    assert_eq!(w.blob_upload_offset(id), None);
    done
}

fn blob_folder(dir: &Path) -> Vec<String> {
    let names = fs::read_dir(dir.join(BLOB_FOLDER)).unwrap();
    let mut names: Vec<String> = names
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn refused<T: std::fmt::Debug>(result: Result<T, Refusal>) -> Refusal {
    let refusal = result.unwrap_err();
    assert_eq!(refusal.word, STAGING_NOT_WRITTEN, "{refusal}");
    refusal
}

/// Every length around the edges of a block, in pieces aligned with no block: both digests, the whole, and stretches.
fn round_trips(store: &Store, w: &mut WriteHandle) {
    let lengths = [
        0,
        1,
        100,
        BLOB_CHUNK_SIZE - 1,
        BLOB_CHUNK_SIZE,
        BLOB_CHUNK_SIZE + 1,
        2 * BLOB_CHUNK_SIZE,
        3 * KIB * KIB + 512 * KIB,
        3 * KIB * KIB + 7,
    ];
    let pieces: [&[usize]; 4] = [
        &[64 * KIB],
        &[100 * KIB],
        &[512 * KIB],
        &[1, 300 * KIB, 77, BLOB_CHUNK_SIZE],
    ];
    for (n, len) in lengths.into_iter().enumerate() {
        for (m, pieces) in pieces.into_iter().enumerate() {
            let plain = bytes_of(len, (n * 10 + m + 1) as u64 * 7_919);
            let done = upload(w, "round trip", &plain, pieces);
            let expected = BlobUploadFinished {
                hash: BlobHash::of(&plain),
                bytes: len as u64,
                sha256: Sha256::digest(&plain).into(),
            };
            assert_eq!(done, expected, "{len} bytes in pieces of {pieces:?}");
            ops(w, vec![Op::UseBlob { hash: done.hash }]).unwrap();
            w.unstage_blob(&done.hash).unwrap();
            assert_eq!(store.blob_len(&done.hash).unwrap(), Some(len as u64));
            assert!(
                store.blob(&done.hash).unwrap().unwrap() == plain,
                "{len} bytes in pieces of {pieces:?}"
            );
            let mut random = bytes_of(64, len as u64 + 3).into_iter().map(usize::from);
            for _ in 0..8 {
                let mut up_to = |most: usize| {
                    (random.next().unwrap() * 65_536
                        + random.next().unwrap() * 256
                        + random.next().unwrap())
                        % (most + 1)
                };
                let from = up_to(len);
                let take = up_to(len - from);
                let range = ByteRange {
                    from: from as u64,
                    len: take as u64,
                };
                let stretch = store.blob_range(&done.hash, range).unwrap().unwrap();
                assert!(
                    stretch == plain[from..from + take],
                    "{range:?} of {len} bytes"
                );
            }
        }
    }
}

#[test]
fn an_upload_in_pieces_reads_back_as_it_was_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
    round_trips(&store, &mut w);
    assert!(
        blob_folder(dir.path())
            .iter()
            .all(|name| !name.ends_with(".tmp"))
    );
}

#[test]
fn an_upload_in_pieces_reads_back_as_it_was_in_memory() {
    let (store, mut w) = Store::open_in_memory();
    round_trips(&store, &mut w);
}

#[cfg(feature = "lmdb")]
#[test]
fn an_upload_in_pieces_reads_back_as_it_was_in_lmdb() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = crate::tests::LMDB.open(dir.path(), &Arc::new(FileKey::generate()));
    round_trips(&store, &mut w);
}

/// The file is the one a staging of the whole writes: the same length, header and plain pieces (each seal draws its
/// own nonce, so the sealed bytes of two writes never match), and it reads after the store opens again.
#[test]
fn an_uploaded_file_has_the_form_of_a_staged_one_and_outlives_the_store() {
    let plain = bytes_of(3 * KIB * KIB + 512 * KIB + 9, 41);
    let hash = BlobHash::of(&plain);
    let key = Arc::new(FileKey::generate());
    let (staged, uploaded) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (store, mut w) = JOURNAL.open(staged.path(), &key);
    w.stage_blob(&plain).unwrap();
    let by_stage = fs::read(staged.path().join(BlobFiles::name(&hash))).unwrap();
    drop((store, w));
    let (store, mut w) = JOURNAL.open(uploaded.path(), &key);
    assert_eq!(upload(&mut w, "same form", &plain, &[100 * KIB]).hash, hash);
    ops(&mut w, vec![Op::UseBlob { hash }]).unwrap();
    let by_upload = fs::read(uploaded.path().join(BlobFiles::name(&hash))).unwrap();

    let header_of = |file: &[u8]| {
        assert!(file.starts_with(CHUNKED_BLOB_MAGIC));
        let len = u32::from_le_bytes(file[8..PREFIX_LEN].try_into().unwrap()) as usize;
        key.open(blob_piece(&hash), &file[PREFIX_LEN..PREFIX_LEN + len])
            .unwrap()
    };
    assert_eq!(by_upload.len(), by_stage.len());
    assert_eq!(header_of(&by_upload), header_of(&by_stage));
    assert!(BlobFiles::open_sealed_bytes(&key, &hash, &by_upload).unwrap() == plain);
    drop((store, w));
    let (store, _w) = JOURNAL.open(uploaded.path(), &key);
    assert!(store.blob(&hash).unwrap().unwrap() == plain);
}

/// What lies on the disk while an upload is open: whole sealed blocks, in no file the list of large bytes names.
#[test]
fn an_open_upload_keeps_sealed_blocks_alone_and_no_plain_byte() {
    let dir = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &key);
    let id = upload_id("sealed");
    let plain = b"the words of a private letter; ".repeat(20_000);
    w.begin_blob_upload(id, 1).unwrap();
    w.append_blob_upload(id, 0, &plain[..BLOB_CHUNK_SIZE], 1)
        .unwrap();
    assert!(
        blob_folder(dir.path()).is_empty(),
        "one block waits in memory"
    );
    w.append_blob_upload(id, BLOB_CHUNK_SIZE as u64, &plain[BLOB_CHUNK_SIZE..], 1)
        .unwrap();
    let names = blob_folder(dir.path());
    assert_eq!(names, [format!("u_{}.tmp", id.to_hex())]);
    let file = fs::read(dir.path().join(BLOB_FOLDER).join(&names[0])).unwrap();
    assert!(
        !file.windows(24).any(|window| window == &plain[..24]),
        "a plain stretch lies on the disk"
    );
    let blocks = plain.len() / BLOB_CHUNK_SIZE;
    assert!(file.len() > blocks * BLOB_CHUNK_SIZE && file.len() < blocks * BLOB_CHUNK_SIZE + KIB);
    assert!(
        w.scrub().unwrap().blob_files_removed.is_empty(),
        "no upload is listed as large bytes"
    );
    let done = w.finish_blob_upload_until_taken_back(id).unwrap();
    assert_eq!(
        (done.hash, blob_folder(dir.path())),
        (BlobHash::of(&plain), vec![done.hash.to_hex()])
    );
}

/// Bytes kept already are not written again, whether a staging or an upload kept them, and the upload's file goes.
#[test]
fn an_upload_of_bytes_already_kept_writes_no_second_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
    for len in [100, 600 * KIB] {
        let plain = bytes_of(len, len as u64);
        let hash = w.stage_blob(&plain).unwrap();
        ops(&mut w, vec![Op::UseBlob { hash }]).unwrap();
        let path = dir.path().join(BlobFiles::name(&hash));
        let before = fs::read(&path).unwrap();
        for name in ["again", "and again"] {
            assert_eq!(upload(&mut w, name, &plain, &[90 * KIB]).hash, hash);
        }
        assert!(
            fs::read(&path).unwrap() == before,
            "the file was written again"
        );
        // Both uploads hold the bytes; a row uses them, so they stay when the holds are given back.
        w.unstage_blob(&hash).unwrap();
        w.unstage_blob(&hash).unwrap();
        assert!(store.blob(&hash).unwrap().unwrap() == plain);
    }
    assert_eq!(blob_folder(dir.path()).len(), 2);
}

/// The hold of a finished upload stands over a commit that binds the bytes, and its end removes bytes no row uses.
#[test]
fn a_finished_upload_no_row_uses_goes_when_its_hold_is_given_back() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
    let done = upload(&mut w, "unused", &bytes_of(700 * KIB, 5), &[64 * KIB]);
    ops(&mut w, vec![Op::UseBlob { hash: done.hash }]).unwrap();
    ops(&mut w, vec![Op::DropBlob { hash: done.hash }]).unwrap();
    assert_eq!(
        blob_folder(dir.path()),
        [done.hash.to_hex()],
        "the hold keeps them"
    );
    w.unstage_blob(&done.hash).unwrap();
    assert!(blob_folder(dir.path()).is_empty());
}

fn wrong_offsets_change_nothing(w: &mut WriteHandle) {
    let id = upload_id("offsets");
    let plain = bytes_of(700 * KIB, 9);
    w.begin_blob_upload(id, 1).unwrap();
    refused(w.begin_blob_upload(id, 1));
    w.append_blob_upload(id, 0, &plain[..300 * KIB], 1).unwrap();
    for offset in [0, 300 * KIB as u64 - 1, 300 * KIB as u64 + 1, u64::MAX] {
        let refusal = refused(w.append_blob_upload(id, offset, b"out of place", 1));
        assert!(
            refusal.why.contains(&(300 * KIB).to_string()),
            "it says where the upload stands: {refusal}"
        );
        refused(w.append_blob_upload(id, offset, b"", 1));
        assert_eq!(w.blob_upload_offset(id), Some(300 * KIB as u64));
    }
    assert_eq!(
        w.append_blob_upload(id, 300 * KIB as u64, b"", 1).unwrap(),
        300 * KIB as u64
    );
    w.append_blob_upload(id, 300 * KIB as u64, &plain[300 * KIB..], 1)
        .unwrap();
    assert_eq!(
        w.finish_blob_upload_until_taken_back(id).unwrap().hash,
        BlobHash::of(&plain)
    );
    // It is over: nothing goes on with it.
    refused(w.append_blob_upload(id, 700 * KIB as u64, b"more", 1));
    refused(w.finish_blob_upload_until_taken_back(id));
    assert!(!w.cancel_blob_upload(id).unwrap());
}

#[test]
fn a_piece_at_another_offset_is_refused_and_the_upload_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    wrong_offsets_change_nothing(&mut JOURNAL.open(dir.path(), &Arc::new(FileKey::generate())).1);
    wrong_offsets_change_nothing(&mut Store::open_in_memory().1);
}

#[test]
fn a_cancel_and_the_close_of_the_store_remove_the_files_of_open_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let (store, mut w) = JOURNAL.open(dir.path(), &key);
    let open = |w: &mut WriteHandle, name: &str| {
        let id = upload_id(name);
        w.begin_blob_upload(id, 1).unwrap();
        w.append_blob_upload(id, 0, &bytes_of(900 * KIB, 3), 1)
            .unwrap();
        id
    };
    let (one, two) = (open(&mut w, "one"), open(&mut w, "two"));
    assert_eq!(blob_folder(dir.path()).len(), 2);
    assert!(w.cancel_blob_upload(one).unwrap());
    assert!(!w.cancel_blob_upload(one).unwrap());
    assert_eq!(w.blob_upload_offset(one), None);
    assert_eq!(
        blob_folder(dir.path()),
        [format!("u_{}.tmp", two.to_hex())],
        "the other upload stays"
    );
    drop((store, w));
    assert!(blob_folder(dir.path()).is_empty());
}

/// `on_disk`: the store's folder, when it has one.
fn idle_uploads_run_out(w: &mut WriteHandle, on_disk: Option<&Path>) {
    let left = |files: usize| on_disk.is_none_or(|dir| blob_folder(dir).len() == files);
    let (idle, kept) = (upload_id("idle"), upload_id("kept"));
    for id in [idle, kept] {
        w.begin_blob_upload(id, 1_000).unwrap();
        w.append_blob_upload(id, 0, &bytes_of(600 * KIB, 8), 1_000)
            .unwrap();
    }
    // An empty piece is a sign of life.
    w.append_blob_upload(kept, 600 * KIB as u64, b"", 1_400)
        .unwrap();
    assert_eq!(w.sweep_blob_uploads(1_499, 500).unwrap(), 0);
    assert_eq!(
        w.sweep_blob_uploads(10, 500).unwrap(),
        0,
        "a clock that went back ends nothing"
    );
    assert_eq!(w.sweep_blob_uploads(1_500, 500).unwrap(), 1);
    assert_eq!(
        (w.blob_upload_offset(idle), w.blob_upload_offset(kept)),
        (None, Some(600 * KIB as u64))
    );
    assert!(left(1));
    assert_eq!(w.sweep_blob_uploads(1_900, 500).unwrap(), 1);
    assert!(left(0));
}

#[test]
fn an_upload_nobody_goes_on_with_runs_out_and_its_file_goes() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
    idle_uploads_run_out(&mut w, Some(dir.path()));
    let (_store, mut w) = Store::open_in_memory();
    idle_uploads_run_out(&mut w, None);
}

/// A process that died left its upload's file: the next open removes it, and the large bytes a row uses stay.
#[test]
fn the_next_open_removes_the_file_an_upload_left_at_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let (store, mut w) = JOURNAL.open(dir.path(), &key);
    let used = upload(&mut w, "used", &bytes_of(600 * KIB, 2), &[64 * KIB]).hash;
    ops(&mut w, vec![Op::UseBlob { hash: used }]).unwrap();
    let id = upload_id("cut");
    w.begin_blob_upload(id, 1).unwrap();
    w.append_blob_upload(id, 0, &bytes_of(600 * KIB, 4), 1)
        .unwrap();
    let left = dir
        .path()
        .join(BLOB_FOLDER)
        .join(format!("u_{}.tmp", id.to_hex()));
    let bytes = fs::read(&left).unwrap();
    // A clean close removes it; a crash does not, so it is put back as it lay.
    drop((store, w));
    fs::write(&left, bytes).unwrap();
    let (store, mut w) = JOURNAL.open(dir.path(), &key);
    assert_eq!(blob_folder(dir.path()), [used.to_hex()]);
    assert!(store.blob(&used).unwrap().is_some());
    assert_eq!(w.blob_upload_offset(id), None);
    refused(w.append_blob_upload(id, 600 * KIB as u64, b"more", 1));
}

/// Each write of an append and of a finish refused in turn: no file of the upload is left, the store goes on, and the
/// same bytes are uploaded again.
#[test]
fn a_write_of_an_upload_that_fails_leaves_no_file_and_the_store_open() {
    let plain = bytes_of(700 * KIB, 6);
    let key = Arc::new(FileKey::generate());
    let (mut appends_failed, mut finishes_failed) = (0, 0);
    for n in 1.. {
        let dir = tempfile::tempdir().unwrap();
        let files = Arc::new(RefusingFiles::new(dir.path()));
        let (store, mut w) = Store::open_on(files.clone(), key.clone(), BUILD).unwrap();
        let id = upload_id("fails");
        w.begin_blob_upload(id, 1).unwrap();
        files.refuse_in(n);
        let appended = w.append_blob_upload(id, 0, &plain, 1);
        let finished = match appended {
            Ok(_) => w.finish_blob_upload_until_taken_back(id).map(|_| ()),
            Err(ref failed) => {
                appends_failed += 1;
                assert_eq!(w.blob_upload_offset(id), None, "the upload is over");
                Err(failed.clone())
            }
        };
        let Err(refusal) = finished else {
            // Past the last write a finish needs: what is left to refuse is the removal of the upload's own file.
            assert!(n > 3);
            break;
        };
        finishes_failed += usize::from(appended.is_ok());
        assert_eq!(refusal.word, STAGING_NOT_WRITTEN, "write {n}: {refusal}");
        assert!(blob_folder(dir.path()).is_empty(), "write {n}");
        let done = upload(&mut w, "fails", &plain, &[64 * KIB]);
        ops(&mut w, vec![Op::UseBlob { hash: done.hash }]).expect("the store goes on");
        assert!(store.blob(&done.hash).unwrap().unwrap() == plain);
    }
    // The first block, the second and its flush; then the file, its rename and the flush of the folder.
    assert_eq!((appends_failed, finishes_failed), (3, 3));
}

/// A block changed on the disk while the upload was open is no part of what is kept.
#[test]
fn a_block_changed_under_an_open_upload_is_refused_at_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let (_store, mut w) = JOURNAL.open(dir.path(), &Arc::new(FileKey::generate()));
    let id = upload_id("changed");
    w.begin_blob_upload(id, 1).unwrap();
    w.append_blob_upload(id, 0, &bytes_of(800 * KIB, 12), 1)
        .unwrap();
    let path = dir
        .path()
        .join(BLOB_FOLDER)
        .join(format!("u_{}.tmp", id.to_hex()));
    let mut file = fs::read(&path).unwrap();
    // The first two sealed blocks change places: each still opens, but under the other's number.
    let sealed = file.len() / 3;
    let (one, rest) = file.split_at_mut(sealed);
    one.swap_with_slice(&mut rest[..sealed]);
    fs::write(&path, file).unwrap();
    refused(w.finish_blob_upload_until_taken_back(id));
    assert!(blob_folder(dir.path()).is_empty());
}

/// P1 #1 regression: a failed duplicate multi-block upload (including when `exists()` fails with
/// an I/O error or a pre-rename write fails) must never unlink an already-committed blob file;
/// reopening the store still reads the pre-existing row and its full bytes.
#[test]
fn a_failed_duplicate_multiblock_upload_never_unlinks_committed_blob() {
    use crate::files::FolderFiles;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct FaultyExistsFiles {
        inner: FolderFiles,
        fail_exists: AtomicBool,
        fail_stream: AtomicBool,
    }

    impl FaultyExistsFiles {
        fn new(folder: &Path) -> Self {
            Self {
                inner: FolderFiles::new(folder),
                fail_exists: AtomicBool::new(false),
                fail_stream: AtomicBool::new(false),
            }
        }
    }

    impl StoreFiles for FaultyExistsFiles {
        fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
            self.inner.read(name)
        }
        fn len_of(&self, name: &str) -> std::io::Result<Option<u64>> {
            self.inner.len_of(name)
        }
        fn read_at(&self, name: &str, from: u64, len: usize) -> std::io::Result<Option<Vec<u8>>> {
            self.inner.read_at(name, from, len)
        }
        fn exists(&self, name: &str) -> std::io::Result<bool> {
            if self.fail_exists.load(Ordering::SeqCst) && name.starts_with(BLOB_FOLDER) {
                return Err(std::io::Error::other("injected exists I/O error"));
            }
            self.inner.exists(name)
        }
        fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
            self.inner.list(under)
        }
        fn make_folder(&self, under: &str) -> std::io::Result<()> {
            self.inner.make_folder(under)
        }
        fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
            self.inner.write_new(name, bytes)
        }
        fn write_new_beside(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
            self.inner.write_new_beside(name, bytes)
        }
        fn stream_new_beside(
            &self,
            name: &str,
            prefix: &mut [u8],
            body: &mut dyn FnMut(&mut dyn std::io::Write, &mut [u8]) -> std::io::Result<()>,
        ) -> std::io::Result<()> {
            if self.fail_stream.load(Ordering::SeqCst) && name.ends_with(".tmp") {
                return Err(std::io::Error::other("injected pre-rename write failure"));
            }
            self.inner.stream_new_beside(name, prefix, body)
        }
        fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
            self.inner.append(name, bytes)
        }
        fn flush(&self, name: &str) -> std::io::Result<()> {
            self.inner.flush(name)
        }
        fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
            self.inner.cut(name, len)
        }
        fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
            self.inner.rename(from, to)
        }
        fn remove(&self, name: &str) -> std::io::Result<()> {
            self.inner.remove(name)
        }
        fn flush_folder(&self, under: &str) -> std::io::Result<()> {
            self.inner.flush_folder(under)
        }
        fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
            self.inner.lock_writer()
        }
        fn folder(&self) -> Option<&Path> {
            self.inner.folder()
        }
    }

    let plain = bytes_of(700 * KIB, 19);
    let hash = BlobHash::of(&plain);
    let key = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let files = Arc::new(FaultyExistsFiles::new(dir.path()));
    let (store, mut w) = Store::open_on(files.clone(), key.clone(), BUILD).unwrap();

    // Commit a multi-block blob H referenced by a live row/use.
    let first = upload(&mut w, "committed-orig", &plain, &[256 * KIB]);
    assert_eq!(first.hash, hash);
    ops(&mut w, vec![Op::UseBlob { hash }]).unwrap();
    assert_eq!(store.blob(&hash).unwrap().unwrap(), plain);

    // Start a duplicate multi-block upload of the exact same bytes H.
    let dup = upload_id("duplicate-exists-err");
    w.begin_blob_upload(dup, 2).unwrap();
    w.append_blob_upload(dup, 0, &plain, 2).unwrap();

    // Inject both `exists()` I/O error AND pre-rename write failure on finish.
    files.fail_exists.store(true, Ordering::SeqCst);
    files.fail_stream.store(true, Ordering::SeqCst);
    let err = w.finish_blob_upload_until_taken_back(dup).unwrap_err();
    assert_ne!(
        err.word, STAGING_NOT_WRITTEN,
        "exists I/O error must propagate, not be swallowed: {err}"
    );
    files.fail_exists.store(false, Ordering::SeqCst);
    files.fail_stream.store(false, Ordering::SeqCst);

    // The committed blob file H must still be present on disk (no temp left behind).
    assert_eq!(blob_folder(dir.path()), vec![hash.to_hex()]);
    drop((store, w));

    // Reopen the store cleanly and confirm the pre-existing committed blob reads back intact.
    let (reopened, _w2) = JOURNAL.open(dir.path(), &key);
    assert_eq!(reopened.blob(&hash).unwrap().unwrap(), plain);
}
