//! The forms of the port `experiment.target` and of `experiment.verdict.get` (pack `experiment`), spelt again exactly
//! as its names page gives them: a pack's crate names no other pack's crate. A test compares the bytes with that
//! pack's own crate. NAMES[experiment-loop]

use crate::forms::SeatHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeRequest {
    pub campaign: Id,
    pub thing: RowKey,
    pub parents: Vec<SeatHash>,
    pub change: Option<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub hash: SeatHash,
    pub version: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRequest {
    pub campaign: Id,
    pub thing: RowKey,
    pub version: SeatHash,
    pub case: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMeasure {
    pub axis: String,
    pub value: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub output: RowKey,
    pub digest: SeatHash,
    pub measures: Vec<RunMeasure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareRequest {
    pub thing: RowKey,
    pub version: SeatHash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareBytes {
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub filler: Name,
    pub thing: RowKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisKind {
    Primary,
    Floor,
    Cost,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisMeasured {
    pub name: String,
    pub kind: AxisKind,
    pub before: u32,
    pub after: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scorer {
    Digest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRef {
    pub campaign: Id,
    pub hash: SeatHash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerdictWord {
    Better,
    NotBetter,
    Tradeoff,
    Unknown,
}

/// The input of `experiment.verdict.get`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerdictAsk {
    OfCandidate(CandidateRef),
    AtRow(RowKey),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictShown {
    pub verdict: Id,
    pub campaign: Id,
    pub target: Target,
    pub candidate: SeatHash,
    pub incumbent: SeatHash,
    pub goal: RowKey,
    pub goal_revision: u64,
    pub word: VerdictWord,
    pub axes: Vec<AxisMeasured>,
    pub cases: u32,
    pub families: u32,
    pub cohort: Id,
    pub exposure: Id,
    pub scorer: Scorer,
    pub at: Moment,
    pub voided: bool,
    pub scored: u32,
    pub asked: Option<Id>,
}

/// The output of `experiment.verdict.get`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdicts {
    pub verdicts: Vec<VerdictShown>,
}
