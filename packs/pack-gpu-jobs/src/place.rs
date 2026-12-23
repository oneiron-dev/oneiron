// PORTED FROM crates/oneiron/src/work_order/place.rs @ fc850abbb26
//! The place slot's default rule: among the machines that fit now, the first under five steps (role, warm inputs,
//! least waste, headroom, the wished machine, then the id), each breaking only the ties of the one before, so
//! "why here" is one phrase. The rule never picks "wait" while a machine fits.
//!
//! Ported from the old `crates/oneiron/src/work_order/place.rs`: values in, values out.
use crate::fit;
use std::collections::BTreeSet;
use crate::forms::{DECIDED_BY_DEFAULT, Decision, OfferRow, OrderRow, Request};
use core_pack_api::base::fingerprint::Id;

/// The rule's name in a decision's reason.
pub const PLACE_RULE: &str = "role_warm_waste_headroom@1";

/// The work role an order is of when it names none: by what it claims. Old: `order_role`.
pub fn order_role(request: &Request) -> &'static str {
    if request.devices.iter().any(|claim| claim.count > 0) { "experiments" } else { "builds" }
}

/// The role a machine takes whatever it is: overflow, ranked after a machine of the order's role.
const SPILL: &str = "spill";

/// The five steps, each breaking only the ties of the one before. Old: `Score`.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Score {
    role: u8,
    warm: u8,
    waste_devices: usize,
    waste_memory_mib: u64,
    headroom: i64,
    unwished: u8,
}

/// Old: `score`. The order's role is the one it names, else the one its claims make.
fn score(order: &OrderRow, machine: Id, offer: &OfferRow) -> Score {
    let role_name = if order.wishes.role.is_empty() { order_role(&order.request) } else { order.wishes.role.as_str() };
    let roles = &offer.roles;
    let role = if roles.is_empty() || roles.iter().any(|role| role == role_name) {
        0
    } else if roles.iter().all(|role| role == SPILL) {
        2
    } else {
        1
    };
    let wanted = &order.wishes.warm;
    let held: BTreeSet<&String> = offer.facts.warm.iter().collect();
    let present = wanted.iter().filter(|input| held.contains(&input.name)).count();
    let warm = if present == wanted.len() { 0 } else if present > 0 { 1 } else { 2 };
    let claimed: BTreeSet<String> = fit::devices_for(&order.request, offer, &order.limits.devices).unwrap_or_default().into_iter().collect();
    let (waste_devices, waste_memory_mib) = offer.facts.devices.iter().filter(|device| !claimed.contains(&device.id)).fold((0, 0_u64), |(count, memory), device| (count + 1, memory.saturating_add(device.memory_mib)));
    let headroom = fit::headroom_after_tenths(offer, &order.request).map_or(0, |tenths| -i64::try_from(tenths).unwrap_or(i64::MAX));
    let unwished = u8::from(order.wishes.machine != Some(machine));
    Score { role, warm, waste_devices, waste_memory_mib, headroom, unwished }
}

/// "Why here" in one phrase: the first step that tells the first two apart. Old: `reason`.
fn reason(first: &Score, second: Option<&Score>, order: &OrderRow) -> String {
    let Some(second) = second else { return "the only machine that fits".to_string() };
    if first.role != second.role {
        "its role".to_string()
    } else if first.warm != second.warm {
        let names: Vec<&str> = order.wishes.warm.iter().map(|input| input.name.as_str()).collect();
        format!("already holds {}", names.join(", "))
    } else if (first.waste_devices, first.waste_memory_mib) != (second.waste_devices, second.waste_memory_mib) {
        "keeps devices free".to_string()
    } else if first.headroom != second.headroom {
        "most room".to_string()
    } else if first.unwished != second.unwished {
        "the machine the order wishes for".to_string()
    } else {
        "tie".to_string()
    }
}

