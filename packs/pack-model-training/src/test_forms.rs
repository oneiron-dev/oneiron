//! `train.test`: what its caller chooses, what it pins before a version is asked anything, what it writes down of both
//! versions afterwards, and what the evaluator is asked and answers.
//!
//! The rows hold ids, hashes, counts and numbers. What a version answered on a case is a record of Memory's
//! (`train.test.output`) that a row names: an erase of the case takes it, and leaves the score.

use super::{CheckpointPin, FilePin, ProbePlan};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};

/// `train.test`: one paired test of a run's result against the version it would replace, on the run's held-out part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestArgs {
    pub run: Id,
    /// The id by which the caller finds the outputs of several tests again. `None`: the run's own.
    pub campaign: Option<Id>,
    /// The version that answers today, a kept base. `None`: the one the run started from.
    pub incumbent: Option<CheckpointPin>,
    pub metric: Metric,
    /// `None`: what the Setting `train.not_worse.margin` says.
    pub margin: Option<Margin>,
    pub answers: Answers,
    /// The text of each probe the run pinned, in the order of its plan: the plan holds their hashes alone.
    pub probes: Vec<String>,
}

/// What the two versions are compared by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Metric {
    /// The answers: a case is gained where the result answers rightly and the incumbent does not.
    Answers,
    /// The squared error of the calibrated scores.
    Error,
}

/// How large a gain has to be before it counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Margin {
    /// More than twice its own noise.
    Noise,
    /// More than this many thousandths for each source.
    Thousandths(u32),
}

/// The two answers of a decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answers {
    /// The answer where `y` is 0.
    pub no: AnswerText,
    /// The answer where `y` is 1.
    pub yes: AnswerText,
}

/// One answer as the versions write it, and the id of its first token, whose logit is its score.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerText {
    pub text: String,
    pub token: u32,
}

/// All that decides the outcome of a test beside the two versions. Its fingerprint is the plan an output is found by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestPlan {
    /// The harness, its settings and its probes, as the run pinned them.
    pub evaluation: ProbePlan,
    pub criterion: TestCriterion,
    pub no: AnswerPin,
    pub yes: AnswerPin,
    pub reading: Reading,
    /// The part the scores are calibrated on, and the held-out part they are judged on.
    pub training: BlobHash,
    pub held_out: BlobHash,
    /// The held-out cases, in the order of the part's lines.
    pub cases: Vec<CasePin>,
}

/// When the result wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestCriterion {
    pub metric: Metric,
    pub margin: Margin,
    /// The largest difference between two logits, in thousandths, at which the export still is the checkpoint.
    pub tolerance: u32,
}

/// [`AnswerText`] as a row may hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerPin {
    pub token: u32,
    pub text: BlobHash,
}

/// How a version is read, greedily and with the seed 0: the logits shown at each position, and the most tokens it
/// writes on a probe, for the score of a case, and for an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub top_k: u32,
    pub probe_tokens: u32,
    pub case_tokens: u32,
    pub answer_tokens: u32,
}

/// One held-out case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CasePin {
    /// Its place among the rows the cut was asked for.
    pub at: u32,
    /// The fingerprint of its row and of the version of it that was read.
    pub occurrence: Id,
    /// The source family it was split with.
    pub family: Id,
}

/// What a test pins in an act of its own, before anything is scored. Its fingerprint is the comparison's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestPinned {
    pub campaign: Id,
    /// The result: the digest of its checkpoint, the file it is served from (its export), and the file that is the
    /// reference for the export. A result with one file of weights is served from its reference.
    pub candidate: Id,
    pub export: FilePin,
    pub reference: FilePin,
    /// The version it would replace: the digest of its checkpoint, and the file it is served from.
    pub incumbent: Id,
    pub incumbent_file: FilePin,
    pub plan: TestPlan,
}

/// `train.pin_test`, reached from `train.test` alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinTestArgs {
    pub run: Id,
    pub pinned: TestPinned,
}

/// The row of one test, beside its run under the comparison's key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TestRow {
    pub pinned: TestPinned,
    /// When it was pinned, and once it has ended, when it did.
    pub at: Moment,
    pub outcome: TestOutcome,
    /// The records of what the evaluator said, the earliest first: of a test with a score all but its four answers, of
    /// one that failed all of it. What was said each time the same comparison failed before stays with it.
    pub log: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TestOutcome {
    /// Pinned. Nothing was scored yet.
    Pending,
    /// The test ended without a score, which says nothing for the result and nothing against it.
    Failed(TestFailure),
    Scored(Box<TestScored>),
}

/// Why a test ended without a score.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestFailure {
    /// The evaluator holds other pins than the ones it was sent for this version.
    PinMismatch { version: Served },
    /// The evaluator has no room for this version. The numbers are its own, in bytes.
    InsufficientMemory {
        version: Served,
        asked: u64,
        free: u64,
        budget: u64,
        used: u64,
        loaded: Vec<LoadedHandle>,
    },
    /// The word of any other end.
    Other { word: Name },
}

