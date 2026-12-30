//! The files of a model's copy, read on the machine that holds them. One run reads the copy's
//! manifest, its licence and every other pinned file in order, and gives the evidence that
//! `library.copy.report` takes. A run that is cut gives none, and nothing it read is kept.
//!
//! The pin is trusted and the folder is not. Every part of a path is opened from the folder above
//! it and never through a link, a file is read from the very inode that was looked at, and the
//! whole folder is looked at again after the last byte: what changed meanwhile was not proved.
//!
//! LIMIT: a change is seen by the change time the file system keeps. Where that clock is coarse, a
//! write in the same tick as the last look is found by the next whole reading, not before.

use super::OsRandom;
use core_base::{Id, Purpose};
use core_gate::open::FreshSource;
use core_gate::types::Clock;
use core_rows::scope::Place;
use pack_local_inference::forms::{ModelPin, PinnedFile, WeightsState};
use pack_local_inference::organ_entry::pin_stored_bytes;
use pack_local_inference::weights_pin::{PinRefusal, RECORD_FILE, check_pin};
use pack_local_inference::weights_state::{fetch_begins, file_held, loadable, wanted};
use pack_model_library::copy::{BuildName, Copies, Evidence, Failure, Reason};
use ring::digest::{Context, Digest, SHA256, digest};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::io::{self, ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

const COPY: Purpose = Purpose::new("host.weights.copy");
const PIN: Purpose = Purpose::new("host.weights.pin");
const RUN: Purpose = Purpose::new("host.weights.run");
/// How much of a file is read between two questions whether to go on.
const PIECE: usize = 1 << 20;
/// The unit the operating system counts a file's blocks in.
const BLOCK: u64 = 512;

/// A volume of this machine: the id its samples give it and the folder it is mounted at. Only the
/// id leaves the machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    id: Id,
    root: PathBuf,
    device: u64,
}

impl Volume {
    /// The volume that stands at `root` now. Another one mounted there later is not this one.
    pub fn at(id: Id, root: &Path) -> io::Result<Volume> {
        let device = open_root(root)?.metadata()?.dev();
        let root = root.to_owned();
        Ok(Volume { id, root, device })
    }

    fn open(&self) -> Result<File, NoEvidence> {
        let stands = |dir: &File| dir.metadata().is_ok_and(|data| data.dev() == self.device);
        let dir = open_root(&self.root).ok().filter(stands);
        dir.ok_or(NoEvidence::NoVolume)
    }
}

/// One copy to prove: where it stands, for which place and build, and the pin it must match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyAsked {
    pub machine: Id,
    pub place: Place,
    pub volume: Volume,
    /// The copy's folder under the volume, as a plan writes a destination: names joined by `/`.
    pub folder: String,
    pub build: BuildName,
    pub pin: ModelPin,
}

/// Why there is no evidence. Nothing is to be reported for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoEvidence {
    /// The pin does not check.
    Pin(PinRefusal),
    /// The pin is of another build than the one asked for, or the folder is no plain path.
    NotThisCopy,
    /// The volume is not mounted where it was. That says nothing of the copy.
    NoVolume,
    /// The run was stopped, or a newer run of the same copy began.
    Cut,
}

/// The manifest that lies in a copy's folder as `oneiron-artifact.json`: its pin. One pin has one
/// text.
pub fn manifest(pin: &ModelPin) -> Vec<u8> {
    serde_json::to_vec(pin).expect("a pin is plain data")
}

/// The last whole reading of each copy, held by the process that made it. A restart holds none, so
/// it reads every file again.
#[derive(Default)]
pub struct Shelf(Mutex<BTreeMap<Id, Slot>>);

struct Slot {
    /// The run that began last. An older one that ends after it is not kept and gives nothing.
    newest: Id,
    kept: Option<Reading>,
}

impl Shelf {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<Id, Slot>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn kept(&self, copy: Id) -> Option<Reading> {
        self.lock().get(&copy).and_then(|slot| slot.kept.clone())
    }

