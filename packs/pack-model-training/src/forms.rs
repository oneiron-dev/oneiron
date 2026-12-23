//! The pack's input and output forms, encoded with postcard, fields in the order written. The core never reads
//! them; their names in the declaration are [`names`]. The forms of `gpu-jobs` this pack places an order with are
//! spelt again in [`gpu`], byte for byte from that pack's published names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[path = "run_details.rs"]
mod run_details;
#[path = "skill_forms.rs"]
pub mod skills;
#[path = "start_plan.rs"]
mod start_plan;
#[path = "test_forms.rs"]
mod test_forms;
pub use run_details::{Attempt, AttemptEnd, Controls, Evidence, RunDetails, RunReceipt};
pub use start_plan::{
    Base, Destination, Layout, PinnedPlan, PinnedVersion, Selected, SkillStart, StartInput,
    StartPlan,
};
pub use test_forms::{
    AnswerPin, AnswerText, Answers, CasePin, EvaluatorAsk, EvaluatorHeard, EvaluatorModel,
    EvidenceLink, LoadedHandle, Margin, Metric, OutputLink, Paired, PinTestArgs, PositionDelta,
    ProbeDelta, Reading, Served, Standing, TestArgs, TestCriterion, TestFailure, TestOutcome,
    TestPinned, TestPlan, TestRow, TestScored, TestSeen, VersionScore, Winner,
};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("train.form.nothing");
    pub const RUN_REF: Name = Name::new("train.form.run_ref");
    pub const RUN_OUTCOME: Name = Name::new("train.form.run_outcome");
    pub const RUN_SEEN: Name = Name::new("train.form.run_seen");
    pub const RUNS: Name = Name::new("train.form.runs");
    pub const INPUTS_ASK: Name = Name::new("train.form.inputs_ask");
    pub const INPUTS_SEEN: Name = Name::new("train.form.inputs_seen");
    pub const RESULT_ASK: Name = Name::new("train.form.result_ask");
    pub const RESULT_SEEN: Name = Name::new("train.form.result_seen");
    pub const PREPARE_ARGS: Name = Name::new("train.form.prepare_args");
    pub const PREPARED: Name = Name::new("train.form.prepared");
    pub const START_ARGS: Name = Name::new("train.form.start_args");
    pub const START_OUTSIDE_ARGS: Name = Name::new("train.form.start_outside_args");
    pub const BIND_ARGS: Name = Name::new("train.form.bind_args");
    pub const PIN_DISPATCH_ARGS: Name = Name::new("train.form.pin_dispatch_args");
    pub const TEST_ARGS: Name = Name::new("train.form.test_args");
    pub const PIN_TEST_ARGS: Name = Name::new("train.form.pin_test_args");
    pub const EVALUATOR_ASK: Name = Name::new("train.form.evaluator_ask");
    pub const EVALUATOR_HEARD: Name = Name::new("train.form.evaluator_heard");
    pub const COMPUTE_ASK: Name = Name::new("train.form.compute_ask");
    pub const COMPUTE_KEY: Name = Name::new("train.form.compute_key");
    pub const COMPUTE_STATE: Name = Name::new("train.form.compute_state");
    pub const COMPUTE_FETCH: Name = Name::new("train.form.compute_fetch");
    pub const COMPUTE_BYTES: Name = Name::new("train.form.compute_bytes");
    pub const BASE_FILE_IN: Name = Name::new("train.form.base_file_in");
    pub const BASE_MANIFEST: Name = Name::new("train.form.base_manifest");
    pub const FILE_PIN: Name = Name::new("train.form.file_pin");
    pub const CHECKPOINT_PIN: Name = Name::new("train.form.checkpoint_pin");
    /// The stored forms of the pack's own rows (written by name: a field may be added later).
    pub const RUN_ROW: Name = Name::new("train.form.run_row");
}

/// What a run trains: a role's binding (`model.roles`) or a question's head (`judge.head`), never both.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Seat {
    Role { role: String },
    Question { question: String },
}

/// One file, pinned by its name, its length and the core's hash of large bytes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FilePin {
    pub name: String,
    pub bytes: u64,
    pub hash: BlobHash,
}

/// A checkpoint: the model's name and every file of it, pinned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointPin {
    pub model: String,
    pub files: Vec<FilePin>,
}

