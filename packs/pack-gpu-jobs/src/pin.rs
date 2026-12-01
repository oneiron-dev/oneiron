//! The pinned workload: its shape is checked before it is hashed and again before a machine takes it; a pin is
//! written once under its digest.
//!
//! Ported from the old `crates/oneiron/src/job_workload/pin.rs`, `job_workload/pin_shape.rs` and the digest key of
//! `job_workload/record.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::{Request, WorkloadPin};
use core_pack_api::SettingsInForce;
use core_pack_api::base::fingerprint::Id;

/// The bounds of a pin's shape, each a Setting whose default is the old constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinBounds {
    /// `gpu.workload.args_max` (old `PIN_ARGS_MAX`, 64).
    pub args_max: usize,
    /// `gpu.workload.arg_bytes_max` (old `PIN_ARG_BYTES_MAX`, 4096).
    pub arg_bytes_max: usize,
    /// `gpu.workload.outputs_max` (old `PIN_OUTPUTS_MAX`, 32).
    pub outputs_max: usize,
    /// `gpu.request.device_claims_max` (old `REQUEST_DEVICE_CLAIMS_MAX`, 8).
    pub device_claims_max: usize,
}

impl PinBounds {
    /// The bounds in force; a value that does not read, or is below 0, is the default.
    pub fn of_settings(settings: &SettingsInForce) -> PinBounds {
        todo!("read the four bounds from the Settings in force")
    }
}

/// Why `pin` is not a pin, in one phrase; `Ok` when its shape holds: the counts and lengths inside `bounds`, a
/// name's grammar (1 to 64 of a-z, 0-9, `-`, `_`, `.`) for the scope form and every output, an output that is a
/// relative path with no `..`, no output named twice, and the request's own shape.
/// Old: `check_pin_shape`, `is_name`, `is_relative_path`, `is_lower_hex`.
pub fn check_pin_shape(pin: &WorkloadPin, bounds: &PinBounds) -> Result<(), String> {
    todo!("port job_workload/pin_shape.rs: check_pin_shape")
}

/// Why `request` is not a request, in one phrase: at least one thread, at most `device_claims_max` claims, a
/// claim's count above 0, a feature's grammar, no kind claimed twice. Old: the request part of `check_pin_shape`.
pub fn check_request_shape(request: &Request, bounds: &PinBounds) -> Result<(), String> {
    todo!("port job_workload/pin_shape.rs: the request's shape")
}

/// A pin's digest: the id of its stored bytes. The same pin gives the same digest on every machine.
/// Old: `WorkloadPin::digest`.
pub fn digest(pin: &WorkloadPin) -> Id {
    todo!("port job_workload/pin.rs: WorkloadPin::digest, as an id of purpose `gpu.workload`")
}

/// True when every part of `request` is within `bound` (an order's request within its workload's): threads,
/// memory, disk, every claim's count within the bound's claim of that kind, every tool among the bound's.
/// Old: the rule behind `request_above_pin`.
pub fn request_within(request: &Request, bound: &Request) -> bool {
    todo!("port the rule behind the old reason `request_above_pin`")
}
