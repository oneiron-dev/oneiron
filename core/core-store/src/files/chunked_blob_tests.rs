//! The staged blob file, through the public Store door and the independent unpacker.

use super::*;
use crate::tests::{BUILD, JOURNAL, ops};
use crate::{CopyPacking, CopyPair, CopyPlace, Op, PackCodec, Store, WriteHandle, unpack};
use core_rows::scope::Moment;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct CountingFiles {
    folder: FolderFiles,
    reads: AtomicUsize,
    bytes: AtomicUsize,
}

impl CountingFiles {
    fn take_counts(&self) -> (usize, usize) {
        (self.reads.swap(0, Relaxed), self.bytes.swap(0, Relaxed))
    }
}

impl StoreFiles for CountingFiles {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.reads.fetch_add(1, Relaxed);
        let bytes = self.folder.read(name)?;
        self.bytes
            .fetch_add(bytes.as_ref().map_or(0, Vec::len), Relaxed);
        Ok(bytes)
    }
    fn read_at(&self, name: &str, from: u64, len: usize) -> io::Result<Option<Vec<u8>>> {
        let bytes = self.folder.read_at(name, from, len)?;
        self.bytes
            .fetch_add(bytes.as_ref().map_or(0, Vec::len), Relaxed);
        Ok(bytes)
    }
    fn len_of(&self, name: &str) -> io::Result<Option<u64>> {
        self.folder.len_of(name)
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        self.folder.exists(name)
    }
    fn list(&self, under: &str) -> io::Result<Vec<String>> {
        self.folder.list(under)
    }
    fn make_folder(&self, under: &str) -> io::Result<()> {
        self.folder.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.folder.write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.folder.append(name, bytes)
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        self.folder.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        self.folder.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.folder.rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.folder.remove(name)
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        self.folder.flush_folder(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.folder.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.folder.folder()
    }
}

fn open(dir: &Path) -> (Store, WriteHandle, Arc<FileKey>, Arc<CountingFiles>) {
    let files = Arc::new(CountingFiles {
        folder: FolderFiles::new(dir),
        reads: AtomicUsize::new(0),
        bytes: AtomicUsize::new(0),
    });
    let key = Arc::new(FileKey::generate());
    let (store, w) = (JOURNAL.open_on)(files.clone(), key.clone(), BUILD).unwrap();
    (store, w, key, files)
}

fn stage(w: &mut WriteHandle, plain: &[u8]) -> BlobHash {
    let hash = w.stage_blob(plain).unwrap();
    ops(w, vec![Op::UseBlob { hash }]).unwrap();
    hash
}

fn check_range(store: &Store, hash: &BlobHash, range: ByteRange, expected: &[u8]) {
    let BlobRangeOutcome::Ready(bytes) = store.blob_range_checked(hash, range).unwrap() else {
        panic!("valid stretch refused: {range:?}");
    };
    assert_eq!(bytes, expected);
}

#[test]
fn chunked_blob_len_and_range_avoid_full_file_reads() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w, _, files) = open(dir.path());
    let plain: Vec<_> = (0..2 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let hash = stage(&mut w, &plain);
    let total = plain.len() as u64;
    let name = BlobFiles::name(&hash);
    let prefix = files.folder.read_at(&name, 0, 12).unwrap().unwrap();
    let header = 12 + u32::from_le_bytes(prefix[8..].try_into().unwrap()) as usize;
    let stride = (files.len_of(&name).unwrap().unwrap() as usize - header) / 8;
    files.take_counts();

    assert_eq!(store.blob_len(&hash).unwrap(), Some(total));
    assert_eq!(files.take_counts(), (0, header));
    assert!(header < 8 * 1024);

    for (from, len, touched) in [
        (1024 * 1024 + 123, 4096, 1),
        (3 * BLOB_CHUNK_SIZE - 17, 100, 2),
        (plain.len(), 0, 0),
    ] {
        let range = ByteRange {
            from: from as u64,
            len: len as u64,
        };
        check_range(&store, &hash, range, &plain[from..from + len]);
        assert_eq!(files.take_counts(), (0, header + touched * stride));
    }
    assert!(header + stride < 300 * 1024);
    for (from, len) in [(total + 1, 0), (total, 1), (1, u64::MAX)] {
        let outcome = store
            .blob_range_checked(&hash, ByteRange { from, len })
            .unwrap();
        assert!(matches!(outcome, BlobRangeOutcome::PastEnd(n) if n == total));
        assert_eq!(files.take_counts(), (0, header));
    }
    assert_eq!(store.blob(&hash).unwrap().unwrap(), plain);
}

fn damaged<T>(result: Result<T, Refusal>) {
    assert_eq!(
        result.err().expect("damaged blob accepted").word,
        words::DAMAGED
    );
}

