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
mod tests {}
