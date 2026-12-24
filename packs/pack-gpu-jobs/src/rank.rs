// PORTED FROM crates/oneiron/src/work_order/rank.rs @ fc850abbb26
//! The rank slot's default rule: who starts first among the orders that can run now. It never decides who may
//! spend, and a blocked order at the head holds nothing, so a later order that can run still starts.
//!
//! Which rule that is, the Setting `gpu.rank.rule` says in one of two words. `first_come` is the ported rule
//! ([`RANK_RULE`]). `by_share`, the default, puts the lanes before it: the orders of no lane are served first, then
//! those of the lane that has used the smallest part of its allowance, and inside each the ported rule stands.
//!
//! Ported from the old `crates/oneiron/src/work_order/rank.rs`: values in, values out. The shares are not from there.
use crate::forms::{DECIDED_BY_DEFAULT, Decision, OrderClass, OrderRow};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::num::NonZeroU64;

/// The rule's name in a decision's reason.
pub const RANK_RULE: &str = "class_then_fewest_running_then_oldest@1";
/// The name of the shares in a decision's reason, before the rule that stands inside each.
pub const SHARE_RULE: &str = "no_lane_then_smallest_used_part@1";

/// The two words of `gpu.rank.rule`.
pub const BY_SHARE: Name = Name::new("by_share");
pub const FIRST_COME: Name = Name::new("first_come");
/// Why an order stands where it does when it waits for a card and not for its turn (`OrderStands::rule`): for device
/// memory to free, and for an order that takes a card alone or for an empty card.
pub const FIT: Name = Name::new("fit");
pub const ALONE: Name = Name::new("alone");

/// The rule a value of `gpu.rank.rule` names. One that is neither word is the default.
pub fn rule_of(value: Option<&Value>) -> Name {
    let first_come = value.and_then(Value::as_name) == Some(&FIRST_COME);
    if first_come { FIRST_COME } else { BY_SHARE }
}

/// The part of its allowance a lane has used in the period that holds now, as the lane economy's port answers it
/// (`ports::LANE_SHARE_USED`). Two parts compare as the fractions they are, with nothing rounded; an allowance is never 0.
// NAMES[pack-lane-economy]: `ShareUsed { used_ms, allowance_secs }`, mirrored by field order.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Part {
    pub used_ms: u64,
    pub allowance_secs: NonZeroU64,
}

impl Ord for Part {
    fn cmp(&self, other: &Part) -> Ordering {
        let across =
            |one: &Part, two: &Part| u128::from(one.used_ms) * u128::from(two.allowance_secs.get());
        across(self, other).cmp(&across(other, self))
    }
}

impl PartialOrd for Part {
    fn partial_cmp(&self, other: &Part) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Part {
    fn eq(&self, other: &Part) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Part {}

/// `ranked` as the shares put it: the orders with no part in `parts` (of no lane) first, then the smallest part. The
/// orders of one part stay as they stood.
pub fn by_share(mut ranked: Vec<Id>, parts: &BTreeMap<Id, Part>) -> Vec<Id> {
    ranked.sort_by_key(|id| parts.get(id).copied());
    ranked
}

/// What a decision says of the shares, where an order of a lane waits beside others.
pub fn share_reason(part: Option<&Part>) -> String {
    let Some(part) = part else {
        return format!("{SHARE_RULE}: of no lane, before every order of a lane");
    };
    let (used, may_use) = (part.used_ms, part.allowance_secs);
    format!("{SHARE_RULE}: its lane has used {used} ms of {may_use} s")
}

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