/// The rule's ranking of `candidates` (each fits now) for `order`, and its decision: the first as the pick, the
/// top `options_max` (`gpu.place.options_max`) as options. `None` with no candidate.
/// Old: `place`, `score`, `reason`.
pub fn place(order: &OrderRow, candidates: &[(Id, &OfferRow)], options_max: usize) -> Option<(Id, Decision)> {
    let (whole, decision) = ranked(order, candidates, options_max)?;
    whole.first().map(|first| (*first, decision))
}

/// [`place`] with every candidate in the rule's order beside the decision, whose options are only
/// the top `options_max`: whoever explains a choice drops none of the others.
pub fn ranked(
    order: &OrderRow,
    candidates: &[(Id, &OfferRow)],
    options_max: usize,
) -> Option<(Vec<Id>, Decision)> {
    let mut scored: Vec<(Score, Id)> = candidates.iter().map(|(machine, offer)| (score(order, *machine, offer), *machine)).collect();
    scored.sort();
    let (first_score, first) = scored.first()?;
    let why = reason(first_score, scored.get(1).map(|(score, _)| score), order);
    let decision = Decision {
        options: scored.iter().take(options_max).map(|(_, machine)| machine.to_hex()).collect(),
        pick: first.to_hex(),
        by: DECIDED_BY_DEFAULT,
        why: format!("{PLACE_RULE}: {why}"),
    };
    Some((scored.into_iter().map(|(_, machine)| machine).collect(), decision))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::fixtures::{gpu, id, offer, order};
    use crate::forms::{DeviceClaim, Sharing, WarmInput};
    use core_pack_api::base::register::Name;

    /// The role first: a machine of the order's role, then any other, then a machine that only spills.
    #[test]
    fn the_role_comes_first_and_a_spill_machine_last() {
        let (a, b, c) = (id("a"), id("b"), id("c"));
        let roles = |names: &[&str]| OfferRow { roles: names.iter().map(|n| n.to_string()).collect(), ..offer(a, Vec::new()) };
        let (spill, other, builds) = (roles(&["spill"]), roles(&["experiments"]), roles(&["builds"]));
        let (pick, decision) = place(&order(Request::default()), &[(a, &spill), (b, &other), (c, &builds)], 6).expect("a machine fits");
        assert_eq!(pick, c);
        assert_eq!(decision.options, vec![c.to_hex(), b.to_hex(), a.to_hex()]);
        assert!(decision.why.ends_with("its role"));
    }

    /// Warm inputs, then the least waste of devices, then the most room, then the wished machine, then the id.
    #[test]
    fn warm_then_waste_then_room_then_wish_then_id() {
        let (a, b) = (id("a"), id("b"));
        let mut warm = order(Request::default());
        warm.wishes.warm = vec![WarmInput { name: "weights".into(), is_cache: true }];
        let holds = OfferRow { facts: crate::forms::ScopeFacts { warm: vec!["weights".into()], ..offer(a, Vec::new()).facts }, ..offer(a, Vec::new()) };
        assert_eq!(place(&warm, &[(a, &offer(a, Vec::new())), (b, &holds)], 6).map(|(m, d)| (m, d.why)), Some((b, format!("{PLACE_RULE}: already holds weights"))));
        let one_gpu = DeviceClaim {
            kind: Name::new("gpu"),
            count: 1,
            memory_mib: 0,
            features: Vec::new(),
            sharing: Sharing::Exclusive,
        };
        let claim = order(Request { devices: vec![one_gpu], ..Request::default() });
        let (two, one) = (offer(a, vec![gpu("x", 16), gpu("y", 16)]), offer(b, vec![gpu("z", 16)]));
        assert_eq!(place(&claim, &[(a, &two), (b, &one)], 6).map(|(m, _)| m), Some(b), "keeps devices free");
        let mut wished = order(Request::default());
        wished.wishes.machine = Some(b);
        assert_eq!(place(&wished, &[(a, &offer(a, Vec::new())), (b, &offer(b, Vec::new()))], 6).map(|(m, _)| m), Some(b));
        let lower = a.min(b);
        assert_eq!(place(&order(Request::default()), &[(a, &offer(a, Vec::new())), (b, &offer(b, Vec::new()))], 1).map(|(m, d)| (m, d.options.len())), Some((lower, 1)));
    }
}
