//! A trainer's workload (`train.scope.trainer`) as a unit of this scope.
//!
//! `train` pins the files a run is trained from and the command that trains it. Before the order is launched the run's
//! starter lays those files out in this scope's mirror (`oneiron train-stage`), under the run's own spec:
//!
//! ```text
//! train/<spec>/start    the unit's entry, START
//! train/<spec>/run/...  the run's folder: the program's files, the rows, the settings, the base's folder
//! ```
//!
//! [`unit`] reads the workload over that folder as one [`UnitSpec`]: every file by the hash the run pinned, and the
//! command as it was pinned, word for word. The scope offers the form, and its meter and its launch both go by what
//! [`unit`] gives: what is booked is what runs. Nothing in the mirror is believed. A file that is missing, changed or
//! not the run's starts nothing.
//!
//! A start may pin, beside its plan, files on the machine's own disk as the run's training part. They are shown to the
//! unit as every pinned file is, read only in the run's folder under the names the start gives them, and they are
//! linked there, never copied ([`lay_out_on_disk`], which any unit's stage can use; [`on_disk_holds`] judges them
//! again at each launch). It may name the files its program writes that are checkpoints: while an attempt runs the
//! scope keeps each whole one by its hash ([`keep`]), a new attempt of the same order is shown the last one kept under
//! its name ([`before_launch`]), and the attempt's end names the latest whole one ([`at_end`]).
//!
//! A start may pin build steps beside its plan, each with its key at the build cache. The outputs of one the cache
//! served lie in the run's folder under their declared paths, pinned as every file there is. The others run in the
//! unit before the program, in the plan's order ([`BUILD_PHASE`]): each with its own environment alone, what it prints
//! going to its log, and how it ended to a file of its own, both outputs of the order. One that ends with another exit
//! than 0 ends the unit there with that exit, and the program does not start. The phase prints its time on a line of
//! its own before the program starts.
//!
//! A run whose start names how it is judged (`train.scope.judged`) is the same unit, its build steps first: a run that
//! goes on from a checkpoint an earlier run kept is shown that one under its name, as a new attempt is shown its order's
//! last one. Its evaluation (`train.scope.evaluation`) is a unit of its own, laid out as a run's: its folder holds the
//! program's files and what the evaluation is shown, the held-out part and the run's result, each by its pin, and
//! nothing else. While an attempt of a training run runs, the scope looks whether it holds its card alone
//! ([`look_at_cards`]), and tells it to the run's take ([`CardsPort`]).

use super::{
    UNIT, UnitSpec, decode_exact, encode, is_plain, open_regular_at, read_regular_bytes,
    walk_no_symlink,
};
use crate::outside::peaks::CardWatch;
use core_base::fingerprint::{FileHasher, Id};
use core_base::register::{Name, Refusal};
use core_gate::host::LocalPort;
use core_gate::words::{INPUT_UNREADABLE, NOT_AVAILABLE_HERE};
use core_pack_api::ContentHash;
use core_rows::store::BlobHash;
use pack_gpu_jobs::forms::ScopeLaunch;
use pack_gpu_jobs::words::INVALID_BINDING;
use pack_model_training::forms::skills::SKILL_FILE;
use pack_model_training::forms::{
    Base, BuiltSpec, CardsAsk, CardsSeen, DiskData, EVALUATION_SCOPE, EvaluationSpec, FilePin,
    GoOnFrom, JUDGED_SCOPE, JudgedSpec, OnDisk, PinnedPlan, PinnedStep, TRAINER_SCOPE, step_exit,
    step_log,
};
use pack_model_training::ports::{CARDS, CARDS_ALONE};
use pack_model_training::pure::{spec_of_built, spec_of_evaluation, spec_of_judged};
use pack_model_training::words::DATA_CHANGED;
use pack_skills::content_hash;
use pack_skills::forms::FilePart;
use rustix::fs::{
    AtFlags, CWD, FileType, Mode, OFlags, Stat, fstat, mkdirat, openat, renameat, statat, unlinkat,
};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The unit's entry, the same for every run. A unit is shown its pinned files read-only in the mirror, and what it
/// writes is collected from a working folder of its own; the command wants both in one folder. So every file of the
/// run is linked into the working folder under its own name, and there the command runs as it is.
pub const START: &str = "#!/bin/sh\ncp -rs \"${0%/*}/run/.\" . && exec \"$@\"\n";

/// The entry and the run's folder, each by its name in the run's stage.
pub const ENTRY: &str = "start";
pub const FOLDER: &str = "run";

/// A run's processes and threads together. Nobody bounds them, and a unit's spec names a number: this is as many as a
/// 64-bit Linux can tell apart. The run's request still bounds its memory, and its ticket the time.
const TASKS: u32 = 1 << 22;
/// What a command that is still running at its cutoff has left to end by itself.
const GRACE_MS: u64 = 1_000;

/// The build phase of a unit whose start pinned build steps that the cache did not serve, run by `/bin/sh -c` before
/// the program (its `$0` is `train-build`, its words [`unit_command`]'s). Each step makes the folders of its outputs and
/// runs with its environment alone (`env -i`), reading nothing on its input, in the folder the program runs in: what it
/// prints goes to its log, and how it ended to a file of its own. Its outputs are left read only once it ended with 0;
/// one that ends with another exit ends the unit there with that exit, and the program does not start.
pub const BUILD_PHASE: &str = include_str!("build_phase.sh");

