//! What every engine on disk shares: the one boundary of the Store's files ([`StoreFiles`]), the
//! writer lock (ST-1), the format stamp (ST-4), whole-file writes, and the large bytes beside the
//! rows. The journal and the LMDB engine differ only in where they keep the records and the image;
//! these files are the same in both.

use crate::{BlobHash, BlobRangeOutcome, ByteRange, words};
use core_base::fingerprint::{FileHasher, file_hash};
use core_base::register::Refusal;
use core_secret::FileKey;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) const WRITER_LOCK_FILE: &str = "oneiron.writer.lock";
pub(crate) const FORMAT_FILE: &str = "oneiron.format";
pub(crate) const BLOB_FOLDER: &str = "blobs";

/// Single pieces and blob headers have the top bit set; records use small numbers and
/// images numbers with bit 62 set. Chunks have their own domain and authenticated digest.
const BLOB_PIECE_BIT: u64 = 1 << 63;

/// The one boundary of the Store's files, handed in at open ([`crate::Store::open_on`]). Every
/// byte the journal engine reads or writes, the format stamp, the writer lock and the large bytes
/// go through it, one call per durable step. An `Err` from any call that writes stops the Store
/// until it is opened again ([`words::STOPPED`]).
///
/// A name is a file of the store's folder, or `blobs/<name>` for a file of large bytes. The
/// production value is [`FolderFiles`]; a proof wraps it to stop a commit or a compaction after
/// any call, or to cut a write short (a torn write), with no build flag of this crate.
///
/// A value serves ONE open: the store takes the writer lock through it once
/// ([`StoreFiles::lock_writer`]), every call that writes comes between that and the drop of the
/// lock, and a value kept by the caller after its store closed writes nothing more.
pub trait StoreFiles: std::any::Any + Send + Sync {
    /// The whole file `name`, or `None` when it is not there.
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// The file `name` from its beginning, to be read a block at a time, or `None` when it is not there. A file replaced
    /// or removed meanwhile reads on as it was. By default the whole file, read first.
    fn read_in_blocks(&self, name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        Ok(self.read(name)?.map(|bytes| Box::new(io::Cursor::new(bytes)) as Box<dyn Read + Send>))
    }
    /// A read at a place: the `len` bytes of the file `name` from its byte `from`, and no other
    /// byte of it; `None` when the file is not there. A file that ends before the stretch does is
    /// an error ([`ErrorKind::UnexpectedEof`]). By default the whole file, read first.
    fn read_at(&self, name: &str, from: u64, len: usize) -> io::Result<Option<Vec<u8>>> {
        match self.read(name)? {
            Some(bytes) => stretch_of(&bytes, from, len).map(Some),
            None => Ok(None),
        }
    }
    /// [`StoreFiles::read_at`] for several stretches of one file, asked for together and given in
    /// the order asked. By default one after another.
    fn read_each_at(
        &self,
        name: &str,
        stretches: &[(u64, usize)],
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        stretches.iter().map(|(from, len)| self.read_at(name, *from, *len)).collect()
    }
    /// The length of the file `name` in bytes, or `None` when it is not there. By default the
    /// whole file, read first.
    fn len_of(&self, name: &str) -> io::Result<Option<u64>> {
        Ok(self.read(name)?.map(|bytes| bytes.len() as u64))
    }
    /// True when the file `name` is there.
    fn exists(&self, name: &str) -> io::Result<bool>;
    /// The names of the files in the store's folder (`under` empty) or in its folder `under`.
    fn list(&self, under: &str) -> io::Result<Vec<String>>;
    /// Makes the store's folder and its folder `under` (when not empty), when missing.
    fn make_folder(&self, under: &str) -> io::Result<()>;
    /// Writes `bytes` as the whole of the file `name` (made, or emptied first) and flushes it.
    fn write_new(&self, name: &str, bytes: &[u8]) -> io::Result<()>;
    /// [`StoreFiles::write_new`] for a file no other call names (an image written beside the writer, q178): the
    /// bytes are written and flushed without holding the writes of the other files back. By default the same.
    fn write_new_beside(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.write_new(name, bytes)
    }
    /// Write a temporary file beside the writer, filling its prefix after the body.
    /// Whole-file adapters still receive one complete write at their usual boundary.
    fn stream_new_beside(
        &self,
        name: &str,
        prefix: &mut [u8],
        body: &mut dyn FnMut(&mut dyn Write, &mut [u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut bytes = prefix.to_vec();
        body(&mut bytes, prefix)?;
        bytes[..prefix.len()].copy_from_slice(prefix);
        self.write_new_beside(name, &bytes)
    }
    /// A reader positioned at the current end, for following durable appends.
    /// Without a reader the journal keeps the concurrent frames as they arrive.
    fn follow(&self, _name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        Ok(None)
    }
    /// Appends `bytes` at the end of the file `name`. Not flushed: [`StoreFiles::flush`] is the
    /// durable step.
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()>;
    /// Makes the data of the file `name` durable.
    fn flush(&self, name: &str) -> io::Result<()>;
    /// Cuts the file `name` back to `len` bytes, durably.
    fn cut(&self, name: &str, len: u64) -> io::Result<()>;
    /// Gives the file `from` the name `to`, in place of a file of that name.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;
    /// Removes the file `name`; a file that is not there is no error.
    fn remove(&self, name: &str) -> io::Result<()>;
    /// Makes the list of names of the store's folder (`under` empty) or of its folder `under` durable.
    fn flush_folder(&self, under: &str) -> io::Result<()>;
    /// The names of the folders directly in `under`. A link is neither a file nor a folder: neither
    /// this nor [`StoreFiles::list`] names it. Need G38; a value that keeps no folders refuses it.
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        let _ = under;
        Err(io::Error::from(ErrorKind::Unsupported))
    }
    /// Removes the folder `under` and everything in it, durably for the folder that held it; a link
    /// inside is removed, never followed; a folder that is not there is no error. Need G38.
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        let _ = under;
        Err(io::Error::from(ErrorKind::Unsupported))
    }
    /// Takes the one writer's lock of the store (ST-1): held as long as the value given lives.
    /// Refused with [`words::WRITER_LOCKED`] while another open store holds it, and when this
    /// value was handed to a store before. The lock's life bounds every handle of the value: what
    /// it keeps open is closed when the lock is dropped, and it refuses every write after that.
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal>;
    /// [`StoreFiles::lock_writer`] for a store the Gate opens with the constraint of the second
    /// open relaxed ([`crate::KEY_REFUSE_A_SECOND_OPEN`]). The lock and the mode it was taken in
    /// come back as ONE value ([`LockTaken`]): a writer only when this call took the lock as
    /// strictly as [`StoreFiles::lock_writer`] does; a reader beside the writer when another open
    /// store holds it, and then the store reads and writes nothing, whatever these files would
    /// let through. Files that do not know how take the lock strictly.
    fn lock_writer_beside_another(&self) -> Result<LockTaken, Refusal> {
        self.lock_writer().map(LockTaken::Writer)
    }
    /// The folder on this machine, for an engine that keeps a file of its own beside these (LMDB).
    fn folder(&self) -> Option<&Path>;
    /// Told after each named step of a commit or a compaction (ST-2). An `Err` stops the store
    /// after that step, as if the process died there. [`FolderFiles`] takes every step.
    fn step_done(&self, step: crate::engine::StoreStep) -> io::Result<()> {
        let _ = step;
        Ok(())
    }
    /// Told when a call that commits or compacts has ended, by any path.
    fn call_ended(&self) {}
}

