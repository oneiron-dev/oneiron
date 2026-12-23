//! The boundary of the Store's files and the writer lock (ST-1: never two writers on one data
//! folder): a files value serves one open, and LMDB's map is under the Store's own lock.

use crate::journal::JOURNAL_FILE;
use crate::tests::*;
use crate::*;
use core_secret::FileKey;
use std::sync::Arc;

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

/// The store's folders and the files it writes are the owner's alone, whatever the process's umask
/// lets others read.
#[cfg(unix)]
#[test]
fn the_stores_folders_and_files_are_the_owners_alone() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("vault");
    let (_store, mut w) = JOURNAL.open(&folder, &Arc::new(FileKey::generate()));
    let large = w.stage_blob(b"large bytes").unwrap();
    let blobs = folder.join(crate::files::BLOB_FOLDER);
    for at in [folder.clone(), folder.join(JOURNAL_FILE), blobs.join(large.to_hex()), blobs] {
        let mode = std::fs::metadata(&at).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{} is open to others: {mode:o}", at.display());
    }
}

// A closed files value must not write into the folder its successor replaced.
#[test]
fn after_its_store_closed_a_files_value_writes_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let kept = Arc::new(FolderFiles::new(dir.path()));
    let (first, mut w) = Store::open_on(kept.clone(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("a", "1"));
    drop((first, w));
    let (_store, mut w) = Store::open(dir.path(), fk, BUILD).unwrap();
    commit(&mut w, put("b", "1"));
    let length = journal_len(dir.path());
    assert!(kept.append(JOURNAL_FILE, b"a commit that would be lost").is_err(), "a closed files value appends to the journal");
    assert!(kept.write_new("oneiron.journal.tmp", b"x").is_err(), "a closed files value writes a new file");
    assert_eq!(journal_len(dir.path()), length, "nothing moved on disk");
    assert!(!dir.path().join("oneiron.journal.tmp").exists(), "no new file was written");
}