/// The unit's command: the plan's, behind the build phase when a step the cache did not serve runs before it. The
/// phase's words: the number of such steps; for each, its place in the plan's list (from 1), its log, the file of how it
/// ended, the number of its outputs and each, the number of its environment's pairs and each as `NAME=VALUE`, the number
/// of its command's words and each; then the plan's command.
pub fn unit_command(build: &[PinnedStep], argv: Vec<String>) -> Vec<String> {
    let built: Vec<(usize, &PinnedStep)> = build
        .iter()
        .enumerate()
        .filter(|(_, step)| step.built())
        .map(|(at, step)| (at + 1, step))
        .collect();
    if built.is_empty() {
        return argv;
    }
    let mut words = ["/bin/sh", "-c", BUILD_PHASE, "train-build"]
        .map(String::from)
        .to_vec();
    words.push(built.len().to_string());
    for (n, pinned) in built {
        let step = &pinned.step;
        let outputs = step.declared_outputs.len().to_string();
        words.extend([n.to_string(), step_log(n), step_exit(n), outputs]);
        words.extend(step.declared_outputs.iter().cloned());
        words.push(step.env.len().to_string());
        words.extend(
            step.env
                .iter()
                .map(|(name, value)| format!("{name}={value}")),
        );
        words.push(step.argv.len().to_string());
        words.extend(step.argv.iter().cloned());
    }
    words.extend(argv);
    words
}

/// Where a run is laid out in the mirror, by its spec.
pub fn stage(spec: Id) -> PathBuf {
    Path::new("train").join(spec.to_hex())
}

/// Whether a unit can be shown a file of this name: its path is handed to the machine's service manager as written.
pub fn mountable(name: &str) -> bool {
    let plain = |part: &str| !matches!(part, "" | "." | "..");
    let letter = |byte: u8| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte);
    name.split('/').all(plain) && name.bytes().all(letter)
}

/// `ask` as a unit of this scope when it is a trainer's workload, a judged one or a run's evaluation; any other, as it
/// came.
pub(super) fn unit(mirror: &Path, ask: &ScopeLaunch) -> Result<ScopeLaunch, Refusal> {
    let mut ask = ask.clone();
    let invalid = |why: &str| Refusal::new(INVALID_BINDING, why);
    let BuiltSpec { spec: named, build } = if ask.scope_form == TRAINER_SCOPE {
        BuiltSpec::read(&ask.spec)
            .ok_or_else(|| invalid("WorkloadPin.spec is not a canonical TrainerSpec"))?
    } else if ask.scope_form == JUDGED_SCOPE {
        let judged: JudgedSpec = decode_exact(&ask.spec)
            .ok_or_else(|| invalid("WorkloadPin.spec is not a canonical JudgedSpec"))?;
        let (rows, on_disk, build) = (&judged.training.0, judged.on_disk.as_ref(), &judged.build);
        let made = spec_of_judged(rows, &judged.plan, on_disk, build, Some(&judged.judging));
        if made != judged.spec {
            return Err(invalid("JudgedSpec.spec is not made from its own plan"));
        }
        judged.trainer()
    } else if ask.scope_form == EVALUATION_SCOPE {
        return evaluation_unit(mirror, ask);
    } else {
        return Ok(ask);
    };
    let Some(pinned) = named.plan else {
        return Err(invalid(
            "a trainer's workload runs here only by a plan its run pinned",
        ));
    };
    let rows = named.training.0;
    let trainer = ask.scope_form == TRAINER_SCOPE;
    if trainer && spec_of_built(&rows, &pinned, named.on_disk.as_ref(), &build) != named.spec {
        return Err(invalid("TrainerSpec.spec is not made from its own plan"));
    }
    let stage = stage(named.spec);
    let data = named
        .on_disk
        .as_ref()
        .and_then(|on_disk| on_disk.data.as_ref());
    if let Some(data) = data {
        on_disk_holds(data, &mirror.join(&stage).join(FOLDER))
            .map_err(|why| Refusal::new(INVALID_BINDING, why))?;
    }
    let served: Vec<&FilePin> = build.iter().flat_map(PinnedStep::served).collect();
    let pins = trainer_pins(rows, &pinned, (data, served.as_slice()));
    let inputs = staged(mirror, &stage.join(FOLDER), pins, &pinned.program.hash)
        .ok_or_else(|| invalid("the mirror does not hold the files this run pinned"))?;
    let unit = UnitSpec {
        entry: in_words(&stage.join(ENTRY)),
        pin: ContentHash::of(START.as_bytes()),
        inputs,
        tasks: TASKS,
        grace_ms: GRACE_MS,
    };
    ask.scope_form = UNIT;
    ask.spec = encode(&unit);
    ask.args = unit_command(&build, pinned.plan.argv);
    Ok(ask)
}

/// A run's evaluation as a unit of this scope: its folder is laid out as a run's (`oneiron train-stage --evaluation`),
/// and holds the program's files and what the evaluation is shown, each by its pin, and nothing else. Its command is
/// the one its run's start pinned for it.
fn evaluation_unit(mirror: &Path, mut ask: ScopeLaunch) -> Result<ScopeLaunch, Refusal> {
    let invalid = |why: &str| Refusal::new(INVALID_BINDING, why);
    let named: EvaluationSpec = decode_exact(&ask.spec)
        .ok_or_else(|| invalid("WorkloadPin.spec is not a canonical EvaluationSpec"))?;
    if spec_of_evaluation(named.run, &named.pinned) != named.spec {
        return Err(invalid("EvaluationSpec.spec is not made from its own pin"));
    }
    let stage = stage(named.spec);
    let shown = named.pinned.shown.iter();
    let pins = shown.map(|file| (file.name.clone(), file.hash)).collect();
    let inputs = staged(
        mirror,
        &stage.join(FOLDER),
        pins,
        &named.pinned.program.hash,
    )
    .ok_or_else(|| invalid("the mirror does not hold the files this evaluation pinned"))?;
    let unit = UnitSpec {
        entry: in_words(&stage.join(ENTRY)),
        pin: ContentHash::of(START.as_bytes()),
        inputs,
        tasks: TASKS,
        grace_ms: GRACE_MS,
    };
    ask.scope_form = UNIT;
    ask.spec = encode(&unit);
    ask.args = named.pinned.argv;
    Ok(ask)
}

