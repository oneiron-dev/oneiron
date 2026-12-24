//! A start that names a skill by its version: what the caller chooses on the call ([`SkillStart`]), and what the start
//! pinned of it ([`PinnedPlan`]).
//!
//! The pinned plan is ONE value. The run's receipt keeps it, the run's spec is the fingerprint of it, and the compute
//! is handed it: what was sent and what the run says of itself cannot differ.

use super::{
    BuildStart, BuildStep, CheckpointPin, FileKind, FilePin, Judging, ProbePlan, StartArgs,
    StartOutsideArgs, gpu, skills,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::de::{DeserializeOwned, Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::marker::PhantomData;

/// `train.start` and `train.start.outside` by a skill's version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillStart {
    pub run: Id,
    /// The version of the skill the run follows, read with `skills.get`: its content hash is the run's recipe.
    pub skill: Id,
    /// The version whose files are the program. `None`: the skill's own. A skill that is a text alone names one here.
    pub program: Option<Id>,
    pub plan: StartPlan,
}

/// What the caller of a start chooses for the run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartPlan {
    /// The whole command, run in the run's folder with the program's files in it. Its first word that names one of
    /// those files is the entry.
    pub argv: Vec<String>,
    /// The training settings, as the program's own bytes: nothing here reads them.
    pub settings: Vec<u8>,
    pub base: Base,
    pub layout: Layout,
    pub resources: gpu::Request,
    /// The only places at the destination that may hold the run (empty: any), each by the destination's own name: a
    /// machine of the owner's by its id in hex, or a region of a service.
    pub placement: Vec<String>,
    pub destination: Destination,
    /// The evaluation plan: the probes the report at the run's end has to cover.
    pub evaluation: ProbePlan,
    /// The files the program writes, each by its load file's kind: the run's expected outputs.
    pub writes: Vec<(FileKind, String)>,
}

/// What a run starts from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Base {
    Scratch,
    /// A kept base, pinned by the content of each of its files.
    Content(CheckpointPin),
}

impl Base {
    /// The base as a form that always holds one names it: from scratch, a pin of no model and no file.
    pub fn pin(&self) -> CheckpointPin {
        match self {
            Base::Content(pin) => pin.clone(),
            Base::Scratch => CheckpointPin {
                model: String::new(),
                files: Vec::new(),
            },
        }
    }
}

/// How a run is laid out: over how many machines and processes, and the names its inputs have in the run's folder, as
/// the command names them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub nodes: u32,
    /// The processes on each machine.
    pub processes: u32,
    /// The file with the training part.
    pub rows: String,
    /// The file with the training settings.
    pub settings: String,
    /// The folder with the base's files; `None` from scratch.
    pub base: Option<String>,
}

impl Layout {
    /// The name a file of the base has in the run's folder.
    pub fn of_base(&self, file: &str) -> String {
        match &self.base {
            Some(folder) => format!("{folder}/{file}"),
            None => file.to_string(),
        }
    }
}

/// Where a run is sent, chosen on the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destination {
    /// The owner's own machines, by an order this pack places.
    Here,
    /// The owner's own machines, by the one order that the starter's ticket at `gpu-jobs` allows and its carrier
    /// places. `request`: the note of the starter's that the ticket answers.
    Ticket { ticket: Id, request: Id },
    /// A service on the owner's key, through this filler of `train.compute`.
    Outside { filler: Name },
}

/// One version of a skill: its id, and the content hash of its whole tree (64 hex digits, `SKILL.md` among its files).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedVersion {
    pub version: Id,
    pub hash: String,
}

/// What a start by a skill's version pinned before anything was dispatched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedPlan {
    /// The skill the run follows. Its hash is the run's recipe.
    pub skill: PinnedVersion,
    /// The version whose files are the program, by the hash of the whole tree.
    pub program: PinnedVersion,
    /// The program's file that the command starts.
    pub entry: FilePin,
    pub plan: StartPlan,
}

/// What a start by a skill's version names on the machine's own disk: its training part as files there, and which of
/// the files its program writes are checkpoints. It is pinned beside the plan, whose bytes it leaves as they are: the
/// run's spec is made of both ([`crate::pure::spec_of_pinned`]), the run keeps it in a row beside its own, and the
/// trainer's workload carries it to the machine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnDisk {
    /// The training part as files on the machine's disk; `None`: the run's rows alone, as before.
    pub data: Option<DiskData>,
    /// The files the program writes that are checkpoints, each by its name in the run's folder. One is whole when it
    /// stands under that name: the program writes it beside, under another name, and renames it onto the name. Each
    /// whole one is kept by its hash while the run goes, and a new attempt of the run's order is shown the last one kept.
    pub checkpoints: Vec<String>,
}

