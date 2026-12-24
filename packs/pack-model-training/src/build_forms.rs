//! A start's build steps. Each is the build cache's [`Step`] as it stands, keyed and looked up there before the run's
//! one order is placed: a step the cache serves is pinned with its outputs, which lie in the run's folder as every
//! pinned file does; a step it does not serve runs inside the order's unit, before the program, and what it made is
//! stored once the order's outputs can be read.
//!
//! The steps stand BESIDE the plan. A start with none has the bytes, the pin, the trainer's spec and the run's spec it
//! had before. A start with some is the start before it with the steps after it; the pin and the trainer's spec of one
//! are the steps first, then each field of the form before them: no cut of it is a form of before, whose first byte
//! begins an id.

use super::buildcache::{ReapiDigest, Step};
use super::{
    CheckpointPin, FileKind, FilePin, OnDisk, PinDispatchArgs, PinnedPlan, ProbePlan, RunsOn,
    SkillStart, StartPlan, TrainerSpec, gpu,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// The folder of the run's folder that the unit's build phase writes, for each step it runs, what the step printed and
/// how it ended: no other file of the run's may stand in it.
pub const STEPS_FOLDER: &str = "build-steps";

/// A platform pair of a step whose name begins with this names a tool the step needs: the tool's name follows, and
/// the pair's value is its version. The request of the run's one order names it too when the step runs in the order's
/// unit ([`request_of`]).
pub const TOOL: &str = "tool.";

/// The order's output that holds what the step at place `n` of the plan's list (from 1) printed.
pub fn step_log(n: usize) -> String {
    format!("{STEPS_FOLDER}/{n}.log")
}

/// The order's output that holds how the step at place `n` ended: its exit in decimal, then a line end.
pub fn step_exit(n: usize) -> String {
    format!("{STEPS_FOLDER}/{n}.exit")
}

/// One build step of a start: the build cache's step, and whether it is built again though the cache serves it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildStep {
    pub step: Step,
    /// Build the step in the order's unit even when the cache holds a result for it. Left out: the result is used.
    #[serde(default)]
    pub build_again: bool,
}

/// A start by a skill's version with build steps: the bytes of a [`super::DiskStart`], then the steps in the order
/// they run. An `on_disk` that names nothing names nothing on the machine's disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildStart {
    pub run: Id,
    pub skill: Id,
    pub program: Option<Id>,
    pub plan: StartPlan,
    pub on_disk: OnDisk,
    pub build_steps: Vec<BuildStep>,
}

impl BuildStart {
    /// The start by a skill, what it names on the disk when it names something there, and its steps.
    pub fn split(self) -> (SkillStart, Option<OnDisk>, Vec<BuildStep>) {
        let BuildStart {
            run,
            skill,
            program,
            plan,
            on_disk,
            build_steps,
        } = self;
        let start = SkillStart {
            run,
            skill,
            program,
            plan,
        };
        let names = on_disk.data.is_some() || !on_disk.checkpoints.is_empty();
        (start, names.then_some(on_disk), build_steps)
    }
}

/// One step as the start pinned it: the step, its key at the cache, and whether the cache served it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedStep {
    pub step: Step,
    pub key: ReapiDigest,
    pub made: StepMade,
}

/// How a step's outputs come to the run's folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepMade {
    /// SERVED: the cache's result, and each of its outputs pinned by its declared path, its length and its hash. The
    /// unit does not run the step.
    Served { result: Id, outputs: Vec<FilePin> },
    /// BUILT: the step runs inside the order's unit, before the program.
    Built,
}

impl PinnedStep {
    /// The outputs the run's folder is shown of it as pinned files: those of a served step, none of a built one.
    pub fn served(&self) -> &[FilePin] {
        match &self.made {
            StepMade::Served { outputs, .. } => outputs,
            StepMade::Built => &[],
        }
    }

    /// The step runs in the order's unit.
    pub fn built(&self) -> bool {
        self.made == StepMade::Built
    }

    /// The tools its platform names, each by its name and its version.
    pub fn tools(&self) -> impl Iterator<Item = (&str, &str)> {
        let platform = self.step.platform.iter();
        platform.filter_map(|(name, version)| Some((name.strip_prefix(TOOL)?, version.as_str())))
    }
}

/// The request of a run's one order: its plan's, and each tool that the platform of a step that runs in the order's
/// unit names ([`TOOL`]), once, after the plan's own. A step the cache serves does not run there and asks for nothing.
pub fn request_of(resources: &gpu::Request, steps: &[PinnedStep]) -> gpu::Request {
    let mut request = resources.clone();
    let built = steps.iter().filter(|step| step.built());
    for (name, version) in built.flat_map(|step| step.tools()) {
        let tool = gpu::Tool {
            name: name.to_string(),
            version: version.to_string(),
        };
        if !request.tools.contains(&tool) {
            request.tools.push(tool);
        }
    }
    request
}

/// What became of one step that ran in the order's unit, as the take read it from the order's outputs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRan {
    /// The step, by its place in the plan's list, from 1.
    pub step: u32,
    /// The attempt of the order whose outputs were read.
    pub attempt: u16,
    /// How it ended. `None`: it did not run, as a step before it failed or the unit ended first.
    pub exit: Option<i32>,
    /// The order's output that holds what it printed, read with `gpu.output.read`; `None` when it left none.
    pub log: Option<String>,
    /// Its result is kept by the build cache. A step that failed is never stored.
    pub stored: bool,
    /// The cache's word when it refused to keep a step that succeeded: the run is taken all the same.
    pub refused: Option<Name>,
}

/// The build steps a run's start pinned, each with its key and how it was made, and, once the run is taken, what became
/// of each that ran in the order's unit. A row beside the run's (`<run>/build`) and the end of `train.read`'s answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSeen {
    pub steps: Vec<PinnedStep>,
    pub ran: Vec<StepRan>,
}

