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

use super::{UNIT, UnitSpec, decode_exact, encode, read_regular_bytes};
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
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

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

/// One attempt of a run that keeps checkpoints: its order, the names of its checkpoints, and what it was shown and
/// left of them.
#[derive(Serialize, Deserialize)]
struct Keeping {
    order: Id,
    names: Vec<String>,
    kept: Kept,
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
    for pin in last.into_iter().filter(|pin| names.contains(&pin.name)) {
        let kept = kept_at(state, &pin.hash);
        if hash_of(&kept) != Some((pin.hash, pin.bytes)) {
            continue;
        }
        let at = scratch.join(&pin.name);
        if let Some(above) = at.parent() {
            fs::create_dir_all(above)?;
        }
        let _ = fs::remove_file(&at);
        if fs::hard_link(&kept, &at).is_err() {
            fs::copy(&kept, &at)?;
        }
        fs::set_permissions(&at, fs::Permissions::from_mode(0o444))?;
        shown.push(pin);
    }
    let keeping = Keeping {
        order,
        names,
        kept: Kept {
            shown,
            left: Vec::new(),
        },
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
/// and is not kept yet for it: by its hash, linked when it can be and copied when not, and read again where it is kept.
/// A file under any other name, a half-written one beside its name too, is never kept. One that changes while it is
/// read is not whole: it is looked at again at the next look. `None`: the attempt keeps no checkpoints.
pub(super) fn keep(state: &Path, scratch_root: &Path, key: Id) -> Option<Kept> {
    let at = keeping_at(state, key);
    let mut keeping: Keeping = read_form(&at)?;
    let folder = scratch_root.join(key.to_hex());
    let mut changed = false;
    for name in keeping.names.clone() {
        let Some(pin) = whole(&folder.join(&name), &name) else {
            continue;
        };
        let Kept { shown, left } = &keeping.kept;
        let latest = left
            .iter()
            .rev()
            .chain(shown)
            .find(|kept| kept.name == name);
        if latest.is_some_and(|kept| kept.hash == pin.hash) {
            continue;
        }
        if store(state, &folder.join(&name), &pin).is_none() {
            continue;
        }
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

/// The checkpoint that stands at `at`, when it is a plain file that did not change while it was read.
fn whole(at: &Path, name: &str) -> Option<FilePin> {
    let mark = |meta: &fs::Metadata| {
        (
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
        )
    };
    let before = fs::symlink_metadata(at)
        .ok()
        .filter(fs::Metadata::is_file)?;
    let (hash, bytes) = hash_of(at)?;
    let after = fs::symlink_metadata(at).ok()?;
    (mark(&before) == mark(&after) && bytes == before.len()).then(|| FilePin {
        name: name.to_string(),
        bytes,
        hash,
    })
}

/// Keeps the file at `from` by the hash of `pin`: linked, or copied, and read again where it is kept.
fn store(state: &Path, from: &Path, pin: &FilePin) -> Option<()> {
    let at = kept_at(state, &pin.hash);
    if hash_of(&at) == Some((pin.hash, pin.bytes)) {
        return Some(());
    }
    let above = at.parent()?;
    fs::create_dir_all(above).ok()?;
    let beside = above.join(format!(".{}.new", pin.hash.to_hex()));
    let _ = fs::remove_file(&beside);
    if fs::hard_link(from, &beside).is_err() {
        fs::copy(from, &beside).ok()?;
    }
    if hash_of(&beside) != Some((pin.hash, pin.bytes)) {
        let _ = fs::remove_file(&beside);
        return None;
    }
    fs::rename(&beside, &at).ok()?;
    fs::set_permissions(&at, fs::Permissions::from_mode(0o444)).ok()
}

/// Once the attempt `key` ended: its last whole checkpoints are kept, and the hash of the latest whole one it left, or
/// was shown, is what its end names. `None` when it keeps none, or has none.
pub(super) fn at_end(state: &Path, scratch_root: &Path, key: Id) -> Option<BlobHash> {
    let kept = keep(state, scratch_root, key)?;
    let latest = kept.left.last().or(kept.shown.last());
    latest.map(|pin| pin.hash)
}