/// The kind of a checkpoint's load file (old `CheckpointFileKind`): only these are a checkpoint's files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FileKind {
    Weights,
    Tokenizer,
    Config,
    Template,
    AdapterConfig,
}

/// `train.base.keep_file`: ONE file of a starting checkpoint (`model`, `<repository>@<revision>`, is every file's
/// source pin), its bytes checked against `file` before they are kept. A base arrives file by file, one act each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseFileIn {
    pub model: String,
    pub kind: FileKind,
    pub file: FilePin,
    pub bytes: Vec<u8>,
}

/// A kept base's manifest (`train.base.keep`'s input and its row): each file's kind, length and hash under the
/// source pin `model`. No word of a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseManifest {
    pub model: String,
    pub files: Vec<(FileKind, FilePin)>,
}

/// One part of a set (training or held-out), as a run names it: the hash of its bytes, how many rows and sources.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartPin {
    pub hash: BlobHash,
    pub rows: u32,
    pub sources: u32,
}

/// Where a run runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunsOn {
    /// Not started yet.
    NotYet,
    /// On the owner's own machines, through an order of `gpu-jobs`.
    Here,
    /// At a service on the owner's key, through the port `train.compute`, filled by a connector pack.
    Outside { filler: Name },
}

/// The state of a run (the design's part 4). Every state past `Prepared` is written only from an answer that
/// proves it: an order's id from `gpu.order.place`, a returned file set from the order's outputs or the service's
/// poll, a score from the evaluator's answers, the seat's key read back for `Bound`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunState {
    Prepared,
    Ordered {
        order: Id,
    },
    SentOut {
        key: Id,
    },
    Returned,
    CustodyFailed {
        word: Name,
    },
    Taken,
    /// A test is pinned and not over. `order`: the key of its comparison ([`TestRow`]).
    Testing {
        order: Id,
    },
    /// By the last test. `better`: the result won, and its export holds on every probe.
    Scored {
        better: bool,
    },
    /// Scored on cases that the run trained on as well: the score counts for nothing.
    Overlap,
    Binding,
    Bound,
    Unbound,
    Cancelled,
    Discarded,
    /// Sent to the service through the filler the row names, whose answer did not prove that the service holds the
    /// run (it could not tell, or its answer was not at hand). The binding is pinned: `train.take` looks the run up
    /// by its key; no start sends it again.
    SentUnconfirmed {
        key: Id,
    },
    /// The compute ended the run without a result (the service's word, or the order given up): written from that
    /// answer, never taken again.
    GivenUp {
        why: Name,
    },
    /// The binding (the filler or the order's place, the spec and the run's key) is committed and the dispatch may
    /// have happened: every later act settles THIS binding (asks the same filler about the same key, or places with
    /// the same caller's key) before anything new may be chosen.
    /// `workload`: a run here, the workload of `gpu-jobs` it was pinned to; a retry and a cancel place with it under
    /// the run's own key, and so find the run's one order.
    Dispatching {
        key: Id,
        workload: Option<Id>,
    },
    /// Every returned file matched its pin and is kept, the end was for this run and spec, and the trainer's probe
    /// report holds; the pack has NOT replayed the pinned probes itself (`train.test` does). Not `Returned`: nothing
    /// binds from it.
    KeptUnproved,
    /// A discard began: the state is committed before its first delete, and only a discard goes on from it, until
    /// both parts are gone and the run's row goes.
    Discarding,
    /// The binding is committed as in `Dispatching`, and the run's one order is a ticket's: `lead`, the run's starter,
    /// names this workload and this request in the ticket the plan names, and its carrier places the order. A later
    /// start, cancel or take follows the ticket to it.
    Ticketed {
        workload: Id,
        lead: Id,
        request: Id,
    },
    /// The last test ended without a score, by this word: it says nothing for the result. Another may follow.
    TestFailed {
        word: Name,
    },
}

/// `train.read`, `train.take`, `train.unbind`, `train.cancel`, `train.discard`: one run by its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRef {
    pub run: Id,
}

/// What a write answers: the run and its state. Never words, never bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutcome {
    pub run: Id,
    pub state: RunState,
}

/// `train.prepare`: what to train and which rows to cut the set from (each must be given by the caller's view). The
/// bytes of the caller's [`PrepareChoices`] may follow it ([`PrepareChosen`]); with none, the default ones hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrepareArgs {
    pub seat: Seat,
    pub rows: Vec<RowKey>,
    /// The share of sources held out, in thousandths: 1 to 999 for [`Holdout::Automatic`], 0 for the other two.
    pub held_out_permille: u16,
}