/// What a trainer's folder holds beside the program, each by the hash the run pinned it by: the rows, the settings, the
/// base's files, the files on the machine's disk and the outputs of each build step the cache served.
fn trainer_pins(
    rows: BlobHash,
    pinned: &PinnedPlan,
    (data, served): (Option<&DiskData>, &[&FilePin]),
) -> BTreeMap<String, BlobHash> {
    let plan = &pinned.plan;
    let mut pins = BTreeMap::from([
        (plan.layout.rows.clone(), rows),
        (plan.layout.settings.clone(), BlobHash::of(&plan.settings)),
    ]);
    if let Base::Content(base) = &plan.base {
        let named = base.files.iter();
        pins.extend(named.map(|file| (plan.layout.of_base(&file.name), file.hash)));
    }
    let on_disk = data.iter().flat_map(|data| &data.files);
    pins.extend(on_disk.map(|file| (file.name.clone(), file.hash)));
    pins.extend(served.iter().map(|file| (file.name.clone(), file.hash)));
    pins
}

/// Every file of the run's `folder` by its path in the mirror, with the hash it was pinned by (`pins`, the program's own
/// files aside); `None` when the folder's other files are not, all together, the program pinned by `program`. The
/// launch's own check reads each file against its hash.
fn staged(
    mirror: &Path,
    folder: &Path,
    mut pins: BTreeMap<String, BlobHash>,
    program: &str,
) -> Option<Vec<(String, ContentHash)>> {
    let (mut text, mut files) = (None, Vec::new());
    for path in files_in(&mirror.join(folder))? {
        if pins.contains_key(&path) {
            continue;
        }
        let bytes = read_regular_bytes(mirror, &folder.join(&path))?;
        if path == SKILL_FILE {
            text = Some(String::from_utf8(bytes).ok()?);
        } else {
            files.push(FilePart { path, bytes });
        }
    }
    let text = text?;
    if content_hash(&text, &files) != program {
        return None;
    }
    pins.insert(SKILL_FILE.into(), BlobHash::of(text.as_bytes()));
    let program = files.into_iter();
    pins.extend(program.map(|file| (file.path, BlobHash::of(&file.bytes))));
    let in_mirror = |(name, hash): (String, BlobHash)| {
        let path = in_words(&folder.join(name));
        (path, ContentHash(hash.0))
    };
    Some(pins.into_iter().map(in_mirror).collect())
}

/// Every file under `folder`, by its path there. `None` when the folder does not read, or holds what is neither a file
/// nor a folder: a link stands for a file the run did not pin.
pub fn files_in(folder: &Path) -> Option<Vec<String>> {
    let (mut files, mut open) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(at) = open.pop() {
        for entry in fs::read_dir(folder.join(&at)).ok()? {
            let entry = entry.ok()?;
            let (path, kind) = (at.join(entry.file_name()), entry.file_type().ok()?);
            if kind.is_dir() {
                open.push(path);
            } else if kind.is_file() {
                files.push(path.into_os_string().into_string().ok()?);
            } else {
                return None;
            }
        }
    }
    Some(files)
}

/// A path of names this module joined, as the text a [`UnitSpec`] holds.
fn in_words(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Links each file `data` names on the machine's disk into `folder` under its own name, once its length and hash are
/// the ones pinned: no byte is copied, and no other file of the data's folder is there. A file with another length or
/// hash, or one that is not a plain file, lays out nothing more, and the refusal names it ([`DATA_CHANGED`]). The links
/// stand on the data's own filesystem: a folder on another one is refused, as a copy would not be the file.
pub fn lay_out_on_disk(data: &DiskData, folder: &Path) -> Result<(), String> {
    for file in &data.files {
        let from = Path::new(&data.folder).join(&file.name);
        as_pinned(&from, file)?;
        let at = folder.join(&file.name);
        if let Some(above) = at.parent() {
            fs::create_dir_all(above).map_err(|e| format!("{}: {e}", above.display()))?;
        }
        fs::hard_link(&from, &at).map_err(|e| {
            format!(
                "the file `{}` of the run's training part is not linked into the run's folder ({e}): it must stand on the filesystem of the scope's mirror, as a copy is not the file",
                file.name
            )
        })?;
        // A link to another file that took the name meanwhile is no link to the file judged.
        as_pinned(&at, file)?;
    }
    Ok(())
}

/// Each file `data` names stands in `folder` under its own name with the length and the hash pinned; the refusal names
/// the first that does not ([`DATA_CHANGED`]).
pub fn on_disk_holds(data: &DiskData, folder: &Path) -> Result<(), String> {
    for file in &data.files {
        as_pinned(&folder.join(&file.name), file)?;
    }
    Ok(())
}

/// The plain file at `at` has the length and the hash of `pin`.
fn as_pinned(at: &Path, pin: &FilePin) -> Result<(), String> {
    let changed = |told: String| {
        Err(format!(
            "{DATA_CHANGED}: the file `{}` of the run's training part {told}; the plan pinned {} bytes of hash {}: nothing starts",
            pin.name,
            pin.bytes,
            pin.hash.to_hex()
        ))
    };
    let meta = match fs::symlink_metadata(at) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return changed("is not a plain file".into()),
        Err(e) => return changed(format!("cannot be read ({e})")),
    };
    if meta.len() != pin.bytes {
        return changed(format!("has {} bytes", meta.len()));
    }
    match hash_of(at) {
        Some((hash, bytes)) if (hash, bytes) == (pin.hash, pin.bytes) => Ok(()),
        Some((hash, bytes)) => changed(format!("has {bytes} bytes of hash {}", hash.to_hex())),
        None => changed("cannot be read".into()),
    }
}

