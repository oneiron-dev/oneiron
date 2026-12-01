//! Whether an order can run on a machine now, from the facts the machine offered, or every reason it cannot.
//! The placing side computes it to place and to explain; the serving machine computes it again from its own facts
//! before a launch, and the serving machine's answer is the one that counts. A stale fact costs an attempt of
//! zero seconds, never a wrong start. A fact a machine does not offer limits nothing.
//!
//! Ported from the old `crates/oneiron/src/work_order/fit.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::{Blocker, OfferRow, OrderRow, Request, WorkloadPin};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;

/// Every reason `order` cannot run on `machine` now, as its `offer` stands; empty when it fits. The reasons of the
/// order itself (a retry's time, an open or unconfirmed attempt, the order it comes after, a cap) are the loop's.
/// In the old order: the machine's standing and switches first (not ready, execution not `on`, paused, draining,
/// a network the machine does not allow, resumable only, the role), then what it cannot do (the scope form, a
/// bound, a tool, a warm input that is no cache, a limit that excludes it), then devices, then room.
/// Old: `fit`, `fit_devices`, `fit_room` of `work_order/fit.rs`.
pub fn fit(order: &OrderRow, pin: &WorkloadPin, machine: Id, offer: &OfferRow, now: Moment) -> Vec<Blocker> {
    todo!("port work_order/fit.rs: fit")
}

/// The devices of `offer` that `request` would take among `allowed` (empty: any), by the one placement rule;
/// `None` when they cannot be placed now. A request with no device claim takes none (`Some(empty)`).
/// Old: `MachineFacts::devices_for`.
pub fn devices_for(request: &Request, offer: &OfferRow, allowed: &[String]) -> Option<Vec<String>> {
    todo!("port work_order/fit.rs: MachineFacts::devices_for")
}

/// `offer` after `request` was placed there on `devices` under `key` until `until`: the room and the devices a
/// later order of the same pass no longer finds free. Old: `MachineFacts::hold`.
pub fn hold(offer: &mut OfferRow, request: &Request, devices: &[String], key: Id, until: Option<Moment>) {
    todo!("port work_order/fit.rs: MachineFacts::hold")
}

/// The room left on the machine after `request`, in tenths of its whole; `None` when the machine offers no
/// measure. Old: `MachineFacts::headroom_after_tenths`.
pub fn headroom_after_tenths(offer: &OfferRow, request: &Request) -> Option<u64> {
    todo!("port work_order/fit.rs: MachineFacts::headroom_after_tenths")
}
