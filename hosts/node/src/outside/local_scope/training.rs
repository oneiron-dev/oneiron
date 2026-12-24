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

use super::{
    UNIT, UnitSpec, decode_exact, encode, is_plain, open_regular_at, read_regular_bytes,
    walk_no_symlink,
};
use core_base::fingerprint::{FileHasher, Id};
use core_base::register::Refusal;
use core_pack_api::ContentHash;
use core_rows::store::BlobHash;
use pack_gpu_jobs::forms::ScopeLaunch;
use pack_gpu_jobs::words::INVALID_BINDING;
use pack_model_training::forms::skills::SKILL_FILE;
use pack_model_training::forms::{
    Base, BuiltSpec, DiskData, FilePin, OnDisk, PinnedPlan, PinnedStep, TRAINER_SCOPE, step_exit,
    step_log,
};
use pack_model_training::pure::spec_of_built;
use pack_model_training::words::DATA_CHANGED;
use pack_skills::content_hash;
use pack_skills::forms::FilePart;
use rustix::fs::{
    AtFlags, CWD, FileType, Mode, OFlags, Stat, fstat, linkat, mkdirat, openat, renameat, statat,
    unlinkat,
};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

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

/// `ask` as a unit of this scope when it is a trainer's workload; any other, as it came.
pub(super) fn unit(mirror: &Path, ask: &ScopeLaunch) -> Result<ScopeLaunch, Refusal> {
    let mut ask = ask.clone();
    if ask.scope_form != TRAINER_SCOPE {
        return Ok(ask);
    }
    let invalid = |why: &str| Refusal::new(INVALID_BINDING, why);
    let BuiltSpec { spec: named, build } = BuiltSpec::read(&ask.spec)
        .ok_or_else(|| invalid("WorkloadPin.spec is not a canonical TrainerSpec"))?;
    let Some(pinned) = named.plan else {
        return Err(invalid(
            "a trainer's workload runs here only by a plan its run pinned",
        ));
    };
    let rows = named.training.0;
    if spec_of_built(&rows, &pinned, named.on_disk.as_ref(), &build) != named.spec {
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
    let inputs = staged(
        mirror,
        &stage.join(FOLDER),
        rows,
        &pinned,
        (data, served.as_slice()),
    )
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

/// Every file of the run's `folder` by its path in the mirror, with the hash the run pinned it by (the outputs of each
/// build step the cache served among them); `None` when the folder's other files are not, all together, the program
/// the run pinned. The launch's own check reads each file against its hash.
fn staged(
    mirror: &Path,
    folder: &Path,
    rows: BlobHash,
    pinned: &PinnedPlan,
    (data, served): (Option<&DiskData>, &[&FilePin]),
) -> Option<Vec<(String, ContentHash)>> {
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
    if content_hash(&text, &files) != pinned.program.hash {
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
/// inode, length and modified time. Change time is omitted because hard-linking into `by-hash/`
/// updates `ctime` without changing the file's bytes.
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

/// Hard-links an already-opened file descriptor into `dir/name` without re-resolving any unit path.
#[cfg(target_os = "linux")]
fn link_opened(opened: &File, dir: &OwnedFd, name: &OsStr) -> io::Result<()> {
    let fd_path = format!("/proc/self/fd/{}", opened.as_raw_fd());
    linkat(CWD, &fd_path, dir, name, AtFlags::SYMLINK_FOLLOW)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn link_opened(_opened: &File, _dir: &OwnedFd, _name: &OsStr) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// The hash and length of an already-opened file, reading at most `expected + 1` bytes so a
/// growing file is spotted without reading past its expected end.
fn hash_bounded(file: &mut File, expected: u64) -> Option<(BlobHash, u64)> {
    let mut limited = (&mut *file).take(expected.saturating_add(1));
    let mut hasher = FileHasher::new();
    let bytes = io::copy(&mut limited, &mut hasher).ok()?;
    Some((BlobHash(hasher.finish()), bytes))
}

/// Opens a kept checkpoint in `by-hash/` without following symlinks and verifies its bytes and
/// length match `pin` without changing while read.
fn open_kept(state: &Path, pin: &FilePin) -> Option<(File, Stat)> {
    let by_hash = kept_root(state).join("by-hash");
    let dir = openat(
        CWD,
        &by_hash,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let (mut file, stat) = open_regular_at(&dir, OsStr::new(&pin.hash.to_hex()))?;
    let before = FileMark::of(&stat)?;
    if before.len != pin.bytes {
        return None;
    }
    if hash_bounded(&mut file, pin.bytes) != Some((pin.hash, pin.bytes)) {
        return None;
    }
    (FileMark::of(&fstat(&file).ok()?) == Some(before)).then_some((file, stat))
}

/// Before an attempt of a run that names checkpoints is launched: its folder `scratch` is shown, read only and under
/// its name, the last whole checkpoint kept of its order for each name (one whose kept bytes no longer have its hash is
/// not shown), and the scope notes what it showed. Any other attempt, nothing.
pub(super) fn before_launch(
    state: &Path,
    scratch: &Path,
    order: Id,
    key: Id,
    ask: &ScopeLaunch,
) -> io::Result<()> {
    let Some(names) = checkpoints_of(ask) else {
        return Ok(());
    };
    let last: Vec<FilePin> = read_form(&last_at(state, order)).unwrap_or_default();
    let mut shown = Vec::new();
    let mut seen = BTreeMap::new();
    for pin in last.into_iter().filter(|pin| names.contains(&pin.name)) {
        if !is_plain(Path::new(&pin.name)) {
            continue;
        }
        let Some((mut src, src_stat)) = open_kept(state, &pin) else {
            continue;
        };
        let (dst_dir, leaf) = make_parents_no_symlink(scratch, Path::new(&pin.name))?;
        let _ = unlinkat(&dst_dir, leaf, AtFlags::empty());
        // Hard-link only when the kept inode is already mode 0444 so we never change the mode of a
        // shared inode; otherwise copy into a fresh read-only file in this attempt's scratch.
        let placed_mark = if (src_stat.st_mode as u32 & 0o777) == 0o444
            && link_opened(&src, &dst_dir, leaf).is_ok()
        {
            FileMark::of(&src_stat)
        } else {
            src.seek(SeekFrom::Start(0))?;
            let create =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let mut dst = File::from(openat(&dst_dir, leaf, create, Mode::RUSR | Mode::WUSR)?);
            io::copy(&mut src, &mut dst)?;
            dst.set_permissions(fs::Permissions::from_mode(0o444))?;
            FileMark::of(&fstat(&dst)?)
        };
        if let Some(mark) = placed_mark {
            seen.insert(pin.name.clone(), mark);
        }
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

/// The names of the checkpoints of a trainer's workload whose start names some.
fn checkpoints_of(ask: &ScopeLaunch) -> Option<Vec<String>> {
    if ask.scope_form != TRAINER_SCOPE {
        return None;
    }
    let named = BuiltSpec::read(&ask.spec)?.spec;
    let OnDisk { checkpoints, .. } = named.on_disk?;
    (!checkpoints.is_empty()).then_some(checkpoints)
}

/// Keeps, while the attempt `key` runs, each whole checkpoint that stands in its folder under one of its run's names
/// and is not kept yet for it: by its hash, linked from the opened descriptor when it can be and copied from it when
/// not, and read again where it is kept. A file reached through any symlink component, under any other name, or
/// half-written beside its name is never kept. One that has the length and modified time already kept is not read
/// again. One that changes while it is read is not whole: it is looked at again at the next look. `None`: the attempt
/// keeps no checkpoints.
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
        let Some((mut file, pin)) = open_whole(&dir, leaf, before, &name) else {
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
        if store(state, &mut file, before, &pin).is_none() {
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
) -> Option<(File, FilePin)> {
    let (mut file, opened_stat) = open_regular_at(dir, leaf)?;
    if FileMark::of(&opened_stat) != Some(before) {
        return None;
    }
    let (hash, bytes) = hash_bounded(&mut file, before.len)?;
    let after_fd = fstat(&file).ok().and_then(|s| FileMark::of(&s))?;
    let after_dir = statat(dir, leaf, AtFlags::SYMLINK_NOFOLLOW)
        .ok()
        .filter(|s| FileType::from_raw_mode(s.st_mode as _) == FileType::RegularFile)
        .and_then(|s| FileMark::of(&s))?;
    (after_fd == before && after_dir == before && bytes == before.len).then(|| {
        (
            file,
            FilePin {
                name: name.to_string(),
                bytes,
                hash,
            },
        )
    })
}

/// Keeps the already-opened file `opened` (judged as `before`) by the hash of `pin`: hard-linked
/// from the opened descriptor when possible (leaving the shared inode's mode untouched), or copied
/// from that descriptor into a fresh read-only (`0444`) file when linking fails; read again where
/// it is kept before renaming into place.
fn store(state: &Path, opened: &mut File, before: FileMark, pin: &FilePin) -> Option<()> {
    if open_kept(state, pin).is_some() {
        return Some(());
    }
    let by_hash = kept_root(state).join("by-hash");
    fs::create_dir_all(&by_hash).ok()?;
    let by_hash_dir = openat(
        CWD,
        &by_hash,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let final_name = pin.hash.to_hex();
    let beside_name = format!(".{final_name}.new");
    let _ = unlinkat(&by_hash_dir, &beside_name, AtFlags::empty());

    let linked = link_opened(opened, &by_hash_dir, OsStr::new(&beside_name)).is_ok();
    let stored = if linked {
        // Re-verify the linked inode where it is kept, and never change the mode of a shared inode.
        (|| -> Option<()> {
            let (mut check, stat) = open_regular_at(&by_hash_dir, OsStr::new(&beside_name))?;
            if FileMark::of(&stat) != Some(before) {
                return None;
            }
            if hash_bounded(&mut check, pin.bytes) != Some((pin.hash, pin.bytes)) {
                return None;
            }
            (FileMark::of(&fstat(&check).ok()?) == Some(before)).then_some(())
        })()
    } else {
        // Copy strictly from the already-opened descriptor (never from the path) into a fresh
        // inode whose mode is ours to set read-only.
        (|| -> Option<()> {
            opened.seek(SeekFrom::Start(0)).ok()?;
            let create =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let mut dst = File::from(
                openat(&by_hash_dir, &beside_name, create, Mode::RUSR | Mode::WUSR).ok()?,
            );
            let copied = {
                let mut limited = (&mut *opened).take(before.len.saturating_add(1));
                io::copy(&mut limited, &mut dst).ok()?
            };
            if copied != pin.bytes || FileMark::of(&fstat(opened).ok()?) != Some(before) {
                return None;
            }
            dst.flush().ok()?;
            let (mut check, _) = open_regular_at(&by_hash_dir, OsStr::new(&beside_name))?;
            if hash_bounded(&mut check, pin.bytes) != Some((pin.hash, pin.bytes)) {
                return None;
            }
            dst.set_permissions(fs::Permissions::from_mode(0o444))
                .ok()?;
            Some(())
        })()
    };

    if stored.is_none() {
        let _ = unlinkat(&by_hash_dir, &beside_name, AtFlags::empty());
        return None;
    }
    if renameat(&by_hash_dir, &beside_name, &by_hash_dir, &final_name).is_err() {
        let _ = unlinkat(&by_hash_dir, &beside_name, AtFlags::empty());
        return None;
    }
    Some(())
}

/// Once the attempt `key` ended: its last whole checkpoints are kept, and the hash of the latest whole one it left, or
/// was shown, is what its end names. `None` when it keeps none, or has none.
pub(super) fn at_end(state: &Path, scratch_root: &Path, key: Id) -> Option<BlobHash> {
    let kept = keep(state, scratch_root, key)?;
    let latest = kept.left.last().or(kept.shown.last());
    latest.map(|pin| pin.hash)
}
