//! The pack's input and output forms, encoded with postcard, and the stored form of its record. The core never reads
//! them; their names in the declaration are [`names`]. Another pack's builder calls the verbs with these forms (the
//! job folder's `NAMES.md` spells each one).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const CAPTURE_ARGS: Name = Name::new("correction.form.capture_args");
    pub const CAPTURED: Name = Name::new("correction.form.captured");
    pub const VOID_ARGS: Name = Name::new("correction.form.void_args");
    pub const VOIDED: Name = Name::new("correction.form.voided");
    pub const READ_ARGS: Name = Name::new("correction.form.read_args");
    pub const RECORD_SEEN: Name = Name::new("correction.form.record_seen");
    pub const LIST_ARGS: Name = Name::new("correction.form.list_args");
    pub const RECORDS: Name = Name::new("correction.form.records");
    pub const TALLY_ARGS: Name = Name::new("correction.form.tally_args");
    pub const TALLY: Name = Name::new("correction.form.tally");
    pub const PAIRS_ARGS: Name = Name::new("correction.form.pairs_args");
    pub const PAIRS: Name = Name::new("correction.form.pairs");
    pub const STREAK_ARGS: Name = Name::new("correction.form.streak_args");
    pub const STREAK: Name = Name::new("correction.form.streak");
}

/// The most bytes of a model pin, a type of task or a class of act (each is a name, never words of a person).
pub const NAME_BYTES: usize = 128;
/// The most records one list, tally, streak or pairs read walks: a ceiling that keeps the process alive, set high;
/// past it the read is refused and says so.
pub const READ_BOUND: usize = 100_000;
/// The most bytes of one version's text the measure or `pairs` reads back: a ceiling of the same kind.
pub const TEXT_BYTES: usize = 16 << 20;

/// How a person settled a piece of an agent's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Settled {
    /// Let stand as proposed: no delta, no final version.
    Untouched,
    /// Changed before it stood: a final version, a measure.
    Changed,
    /// Rejected: no final version.
    Rejected,
}

/// One end of a piece of work: the row that holds the version (a fork of `documents`, a head move, an entity) and
/// the version number inside it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VersionRef {
    pub row: RowKey,
    pub version: u64,
}

/// Who drafted the work. Until the core reads a run's record (needs G15, G61) the caller says it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DraftedBy {
    /// The agent that drafted it.
    pub agent: Id,
    /// The model that answered, at its revision (`provider/name@revision`); empty when not known.
    pub model_pin: String,
    /// The type of task inside which its tally is kept.
    pub task_type: String,
}

/// `correction.capture`: the settlement, how it was settled, the ends and who drafted the work. The place is the
/// call's. There is no size here: the pack measures. Any byte past this form refuses the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureArgs {
    /// The row of the settlement (a head move of `documents`, a settled ask of Check-in). The record's id comes from it.
    pub settlement: RowKey,
    pub settled: Settled,
    /// The proposed version; for untouched work the version that stood.
    pub proposed: VersionRef,
    /// The final version: only for changed work.
    pub final_version: Option<VersionRef>,
    pub drafted_by: DraftedBy,
    /// The class of the act the work was (a Check-in class name), for the streak.
    pub act_class: String,
}

/// What `capture` answers: the record's id, the state, and whether this call wrote it (false: the settlement already
/// had its record).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Captured {
    pub record: Id,
    pub settled: Settled,
    pub written: bool,
}

/// `correction.void`: the record a later record voids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoidArgs {
    pub record: Id,
}

/// What `void` answers: the voided record, and whether this call wrote the void (false: it was voided before).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voided {
    pub record: Id,
    pub written: bool,
}

/// The way a change was measured, in the order they are tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Lane {
    /// The edits the person made, as recorded.
    RecordedEdits,
    /// A diff of the fields of a structured body.
    FieldDiff,
    /// A diff of the text of the two versions (words, refined to characters).
    TextDiff,
}

