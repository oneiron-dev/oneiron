//! How a run came to be: the receipt its row carries, and the answer of `train.read` that shows it.
//!
//! The row is stored by name, so a row written before it had a receipt reads back as it was written, with none. The
//! answer is read by position, so what it gained since its first form stands at its end ([`Tails`]).

use super::{
    Binding, BuildSeen, CheckpointPin, FileKind, FilePin, Measure, PartPin, PinnedPlan,
    ProbeOutcome, ProbePlan, RunRead, RunRow, RunSeen, RunState, RunsOn, Score, Seat, TestSeen, gpu,
};
use crate::timeline::DataTimeline;
use core_pack_api::SettingsInForce;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::BlobHash;
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::marker::PhantomData;

/// The receipt of a run. The cut is taken down by the act that made it, from what that act answers, and no later
/// write changes it; the launch and the take add what they did. Like the rest of the run's row it holds ids, hashes,
/// counts, flags, names and pins, never a text a person typed: no erase reaches it.
///
/// Every field is always written, an empty one too: the row names its fields, but `train.read` answers them by
/// position, where a field left out would shift what follows. A field added since stands in the answer's tails.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunReceipt {
    /// Whose act prepared the cut, as the Gate proved it.
    pub prepared_by: Holder,
    /// Who the call said it was for, as an agent's says of its person, else the actor. The Gate asks this holder's
    /// powers too and proves nothing more of it.
    pub prepared_for: Holder,
    /// The act that prepared it, and the place it was judged at.
    pub act: Id,
    pub place: Place,
    /// The split choice: the share of sources held out, in thousandths; 0 for a cut whose held-out rows were named, or
    /// that has none. Each line's side is in its pin (`OccurrencePin`).
    pub held_out_permille: u16,
    pub training: PartPin,
    pub held_out: PartPin,
    /// The contents that stand in both parts, counted by their exact hash.
    pub exact_overlaps: u64,
    /// The rows left out, counted by reason.
    pub left_out: Vec<(Name, u64)>,
    pub launch: RunDetails,
    pub take: RunDetails,
}

/// What one step of a run, its launch or its take, adds to the receipt. `None`: the step did not tell it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunDetails {
    /// The pack's Settings in force for the step, each that is a flag, a number or a name. A value that may hold what a
    /// person typed (a text, a list, a map) is not here.
    pub settings: Option<SettingsInForce>,
    pub base: Option<CheckpointPin>,
    pub recipe: Option<String>,
    /// The workload pinned at `gpu-jobs`: the trainer's scope with its arguments, its spec and the outputs it keeps.
    /// A service outside runs a program of its own and does not name it.
    pub program: Option<Id>,
    /// The order placed at `gpu-jobs`.
    pub order: Option<Id>,
    /// The digest of the checkpoint kept (`pure::checkpoint_digest`), whose files are `RunSeen::files`.
    pub result: Option<Id>,
    /// What a start by a skill's version pinned. Left out of the row of a run that pinned none, which is written again
    /// as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<PinnedPlan>,
    /// What the compute told of the run when a take found it over, whatever it left. Left out like the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Evidence>,
    /// What the attempt the run's files are of ran on, as its machine read it: the card it was given, and the versions
    /// of the card's driver, of the kernel and of each tool asked for. Left out like the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran_on: Option<gpu::RanOn>,
}

/// What the compute told of a run beside its files: `gpu-jobs` of the order and every attempt at it, or a service
/// outside in its report. It is their word: the pack proves none of it, and leaves empty what they did not tell. No
/// form of either names a teacher, declared or observed, so none is here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub controls: Option<Controls>,
    /// Every attempt at the order by its number, a failed one too.
    pub attempts: Vec<Attempt>,
    /// The number of the attempt that succeeded: the run's files are this one's and no other's.
    pub succeeded: Option<u16>,
    /// The producer's own measures.
    pub measures: Vec<Measure>,
    /// Each probe as the trainer read it on the checkpoint and on its export.
    pub probes: Vec<ProbeOutcome>,
    /// The phases the recipe planned, and apart from them those that ran, a failed one too.
    pub phases: Option<DataTimeline>,
    /// How many measures, probes and timelines the service told that are not here: past `pure::TOLD_MAX`, not
    /// finite, or a timeline that breaks a rule.
    pub left_out: u64,
}

