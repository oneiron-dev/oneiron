//! Final validated machine choice over the current filtered fit set.

use super::{Call, decide};
use crate::forms::{Decision, OfferRow, OrderRow, slots};
use crate::place;
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeSet;

/// A validated placement choice: `machine` is proved to belong to the current fit set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Chosen {
    pub order: Id,
    pub machine: Id,
    pub placed: Decision,
}

/// Rank the already-filtered `candidates`, consult the decider unless `default_only`,
/// and validate that the winning pick belongs to `candidates` (never all offers).
pub(super) fn choose(
    call: &Call,
    order_id: Id,
    order: &OrderRow,
    candidates: &[(Id, &OfferRow)],
    options_max: usize,
    default_only: bool,
) -> Option<Chosen> {
    let (_, rule) = place::place(order, candidates, options_max)?;
    let placed = if default_only {
        rule
    } else {
        decide(call, slots::PLACE, rule)
    };
    validate_pick(order_id, candidates, placed)
}

/// Validates that `placed.pick` names a machine in the current fit set `candidates`.
pub(super) fn validate_pick(
    order_id: Id,
    candidates: &[(Id, &OfferRow)],
    placed: Decision,
) -> Option<Chosen> {
    let fit_set: BTreeSet<Id> = candidates.iter().map(|(machine, _)| *machine).collect();
    let machine = fit_set
        .iter()
        .copied()
        .find(|machine| machine.to_hex() == placed.pick)?;
    Some(Chosen {
        order: order_id,
        machine,
        placed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decider::{SlotPolicy, ask_for, decided};
    use crate::fit::fixtures::{id, offer, order};
    use crate::forms::{Request, SlotAnswer};
    use core_pack_api::base::register::Name;

    #[test]
    fn out_of_set_pick_is_never_validated_and_decider_falls_back_to_fit_set() {
        let (a, b, c) = (id("a"), id("b"), id("c"));
        let (oa, ob) = (offer(a, Vec::new()), offer(b, Vec::new()));
        let order_row = order(Request::default());
        let candidates = [(a, &oa), (b, &ob)];
        let (_, rule) = place::place(&order_row, &candidates, 6).expect("two fit");

        let policy = SlotPolicy {
            filled_by: Some(Name::new("decider")),
            deadline_ms: 5_000,
            place_wait_reask_ms: 60_000,
        };
        let ask = ask_for(slots::PLACE, &rule, &[], &policy).expect("two options");
        let bad_reply = SlotAnswer {
            pick: c.to_hex(),
            why: "vetoed machine".into(),
        };
        let resolved = decided(&ask, rule.clone(), Some(&bad_reply), &Name::new("decider"));
        let chosen =
            validate_pick(id("order"), &candidates, resolved).expect("fallback in fit set");
        assert_eq!(chosen.order, id("order"));
        assert!(chosen.machine == a || chosen.machine == b);
        assert_ne!(chosen.machine, c);

        let forged = Decision {
            pick: c.to_hex(),
            ..rule
        };
        assert_eq!(validate_pick(id("order"), &candidates, forged), None);
    }

    #[test]
    fn validate_pick_only_ever_accepts_a_member_of_candidates() {
        let ids = [id("m0"), id("m1"), id("m2"), id("m3"), id("m4")];
        let offers: Vec<OfferRow> = ids.iter().map(|m| offer(*m, Vec::new())).collect();
        let candidates = [(ids[0], &offers[0]), (ids[1], &offers[1])];
        let (_, rule) = place::place(&order(Request::default()), &candidates, 6).unwrap();
        for (pick_idx, picked) in ids.iter().enumerate() {
            let candidate = Decision {
                pick: picked.to_hex(),
                ..rule.clone()
            };
            let result = validate_pick(id("ord"), &candidates, candidate);
            if pick_idx < 2 {
                assert_eq!(result.map(|c| c.machine), Some(*picked));
            } else {
                assert_eq!(result, None);
            }
        }
    }
}