    /// The evidence of a copy as it stands now. When nothing changed since its last whole reading
    /// it is that reading's again; otherwise every file is read from its first byte. `go_on` is
    /// asked before each piece, and `false` cuts the run. Whether calls are served from the copy is
    /// for the caller to add: nothing here can learn it.
    pub fn verify(
        &self,
        asked: &CopyAsked,
        clock: &dyn Clock,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Evidence, NoEvidence> {
        match self.kept(asked.id()).filter(|kept| kept.asked == *asked) {
            Some(kept) if kept.stands()? => Ok(kept.evidence),
            _ => self.read_again(asked, clock, go_on),
        }
    }

    /// The same for a copy that is due: every file is read again, changed or not.
    pub fn read_again(
        &self,
        asked: &CopyAsked,
        clock: &dyn Clock,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Evidence, NoEvidence> {
        asked.check()?;
        let copy = asked.id();
        let run = Id::of(RUN, &[&OsRandom.draw(b"a run over a copy")]);
        // From here the earlier reading counts for nothing: this run replaces it or leaves none.
        let begun = Slot {
            newest: run,
            kept: None,
        };
        self.lock().insert(copy, begun);
        let reading = asked.read(run, clock, go_on)?;
        let mut slots = self.lock();
        let slot = slots.get_mut(&copy).filter(|slot| slot.newest == run);
        let slot = slot.ok_or(NoEvidence::Cut)?;
        let evidence = reading.evidence.clone();
        slot.kept = Some(reading).filter(Reading::lasts);
        Ok(evidence)
    }

    /// What an order may find warm on this machine, for its own sample of itself: the pins of the
    /// copies that `shown` (`library.copy.where`) calls eligible and that still stand on the disk
    /// as this process read them. A hint is a digest. It names no path and gives no leave to run.
    pub fn warm_hints(&self, machine: Id, shown: &Copies) -> Vec<String> {
        let here = |evidence: &Evidence| {
            let kept = self.kept(evidence.copy);
            kept.is_some_and(|kept| {
                kept.evidence.run == evidence.run && kept.stands().unwrap_or(false)
            })
        };
        let hints: BTreeSet<String> = shown
            .copies
            .iter()
            .filter(|found| found.eligible() && found.evidence.machine == machine)
            .filter(|found| here(&found.evidence))
            .map(|found| found.evidence.pin.to_hex())
            .collect();
        hints.into_iter().collect()
    }

    /// The bytes the copies take on this machine's disks, each as it was last read. One file is
    /// paid once, however many names and copies it has; the same bytes in another file are paid
    /// again.
    pub fn charge(&self) -> u64 {
        let slots = self.lock();
        let kept = slots.values().filter_map(|slot| slot.kept.as_ref());
        measured(kept.flat_map(|kept| kept.look.files.iter().flatten()))
    }
}

/// One whole reading, with what it takes to tell that nothing changed since.
#[derive(Clone)]
struct Reading {
    asked: CopyAsked,
    look: Look,
    evidence: Evidence,
}

impl Reading {
    /// Whether the copy's folder still looks as it did when it was read.
    fn stands(&self) -> Result<bool, NoEvidence> {
        Ok(self.asked.look(&self.asked.files())? == self.look)
    }

    /// Whether the same folder would give the same answer again.
    fn lasts(&self) -> bool {
        let passing = |f: &Failure| matches!(f.reason, Reason::Changed | Reason::Unreadable);
        !self.evidence.failed.as_ref().is_some_and(passing)
    }
}

/// One state of a file or folder: which one it is, its size and the time of its last change.
#[derive(Clone, Copy, Debug)]
struct Stamp {
    device: u64,
    inode: u64,
    bytes: u64,
    changed: (i64, i64),
    /// What it takes on the disk. A file system settles that after the last change too, so it tells
    /// no two states apart.
    blocks: u64,
}

impl PartialEq for Stamp {
    fn eq(&self, other: &Stamp) -> bool {
        let state = |s: &Stamp| (s.device, s.inode, s.bytes, s.changed);
        state(self) == state(other)
    }
}

impl Eq for Stamp {}

impl From<&Metadata> for Stamp {
    fn from(data: &Metadata) -> Stamp {
        Stamp {
            device: data.dev(),
            inode: data.ino(),
            bytes: data.len(),
            changed: (data.ctime(), data.ctime_nsec()),
            blocks: data.blocks(),
        }
    }
}

/// The blocks these files take, each file once.
fn measured<'a>(files: impl Iterator<Item = &'a Stamp>) -> u64 {
    let each: BTreeMap<_, _> = files
        .map(|file| ((file.device, file.inode), file.blocks * BLOCK))
        .collect();
    each.values().sum()
}

/// A copy's folder as it stands, with no byte of a file read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Look {
    /// The copy's folder, then every folder under it that the pin's paths need.
    folders: Vec<Option<Stamp>>,
    /// The manifest, then the pin's files, in order.
    files: Vec<Option<Stamp>>,
    /// The first fault found.
    fault: Option<Failure>,
}