/// `train.prepare` with the caller's choices: the bytes of [`PrepareArgs`], then those of the choices. In JSON the
/// two are ONE object, each choice a field beside `seat` and `rows`; a choice that is left out is its default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "PrepareFields", into = "PrepareFields")]
pub struct PrepareChosen {
    pub args: PrepareArgs,
    pub choices: PrepareChoices,
}

/// [`PrepareChosen`] as it is written: the fields of its two parts, in their order.
#[derive(Serialize, Deserialize)]
struct PrepareFields {
    seat: Seat,
    rows: Vec<RowKey>,
    held_out_permille: u16,
    #[serde(default)]
    content: Content,
    #[serde(default)]
    order: Order,
    #[serde(default)]
    repeats: Repeats,
    #[serde(default)]
    holdout: Holdout,
}

impl From<PrepareFields> for PrepareChosen {
    fn from(fields: PrepareFields) -> Self {
        PrepareChosen {
            args: PrepareArgs {
                seat: fields.seat,
                rows: fields.rows,
                held_out_permille: fields.held_out_permille,
            },
            choices: PrepareChoices {
                content: fields.content,
                order: fields.order,
                repeats: fields.repeats,
                holdout: fields.holdout,
            },
        }
    }
}

impl From<PrepareChosen> for PrepareFields {
    fn from(PrepareChosen { args, choices }: PrepareChosen) -> Self {
        PrepareFields {
            seat: args.seat,
            rows: args.rows,
            held_out_permille: args.held_out_permille,
            content: choices.content,
            order: choices.order,
            repeats: choices.repeats,
            holdout: choices.holdout,
        }
    }
}

/// How a cut lays the rows it is given. The defaults are the cut of a call that names no choice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrepareChoices {
    pub content: Content,
    pub order: Order,
    pub repeats: Repeats,
    pub holdout: Holdout,
}

/// What of a row a part holds, one line each. The part's record names the media type of its bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    /// The row's words alone (a record's text, an entity's label), a back slash and a line end in them escaped by a
    /// back slash: `text/plain`.
    #[default]
    Text,
    /// The row's words and every field it has, its own `media_type` among them, as one JSON object that gives each
    /// value back byte for byte, `{"text":"...","fields":{"name":"value"}}`: `application/x-ndjson`.
    Fields,
}

/// The order of the lines of a part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    /// By the hash of their content: the same rows give the same part however they were listed.
    #[default]
    ByContent,
    /// As the request lists the rows.
    Input,
}

/// What becomes of a content that a side is given more than once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeats {
    /// Its side holds it once; the others are counted as left out (`train.left.duplicate`).
    #[default]
    LeftOut,
    /// Its side holds every occurrence.
    Kept,
}

/// Which rows are held out of the training part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Holdout {
    /// By source family, `held_out_permille` of them: rows whose lineages meet are never on both sides.
    #[default]
    Automatic,
    /// The occurrences at these places of `rows`, counted from 0, whatever their family. An exact overlap between
    /// the sides is counted as in every cut.
    Indices(BTreeSet<u32>),
    /// None: the run has a training part alone. It starts, and no score on held-out rows can ever count for it.
    None,
}

/// The side of a cut a part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SetSide {
    Training,
    HeldOut,
}

/// One line of a part, pinned to where it came from. A part's record names the large bytes that hold its pins, a
/// list of these in the order of the lines, in its field [`SET_OCCURRENCES`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrencePin {
    /// The place of `rows` it was asked for at, counted from 0.
    pub at: u32,
    pub source: RowKey,
    /// The version of the row that was read.
    pub version: Id,
    /// The family it was split with, named as `RunRow::others_joined` names a source.
    pub family: String,
    pub side: SetSide,
}

/// The fields of a part's record: the length of the part's bytes in decimal (a record prepared before it told one has
/// none), their media type, and the hashes (hex, a space between two) of the large bytes that hold its
/// [`OccurrencePin`]s, in order.
pub const SET_BYTES: &str = "bytes";
pub const SET_MEDIA_TYPE: &str = "media_type";
pub const SET_OCCURRENCES: &str = "occurrences";

