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
    use super::*;
    use crate::fit::fixtures::{id, order};
    use crate::forms::Request;

    /// Class first, then the fewest running of the workload, then the oldest, then the lowest id.
    #[test]
    fn class_then_fewest_running_then_oldest_then_id() {
        let mut busy = order(Request::default());
        busy.workload = id("busy");
        let idle = OrderRow { workload: id("idle"), placed_at: Moment(5), ..busy.clone() };
        let urgent = OrderRow { class: OrderClass::Interactive, placed_at: Moment(9), ..busy.clone() };
        let later = OrderRow { placed_at: Moment(7), ..idle.clone() };
        let running = BTreeMap::from([(id("busy"), 2)]);
        let (a, b, c, d) = (id("a"), id("b"), id("c"), id("d"));
        let orders = [(a, &busy), (b, &later), (c, &idle), (d, &urgent)];
        assert_eq!(rank(&orders, &running), vec![d, c, b, a]);
    }

    /// The decision lists at most `options_max` options and picks the order at its place.
    #[test]
    fn the_decision_keeps_at_most_the_options_max_and_picks_the_place() {
        let ranked = [id("a"), id("b"), id("c")];
        let decision = rank_decision(&ranked, 2, 2);
        assert_eq!((decision.options.len(), decision.pick), (2, ranked[2].to_hex()));
        assert!(decision.why.starts_with(RANK_RULE));
    }
}
