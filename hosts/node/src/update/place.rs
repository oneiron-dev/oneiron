//! Safe exclusive staging, retire-before-install placement, and waiting-slot promotion.
//! Reads a candidate's bytes only and refuses symlinks or non-directories. A release that
//! replaces the installed command is run once it is in place, by [`first_run`]; the command it
//! replaced is kept beside `bin` until it has answered.

use super::{COMMAND, ReleaseSource, WAITING_DIR, WAITING_VERSION, first_run, swap::Swap};
use crate::door::inherited::Run;
use core_base::fingerprint::FileHasher;
use std::fs::{File, Metadata, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The folder of the installed command, in the engine home.
const BIN_DIR: &str = "bin";
/// Beside [`BIN_DIR`]: the command that a release replaced, until that release has answered its
/// first run.
const PREVIOUS: &str = ".oneiron.previous";
/// Number of distinct exclusive staging paths tried before failing on `AlreadyExists`.
const STAGE_ATTEMPTS: usize = 128;

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

/// A validated byte source for a release executable (path or in-memory bytes).
pub(super) enum SourceReader<'a> {
    File(File),
    Bytes(io::Cursor<&'a [u8]>),
}

impl Read for SourceReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            SourceReader::File(file) => file.read(buf),
            SourceReader::Bytes(cursor) => cursor.read(buf),
        }
    }
}

/// Opens and validates `source` without executing it or mutating the engine home.
pub(super) fn open_source(source: &ReleaseSource) -> io::Result<SourceReader<'_>> {
    match source {
        ReleaseSource::Path(path) => Ok(SourceReader::File(open_executable(path)?)),
        ReleaseSource::Bytes(bytes) => Ok(SourceReader::Bytes(io::Cursor::new(bytes.as_slice()))),
    }
}

/// What became of a release that was made the installed command.
pub(super) enum Placed {
    /// It is the command. Where it replaced one, it has answered its first run.
    Installed,
    /// Its first run failed, for this reason: the command it replaced is back.
    RolledBack(String),
}

/// Makes `source` the command `$HOME/.oneiron/bin/oneiron` and retires any waiting update before
/// committing the rename. Symlinks or non-directories at the engine home, `bin`, or
/// `update-waiting` are refused before modifying the installed command.
pub(super) fn install(engine: &Path, source: impl Read) -> io::Result<Placed> {
    let waiting = engine.join(WAITING_DIR);
    inspect_dir(engine)?;
    inspect_dir(&waiting)?;
    let (command, staged, _) = stage_install(engine, source)?;
    let replaces = inspect_regular_or_absent(&command, "cannot inspect installed command")?;
    clear_waiting(&waiting)?;
    commit(engine, staged, &command, replaces, None)
}

/// `--now` installs the waiting release itself, not a newer automatic offer. Keeps the waiting
/// files in place for retry until the staged command has replaced the old one for good (one
/// that is rolled back still waits), and verifies `expected_hash` when present against the
/// exact bytes staged. `held` gives the serving engine to swap it with, or none.
pub(super) fn install_waiting(
    engine: &Path,
    expected_hash: Option<&str>,
    held: impl FnOnce() -> io::Result<Option<Swap>>,
) -> io::Result<Placed> {
    let dir = engine.join(WAITING_DIR);
    let waiting = dir.join(COMMAND);
    inspect_dir(engine)?;
    inspect_dir(&dir)?;
    inspect_regular_file(&waiting, "cannot read waiting update")?;
    let source = open_executable(&waiting)?;
    let (command, staged, actual_hash) = stage_install(engine, source)?;
    verify_waiting_hash(&waiting, expected_hash, &actual_hash)?;
    let replaces = inspect_regular_or_absent(&command, "cannot inspect installed command")?;
    // Probe with our own temporary file: a read-only waiting folder must block installation.
    inspect_dir(&dir)?;
    drop(create_exclusive(&waiting, 0o600)?);
    let mut swap = held()?;
    if swap.is_some() && !replaces {
        return Err(io::Error::other(
            "cannot swap without an installed command to restore",
        ));
    }
    let placed = commit(engine, staged, &command, replaces, swap.as_mut())?;
    if matches!(placed, Placed::Installed) {
        clear_waiting(&dir)?;
    }
    Ok(placed)
}

