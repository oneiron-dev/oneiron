//! How a run came to be: the receipt its row carries, and the answer of `train.read` that shows it.
//!
//! The row is stored by name, so a row written before it had a receipt reads back as it was written, with none. The
//! answer is read by position, so what it gained since its first form stands at its end ([`Tails`]).

use super::{
    CheckpointPin, FileKind, FilePin, PartPin, PinnedPlan, ProbePlan, RunRow, RunSeen, RunState,
    RunsOn, Score, Seat,
};
use core_pack_api::SettingsInForce;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Moment, Place};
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
        } = told;
        self.settings = self.settings.take().or(settings);
        self.base = self.base.take().or(base);
        self.recipe = self.recipe.take().or(recipe);
        self.program = self.program.or(program);
        self.order = self.order.or(order);
        self.result = self.result.or(result);
        self.plan = self.plan.take().or(plan);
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

/// What the answer gained since its first form. An answer that ends at the score has none of it, and one of a run that
/// pinned no plan ends at the files.
#[derive(Default, Serialize, Deserialize)]
struct Tails {
    receipt: Option<ReceiptSent>,
    files: Vec<FilePin>,
    /// The plan of the receipt's launch.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "read_tail"
    )]
    plan: Option<PinnedPlan>,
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

/// The same for what one step told. Only a launch pins a plan, and that goes to the tails.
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
        } = seen;
        let mut receipt = row.receipt.take();
        let plan = receipt
            .as_mut()
            .and_then(|receipt| receipt.launch.plan.take());
        let receipt = receipt.map(ReceiptSent);
        Answered {
            run,
            row,
            score,
            tails: Tails {
                receipt,
                files,
                plan,
            },
        }
    }
}

impl From<Answered> for RunSeen {
    fn from(sent: Answered) -> RunSeen {
        let Tails {
            receipt,
            files,
            plan,
        } = sent.tails;
        let receipt = receipt.map(|ReceiptSent(mut receipt)| {
            receipt.launch.plan = plan;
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
