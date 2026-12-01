//! The pack's forms: the arguments inside the core's frame and the output bytes of each verb, and the
//! stored forms of its own rows, encoded with postcard (fields in the order written, enum variants
//! numbered from 0 in the order written). The forms live here once (the old `annotation.rs`,
//! `claim_vad.rs` and `trigger.rs` only named the store's types again and are not carried).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const READ_ARGS: Name = Name::new("affect.form.read_args");
    pub const READ_OUTPUT: Name = Name::new("affect.form.read_output");
    pub const LOOKUP_ARGS: Name = Name::new("affect.form.lookup_args");
    pub const LOOKUP_OUTPUT: Name = Name::new("affect.form.lookup_output");
    pub const STATE_GET_ARGS: Name = Name::new("affect.form.state_get_args");
    pub const STATE_GET_OUTPUT: Name = Name::new("affect.form.state_get_output");
    pub const ANNOTATE_ARGS: Name = Name::new("affect.form.annotate_args");
    pub const ANNOTATE_OUTPUT: Name = Name::new("affect.form.annotate_output");
    pub const REMOVE_ARGS: Name = Name::new("affect.form.remove_args");
    pub const REMOVE_OUTPUT: Name = Name::new("affect.form.remove_output");
    pub const HEARD: Name = Name::new("affect.form.heard");
    pub const MARKED: Name = Name::new("affect.form.marked");
    pub const RATE_ARGS: Name = Name::new("affect.form.rate_args");
    pub const RATE_OUTPUT: Name = Name::new("affect.form.rate_output");
    pub const PROCESSED_ARGS: Name = Name::new("affect.form.processed_args");
    pub const PROCESSED_OUTPUT: Name = Name::new("affect.form.processed_output");
    pub const COPING_RECORD_ARGS: Name = Name::new("affect.form.coping_record_args");
    pub const COPING_UPDATE_ARGS: Name = Name::new("affect.form.coping_update_args");
    pub const COPING_WITHDRAW_ARGS: Name = Name::new("affect.form.coping_withdraw_args");
    pub const COPING_OUTPUT: Name = Name::new("affect.form.coping_output");
    pub const DERIVE_ARGS: Name = Name::new("affect.form.derive_args");
    pub const DERIVE_OUTPUT: Name = Name::new("affect.form.derive_output");
}

/// The ceiling in code on a list the caller hands in (claims asked, turns named): it keeps the process
/// alive and is no policy. A longer list is refused `affect.too_many`.
pub const MAX_ASKED: usize = 65_536;

/// The ceiling in code on the bytes of a resolution's text.
pub const MAX_RESOLUTION_BYTES: usize = 4_096;

/// A reading: valence from -1 to +1, arousal and dominance from 0 to 1, all finite. The same three
/// numbers, in the same order, as `tag.observation`'s `Vad` (`shared/names/tagging.md`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vad {
    pub valence: f32,
    pub arousal: f32,
    pub dominance: f32,
}

// ---------------------------------------------------------------- affect.read

/// `affect.read`: the claims to read the rating of, by the key of the claim's row
/// (`core_pack_api::rows::memory::claim_key`). At most [`MAX_ASKED`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ReadArgs {
    pub claims: Vec<RowKey>,
}

/// One entry for each asked claim that has a live rating the caller is shown, in the order asked. A
/// claim with no rating and a claim the caller may not read are left out alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadOutput {
    pub ratings: Vec<ClaimRating>,
}

/// A claim's live rating: the mean reading of its evidence turns, as stored (never aged: the fall of an
/// availability toward its floor is the ranking's, worked out from `age_ms`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaimRating {
    pub claim: RowKey,
    /// 1 for the first rating; each new rating of the claim is the next.
    pub generation: u32,
    pub vad: Vad,
    /// How many evidence turns the mean is of.
    pub evidence: u32,
    /// True when every reading in the mean was stale (its turn changed since it was read).
    pub stale: bool,
    pub made_at: Moment,
    /// `cx.at` of the read minus `made_at`, in milliseconds (0 when the clock reads earlier).
    pub age_ms: u64,
}

// ---------------------------------------------------------------- the stored rows

/// A row of `affect.vad`: a reading by hand on a turn or a message, written as the caller who made it.
/// KEY: table `affect.vad`, key bytes = the target's key bytes, then `/by/`, then the writer's id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VadRow {
    pub target: RowKey,
    pub vad: Vad,
    pub written_by: Id,
    pub written_at: Moment,
}

/// Whether a rating is the live one or was superseded by a later generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    Live,
    Superseded,
}

/// A row of `affect.claim_vad`: one generation of a claim's rating.
/// KEY: table `affect.claim_vad`, key bytes = the claim's key bytes, then `/g`, then the generation as 4
/// bytes big-endian. Its sources: the claim and every evidence turn in the mean.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaimVadRow {
    pub claim: RowKey,
    pub generation: u32,
    pub vad: Vad,
    pub evidence: Vec<RowKey>,
    pub stale: bool,
    pub made_at: Moment,
    pub standing: Standing,
}

/// A row of `affect.processed`: one generation of a claim's "worked through" mark.
/// KEY: table `affect.processed`, key bytes = the claim's key bytes, then `/p`, then the generation as 4
/// bytes big-endian. Its source: the claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessedRow {
    pub claim: RowKey,
    pub generation: u32,
    pub processed_at: Moment,
    pub resolution: Option<String>,
    pub standing: Standing,
}