/// What `train.prepare` answers: the run, the two parts (the held-out one of a training-only cut is the pin of no
/// bytes and no rows), the exact-hash overlaps counted and the rows left out by reason (a duplicate, a row not
/// shown, a sealed one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prepared {
    pub run: Id,
    pub training: PartPin,
    pub held_out: PartPin,
    pub exact_overlaps: u64,
    pub left_out: Vec<(Name, u64)>,
}

/// `train.start` by a recipe's name: a run on the owner's own machines, as an order of `gpu-jobs`. By a skill's
/// version it is [`SkillStart`]; the verb reads either ([`StartInput`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartArgs {
    pub run: Id,
    pub base: CheckpointPin,
    /// The recipe's name, one of the pack's files (`recipes/<name>.txt`).
    pub recipe: String,
    pub request: gpu::Request,
    /// The files the recipe writes, each by its load file's kind and the name the trainer's scope lists at the end
    /// (an adapter's files for a recipe that writes an adapter): gpu-jobs keeps exactly these.
    pub writes: Vec<(FileKind, String)>,
}

/// `train.start.outside` by a recipe's name: a run at a service on the owner's key; `filler` is the connector pack. By a
/// skill's version it is [`SkillStart`]; the verb reads either ([`StartInput`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartOutsideArgs {
    pub run: Id,
    pub base: CheckpointPin,
    pub recipe: String,
    pub filler: Name,
    /// The pack's probes of the run: the service's report must cover exactly these.
    pub probes: ProbePlan,
    /// The files the recipe writes, by kind: the take admits exactly these.
    pub writes: Vec<(FileKind, String)>,
}

/// The pack's own probes of a run (old `TrainingPlan`'s `harness`, `settings` and `probes`): pinned with the run
/// and in its spec at the dispatch; the service's report must cover exactly these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbePlan {
    /// The harness that reads the probes, `<repository>@<revision>`.
    pub harness: String,
    /// The harness's settings, as its own bytes.
    pub settings: Vec<u8>,
    pub cases: Vec<ProbeCase>,
}

/// One probe: its id and the hash of its input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeCase {
    pub id: String,
    pub input: BlobHash,
}

/// `train.pin_dispatch` (reached from the pack's own starts): the binding a start commits, in an act of its own,
/// before it asks a filler or places an order: where the run runs, the base and the recipe (the spec is made from
/// them and the training part), under the run's id as its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinDispatchArgs {
    pub run: Id,
    pub runs_on: RunsOn,
    pub base: CheckpointPin,
    pub recipe: String,
    /// A run here: the workload pinned at `gpu-jobs` for it.
    pub workload: Option<Id>,
    /// The pack's probes of a run sent outside.
    pub probes: Option<ProbePlan>,
    /// The files the recipe writes, by kind.
    pub writes: Vec<(FileKind, String)>,
    /// What a start by a skill's version pinned: the spec is then made from the training part and this, whole.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "run_details::read_tail"
    )]
    pub plan: Option<PinnedPlan>,
}

/// `train.bind`: bind THIS result (its checkpoint's hash) to the run's seat. `against_the_score`: the Owner's
/// explicit choice to bind a result whose paired trial did not win.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    pub run: Id,
    pub checkpoint: Id,
    pub against_the_score: bool,
}

/// The stored form of a `train.run` row: ids, hashes, states; no content of a person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunRow {
    pub seat: Seat,
    pub started_by: Id,
    pub made_at: Moment,
    pub training: PartPin,
    pub held_out: PartPin,
    /// The sources by which words that are not the starter's own were joined (`pure::source_id` of each root).
    pub others_joined: Vec<String>,
    pub runs_on: RunsOn,
    pub base: Option<CheckpointPin>,
    pub recipe: String,
    /// The hash of the spec handed to the compute (the training part's hash, the base pin, the recipe; or the
    /// training part's hash and the pinned plan, whole).
    pub spec: Option<Id>,
    pub state: RunState,
    /// The checkpoint's digest of the result taken (`train.result`).
    pub checkpoint: Option<Id>,
    /// The seat's value before a bind, put back by `train.unbind`.
    pub replaced: Option<Vec<String>>,
    /// The records of the set's parts (training, then held-out; a training-only cut has the first alone); a part an
    /// erase took is gone from Memory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<Id>,
    /// The pack's probes, pinned at the dispatch outside (in the spec as well). Always written (`None` too), as the
    /// rows that stand were: a row is read back only as the bytes it would be written to.
    #[serde(default)]
    pub probes: Option<ProbePlan>,
    /// The files the recipe writes, by kind (old `CheckpointFileKind`): only these are admitted as the run's files.
    #[serde(default)]
    pub writes: Vec<(FileKind, String)>,
    /// How the run came to be. `None`: the run was prepared before runs had a receipt; its row holds none, and is
    /// written again as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<RunReceipt>,
}

