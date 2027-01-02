//! What the pack `gpu` reads and answers, as far as this pack asks it. Most of it is published in `forms-gpu`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
pub use forms_gpu::{
    Blocker, CancelArgs, Decision, OrderOutcome, OrderRef, OrderSeen, OrderState, PlaceArgs,
    Request, Wait, Wishes, WorkloadPin, WorkloadRef,
};
use serde::{Deserialize, Serialize};

// COPY: the forms of `gpu.machine.pick` (`pack_gpu_jobs::fleet::pick`), which `forms-gpu` does not publish. A test
// reads each side with the other's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickAsk {
    pub workload: Id,
    pub request: Option<Request>,
    pub wishes: Wishes,
    pub capabilities: Capabilities,
    pub machine: Option<Id>,
    pub devices: Vec<String>,
    pub avoid: Vec<Id>,
    pub locality: Locality,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Capabilities {
    All(Vec<Name>),
    Any(Vec<Name>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locality {
    Any,
    Home,
    Cloud,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickSeen {
    pub default: Option<Decision>,
    pub fits: u32,
    pub count: u32,
    /// The ones that fit in that pack's own order, then the others.
    pub candidates: Vec<Machine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub machine: Id,
    pub blocked: Vec<Blocker>,
    pub offered_at: Option<Moment>,
    pub sampled_at: Option<Moment>,
}

// COPY: `pack_gpu_jobs::forms::{WorkloadSeen, WorkloadRow}`, held against the first by the same test.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadSeen {
    pub workload: Id,
    pub row: WorkloadRow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadRow {
    pub pin: WorkloadPin,
    pub withdrawn: bool,
}

/// That pack's purpose of the id of an order placed under a caller's key.
const ORDER_BY_KEY: Purpose = Purpose::new("gpu.order_by_key");

/// The id it gives the order a caller's key names: from the place of the call, the one the act is for, and the key.
pub fn order_id_by_key(place: &Place, for_whom: Id, key: &[u8]) -> Id {
    let place = super::encode(place);
    Id::of(ORDER_BY_KEY, &[&place, for_whom.as_bytes(), key])
}