/// Swaps the waiting release with the engine that `swap` found serving as `run`, by the rule of
/// [`install_waiting`], if nothing is in flight there. `None` when something is: then nothing was
/// changed. The waiting file gets its second name beside the installed command before the engine
/// is told to stop, so that nothing is copied while no engine serves.
pub(super) fn install_if_idle(
    engine: &Path,
    swap: &mut Swap,
    run: Run,
) -> io::Result<Option<Placed>> {
    let dir = engine.join(WAITING_DIR);
    let (command, waiting) = (engine.join(BIN_DIR).join(COMMAND), dir.join(COMMAND));
    let (staged, ()) = exclusive(&command, |path| std::fs::hard_link(&waiting, path))?;
    if !swap.stop_if_idle(run)? {
        return Ok(None);
    }
    let placed = commit(engine, staged, &command, true, Some(swap))?;
    if matches!(placed, Placed::Installed) {
        clear_waiting(&dir)?;
    }
    Ok(Some(placed))
}

/// Whether a command is installed in the engine home. A symlink at `bin` or at the command is
/// refused.
pub(super) fn has_command(engine: &Path) -> io::Result<bool> {
    let bin = engine.join(BIN_DIR);
    let what = "cannot inspect installed command";
    Ok(inspect_dir(&bin)? && inspect_regular_or_absent(&bin.join(COMMAND), what)?)
}

/// Whether the installed command holds the bytes that hash to `hash`.
pub(super) fn is_installed(engine: &Path, hash: &str) -> io::Result<bool> {
    let command = engine.join(BIN_DIR).join(COMMAND);
    Ok(hash_file(&command, "cannot inspect installed command")? == hash)
}

/// A release that this process left in the waiting slot ([`stage_waiting`]), or found and took over
/// there ([`keep_waiting`]). Its command is open, and locked for as long as this is kept.
pub(super) struct Waiting {
    command: PathBuf,
    _locked: File,
    written: Metadata,
    pub(super) hash: String,
}

impl Waiting {
    /// Whether the slot still holds the very file that was written, with nothing written to it
    /// since: not once `--now` installed it or another offer took its place.
    pub(super) fn still_waits(&self) -> io::Result<bool> {
        let of = |meta: &Metadata| {
            let written = (meta.mtime(), meta.mtime_nsec());
            (meta.dev(), meta.ino(), meta.len(), written)
        };
        match std::fs::symlink_metadata(&self.command) {
            Ok(found) => Ok(of(&found) == of(&self.written)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(at(&self.command, "cannot inspect waiting update", error)),
        }
    }
}

/// Whether a process keeps the command that waits in `dir` ([`Waiting`]): an offer waits with it.
pub(super) fn is_kept(dir: &Path) -> io::Result<bool> {
    let command = dir.join(COMMAND);
    let what = "cannot inspect waiting update";
    match open_executable(&command)?.try_lock_shared() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(at(&command, what, error)),
    }
}

/// Takes over the release that waits in `dir`, with which no offer waits: from now on this process
/// keeps it. It gets the mode of an installed command, which [`install_if_idle`] makes it.
pub(super) fn keep_waiting(dir: &Path) -> io::Result<Waiting> {
    const WHAT: &str = "cannot keep waiting update";
    let command = dir.join(COMMAND);
    let locked = open_executable(&command)?;
    let written = locked
        .lock()
        .and_then(|()| set_permission_bits(&locked, 0o755))
        .and_then(|()| locked.metadata())
        .map_err(|error| at(&command, WHAT, error))?;
    let hash = hash_file(&command, WHAT)?;
    Ok(Waiting {
        command,
        _locked: locked,
        written,
        hash,
    })
}