#[test]
fn chunked_blob_detects_header_chunk_swap_truncation_and_wrong_hash_tampering() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w, key, _) = open(dir.path());
    let hash = stage(&mut w, &vec![18; 4 * BLOB_CHUNK_SIZE]);
    let path = dir.path().join(BlobFiles::name(&hash));
    let original = fs::read(&path).unwrap();
    let start = 12 + u32::from_le_bytes(original[8..12].try_into().unwrap()) as usize;
    let stride = (original.len() - start) / 4;
    let at = |idx: u64| ByteRange {
        from: idx * BLOB_CHUNK_SIZE as u64,
        len: 1,
    };

    let mut bad = original.clone();
    bad[start + 3 * stride + 100] ^= 1;
    fs::write(&path, &bad).unwrap();
    damaged(store.blob_range(&hash, at(3)));
    damaged(store.blob(&hash));
    check_range(&store, &hash, at(0), &[18]);

    // Even a valid seal for this exact position must agree with the digest in the header.
    let different = key.seal(chunk_piece(&hash, 3), &vec![19; BLOB_CHUNK_SIZE]);
    bad[start + 3 * stride..].copy_from_slice(&different);
    fs::write(&path, &bad).unwrap();
    damaged(store.blob_range(&hash, at(3)));

    bad.copy_from_slice(&original);
    let (left, right) = bad.split_at_mut(start + 2 * stride);
    left[start + stride..].swap_with_slice(&mut right[..stride]);
    fs::write(&path, &bad).unwrap();
    damaged(store.blob_range(&hash, at(1)));

    let reject_header = |hash: &BlobHash| {
        damaged(store.blob_len(hash));
        damaged(store.blob_range(hash, at(0)));
    };
    bad.copy_from_slice(&original);
    bad[12] ^= 1;
    fs::write(&path, &bad).unwrap();
    reject_header(&hash);
    fs::write(&path, &original[..original.len() - 1]).unwrap();
    reject_header(&hash);
    bad.copy_from_slice(&original);
    bad.push(0);
    fs::write(&path, &bad).unwrap();
    reject_header(&hash);

    let other = stage(&mut w, b"another blob");
    let other_path = dir.path().join(BlobFiles::name(&other));
    fs::write(&other_path, &original).unwrap();
    reject_header(&other);
    damaged(store.blob(&other));
    // Opening under the right piece number is insufficient: the entire hash must match.
    let header = key.open(blob_piece(&hash), &original[12..start]).unwrap();
    let mut rebound = original;
    rebound[12..start].copy_from_slice(&key.seal(blob_piece(&other), &header));
    fs::write(&other_path, rebound).unwrap();
    reject_header(&other);
}

#[test]
fn legacy_single_piece_large_blob_still_reads_transparently() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w, key, files) = open(dir.path());
    let plain = b"legacy".repeat(50_000);
    let hash = stage(&mut w, &plain);
    let mut sealed = key.seal(blob_piece(&hash), &plain);
    let path = dir.path().join(BlobFiles::name(&hash));
    fs::write(&path, &sealed).unwrap();
    let range = ByteRange { from: 17, len: 42 };
    assert_eq!(store.blob_len(&hash).unwrap(), Some(plain.len() as u64));
    assert_eq!(
        store.blob_range(&hash, range).unwrap().unwrap(),
        &plain[17..59]
    );
    check_range(&store, &hash, range, &plain[17..59]);
    assert_eq!(store.blob(&hash).unwrap().unwrap(), plain);
    assert!(
        unpack(files.as_ref(), &key)
            .unwrap()
            .pieces
            .contains(&plain)
    );

    sealed[100] ^= 1;
    fs::write(&path, sealed).unwrap();
    damaged(store.blob_len(&hash));
    damaged(store.blob_range(&hash, range));
    damaged(store.blob_range_checked(&hash, range));
    damaged(store.blob(&hash));
    damaged(unpack(files.as_ref(), &key));
}

#[test]
fn chunked_blob_unpack_and_encryption_proof_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w, key, files) = open(dir.path());
    let small = vec![9; BLOB_CHUNK_SIZE];
    let mut large = small.clone();
    large.push(10);
    let one = stage(&mut w, &small);
    let two = stage(&mut w, &large);
    let unpacked = unpack(files.as_ref(), &key).unwrap();
    assert_eq!(unpacked.unopened, 0);
    for (hash, plain) in [(one, &small), (two, &large)] {
        let sealed = files.read(&BlobFiles::name(&hash)).unwrap().unwrap();
        assert_eq!(sealed.starts_with(b"O1BLBCH1"), hash == two);
        assert_eq!(
            BlobFiles::open_sealed_bytes(&key, &hash, &sealed).as_ref(),
            Some(plain)
        );
        assert!(unpacked.pieces.contains(plain));
    }
    let tail = ByteRange {
        from: BLOB_CHUNK_SIZE as u64 - 1,
        len: 2,
    };
    check_range(&store, &two, tail, &[9, 10]);

    // A move removes the staged file. The journal must then use its listed copy.
    let cool = CopyPair {
        packing: CopyPacking::new(PackCodec::Zstd, 1, 1 << 20, false).unwrap(),
        place: CopyPlace::Folder,
    };
    w.move_large(&two, &[cool], Moment(1)).unwrap();
    assert!(!files.exists(&BlobFiles::name(&two)).unwrap());
    assert_eq!(store.blob_len(&two).unwrap(), Some(large.len() as u64));
    check_range(&store, &two, tail, &[9, 10]);
}
