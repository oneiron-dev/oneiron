//! The boundary of the Store's files and the writer lock (ST-1: never two writers on one data
//! folder): a files value serves one open, and LMDB's map is under the Store's own lock.

use crate::journal::JOURNAL_FILE;
use crate::tests::*;
use crate::*;
use core_secret::FileKey;
use std::sync::Arc;

/// ST-1 at the files boundary, the journal engine. A files value the caller kept writes nothing
/// once its store is closed: after another open has compacted (the journal the kept value had
/// open is unlinked), an append through the kept value is refused, where it used to land in the
/// unlinked file and report a commit that the next open did not find. A second opener is refused
/// while the first is open, through a new files value and through the same one.
/// Old-fix property ST1 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_1_a_files_value_serves_one_open_and_writes_nothing_after_its_store_closed() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let kept = Arc::new(FolderFiles::new(dir.path()));
    assert!(kept.append(JOURNAL_FILE, b"early").is_err(), "no write before the store holds the writer lock");

    let (first, mut w) = Store::open_on(kept.clone(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("a", "1"));
    // The second opener, each way.
    let second = Store::open_on(Arc::new(FolderFiles::new(dir.path())), fk.clone(), BUILD).map(|_| ());
    assert_eq!(second.unwrap_err().word, words::WRITER_LOCKED);
    assert_eq!(Store::open_on(kept.clone(), fk.clone(), BUILD).map(|_| ()).unwrap_err().word, words::WRITER_LOCKED);
    commit(&mut w, put("a", "2"));
    drop((first, w));

    // Another open compacts: the journal of the first open is replaced by a fresh one.
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("b", "1"));
    w.compact().unwrap();
    commit(&mut w, put("c", "1"));
    let length = journal_len(dir.path());

    // The kept value: every call that writes is refused, and nothing moved on the disk.
    assert!(kept.append(JOURNAL_FILE, b"a commit that would be lost").is_err());
    assert!(kept.flush(JOURNAL_FILE).is_err());
    assert!(kept.write_new("oneiron.journal.tmp", b"x").is_err());
    assert!(kept.cut(JOURNAL_FILE, 0).is_err());
    assert!(kept.rename(JOURNAL_FILE, "oneiron.journal.old").is_err());
    assert!(kept.remove(JOURNAL_FILE).is_err());
    assert!(kept.flush_folder("").is_err());
    assert_eq!(journal_len(dir.path()), length);
    drop((store, w));
    // It serves no second open either: each open takes a new value.
    assert_eq!(Store::open_on(kept, fk.clone(), BUILD).map(|_| ()).unwrap_err().word, words::WRITER_LOCKED);

    let (store, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
    let now = store.snapshot();
    assert_eq!((value(&now, "a").as_deref(), value(&now, "b").as_deref(), value(&now, "c").as_deref()), (Some("2"), Some("1"), Some("1")));
}

/// Files in a folder whose writer lock excludes nobody: what a careless files value could hand in.
#[cfg(feature = "lmdb")]
struct FilesWhoseLockExcludesNobody(std::path::PathBuf);

#[cfg(feature = "lmdb")]
impl StoreFiles for FilesWhoseLockExcludesNobody {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        match std::fs::read(self.0.join(name)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        std::fs::exists(self.0.join(name))
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        std::fs::read_dir(self.0.join(under))?.map(|e| Ok(e?.file_name().to_string_lossy().into_owned())).collect()
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(self.0.join(under))
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(self.0.join(name), bytes)
    }
    fn append(&self, _name: &str, _bytes: &[u8]) -> std::io::Result<()> {
        Err(std::io::Error::other("the LMDB engine appends to no file of the boundary"))
    }
    fn flush(&self, _name: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn cut(&self, _name: &str, _len: u64) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        std::fs::rename(self.0.join(from), self.0.join(to))
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        std::fs::remove_file(self.0.join(name))
    }
    fn flush_folder(&self, _under: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        Ok(Box::new(()))
    }
    fn folder(&self) -> Option<&std::path::Path> {
        Some(&self.0)
    }
}

/// ST-1 for the LMDB engine: its memory map is sound only under exclusive access, so the Store
/// takes and holds the lock of the LMDB folder itself. A second opener is refused even when both
/// files values hand in a lock that excludes nobody; the lock goes with the first store.
/// Old-fix property ST1 of brief 06 (the table in `NOTES.md`).
#[cfg(feature = "lmdb")]
#[test]
fn st_1_lmdb_s_map_is_under_the_store_s_own_lock_whatever_lock_the_files_hand_in() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let files = || Arc::new(FilesWhoseLockExcludesNobody(dir.path().to_path_buf()));
    let (first, mut w) = Store::open_lmdb_on(files(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("a", "1"));
    let second = Store::open_lmdb_on(files(), fk.clone(), BUILD).map(|_| ()).unwrap_err();
    assert_eq!(second.word, words::WRITER_LOCKED);
    // No Setting lets a second writer of this engine through, and its refusal names none.
    assert!(!second.to_string().contains(KEY_REFUSE_A_SECOND_OPEN.as_str()), "{second}");
    // The folder's own files value is refused by the same lock (its own lock is free here).
    assert_eq!(Store::open_lmdb(dir.path(), fk.clone(), BUILD).map(|_| ()).unwrap_err().word, words::WRITER_LOCKED);
    commit(&mut w, put("b", "1"));
    w.scrub().unwrap();
    drop((first, w));
    let (store, _w) = Store::open_lmdb_on(files(), fk, BUILD).unwrap();
    assert_eq!((value(&store.snapshot(), "a").as_deref(), value(&store.snapshot(), "b").as_deref()), (Some("1"), Some("1")));
}