impl Look {
    fn note(&mut self, file: Option<&str>, reason: Reason) {
        let file = file.map(String::from);
        self.fault.get_or_insert(Failure { file, reason });
    }
}

/// How a run over the files ended short of its end.
enum End {
    Cut,
    Fault(Reason),
}

impl CopyAsked {
    /// The copy's name among those of its machine: the place, the volume and the folder, not the
    /// pin.
    fn id(&self) -> Id {
        let place = postcard::to_allocvec(&self.place).expect("a place is plain data");
        let volume = self.volume.id.to_stored();
        Id::of(COPY, &[&place, &volume, self.folder.as_bytes()])
    }

    fn check(&self) -> Result<(), NoEvidence> {
        check_pin(&self.pin).map_err(NoEvidence::Pin)?;
        let source = &self.pin.source;
        let same = source.repo == self.build.repo && source.revision == self.build.revision;
        let plain = |part: &str| !matches!(part, "" | "." | "..");
        if same && self.folder.split('/').all(plain) {
            return Ok(());
        }
        Err(NoEvidence::NotThisCopy)
    }

    /// Every file of the copy in the order it is read: the manifest, then the pin's own.
    fn files(&self) -> Vec<PinnedFile> {
        let text = manifest(&self.pin);
        let manifest = PinnedFile {
            path: RECORD_FILE.into(),
            sha256: hex(&digest(&SHA256, &text)),
            bytes: text.len() as u64,
        };
        let pinned = self.pin.files.iter().cloned();
        std::iter::once(manifest).chain(pinned).collect()
    }

    /// What stands at `path` of the copy; the copy's folder itself for an empty path.
    fn open(&self, volume: &File, path: &str) -> Result<(File, Metadata), Reason> {
        let inside = path.split('/').filter(|part| !part.is_empty());
        let mut at: Option<(File, Metadata)> = None;
        for part in self.folder.split('/').chain(inside) {
            let above = match &at {
                None => volume,
                Some((dir, data)) if data.is_dir() => dir,
                Some(_) => return Err(Reason::NotPlain),
            };
            let entry = child(above, part).map_err(reason_of)?;
            let data = entry.metadata().map_err(reason_of)?;
            // A link is neither of the two, and another device is another volume.
            if data.dev() != self.volume.device || !(data.is_dir() || data.is_file()) {
                return Err(Reason::NotPlain);
            }
            at = Some((entry, data));
        }
        at.ok_or(Reason::NotThere)
    }

