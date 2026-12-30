//! The box's side of a retirement (`gpu.box.retire`): it copies a lane into the box's own archive,
//! reads both sides back, and removes exactly the files the pack permits. The vault decides; this
//! file only touches the disk, and asks the vault again before each effect.
//!
//! In the archive a request has one folder for each box. `objects/` holds each content once, under
//! its hash, and an object that reads right is never written over: it may be the only copy left.
//! `<order>.files` lists what one order copied, and `<permit>.done` is the decision to remove.
//!
//! A removal is ONE decision for the whole set. Each file is first moved, inside its own mount,
//! into a folder named after the permit, where nobody looks for it but where it keeps its own path,
//! and is read again there. Only when all of them read as the archive does, nothing else of the
//! lane is left and the vault still gives the permit is the decision written, and only then is a
//! file removed. A try that ended before the decision moves every file back; one that ended after
//! it is finished by the next try, with the same receipt.
//!
//! A file that some process has open to write to is in use, however old it is: a lane that has one
//! is neither copied nor removed, and of a service's logs that one stays. The last such look comes
//! when the files have no name in the lane any more, so nobody can open one after it. Where the
//! system can not say who has a file open, nothing is removed.
//!
//! Every mount is held open from the first look at it, and all that lies there is reached from that
//! folder, name by name and over no link. So a link that lingering work puts in the way leads
//! nowhere, and a copy for an archive that went away never lands in the folder it was mounted over.

use core_base::Id;
use core_base::fingerprint::FileHasher;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::store::BlobHash;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::retire::{
    FileName, FileSet, Files, Mapped, Order, Permit, Proof, Receipt, Said, Word, Work, why,
};
use rustix::fs::{
    AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags, Stat, fstat, linkat, mkdirat, openat,
    renameat, renameat_with, statat, unlinkat,
};
use rustix::io::Errno;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

/// What lies at a mount now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mounted {
    pub volume: Id,
    pub folder: PathBuf,
}

/// What the box can tell of itself. This file remembers none of it: it asks at every check.
pub trait Site {
    /// What is mounted there, as the system says now. `None`: nothing is, or it can not be told.
    fn mounted(&mut self, mount: Id) -> Option<Mounted>;
    /// The box's membership and boot.
    fn generation(&mut self) -> Option<Generation>;
    /// What `gpu.box.retire.work` gives this box now. `None`: the vault can not be asked.
    fn work(&mut self) -> Option<Vec<Work>>;
    fn now(&mut self) -> Moment;
}

/// Why a step stops, and the change the next regular request has to wait for.
struct Held {
    why: Name,
    warm: Option<Moment>,
}

type Kept<T> = Result<T, Held>;

fn held<T>(why: Name) -> Kept<T> {
    Err(Held { why, warm: None })
}

/// A disk that does not answer as asked says nothing about the files on it.
impl From<io::Error> for Held {
    fn from(_: io::Error) -> Held {
        Held {
            why: why::UNREADABLE,
            warm: None,
        }
    }
}

impl From<Errno> for Held {
    fn from(error: Errno) -> Held {
        io::Error::from(error).into()
    }
}

/// What tells one state of a file from another without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Version {
    disk: u64,
    file: u64,
    mode: u32,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Version {
    fn of(stat: &Stat) -> Version {
        Version {
            disk: stat.st_dev as u64,
            file: stat.st_ino as u64,
            mode: stat.st_mode as u32,
            len: stat.st_size as u64,
            modified: (stat.st_mtime as i64, stat.st_mtime_nsec as i64),
            changed: (stat.st_ctime as i64, stat.st_ctime_nsec as i64),
        }
    }

    /// Moving a file inside its disk gives it a new change time and leaves all else.
    fn is_moved(&self, from: &Version) -> bool {
        Version {
            changed: from.changed,
            ..*self
        } == *from
    }

    /// The later of the two times, so an old date put on a new file does not make it cold.
    fn last_change(&self) -> Moment {
        let (seconds, nanos) = self.modified.max(self.changed);
        let millis = seconds.saturating_mul(1_000) + (nanos + 999_999) / 1_000_000;
        Moment(u64::try_from(millis).unwrap_or(0))
    }
}

/// Files by their mount and their path in it.
type Listing = BTreeMap<FileName, Version>;

fn path_of(name: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(name))
}

/// One file as an order archived it. Its mode and its date are kept for whoever brings it back.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct Archived {
    len: u64,
    content: BlobHash,
    mode: u32,
    modified: (i64, i64),
}

type Manifest = BTreeMap<FileName, Archived>;

fn set_of(manifest: &Manifest) -> FileSet {
    let contents = manifest.iter();
    FileSet::of(
        &contents
            .map(|(name, file)| (name.clone(), (file.len, file.content)))
            .collect(),
    )
}

/// An open folder. What lies in it is reached from here and never over a link.
struct Folder {
    open: File,
    disk: u64,
    file: u64,
}