/// The hash and the length of the plain file at `at`, read to its end.
fn hash_of(at: &Path) -> Option<(BlobHash, u64)> {
    let mut hasher = FileHasher::new();
    let bytes = io::copy(&mut File::open(at).ok()?, &mut hasher).ok()?;
    Some((BlobHash(hasher.finish()), bytes))
}

/// What this scope keeps of runs' checkpoints, in its own state folder: each whole one by its hash (`by-hash/`), what
/// it showed and kept of each attempt (`attempts/<key>`), and the last whole one under each name of each order
/// (`orders/<order>`).
fn kept_root(state: &Path) -> PathBuf {
    state.join("train-kept")
}

/// Where the checkpoint of this hash is kept.
pub fn kept_at(state: &Path, hash: &BlobHash) -> PathBuf {
    kept_root(state).join("by-hash").join(hash.to_hex())
}

/// What tells one state of a checkpoint file from another without reading it: its filesystem,
/// inode, length and modified time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FileMark {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: i64,
    mtime_nsec: i64,
}

impl FileMark {
    fn of(stat: &Stat) -> Option<Self> {
        Some(Self {
            dev: stat.st_dev as u64,
            ino: stat.st_ino as u64,
            len: u64::try_from(stat.st_size).ok()?,
            mtime: stat.st_mtime as i64,
            mtime_nsec: stat.st_mtime_nsec as i64,
        })
    }
}

/// In-flight stability check for an opened descriptor across a read or copy: `FileMark` plus
/// status-change time so concurrent in-place mutations are caught even if `mtime` is restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStability {
    mark: FileMark,
    ctime: i64,
    ctime_nsec: i64,
}

impl FileStability {
    fn of(stat: &Stat) -> Option<Self> {
        Some(Self {
            mark: FileMark::of(stat)?,
            ctime: stat.st_ctime as i64,
            ctime_nsec: stat.st_ctime_nsec as i64,
        })
    }
}

/// Buffer size for bounded hashing and plain-copy fallback: large enough for BLAKE3 SIMD lanes.
const IO_CHUNK: usize = 128 * 1024;

/// A verified host-owned file in `by-hash/`: regular, mode `0444`, `nlink == 1`, exact length and
/// hash matching its pin, and stable while read.
struct KeptFile {
    file: File,
    stability: FileStability,
}

/// Removes a staged temporary file inside `dir` on drop unless disarmed after `renameat`.
struct TempGuard<'a> {
    dir: &'a OwnedFd,
    name: Option<String>,
}

impl<'a> TempGuard<'a> {
    fn new(dir: &'a OwnedFd, name: String) -> Self {
        Self {
            dir,
            name: Some(name),
        }
    }

    fn name(&self) -> &str {
        self.name.as_deref().unwrap_or("")
    }

    fn disarm(&mut self) {
        self.name = None;
    }
}

impl Drop for TempGuard<'_> {
    fn drop(&mut self) {
        if let Some(name) = self.name.take() {
            let _ = unlinkat(self.dir, &name, AtFlags::empty());
        }
    }
}

/// A fresh host-created regular file staged inside its target directory, already verified on its
/// own inode for exact length and hash, made read-only (`0444`), and closed so no writable
/// descriptor remains. Only [`copy_verified_readonly_at`] constructs it, and [`publish`] is the
/// only way to rename it into place.
struct VerifiedCopy<'a> {
    guard: TempGuard<'a>,
    mark: FileMark,
}

impl VerifiedCopy<'_> {
    fn publish(mut self, dst_name: &OsStr) -> io::Result<FileMark> {
        renameat(self.guard.dir, self.guard.name(), self.guard.dir, dst_name)?;
        self.guard.disarm();
        Ok(self.mark)
    }
}

/// One attempt of a run that keeps checkpoints: its order, the names of its checkpoints, what it
/// was shown and left of them, and the file mark of each checkpoint when last kept or shown.
#[derive(Serialize, Deserialize)]
struct Keeping {
    order: Id,
    names: Vec<String>,
    kept: Kept,
    seen: BTreeMap<String, FileMark>,
}

/// What an attempt was shown of its run's checkpoints and the whole ones it left, each by its name in the run's folder,
/// its length and its hash, in the order they were kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub shown: Vec<FilePin>,
    pub left: Vec<FilePin>,
}

fn keeping_at(state: &Path, key: Id) -> PathBuf {
    kept_root(state).join("attempts").join(key.to_hex())
}

fn last_at(state: &Path, order: Id) -> PathBuf {
    kept_root(state).join("orders").join(order.to_hex())
}

fn read_form<T: for<'de> Deserialize<'de>>(at: &Path) -> Option<T> {
    decode_exact(&fs::read(at).ok()?)
}

/// Writes `bytes` at `at` whole or not at all: beside it first, then renamed onto it.
fn write_whole(at: &Path, bytes: &[u8]) -> io::Result<()> {
    let above = at.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(above)?;
    let beside = above.join(format!(
        ".{}.new",
        at.file_name().unwrap_or_default().to_string_lossy()
    ));
    fs::write(&beside, bytes)?;
    fs::rename(&beside, at)
}