    /// Looks at the copy: every file it must have, and that its folders hold nothing else.
    fn look(&self, files: &[PinnedFile]) -> Result<Look, NoEvidence> {
        let volume = self.volume.open()?;
        let mut look = Look::default();
        for file in files {
            let found = match self.open(&volume, &file.path) {
                Ok((_, data)) if data.is_file() => Ok(Stamp::from(&data)),
                Ok(_) => Err(Reason::NotPlain),
                Err(reason) => Err(reason),
            };
            if let Err(reason) = found {
                look.note(Some(&file.path), reason);
            }
            look.files.push(found.ok());
        }
        let nothing = look.files.iter().all(Option::is_none);
        if let Some(fault) = look
            .fault
            .as_mut()
            .filter(|f| nothing && f.reason == Reason::NotThere)
        {
            fault.file = None;
        }
        let above = |file: &PinnedFile| {
            let ends = file.path.match_indices('/').map(|(end, _)| end);
            ends.map(|end| file.path[..end].to_string())
                .collect::<Vec<_>>()
        };
        let folders: BTreeSet<String> = files.iter().flat_map(above).collect();
        let named: BTreeSet<&str> = files
            .iter()
            .map(|file| &*file.path)
            .chain(folders.iter().map(|folder| &**folder))
            .collect();
        for folder in std::iter::once("").chain(folders.iter().map(|folder| &**folder)) {
            let opened = self.open(&volume, folder).ok();
            look.folders
                .push(opened.as_ref().map(|(_, data)| Stamp::from(data)));
            let Some((dir, _)) = opened.filter(|(_, data)| data.is_dir()) else {
                continue;
            };
            if let Err(reason) = holds_only(&dir, folder, &named) {
                look.note(None, reason);
            }
        }
        Ok(look)
    }