/// The stretch of `bytes` that begins at `from` and is `len` long.
fn stretch_of(bytes: &[u8], from: u64, len: usize) -> io::Result<Vec<u8>> {
    let from = usize::try_from(from).ok();
    let end = from.and_then(|from| from.checked_add(len));
    match (from, end) {
        (Some(from), Some(end)) if end <= bytes.len() => Ok(bytes[from..end].to_vec()),
        _ => Err(io::Error::from(ErrorKind::UnexpectedEof)),
    }
}

/// What the one call that takes the writer lock gives: the value that holds it for the life of
/// the open, and the mode the store was opened in. Only a strict acquisition is a writer.
pub enum LockTaken {
    /// The writer lock is held as long as the value lives: the store writes.
    Writer(Box<dyn Send + Sync>),
    /// Another open store holds the lock: the store reads the moment on disk beside it and
    /// writes nothing, not even a repair at its open. The value lives as long as the store.
    ReaderBesideTheWriter(Box<dyn Send + Sync>),
}

/// Where a files value stands in its one open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Served {
    /// No store has taken the writer lock through it yet: it reads, and makes folders.
    NotYet,
    /// Its store is open and holds the writer lock: it writes.
    Open,
    /// Its store opened beside the writer that holds the lock: it reads and refuses every write.
    Reading,
    /// Its store is closed and the lock is gone: every write through it is refused.
    Closed,
}

/// What a [`FolderFiles`] holds for its one open, shared with the lock it gave.
struct Held {
    served: Served,
    /// The files open for appending, by name. A rename moves the handle with the file, so an
    /// append after a switch of journals lands in the file that now has the name. They are opened
    /// only under the writer lock and closed before it goes.
    appending: BTreeMap<String, File>,
}

/// The Store's files in one folder of this machine. One value serves ONE open of the store: it
/// writes only while the store it was handed to holds the writer lock, and a value kept after
/// that store closed refuses every write, so nothing lands in a journal that a later open has
/// replaced. Each open takes a new value.
pub struct FolderFiles {
    folder: PathBuf,
    held: Arc<Mutex<Held>>,
}

/// The writer lock a [`FolderFiles`] gave to its store. Dropped with the store: the append
/// handles close and the value turns [`Served::Closed`] first, then the OS lock goes, so the
/// lock's life bounds every handle.
struct OpenFolder {
    held: Arc<Mutex<Held>>,
    /// `None` only for a store opened beside another writer (the relaxed constraint).
    _lock: Option<WriterLock>,
}

impl Drop for OpenFolder {
    fn drop(&mut self) {
        let mut held = crate::engine::hold(&self.held);
        held.appending.clear();
        held.served = Served::Closed;
    }
}

impl FolderFiles {
    pub fn new(folder: &Path) -> FolderFiles {
        let held = Held { served: Served::NotYet, appending: BTreeMap::new() };
        FolderFiles { folder: folder.to_path_buf(), held: Arc::new(Mutex::new(held)) }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// The handles of the open store, for one call that writes. Refused before the store took the
    /// writer lock and after it closed.
    fn writing(&self) -> io::Result<std::sync::MutexGuard<'_, Held>> {
        let held = crate::engine::hold(&self.held);
        match held.served {
            Served::Open => Ok(held),
            Served::NotYet => Err(io::Error::other("these files write only once their store holds the writer lock")),
            Served::Reading => Err(io::Error::other("these files were opened as a reader beside the store's writer; they write nothing")),
            Served::Closed => Err(io::Error::other("the store of these files is closed; a files value serves one open")),
        }
    }

    /// Takes the writer lock for this value's one open. `beside_another`: when another open store
    /// holds the lock, go on with none, as a reader.
    fn serve(&self, beside_another: bool) -> Result<LockTaken, Refusal> {
        let mut held = crate::engine::hold(&self.held);
        if held.served != Served::NotYet {
            return Err(Refusal::new(
                words::WRITER_LOCKED,
                "these files were handed to a store already; a files value serves one open, so each open takes a new one",
            ));
        }
        let (lock, served) = match WriterLock::take(&self.folder) {
            Ok(lock) => (Some(lock), Served::Open),
            // A second writer is never served: two writers would number their records alike.
            Err(refusal) if beside_another && refusal.word == words::WRITER_LOCKED => (None, Served::Reading),
            Err(refusal) => return Err(refusal),
        };
        held.served = served;
        let open: Box<dyn Send + Sync> = Box::new(OpenFolder { held: self.held.clone(), _lock: lock });
        Ok(if served == Served::Open { LockTaken::Writer(open) } else { LockTaken::ReaderBesideTheWriter(open) })
    }

    fn with_appending<T>(&self, name: &str, f: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
        let mut held = self.writing()?;
        if !held.appending.contains_key(name) {
            let file = OpenOptions::new().append(true).open(self.path(name))?;
            held.appending.insert(name.to_string(), file);
        }
        f(held.appending.get_mut(name).expect("opened above"))
    }
}

