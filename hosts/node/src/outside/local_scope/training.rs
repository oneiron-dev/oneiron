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

use super::{UNIT, UnitSpec, decode_exact, encode, read_regular_bytes};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_pack_api::ContentHash;
use core_rows::store::BlobHash;
use pack_gpu_jobs::forms::ScopeLaunch;
use pack_gpu_jobs::words::INVALID_BINDING;
use pack_model_training::forms::skills::SKILL_FILE;
use pack_model_training::forms::{Base, PinnedPlan, TRAINER_SCOPE, TrainerSpec};
use pack_model_training::pure::spec_of_plan;
use pack_skills::content_hash;
use pack_skills::forms::FilePart;
use std::collections::BTreeMap;
use std::fs;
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
    let named: TrainerSpec = decode_exact(&ask.spec)
        .ok_or_else(|| invalid("WorkloadPin.spec is not a canonical TrainerSpec"))?;
    let Some(pinned) = named.plan else {
        return Err(invalid(
            "a trainer's workload runs here only by a plan its run pinned",
        ));
    };
    let rows = named.training.0;
    if spec_of_plan(&rows, &pinned) != named.spec {
        return Err(invalid("TrainerSpec.spec is not made from its own plan"));
    }
    let stage = stage(named.spec);
    let inputs = staged(mirror, &stage.join(FOLDER), rows, &pinned)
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
    ask.args = pinned.plan.argv;
    Ok(ask)
}

/// Every file of the run's `folder` by its path in the mirror, with the hash the run pinned it by; `None` when the
/// folder's other files are not, all together, the program the run pinned. The launch's own check reads each file
/// against its hash.
fn staged(
    mirror: &Path,
    folder: &Path,
    rows: BlobHash,
    pinned: &PinnedPlan,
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
