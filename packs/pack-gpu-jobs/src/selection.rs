//! The pick of a machine's device for an order before a quote. A machine is a candidate when the caller admits it
//! and its offer lists a device that meets the request; whether a device is free comes from the machine's own
//! offer now: an offer older than `fresh_ms` is not live, and stale data never admits. The pick takes nothing on
//! any machine.
//!
//! Ported from the old `crates/oneiron-server/src/gpu_execution_node/selection.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::{Blocker, OfferRow, Request};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;

/// The admitted machines whose offer lists devices that meet `request`, whatever is free, in id order.
/// Old: `gpu_node_candidates`.
pub fn candidates(request: &Request, machines: &[(Id, &OfferRow)], admitted: &[Id]) -> Vec<Id> {
    todo!("port gpu_execution_node/selection.rs: gpu_node_candidates")
}

/// The machine and the devices `request` would take now among the candidates, or every reason none does
/// (no candidate: `gpu.no_device`; a candidate whose offer is older than `fresh_ms`: `gpu.machine_not_ready`;
/// all busy: `gpu.device_busy` with the earliest moment). Old: `select_gpu_slot`.
pub fn select(request: &Request, machines: &[(Id, &OfferRow)], admitted: &[Id], now: Moment, fresh_ms: u64) -> Result<(Id, Vec<String>), Vec<Blocker>> {
    todo!("port gpu_execution_node/selection.rs: select_gpu_slot")
}