impl StoreFiles for FolderFiles {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        match fs::read(self.path(name)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn read_in_blocks(&self, name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        match File::open(self.path(name)) {
            Ok(file) => Ok(Some(Box::new(file))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn read_at(&self, name: &str, from: u64, len: usize) -> io::Result<Option<Vec<u8>>> {
        // Opened by its name for each read and held no longer: a file removed since is not there.
        let file = match File::open(self.path(name)) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut bytes = vec![0; len];
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            file.read_exact_at(&mut bytes, from)?;
        }
        #[cfg(not(unix))]
        {
            let mut file = file;
            file.seek(SeekFrom::Start(from))?;
            file.read_exact(&mut bytes)?;
        }
        Ok(Some(bytes))
    }
    fn read_each_at(
        &self,
        name: &str,
        stretches: &[(u64, usize)],
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        if stretches.is_empty() {
            return Ok(Some(Vec::new()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            // Opened once by name for this batch and closed before return, eliminating N-1
            // open/close syscalls, N lseek syscalls, and OS thread-spawn overhead per scan step.
            let file = match File::open(self.path(name)) {
                Ok(file) => file,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e),
            };
            let mut out = Vec::with_capacity(stretches.len());
            for &(from, len) in stretches {
                let mut bytes = vec![0; len];
                file.read_exact_at(&mut bytes, from)?;
                out.push(bytes);
            }
            Ok(Some(out))
        }
        #[cfg(not(unix))]
        {
            let read = |(from, len): &(u64, usize)| self.read_at(name, *from, *len);
            if stretches.len() < 2 {
                return stretches.iter().map(read).collect();
            }
            // Side by side: each stretch is asked of the disk on a thread of its own.
            let beside = |asked: std::thread::ScopedJoinHandle<'_, io::Result<Option<Vec<u8>>>>| {
                let ended_badly = |_| Err(io::Error::other("a read beside the others panicked"));
                asked.join().unwrap_or_else(ended_badly)
            };
            std::thread::scope(|scope| {
                let asked: Vec<_> = stretches
                    .iter()
                    .map(|at| scope.spawn(move || read(at)))
                    .collect();
                asked.into_iter().map(beside).collect()
            })
        }
    }
    fn len_of(&self, name: &str) -> io::Result<Option<u64>> {
        match fs::metadata(self.path(name)) {
            Ok(file) => Ok(Some(file.len())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        fs::exists(self.path(name))
    }
    fn list(&self, under: &str) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.path(under))? {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && let Some(name) = entry.file_name().to_str()
            {
                out.push(name.to_string());
            }
        }
        out.sort();
        Ok(out)
    }
    fn make_folder(&self, under: &str) -> io::Result<()> {
        // The store's own folder is made before the lock (the lock file lies in it); any folder
        // inside it only under the lock, so a value kept after its store closed makes none.
        let held = crate::engine::hold(&self.held);
        if fs::metadata(self.path(under)).is_ok_and(|m| m.is_dir()) {
            return Ok(());
        }
        match held.served {
            Served::NotYet if under.is_empty() => make_private_folder(&self.path(under)),
            Served::Open => make_private_folder(&self.path(under)),
            _ => Err(io::Error::other("these files make a folder inside the store's only while their store holds the writer lock")),
        }
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        // The guard is held to the end of each call that writes: the store cannot close under it.
        let mut held = self.writing()?;
        held.appending.remove(name);
        let mut f = private_file().write(true).create(true).truncate(true).open(self.path(name))?;
        f.write_all(bytes)?;
        f.sync_all()
    }
    fn write_new_beside(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.stream_new_beside(name, &mut [], &mut |out, _| out.write_all(bytes))
    }
    fn stream_new_beside(
        &self,
        name: &str,
        prefix: &mut [u8],
        body: &mut dyn FnMut(&mut dyn Write, &mut [u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        // Only the open takes the guard. A concurrent append need not wait for the
        // body, the prefix or the sync of this unreferenced temporary file.
        let mut f = {
            let mut held = self.writing()?;
            held.appending.remove(name);
            private_file().write(true).create(true).truncate(true).open(self.path(name))?
        };
        f.write_all(prefix)?;
        body(&mut f, prefix)?;
        if !prefix.is_empty() {
            f.rewind()?;
            f.write_all(prefix)?;
        }
        f.sync_all()
    }
    fn follow(&self, name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        let mut file = File::open(self.path(name))?;
        file.seek(SeekFrom::End(0))?;
        Ok(Some(Box::new(file)))
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.with_appending(name, |f| f.write_all(bytes))
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        self.with_appending(name, |f| f.sync_data())
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        let mut held = self.writing()?;
        held.appending.remove(name);
        let f = OpenOptions::new().write(true).open(self.path(name))?;
        f.set_len(len)?;
        f.sync_all()
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut held = self.writing()?;
        fs::rename(self.path(from), self.path(to))?;
        held.appending.remove(to);
        if let Some(file) = held.appending.remove(from) {
            held.appending.insert(to.to_string(), file);
        }
        Ok(())
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        let mut held = self.writing()?;
        held.appending.remove(name);
        match fs::remove_file(self.path(name)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        let _held = self.writing()?;
        File::open(self.path(under))?.sync_all()
    }
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.path(under))? {
            let entry = entry?;
            if entry.file_type()?.is_dir()
                && let Some(name) = entry.file_name().to_str()
            {
                out.push(name.to_string());
            }
        }
        out.sort();
        Ok(out)
    }
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        let _held = self.writing()?;
        let tree = self.path(under);
        let removed = match fs::remove_dir_all(&tree) {
            // A holder of a materialized folder took the rights away: give them back, once.
            Err(e) if e.kind() == ErrorKind::PermissionDenied => open_up(&tree).and_then(|()| fs::remove_dir_all(&tree)),
            other => other,
        };
        match removed {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            other => other?,
        }
        let parent = self.path(under).parent().map(Path::to_path_buf).unwrap_or_else(|| self.folder.clone());
        File::open(parent)?.sync_all()
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        match self.serve(false)? {
            LockTaken::Writer(lock) => Ok(lock),
            LockTaken::ReaderBesideTheWriter(_) => Err(Refusal::new(words::WRITER_LOCKED, "another open store holds the writer lock")),
        }
    }
    fn lock_writer_beside_another(&self) -> Result<LockTaken, Refusal> {
        self.serve(true)
    }
    fn folder(&self) -> Option<&Path> {
        Some(&self.folder)
    }
}

/// Makes the folder `path` and its missing parents for the owner alone (0700 on unix) from the
/// first mkdir.
fn make_private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// The options of a file the store writes: readable and writable by the owner alone (0600 on unix).
fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// The deepest a walk of a holder's folder goes: a deeper tree is refused. Need G38.
pub(crate) const FOLDER_WALK_DEPTH: usize = 64;

/// The one act on a holder's folder (need G38), [`open_up`], done from a held handle of each folder
/// (openat-style), so nothing the holder swaps between a list and an act is followed: a link in any
/// part is never followed, and every name the disk gives is taken as bytes (UTF-8 or not).
#[cfg(unix)]
mod beneath {
    use super::FOLDER_WALK_DEPTH;
    use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags};
    use rustix::io::Errno;
    use std::ffi::OsStr;
    use std::io;
    use std::os::fd::{AsFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    const NO_LINK: OFlags = OFlags::NOFOLLOW.union(OFlags::CLOEXEC);
    fn open_folder_at(dir: impl AsFd, name: &OsStr) -> Result<OwnedFd, Errno> {
        rustix::fs::openat(dir, name, OFlags::RDONLY | OFlags::DIRECTORY | NO_LINK, Mode::empty())
    }

    /// A part that is a link or not a folder: what is there is not a file of the folder.
    fn not_plain(e: Errno) -> bool {
        e == Errno::LOOP || e == Errno::NOTDIR || e == Errno::MLINK
    }

    /// A held handle of the folder `root`, the store's own (its last part a folder, not a link).
    pub(super) fn open_dir(root: &Path) -> io::Result<OwnedFd> {
        Ok(rustix::fs::openat(CWD, root, OFlags::RDONLY | OFlags::DIRECTORY | NO_LINK, Mode::empty())?)
    }

    /// The kind of the entry `name` of the held `dir`, read with statat when the listing gave none;
    /// `None` when it is gone.
    fn kind_at(dir: &OwnedFd, name: &OsStr, listed: FileType) -> Result<Option<FileType>, Errno> {
        if listed != FileType::Unknown {
            return Ok(Some(listed));
        }
        match rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(seen) => Ok(Some(FileType::from_raw_mode(seen.st_mode as _))),
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Gives the owner every right on each folder of the tree under the held folder `dir`, listing
    /// each from that held handle (never by a path a rename could point elsewhere). Each child is
    /// opened from its held parent with no link followed and its rights set on that handle, so a
    /// name the holder swaps for a link is skipped and nothing outside the tree changes.
    pub(super) fn open_up(dir: &OwnedFd, depth: usize) -> io::Result<()> {
        if depth > FOLDER_WALK_DEPTH {
            return Err(io::Error::other("a folder is deeper than a walk goes"));
        }
        let mut folders = Vec::new();
        for entry in rustix::fs::Dir::read_from(dir)? {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name != "." && name != ".." && kind_at(dir, name, entry.file_type())? == Some(FileType::Directory) {
                folders.push(name.to_os_string());
            }
        }
        for name in folders {
            let child = match set_rights_at(dir, &name) {
                Ok(child) => child,
                Err(e) if e == Errno::NOENT || not_plain(e) => continue,
                Err(e) => return Err(e.into()),
            };
            open_up(&child, depth + 1)?;
        }
        Ok(())
    }

    /// The child folder `name` of the held `dir`, opened as a handle on the folder itself (no
    /// right on it needed), its rights set to the owner's through that handle, then opened to be read.
    #[cfg(target_os = "linux")]
    fn set_rights_at(dir: &OwnedFd, name: &OsStr) -> Result<OwnedFd, Errno> {
        use std::os::fd::AsRawFd;
        let held = rustix::fs::openat(dir, name, OFlags::PATH | OFlags::DIRECTORY | NO_LINK, Mode::empty())?;
        // The descriptor's own entry names the folder held, wherever it now is: no link of the holder's is taken.
        rustix::fs::chmod(format!("/proc/self/fd/{}", held.as_raw_fd()).as_str(), Mode::from_raw_mode(0o700))?;
        open_folder_at(dir, name)
    }

    /// Without a handle that needs no right, the folder is opened to be read (no link followed)
    /// and its rights set through that handle; a folder with no right to open is refused.
    #[cfg(not(target_os = "linux"))]
    fn set_rights_at(dir: &OwnedFd, name: &OsStr) -> Result<OwnedFd, Errno> {
        let child = open_folder_at(dir, name)?;
        rustix::fs::fchmod(&child, Mode::from_raw_mode(0o700))?;
        Ok(child)
    }
}

/// Gives the owner every right on the folder `path` (a folder of the store's own, checked not to
/// be a link) and on each folder of its tree, from held handles, so a folder whose rights a holder
/// took away can be emptied.
#[cfg(unix)]
fn open_up(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if !fs::symlink_metadata(path)?.file_type().is_dir() {
        return Ok(());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    beneath::open_up(&beneath::open_dir(path)?, 0)
}

#[cfg(not(unix))]
fn open_up(_: &Path) -> io::Result<()> {
    Ok(())
}

pub use core_rows::store::words::STAGING_NOT_WRITTEN;

pub(crate) fn io(what: &str, e: std::io::Error) -> Refusal {
    Refusal::new(words::IO, format!("could not {what}: {}", e.kind()))
}

/// Writes a whole file under a temporary name, flushes it, and renames it into place.
pub(crate) fn write_whole(files: &dyn StoreFiles, under: &str, name: &str, bytes: &[u8]) -> Result<(), Refusal> {
    let join = |n: &str| if under.is_empty() { n.to_string() } else { format!("{under}/{n}") };
    let tmp = join(&format!("{name}.tmp"));
    files.write_new(&tmp, bytes).map_err(|e| io("write a file", e))?;
    files.rename(&tmp, &join(name)).map_err(|e| io("rename a file", e))?;
    files.flush_folder(under).map_err(|e| io("flush the store's folder", e))
}

/// The OS lock on `oneiron.writer.lock`, held for the life of the open store (ST-1).
pub(crate) struct WriterLock {
    /// Held, never read: the OS lock lives as long as this open file.
    file: File,
}

impl WriterLock {
    pub fn take(folder: &Path) -> Result<WriterLock, Refusal> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join(WRITER_LOCK_FILE))
            .map_err(|e| io("open the writer lock", e))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                let why = "the writer lock of this store is held, by another process or another open store";
                return Err(crate::constraints::refused(words::WRITER_LOCKED, crate::constraints::KEY_REFUSE_A_SECOND_OPEN, why));
            }
            Err(TryLockError::Error(e)) => return Err(io("take the writer lock", e)),
        }
        // Lifted rule (writer_lease.rs): the OS lock is the authority, the process number only
        // tells a person who holds it; a line left by a dead process blocks nothing.
        file.set_len(0)
            .and_then(|_| file.write_all(format!("{}\n", std::process::id()).as_bytes()))
            .map_err(|e| io("write the writer lock", e))?;
        Ok(WriterLock { file })
    }
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        // The move "close" (STORE_LIFE): the writer lock goes with the open store. Unlocked
        // before the file closes, so a copy of the descriptor in a child process holds nothing.
        let _ = self.file.unlock();
    }
}