/// `train.read`'s answer: the run's row with its receipt, and what stands beside the run, its score, its files and its
/// tests.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "run_details::Answered", into = "run_details::Answered")]
pub struct RunSeen {
    pub run: Id,
    pub row: RunRow,
    pub score: Option<Score>,
    /// The files a take kept as the run's result, each by its pin, in path order.
    pub files: Vec<FilePin>,
    /// Every test of the result, the earliest first. `score` is the last one's that has a score.
    pub tests: Vec<TestSeen>,
}

/// `train.list`'s answer: the runs the caller is shown at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runs {
    pub runs: Vec<RunOutcome>,
}

/// `train.result.file`: a stretch of one file of a run's kept result, by the file's name. A `len` of 0 asks for the
/// pins alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultAsk {
    pub run: Id,
    pub name: String,
    pub from: u64,
    pub len: u64,
}

/// `train.result.file`'s answer: the bytes asked for, and what the run says of the file they lie in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    /// The digest of the whole result the run holds ([`RunRow::checkpoint`]).
    pub result: Id,
    /// The part the run trained on.
    pub training: PartPin,
    /// Words that are not the starter's own joined in the run's cut ([`RunRow::others_joined`] names their sources).
    pub foreign_source: bool,
    pub file: FilePin,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub bytes: Vec<u8>,
}

/// A measure by name; a value that is not finite has no form and is refused (`train.not_finite`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    pub name: String,
    pub value: f64,
}

/// The held-out score of a result (`train.score`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub checkpoint: Id,
    pub held_out: BlobHash,
    pub cases: u64,
    pub result: Vec<Measure>,
    pub replaced: Vec<Measure>,
    pub probes: u32,
    pub probes_matched: u32,
    pub passed: bool,
    pub harness: String,
}

/// The port `train.compute`, operation `train`: one training on the service. `key` is the run's id; `spec` the
/// hash of what is asked. A repeat with the same key starts no second run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeAsk {
    pub key: Id,
    pub spec: Id,
    pub training: PartPin,
    pub base: CheckpointPin,
    pub recipe: String,
    /// The pack's probes: the report at the end covers exactly these.
    pub probes: ProbePlan,
    /// A run that pinned a skill: its plan and its program. `recipe` is then the skill's content hash, `probes` the
    /// plan's evaluation, and `base` names no model when the plan starts from scratch.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "run_details::read_tail"
    )]
    pub selected: Option<Selected>,
}

/// Operation `poll`: by the key and the spec's hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeKey {
    pub key: Id,
    pub spec: Id,
}

/// The answer of `train` and `poll`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ComputeState {
    NotKnown,
    Running,
    /// `timeline`: where the run changed its data mixture or restarted; `None` for a run with neither.
    /// `key` and `spec`: the run and the spec the end is for, echoed; `probes`: the trainer's report of each pinned
    /// probe read on the checkpoint and on its export (old `training_pack/connector.rs` lines 126 to 173).
    Ended {
        files: Vec<FilePin>,
        measures: Vec<Measure>,
        timeline: Option<crate::timeline::DataTimeline>,
        key: Id,
        spec: Id,
        probes: Vec<ProbeOutcome>,
    },
    Failed {
        word: Name,
    },
    CannotTell,
}

/// What `train.inputs` is asked: a stretch of one input of the run, named as the run's folder names it. With no input
/// named the answer is the whole manifest, and `range` is not read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputsAsk {
    pub run: Id,
    pub input: Option<String>,
    pub range: ByteRange,
}

/// What `train.inputs` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputsSeen {
    /// The run's spec: the fingerprint of all that the manifest is made of.
    pub spec: Id,
    /// Every file of the run's folder; of an input asked for by its name, that one alone.
    pub manifest: Vec<FilePin>,
    /// The stretch asked for.
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub bytes: Vec<u8>,
}

/// The scope a trainer's workload runs in, whose spec is a [`TrainerSpec`].
pub const TRAINER_SCOPE: Name = Name::new("train.scope.trainer");

