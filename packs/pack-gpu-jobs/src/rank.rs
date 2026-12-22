// PORTED FROM crates/oneiron/src/work_order/rank.rs @ fc850abbb26
//! The rank slot's default rule: who starts first among the orders that can run now. It never decides who may
//! spend, and a blocked order at the head holds nothing, so a later order that can run still starts.
//!
//! Ported from the old `crates/oneiron/src/work_order/rank.rs`: values in, values out.
use crate::forms::{DECIDED_BY_DEFAULT, Decision, OrderClass, OrderRow};
use core_pack_api::rows::scope::Moment;
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeMap;

/// The rule's name in a decision's reason.
pub const RANK_RULE: &str = "class_then_fewest_running_then_oldest@1";

/// `orders` in the rule's order: class (interactive, normal, background), then the order whose workload has the
/// fewest running attempts in `running` (by workload), then the oldest, then the lowest id. Old: `rank`.
pub fn rank(orders: &[(Id, &OrderRow)], running: &BTreeMap<Id, u32>) -> Vec<Id> {
    let running_of = |order: &OrderRow| running.get(&order.workload).copied().unwrap_or(0);
    let mut ranked: Vec<(OrderClass, u32, Moment, Id)> = orders.iter().map(|(id, order)| (order.class, running_of(order), order.placed_at, *id)).collect();
    ranked.sort();
    ranked.into_iter().map(|(.., id)| id).collect()
}

/// The decision that put an order at `position` (from 0) of `ranked`, with at most `options_max` options
/// (`gpu.rank.options_max`). Old: `rank_decision`.
pub fn rank_decision(ranked: &[Id], position: usize, options_max: usize) -> Decision {
    let why = if position == 0 {
        "first by class, then the fewest running of its workload, then the oldest".to_string()
    } else {
        format!("place {} by class, running of its workload, then age", position + 1)
    };
    Decision {
        options: ranked.iter().take(options_max).map(Id::to_hex).collect(),
        pick: ranked.get(position).map(Id::to_hex).unwrap_or_default(),
        by: DECIDED_BY_DEFAULT,
        why: format!("{RANK_RULE}: {why}"),
    }
}

#[cfg(test)]
mod tests {



}