/// `train.pin_dispatch`: the pin of a start, and the build steps it pinned. With none its bytes are the pin's, as they
/// were; with some they are the steps, then each of the pin's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinning {
    pub pin: PinDispatchArgs,
    pub build: Vec<PinnedStep>,
}

impl From<PinDispatchArgs> for Pinning {
    fn from(pin: PinDispatchArgs) -> Pinning {
        Pinning {
            pin,
            build: Vec::new(),
        }
    }
}

/// [`Pinning`] field by field: as JSON names it, and the bytes of one with steps.
#[derive(Serialize, Deserialize)]
struct PinFields {
    #[serde(default)]
    build: Vec<PinnedStep>,
    run: Id,
    runs_on: RunsOn,
    base: CheckpointPin,
    recipe: String,
    workload: Option<Id>,
    probes: Option<ProbePlan>,
    writes: Vec<(FileKind, String)>,
    #[serde(default)]
    plan: Option<PinnedPlan>,
    #[serde(default)]
    on_disk: Option<OnDisk>,
}

impl From<Pinning> for PinFields {
    fn from(Pinning { pin, build }: Pinning) -> PinFields {
        PinFields {
            build,
            run: pin.run,
            runs_on: pin.runs_on,
            base: pin.base,
            recipe: pin.recipe,
            workload: pin.workload,
            probes: pin.probes,
            writes: pin.writes,
            plan: pin.plan,
            on_disk: pin.on_disk,
        }
    }
}

impl From<PinFields> for Pinning {
    fn from(fields: PinFields) -> Pinning {
        let pin = PinDispatchArgs {
            run: fields.run,
            runs_on: fields.runs_on,
            base: fields.base,
            recipe: fields.recipe,
            workload: fields.workload,
            probes: fields.probes,
            writes: fields.writes,
            plan: fields.plan,
            on_disk: fields.on_disk,
        };
        Pinning {
            pin,
            build: fields.build,
        }
    }
}

impl Serialize for Pinning {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if self.build.is_empty() && !to.is_human_readable() {
            return self.pin.serialize(to);
        }
        PinFields::from(self.clone()).serialize(to)
    }
}

impl<'de> Deserialize<'de> for Pinning {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            return PinFields::deserialize(from).map(Pinning::from);
        }
        // A verb's whole input and never a field of another form: its bytes are read to their end, then as a form.
        let bytes = from.deserialize_tuple(usize::MAX, Octets)?;
        Pinning::read(&bytes).ok_or_else(|| D::Error::custom("a pin, or a pin and its build steps"))
    }
}

impl Pinning {
    /// The pin in `bytes`, read whole: as the pin, or as the pin with its steps. A pin with steps that was cut is
    /// neither, and is never read as a pin without them.
    pub fn read(bytes: &[u8]) -> Option<Pinning> {
        if let Some(pin) = whole::<PinDispatchArgs>(bytes) {
            return Some(Pinning::from(pin));
        }
        let built = whole::<PinFields>(bytes).filter(|fields| !fields.build.is_empty())?;
        Some(Pinning::from(built))
    }

    /// Its bytes.
    pub fn bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a pin encodes")
    }
}

/// The spec bytes of the trainer's workload of a run (`WorkloadPin.spec`): a [`TrainerSpec`], and the build steps its
/// start pinned. With none they are the spec's own bytes, as they were; with some, the steps, then each of the spec's
/// fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltSpec {
    pub spec: TrainerSpec,
    pub build: Vec<PinnedStep>,
}

/// [`BuiltSpec`] with steps, field by field.
#[derive(Serialize, Deserialize)]
struct SpecFields {
    build: Vec<PinnedStep>,
    spec: Id,
    training: (BlobHash, Id),
    base: CheckpointPin,
    recipe: String,
    plan: Option<PinnedPlan>,
    on_disk: Option<OnDisk>,
}

impl BuiltSpec {
    /// Its bytes.
    pub fn bytes(&self) -> Vec<u8> {
        if self.build.is_empty() {
            return postcard::to_allocvec(&self.spec).expect("a trainer's spec encodes");
        }
        let spec = self.spec.clone();
        let fields = SpecFields {
            build: self.build.clone(),
            spec: spec.spec,
            training: spec.training,
            base: spec.base,
            recipe: spec.recipe,
            plan: spec.plan,
            on_disk: spec.on_disk,
        };
        postcard::to_allocvec(&fields).expect("a trainer's spec encodes")
    }

    /// The spec in `bytes`, read whole: a trainer's spec, or one with the build steps of its run. `None`: neither.
    pub fn read(bytes: &[u8]) -> Option<BuiltSpec> {
        if let Some(spec) = whole::<TrainerSpec>(bytes) {
            let build = Vec::new();
            return Some(BuiltSpec { spec, build });
        }
        let fields = whole::<SpecFields>(bytes).filter(|fields| !fields.build.is_empty())?;
        let spec = TrainerSpec {
            spec: fields.spec,
            training: fields.training,
            base: fields.base,
            recipe: fields.recipe,
            plan: fields.plan,
            on_disk: fields.on_disk,
        };
        let build = fields.build;
        Some(BuiltSpec { spec, build })
    }
}

/// `bytes` read to their very end as a `T`, or not at all.
fn whole<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

/// Every byte that is left of an input.
struct Octets;

impl<'de> Visitor<'de> for Octets {
    type Value = Vec<u8>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the bytes of a pin")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut octets: A) -> Result<Vec<u8>, A::Error> {
        let mut bytes = Vec::new();
        while let Ok(Some(octet)) = octets.next_element::<u8>() {
            bytes.push(octet);
        }
        Ok(bytes)
    }
}