    /// Reads one file whole, as it stood at the look.
    fn digest(
        &self,
        volume: &File,
        path: &str,
        stood: &Stamp,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Digest, End> {
        let (entry, data) = self.open(volume, path).map_err(End::Fault)?;
        if Stamp::from(&data) != *stood {
            return Err(End::Fault(Reason::Changed));
        }
        // Opened by its own descriptor: the inode that was looked at, whatever its name leads to
        // now.
        let unreadable = |_| End::Fault(Reason::Unreadable);
        let mut file = readable(&entry, stood).map_err(unreadable)?;
        let mut sum = Context::new(&SHA256);
        let mut piece = vec![0; PIECE];
        let mut left = stood.bytes;
        loop {
            if !go_on() {
                return Err(End::Cut);
            }
            let read = match file.read(&mut piece) {
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(unreadable(error)),
            };
            if read == 0 {
                break;
            }
            sum.update(&piece[..read]);
            let Some(rest) = left.checked_sub(read as u64) else {
                return Err(End::Fault(Reason::Changed));
            };
            left = rest;
        }
        let now = file.metadata().map_err(unreadable)?;
        if left > 0 || Stamp::from(&now) != *stood {
            return Err(End::Fault(Reason::Changed));
        }
        Ok(sum.finish())
    }

    /// Reads every file in order. The manifest's digest as read goes to `manifest`; the pin's files
    /// go through one run of local-inference's own fetch, the only thing that calls weights
    /// present.
    fn prove(
        &self,
        files: &[PinnedFile],
        look: &Look,
        manifest: &mut Option<String>,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Option<Failure>, NoEvidence> {
        if look.fault.is_some() {
            return Ok(look.fault.clone());
        }
        let volume = self.volume.open()?;
        let row = wanted(self.pin.clone(), self.pin_id().to_hex(), None);
        let mut run = fetch_begins(&row);
        for (file, stood) in files.iter().zip(look.files.iter().flatten()) {
            let failed = |reason| {
                let file = Some(file.path.clone());
                Ok(Some(Failure { file, reason }))
            };
            let sum = match self.digest(&volume, &file.path, stood, go_on) {
                Ok(sum) => sum,
                Err(End::Cut) => return Err(NoEvidence::Cut),
                Err(End::Fault(reason)) => return failed(reason),
            };
            if manifest.is_none() {
                let read = manifest.insert(hex(&sum));
                if *read != file.sha256 {
                    return failed(Reason::OtherBytes);
                }
                continue;
            }
            let sum = sum.as_ref().try_into().expect("SHA-256 has 32 bytes");
            run = file_held(&run, &file.path, stood.bytes, sum);
            if matches!(run.state, WeightsState::Failed { .. }) {
                return failed(Reason::OtherBytes);
            }
        }
        let whole = loadable(&run) && self.look(files)? == *look;
        let changed = Failure {
            file: None,
            reason: Reason::Changed,
        };
        Ok((!whole).then_some(changed))
    }

    fn pin_id(&self) -> Id {
        Id::of(PIN, &[&pin_stored_bytes(&self.pin)])
    }

    /// One run from the first byte of the manifest to the last of the pin's files.
    fn read(
        &self,
        run: Id,
        clock: &dyn Clock,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Reading, NoEvidence> {
        let began = clock.now().recording.0;
        let files = self.files();
        let look = self.look(&files)?;
        let mut manifest_sha256 = None;
        let failed = self.prove(&files, &look, &mut manifest_sha256, go_on)?;
        let evidence = Evidence {
            machine: self.machine,
            at_place: self.place,
            volume: self.volume.id,
            copy: self.id(),
            build: self.build.clone(),
            pin: self.pin_id(),
            manifest_sha256,
            run,
            began,
            ended: clock.now().recording.0,
            logical_bytes: look.files.iter().flatten().map(|file| file.bytes).sum(),
            measured_bytes: measured(look.files.iter().flatten()),
            failed,
            served: false,
        };
        let asked = self.clone();
        Ok(Reading {
            asked,
            look,
            evidence,
        })
    }
}

fn hex(sum: &Digest) -> String {
    core_base::hex::encode(sum.as_ref())
}

fn reason_of(error: io::Error) -> Reason {
    match error.kind() {
        ErrorKind::NotFound => Reason::NotThere,
        #[cfg(target_os = "macos")]
        ErrorKind::InvalidInput => Reason::NotPlain,
        #[cfg(target_os = "macos")]
        _ if error.raw_os_error() == Some(libc::ELOOP) => Reason::NotPlain,
        _ => Reason::Unreadable,
    }
}

#[cfg(target_os = "linux")]
fn readable(entry: &File, _: &Stamp) -> io::Result<File> {
    File::open(by_descriptor(entry))
}

#[cfg(target_os = "macos")]
fn readable(entry: &File, stood: &Stamp) -> io::Result<File> {
    use std::io::Seek;

    let mut file = entry.try_clone()?;
    let data = file.metadata()?;
    if !data.is_file() || (data.dev(), data.ino()) != (stood.device, stood.inode) {
        return Err(ErrorKind::InvalidInput.into());
    }
    file.rewind()?;
    Ok(file)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn readable(_: &File, _: &Stamp) -> io::Result<File> {
    Err(ErrorKind::Unsupported.into())
}

fn pinned(name: &OsStr, folder: &str, named: &BTreeSet<&str>) -> bool {
    match name.to_str() {
        Some(name) if folder.is_empty() => named.contains(name),
        Some(name) => named.contains(format!("{folder}/{name}").as_str()),
        None => false,
    }
}

/// Whether every name in this folder of the copy is one the pin needs there.
#[cfg(target_os = "linux")]
fn holds_only(dir: &File, folder: &str, named: &BTreeSet<&str>) -> Result<(), Reason> {
    for entry in std::fs::read_dir(by_descriptor(dir)).map_err(reason_of)? {
        if !pinned(&entry.map_err(reason_of)?.file_name(), folder, named) {
            return Err(Reason::NotPinned);
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn holds_only(dir: &File, folder: &str, named: &BTreeSet<&str>) -> Result<(), Reason> {
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;

    // SAFETY: give fdopendir its own descriptor. It takes ownership only on success.
    let fd = unsafe { libc::dup(dir.as_raw_fd()) };
    if fd < 0 {
        return Err(Reason::Unreadable);
    }
    let stream = unsafe { libc::fdopendir(fd) };
    if stream.is_null() {
        unsafe { libc::close(fd) };
        return Err(Reason::Unreadable);
    }
    // SAFETY: the stream stays live until closedir. Use each name only before the
    // next readdir, and clear errno to distinguish an error from the end.
    unsafe { libc::rewinddir(stream) };
    let result = loop {
        let entry = unsafe {
            *libc::__error() = 0;
            libc::readdir(stream)
        };
        if entry.is_null() {
            break if unsafe { *libc::__error() } == 0 {
                Ok(())
            } else {
                Err(Reason::Unreadable)
            };
        }
        let name = unsafe { CStr::from_ptr((&raw const (*entry).d_name).cast()) }.to_bytes();
        if !matches!(name, b"." | b"..") && !pinned(OsStr::from_bytes(name), folder, named) {
            break Err(Reason::NotPinned);
        }
    };
    if unsafe { libc::closedir(stream) } != 0 {
        return Err(Reason::Unreadable);
    }
    result
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn holds_only(_: &File, _: &str, _: &BTreeSet<&str>) -> Result<(), Reason> {
    Err(Reason::Unreadable)
}

/// An open file or folder by its descriptor: the thing itself, whatever its name leads to now.
#[cfg(target_os = "linux")]
fn by_descriptor(open: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", open.as_raw_fd()))
}

/// What stands at `name` in this folder, a link not followed, and nothing of it read or started.
#[cfg(target_os = "linux")]
fn child(dir: &File, name: impl AsRef<Path>) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;

    const O_PATH: i32 = 0o10_000_000;
    const O_NOFOLLOW: i32 = if cfg!(target_arch = "aarch64") {
        0o100_000
    } else {
        0o400_000
    };
    const KNOWN: bool = cfg!(any(target_arch = "x86_64", target_arch = "aarch64"));
    if !KNOWN {
        return Err(ErrorKind::Unsupported.into());
    }
    let mut options = File::options();
    options.read(true).custom_flags(O_PATH | O_NOFOLLOW);
    options.open(by_descriptor(dir).join(name))
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn child(dir: &File, name: impl AsRef<Path>) -> io::Result<File> {
    use rustix::fs::{AtFlags, fstat, statat};
    use std::ffi::CString;
    use std::os::fd::FromRawFd;
    use std::os::unix::ffi::OsStrExt;

    let name = name.as_ref().as_os_str().as_bytes();
    if matches!(name, b"" | b"." | b"..") || name.contains(&b'/') {
        return Err(ErrorKind::InvalidInput.into());
    }
    let c_name = CString::new(name).map_err(|_| ErrorKind::InvalidInput)?;
    // Avoid opening a device even for inspection. Only the check on the opened
    // descriptor below can be trusted if the name changed under us.
    let plain = |mode| matches!(mode & libc::S_IFMT, libc::S_IFREG | libc::S_IFDIR);
    let before = statat(dir, c_name.as_c_str(), AtFlags::SYMLINK_NOFOLLOW)?;
    if !plain(before.st_mode) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
    // SAFETY: dir and the single NUL-terminated component stay live through openat.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), c_name.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat returned a new descriptor, now owned by file.
    let file = unsafe { File::from_raw_fd(fd) };
    if !plain(fstat(&file)?.st_mode) {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn child(_: &File, _: impl AsRef<Path>) -> io::Result<File> {
    Err(ErrorKind::Unsupported.into())
}

/// A folder by its absolute path, no part of it a link.
fn open_root(path: &Path) -> io::Result<File> {
    let mut at = File::open("/")?;
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => at = child(&at, name)?,
            _ => return Err(ErrorKind::InvalidInput.into()),
        }
    }
    if path.is_absolute() && at.metadata()?.is_dir() {
        return Ok(at);
    }
    Err(ErrorKind::InvalidInput.into())
}