/// Creates any parent folders of `rel` inside `base` without following a symlink, returning the
/// open parent directory descriptor and the final normal component name.
fn make_parents_no_symlink<'a>(base: &Path, rel: &'a Path) -> io::Result<(OwnedFd, &'a OsStr)> {
    let mut parts = Vec::new();
    for part in rel.components() {
        let Component::Normal(seg) = part else {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        };
        parts.push(seg);
    }
    let leaf = parts
        .pop()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let open_base = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let step = open_base | OFlags::NOFOLLOW;
    let mut dir = openat(CWD, base, open_base, Mode::empty())?;
    for seg in parts {
        match mkdirat(&dir, seg, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(e) => return Err(e.into()),
        }
        dir = openat(&dir, seg, step, Mode::empty())?;
    }
    Ok((dir, leaf))
}

/// Opens `state/train-kept/by-hash` without following symlinks below `state`, creating the two
/// directories when `create` is true.
fn open_kept_dir(state: &Path, create: bool) -> io::Result<OwnedFd> {
    let open_base = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let step = open_base | OFlags::NOFOLLOW;
    let mut dir = openat(CWD, state, open_base, Mode::empty())?;
    for seg in ["train-kept", "by-hash"] {
        if create {
            match mkdirat(&dir, seg, Mode::RWXU) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(e) => return Err(e.into()),
            }
        }
        dir = openat(&dir, seg, step, Mode::empty())?;
    }
    Ok(dir)
}

/// Creates a fresh regular temporary file inside `dir` with `O_CREAT | O_EXCL | O_NOFOLLOW` so no
/// existing file or symlink is ever opened and concurrent calls never share a temp name.
fn create_temp_at(dir: &OwnedFd, prefix: &str) -> io::Result<(String, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let create = OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(".{prefix}.{pid}.{seq}.new");
        match openat(dir, &name, create, Mode::RUSR | Mode::WUSR) {
            Ok(fd) => return Ok((name, File::from(fd))),
            Err(Errno::EXIST) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate unique temp file",
    ))
}

/// The hash and length of an already-opened file from its current offset, reading at most
/// `expected + 1` bytes so a growing file is spotted without reading past its expected end.
fn hash_bounded(file: &mut File, expected: u64) -> Option<(BlobHash, u64)> {
    let limit = expected.saturating_add(1);
    let buf_len = limit.min(IO_CHUNK as u64).max(1) as usize;
    let mut buf = vec![0u8; buf_len];
    let mut hasher = FileHasher::new();
    let mut total: u64 = 0;
    while total < limit {
        let want = (limit - total).min(buf.len() as u64) as usize;
        match file.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buf[..n]);
                total = total.saturating_add(n as u64);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some((BlobHash(hasher.finish()), total))
}

/// Attempts a copy-on-write clone from `src` into `dst` (a fresh host inode). Returns `true` only
/// when the kernel performed the clone.
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "sparc", target_arch = "sparc64"))
))]
fn try_clone_file(src: &File, dst: &File) -> bool {
    rustix::fs::ioctl_ficlone(dst, src).is_ok()
}

#[cfg(not(all(
    target_os = "linux",
    not(any(target_arch = "sparc", target_arch = "sparc64"))
)))]
fn try_clone_file(_src: &File, _dst: &File) -> bool {
    false
}

/// Copies at most `expected + 1` bytes from `src` (offset 0) into `dst` (offset 0), returning the
/// exact byte count copied so a source that grew past `expected` is bounded and detected.
fn copy_plain_bounded(src: &mut File, dst: &mut File, expected: u64) -> io::Result<u64> {
    src.seek(SeekFrom::Start(0))?;
    dst.seek(SeekFrom::Start(0))?;
    let limit = expected.saturating_add(1);
    let mut copied: u64 = 0;

    #[cfg(target_os = "linux")]
    {
        while copied < limit {
            let remaining = (limit - copied).min(usize::MAX as u64) as usize;
            let chunk = remaining.min(16 * 1024 * 1024);
            match rustix::fs::copy_file_range(&*src, None, &*dst, None, chunk) {
                Ok(0) => return Ok(copied),
                Ok(n) => copied = copied.saturating_add(n as u64),
                Err(Errno::INTR) => continue,
                Err(
                    Errno::XDEV
                    | Errno::INVAL
                    | Errno::NOSYS
                    | Errno::OPNOTSUPP
                    | Errno::PERM
                    | Errno::BADF,
                ) if copied == 0 => break,
                Err(e) => return Err(e.into()),
            }
        }
        if copied >= limit {
            return Ok(copied);
        }
    }

    let buf_len = limit.min(IO_CHUNK as u64).max(1) as usize;
    let mut buf = vec![0u8; buf_len];
    while copied < limit {
        let want = (limit - copied).min(buf.len() as u64) as usize;
        match src.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => {
                dst.write_all(&buf[..n])?;
                copied = copied.saturating_add(n as u64);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(copied)
}

/// Copies (or copy-on-write clones where supported) strictly from the already-opened descriptor
/// `src` into a fresh host-created regular file in `dst_dir`, verifies `src` stayed unchanged
/// under the copy and that the new host file itself has length `pin.bytes` and hash `pin.hash`,
/// makes that host file read-only (`0444`), and closes it ready to rename into place.
fn copy_verified_readonly_at<'a>(
    src: &mut File,
    src_before: FileStability,
    pin: &FilePin,
    dst_dir: &'a OwnedFd,
    temp_prefix: &str,
) -> io::Result<Option<VerifiedCopy<'a>>> {
    let (beside_name, mut dst) = create_temp_at(dst_dir, temp_prefix)?;
    let guard = TempGuard::new(dst_dir, beside_name);

    if FileStability::of(&fstat(&*src)?) != Some(src_before) {
        return Ok(None);
    }

    #[cfg(test)]
    test_hooks::fire_copy(temp_prefix);

    if try_clone_file(src, &dst) {
        let cloned_stat = fstat(&dst)?;
        if FileType::from_raw_mode(cloned_stat.st_mode as _) != FileType::RegularFile
            || cloned_stat.st_nlink != 1
            || u64::try_from(cloned_stat.st_size).ok() != Some(pin.bytes)
        {
            return Ok(None);
        }
    } else {
        let copied = copy_plain_bounded(src, &mut dst, pin.bytes)?;
        if copied != pin.bytes {
            return Ok(None);
        }
    }

    let src_unchanged = FileStability::of(&fstat(&*src)?) == Some(src_before);
    let dst_after_write = fstat(&dst)?;
    let Some(dst_stability) = FileStability::of(&dst_after_write) else {
        return Ok(None);
    };
    if FileType::from_raw_mode(dst_after_write.st_mode as _) != FileType::RegularFile
        || (dst_stability.mark.dev, dst_stability.mark.ino)
            == (src_before.mark.dev, src_before.mark.ino)
        || dst_after_write.st_nlink != 1
        || dst_stability.mark.len != pin.bytes
    {
        return Ok(None);
    }

    dst.seek(SeekFrom::Start(0))?;
    let Some((actual_hash, actual_bytes)) = hash_bounded(&mut dst, pin.bytes) else {
        return Ok(None);
    };
    if !src_unchanged || (actual_hash, actual_bytes) != (pin.hash, pin.bytes) {
        return Ok(None);
    }

    let dst_after_hash = fstat(&dst)?;
    if FileStability::of(&dst_after_hash) != Some(dst_stability) || dst_after_hash.st_nlink != 1 {
        return Ok(None);
    }

    dst.set_permissions(fs::Permissions::from_mode(0o444))?;
    let placed_stat = fstat(&dst)?;
    if (placed_stat.st_mode as u32 & 0o777) != 0o444 || placed_stat.st_nlink != 1 {
        return Ok(None);
    }
    let Some(mark) = FileMark::of(&placed_stat) else {
        return Ok(None);
    };
    drop(dst);
    Ok(Some(VerifiedCopy { guard, mark }))
}

