//! How a run is judged: what its start names beside its plan ([`Judging`]), the records its programs hand back and what
//! the host measured of it itself ([`RunRecords`]), its evaluation in a second unit ([`EvaluationRow`]), and the verdict
//! over the runs of two versions, one run a seed, as a goal names it ([`JudgeArgs`], [`JudgeSeen`]).
//!
//! The pack reads no meaning into a name or a unit: a record is names, numbers and unit words. A goal says which of
//! them it judges by, which way is better, and which of them is a time.

use super::{
    BuiltSpec, CheckpointPin, Destination, FileKind, FilePin, Margin, OnDisk, PinDispatchArgs,
    PinnedPlan, PinnedStep, PinnedVersion, Pinning, ProbePlan, RunsOn, TrainerSpec,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// The word of a command that stands for the run's seed: the start pins the command with the seed, in decimal, in its
/// place.
pub const SEED_WORD: &str = "{seed}";

/// One number of a record: its name, the number and the word of its unit, as a program wrote them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
    pub number: f64,
    pub unit: String,
}

/// What a start by a skill names beside its plan to judge its run by. Each part may be left out; a start that names
/// none of them leaves the whole out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judging {
    /// The seed this run is one of. Every word [`SEED_WORD`] of the command is pinned as it, so the program is told it;
    /// a command that names no such word names no seed.
    pub seed: Option<u64>,
    /// The file in the run's folder the training program writes its own record into: an output of the run, never one
    /// of its result's files.
    pub record: Option<String>,
    /// The run's own evaluation, run in a second unit once its result is kept (`train.evaluate`).
    pub evaluation: Option<EvaluationPlan>,
    /// A checkpoint an earlier run kept, by its hash, that this run goes on from.
    pub from: Option<GoOnFrom>,
}

/// The evaluation of a run's result: a command of the run's own program, run in a unit that is shown the result and
/// the held-out part alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationPlan {
    /// The whole command, run in the evaluation's folder: its first word that names a file of the program is the entry.
    pub argv: Vec<String>,
    /// The name the held-out part is shown under.
    pub held_out: String,
    /// The file the evaluation program writes its record into.
    pub record: String,
}

/// A checkpoint an earlier run kept: the name the new run's program is shown it under, one of the checkpoints its plan
/// names on the machine's disk, and its hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoOnFrom {
    pub name: String,
    pub hash: BlobHash,
}

/// `train.pin_dispatch` of a start that names how its run is judged: the build steps it pinned (none, or some), then
/// every field of [`PinDispatchArgs`], each one written, then [`Judging`]. Its bytes are never those of a [`Pinning`]:
/// its first byte begins a list of steps, never an id, and read as a pin with steps they leave the judging over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgedPin {
    pub build: Vec<PinnedStep>,
    pub run: Id,
    pub runs_on: RunsOn,
    pub base: CheckpointPin,
    pub recipe: String,
    pub workload: Option<Id>,
    pub probes: Option<ProbePlan>,
    pub writes: Vec<(FileKind, String)>,
    pub plan: Option<PinnedPlan>,
    pub on_disk: Option<OnDisk>,
    pub judging: Judging,
}

impl JudgedPin {
    pub fn of(Pinning { pin, build }: Pinning, judging: Judging) -> JudgedPin {
        let PinDispatchArgs {
            run,
            runs_on,
            base,
            recipe,
            workload,
            probes,
            writes,
            plan,
            on_disk,
        } = pin;
        JudgedPin {
            build,
            run,
            runs_on,
            base,
            recipe,
            workload,
            probes,
            writes,
            plan,
            on_disk,
            judging,
        }
    }

    /// The pin with its build steps, without the judging, and the judging.
    pub fn split(self) -> (Pinning, Judging) {
        let JudgedPin {
            build,
            run,
            runs_on,
            base,
            recipe,
            workload,
            probes,
            writes,
            plan,
            on_disk,
            judging,
        } = self;
        let pin = PinDispatchArgs {
            run,
            runs_on,
            base,
            recipe,
            workload,
            probes,
            writes,
            plan,
            on_disk,
        };
        (Pinning { pin, build }, judging)
    }
}

/// The input of `train.pin_dispatch`, in either of its forms. In JSON it is a [`Pinning`], without the judging.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PinInput {
    Plain(Pinning),
    Judged(Box<JudgedPin>),
}

