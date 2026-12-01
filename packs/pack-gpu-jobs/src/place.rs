//! The place slot's default rule: among the machines that fit now, the first under five steps (role, warm inputs,
//! least waste, headroom, the wished machine, then the id), each breaking only the ties of the one before, so
//! "why here" is one phrase. The rule never picks "wait" while a machine fits.
//!
//! Ported from the old `crates/oneiron/src/work_order/place.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::{Decision, OfferRow, OrderRow, Request};
use core_pack_api::base::fingerprint::Id;

/// The rule's name in a decision's reason.
pub const PLACE_RULE: &str = "role_warm_waste_headroom@1";

/// The work role an order is of when it names none: by what it claims. Old: `order_role`.
pub fn order_role(request: &Request) -> &'static str {
    todo!("port work_order/place.rs: order_role")
}

/// The rule's ranking of `candidates` (each fits now) for `order`, and its decision: the first as the pick, the
/// top `options_max` (`gpu.place.options_max`) as options. `None` with no candidate.
/// Old: `place`, `score`, `reason`.
pub fn place(order: &OrderRow, candidates: &[(Id, &OfferRow)], options_max: usize) -> Option<(Id, Decision)> {
    todo!("port work_order/place.rs: place")
}