/// Opens a kept checkpoint in `by-hash/` without following symlinks and verifies it is a host-made
/// read-only (`0444`), unlinked (`nlink == 1`) regular file whose bytes and length match `pin`
/// without changing while read.
fn is_sealed_kept(stat: &Stat) -> bool {
    (stat.st_mode as u32 & 0o777) == 0o444 && stat.st_nlink == 1
}

fn open_kept(state: &Path, pin: &FilePin) -> Option<KeptFile> {
    let dir = open_kept_dir(state, false).ok()?;
    let (mut file, stat) = open_regular_at(&dir, OsStr::new(&pin.hash.to_hex()))?;
    if !is_sealed_kept(&stat) {
        return None;
    }
    let before = FileStability::of(&stat)?;
    if before.mark.len != pin.bytes {
        return None;
    }
    if hash_bounded(&mut file, pin.bytes) != Some((pin.hash, pin.bytes)) {
        return None;
    }
    let after = fstat(&file).ok()?;
    if !is_sealed_kept(&after) {
        return None;
    }
    (FileStability::of(&after) == Some(before)).then_some(KeptFile {
        file,
        stability: before,
    })
}

/// Before an attempt of a run that names checkpoints is launched: its folder `scratch` is shown,
/// as a fresh verified read-only (`0444`) copy under its name (never a link into `by-hash/`), the
/// last whole checkpoint kept of its order for each name (one whose kept bytes no longer hold its
/// hash or fail verification under the copy is not shown), and the scope notes what it showed. Any
/// other attempt, nothing.
///
/// A judged run that goes on from a checkpoint an earlier run kept is shown that one under its name, until its own
/// order kept one under it, as a copy of the kept one as every shown checkpoint is. One that is not kept here starts
/// nothing. Every attempt of a training run is watched on its cards from here on ([`look_at_cards`]).
pub(super) fn before_launch(
    state: &Path,
    scratch: &Path,
    order: Id,
    key: Id,
    ask: &ScopeLaunch,
) -> io::Result<()> {
    if ask.scope_form == TRAINER_SCOPE || ask.scope_form == JUDGED_SCOPE {
        write_whole(&cards_at(state, key), &encode(&OnTheCards::default()))?;
    }
    let Some((names, from)) = checkpoints_of(ask) else {
        return Ok(());
    };
    let mut last: Vec<FilePin> = read_form(&last_at(state, order)).unwrap_or_default();
    if let Some(from) = from.filter(|from| !last.iter().any(|pin| pin.name == from.name)) {
        let Some(pin) = kept_by_hash(state, from) else {
            let why = "the checkpoint the run goes on from is not kept on this machine";
            return Err(io::Error::new(io::ErrorKind::NotFound, why));
        };
        last.push(pin);
    }
    let mut shown = Vec::new();
    let mut seen = BTreeMap::new();
    for pin in last.into_iter().filter(|pin| names.contains(&pin.name)) {
        if !is_plain(Path::new(&pin.name)) {
            continue;
        }
        let Some(mut kept) = open_kept(state, &pin) else {
            continue;
        };
        let (dst_dir, leaf) = make_parents_no_symlink(scratch, Path::new(&pin.name))?;
        let _ = unlinkat(&dst_dir, leaf, AtFlags::empty());
        let Some(verified) =
            copy_verified_readonly_at(&mut kept.file, kept.stability, &pin, &dst_dir, "ckpt")?
        else {
            continue;
        };
        let mark = verified.publish(leaf)?;
        seen.insert(pin.name.clone(), mark);
        shown.push(pin);
    }
    let keeping = Keeping {
        order,
        names,
        kept: Kept {
            shown,
            left: Vec::new(),
        },
        seen,
    };
    write_whole(&keeping_at(state, key), &encode(&keeping))
}

