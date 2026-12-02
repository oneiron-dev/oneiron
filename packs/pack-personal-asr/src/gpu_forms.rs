//! The forms of `gpu-jobs` this pack writes and reads, spelled again from `shared/names/gpu-jobs.md`, "The three
//! verbs other packs call" (a pack names no other pack). Postcard, fields in the order written.
// NAMES[gpu-jobs]

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sharing {
    Exclusive,
    Shared,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceClaim {
    pub kind: Name,
    pub count: u32,
    pub memory_mib: u64,
    pub features: Vec<String>,
    pub sharing: Sharing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub devices: Vec<DeviceClaim>,
    pub tools: Vec<Tool>,
    pub whole_machine: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub machines: Vec<Id>,
    pub devices: Vec<String>,
    pub caps: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmInput {
    pub name: String,
    pub is_cache: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wishes {
    pub machine: Option<Id>,
    pub warm: Vec<WarmInput>,
    pub role: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderClass {
    Interactive,
    Normal,
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wait {
    No,
    Until(Moment),
    Open,
}

/// The input of `gpu.order.place`; the caller's key follows it (`(PlaceArgs, Vec<u8>)`).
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
    /// `None`: the order never rents a box; it runs on a machine of the vault or waits.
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
    Open { blocked: Vec<Blocker>, earliest: Option<Moment> },
    Placed { n: u16 },
    Done,
    GivenUp { why: Name },
    Cancelled,
}

/// The output of `gpu.order.place`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderOutcome {
    pub order: Id,
    pub state: OrderState,
}

/// The input of `gpu.order.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderRef {
    pub order: Id,
}

/// `OrderRow`: the fields of `PlaceArgs` with the request written, then the network and the moment it was placed.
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
    pub tries_by_cause: BTreeMap<String, u32>,
    pub retry_not_before: Option<Moment>,
}

/// The head of `OrderSeen` (the answer of `gpu.order.read`): read with `postcard::take_from_bytes`; the
/// placements, attempts and outputs after it are read through `gpu.output.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderSeenHead {
    pub order: Id,
    pub row: OrderRow,
    pub state: OrderStateRow,
}

/// The input of `gpu.output.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputAsk {
    pub order: Id,
    pub n: u16,
    pub name: Option<String>,
    pub from: u64,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputRow {
    pub hash: BlobHash,
    pub bytes: u64,
    pub declared: bool,
    pub refused: Option<Name>,
}

/// The answer of `gpu.output.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputsSeen {
    pub outputs: Vec<(u16, String, OutputRow)>,
    pub bytes: Vec<u8>,
}

/// The name of the output a trainer's workload must list for the adapter (`WorkloadPin.outputs`).
pub const ADAPTER_OUTPUT: &str = "adapter";