/// Files on the machine's own disk, each by its name in `folder`, its length and its hash. The unit is shown each of
/// them read only under that name in the run's folder, and no other file of the folder; none of them passes through the
/// vault, and none is copied.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskData {
    /// The folder on the machine's disk, by its absolute path there.
    pub folder: String,
    pub files: Vec<FilePin>,
    /// The public place the files are fetched from first, when they are not on the disk yet: such a run opens a
    /// network, and nothing of it is placed before the Owner's yes (`gpu.order.place_open`).
    pub fetch: Option<String>,
}

/// A start by a skill's version whose plan names files on the machine's own disk: a [`SkillStart`], then [`OnDisk`].
/// Its bytes are those of the start with what it names on the disk after them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskStart {
    pub run: Id,
    pub skill: Id,
    pub program: Option<Id>,
    pub plan: StartPlan,
    pub on_disk: OnDisk,
}

impl DiskStart {
    /// The start without what it names on the disk, and that.
    pub fn split(self) -> (SkillStart, OnDisk) {
        let DiskStart {
            run,
            skill,
            program,
            plan,
            on_disk,
        } = self;
        let start = SkillStart {
            run,
            skill,
            program,
            plan,
        };
        (start, on_disk)
    }
}

/// A start by a skill's version that names how its run is judged: its seed, its records, its evaluation and the
/// checkpoint it goes on from (`judging_forms.rs`). The bytes of a start with build steps (which may name none, and
/// name nothing on the machine's disk), then how it is judged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgedStart {
    pub run: Id,
    pub skill: Id,
    pub program: Option<Id>,
    pub plan: StartPlan,
    pub on_disk: OnDisk,
    pub build_steps: Vec<BuildStep>,
    pub judging: Judging,
}

impl JudgedStart {
    /// The start without what it names on the disk, its build steps and how it is judged, then those three: nothing
    /// named on the disk is `None`.
    pub fn split(self) -> (SkillStart, Option<OnDisk>, Vec<BuildStep>, Judging) {
        let JudgedStart {
            run,
            skill,
            program,
            plan,
            on_disk,
            build_steps,
            judging,
        } = self;
        let start = SkillStart {
            run,
            skill,
            program,
            plan,
        };
        let on_disk = (on_disk != OnDisk::default()).then_some(on_disk);
        (start, on_disk, build_steps, judging)
    }
}

/// What a run that pinned a plan sends to a service after the first form of the ask: the plan, and the program itself.
/// `text` and `files` make the hash the plan pins the program by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selected {
    pub plan: PinnedPlan,
    /// The program's `SKILL.md`.
    pub text: String,
    pub files: Vec<skills::FilePart>,
}

/// The input of a start, in either of its two forms: by a skill's version, or (`N`) by a recipe's name, as before a
/// run pinned a skill. Each has its own bytes, and none is both: after the run's id, the one has a version's id, whose
/// first byte is no character of a model's name, and the other has that name. A start by a skill's version that names
/// files on the disk, build steps, or how it is judged, is the bytes of the one before it with more after them, and is
/// read whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum StartInput<N> {
    Skill(Box<SkillStart>),
    Named(N),
    /// By a skill's version, with files on the machine's own disk: the bytes of a start by a skill's version, then
    /// what it names there.
    OnDisk(Box<DiskStart>),
    /// By a skill's version, with build steps: the bytes of a start with files on the machine's disk (what names nothing
    /// there names none), then the steps.
    Build(Box<BuildStart>),
    /// By a skill's version, judged as it names: the bytes of a start with build steps, then how it is judged.
    Judged(Box<JudgedStart>),
}

impl<N: ByName> StartInput<N> {
    pub fn run(&self) -> Id {
        match self {
            StartInput::Skill(start) => start.run,
            StartInput::Named(start) => start.run(),
            StartInput::OnDisk(start) => start.run,
            StartInput::Build(start) => start.run,
            StartInput::Judged(start) => start.run,
        }
    }
}

/// A start's form by a recipe's name.
pub trait ByName: DeserializeOwned {
    fn run(&self) -> Id;
    /// The form, when the fields hold all of it.
    fn of(fields: StartFields) -> Option<Self>;
}

impl ByName for StartArgs {
    fn run(&self) -> Id {
        self.run
    }

    fn of(fields: StartFields) -> Option<Self> {
        Some(StartArgs {
            run: fields.run,
            base: fields.base?,
            recipe: fields.recipe?,
            request: fields.request?,
            writes: fields.writes?,
        })
    }
}