/// A build's format stamp is one line of text; checked before anything is made on disk.
pub(crate) fn check_stamp_text(format_stamp: &str) -> Result<(), Refusal> {
    if format_stamp.is_empty() || format_stamp.contains(['\n', '\r']) {
        return Err(Refusal::new(words::FORMAT_MISMATCH, "a format stamp is one line of text"));
    }
    Ok(())
}

/// ST-4: the stamp on disk is exactly `engine_format` and this build's `format_stamp`, in both
/// directions. A store with data and no stamp is refused, never stamped anew; an empty folder
/// is stamped. Conversion, if ever, belongs to an import.
/// `before`: the engine's forms this build opens and writes on in its own: a writer stamps such a store anew.
pub(crate) fn check_format_stamp(files: &dyn StoreFiles, engine_format: &str, before: &[&str], format_stamp: &str, has_data: bool, writes: bool) -> Result<(), Refusal> {
    check_stamp_text(format_stamp)?;
    let expected = format!("{engine_format}\nbuild {format_stamp}\n");
    match (files.read(FORMAT_FILE).map_err(|e| io("read the format stamp", e))?, has_data) {
        (Some(found), _) => {
            let of_before = |form: &&str| found == format!("{form}\nbuild {format_stamp}\n").as_bytes();
            if before.iter().any(of_before) {
                return if writes { write_whole(files, "", FORMAT_FILE, expected.as_bytes()) } else { Ok(()) };
            }
            if found != expected.as_bytes() {
                return Err(Refusal::new(
                    words::FORMAT_MISMATCH,
                    format!(
                        "the store's format stamp is {:?}; this build opens only {:?}",
                        String::from_utf8_lossy(&found).trim_end(),
                        expected.trim_end()
                    ),
                ));
            }
            Ok(())
        }
        (None, true) => Err(Refusal::new(words::FORMAT_MISMATCH, "the store has data and no format stamp")),
        (None, false) => write_whole(files, "", FORMAT_FILE, expected.as_bytes()),
    }
}