/// Keeps `source` waiting in `$HOME/.oneiron/update-waiting` (user-only) as a copy with `mode`,
/// paired with the metadata produced from its exact byte hash. Both files are staged exclusively
/// and validated before any existing waiting file is touched, so any staging or target error
/// keeps the previously waiting release intact. The copy is locked before it can be seen there.
pub(super) fn stage_waiting(
    engine: &Path,
    source: impl Read,
    mode: u32,
    build_metadata: impl FnOnce(&str) -> String,
) -> io::Result<Waiting> {
    let dir = engine.join(WAITING_DIR);
    make_dirs(engine, &dir)?;
    let (command, label) = (dir.join(COMMAND), dir.join(WAITING_VERSION));
    inspect_regular_or_absent(&command, "cannot inspect waiting update")?;
    inspect_regular_or_absent(&label, "cannot inspect waiting update version")?;
    let (staged_command, hash) = stage_hashed(&command, mode, source)?;
    let metadata_text = build_metadata(&hash);
    let (staged_label, _) = stage_hashed(&label, 0o600, metadata_text.as_bytes())?;
    let locked = open_executable(&staged_command.path)?;
    let written = locked.lock().and_then(|()| locked.metadata());
    let written = written.map_err(|error| at(&staged_command.path, "cannot stage", error))?;
    remove_present(&command)?;
    staged_label.rename_to(&label)?;
    staged_command.rename_to(&command)?;
    Ok(Waiting {
        command,
        _locked: locked,
        written,
        hash,
    })
}

/// Hashes a regular file at `path` with BLAKE3 without executing it; `what` begins the error.
pub(super) fn hash_file(path: &Path, what: &str) -> io::Result<String> {
    let mut file = open_executable(path)?;
    let mut hasher = FileHasher::new();
    io::copy(&mut file, &mut hasher).map_err(|error| at(path, what, error))?;
    Ok(core_base::hex::encode(&hasher.finish()))
}

/// Clears the waiting update without traversing a symlink at `dir`. Its copy goes first: a
/// version left alone by a failure reads as no update waiting.
pub(super) fn clear_waiting(dir: &Path) -> io::Result<()> {
    if !inspect_dir(dir)? {
        return Ok(());
    }
    remove_present(&dir.join(COMMAND))?;
    remove_present(&dir.join(WAITING_VERSION))
}

/// Checks `dir` with `symlink_metadata`: `Ok(true)` when it is a real directory, `Ok(false)` when
/// absent, and `Err` when it is a symlink, a non-directory, or cannot be inspected.
pub(super) fn inspect_dir(dir: &Path) -> io::Result<bool> {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing symlink directory {}", dir.display()),
        )),
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a directory {}", dir.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(at(dir, "cannot inspect directory", error)),
    }
}

/// Checks `path` with `symlink_metadata`: `Ok(true)` when it is a regular file, `Ok(false)` when
/// absent, and `Err` when it is a symlink, a directory, another non-regular file, or unreadable.
pub(super) fn inspect_regular_or_absent(path: &Path, what: &str) -> io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing symlink file {}", path.display()),
        )),
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a regular file {}", path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(at(path, what, error)),
    }
}

pub(super) fn inspect_regular_file(path: &Path, what: &str) -> io::Result<()> {
    if inspect_regular_or_absent(path, what)? {
        return Ok(());
    }
    Err(at(
        path,
        what,
        io::Error::new(io::ErrorKind::NotFound, "no such file"),
    ))
}

pub(super) fn open_executable(path: &Path) -> io::Result<File> {
    let file = File::open(path).map_err(|error| at(path, "cannot read executable", error))?;
    let meta = file
        .metadata()
        .map_err(|error| at(path, "cannot inspect executable", error))?;
    if meta.is_dir() {
        return Err(at(
            path,
            "cannot read executable",
            io::Error::new(io::ErrorKind::IsADirectory, "is a directory"),
        ));
    }
    if !meta.is_file() {
        return Err(at(
            path,
            "cannot read executable",
            io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"),
        ));
    }
    Ok(file)
}