/// The checkpoint a judged run goes on from as a pin, when this scope keeps it: by its hash, a whole host-made one
/// ([`open_kept`]), its length read where it is kept.
fn kept_by_hash(state: &Path, from: GoOnFrom) -> Option<FilePin> {
    let dir = open_kept_dir(state, false).ok()?;
    let (_, stat) = open_regular_at(&dir, OsStr::new(&from.hash.to_hex()))?;
    let pin = FilePin {
        name: from.name,
        bytes: u64::try_from(stat.st_size).ok()?,
        hash: from.hash,
    };
    open_kept(state, &pin).map(|_| pin)
}

/// The names of the checkpoints of a trainer's workload whose start names some, and the checkpoint a judged one goes on
/// from.
fn checkpoints_of(ask: &ScopeLaunch) -> Option<(Vec<String>, Option<GoOnFrom>)> {
    let (on_disk, from) = if ask.scope_form == TRAINER_SCOPE {
        let named = BuiltSpec::read(&ask.spec)?.spec;
        (named.on_disk?, None)
    } else if ask.scope_form == JUDGED_SCOPE {
        let named: JudgedSpec = decode_exact(&ask.spec)?;
        (named.on_disk?, named.judging.from)
    } else {
        return None;
    };
    let OnDisk { checkpoints, .. } = on_disk;
    (!checkpoints.is_empty()).then_some((checkpoints, from))
}

/// Keeps, while the attempt `key` runs, each whole checkpoint that stands in its folder under one
/// of its run's names and is not kept yet for it: copied (or copy-on-write cloned where supported)
/// from the already-opened descriptor into a fresh host-made read-only (`0444`) file in `by-hash/`
/// whose length and hash are verified on that file before renaming into place. A file reached
/// through any symlink component, under any other name, or half-written beside its name is never
/// kept. One that has the length and modified time already kept is not read again. One that
/// changes while it is read or copied is not kept at that look and is looked at again later.
/// `None`: the attempt keeps no checkpoints.
pub(super) fn keep(state: &Path, scratch_root: &Path, key: Id) -> Option<Kept> {
    let at = keeping_at(state, key);
    let mut keeping: Keeping = read_form(&at)?;
    let folder = scratch_root.join(key.to_hex());
    let mut changed = false;
    for name in keeping.names.clone() {
        let Some((dir, leaf, before)) = probe_checkpoint(&folder, &name) else {
            continue;
        };
        if keeping.seen.get(&name) == Some(&before) {
            continue;
        }
        let Some((mut file, stability, pin)) = open_whole(&dir, leaf, before, &name) else {
            continue;
        };
        let Kept { shown, left } = &keeping.kept;
        let latest = left
            .iter()
            .rev()
            .chain(shown)
            .find(|kept| kept.name == name);
        if latest.is_some_and(|kept| kept.hash == pin.hash) {
            keeping.seen.insert(name, before);
            changed = true;
            continue;
        }
        if store(state, &mut file, stability, &pin).is_none() {
            continue;
        }
        keeping.seen.insert(name.clone(), before);
        keeping.kept.left.push(pin.clone());
        let last_of_order = last_at(state, keeping.order);
        let mut last: Vec<FilePin> = read_form(&last_of_order).unwrap_or_default();
        last.retain(|kept| kept.name != name);
        last.push(pin);
        write_whole(&last_of_order, &encode(&last)).ok()?;
        changed = true;
    }
    if changed {
        write_whole(&at, &encode(&keeping)).ok()?;
    }
    Some(keeping.kept)
}

/// Walks `name` below `folder` without following any symlink component and judges the leaf entry
/// without opening it, returning its open parent directory, leaf name and file mark when it is a
/// regular file.
fn probe_checkpoint<'a>(folder: &Path, name: &'a str) -> Option<(OwnedFd, &'a OsStr, FileMark)> {
    let (dir, leaf) = walk_no_symlink(folder, Path::new(name))?;
    let stat = statat(&dir, leaf, AtFlags::SYMLINK_NOFOLLOW).ok()?;
    if FileType::from_raw_mode(stat.st_mode as _) != FileType::RegularFile {
        return None;
    }
    Some((dir, leaf, FileMark::of(&stat)?))
}

/// Opens `leaf` directly inside `dir` without following a symlink, confirms the opened descriptor
/// matches `before`, hashes it from that descriptor and confirms it did not change while read.
fn open_whole(
    dir: &OwnedFd,
    leaf: &OsStr,
    before: FileMark,
    name: &str,
) -> Option<(File, FileStability, FilePin)> {
    let (mut file, opened_stat) = open_regular_at(dir, leaf)?;
    let stability = FileStability::of(&opened_stat)?;
    if stability.mark != before {
        return None;
    }
    #[cfg(test)]
    test_hooks::fire_open_whole();
    let (hash, bytes) = hash_bounded(&mut file, before.len)?;
    let after_fd = fstat(&file).ok().and_then(|s| FileStability::of(&s))?;
    let after_dir = statat(dir, leaf, AtFlags::SYMLINK_NOFOLLOW)
        .ok()
        .filter(|s| FileType::from_raw_mode(s.st_mode as _) == FileType::RegularFile)
        .and_then(|s| FileStability::of(&s))?;
    (after_fd == stability && after_dir == stability && bytes == before.len).then(|| {
        (
            file,
            stability,
            FilePin {
                name: name.to_string(),
                bytes,
                hash,
            },
        )
    })
}