pub(crate) fn unhex(text: &str) -> Option<BlobHash> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(BlobHash(out))
}

pub(crate) fn blob_piece(hash: &BlobHash) -> u64 {
    let mut first = [0u8; 8];
    first.copy_from_slice(&hash.0[..8]);
    u64::from_le_bytes(first) | BLOB_PIECE_BIT
}

pub(crate) const BLOB_CHUNK_SIZE: usize = 256 * 1024;
const CHUNKED_BLOB_MAGIC: &[u8; 8] = b"O1BLBCH1";
const PREFIX_LEN: usize = 12;

fn chunk_piece(hash: &BlobHash, idx: u32) -> u64 {
    let digest = FileHasher::new()
        .update(b"oneiron.store.blob.chunk.v1")
        .update(&hash.0)
        .update(&idx.to_le_bytes())
        .finish();
    u64::from_le_bytes(digest[..8].try_into().unwrap())
}

/// The prefix is not trusted. Even on a very large file, do not let it turn a header
/// read into a whole-file allocation. V1 needs one digest per chunk; allow twice that
/// and a chunk for the fixed fields and seal framing.
fn sealed_header_len(prefix: &[u8], file_len: u64) -> Option<usize> {
    let len = u32::from_le_bytes(prefix.get(8..PREFIX_LEN)?.try_into().ok()?) as u64;
    let size = BLOB_CHUNK_SIZE as u64;
    let limit = size + 64 * file_len.div_ceil(size);
    (len > 0 && len <= limit && PREFIX_LEN as u64 + len <= file_len).then_some(len as usize)
}

/// The versioned postcard encoding, sealed under the blob's own number. The full hash
/// matters here: the number alone identifies only some bits of it.
#[derive(serde::Serialize, serde::Deserialize)]
struct ChunkedBlobHeader {
    version: u32,
    blob_hash: [u8; 32],
    total_len: u64,
    chunk_size: u32,
    aead_overhead: u32,
    chunk_hashes: Vec<[u8; 32]>,
}

impl ChunkedBlobHeader {
    fn file_len(&self, start: u64) -> Option<u64> {
        let count = self.chunk_hashes.len() as u64;
        let overhead = count.checked_mul(u64::from(self.aead_overhead))?;
        start.checked_add(self.total_len)?.checked_add(overhead)
    }

    fn open(key: &FileKey, hash: &BlobHash, sealed: &[u8], file_len: u64) -> Option<Self> {
        let plain = key.open(blob_piece(hash), sealed)?;
        let header: Self = postcard::from_bytes(&plain).ok()?;
        let start = (PREFIX_LEN + sealed.len()) as u64;
        if header.version != 1
            || header.blob_hash != hash.0
            || header.chunk_size != BLOB_CHUNK_SIZE as u32
            || header.total_len <= BLOB_CHUNK_SIZE as u64
            || header.aead_overhead == 0
            || header.chunk_hashes.len() as u64 != header.total_len.div_ceil(BLOB_CHUNK_SIZE as u64)
            || header.file_len(start)? != file_len
            || postcard::to_allocvec(&header).ok()? != plain
        {
            return None;
        }
        Some(header)
    }

    fn stride(&self) -> u64 {
        u64::from(self.chunk_size) + u64::from(self.aead_overhead)
    }

    fn open_chunk(&self, key: &FileKey, idx: usize, sealed: &[u8]) -> Option<Vec<u8>> {
        let expected = self.chunk_hashes.get(idx)?;
        let piece = chunk_piece(&BlobHash(self.blob_hash), idx.try_into().ok()?);
        let plain = key.open(piece, sealed)?;
        let len = sealed.len().checked_sub(self.aead_overhead as usize)?;
        (plain.len() == len && file_hash(&plain) == *expected).then_some(plain)
    }
}

/// Both forms have been authenticated. Only the chunked one still needs disk reads.
enum BlobLayout {
    Single(Vec<u8>),
    Chunked {
        header: ChunkedBlobHeader,
        start: u64,
    },
}

/// Large bytes beside the rows: `blobs/<hex of the hash>`, one sealed file per BLAKE3 hash of the
/// plain bytes, the same for every engine on disk.
pub(crate) struct BlobFiles {
    files: Arc<dyn StoreFiles>,
    key: Arc<FileKey>,
    /// The uploads open now ([`blob_uploads`]).
    uploads: Mutex<BTreeMap<core_base::Id, blob_uploads::BlobUploadSession>>,
}

impl BlobFiles {
    /// `writes`: false for a reader beside the writer, which makes no folder.
    pub fn open(files: Arc<dyn StoreFiles>, key: Arc<FileKey>, writes: bool) -> Result<BlobFiles, Refusal> {
        if writes {
            files.make_folder(BLOB_FOLDER).map_err(|e| io("make the folder of large bytes", e))?;
        }
        Ok(BlobFiles { files, key, uploads: Mutex::default() })
    }

