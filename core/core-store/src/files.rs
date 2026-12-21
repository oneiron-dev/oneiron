//! What every engine on disk shares: the one boundary of the Store's files ([`StoreFiles`]), the
//! writer lock (ST-1), the format stamp (ST-4), whole-file writes, and the large bytes beside the
//! rows. The journal and the LMDB engine differ only in where they keep the records and the image;
//! these files are the same in both.

use crate::{BlobHash, words};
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

/// Blobs are sealed under numbers with the top bit set; records use small numbers and images
/// numbers with bit 62 set, so the sealed bytes of one can never be taken for another.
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
    /// The whole file `name` (parts joined by `/`) inside the folder `under`, only when it is a
    /// plain file reached through folders that are not links: `None` otherwise, or when it is not
    /// there. Its kind is read before the open, the open neither blocks nor follows a link, and a
    /// file over [`FOLDER_FILE_MOST`] bytes at that moment is refused ([`ErrorKind::FileTooLarge`]),
    /// never read. A file with a second name (a hard link) is refused. Need G38.
    fn read_beneath(&self, under: &str, name: &Path) -> io::Result<Option<Vec<u8>>> {
        let _ = (under, name);
        Err(io::Error::from(ErrorKind::Unsupported))
    }
    /// The length in bytes of the file `name`, without reading it; `None` when it is not there.
    /// A value that cannot say refuses, and its caller then bounds nothing before a read. Need G38.
    fn size(&self, name: &str) -> io::Result<Option<u64>> {
        let _ = name;
        Err(io::Error::from(ErrorKind::Unsupported))
    }
    /// Every plain file in the tree of the folder `under`, by its path inside it (parts joined by
    /// `/`), in path order: each folder is opened from its held parent with no link followed, so a
    /// folder the holder swaps for a link while the walk runs is neither listed nor entered. A
    /// link, a FIFO or a device is not listed. Need G38.
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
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
    fn read_beneath(&self, under: &str, name: &Path) -> io::Result<Option<Vec<u8>>> {
        use std::io::Read;
        let Some((file, opened)) = beneath::open_file(&self.path(under), name)? else { return Ok(None) };
        // A second name (a hard link) may reach a file outside the folder on the same disk: its bytes are not staged.
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::nlink(&opened) > 1 {
            return Err(io::Error::new(ErrorKind::PermissionDenied, "a folder's file with a second name (a hard link) is not read"));
        }
        if opened.len() > FOLDER_FILE_MOST {
            return Err(io::Error::new(ErrorKind::FileTooLarge, "a folder's file is over the bound of a read"));
        }
        let mut bytes = Vec::new();
        file.take(FOLDER_FILE_MOST + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > FOLDER_FILE_MOST {
            return Err(io::Error::new(ErrorKind::FileTooLarge, "a folder's file grew over the bound of a read"));
        }
        Ok(Some(bytes))
    }
    fn size(&self, name: &str) -> io::Result<Option<u64>> {
        match fs::metadata(self.path(name)) {
            Ok(seen) => Ok(Some(seen.len())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
        beneath::walk(&self.path(under))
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
/// first mkdir: a laid folder's plain bytes are never open to another local user. Need G38.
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

/// The deepest a walk of a holder's folder goes, and the most entries it lists: a tree over
/// either is refused, never taken as walked in full, so it proves no erase. Need G38.
pub(crate) const FOLDER_WALK_DEPTH: usize = 64;
pub(crate) const FOLDER_WALK_MOST: usize = 1 << 18;

/// The most bytes of one file of a materialized folder: the Store lays none larger and reads none
/// larger ([`StoreFiles::read_beneath`]), checked at the moment of the act. Need G38.
pub const FOLDER_FILE_MOST: u64 = 256 << 20;

/// The acts on a holder's folder (need G38), each done from a held handle of the folder that holds
/// the file (openat-style), so nothing the holder swaps between a list and an act is followed: a
/// link in any part is never followed, a file's kind is read before it is opened and its size at
/// the open, no open blocks, and every name the disk gives is taken as bytes (UTF-8 or not).
#[cfg(unix)]
mod beneath {
    use super::{FOLDER_WALK_DEPTH, FOLDER_WALK_MOST};
    use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags};
    use rustix::io::Errno;
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io::{self, ErrorKind};
    use std::os::fd::{AsFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Component, Path, PathBuf};
    use std::rc::Rc;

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

    /// The held folder that holds `name` under `root`, and its last part; `None` when a part is not
    /// there. Every part must be a plain name: a root, `.` first, or `..` is refused at this
    /// boundary, whoever calls it. A part that is a link or a file is refused.
    fn parent(root: &Path, name: &Path) -> Result<Option<(OwnedFd, OsString)>, Errno> {
        let mut parts = Vec::new();
        for part in name.components() {
            match part {
                Component::Normal(part) => parts.push(part),
                _ => return Err(Errno::INVAL),
            }
        }
        let Some(last) = parts.pop() else { return Err(Errno::INVAL) };
        let mut dir = match open_dir(root) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Errno::from_io_error(&e).unwrap_or(Errno::IO)),
            Ok(dir) => dir,
        };
        for part in parts {
            dir = match open_folder_at(&dir, part) {
                Err(Errno::NOENT) => return Ok(None),
                other => other?,
            };
        }
        Ok(Some((dir, last.to_os_string())))
    }

    /// Opens the plain file `last` of the held `dir` with its metadata at the open. Its kind is read
    /// before the open (a FIFO or a device is never opened), the open does not block and follows
    /// no link, and the file opened must be the one seen.
    fn open_in(dir: &OwnedFd, last: &OsStr) -> io::Result<Option<(File, std::fs::Metadata)>> {
        let seen = match rustix::fs::statat(dir, last, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(seen) => seen,
            Err(Errno::NOENT) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if FileType::from_raw_mode(seen.st_mode as _) != FileType::RegularFile {
            return Ok(None);
        }
        let file = match rustix::fs::openat(dir, last, OFlags::RDONLY | OFlags::NONBLOCK | NO_LINK, Mode::empty()) {
            Ok(fd) => File::from(fd),
            Err(e) if e == Errno::NOENT || not_plain(e) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let opened = file.metadata()?;
        if !opened.file_type().is_file() || opened.dev() != seen.st_dev as u64 || opened.ino() != seen.st_ino as u64 {
            return Ok(None);
        }
        Ok(Some((file, opened)))
    }

    /// The held folder of `name` and its last part, `None` when it is not a file reached through
    /// plain folders; a name that leaves `root` is an error.
    fn reach(root: &Path, name: &Path) -> io::Result<Option<(OwnedFd, OsString)>> {
        match parent(root, name) {
            Ok(found) => Ok(found),
            Err(e) if not_plain(e) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Opens the plain file `name` under `root` ([`open_in`]); `None` when it is not there or not a
    /// plain file reached through folders.
    pub(super) fn open_file(root: &Path, name: &Path) -> io::Result<Option<(File, std::fs::Metadata)>> {
        let Some((dir, last)) = reach(root, name)? else { return Ok(None) };
        open_in(&dir, &last)
    }

    /// Every plain file of the tree under `root`, each folder opened from its held parent with no
    /// link followed, only when its turn comes (one handle per level at most). Over
    /// [`FOLDER_WALK_DEPTH`] levels or [`FOLDER_WALK_MOST`] entries the walk is refused, never cut.
    pub(super) fn walk(root: &Path) -> io::Result<Vec<PathBuf>> {
        let mut out = Vec::new();
        let top = match open_dir(root) {
            Ok(dir) => Rc::new(dir),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e),
        };
        let mut todo: Vec<(Rc<OwnedFd>, Option<OsString>, PathBuf, usize)> = vec![(top, None, PathBuf::new(), 0)];
        let mut entries = 0usize;
        while let Some((parent, name, rel, depth)) = todo.pop() {
            let dir = match name {
                None => parent,
                Some(name) => match open_folder_at(&*parent, &name) {
                    Ok(child) => Rc::new(child),
                    Err(e) if e == Errno::NOENT || not_plain(e) => continue,
                    Err(e) => return Err(e.into()),
                },
            };
            for entry in rustix::fs::Dir::read_from(&*dir)? {
                let entry = entry?;
                let name = OsStr::from_bytes(entry.file_name().to_bytes());
                if name == "." || name == ".." {
                    continue;
                }
                entries += 1;
                if entries > FOLDER_WALK_MOST {
                    return Err(io::Error::other("a folder holds more entries than a walk lists"));
                }
                let path = rel.join(name);
                match kind_at(&dir, name, entry.file_type())? {
                    Some(FileType::RegularFile) => out.push(path),
                    Some(FileType::Directory) if depth >= FOLDER_WALK_DEPTH => {
                        return Err(io::Error::other("a folder is deeper than a walk goes"));
                    }
                    Some(FileType::Directory) => todo.push((dir.clone(), Some(name.to_os_string()), path, depth + 1)),
                    _ => {}
                }
            }
        }
        out.sort();
        Ok(out)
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

/// Without held folder handles, no act on a holder's folder is done: each is refused.
#[cfg(not(unix))]
mod beneath {
    use std::fs::File;
    use std::io::{self, ErrorKind};
    use std::path::{Path, PathBuf};
    pub(super) fn open_file(_: &Path, _: &Path) -> io::Result<Option<(File, std::fs::Metadata)>> {
        Err(io::Error::from(ErrorKind::Unsupported))
    }
    pub(super) fn walk(_: &Path) -> io::Result<Vec<PathBuf>> {
        Err(io::Error::from(ErrorKind::Unsupported))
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
pub(crate) fn check_format_stamp(files: &dyn StoreFiles, engine_format: &str, format_stamp: &str, has_data: bool) -> Result<(), Refusal> {
    check_stamp_text(format_stamp)?;
    let expected = format!("{engine_format}\nbuild {format_stamp}\n");
    match (files.read(FORMAT_FILE).map_err(|e| io("read the format stamp", e))?, has_data) {
        (Some(found), _) => {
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

fn unhex(text: &str) -> Option<BlobHash> {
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

/// More bytes than sealing one part adds to it: a sealed file longer than a bound plus this holds
/// a plain part over the bound.
const SEAL_ADDS_UNDER: u64 = 4096;

/// Large bytes beside the rows: `blobs/<hex of the hash>`, one sealed file per BLAKE3 hash of the
/// plain bytes, the same for every engine on disk.
pub(crate) struct BlobFiles {
    files: Arc<dyn StoreFiles>,
    key: Arc<FileKey>,
}

impl BlobFiles {
    /// `writes`: false for a reader beside the writer, which makes no folder.
    pub fn open(files: Arc<dyn StoreFiles>, key: Arc<FileKey>, writes: bool) -> Result<BlobFiles, Refusal> {
        if writes {
            files.make_folder(BLOB_FOLDER).map_err(|e| io("make the folder of large bytes", e))?;
        }
        Ok(BlobFiles { files, key })
    }

    fn name(hash: &BlobHash) -> String {
        format!("{BLOB_FOLDER}/{}", hash.to_hex())
    }

    /// Seals and writes the part. When a write fails, its temporary file and its file are removed: then the refusal
    /// is [`STAGING_NOT_WRITTEN`] and nothing of the part is left; when a removal fails too, the write's own refusal
    /// (the engine then stops, and the next open sweeps what no row uses).
    pub fn stage(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        let sealed = self.key.seal(blob_piece(hash), plain);
        let name = Self::name(hash);
        write_whole(self.files.as_ref(), BLOB_FOLDER, &hash.to_hex(), &sealed).map_err(|failed| {
            match self.files.remove(&format!("{name}.tmp")).and_then(|()| self.files.remove(&name)) {
                Ok(()) => Refusal::new(STAGING_NOT_WRITTEN, format!("large bytes could not be staged on the disk ({}); nothing of them is kept", failed.why)),
                Err(_) => failed,
            }
        })
    }

    /// True when the sealed file of `hash` is longer than a plain part of `most` bytes can seal to
    /// (a seal adds less than [`SEAL_ADDS_UNDER`]), asked of the files without reading it; false
    /// when the files cannot say.
    pub fn sealed_over(files: &dyn StoreFiles, hash: &BlobHash, most: u64) -> bool {
        files.size(&Self::name(hash)).ok().flatten().is_some_and(|len| len > most + SEAL_ADDS_UNDER)
    }

    pub fn has(&self, hash: &BlobHash) -> bool {
        self.files.exists(&Self::name(hash)).unwrap_or(false)
    }

    /// True when the file of `hash` may be on the disk: a stat that fails answers true, so a
    /// debt that waits for the file's removal fails closed (need G38).
    pub fn may_be_on_disk(files: &dyn StoreFiles, hash: &BlobHash) -> bool {
        files.exists(&Self::name(hash)).unwrap_or(true)
    }

    pub fn read(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        let Some(sealed) = self.files.read(&Self::name(hash)).map_err(|e| io("read large bytes", e))? else {
            return Ok(None);
        };
        match self.key.open(blob_piece(hash), &sealed) {
            Some(plain) if BlobHash::of(&plain) == *hash => Ok(Some(plain)),
            _ => Err(Refusal::new(words::DAMAGED, format!("the large bytes {} are damaged", &hash.to_hex()[..12]))),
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

    pub fn sweep(&self, in_use: &dyn Fn(&BlobHash) -> bool) -> Result<(), Refusal> {
        for name in self.files.list(BLOB_FOLDER).map_err(|e| io("list the large bytes", e))? {
            let unused = name.ends_with(".tmp") || unhex(&name).is_some_and(|h| !in_use(&h));
            if unused {
                self.files.remove(&format!("{BLOB_FOLDER}/{name}")).map_err(|e| io("remove large bytes no row uses", e))?;
            }
        }
        self.files.flush_folder(BLOB_FOLDER).map_err(|e| io("flush the folder of large bytes", e))
    }
}