/// The counts of a measure, in the unit its lane counts (characters for the text lanes, leaves for the field diff).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Counts {
    pub added: u32,
    pub removed: u32,
    pub kept: u32,
    pub moved: u32,
    /// The diff hit its own bound: the counts are an upper bound, not an exact script.
    pub approx: bool,
}

/// The measure of changed work: the lane, the counts, the size and the version of the measure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Measured {
    pub lane: Lane,
    pub counts: Counts,
    /// The size of the change per mille: `(added + removed + moved_weight · moved) / (len_before + len_after)`.
    pub size_per_mille: u32,
    /// The version of the measure's code.
    pub measure_version: u32,
    /// The weight of a moved part, per mille, in force when it was measured (`correction.measure.moved`).
    pub moved_per_mille: u32,
}

/// The stored form of a record (a row of `correction.record`, written by name). Refs and counts; no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordRow {
    pub settlement: RowKey,
    pub settled: Settled,
    pub proposed: VersionRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_version: Option<VersionRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<Measured>,
    pub drafted_by: DraftedBy,
    pub act_class: String,
    /// Set on a record that voids another: the id of the record it voids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voids: Option<Id>,
}

/// `correction.read`: one record by its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub record: Id,
}

/// One record as a read gives it: its fields, whether a later record voids it, when and by whom it was settled.
/// (An output form is positional: no field of it is skipped.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordSeen {
    pub record: Id,
    pub settlement: RowKey,
    pub settled: Settled,
    pub proposed: VersionRef,
    pub final_version: Option<VersionRef>,
    pub measured: Option<Measured>,
    pub drafted_by: DraftedBy,
    pub act_class: String,
    pub voided: bool,
    pub settled_at: Moment,
    pub settled_by: Id,
}

/// `correction.list`: the newest records at the call's place, narrowed by agent and type of task.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ListArgs {
    pub agent: Option<Id>,
    pub task_type: Option<String>,
    pub count: Option<u32>,
}

/// `correction.tally`: a subject inside one type of task. `None` takes every agent, model or class.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TallyArgs {
    pub agent: Option<Id>,
    pub model_pin: Option<String>,
    pub task_type: String,
    pub act_class: Option<String>,
}

/// What `tally` answers: three counts and the mean size of changed work, per mille, under the measure in force. No text.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Tally {
    pub untouched: u64,
    pub changed: u64,
    pub rejected: u64,
    pub mean_size_per_mille: u32,
    pub measure_version: u32,
    /// For a model with fewer own runs than the carried prior's weight: the most recent other model's score for the
    /// same type of task and measure, marked carried. Its runs stay the other model's evidence.
    pub carried: Option<CarriedPrior>,
}

/// The carried prior of a tally (old `routing/prior.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedPrior {
    pub from_model_pin: String,
    pub mean_size_per_mille: u32,
    /// The weight of the prior, in runs.
    pub weight_runs: u64,
    /// The subject's own runs are still under the weight.
    pub untested: bool,
}

/// `correction.streak`: an agent and a class of act, at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreakArgs {
    pub agent: Id,
    pub act_class: String,
}

/// What `streak` answers: untouched in a row (newest first), every correction drawn, and the lower bound of the
/// posterior, per mille.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Streak {
    pub untouched_in_a_row: u32,
    pub corrections: u32,
    pub lower_bound_per_mille: u32,
}

/// `correction.pairs`: changed work at the call's place, narrowed by agent and type of task.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PairsArgs {
    pub agent: Option<Id>,
    pub task_type: Option<String>,
    pub count: Option<u32>,
}

/// One pair: the record and the two bodies, as the caller may read them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub record: Id,
    pub proposed: String,
    pub final_text: String,
}

/// Pairs left out, counted under their reason (a word of this pack or of the core).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub reason: String,
    pub count: u32,
}

/// What `pairs` answers.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Pairs {
    pub pairs: Vec<Pair>,
    pub left_out: Vec<LeftOut>,
}