    fn name(hash: &BlobHash) -> String {
        format!("{BLOB_FOLDER}/{}", hash.to_hex())
    }

    fn seal_chunked(&self, hash: &BlobHash, plain: &[u8]) -> Option<Vec<u8>> {
        // Measure one seal before writing the header so we need only one file-sized buffer.
        let first = self
            .key
            .seal(chunk_piece(hash, 0), &plain[..BLOB_CHUNK_SIZE]);
        let overhead = first.len().checked_sub(BLOB_CHUNK_SIZE)?;
        let header = ChunkedBlobHeader {
            version: 1,
            blob_hash: hash.0,
            total_len: plain.len() as u64,
            chunk_size: BLOB_CHUNK_SIZE as u32,
            aead_overhead: overhead.try_into().ok()?,
            chunk_hashes: plain.chunks(BLOB_CHUNK_SIZE).map(file_hash).collect(),
        };
        let header_bytes = postcard::to_allocvec(&header).ok()?;
        let sealed_header = self.key.seal(blob_piece(hash), &header_bytes);
        let len = u32::try_from(sealed_header.len()).ok()?;
        let file_len = header.file_len(PREFIX_LEN as u64 + u64::from(len))?;
        let mut out = Vec::with_capacity(file_len.try_into().ok()?);
        out.extend_from_slice(CHUNKED_BLOB_MAGIC);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&sealed_header);
        out.extend_from_slice(&first);
        for (idx, chunk) in plain.chunks(BLOB_CHUNK_SIZE).enumerate().skip(1) {
            let sealed = self
                .key
                .seal(chunk_piece(hash, idx.try_into().ok()?), chunk);
            if sealed.len() != chunk.len() + overhead {
                return None;
            }
            out.extend_from_slice(&sealed);
        }
        Some(out)
    }

    /// Seals and writes the part. When a write fails, its temporary file and its file are removed: then the refusal
    /// is [`STAGING_NOT_WRITTEN`] and nothing of the part is left; when a removal fails too, the write's own refusal
    /// (the engine then stops, and the next open sweeps what no row uses).
    pub fn stage(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        let sealed = if plain.len() <= BLOB_CHUNK_SIZE {
            self.key.seal(blob_piece(hash), plain)
        } else {
            self.seal_chunked(hash, plain).ok_or_else(|| {
                Refusal::new(
                    STAGING_NOT_WRITTEN,
                    "the large bytes cannot be sealed in chunks",
                )
            })?
        };
        if self.has_checked(hash)? {
            return Ok(());
        }
        let name = Self::name(hash);
        let tmp = format!("{name}.tmp");
        let mut renamed = false;
        let wrote = self
            .files
            .write_new(&tmp, &sealed)
            .map_err(|e| io("write a file", e))
            .and_then(|()| {
                self.files.rename(&tmp, &name).map_err(|e| io("rename a file", e))?;
                renamed = true;
                self.files
                    .flush_folder(BLOB_FOLDER)
                    .map_err(|e| io("flush the store's folder", e))
            });
        wrote.map_err(|failed| {
            let clean = if renamed {
                self.files.remove(&tmp).and_then(|()| self.files.remove(&name))
            } else {
                self.files.remove(&tmp)
            };
            match clean {
                Ok(()) => Refusal::new(STAGING_NOT_WRITTEN, format!("large bytes could not be staged on the disk ({}); nothing of them is kept", failed.why)),
                Err(_) => failed,
            }
        })
    }

    pub fn has(&self, hash: &BlobHash) -> bool {
        self.files.exists(&Self::name(hash)).unwrap_or(false)
    }

    /// Checked existence probe for staging: propagates non-NotFound I/O errors so a failed stat
    /// never fools finish/stage into overwriting or unlinking an already-committed blob file.
    pub fn has_checked(&self, hash: &BlobHash) -> Result<bool, Refusal> {
        self.files
            .exists(&Self::name(hash))
            .map_err(|e| io("check a file", e))
    }

    /// The bytes of the sealed file of `hash` on the disk; `None` when it is not there.
    pub fn len(&self, hash: &BlobHash) -> Option<u64> {
        self.files.len_of(&Self::name(hash)).ok().flatten()
    }

    /// True when the file of `hash` may be on the disk: a stat that fails answers true, so a
    /// debt that waits for the file's removal fails closed (need G38).
    pub fn may_be_on_disk(files: &dyn StoreFiles, hash: &BlobHash) -> bool {
        files.exists(&Self::name(hash)).unwrap_or(true)
    }

    pub(crate) fn damaged(hash: &BlobHash) -> Refusal {
        let why = format!("the large bytes {} are damaged", &hash.to_hex()[..12]);
        Refusal::new(words::DAMAGED, why)
    }

    /// A short file is damage, not a missing file. A missing file can mean a move to a tier.
    fn read_at(
        &self,
        hash: &BlobHash,
        name: &str,
        from: u64,
        len: usize,
    ) -> Result<Option<Vec<u8>>, Refusal> {
        self.files.read_at(name, from, len).map_err(|e| {
            if e.kind() == ErrorKind::UnexpectedEof {
                Self::damaged(hash)
            } else {
                io("read large bytes", e)
            }
        })
    }

    fn read_chunked_header(&self, hash: &BlobHash) -> Result<Option<BlobLayout>, Refusal> {
        let name = Self::name(hash);
        let Some(prefix) = self.read_at(hash, &name, 0, PREFIX_LEN)? else {
            return Ok(None);
        };
        if !prefix.starts_with(CHUNKED_BLOB_MAGIC) {
            return Ok(self.read(hash)?.map(BlobLayout::Single));
        }
        let Some(file_len) = self
            .files
            .len_of(&name)
            .map_err(|e| io("size large bytes", e))?
        else {
            return Ok(None);
        };
        let len = sealed_header_len(&prefix, file_len).ok_or_else(|| Self::damaged(hash))?;
        let Some(sealed) = self.read_at(hash, &name, PREFIX_LEN as u64, len)? else {
            return Ok(None);
        };
        let header = ChunkedBlobHeader::open(&self.key, hash, &sealed, file_len)
            .ok_or_else(|| Self::damaged(hash))?;
        let start = PREFIX_LEN as u64 + len as u64;
        Ok(Some(BlobLayout::Chunked { header, start }))
    }

    pub fn len_plain(&self, hash: &BlobHash) -> Result<Option<u64>, Refusal> {
        Ok(self.read_chunked_header(hash)?.map(|layout| match layout {
            BlobLayout::Single(bytes) => bytes.len() as u64,
            BlobLayout::Chunked { header, .. } => header.total_len,
        }))
    }

    pub fn read_range_checked(
        &self,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<BlobRangeOutcome, Refusal> {
        let (header, start) = match self.read_chunked_header(hash)? {
            None => return Ok(BlobRangeOutcome::Missing),
            Some(BlobLayout::Single(plain)) => {
                return Ok(BlobRangeOutcome::from_plain(Some(plain), range));
            }
            Some(BlobLayout::Chunked { header, start }) => (header, start),
        };
        let Some(end) = range
            .from
            .checked_add(range.len)
            .filter(|end| *end <= header.total_len)
        else {
            return Ok(BlobRangeOutcome::PastEnd(header.total_len));
        };
        if range.len == 0 {
            return Ok(BlobRangeOutcome::Ready(Vec::new()));
        }
        let name = Self::name(hash);
        let size = u64::from(header.chunk_size);
        let damaged = || Self::damaged(hash);
        let mut out = Vec::with_capacity(range.len.try_into().map_err(|_| damaged())?);
        // The checked file length bounds every offset up to the end of the last seal.
        for idx in range.from / size..=(end - 1) / size {
            let base = idx * size;
            let len = size.min(header.total_len - base);
            let sealed_len = len + u64::from(header.aead_overhead);
            let offset = start + idx * header.stride();
            let n = usize::try_from(sealed_len).map_err(|_| damaged())?;
            let Some(sealed) = self.read_at(hash, &name, offset, n)? else {
                return Ok(BlobRangeOutcome::Missing);
            };
            let plain = header
                .open_chunk(&self.key, idx as usize, &sealed)
                .ok_or_else(damaged)?;
            let from = range.from.saturating_sub(base) as usize;
            let to = len.min(end - base) as usize;
            out.extend_from_slice(&plain[from..to]);
        }
        Ok(BlobRangeOutcome::Ready(out))
    }

    /// Authenticate and assemble every piece. The caller still checks the whole content hash.
    fn open_pieces(key: &FileKey, hash: &BlobHash, bytes: &[u8]) -> Option<Vec<u8>> {
        if !bytes.starts_with(CHUNKED_BLOB_MAGIC) {
            return key.open(blob_piece(hash), bytes);
        }
        let file_len = bytes.len() as u64;
        let len = sealed_header_len(bytes, file_len)?;
        let (sealed, chunks) = bytes.get(PREFIX_LEN..)?.split_at_checked(len)?;
        let header = ChunkedBlobHeader::open(key, hash, sealed, file_len)?;
        let mut out = Vec::with_capacity(header.total_len.try_into().ok()?);
        for (idx, chunk) in chunks.chunks(header.stride().try_into().ok()?).enumerate() {
            out.extend_from_slice(&header.open_chunk(key, idx, chunk)?);
        }
        Some(out)
    }

    pub(crate) fn open_sealed_bytes(
        key: &FileKey,
        hash: &BlobHash,
        bytes: &[u8],
    ) -> Option<Vec<u8>> {
        Self::open_pieces(key, hash, bytes).filter(|plain| BlobHash::of(plain) == *hash)
    }

    pub fn read(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        let Some(sealed) = self
            .files
            .read(&Self::name(hash))
            .map_err(|e| io("read large bytes", e))?
        else {
            return Ok(None);
        };
        match Self::open_pieces(&self.key, hash, &sealed) {
            Some(plain) if BlobHash::of(&plain) == *hash => Ok(Some(plain)),
            _ => Err(Self::damaged(hash)),
        }
    }

    pub fn remove(&self, hash: &BlobHash) -> Result<(), Refusal> {
        self.files.remove(&Self::name(hash)).map_err(|e| io("remove large bytes", e))
    }

    /// The hashes of every blob file in the folder (temporary files are not listed).
    pub fn list(&self) -> Result<Vec<BlobHash>, Refusal> {
        let names = self.files.list(BLOB_FOLDER).map_err(|e| io("list the large bytes", e))?;
        Ok(names.iter().filter_map(|n| unhex(n)).collect())
    }

    pub fn sweep(&self, in_use: &dyn Fn(&BlobHash) -> Result<bool, Refusal>) -> Result<(), Refusal> {
        let mut remove = Vec::new();
        for name in self.files.list(BLOB_FOLDER).map_err(|e| io("list the large bytes", e))? {
            let unused = if name.ends_with(".tmp") {
                true
            } else if let Some(h) = unhex(&name) {
                !in_use(&h)?
            } else {
                false
            };
            if unused {
                remove.push(name);
            }
        }
        for name in remove {
            self.files
                .remove(&format!("{BLOB_FOLDER}/{name}"))
                .map_err(|e| io("remove large bytes no row uses", e))?;
        }
        self.files.flush_folder(BLOB_FOLDER).map_err(|e| io("flush the folder of large bytes", e))
    }
}