impl PinInput {
    /// The pin with its build steps, and the judging it names.
    pub fn split(self) -> (Pinning, Option<Judging>) {
        match self {
            PinInput::Plain(pin) => (pin, None),
            PinInput::Judged(pin) => {
                let (pin, judging) = pin.split();
                (pin, Some(judging))
            }
        }
    }
}

impl<'de> Deserialize<'de> for PinInput {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            return Pinning::deserialize(from).map(PinInput::Plain);
        }
        // A verb's whole input: its bytes are read to their end, then as the one form they are whole as.
        from.deserialize_tuple(usize::MAX, Pinned)
    }
}

struct Pinned;

impl<'de> Visitor<'de> for Pinned {
    type Value = PinInput;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a start's binding, with or without how its run is judged")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut octets: A) -> Result<PinInput, A::Error> {
        let mut bytes = Vec::new();
        while let Ok(Some(octet)) = octets.next_element::<u8>() {
            bytes.push(octet);
        }
        if let Some(pin) = Pinning::read(&bytes) {
            return Ok(PinInput::Plain(pin));
        }
        let judged = postcard::take_from_bytes::<JudgedPin>(&bytes);
        match judged {
            Ok((pin, [])) => Ok(PinInput::Judged(Box::new(pin))),
            _ => Err(A::Error::custom("no form of a start's binding")),
        }
    }
}

/// The scope a judged run's workload runs in, whose spec is a [`JudgedSpec`].
pub const JUDGED_SCOPE: Name = Name::new("train.scope.judged");

/// The spec bytes of a judged run's workload: those of the trainer's spec of a run that pinned a plan, each field
/// written, then the build steps its start pinned, then how the run is judged. The scope runs it as a trainer's
/// workload, its build steps first, and shows its program the checkpoint the run goes on from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgedSpec {
    pub spec: Id,
    pub training: (BlobHash, Id),
    pub base: CheckpointPin,
    pub recipe: String,
    pub plan: PinnedPlan,
    pub on_disk: Option<OnDisk>,
    pub build: Vec<PinnedStep>,
    pub judging: Judging,
}

impl JudgedSpec {
    /// The spec of a trainer's workload that pinned a plan, with its build steps and the judging; `None` without a
    /// plan.
    pub fn of(built: BuiltSpec, judging: Judging) -> Option<JudgedSpec> {
        let TrainerSpec {
            spec,
            training,
            base,
            recipe,
            plan,
            on_disk,
        } = built.spec;
        Some(JudgedSpec {
            spec,
            training,
            base,
            recipe,
            plan: plan?,
            on_disk,
            build: built.build,
            judging,
        })
    }

    /// The trainer's spec it holds, with its build steps.
    pub fn trainer(&self) -> BuiltSpec {
        let spec = TrainerSpec {
            spec: self.spec,
            training: self.training,
            base: self.base.clone(),
            recipe: self.recipe.clone(),
            plan: Some(self.plan.clone()),
            on_disk: self.on_disk.clone(),
        };
        let build = self.build.clone();
        BuiltSpec { spec, build }
    }
}

/// The scope an evaluation's workload runs in, whose spec is an [`EvaluationSpec`].
pub const EVALUATION_SCOPE: Name = Name::new("train.scope.evaluation");

/// What an evaluation pinned before its unit runs: the program, by the version the run pinned, and its entry; the
/// command; and the files the unit is shown beside the program's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationPinned {
    pub program: PinnedVersion,
    pub entry: FilePin,
    pub argv: Vec<String>,
    /// The held-out part under its name, then each file of the run's result under its own.
    pub shown: Vec<FilePin>,
    /// The file the evaluation program writes its record into: the workload's one output.
    pub record: String,
}

/// The spec bytes of an evaluation's workload (`WorkloadPin.spec` of [`EVALUATION_SCOPE`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationSpec {
    /// Made of the run's spec and of all that was pinned ([`crate::pure::spec_of_evaluation`]): the stage the unit
    /// reads its files from is named by it.
    pub spec: Id,
    /// The spec of the run whose result it evaluates.
    pub run: Id,
    pub pinned: EvaluationPinned,
}

/// `train.evaluate`: the run whose result its own evaluation judges, and where that runs. Asked again, it follows the
/// evaluation to its order and takes its record once it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluateArgs {
    pub run: Id,
    pub destination: Destination,
}

/// A run's evaluation, in the row beside the run (`<run>/evaluation`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvaluationRow {
    pub spec: Id,
    pub pinned: EvaluationPinned,
    pub destination: Destination,
    pub state: EvaluationState,
}