// ---------------------------------------------------------------- writes by hand

/// `affect.annotate`: a reading on a turn or a message, by the key of its row. Called at the target's place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotateArgs {
    pub target: RowKey,
    pub vad: Vad,
}

/// What `affect.annotate` answers: the key of the reading's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotateOutput {
    pub row: RowKey,
}

/// `affect.annotate.remove`: the target whose reading by this caller goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveArgs {
    pub target: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveOutput {
    pub removed: bool,
}

/// `affect.processed.mark`: the claim worked through, and how (at most [`MAX_RESOLUTION_BYTES`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessedArgs {
    pub claim: RowKey,
    pub resolution: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessedOutput {
    pub row: RowKey,
    pub generation: u32,
}

// ---------------------------------------------------------------- the job for one claim

/// What `affect.rate.pay` (and `affect.mark`) answer. Counts and states, never words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RateOutcome {
    /// A new generation was written.
    Rated,
    /// The live generation already holds this value and this evidence: nothing written.
    Unchanged,
    /// No evidence turn carries a reading: nothing written (`affect.no_evidence`).
    NoEvidence,
    /// The claim is gone or no longer believed: its rows were deleted (`affect.cleared`).
    Cleared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateOutput {
    pub outcome: RateOutcome,
    pub generation: u32,
}

/// What the entry that hears answers: how many claims it armed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marked {
    pub armed: u32,
}

// ---------------------------------------------------------------- coping

/// A way of coping: the six ways of emotion regulation the old ledger knew (old
/// `oneiron-store/src/write_envelope/coping_outcome.rs`, `CopingStrategy`), in its order. The one list;
/// the lookup offers all six as general ways below the cold-start count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Way {
    /// Situation selection.
    SitSel,
    /// Situation modification.
    SitMod,
    /// Attentional deployment.
    AttDep,
    /// Cognitive change.
    CogChg,
    /// Response modulation.
    ResMod,
    /// Flexibility of regulation.
    ERFlex,
}

impl Way {
    /// Every way, in the old ledger's order; no way is ranked above another.
    pub const ALL: [Way; 6] = [Way::SitSel, Way::SitMod, Way::AttDep, Way::CogChg, Way::ResMod, Way::ERFlex];
}

/// The value of an `affect.coping` claim, written in the claim's text by `sums::coping_text`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopingValue {
    pub way: Way,
    /// The reading after minus the reading before.
    pub delta: Vad,
    /// The caller's confidence in the outcome, thousandths (0 to 1000).
    pub confidence: u32,
    /// Whether the change helped (`sums::coping_helped`).
    pub helped: bool,
    /// How many outcomes this claim stands for (at least 1).
    pub seen: u32,
    /// The reading before (the baseline turn's), the state the lookup compares by.
    pub before: Vad,
}

/// `affect.coping.record`: the person the claim is about (their entity), the way, and the two turns.
/// Called at the person's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopingRecordArgs {
    pub person: Id,
    pub way: Way,
    pub before: RowKey,
    pub after: RowKey,
    /// Thousandths, 0 to 1000.
    pub confidence: u32,
}

/// `affect.coping.update`: the live claim and the two turns of the new outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopingUpdateArgs {
    pub claim: RowKey,
    pub before: RowKey,
    pub after: RowKey,
    /// Thousandths, 0 to 1000.
    pub confidence: u32,
}

/// `affect.coping.withdraw`: the live claim to withdraw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopingWithdrawArgs {
    pub claim: RowKey,
}

/// What the coping writes answer: the claim's key and its count.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopingOutput {
    pub claim: RowKey,
    pub seen: u32,
}

/// `affect.coping.lookup`: the person, and the current turn whose reading is the state to look near (the
/// old door's `current_turn_ref`; a turn with no reading is refused `affect.no_reading`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupArgs {
    pub person: Id,
    pub turn: RowKey,
}

/// The ways, best first; `general` true for a general way offered below the cold-start count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LookupOutput {
    pub ways: Vec<WayOffered>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WayOffered {
    pub way: Way,
    /// Thousandths.
    pub confidence: u32,
    pub seen: u32,
    pub general: bool,
    /// The claim it is read from; `None` for a general way.
    pub claim: Option<RowKey>,
}

// ---------------------------------------------------------------- state

/// The value of an `affect.state` claim, written in the claim's text by `sums::state_text`.
/// Every share is in thousandths; the parts are counts over the person's own records.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateValue {
    /// The joined value, thousandths.
    pub composite: u32,
    /// The mean reading of the window.
    pub vad: Vad,
    /// The share of the window's tasks completed against the window before (`affect.state.goal_velocity`).
    pub goal_velocity: u32,
    /// The share of the window's days on which the person spoke (`affect.state.engagement`).
    pub engagement: u32,
    pub window_from: Moment,
    pub window_to: Moment,
    pub readings: u32,
}

/// `affect.state.get`: the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateGetArgs {
    pub person: Id,
}

/// The live state, when the caller may read every row it was made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StateGetOutput {
    pub state: Option<StateSeen>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateSeen {
    pub claim: RowKey,
    pub value: StateValue,
}

/// `affect.state.derive`: by hand, the persons to derive for (every person with readings when empty).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DeriveArgs {
    pub persons: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeriveOutput {
    pub states: u32,
}