/// The bounds an order ran under, and the stop asked of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Controls {
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub whole_machine: bool,
    /// Each claim: the kind of device, how many, and the memory of each in MiB.
    pub devices: Vec<(Name, u32, u64)>,
    pub cutoff_ms: Option<u64>,
    pub network: Name,
    /// The causes after which the order asked for another try.
    pub retry_on: Vec<Name>,
    /// The word of the stop, and when it was asked.
    pub stop: Option<(Name, Moment)>,
}

/// One attempt at a run's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    pub n: u16,
    pub machine: Id,
    /// The devices it was given, each by its id on the machine.
    pub devices: Vec<String>,
    /// The rented box it ran in and the hold on the money for it; `None` on the owner's own machine.
    pub box_id: Option<Id>,
    pub hold: Option<Id>,
    pub started_at: Moment,
    /// `None`: `gpu-jobs` knows of no end.
    pub end: Option<AttemptEnd>,
}

/// How an attempt ended, and what it cost: the time its machine was taken.
// OWN FORM: what a run's receipt keeps of it. The members are those of `gpu-jobs`' `End`, in an order of this pack's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptEnd {
    pub cause: Name,
    pub exit: Option<i32>,
    pub occupied_ms: u64,
    /// The digest of its latest complete checkpoint.
    pub checkpoint: Option<BlobHash>,
}

impl RunDetails {
    /// Adds what a step tells. What was told before stays: a step settled later, or done again, rewrites none of it.
    pub fn add(&mut self, told: RunDetails) {
        let RunDetails {
            settings,
            base,
            recipe,
            program,
            order,
            result,
            plan,
            evidence,
            ran_on,
        } = told;
        self.settings = self.settings.take().or(settings);
        self.base = self.base.take().or(base);
        self.recipe = self.recipe.take().or(recipe);
        self.program = self.program.or(program);
        self.order = self.order.or(order);
        self.result = self.result.or(result);
        self.plan = self.plan.take().or(plan);
        self.evidence = self.evidence.take().or(evidence);
        self.ran_on = self.ran_on.take().or(ran_on);
    }
}

/// [`RunSeen`] as it is sent: the answer's first form (the run, its row without a receipt, the score), then its
/// tails. A reader of the first form reads all of it and stops there.
#[derive(Serialize, Deserialize)]
pub(super) struct Answered {
    run: Id,
    #[serde(with = "RowAnswered")]
    row: RunRow,
    score: Option<Score>,
    #[serde(default, deserialize_with = "read_tail")]
    tails: Tails,
}

/// What the answer gained since its first form. An answer that ends at the score has none of it; any other is written
/// and read whole, so one that was cut is refused, and never read as that of a run that pinned no plan or whose take
/// heard nothing.
#[derive(Default, Serialize, Deserialize)]
struct Tails {
    receipt: Option<ReceiptSent>,
    files: Vec<FilePin>,
    /// The plan of the receipt's launch.
    plan: Option<PinnedPlan>,
    /// The evidence of its take.
    evidence: Option<Evidence>,
    tests: Vec<TestSeen>,
    binding: Option<Binding>,
    /// What its take heard the run ran on.
    ran_on: Option<gpu::RanOn>,
    /// The build steps the run's start pinned, and what became of each that ran. Left out of the answer of a run that
    /// pinned none, which has the bytes of before.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "read_tail"
    )]
    build: Option<BuildSeen>,
}

