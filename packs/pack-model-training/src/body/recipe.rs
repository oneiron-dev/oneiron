//! A start by a skill's version. The version is read with `skills.get` and its content hash is the run's recipe; its
//! own files are the program, or those of a second version the caller names beside a skill that is a text alone. What
//! the caller chose is checked and pinned as one plan ([`PinnedPlan`]) before anything is dispatched. Every later act
//! goes by the plan in the run's receipt and never by the version of the moment.

use super::{TrainBody, build, decode, nested, refuse};
use crate::forms::{
    Base, BuildStep, BuiltSpec, Destination, FETCH_NETWORK, FilePin, Layout, OnDisk,
    PinDispatchArgs, PinnedPlan, PinnedStep, PinnedVersion, RunRow, RunsOn, Selected, SkillStart,
    StartPlan, TrainerSpec, gpu, request_of, skills,
};
use crate::{formats, pure, skills as skill_names, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{Answer, CoreCalls, InnerCall};
use std::collections::BTreeSet;

/// The most words a command has and the most bytes they take together. A workload of `gpu-jobs` holds 64 arguments of
/// 4,096 bytes, and names the run's inputs after the command ([`arguments`]).
const ARGV_MAX: usize = 48;
const ARGV_BYTES_MAX: usize = 2_048;
/// The most bytes of training settings one plan holds: they lie in the run's row.
const SETTINGS_BYTES_MAX: usize = 64 << 10;
/// The most places one plan names.
const PLACES_MAX: usize = 64;
/// The model's name in the arguments of a run from scratch.
const SCRATCH: &str = "scratch";
/// The most files of a training part on the machine's disk one plan names, the most checkpoints, and the longest
/// public place: all of it is pinned beside the plan, in a row beside the run's and in its workload.
const DISK_FILES_MAX: usize = 1_024;
const CHECKPOINTS_MAX: usize = 16;
const PLACE_BYTES_MAX: usize = 2_048;

/// The plan a run pinned; `None` for a run started by a recipe's name.
pub(super) fn plan_of(body: &RunRow) -> Option<&PinnedPlan> {
    body.receipt.as_ref()?.launch.plan.as_ref()
}

/// The machines a run's order may be placed on: those its plan names, or any.
pub(super) fn limits_of(body: &RunRow) -> gpu::Limits {
    let named = plan_of(body).and_then(|pinned| machines(&pinned.plan.placement));
    gpu::Limits {
        machines: named.unwrap_or_default(),
        ..gpu::Limits::default()
    }
}

fn machines(placement: &[String]) -> Option<Vec<Id>> {
    let machine = |place: &String| Id::from_stored(&hex::decode::<33>(place)?);
    placement.iter().map(machine).collect()
}

/// A version with all its files, as `skills.get` gives it. That read answers no files that do not make the version's
/// hash.
fn version(core: &dyn CoreCalls, skill: Id) -> Result<Result<skills::Got, Answer>, Refusal> {
    let whole = skills::GetArgs { skill, text: true };
    match nested(core, &skill_names::GET, &whole) {
        InnerCall::Done(bytes) => Ok(Ok(decode(&bytes, "skills.get's answer")?)),
        InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::DoneNotAtHand(why) => refuse(words::SKILL_UNFIT, format!("skills.get: {why:?}")),
    }
}

/// The same for a run that is not pinned yet: only a version in use starts one, as only that is called or newly
/// loaded.
fn in_use(core: &dyn CoreCalls, skill: Id) -> Result<Result<skills::Got, Answer>, Refusal> {
    let got = match version(core, skill)? {
        Ok(got) => got,
        Err(wait) => return Ok(Err(wait)),
    };
    if got.seen.state != skills::SkillState::InUse {
        return refuse(
            words::SKILL_UNFIT,
            format!(
                "a run starts by a version in use, and {skill:?} is {:?}",
                got.seen.state
            ),
        );
    }
    Ok(Ok(got))
}

fn pinned(got: &skills::Got) -> PinnedVersion {
    PinnedVersion {
        version: got.seen.skill,
        hash: got.seen.hash.clone(),
    }
}

/// The program's file that the command starts: the first word that names one.
fn entry(argv: &[String], files: &[skills::FilePart]) -> Result<FilePin, Refusal> {
    let named = |word: &String| files.iter().find(|file| file.path == *word);
    let Some(file) = argv.iter().find_map(named) else {
        return refuse(
            words::SKILL_UNFIT,
            "the command names no file of the program: a skill that is a text alone starts with a program of its own version beside it",
        );
    };
    Ok(FilePin {
        name: file.path.clone(),
        bytes: file.bytes.len() as u64,
        hash: BlobHash::of(&file.bytes),
    })
}

/// A word of a command, of a request or of a placement: printable ASCII and no space. The run's row is in a table no
/// erase reaches, so nobody's sentence goes into it.
fn is_word(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The rules of a plan that need no look at the vault. No refusal repeats the caller's text: it is kept.
fn well_formed(plan: &StartPlan) -> Result<(), String> {
    let bytes: usize = plan.argv.iter().map(String::len).sum();
    let words =
        (1..=ARGV_MAX).contains(&plan.argv.len()) && plan.argv.iter().all(|word| is_word(word));
    if !words || bytes > ARGV_BYTES_MAX {
        return Err(format!(
            "a command is 1 to {ARGV_MAX} words of printable ASCII, at most {ARGV_BYTES_MAX} bytes in all"
        ));
    }
    if plan.settings.len() > SETTINGS_BYTES_MAX {
        return Err(format!(
            "the training settings are at most {SETTINGS_BYTES_MAX} bytes"
        ));
    }
    if let Base::Content(base) = &plan.base {
        pure::checkpoint_well_formed(base)?;
        pure::source_immutable(&base.model)?;
    }
    formats::writes_well_formed(&plan.writes)?;
    laid_out(plan)?;
    let asked = &plan.resources;
    let mut features = asked.devices.iter().flat_map(|claim| &claim.features);
    let mut tools = asked.tools.iter().flat_map(|t| [&t.name, &t.version]);
    if !features.all(|name| is_word(name)) || !tools.all(|name| is_word(name)) {
        return Err(
            "a device's feature and a tool are named by one word of printable ASCII".into(),
        );
    }
    let here = !matches!(plan.destination, Destination::Outside { .. });
    if plan.placement.len() > PLACES_MAX
        || !plan.placement.iter().all(|place| is_word(place))
        || (here && machines(&plan.placement).is_none())
    {
        return Err(format!(
            "a placement names at most {PLACES_MAX} places, each by one word: here the hex id of a machine"
        ));
    }
    pure::probe_plan_well_formed(&plan.evaluation)
}

/// The layout names each input the run has and no other, once, and no output by the same name.
fn laid_out(plan: &StartPlan) -> Result<(), String> {
    let Layout {
        nodes, processes, ..
    } = plan.layout;
    if nodes == 0 || processes == 0 {
        return Err("a run is laid out over at least one machine and one process on it".into());
    }
    if nodes > 1 && !matches!(plan.destination, Destination::Outside { .. }) {
        return Err("an order of gpu-jobs runs on one machine: a run here has one node".into());
    }
    if plan.layout.base.is_some() != matches!(plan.base, Base::Content(_)) {
        return Err(
            "the layout names the base's folder when there is a base, and only then".into(),
        );
    }
    let names = in_the_folder(plan);
    let plain = |name: &&String| {
        pure::file_name_plain(name) && pure::pin_shaped(name, pure::FILE_NAME_BYTES_MAX)
    };
    if !names.iter().all(plain) || names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return Err(
            "each input and output has a plain relative name of its own in the run's folder".into(),
        );
    }
    Ok(())
}

/// The rules of what a plan names on the machine's disk: something, or the field is left out; a folder by its absolute
/// path and each file by a plain name of its own in it, its length and its hash; checkpoints by plain names of their own;
/// a public place by one word. Files on the disk are shown by the machine's own scope alone, and a run that fetches them
/// opens a network, which no ticket's order does: it is placed here.
fn on_disk_well_formed(plan: &StartPlan, on_disk: &OnDisk) -> Result<(), String> {
    let plain = |name: &String| {
        pure::file_name_plain(name) && pure::pin_shaped(name, pure::FILE_NAME_BYTES_MAX)
    };
    if on_disk.data.is_none() && on_disk.checkpoints.is_empty() {
        return Err("a plan that names nothing on the machine's disk leaves `on_disk` out".into());
    }
    if matches!(plan.destination, Destination::Outside { .. }) {
        return Err("files on the machine's disk are shown by its own scope: it runs here".into());
    }
    if let Some(data) = &on_disk.data {
        let folder = data.folder.strip_prefix('/').unwrap_or_default();
        let named = data.files.iter().map(|file| &file.name);
        if !pure::file_name_plain(folder)
            || !pure::pin_shaped(&data.folder, pure::FILE_NAME_BYTES_MAX)
            || data.files.is_empty()
            || data.files.len() > DISK_FILES_MAX
            || !data.files.iter().all(|file| plain(&file.name))
            || named.collect::<BTreeSet<_>>().len() != data.files.len()
        {
            return Err(format!(
                "files on the machine's disk are 1 to {DISK_FILES_MAX}, each by a plain name of its own in a folder named by its absolute path"
            ));
        }
        if let Some(place) = &data.fetch {
            if !is_word(place) || place.len() > PLACE_BYTES_MAX {
                return Err(format!(
                    "a public place is one word of printable ASCII, at most {PLACE_BYTES_MAX} bytes"
                ));
            }
            if plan.destination != Destination::Here {
                return Err("a run that fetches its files opens a network: it runs here".into());
            }
        }
    }
    let kept = &on_disk.checkpoints;
    if kept.len() > CHECKPOINTS_MAX || !kept.iter().all(plain) {
        return Err(format!(
            "a plan names at most {CHECKPOINTS_MAX} checkpoints, each by a plain name in the run's folder"
        ));
    }
    Ok(())
}

/// The names a plan puts into the run's folder from the machine's disk, and those its program writes as checkpoints.
fn on_disk_names(on_disk: Option<&OnDisk>) -> Vec<&String> {
    let Some(on_disk) = on_disk else {
        return Vec::new();
    };
    let data = on_disk.data.iter().flat_map(|data| &data.files);
    data.map(|file| &file.name)
        .chain(&on_disk.checkpoints)
        .collect()
}

/// The names a run puts into its folder beside the program's files: its inputs and what it writes.
fn in_the_folder(plan: &StartPlan) -> Vec<&String> {
    let Layout {
        rows,
        settings,
        base,
        ..
    } = &plan.layout;
    let writes = plan.writes.iter().map(|(_, name)| name);
    [rows, settings]
        .into_iter()
        .chain(base)
        .chain(writes)
        .collect()
}

/// The arguments of the trainer's workload: the command, then a name and a pin for each thing the run is made from.
/// `gpu-jobs` reads no spec: these are what the lead's ticket can name (its entry, model, revision and rule each by
/// one argument, an input by its name with its hash after it).
fn arguments(body: &RunRow, pinned: &PinnedPlan) -> Vec<String> {
    let plan = &pinned.plan;
    let model = match &plan.base {
        Base::Content(base) => base.model.as_str(),
        Base::Scratch => SCRATCH,
    };
    let named = [
        (plan.layout.rows.as_str(), body.training.hash.to_hex()),
        (
            plan.layout.settings.as_str(),
            BlobHash::of(&plan.settings).to_hex(),
        ),
        ("recipe", pinned.skill.hash.clone()),
        ("program", pinned.program.hash.clone()),
        ("model", model.into()),
        ("evaluation", plan.evaluation.harness.clone()),
    ];
    let named = named.map(|(name, pin)| [name.to_owned(), pin]);
    let command = plan.argv.iter().cloned();
    command.chain(named.into_iter().flatten()).collect()
}

/// The trainer's workload of a run that pinned a plan. With build steps beside it, its spec holds them after the
/// trainer's spec ([`BuiltSpec`]), its request the tools of those that run in its unit, and its outputs what each of
/// those leaves there.
pub(super) fn workload(
    body: &RunRow,
    spec: Id,
    pinned: &PinnedPlan,
    on_disk: Option<&OnDisk>,
    build: &[PinnedStep],
) -> gpu::WorkloadPin {
    let plan = &pinned.plan;
    let named = TrainerSpec {
        plan: Some(pinned.clone()),
        on_disk: on_disk.cloned(),
        ..TrainBody::trainer_spec(body, spec, &plan.base.pin(), &pinned.skill.hash)
    };
    let args = arguments(body, pinned);
    let request = request_of(&plan.resources, build);
    let mut pin = TrainBody::trainer_workload(&named, args, request, &plan.writes);
    if !build.is_empty() {
        pin.outputs.extend(build::outputs(build));
        let build = build.to_vec();
        pin.spec = BuiltSpec { spec: named, build }.bytes();
    }
    // Checkpoints stay on the machine and are no output. The pin stays not `resumable`: a stop that asks the program for
    // a checkpoint first is not what a run that keeps them asks for. A run whose files are fetched opens a network.
    let data = on_disk.and_then(|on_disk| on_disk.data.as_ref());
    if data.is_some_and(|data| data.fetch.is_some()) {
        pin.network = FETCH_NETWORK;
    }
    pin
}

/// What the pin of a plan commits: the plan, and the fields that every started run's row has as the plan tells them.
pub(super) fn pin(
    run: Id,
    runs_on: RunsOn,
    pinned: PinnedPlan,
    on_disk: Option<OnDisk>,
) -> PinDispatchArgs {
    let plan = &pinned.plan;
    PinDispatchArgs {
        run,
        runs_on,
        base: plan.base.pin(),
        recipe: pinned.skill.hash.clone(),
        workload: None,
        probes: Some(plan.evaluation.clone()),
        writes: plan.writes.clone(),
        plan: Some(pinned),
        on_disk,
    }
}

/// What a service is sent beside the first form of the ask, for a run that pinned a plan: the plan, and the program
/// read again by the version the run pinned, whatever is in use now.
pub(super) fn selected(
    core: &dyn CoreCalls,
    body: &RunRow,
) -> Result<Result<Option<Selected>, Answer>, Refusal> {
    let Some(pinned) = plan_of(body) else {
        return Ok(Ok(None));
    };
    let got = match version(core, pinned.program.version)? {
        Ok(got) => got,
        Err(wait) => return Ok(Err(wait)),
    };
    let stands = got.seen.hash == pinned.program.hash
        && entry(&pinned.plan.argv, &got.files)? == pinned.entry;
    let Some(text) = got.text.filter(|_| stands) else {
        return refuse(
            words::SKILL_UNFIT,
            "the program's files are not those the run pinned: nothing is sent",
        );
    };
    Ok(Ok(Some(Selected {
        plan: pinned.clone(),
        text,
        files: got.files,
    })))
}

impl TrainBody {
    /// The plan a first start pins: both parts of the set stand, what the caller chose is well formed (its build steps
    /// among it), the base is a kept one or none, and the versions are read and in use. `Ok(Err(answer))`: a read waits
    /// on a held act.
    pub(super) fn plan_to_pin(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &RunRow,
        start: SkillStart,
        on_disk: Option<OnDisk>,
        steps: &[BuildStep],
    ) -> Result<Result<(PinnedPlan, Option<OnDisk>), Answer>, Refusal> {
        if body.receipt.is_none() {
            return refuse(
                words::WRONG_STATE,
                "the run was prepared before runs had a receipt, which is where a plan is kept: prepare it again",
            );
        }
        self.parts_stand(view, core, body)?;
        let plan = start.plan;
        well_formed(&plan).or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        if let Some(on_disk) = &on_disk {
            on_disk_well_formed(&plan, on_disk)
                .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        }
        if let Base::Content(base) = &plan.base {
            Self::base_kept(view, core, base)?;
        }
        let skill = match in_use(core, start.skill)? {
            Ok(got) => got,
            Err(wait) => return Ok(Err(wait)),
        };
        let recipe = pinned(&skill);
        let program = match start.program {
            None => skill,
            Some(program) => match in_use(core, program)? {
                Ok(got) => got,
                Err(wait) => return Ok(Err(wait)),
            },
        };
        let entry = entry(&plan.argv, &program.files)?;
        let mut files = program.files.iter().map(|file| file.path.as_str());
        let names = in_the_folder(&plan);
        if names.iter().any(|name| *name == skills::SKILL_FILE)
            || files.any(|path| names.iter().any(|name| *name == path))
        {
            return refuse(
                words::INPUT_UNREADABLE,
                "an input or an output of the run has the name of one of the program's files, and would take its place",
            );
        }
        let on_the_disk = on_disk_names(on_disk.as_ref());
        let paths = program.files.iter().map(|file| &file.path);
        let all: Vec<&String> = names.iter().copied().chain(on_the_disk).collect();
        let mut seen = BTreeSet::new();
        if !all.iter().all(|name| seen.insert(*name))
            || all.iter().any(|name| *name == skills::SKILL_FILE)
            || paths.into_iter().any(|path| seen.contains(path))
        {
            return refuse(
                words::INPUT_UNREADABLE,
                "a file on the machine's disk and a checkpoint each have a name of their own in the run's folder",
            );
        }
        build::well_formed(steps, &program.files, &all)
            .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        let pinned = PinnedPlan {
            skill: recipe,
            program: pinned(&program),
            entry,
            plan,
        };
        Ok(Ok((pinned, on_disk)))
    }
}
