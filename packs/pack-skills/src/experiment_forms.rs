//! The port `experiment.target` of the pack `experiment`, which this pack fills for a skill: its names and its forms,
//! spelt again from what that pack publishes, fields in the order written (a pack compiles against `core-pack-api` and
//! no other pack). A test of this crate reads that pack's own bytes with them.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub const PORT: Name = Name::new("experiment.target");
pub const MAKE: Name = Name::new("experiment.target.make");
pub const RUN: Name = Name::new("experiment.target.run");
pub const COMPARE: Name = Name::new("experiment.target.compare");

/// The names of the six forms, as the port declares them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const MAKE_REQUEST: Name = Name::new("experiment.form.make_request");
    pub const MADE: Name = Name::new("experiment.form.made");
    pub const RUN_REQUEST: Name = Name::new("experiment.form.run_request");
    pub const RAN: Name = Name::new("experiment.form.ran");
    pub const COMPARE_REQUEST: Name = Name::new("experiment.form.compare_request");
    pub const COMPARE_BYTES: Name = Name::new("experiment.form.compare_bytes");
}

/// The axis on which a run reports what it cost: the time its machine was taken, as the training pack names it, on the
/// loop's scale, where the cheaper run stands higher.
pub const OCCUPIED_MS: &str = "occupied_ms";

/// A version of a skill as a campaign names it: the 32 bytes of its content hash.
pub type VersionHash = [u8; 32];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeRequest {
    pub campaign: Id,
    /// The version of a skill the campaign is about: its row.
    pub thing: RowKey,
    pub parents: Vec<VersionHash>,
    /// The fork that `skills.fork` wrote: its row.
    pub change: Option<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub hash: VersionHash,
    pub version: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRequest {
    pub campaign: Id,
    pub thing: RowKey,
    pub version: VersionHash,
    /// The row a held-out example of the training runs was made from.
    pub case: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMeasure {
    pub axis: String,
    /// Parts of a million, the higher the better.
    pub value: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub output: RowKey,
    pub digest: [u8; 32],
    pub measures: Vec<RunMeasure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareRequest {
    pub thing: RowKey,
    pub version: VersionHash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareBytes {
    pub bytes: Vec<u8>,
}