pub(crate) mod blob_uploads;

const VAULT_VOLUME_MARKER: &str = ".volume-id";
const BUILD_VOLUME_MARKER: &str = ".oneiron-volume-id";

fn fresh_volume_id() -> core_base::Id {
    let entropy = FileKey::generate().seal(0, b"workspace-volume-id");
    core_base::Id::of(core_base::Purpose::new("store.workspace.volume"), &[&entropy])
}

fn read_marker(path: &Path) -> io::Result<Option<core_base::Id>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => {}
        Ok(_) => return Err(io::Error::other("workspace volume changed")),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    let bytes = fs::read(path)?;
    core_base::Id::from_stored(&bytes)
        .map(Some)
        .ok_or_else(|| io::Error::other("workspace volume changed"))
}

fn ensure_marker(path: &Path) -> io::Result<core_base::Id> {
    if let Some(id) = read_marker(path)? {
        return Ok(id);
    }
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("volume marker has no parent directory"))?;
    let id = fresh_volume_id();
    let tmp = dir.join(format!(".{}.tmp", id.to_hex()));
    let mut file = private_file().write(true).create_new(true).open(&tmp)?;
    let written = file
        .write_all(&id.to_stored())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    match fs::hard_link(&tmp, path) {
        Ok(()) => {
            let _ = fs::remove_file(&tmp);
            File::open(dir)?.sync_all()?;
            Ok(id)
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&tmp);
            read_marker(path)?.ok_or_else(|| io::Error::other("workspace volume changed"))
        }
        Err(_) => {
            let _ = fs::remove_file(&tmp);
            match private_file().write(true).create_new(true).open(path) {
                Ok(mut f) => {
                    f.write_all(&id.to_stored())?;
                    f.sync_all()?;
                    File::open(dir)?.sync_all()?;
                    Ok(id)
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    read_marker(path)?.ok_or_else(|| io::Error::other("workspace volume changed"))
                }
                Err(e) => Err(e),
            }
        }
    }
}