/// Keeps the already-opened file `opened` (judged as `before`) by the hash of `pin`: reuses an
/// existing verified host-made read-only entry in `by-hash/` when one already holds `pin`, or
/// copies (or copy-on-write clones where supported) from `opened` into a fresh host-made read-only
/// (`0444`) file, verifies length and hash on that file, and renames it into place. Never
/// hard-links a unit's inode.
fn store(state: &Path, opened: &mut File, before: FileStability, pin: &FilePin) -> Option<()> {
    if open_kept(state, pin).is_some() {
        return Some(());
    }
    let by_hash_dir = open_kept_dir(state, true).ok()?;
    let final_name = pin.hash.to_hex();
    let verified = copy_verified_readonly_at(opened, before, pin, &by_hash_dir, "kept").ok()??;
    verified.publish(OsStr::new(&final_name)).ok()?;
    Some(())
}

/// Once the attempt `key` ended: its last whole checkpoints are kept, and the hash of the latest whole one it left, or
/// was shown, is what its end names. `None` when it keeps none, or has none.
pub(super) fn at_end(state: &Path, scratch_root: &Path, key: Id) -> Option<BlobHash> {
    let kept = keep(state, scratch_root, key)?;
    let latest = kept.left.last().or(kept.shown.last());
    latest.map(|pin| pin.hash)
}

/// How often the scope looks at most at the cards one attempt is on: the cards' tool is a program of its own.
const LOOK_EVERY_MS: u64 = 1_000;

/// What the scope saw of the cards one attempt of a training run was on: how many looks found it on a card, whether a
/// look found another process on a card it was on, and when it looked last (by the scope's clock).
#[derive(Default, Serialize, Deserialize)]
struct OnTheCards {
    looks: u32,
    shared: bool,
    last: Option<u64>,
}

fn cards_at(state: &Path, key: Id) -> PathBuf {
    state.join("train-cards").join(key.to_hex())
}

/// While the attempt `key` of a training run runs: looks, once in [`LOOK_EVERY_MS`] at most, whether it holds its card
/// alone, and notes what the look saw. A look that cannot tell notes nothing. Any other attempt, nothing.
pub(super) fn look_at_cards(state: &Path, key: Id, now_ms: u64, watch: &CardWatch) {
    let at = cards_at(state, key);
    let Some(mut cards) = read_form::<OnTheCards>(&at) else {
        return;
    };
    if cards
        .last
        .is_some_and(|last| now_ms < last.saturating_add(LOOK_EVERY_MS))
    {
        return;
    }
    cards.last = Some(now_ms);
    if let Some(alone) = watch.alone(key) {
        cards.looks = cards.looks.saturating_add(1);
        cards.shared |= !alone;
    }
    let _ = write_whole(&at, &encode(&cards));
}

/// The port `train.cards`, filled by this scope: whether the attempts a run's take names held their cards alone, as
/// this scope's looks saw them. One look that saw another process on a card is `Some(false)`; every attempt looked at
/// and found alone is `Some(true)`; anything less (an attempt never looked at, or not this scope's) is `None`.
pub(super) struct CardsPort {
    state: PathBuf,
}

impl CardsPort {
    pub(super) fn at(state: PathBuf) -> CardsPort {
        CardsPort { state }
    }
}

impl LocalPort for CardsPort {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        if *operation != CARDS_ALONE {
            let why = format!("{CARDS} has no operation {operation} here");
            return Err(Refusal::new(NOT_AVAILABLE_HERE, why));
        }
        let ask: CardsAsk = decode_exact(request)
            .ok_or_else(|| Refusal::new(INPUT_UNREADABLE, "the request is no list of attempts"))?;
        let looked: Vec<Option<OnTheCards>> = ask
            .attempts
            .iter()
            .map(|key| read_form(&cards_at(&self.state, *key)))
            .collect();
        let shared = looked.iter().flatten().any(|cards| cards.shared);
        let seen = |cards: &Option<OnTheCards>| cards.as_ref().is_some_and(|cards| cards.looks > 0);
        let alone = if shared {
            Some(false)
        } else if !looked.is_empty() && looked.iter().all(seen) {
            Some(true)
        } else {
            None
        };
        Ok(encode(&CardsSeen { alone }))
    }
}

#[cfg(test)]
mod test_hooks {
    use std::cell::RefCell;

    thread_local! {
        static ON_COPY: RefCell<Option<(&'static str, Box<dyn FnOnce()>)>> =
            const { RefCell::new(None) };
        static ON_OPEN_WHOLE: RefCell<Option<Box<dyn FnOnce()>>> =
            const { RefCell::new(None) };
    }

    pub(in super::super) struct CopyHookGuard;

    impl Drop for CopyHookGuard {
        fn drop(&mut self) {
            ON_COPY.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }

    pub(in super::super) fn on_next_copy(
        target: &'static str,
        hook: impl FnOnce() + 'static,
    ) -> CopyHookGuard {
        ON_COPY.with(|slot| {
            *slot.borrow_mut() = Some((target, Box::new(hook)));
        });
        CopyHookGuard
    }

    pub(super) fn fire_copy(target: &str) {
        let hook = ON_COPY.with(|slot| {
            let mut guard = slot.borrow_mut();
            if guard.as_ref().is_some_and(|(want, _)| *want == target) {
                guard.take().map(|(_, f)| f)
            } else {
                None
            }
        });
        if let Some(f) = hook {
            f();
        }
    }

    pub(in super::super) struct OpenWholeHookGuard;

    impl Drop for OpenWholeHookGuard {
        fn drop(&mut self) {
            ON_OPEN_WHOLE.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }

    pub(in super::super) fn on_next_open_whole(
        hook: impl FnOnce() + 'static,
    ) -> OpenWholeHookGuard {
        ON_OPEN_WHOLE.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(hook));
        });
        OpenWholeHookGuard
    }

    pub(super) fn fire_open_whole() {
        let hook = ON_OPEN_WHOLE.with(|slot| slot.borrow_mut().take());
        if let Some(f) = hook {
            f();
        }
    }
}

#[cfg(test)]
pub(super) use test_hooks::{on_next_copy, on_next_open_whole};