/// Where an evaluation stands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum EvaluationState {
    /// Its workload waits for the ticket its lead names it in.
    Ticketed {
        workload: Id,
        lead: Id,
        request: Id,
    },
    Ordered {
        order: Id,
    },
    /// Its program handed back its record.
    Evaluated {
        record: Vec<Named>,
    },
    /// It ended with no record that is one: why.
    Failed {
        why: Name,
    },
}

/// `train.evaluate`'s answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvaluationOutcome {
    pub run: Id,
    pub state: EvaluationState,
}

/// What the host measured of a run itself: no number of a program's is here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRecord {
    /// The time the machine was taken by the run's attempts, all of them, as `gpu-jobs` counted it.
    pub occupied_ms: u64,
    /// Whether the cards the run's processes were on held no other process at any look while it ran: `None` when
    /// nobody could tell (no look found it on a card, or no scope here says).
    pub card_alone: Option<bool>,
    /// The kept checkpoint the run went on from.
    pub went_on_from: Option<GoOnFrom>,
}

/// What a take keeps of a run here once it is over, in the row beside it (`<run>/records`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunRecords {
    /// The training program's own record, as it wrote it: empty when the start names none, or when no attempt
    /// succeeded.
    pub program: Vec<Named>,
    pub host: HostRecord,
}

/// `train.records`: how a run is judged, all in one read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunJudged {
    pub run: Id,
    /// What its start named beside its plan; `None` when it named nothing.
    pub judging: Option<Judging>,
    /// What its training program handed back and what the host measured, once a take found it over.
    pub records: Option<RunRecords>,
    /// Its evaluation, once one was asked for.
    pub evaluation: Option<EvaluationRow>,
}

/// `train.cards.alone`: the attempts of a run here, by their keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardsAsk {
    pub attempts: Vec<Id>,
}

/// What the host's scope saw of those attempts on the cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardsSeen {
    /// Whether every one was found on a card, and never beside another process on one: `None` when one was never
    /// found on a card, or this host does not watch them.
    pub alone: Option<bool>,
}

/// Which record of a run a goal's number is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordOf {
    /// The record its evaluation handed back.
    Evaluation,
    /// The record its training program handed back.
    Program,
    /// What the host measured: `occupied_ms`, a time.
    Host,
}

/// Which way a number is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Better {
    Lower,
    Higher,
}

/// One number a goal judges by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalNumber {
    pub of: RecordOf,
    pub name: String,
    pub better: Better,
    /// The number is a time: it counts only for a run that held its card alone, and whole.
    pub timed: bool,
    /// How large a gain has to be before it counts, as for `train.test`: `Noise`, more than twice the noise of the
    /// pairs; or `Thousandths` of the number's unit.
    pub margin: Margin,
}

/// How a goal reads the numbers of the seeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Statistic {
    /// The mean of the pairs' differences.
    Mean,
    /// Each version's worst seed.
    Worst,
    /// The mean, once a one-sided paired t-test puts it past the bar at this significance.
    MeanUnderBar { significance_thousandths: u32 },
}

/// What a campaign's goal names: the seeds every version runs once each, the number that is its axis and those that
/// are its floors, how the seeds are read, and whether the spans of a run that went on from a kept checkpoint are
/// added to those of the run that kept it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    pub seeds: Vec<u64>,
    pub axis: GoalNumber,
    pub floors: Vec<GoalNumber>,
    pub statistic: Statistic,
    pub add_spans: bool,
}

/// `train.judge`: the runs of the version that stands and of the one judged against it, one of each seed the goal
/// names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeArgs {
    pub incumbent: Vec<Id>,
    pub challenger: Vec<Id>,
    pub goal: Goal,
}

/// What a goal's statistic found of one number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Found {
    Better,
    Worse,
    /// Neither past the margin.
    Even,
    /// Not to be read: why.
    Unknown {
        why: String,
    },
}

/// One number as `train.judge` read it: each version's value at each seed, in the goal's order, the gain the
/// statistic found and the margin it had to pass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NumberJudged {
    pub of: RecordOf,
    pub name: String,
    pub found: Found,
    pub incumbent: Vec<f64>,
    pub challenger: Vec<f64>,
    pub gain: Option<f64>,
    pub margin: Option<f64>,
}

/// The verdict on the version judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// Better on the axis, and worse on no floor.
    Better,
    NotBetter,
    /// A number it needs is not to be read.
    Unknown,
}

/// `train.judge`'s answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JudgeSeen {
    pub verdict: Verdict,
    pub axis: NumberJudged,
    pub floors: Vec<NumberJudged>,
}
