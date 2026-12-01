//! The rank slot's default rule: who starts first among the orders that can run now. It never decides who may
//! spend, and a blocked order at the head holds nothing, so a later order that can run still starts.
//!
//! Ported from the old `crates/oneiron/src/work_order/rank.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::{Decision, OrderRow};
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeMap;

/// The rule's name in a decision's reason.
pub const RANK_RULE: &str = "class_then_fewest_running_then_oldest@1";

/// `orders` in the rule's order: class (interactive, normal, background), then the order whose workload has the
/// fewest running attempts in `running` (by workload), then the oldest, then the lowest id. Old: `rank`.
pub fn rank(orders: &[(Id, &OrderRow)], running: &BTreeMap<Id, u32>) -> Vec<Id> {
    todo!("port work_order/rank.rs: rank")
}

/// The decision that put an order at `position` (from 0) of `ranked`, with at most `options_max` options
/// (`gpu.rank.options_max`). Old: `rank_decision`.
pub fn rank_decision(ranked: &[Id], position: usize, options_max: usize) -> Decision {
    todo!("port work_order/rank.rs: rank_decision")
}
