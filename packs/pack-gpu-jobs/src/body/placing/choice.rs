//! Final validated machine choice over the current filtered fit set.

use super::{Call, decide};
use crate::decider::{PLACE_WAIT, SlotPolicy, may_wait};
use crate::forms::{Decision, OfferRow, OrderRow, Wait, slots};
use crate::place;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeSet;

/// A validated placement choice: `machine` is proved to belong to the current fit set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Chosen {
    pub order: Id,
    pub machine: Id,
    pub placed: Decision,
}

/// What an order that fits a machine now comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ChoiceOutcome {
    Picked(Chosen),
    /// The decider waits for a better machine: the order starts nowhere and is not asked about before `reask_at`.
    Wait {
        reask_at: Moment,
        decision: Decision,
    },
}

/// Rank the already-filtered `candidates`, consult the decider unless `default_only`,
/// and validate that the winning pick belongs to `candidates` (never all offers).
/// `None`: the pick is no candidate.
pub(super) fn choose(
    call: &Call,
    order_id: Id,
    order: &OrderRow,
    candidates: &[(Id, &OfferRow)],
    options_max: usize,
    default_only: bool,
) -> Option<ChoiceOutcome> {
    let (_, rule) = place::place(order, candidates, options_max)?;
    let decision = if default_only {
        rule
    } else {
        asked(call, order, candidates, rule)
    };
    if decision.pick == PLACE_WAIT {
        let reask_at = reask_at(call, order.wait);
        return Some(ChoiceOutcome::Wait { reask_at, decision });
    }
    validate_pick(order_id, candidates, decision).map(ChoiceOutcome::Picked)
}

/// The decision at the order's own turn. The rule never waits while a machine fits, so the wait is an option only where
/// a decider is named, and only while the order may wait. Without a decider the rule's decision stays as it is.
fn asked(
    call: &Call,
    order: &OrderRow,
    candidates: &[(Id, &OfferRow)],
    mut rule: Decision,
) -> Decision {
    let policy = SlotPolicy::of_settings(&call.cx.settings);
    if policy.filled_by.is_none() {
        return rule;
    }
    let mut facts: Vec<_> = candidates.iter().map(machine_facts).collect();
    if may_wait(order.wait, call.cx.at) {
        let wait = "wait for a better machine and re-check later";
        rule.options.push(PLACE_WAIT.to_owned());
        facts.push((PLACE_WAIT.to_owned(), wait.to_owned()));
    }
    decide(call, slots::PLACE, rule, &facts)
}

/// What the machine offers this order, in one phrase.
fn machine_facts((machine, offer): &(Id, &OfferRow)) -> (String, String) {
    let facts = &offer.facts;
    let free = facts.devices.iter().filter(|one| one.held_by.is_none());
    let free: Vec<String> = free
        .map(|one| format!("{} of {} MiB", one.kind, one.memory_mib))
        .collect();
    let phrase = format!(
        "{} of {} devices free [{}], {} MiB memory and {} threads free, rented={}",
        free.len(),
        facts.devices.len(),
        free.join(", "),
        facts.memory_free_mib,
        facts.threads_free,
        offer.rented.is_some(),
    );
    (machine.to_hex(), phrase)
}

/// `gpu.decide.place_wait_reask_ms` from now, and never past the end of the order's own wait.
fn reask_at(call: &Call, wait: Wait) -> Moment {
    let policy = SlotPolicy::of_settings(&call.cx.settings);
    let at = Moment(call.cx.at.0.saturating_add(policy.place_wait_reask_ms));
    match wait {
        Wait::Until(until) => at.min(until),
        Wait::No | Wait::Open => at,
    }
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