/// Identity of the two directories a host actually probed. A missing or replaced mount
/// must never count as evidence that a workspace vanished.
#[derive(Clone, Debug, Eq, serde::Serialize, serde::Deserialize)]
pub struct VolumePlacement {
    pub vault: PathBuf,
    pub build: PathBuf,
    pub vault_volume: core_base::Id,
    pub build_volume: core_base::Id,
    split: bool,
}

impl PartialEq for VolumePlacement {
    fn eq(&self, other: &Self) -> bool {
        self.vault == other.vault
            && self.build == other.build
            && self.vault_volume == other.vault_volume
            && self.build_volume == other.build_volume
    }
}

impl VolumePlacement {
    pub fn probe(vault: &Path, build: &Path) -> io::Result<Self> {
        let vault = vault.canonicalize()?;
        let build = build.canonicalize()?;
        let a = fs::metadata(&vault)?;
        let b = fs::metadata(&build)?;
        if !a.is_dir() || !b.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        #[cfg(unix)]
        let split = {
            use std::os::unix::fs::MetadataExt;
            a.dev() != b.dev()
        };
        #[cfg(not(unix))]
        let split = false;
        let workspaces = vault.join(WORKSPACES);
        if !workspaces.try_exists()? {
            make_private_folder(&workspaces)?;
            File::open(&vault)?.sync_all()?;
        }
        let vault_volume = ensure_marker(&workspaces.join(VAULT_VOLUME_MARKER))?;
        let build_volume = ensure_marker(&build.join(BUILD_VOLUME_MARKER))?;
        Ok(Self {
            vault,
            build,
            vault_volume,
            build_volume,
            split,
        })
    }

    pub fn split(&self) -> bool {
        self.split
    }

    pub fn slot(&self, id: core_base::Id) -> PathBuf {
        self.build.join(format!("oneiron-{}", id.to_hex()))
    }

    pub fn verify(&self, vault: &Path) -> io::Result<()> {
        let changed = || io::Error::other("workspace volume changed");
        let vault = vault.canonicalize().map_err(|_| changed())?;
        let build = self.build.canonicalize().map_err(|_| changed())?;
        if vault != self.vault || build != self.build {
            return Err(changed());
        }
        let a = fs::metadata(&vault).map_err(|_| changed())?;
        let b = fs::metadata(&build).map_err(|_| changed())?;
        if !a.is_dir() || !b.is_dir() {
            return Err(changed());
        }
        let vault_id = read_marker(&vault.join(WORKSPACES).join(VAULT_VOLUME_MARKER))
            .map_err(|_| changed())?;
        let build_id = read_marker(&build.join(BUILD_VOLUME_MARKER)).map_err(|_| changed())?;
        if vault_id == Some(self.vault_volume) && build_id == Some(self.build_volume) {
            Ok(())
        } else {
            Err(changed())
        }
    }
}

pub(crate) const WORKSPACES: &str = "workspaces";

/// The host holds the per-slot lock from before reading the journal through the last
/// checkpoint. Erase never waits on a running holder; it leaves the debt outstanding.
pub struct WorkspaceJournal {
    pub(crate) directory: PathBuf,
    pub(crate) slot: core_base::Id,
    _held: File,
}

impl WorkspaceJournal {
    pub fn acquire(vault: &Path, slot: core_base::Id) -> io::Result<Self> {
        let directory = vault.canonicalize()?.join(WORKSPACES);
        if !directory.try_exists()? {
            make_private_folder(&directory)?;
            File::open(vault)?.sync_all()?;
        }
        let file = directory.join(format!("{}.lock", slot.to_hex()));
        let held = private_file()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(file)?;
        held.try_lock().map_err(io::Error::from)?;
        Ok(Self {
            directory,
            slot,
            _held: held,
        })
    }

    pub fn reservoir(&self) -> PathBuf {
        self.directory
            .join(format!("{}.rescue", self.slot.to_hex()))
    }

    pub(crate) fn manifest(&self) -> PathBuf {
        self.directory.join(format!("{}.v1", self.slot.to_hex()))
    }

    /// Serialize manifest publication with the Store taking its erase inventory.
    pub(crate) fn catalog(directory: &Path) -> io::Result<File> {
        let held = File::open(directory)?;
        held.lock()?;
        Ok(held)
    }

    pub(crate) fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        let path = self.manifest();
        let tmp = path.with_extension("tmp");
        let mut f = private_file()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(tmp, path)?;
        File::open(&self.directory)?.sync_all()
    }

    /// Removes a workspace tree, restoring owner directory rights through held
    /// `O_NOFOLLOW` handles if a guest removed write or search permissions.
    pub fn remove_tree(root: &Path) -> io::Result<()> {
        let removed = match fs::remove_dir_all(root) {
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                open_up(root).and_then(|()| fs::remove_dir_all(root))
            }
            other => other,
        };
        match removed {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    pub fn remove_build(&self, placement: &VolumePlacement) -> io::Result<()> {
        placement.verify(self.directory.parent().unwrap())?;
        Self::remove_tree(&placement.slot(self.slot))?;
        File::open(&placement.build)?.sync_all()
    }

    pub(crate) fn finish(&self, placement: &VolumePlacement) -> io::Result<()> {
        self.remove_build(placement)?;
        for file in [
            self.reservoir(),
            self.reservoir().with_extension("reserve"),
            self.reservoir().with_extension("next"),
            self.manifest().with_extension("tmp"),
        ] {
            match fs::remove_file(file) {
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                result => result?,
            }
        }
        let dir = File::open(&self.directory)?;
        dir.sync_all()?;
        fs::remove_file(self.manifest())?;
        dir.sync_all()
    }
}

impl Drop for WorkspaceJournal {
    fn drop(&mut self) {
        // Unlock before closing so a transient dup in a forked child process holds nothing.
        let _ = self._held.unlock();
    }
}

#[cfg(test)]
mod blob_upload_tests;
#[cfg(test)]
mod chunked_blob_tests;

#[cfg(test)]
mod tests {
    use super::WorkspaceJournal;

    #[test]
    fn workspace_journal_drop_unlocks_before_close_even_with_cloned_fd() {
        let vault = tempfile::tempdir().unwrap();
        let slot = core_base::Id::of(crate::tests::P, &[b"slot"]);
        let journal = WorkspaceJournal::acquire(vault.path(), slot).unwrap();
        let inherited = journal._held.try_clone().unwrap();
        drop(journal);

        let _reopened = WorkspaceJournal::acquire(vault.path(), slot).unwrap();
        drop(inherited);
    }
}