/// Two handles on one folder are the same.
impl PartialEq for Folder {
    fn eq(&self, other: &Folder) -> bool {
        (self.disk, self.file) == (other.disk, other.file)
    }
}

/// How the way goes from a folder to the one of that name in it.
type Step = fn(&Folder, &OsStr) -> io::Result<Folder>;

/// A name in an open folder. Something may have it, or nothing.
type Spot<'a> = (Folder, &'a OsStr);

impl Folder {
    fn open(from: impl AsFd, path: &OsStr) -> io::Result<Folder> {
        let how = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let open = File::from(openat(from, path, how, Mode::empty())?);
        let Version { disk, file, .. } = Version::of(&fstat(&open)?);
        Ok(Folder { open, disk, file })
    }

    /// The folder there. Another disk is not entered.
    fn enter(&self, name: &OsStr) -> io::Result<Folder> {
        let there = Folder::open(&self.open, name)?;
        if there.disk != self.disk {
            return Err(io::Error::other("another disk"));
        }
        Ok(there)
    }

    /// The folder there, made to stay after a crash where nothing is.
    fn make(&self, name: &OsStr) -> io::Result<Folder> {
        match mkdirat(&self.open, name, Mode::RWXU) {
            Ok(()) => self.sync()?,
            Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
        self.enter(name)
    }

    fn sync(&self) -> io::Result<()> {
        self.open.sync_all()
    }

    fn walk(&self, path: &Path, step: Step) -> io::Result<Folder> {
        let open = self.open.try_clone()?;
        let mut at = Folder { open, ..*self };
        for part in path.components() {
            let Component::Normal(name) = part else {
                return Err(ErrorKind::InvalidInput.into());
            };
            at = step(&at, name)?;
        }
        Ok(at)
    }

    /// The last name of a path, in the folder that the way before it leads to.
    fn spot<'a>(&self, path: &'a Path, step: Step) -> io::Result<Spot<'a>> {
        let (Some(way), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(ErrorKind::InvalidInput.into());
        };
        Ok((self.walk(way, step)?, name))
    }

    /// The file of that name as it is now. What is no plain file is not guessed at.
    fn look(&self, name: &OsStr) -> Kept<Option<Version>> {
        let stat = match statat(&self.open, name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => return Ok(None),
            stat => stat?,
        };
        if FileType::from_raw_mode(stat.st_mode as _) != FileType::RegularFile {
            return held(why::UNREADABLE);
        }
        Ok(Some(Version::of(&stat)))
    }

    /// Opens a file to read, while it is that version of it.
    fn file(&self, name: &OsStr, version: &Version) -> Kept<File> {
        let how = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        if self.look(name)? == Some(*version) {
            let file = File::from(openat(&self.open, name, how, Mode::empty())?);
            if Version::of(&fstat(&file)?) == *version {
                return Ok(file);
            }
        }
        held(why::CHANGED)
    }

    /// Reads a file whole. It has to be that version of it, and still be it at the end. One that
    /// grows as fast as it is read ends here too.
    fn read(
        &self,
        name: &OsStr,
        version: &Version,
        mut to: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Kept<BlobHash> {
        let file = self.file(name, version)?;
        let mut file = file.take(version.len.saturating_add(1));
        let (mut hasher, mut len) = (FileHasher::new(), 0);
        let mut piece = vec![0; 1 << 20];
        loop {
            match file.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => {
                    hasher.update(&piece[..n]);
                    to(&piece[..n])?;
                    len += n as u64;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        if len != version.len || self.look(name)? != Some(*version) {
            return held(why::CHANGED);
        }
        Ok(BlobHash(hasher.finish()))
    }

    /// Opens a file to write to, made for this user alone where nothing is.
    fn to_write(&self, name: &str, how: OFlags) -> io::Result<File> {
        let how = how | OFlags::WRONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let file = openat(&self.open, name, how, Mode::RUSR | Mode::WUSR)?;
        Ok(File::from(file))
    }

    /// Removes a file, if it is still there.
    fn remove(&self, name: &OsStr) -> io::Result<()> {
        match unlinkat(&self.open, name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Removes the folders at these paths, the last one first. One that is not empty stays.
    fn remove_empty(&self, folders: impl DoubleEndedIterator<Item = PathBuf>) {
        for path in folders.rev() {
            if let Ok((above, name)) = self.spot(&path, Folder::enter) {
                unlinkat(&above.open, name, AtFlags::REMOVEDIR).ok();
            }
        }
    }
}

/// Moves a file inside its disk, over nothing: where something stands, it and the file stay.
fn move_file((from, old): &Spot, (to, new): &Spot) -> io::Result<()> {
    match renameat_with(&from.open, *old, &to.open, *new, RenameFlags::NOREPLACE) {
        // This disk does not know how. A link too is made only where nothing stands.
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            linkat(&from.open, *old, &to.open, *new, AtFlags::empty())?;
            to.sync()?;
            from.remove(old)
        }
        moved => Ok(moved?),
    }
}

/// Whether one file has both names.
fn is_one_file((one, name): &Spot, (other, new): &Spot) -> bool {
    let [here, there] = [one.look(name), other.look(new)].map(|seen| seen.ok().flatten());
    here.is_some() && here == there
}

/// Every file below a folder but what lies in `but`, and the folders, each after the one it lies
/// in. A link, a device, another disk or anything else that is neither a file nor a folder is not
/// guessed at.
fn list(mount: Id, folder: &Folder, but: Option<&Path>) -> Kept<(Listing, Vec<PathBuf>)> {
    let (mut files, mut folders) = (Listing::new(), Vec::new());
    let mut left = vec![PathBuf::new()];
    while let Some(path) = left.pop() {
        let dir = folder.walk(&path, Folder::enter)?;
        for entry in Dir::read_from(&dir.open)? {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            let at = path.join(name);
            if name == "." || name == ".." || but == Some(at.as_path()) {
                continue;
            }
            let stat = statat(&dir.open, name, AtFlags::SYMLINK_NOFOLLOW)?;
            let version = Version::of(&stat);
            match FileType::from_raw_mode(stat.st_mode as _) {
                // Folders alone tell a disk: on a layered one a file names the layer it lies on.
                FileType::Directory if version.disk == folder.disk => left.push(at),
                FileType::RegularFile => {
                    files.insert((mount, at.into_os_string().into_vec()), version);
                }
                _ => return held(why::UNREADABLE),
            }
        }
        folders.push(path);
    }
    Ok((files, folders))
}

/// Why a file may not go, old as it is: some process has it open to write to it, or nobody can
/// tell. The system gives a read lease only on a file that nobody has open so; this one is given
/// back at once. Whoever opens the file in between waits for that, and the signal it sends here
/// does nothing.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)] // numbers to a descriptor that stays open here: no pointer goes either way
fn in_use(file: &File) -> Option<Name> {
    use std::os::fd::AsRawFd;
    // `F_SETSIG`, which the `libc` crate names for few systems.
    const SET_SIGNAL: libc::c_int = 10;
    let ask = |what, value| {
        // SAFETY: `file` is open, and each of these calls takes one number.
        unsafe { libc::fcntl(file.as_raw_fd(), what, value as libc::c_int) == 0 }
    };
    // Nothing happens at `SIGURG` unless a program asks for it.
    if ask(SET_SIGNAL, libc::SIGURG) && ask(libc::F_SETLEASE, libc::F_RDLCK) {
        ask(libc::F_SETLEASE, libc::F_UNLCK);
        return None;
    }
    Some(match io::Error::last_os_error().kind() {
        ErrorKind::WouldBlock => why::LEASED,
        _ => why::WORK_UNKNOWN,
    })
}

/// Only the descriptor opened for this probe is exempt. A second open in this
/// process matters just as much as a matching vnode in another process.
#[cfg(any(target_os = "macos", test))]
fn vnode_in_use_by_other(
    target_dev: u64,
    target_ino: u64,
    probe: (i32, i32),
    observed_vnodes: impl IntoIterator<Item = (i32, i32, u64, u64)>,
) -> Option<Name> {
    observed_vnodes
        .into_iter()
        .any(|(pid, fd, dev, ino)| (pid, fd) != probe && (dev, ino) == (target_dev, target_ino))
        .then_some(why::LEASED)
}

#[cfg(target_os = "macos")]
fn in_use(file: &File) -> Option<Name> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    let (Ok(target), Some(pids)) = (file.metadata(), libproc::pids()) else {
        return Some(why::WORK_UNKNOWN);
    };
    let probe = (std::process::id() as i32, file.as_raw_fd());
    // A positive match is decisive even if a different process denied inspection.
    let mut incomplete = !pids.contains(&probe.0);
    for pid in pids.into_iter().filter(|&pid| pid != 0) {
        let Some(fds) = libproc::fds(pid) else {
            incomplete = true;
            continue;
        };
        let vnodes = fds.iter().filter_map(|fd| {
            if fd.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
                return None;
            }
            let Some((dev, ino)) = libproc::vnode(pid, fd.proc_fd) else {
                incomplete = true;
                return None;
            };
            Some((pid, fd.proc_fd, dev, ino))
        });
        if let Some(why) = vnode_in_use_by_other(target.dev(), target.ino(), probe, vnodes) {
            return Some(why);
        }
    }
    incomplete.then_some(why::WORK_UNKNOWN)
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod libproc {
    // Darwin sys/proc_info.h: libc exposes the vnode_info_path payload but
    // not its proc_fileinfo prefix or the selectors for these two calls.
    const PROC_ALL_PIDS: u32 = 1;
    const PROC_PIDFDVNODEPATHINFO: i32 = 2;

    #[repr(C)]
    struct ProcFileInfo {
        open_flags: u32,
        status: u32,
        offset: i64,
        kind: i32,
        guard_flags: u32,
    }

    #[repr(C)]
    struct VnodeFdInfoWithPath {
        file: ProcFileInfo,
        vnode: libc::vnode_info_path,
    }

    // Both list calls return byte counts. Leave room for growth since the size
    // query and never accept a full (possibly truncated) or partial record list.
    fn list<T: Copy>(empty: T, read: impl Fn(*mut libc::c_void, i32) -> i32) -> Option<Vec<T>> {
        let estimate = read(std::ptr::null_mut(), 0);
        if estimate <= 0 {
            return None;
        }
        let width = size_of::<T>() as i32;
        let size = estimate.checked_mul(2)?;
        if size % width != 0 {
            return None;
        }
        let mut records = vec![empty; (size / width) as usize];
        let used = read(records.as_mut_ptr().cast(), size);
        if used <= 0 || used >= size || used % width != 0 {
            return None;
        }
        records.truncate((used / width) as usize);
        Some(records)
    }

    pub(super) fn pids() -> Option<Vec<i32>> {
        // SAFETY: list supplies either a size query or space for size bytes of pids.
        list(0, |buf, size| unsafe {
            libc::proc_listpids(PROC_ALL_PIDS, 0, buf, size)
        })
    }

    pub(super) fn fds(pid: i32) -> Option<Vec<libc::proc_fdinfo>> {
        let empty = libc::proc_fdinfo {
            proc_fd: 0,
            proc_fdtype: 0,
        };
        // SAFETY: as above, with storage for proc_fdinfo records.
        list(empty, |buf, size| unsafe {
            libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, buf, size)
        })
    }

    pub(super) fn vnode(pid: i32, fd: i32) -> Option<(u64, u64)> {
        let size = size_of::<VnodeFdInfoWithPath>() as i32;
        // SAFETY: the record contains only integers and arrays. Give libproc its
        // entire size and use it only when the whole record was returned.
        let mut info: VnodeFdInfoWithPath = unsafe { std::mem::zeroed() };
        let read = unsafe {
            libc::proc_pidfdinfo(
                pid,
                fd,
                PROC_PIDFDVNODEPATHINFO,
                (&raw mut info).cast(),
                size,
            )
        };
        if read != size {
            return None;
        }
        let stat = info.vnode.vip_vi.vi_stat;
        Some((stat.vst_dev as libc::dev_t as u64, stat.vst_ino))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn in_use(_: &File) -> Option<Name> {
    Some(why::WORK_UNKNOWN)
}

/// A mount of an order, held open.
#[derive(PartialEq)]
struct Mount {
    at: Mapped,
    path: PathBuf,
    folder: Folder,
}

impl Mount {
    /// It opens when exactly the mapped volume lies there now.
    fn open(site: &mut impl Site, at: &Mapped) -> Kept<Mount> {
        let path = match site.mounted(at.mount) {
            Some(there) if there.volume == at.volume => fs::canonicalize(there.folder)?,
            Some(_) => return held(why::CHANGED),
            None => return held(why::MOUNT_MISSING),
        };
        let folder = Folder::open(CWD, path.as_os_str())?;
        let at = at.clone();
        Ok(Mount { at, path, folder })
    }
}

/// The mounts of an order, each checked to be the volume the order names.
#[derive(PartialEq)]
struct Places {
    sources: Vec<Mount>,
    archive: Mount,
}

impl Places {
    fn of(site: &mut impl Site, order: &Order) -> Kept<Places> {
        let mut sources: Vec<Mount> = Vec::new();
        for source in &order.sources {
            sources.push(Mount::open(site, source)?);
        }
        let archive = Mount::open(site, &order.archive)?;
        // A folder inside another would be read twice, or the archive be removed with the lane.
        let all: Vec<&Mount> = sources.iter().chain([&archive]).collect();
        for (n, one) in all.iter().enumerate() {
            let mut others = all[..n].iter().chain(&all[n + 1..]);
            if others.any(|other| one.path.starts_with(&other.path) || one.folder == other.folder) {
                return held(why::MOUNT_UNKNOWN);
            }
        }
        Ok(Places { sources, archive })
    }

    /// The same volumes lie where they lay, and what is held open is what lies there.
    fn there(&self, site: &mut impl Site, order: &Order) -> Kept<()> {
        if Places::of(site, order)? == *self {
            return Ok(());
        }
        held(why::CHANGED)
    }

    /// Asked before every effect: the volumes are there, the box is the one that was asked, and the
    /// vault still gives it exactly this work.
    fn still(&self, site: &mut impl Site, work: &Work) -> Kept<()> {
        let order = order_of(work);
        self.there(site, order)?;
        if site.generation() != Some(order.generation) {
            return held(why::CHANGED);
        }
        match site.work() {
            Some(given) if given.contains(work) && site.now() < order.until => Ok(()),
            _ => held(why::WITHDRAWN),
        }
    }

    fn root(&self, mount: Id) -> Kept<&Folder> {
        let mut sources = self.sources.iter();
        match sources.find(|source| source.at.mount == mount) {
            Some(source) => Ok(&source.folder),
            None => held(why::PARTIAL),
        }
    }

    fn spot<'a>(&self, (mount, name): &'a FileName, step: Step) -> Kept<Spot<'a>> {
        Ok(self.root(*mount)?.spot(path_of(name), step)?)
    }

    /// Why a listed file may not go now.
    fn busy(&self, name: &FileName, version: &Version) -> Option<Name> {
        let spot = self.spot(name, Folder::enter);
        match spot.and_then(|(dir, last)| dir.file(last, version)) {
            Ok(file) => in_use(&file),
            Err(held) => Some(held.why),
        }
    }

    /// The files of the order's scope as they are now, but for those a permit moved to `aside`, and
    /// the change the next regular request waits for.
    fn list(&self, files: Files, aside: Option<&Path>) -> Kept<(Listing, Option<Moment>)> {
        let mut all = Listing::new();
        for source in &self.sources {
            all.append(&mut list(source.at.mount, &source.folder, aside)?.0);
        }
        let cold = match files {
            Files::All => Moment(u64::MAX),
            Files::AllUnchangedSince(cold) | Files::UnchangedSince(cold) => cold,
        };
        let changes = all.values().map(Version::last_change);
        let fresh: Vec<Moment> = changes.filter(|at| *at > cold).collect();
        if let Files::UnchangedSince(_) = files {
            // A service keeps a log it still has open, however long it was silent.
            all.retain(|name, version| {
                version.last_change() <= cold && self.busy(name, version).is_none()
            });
            return Ok((all, fresh.into_iter().min()));
        }
        if let Some(newest) = fresh.into_iter().max() {
            return Err(Held {
                why: why::WARM,
                warm: Some(newest),
            });
        }
        let mut each = all.iter();
        match each.find_map(|(name, version)| self.busy(name, version)) {
            Some(why) => held(why),
            None => Ok((all, None)),
        }
    }

    /// Moves the listed files to `aside`, and gives them as they lie there.
    fn move_aside(&self, listed: &Listing, aside: &Path) -> Kept<Listing> {
        let mut touched = BTreeSet::new();
        for name in listed.keys() {
            let new = name_in(aside, name);
            let from = self.spot(name, Folder::enter)?;
            move_file(&from, &self.spot(&new, Folder::make)?)?;
            for (mount, name) in [name, &new] {
                touched.insert((*mount, folder_of(path_of(name))));
            }
        }
        // Every move is safe on the disk before anything is decided over it.
        for (mount, folder) in &touched {
            self.root(*mount)?.walk(folder, Folder::enter)?.sync()?;
        }
        // Only now: a file with two names in the lane was changed by the move of each.
        let mut moved = Listing::new();
        for (name, version) in listed {
            let new = name_in(aside, name);
            let (dir, last) = self.spot(&new, Folder::enter)?;
            let now = dir.look(last)?.filter(|now| now.is_moved(version));
            let Some(now) = now else {
                return held(why::CHANGED);
            };
            moved.insert(new, now);
        }
        Ok(moved)
    }
}

/// The folder of one request and one box in the archive. Held open, it is this process's alone.
struct Shelf {
    folder: Folder,
    objects: Folder,
    _alone: File,
}

/// Where a file of the archive is written before it has its name.
const PART: &str = "part";

/// What an order copied, and the decision to remove it.
fn files_of(order: Id) -> String {
    format!("{}.files", order.to_hex())
}
fn done_of(permit: Id) -> String {
    format!("{}.done", permit.to_hex())
}

impl Shelf {
    /// `None`: another process of this box works on the same request now.
    fn open(archive: &Folder, order: &Order) -> Kept<Option<Shelf>> {
        // A try that fell may have made these folders and not have seen them safe on the disk.
        let step: Step = |above, name| {
            let folder = above.make(name)?;
            above.sync()?;
            Ok(folder)
        };
        let [request, machine] = [order.request, order.machine].map(|id| id.to_hex());
        let way = Path::new("retired").join(request).join(machine);
        let folder = archive.walk(&way, step)?;
        let objects = step(&folder, OsStr::new("objects"))?;
        let alone = folder.to_write("lock", OFlags::empty())?;
        match alone.try_lock() {
            Ok(()) => Ok(Some(Shelf {
                folder,
                objects,
                _alone: alone,
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    /// What an earlier try left there is no copy yet.
    fn part(&self) -> io::Result<File> {
        self.folder.remove(OsStr::new(PART))?;
        self.folder.to_write(PART, OFlags::EXCL)
    }

    /// A record that is there whole or not at all, also after a crash.
    fn write<T: Serialize>(&self, name: &str, value: &T) -> Kept<()> {
        let bytes = postcard::to_allocvec(value).map_err(|_| io::Error::other("no form"))?;
        let mut part = self.part()?;
        part.write_all(&bytes)?;
        part.sync_all()?;
        renameat(&self.folder.open, PART, &self.folder.open, name)?;
        Ok(self.folder.sync()?)
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Kept<Option<T>> {
        let name = OsStr::new(name);
        let Some(version) = self.folder.look(name)? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        self.folder.read(name, &version, |piece| {
            bytes.extend_from_slice(piece);
            Ok(())
        })?;
        match postcard::from_bytes(&bytes) {
            Ok(value) => Ok(Some(value)),
            Err(_) => held(why::PARTIAL),
        }
    }

    /// The archive really holds this content: it is read again.
    fn holds(&self, content: &BlobHash, len: u64) -> Kept<bool> {
        let name = content.to_hex();
        let name = OsStr::new(&name);
        match self.objects.look(name)? {
            Some(there) if there.len == len => {
                Ok(self.objects.read(name, &there, |_| Ok(()))? == *content)
            }
            _ => Ok(false),
        }
    }

    /// Copies one file, unless the archive holds it already.
    fn copy(&self, (from, name): &Spot, version: &Version) -> Kept<Archived> {
        let mut part = self.part()?;
        let content = from.read(name, version, |piece| part.write_all(piece))?;
        if !self.holds(&content, version.len)? {
            part.sync_all()?;
            let object = content.to_hex();
            renameat(&self.folder.open, PART, &self.objects.open, object)?;
        }
        Ok(Archived {
            len: version.len,
            content,
            mode: version.mode,
            modified: version.modified,
        })
    }

    /// The archive's own side: what its record lists, with every content read again.
    fn read_back(&self, order: Id) -> Kept<Manifest> {
        let Some(manifest) = self.read::<Manifest>(&files_of(order))? else {
            return held(why::PARTIAL);
        };
        let mut read = BTreeSet::new();
        for file in manifest.values() {
            if read.insert((file.content, file.len)) && !self.holds(&file.content, file.len)? {
                return held(why::PARTIAL);
            }
        }
        Ok(manifest)
    }
}

/// Where a permit's files lie until it is decided: in this folder of their own mount, each by its
/// path in the lane, so anybody can tell what it is, also without the archive.
fn aside_of(permit: Id) -> PathBuf {
    format!(".retire-{}", permit.to_hex()).into()
}

fn name_in(aside: &Path, (mount, name): &FileName) -> FileName {
    let name = aside.join(path_of(name));
    (*mount, name.into_os_string().into_vec())
}

fn folder_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(path).to_path_buf()
}

fn order_of(work: &Work) -> &Order {
    match work {
        Work::Archive(order) => order,
        Work::Remove(permit) | Work::Stop(permit) => permit.order(),
    }
}

/// One step of the box. The answer is the word to give to `gpu.box.retire.report`; `None`: there is
/// nothing true to say now (the disk that knows is away, or another try runs), so ask again later.
pub fn step(site: &mut impl Site, work: &Work) -> Option<Word> {
    let (said, warm) = match work {
        Work::Archive(order) => match archive(site, work) {
            Ok(None) => return None,
            Ok(Some((proof, warm))) => (Said::Archived(proof), warm),
            Err(Held { why, warm }) => {
                let step = order.id();
                (Said::Held { step, why }, warm)
            }
        },
        Work::Remove(permit) => remove(site, permit, Some(work))?,
        Work::Stop(permit) => remove(site, permit, None)?,
    };
    let order = order_of(work);
    Some(Word {
        request: order.request,
        machine: order.machine,
        said,
        warm,
    })
}

/// Copies what the order names and proves both sides. It removes nothing.
fn archive(site: &mut impl Site, work: &Work) -> Kept<Option<(Proof, Option<Moment>)>> {
    let order = order_of(work);
    let places = Places::of(site, order)?;
    places.still(site, work)?;
    let (listed, warm) = places.list(order.files, None)?;
    // Listing may have taken long, and opening the shelf already makes folders in the archive.
    places.still(site, work)?;
    let Some(shelf) = Shelf::open(&places.archive.folder, order)? else {
        return Ok(None);
    };
    let mut manifest = Manifest::new();
    for (name, version) in &listed {
        places.still(site, work)?;
        let from = places.spot(name, Folder::enter)?;
        manifest.insert(name.clone(), shelf.copy(&from, version)?);
    }
    places.still(site, work)?;
    shelf.objects.sync()?;
    shelf.write(&files_of(order.id()), &manifest)?;
    // Both sides again, each where it lies. Nothing of the source changed since it was copied.
    let archived = shelf.read_back(order.id())?;
    if places.list(order.files, None)?.0 != listed {
        return held(why::CHANGED);
    }
    places.still(site, work)?;
    let mut volumes: Vec<(Id, Id)> = Vec::new();
    for at in order.sources.iter().chain([&order.archive]) {
        match site.mounted(at.mount) {
            Some(there) => volumes.push((at.mount, there.volume)),
            None => return held(why::MOUNT_MISSING),
        }
    }
    let proof = Proof {
        order: order.id(),
        generation: order.generation,
        volumes,
        source: set_of(&manifest),
        archive: set_of(&archived),
        newest: listed.values().map(Version::last_change).max(),
    };
    Ok(Some((proof, warm)))
}

/// Ends a permit and says how. While a volume is away nobody can say what an earlier try left
/// there, nor what became of this one: that disk may hold every file still.
fn remove(
    site: &mut impl Site,
    permit: &Permit,
    go: Option<&Work>,
) -> Option<(Said, Option<Moment>)> {
    let places = Places::of(site, permit.order()).ok()?;
    places.there(site, permit.order()).ok()?;
    let shelf = Shelf::open(&places.archive.folder, permit.order()).ok()??;
    let ended = end(site, permit, go, &places, &shelf)?;
    places.there(site, permit.order()).ok()?;
    Some(ended)
}

/// Ends a permit with the removal the vault gives (`go`), or with everything where it was. A
/// removal that was decided before is finished in both cases: it was decided while the permit
/// stood.
fn end(
    site: &mut impl Site,
    permit: &Permit,
    go: Option<&Work>,
    places: &Places,
    shelf: &Shelf,
) -> Option<(Said, Option<Moment>)> {
    let (order, step) = (permit.order(), permit.id());
    let removed = |receipt| {
        let warm = places.list(order.files, None).map(|(_, warm)| warm);
        let warm = warm.unwrap_or_else(|held| held.warm);
        Some((Said::Removed(receipt), warm))
    };
    let stopped = |why| Some((Said::Held { step, why }, None));
    if let Some(receipt) = shelf.read::<Receipt>(&done_of(step)).ok()? {
        permit.settled(&receipt)?;
        resume(site, places, shelf, permit).ok()?;
        return removed(receipt);
    }
    if !back(places, step).ok()? {
        return stopped(why::CHANGED);
    }
    let Some(work) = go else {
        return stopped(why::WITHDRAWN);
    };
    match decide(site, work, permit, places, shelf) {
        Ok((receipt, manifest)) => {
            finish(places, &manifest, permit).ok()?;
            removed(receipt)
        }
        Err(Held { why, .. }) => {
            // The decision itself may have reached the disk although its write failed.
            if !matches!(shelf.read::<Receipt>(&done_of(step)), Ok(None)) {
                return None;
            }
            back(places, step).ok()?;
            stopped(why)
        }
    }
}

/// Checks everything again, moves the files aside and writes the decision. No file is removed here.
fn decide(
    site: &mut impl Site,
    work: &Work,
    permit: &Permit,
    places: &Places,
    shelf: &Shelf,
) -> Kept<(Receipt, Manifest)> {
    let (order, aside) = (permit.order(), aside_of(permit.id()));
    places.still(site, work)?;
    let manifest = shelf.read_back(order.id())?;
    if set_of(&manifest) != *permit.files() {
        return held(why::PARTIAL);
    }
    let (listed, _) = places.list(order.files, None)?;
    let as_archived = |(now, then): (&Version, &Archived)| {
        (now.len, now.mode, now.modified) == (then.len, then.mode, then.modified)
    };
    let mut pairs = listed.values().zip(manifest.values());
    if !listed.keys().eq(manifest.keys()) || !pairs.all(as_archived) {
        return held(why::CHANGED);
    }
    // Reading the archive may have taken hours.
    places.still(site, work)?;
    let moved = places.move_aside(&listed, &aside)?;
    // Nobody finds these files in the lane now. One that nobody has open to write to can not change
    // any more, so what is read here is what is removed.
    for ((name, version), archived) in moved.iter().zip(manifest.values()) {
        let (dir, last) = places.spot(name, Folder::enter)?;
        if let Some(why) = in_use(&dir.file(last, version)?) {
            return held(why);
        }
        if dir.read(last, version, |_| Ok(()))? != archived.content {
            return held(why::CHANGED);
        }
    }
    // The last look: nothing came to the lane since, and the vault still gives the permit.
    if !places.list(order.files, Some(&aside))?.0.is_empty() {
        return held(why::CHANGED);
    }
    places.still(site, work)?;
    let receipt = Receipt {
        permit: permit.id(),
        removed: *permit.files(),
        at: site.now(),
    };
    if permit.settled(&receipt).is_none() {
        return held(why::WITHDRAWN);
    }
    shelf.write(&done_of(permit.id()), &receipt)?;
    Ok((receipt, manifest))
}

/// What a permit has aside at one mount now, each file by its path in the lane, and the folders
/// they lie in.
fn lying(source: &Mount, aside: &Path) -> Kept<(Listing, Vec<PathBuf>)> {
    match source.folder.walk(aside, Folder::enter) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok((Listing::new(), Vec::new())),
        folder => list(source.at.mount, &folder?, None),
    }
}

/// Removes a permit's own folder at one mount, as far as no file lies there.
fn clear(source: &Mount, aside: &Path) -> io::Result<()> {
    if let Ok((_, folders)) = lying(source, aside) {
        let folders = folders.into_iter().map(|folder| aside.join(folder));
        source.folder.remove_empty(folders);
    }
    source.folder.sync()
}

/// Moves every file an undecided try put aside back to its path, over nothing. `false`: the path is
/// taken by something new, so the old file stays where it is, and the next order finds it there.
fn back(places: &Places, permit: Id) -> Kept<bool> {
    let (aside, mut whole) = (aside_of(permit), true);
    for source in &places.sources {
        let mut touched = BTreeSet::new();
        for (_, name) in lying(source, &aside)?.0.into_keys() {
            let (path, lies) = (path_of(&name), aside.join(path_of(&name)));
            let from = source.folder.spot(&lies, Folder::enter)?;
            let to = match source.folder.spot(path, Folder::make) {
                Err(error) if is_no_folder(&error) => {
                    whole = false;
                    continue;
                }
                to => to?,
            };
            match move_file(&from, &to) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    // A fall between the two steps of a move left the file with both names.
                    if !is_one_file(&from, &to) {
                        whole = false;
                        continue;
                    }
                    to.0.sync()?;
                    from.0.remove(from.1)?;
                }
                moved => moved?,
            }
            touched.insert(folder_of(path));
        }
        for folder in touched {
            source.folder.walk(&folder, Folder::enter)?.sync()?;
        }
        clear(source, &aside)?;
    }
    Ok(whole)
}

/// Something else stands where a folder was: a file or a link.
fn is_no_folder(error: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(error),
        Some(Errno::NOTDIR | Errno::LOOP)
    )
}

/// Goes on with a decided removal after a fall. What still lies aside goes only as it was proved,
/// so both sides are read again first.
fn resume(site: &mut impl Site, places: &Places, shelf: &Shelf, permit: &Permit) -> Kept<()> {
    let (order, aside) = (permit.order().id(), aside_of(permit.id()));
    let mut left = Listing::new();
    for source in &places.sources {
        left.append(&mut lying(source, &aside)?.0);
    }
    if left.is_empty() {
        // Folders at most: the files are gone, whatever became of the archive since.
        let manifest = shelf.read(&files_of(order)).ok().flatten();
        return finish(places, &manifest.unwrap_or_default(), permit);
    }
    let manifest = shelf.read_back(order)?;
    if set_of(&manifest) != *permit.files() {
        return held(why::PARTIAL);
    }
    for (name, version) in &left {
        let lies = name_in(&aside, name);
        let (dir, last) = places.spot(&lies, Folder::enter)?;
        let content = dir.read(last, version, |_| Ok(()))?;
        if manifest
            .get(name)
            .is_none_or(|file| file.content != content)
        {
            return held(why::CHANGED);
        }
    }
    // Reading may have taken hours, and the decision has to outlive a crash before the next file
    // goes.
    places.there(site, permit.order())?;
    shelf.folder.sync()?;
    finish(places, &manifest, permit)
}

/// Removes what was decided, however often it is asked, and the folders of the lane it empties.
fn finish(places: &Places, manifest: &Manifest, permit: &Permit) -> Kept<()> {
    let aside = aside_of(permit.id());
    for source in &places.sources {
        let names = manifest
            .keys()
            .filter(|(mount, _)| *mount == source.at.mount);
        let paths: Vec<&Path> = names.map(|(_, name)| path_of(name)).collect();
        for path in &paths {
            match source.folder.spot(&aside.join(path), Folder::enter) {
                // It went before, and its folder too.
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                spot => {
                    let (dir, last) = spot?;
                    dir.remove(last)?;
                }
            }
        }
        clear(source, &aside)?;
        // A service still writes where its cold logs lay; a lane that is gone needs no folders.
        if !matches!(permit.order().files, Files::UnchangedSince(_)) {
            let folders = paths.iter().flat_map(|path| path.ancestors().skip(1));
            let folders: BTreeSet<&Path> = folders.collect();
            let folders = folders.into_iter().map(Path::to_path_buf);
            source.folder.remove_empty(folders);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retire_vnode_in_use_helper_flags_other_pid_and_allows_unreferenced_file() {
        let probe = (12, 3);
        let own = (12, 3, 7, 41);
        let held = |seen: &[(i32, i32, u64, u64)]| {
            vnode_in_use_by_other(7, 41, probe, seen.iter().copied())
        };
        assert_eq!(held(&[]), None);
        assert_eq!(held(&[own]), None);
        assert_eq!(held(&[(18, 3, 8, 41), (18, 3, 7, 42)]), None);
        assert_eq!(held(&[own, (18, 3, 7, 41)]), Some(why::LEASED));
        assert_eq!(held(&[own, (12, 4, 7, 41)]), Some(why::LEASED));
    }
}