#[derive(Serialize, Deserialize)]
struct ReceiptSent(#[serde(with = "ReceiptAnswered")] RunReceipt);

/// A receipt inside the answer, each field in its published place, as [`RowAnswered`] is for the row.
#[derive(Serialize, Deserialize)]
#[serde(remote = "RunReceipt")]
struct ReceiptAnswered {
    prepared_by: Holder,
    prepared_for: Holder,
    act: Id,
    place: Place,
    held_out_permille: u16,
    training: PartPin,
    held_out: PartPin,
    exact_overlaps: u64,
    left_out: Vec<(Name, u64)>,
    #[serde(with = "DetailsAnswered")]
    launch: RunDetails,
    #[serde(with = "DetailsAnswered")]
    take: RunDetails,
}

/// The same for what one step told. Only a launch pins a plan, and only a take hears evidence and what the run ran on:
/// all three go to the tails.
#[derive(Serialize, Deserialize)]
#[serde(remote = "RunDetails")]
struct DetailsAnswered {
    settings: Option<SettingsInForce>,
    base: Option<CheckpointPin>,
    recipe: Option<String>,
    program: Option<Id>,
    order: Option<Id>,
    result: Option<Id>,
    #[serde(skip)]
    plan: Option<PinnedPlan>,
    #[serde(skip)]
    evidence: Option<Evidence>,
    #[serde(skip)]
    ran_on: Option<gpu::RanOn>,
}

/// A run's row inside the answer, each field in its published place and always written. It names every field of
/// [`RunRow`], or it does not compile: a field added to the row goes to the tails, as the receipt does, or it would
/// shift the score.
#[derive(Serialize, Deserialize)]
#[serde(remote = "RunRow")]
struct RowAnswered {
    seat: Seat,
    started_by: Id,
    made_at: Moment,
    training: PartPin,
    held_out: PartPin,
    others_joined: Vec<String>,
    runs_on: RunsOn,
    base: Option<CheckpointPin>,
    recipe: String,
    spec: Option<Id>,
    state: RunState,
    checkpoint: Option<Id>,
    replaced: Option<Vec<String>>,
    sets: Vec<Id>,
    probes: Option<ProbePlan>,
    writes: Vec<(FileKind, String)>,
    #[serde(skip)]
    receipt: Option<RunReceipt>,
}

impl From<RunSeen> for Answered {
    fn from(seen: RunSeen) -> Answered {
        let RunSeen {
            run,
            mut row,
            score,
            files,
            tests,
            binding,
        } = seen;
        let mut receipt = row.receipt.take();
        let of_steps = receipt.as_mut().map(|receipt| {
            let RunReceipt { launch, take, .. } = receipt;
            (launch.plan.take(), take.evidence.take(), take.ran_on.take())
        });
        let (plan, evidence, ran_on) = of_steps.unwrap_or_default();
        let receipt = receipt.map(ReceiptSent);
        Answered {
            run,
            row,
            score,
            tails: Tails {
                receipt,
                files,
                plan,
                evidence,
                tests,
                binding,
                ran_on,
                build: None,
            },
        }
    }
}

impl From<RunRead> for Answered {
    fn from(read: RunRead) -> Answered {
        let mut sent = Answered::from(read.seen);
        sent.tails.build = read.build;
        sent
    }
}

impl From<Answered> for RunRead {
    fn from(mut sent: Answered) -> RunRead {
        let build = sent.tails.build.take();
        let seen = RunSeen::from(sent);
        RunRead { seen, build }
    }
}

impl From<Answered> for RunSeen {
    fn from(sent: Answered) -> RunSeen {
        let Tails {
            receipt,
            files,
            plan,
            evidence,
            tests,
            binding,
            ran_on,
            build: _,
        } = sent.tails;
        let receipt = receipt.map(|ReceiptSent(mut receipt)| {
            receipt.launch.plan = plan;
            receipt.take.evidence = evidence;
            receipt.take.ran_on = ran_on;
            receipt
        });
        RunSeen {
            run: sent.run,
            row: RunRow {
                receipt,
                ..sent.row
            },
            score: sent.score,
            files,
            tests,
            binding,
        }
    }
}

/// Reads what a form gained at its end, or none of it where an earlier form ends. Postcard does not apply
/// `serde(default)` at the end of its input, but its reader gives no size hint for a tuple of more fields than it has
/// bytes left: for one field, that is no byte at all. A tail that is begun has to be whole, so a cut form is refused
/// and never read as a shorter one.
pub(super) fn read_tail<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    if from.is_human_readable() {
        return T::deserialize(from);
    }
    struct Tail<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de> + Default> Visitor<'de> for Tail<T> {
        type Value = T;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a tail of the form, or the form's end")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<T, A::Error> {
            if seq.size_hint().is_none() {
                return Ok(T::default());
            }
            seq.next_element()?
                .ok_or_else(|| A::Error::missing_field("tail"))
        }
    }
    from.deserialize_tuple(1, Tail(PhantomData))
}