#[cfg(unix)]
pub(super) fn ensure_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    if !inspect_dir(dir)? {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        builder.mode(0o700);
        builder
            .create(dir)
            .map_err(|error| at(dir, "cannot create engine home", error))?;
        inspect_dir(dir)?;
        let permissions = std::fs::Permissions::from_mode(0o700);
        return std::fs::set_permissions(dir, permissions)
            .map_err(|error| at(dir, "cannot set engine home mode", error));
    }
    let mode = std::fs::symlink_metadata(dir)
        .map_err(|error| at(dir, "cannot inspect directory", error))?
        .permissions()
        .mode()
        & 0o777;
    if mode & 0o077 != 0 {
        let permissions = std::fs::Permissions::from_mode(mode & 0o700);
        std::fs::set_permissions(dir, permissions)
            .map_err(|error| at(dir, "cannot set engine home mode", error))?;
    }
    Ok(())
}

#[cfg(not(unix))]
pub(super) fn ensure_dir(dir: &Path) -> io::Result<()> {
    if !inspect_dir(dir)? {
        std::fs::create_dir_all(dir)
            .map_err(|error| at(dir, "cannot create engine home", error))?;
        inspect_dir(dir)?;
    }
    Ok(())
}

pub(super) fn at(path: &Path, what: &str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{what} {}: {error}", path.display()))
}

fn verify_waiting_hash(
    waiting: &Path,
    expected_hash: Option<&str>,
    actual_hash: &str,
) -> io::Result<()> {
    if let Some(expected) = expected_hash
        && actual_hash != expected
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "waiting update bytes at {} do not match waiting metadata",
                waiting.display()
            ),
        ));
    }
    Ok(())
}

/// Stages `source` beside `$HOME/.oneiron/bin/oneiron`, leaving the current command untouched
/// until the caller commits the rename.
fn stage_install(engine: &Path, source: impl Read) -> io::Result<(PathBuf, Staged, String)> {
    let bin = engine.join(BIN_DIR);
    make_dirs(engine, &bin)?;
    let command = bin.join(COMMAND);
    let (staged, hash) = stage_hashed(&command, 0o755, source)?;
    Ok((command, staged, hash))
}

/// Renames `staged` over `command`. Where that `replaces` a command, the old one is kept until
/// the new one has answered its first run, and is put back when it does not.
fn commit(
    engine: &Path,
    staged: Staged,
    command: &Path,
    replaces: bool,
    mut swap: Option<&mut Swap>,
) -> io::Result<Placed> {
    if !replaces {
        staged.rename_to(command)?;
        return Ok(Placed::Installed);
    }
    let kept = Previous::keep(command, engine.join(PREVIOUS));
    let previous = match kept.and_then(|kept| staged.rename_to(command).map(|()| kept)) {
        Ok(previous) => previous,
        Err(error) => {
            // The old command never left its place: an engine that stopped already serves again.
            if let Some(swap) = swap {
                swap.start(command).map_err(|down| {
                    io::Error::other(format!("{error}; the engine could not serve again: {down}"))
                })?;
            }
            return Err(error);
        }
    };
    match first_run::ask(command, swap.as_deref_mut()) {
        Ok(answered) => previous.retire(answered).map(|()| Placed::Installed),
        Err(why) => {
            match previous.restore() {
                Ok(()) => {
                    if let Some(swap) = swap {
                        swap.start(command).map_err(|error| io::Error::other(format!(
                        "{why}; the previous command was restored but could not serve: {error}"
                    )))?;
                    }
                    Ok(Placed::RolledBack(why))
                }
                Err(error) => Err(io::Error::new(error.kind(), format!("{why}; {error}"))),
            }
        }
    }
}

/// The command a release replaces, kept as [`PREVIOUS`]. It is given up only for a release that
/// has [`first_run::Answered`].
struct Previous<'a> {
    command: &'a Path,
    kept: PathBuf,
}