/// The spec bytes of the trainer's workload (`WorkloadPin.spec`, opaque to `gpu-jobs` and handed whole to the filler
/// of `gpu.scope` for [`TRAINER_SCOPE`]; gpu-jobs' names page: no other field can name a base). The training
/// part's reference alone (its hash and its record), the base pin, the recipe: never the held-out part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainerSpec {
    pub spec: Id,
    pub training: (BlobHash, Id),
    pub base: CheckpointPin,
    pub recipe: String,
    /// A run that pinned a skill: its plan. The run's starter lays the program out for the scope (`train.inputs`), and
    /// the scope judges it by the hash the plan pins: no file of it lies in the workload, which no erase of the skill
    /// reaches.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "run_details::read_tail"
    )]
    pub plan: Option<PinnedPlan>,
}

/// One probe as the trainer read it on the checkpoint and on its export (old `connector.rs`, the output's probes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProbeOutcome {
    pub probe: String,
    pub training_argmax: u64,
    pub export_argmax: u64,
    pub max_logit_difference: f64,
}

/// Operation `fetch`: one stretch of one returned file; the answer is the bytes as they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeFetch {
    pub key: Id,
    pub name: String,
    pub from: u64,
    pub len: u64,
}

/// The forms of `gpu-jobs` this pack uses, spelt again from its published names (fourth issue), fields in order.
pub mod gpu {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::BlobHash;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Request {
        pub threads: u32,
        pub memory_mib: u64,
        pub disk_mib: u64,
        pub devices: Vec<DeviceClaim>,
        pub tools: Vec<Tool>,
        pub whole_machine: bool,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DeviceClaim {
        pub kind: Name,
        pub count: u32,
        pub memory_mib: u64,
        pub features: Vec<String>,
        pub sharing: Sharing,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Sharing {
        Exclusive,
        Shared,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Tool {
        pub name: String,
        pub version: String,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct WorkloadPin {
        pub spec: Vec<u8>,
        pub scope_form: Name,
        pub args: Vec<String>,
        pub request: Request,
        pub network: Name,
        pub require: Vec<Name>,
        pub outputs: Vec<String>,
        pub retry_safe: bool,
        pub resumable: bool,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct WorkloadRef {
        pub workload: Id,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
    pub struct Limits {
        pub machines: Vec<Id>,
        pub devices: Vec<String>,
        pub caps: Vec<String>,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
    pub struct Wishes {
        pub machine: Option<Id>,
        pub warm: Vec<WarmInput>,
        pub role: String,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct WarmInput {
        pub name: String,
        pub is_cache: bool,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum OrderClass {
        Interactive,
        Normal,
        Background,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Wait {
        No,
        Until(Moment),
        Open,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PlaceArgs {
        pub workload: Id,
        pub request: Option<Request>,
        pub cutoff_ms: Option<u64>,
        pub limits: Limits,
        pub wishes: Wishes,
        pub class: OrderClass,
        pub wait: Wait,
        pub retry_on: Vec<Name>,
        pub rent_from: Option<Id>,
        pub after: Option<Id>,
        pub output_to: Option<Id>,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Blocker {
        pub word: Name,
        pub machine: Option<Id>,
        pub key: Option<Name>,
        pub clears_at: Option<Moment>,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum OrderState {
        Open {
            blocked: Vec<Blocker>,
            earliest: Option<Moment>,
        },
        Placed {
            n: u16,
        },
        Done,
        GivenUp {
            why: Name,
        },
        Cancelled,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OrderOutcome {
        pub order: Id,
        pub state: OrderState,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CancelArgs {
        pub order: Id,
        pub why: Name,
        /// The caller's key in the place of the order's id (twelfth issue): `order` is then not read. At the end of
        /// the form and left out of the bytes when absent. This pack writes the form and never reads it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub key: Option<Vec<u8>>,
    }
    /// gpu-jobs' purpose of the id of an order placed under a caller's key (its `purposes::ORDER_BY_KEY`).
    pub const ORDER_BY_KEY: Purpose = Purpose::new("gpu.order_by_key");

    /// The id gpu-jobs gives the order a caller's key names: a fingerprint of the place of the call, of the one the
    /// act is for, and of the key (its names page, "A caller's key"). A run's order is the one under the run's id,
    /// placed at the run's place for its starter: read and cancelled by this id, never found by a field another
    /// placer writes.
    pub fn order_id_by_key(place: &Place, for_whom: Id, key: &[u8]) -> Id {
        Id::of(
            ORDER_BY_KEY,
            &[
                &postcard::to_allocvec(place).expect("a place encodes"),
                for_whom.as_bytes(),
                key,
            ],
        )
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OrderRef {
        pub order: Id,
    }
    /// `gpu.output` row body: an output's hash and length; its bytes are large bytes bound to the row.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OutputRow {
        pub hash: BlobHash,
        pub bytes: u64,
        pub declared: bool,
        pub refused: Option<Name>,
    }
    /// `gpu.order`'s row as `gpu.order.read` answers it: the fields of `PlaceArgs` with `request` not optional.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OrderRow {
        pub workload: Id,
        pub request: Request,
        pub cutoff_ms: Option<u64>,
        pub limits: Limits,
        pub wishes: Wishes,
        pub class: OrderClass,
        pub wait: Wait,
        pub retry_on: Vec<Name>,
        pub rent_from: Option<Id>,
        pub after: Option<Id>,
        pub output_to: Option<Id>,
        pub network: Name,
        pub placed_at: Moment,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OrderStateRow {
        pub state: OrderState,
        pub tries_by_cause: std::collections::BTreeMap<String, u32>,
        pub retry_not_before: Option<Moment>,
    }
    /// One order of `gpu.order.list`'s answer (`Vec<OrderListed>`).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OrderListed {
        pub order: Id,
        pub class: OrderClass,
        pub state: OrderState,
    }
    /// The first three fields of `gpu.order.read`'s `OrderSeen`, read with `postcard::take_from_bytes` where the
    /// order's state is all that is asked for.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OrderSeenHead {
        pub order: Id,
        pub row: OrderRow,
        pub state: OrderStateRow,
    }
    /// `gpu.order.read`'s whole answer: what the take reads. An attempt, its placement and its outputs are each
    /// listed under the attempt's number.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OrderSeen {
        pub order: Id,
        pub row: OrderRow,
        pub state: OrderStateRow,
        pub cancelled: Option<CancelSeen>,
        pub placements: Vec<(u16, PlacementRow)>,
        pub attempts: Vec<(u16, AttemptRow)>,
        pub outputs: Vec<(u16, String, OutputRow)>,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CancelSeen {
        pub why: Name,
        pub at: Moment,
        pub kind: StopKind,
        pub checkpoint_asked_at: Option<Moment>,
        pub checkpoint: Option<CheckpointSeen>,
        pub sent: Option<StopKind>,
        pub ended_by: Option<StopKind>,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum StopKind {
        Graceful,
        Force,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CheckpointSeen {
        pub digest: BlobHash,
        pub at: Moment,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PlacementRow {
        pub machine: Id,
        pub devices: Vec<String>,
        pub box_id: Option<Id>,
        pub hold: Option<Id>,
        pub key: Id,
        pub ranked: Decision,
        pub placed: Decision,
        pub at: Moment,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Decision {
        pub options: Vec<String>,
        pub pick: String,
        pub by: Name,
        pub why: String,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AttemptRow {
        pub phase: AttemptPhase,
        pub key: Id,
        pub machine: Id,
        pub try_number: u32,
        pub cutoff_at: Option<Moment>,
        pub started_at: Moment,
        pub end: Option<End>,
        pub unconfirmed_since: Option<Moment>,
        pub launch_not_asked: bool,
        pub lookup_erred_since: Option<Moment>,
        pub output_owed_since: Option<Moment>,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum AttemptPhase {
        Asked,
        Running,
        Stopping,
        Ended,
        Unconfirmed,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct End {
        pub cause: Name,
        pub occupied_ms: u64,
        pub exit: Option<i32>,
        pub checkpoint: Option<BlobHash>,
    }
    /// `gpu.order.for_ticket`'s answer to a ticket's lead: when the ticket was authorised, and the order it became.
    /// `gpu.order.bound` then answers that order, and its first bytes are an [`OrderSeenHead`].
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TicketSeen {
        pub authorised_at: Moment,
        pub order: Option<Id>,
    }
    /// `gpu.output.read`'s input: with `name: None`, the order's outputs; with a name, a stretch of its bytes.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OutputAsk {
        pub order: Id,
        pub n: u16,
        pub name: Option<String>,
        pub from: u64,
        pub len: u64,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OutputsSeen {
        pub outputs: Vec<(u16, String, OutputRow)>,
        pub bytes: Vec<u8>,
    }
}