impl ByName for StartOutsideArgs {
    fn run(&self) -> Id {
        self.run
    }

    fn of(fields: StartFields) -> Option<Self> {
        Some(StartOutsideArgs {
            run: fields.run,
            base: fields.base?,
            recipe: fields.recipe?,
            filler: fields.filler?,
            probes: fields.probes?,
            writes: fields.writes?,
        })
    }
}

/// The fields of both forms, as JSON names them: one type, so that a door describes each field. `skill` and `plan` make
/// a start by a skill's version; without them it is a start by a recipe's name. `on_disk`, `build_steps` and `judging`
/// are each left out by a start that names none.
#[derive(Deserialize)]
pub struct StartFields {
    run: Id,
    skill: Option<Id>,
    program: Option<Id>,
    plan: Option<StartPlan>,
    base: Option<CheckpointPin>,
    recipe: Option<String>,
    request: Option<gpu::Request>,
    filler: Option<Name>,
    probes: Option<ProbePlan>,
    writes: Option<Vec<(FileKind, String)>>,
    /// What a start by a skill's version names on the machine's own disk.
    #[serde(default)]
    on_disk: Option<OnDisk>,
    /// The build steps of a start by a skill's version, in the order they run before its program.
    #[serde(default)]
    build_steps: Option<Vec<BuildStep>>,
    /// How a start by a skill's version is judged.
    #[serde(default)]
    judging: Option<Judging>,
}

impl StartFields {
    fn read<N: ByName>(self) -> Option<StartInput<N>> {
        let StartFields {
            run,
            skill,
            program,
            ..
        } = self;
        let by_name = skill.is_none() && program.is_none() && self.plan.is_none();
        let beside = self.on_disk.is_some() || self.build_steps.is_some() || self.judging.is_some();
        if by_name && !beside {
            return N::of(self).map(StartInput::Named);
        }
        let (skill, plan) = (skill?, self.plan?);
        if let Some(judging) = self.judging {
            return Some(StartInput::Judged(Box::new(JudgedStart {
                run,
                skill,
                program,
                plan,
                on_disk: self.on_disk.unwrap_or_default(),
                build_steps: self.build_steps.unwrap_or_default(),
                judging,
            })));
        }
        if let Some(build_steps) = self.build_steps {
            let on_disk = self.on_disk.unwrap_or_default();
            return Some(StartInput::Build(Box::new(BuildStart {
                run,
                skill,
                program,
                plan,
                on_disk,
                build_steps,
            })));
        }
        if let Some(on_disk) = self.on_disk {
            return Some(StartInput::OnDisk(Box::new(DiskStart {
                run,
                skill,
                program,
                plan,
                on_disk,
            })));
        }
        Some(StartInput::Skill(Box::new(SkillStart {
            run,
            skill,
            program,
            plan,
        })))
    }
}

const FORMS: &str = "a start by a skill's version (`skill` and `plan`) or by a recipe's name";

impl<'de, N: ByName> Deserialize<'de> for StartInput<N> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            let fields = StartFields::deserialize(from)?;
            return fields.read().ok_or_else(|| D::Error::custom(FORMS));
        }
        // A verb's whole input and never a field of another form: its bytes are read to their end, then as a form.
        from.deserialize_tuple(usize::MAX, Frame(PhantomData))
    }
}

struct Frame<N>(PhantomData<N>);

impl<'de, N: ByName> Visitor<'de> for Frame<N> {
    type Value = StartInput<N>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(FORMS)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut octets: A) -> Result<StartInput<N>, A::Error> {
        let mut bytes = Vec::new();
        while let Ok(Some(octet)) = octets.next_element::<u8>() {
            bytes.push(octet);
        }
        if let Ok((start, [])) = postcard::take_from_bytes::<SkillStart>(&bytes) {
            return Ok(StartInput::Skill(Box::new(start)));
        }
        if let Ok((start, [])) = postcard::take_from_bytes::<DiskStart>(&bytes) {
            return Ok(StartInput::OnDisk(Box::new(start)));
        }
        if let Ok((start, [])) = postcard::take_from_bytes::<BuildStart>(&bytes) {
            return Ok(StartInput::Build(Box::new(start)));
        }
        if let Ok((start, [])) = postcard::take_from_bytes::<JudgedStart>(&bytes) {
            return Ok(StartInput::Judged(Box::new(start)));
        }
        let named = postcard::from_bytes(&bytes);
        named.map(StartInput::Named).map_err(A::Error::custom)
    }
}