impl<'a> Previous<'a> {
    /// A second name for the installed file, so that the command is absent at no moment. One that
    /// an interrupted update left is the last command that answered: it stays the one to restore.
    fn keep(command: &'a Path, kept: PathBuf) -> io::Result<Self> {
        if !inspect_regular_or_absent(&kept, "cannot inspect previous command")? {
            std::fs::hard_link(command, &kept)
                .map_err(|error| at(&kept, "cannot keep previous command", error))?;
        }
        Ok(Self { command, kept })
    }

    fn retire(self, _: first_run::Answered) -> io::Result<()> {
        remove_present(&self.kept)
    }

    /// Puts the kept command back in one rename and checks that its bytes are the ones in place.
    fn restore(self) -> io::Result<()> {
        const WHAT: &str = "cannot restore previous command";
        let kept = hash_file(&self.kept, WHAT)?;
        std::fs::rename(&self.kept, self.command).map_err(|error| at(self.command, WHAT, error))?;
        if hash_file(self.command, WHAT)? != kept {
            let other = io::Error::other("other bytes are in its place");
            return Err(at(self.command, WHAT, other));
        }
        Ok(())
    }
}

fn make_dirs(engine: &Path, dir: &Path) -> io::Result<()> {
    ensure_dir(engine)?;
    ensure_dir(dir)
}

/// A file created exclusively beside the file it is to replace. Dropped before it is renamed into
/// place, it is removed; after the rename succeeds, cleanup is disarmed.
struct Staged {
    path: PathBuf,
    armed: bool,
}

impl Staged {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn rename_to(mut self, dest: &Path) -> io::Result<()> {
        std::fs::rename(&self.path, dest).map_err(|error| at(dest, "cannot replace", error))?;
        self.armed = false;
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

struct HashingWriter<'a, W> {
    inner: &'a mut W,
    hasher: FileHasher,
}

impl<W: Write> Write for HashingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.hasher.update(&buf[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// A whole copy of `source` with `mode`, synced to disk, in a brand-new exclusive file beside
/// `dest`, returning the staged guard and its BLAKE3 hex hash. Nothing is left behind when it
/// fails, and no pre-existing path is unlinked.
fn stage_hashed(dest: &Path, mode: u32, mut source: impl Read) -> io::Result<(Staged, String)> {
    let (staged, mut file) = create_exclusive(dest, mode)?;
    let hash = write_staged(&mut file, mode, &mut source)
        .map_err(|error| at(&staged.path, "cannot stage", error))?;
    Ok((staged, hash))
}

fn create_exclusive(dest: &Path, mode: u32) -> io::Result<(Staged, File)> {
    exclusive(dest, |path| open_new(path, mode))
}

/// What `make` makes at a name beside `dest` that nothing had: `make` fails on one that exists.
fn exclusive<T>(dest: &Path, make: impl Fn(&Path) -> io::Result<T>) -> io::Result<(Staged, T)> {
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let pid = std::process::id();
    for _ in 0..STAGE_ATTEMPTS {
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = random_nonce()?;
        let path = dest.with_file_name(format!(".{name}.staged-{pid}-{seq}-{nonce:016x}"));
        match make(&path) {
            Ok(made) => return Ok((Staged::new(path), made)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(at(&path, "cannot stage", error)),
        }
    }
    Err(at(
        dest,
        "cannot stage",
        io::Error::new(io::ErrorKind::AlreadyExists, "no free staging name"),
    ))
}

fn open_new(path: &Path, mode: u32) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    options.open(path)
}

fn random_nonce() -> io::Result<u64> {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(u64::from_le_bytes(bytes))
}

fn write_staged(file: &mut File, mode: u32, source: &mut impl Read) -> io::Result<String> {
    let mut tee = HashingWriter {
        inner: file,
        hasher: FileHasher::new(),
    };
    io::copy(source, &mut tee)?;
    let hash = core_base::hex::encode(&tee.hasher.finish());
    set_permission_bits(file, mode)?;
    file.sync_all()?;
    Ok(hash)
}

fn remove_present(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(at(path, "cannot remove", error))
        }
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn set_permission_bits(file: &File, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    file.set_permissions(std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_permission_bits(_file: &File, _mode: u32) -> io::Result<()> {
    Ok(())
}