impl TestFailure {
    /// The word of the state it leaves the run in.
    pub fn word(&self) -> Name {
        match self {
            TestFailure::PinMismatch { .. } => words::PIN_MISMATCH,
            TestFailure::InsufficientMemory { .. } => words::INSUFFICIENT_MEMORY,
            TestFailure::Other { word } => word.clone(),
        }
    }
}

/// A model the evaluator held when it had no room for the next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedHandle {
    pub handle: String,
    pub gpu_bytes: u64,
    pub cache_pages: u64,
}

/// One of the four readings of a test: the export against its reference, then the result against the incumbent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Served {
    Reference,
    Export,
    Candidate,
    Incumbent,
}

/// What a test found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TestScored {
    pub standing: Standing,
    /// The pinned probes, replayed on the reference and on its export.
    pub probes: Vec<ProbeDelta>,
    pub candidate: VersionScore,
    pub incumbent: VersionScore,
    pub paired: Paired,
    pub winner: Winner,
    /// The answer of each version on each case.
    pub outputs: Vec<OutputLink>,
    /// The four answers of the evaluator the numbers above were read from, byte for byte.
    pub evidence: Vec<EvidenceLink>,
}

/// Whether a score confirms the result or only measures it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    /// No earlier test scored any of these cases.
    FreshConfirmation,
    /// Earlier tests scored this many of them, and the result may have been chosen by what they showed.
    Measurement { seen_before: u32 },
}

/// One probe on the reference and on its export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProbeDelta {
    pub probe: String,
    /// Both read the same prompt ids.
    pub same_prompt: bool,
    /// The ids each wrote.
    pub reference: Vec<u32>,
    pub export: Vec<u32>,
    /// The positions both reached by the same ids, from the first on.
    pub positions: Vec<PositionDelta>,
    /// Both wrote the same answer to the probe as a task, id for id.
    pub same_answer: bool,
    /// Same prompt, same ids, and at every position the same argmax and no logit apart by more than the tolerance.
    pub matched: bool,
}

/// One position of a probe.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionDelta {
    pub reference_argmax: u32,
    pub export_argmax: u32,
    /// The largest difference between the two logits of one id, over the ids both reads show.
    pub logits: f64,
    /// The difference of the two sums over all logits (`lse`).
    pub lse: f64,
}

/// One version by the scorer of the run's seat, on the held-out cases.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VersionScore {
    pub version: Id,
    /// The cases it answered rightly.
    pub right: u32,
    /// The share of the cases whose right answer has the larger logit, and the mean of that difference.
    pub accuracy: f64,
    pub mean_margin: f64,
    /// The temperature fitted on its own margins on the training part, and what it is worth on the held-out part.
    pub temperature: f64,
    pub brier: f64,
    pub calibration_error: f64,
}

/// The two versions, case by case.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paired {
    pub cases: u32,
    /// The source families the cases come from: the cases of one family count once, by their mean.
    pub sources: u32,
    /// The cases the result alone answered rightly, and those the incumbent alone did.
    pub gained: u32,
    pub lost: u32,
    /// By the chosen metric, and above zero for the result.
    pub gain: f64,
    pub noise: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Winner {
    Candidate,
    Incumbent,
    /// No difference was seen.
    Neither,
}

/// The answer of one version on one case.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputLink {
    pub version: Id,
    pub at: u32,
    pub occurrence: Id,
    pub right: bool,
    /// The logit of the right answer less that of the wrong one.
    pub margin: f64,
    /// The record of Memory's that holds the answer.
    pub output: Id,
}

/// One final answer of the evaluator: the record that holds its bytes, and their pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceLink {
    pub version: Served,
    pub bytes: u64,
    pub hash: BlobHash,
    pub record: Id,
}

/// One test of a run as `train.read` answers it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TestSeen {
    /// The comparison's key.
    pub key: Id,
    pub test: TestRow,
}

/// The port `train.evaluator`: the two versions of a pair, loaded side by side and each handed the same region.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluatorAsk {
    pub models: Vec<EvaluatorModel>,
    pub top_k: u32,
    /// The ids whose logits are read at every position, whatever their rank.
    pub score_ids: Vec<u32>,
    /// The probes and the tasks, as the region `eval_json` holds them.
    pub region: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluatorModel {
    pub handle: String,
    /// The pin of the file, which the evaluator is told beside its bytes.
    pub hash: BlobHash,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub bytes: Vec<u8>,
}

/// Every frame the evaluator wrote, in order, each as the exact text it wrote. A refusal is one of them, and the last
/// that is said of the pair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluatorHeard {
    pub frames: Vec<String>,
}
