//! Devices in a request: what an attempt claims, what a machine offers of each device, and the one placement
//! rule both sides apply. A device is matched by its kind, its features and its memory, never by a vendor or a
//! model name. A request with no device claim takes no device.
//!
//! Ported from the old `crates/oneiron/src/job_workload/device.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::{Blocker, DeviceClaim, DeviceFacts, Request};

/// True when `device` meets `claim`: the kind, every feature, the least memory. Whether it is free is not asked
/// here. Old: `DeviceClaim::is_met_by`.
pub fn is_met_by(claim: &DeviceClaim, device: &DeviceFacts) -> bool {
    todo!("port job_workload/device.rs: DeviceClaim::is_met_by")
}

/// True when a device held by another attempt still admits `claim` (both share). Old: `HeldDevice::admits`.
pub fn held_admits(held_shared: bool, claim: &DeviceClaim) -> bool {
    todo!("port job_workload/device.rs: HeldDevice::admits")
}

/// The ids of the devices that `request` takes among `devices`, restricted to `allowed` (empty: any): every claim
/// gets its count of distinct devices, matched so that a device two claims could take goes where both are served
/// (the old augmenting match). `Err` with every reason (`gpu.no_device`: none of the kind and features exists;
/// `gpu.above_ceiling`: none has the memory; `gpu.device_busy` with the moment the first frees).
/// Old: `ResourceRequest::place_devices`, `leasable`, `match_units`, `augment`.
pub fn place_devices(request: &Request, devices: &[DeviceFacts], allowed: &[String]) -> Result<Vec<String>, Vec<Blocker>> {
    todo!("port job_workload/device.rs: ResourceRequest::place_devices")
}
