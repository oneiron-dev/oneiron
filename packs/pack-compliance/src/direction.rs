//! The direction test of a change of the rows: a tightening, a refresh, or a loosening (or a change that cannot
//! be ordered). Port of the old `campaign/compliance/amend_semantics.rs` and the classification of `amend.rs`:
//! what EXECUTES is compared (the rows each place and channel selects, whether a lawful-basis row covers it, each
//! row's lawful basis as data, its exemption's evidence and its prohibited list sources), not which rows are
//! listed. Only a proven absence of any new pass is a tightening (COMP-I2). The old pack-wide dials are Settings
//! now; the core orders a change of a Setting by its compare rule.

use crate::forms::{CHANNEL_ANY, ChangeClass, PLACE_NONE, RuleKind, RuleRef, RuleRow};
use crate::judge::{implies, matching_rows, normalize_token};
use std::collections::BTreeSet;

#[derive(Debug, Default)]
struct Delta {
    loosened: bool,
    tightened: bool,
}

/// Orders `proposed` against `current` on every axis that decides a verdict.
pub fn classify(current: &[RuleRow], proposed: &[RuleRow]) -> ChangeClass {
    let mut delta = Delta::default();
    row_survival(current, proposed, &mut delta);
    lane_delta(current, proposed, &mut delta);
    match (delta.loosened, delta.tightened) {
        (true, _) => ChangeClass::LooseningOrUnordered,
        (false, true) => ChangeClass::Tightening,
        (false, false) => ChangeClass::Refresh,
    }
}

/// The rows in force with `change` put: each row replaces the row of its identity, or is added.
pub fn with_change(current: &[RuleRow], change: &[RuleRow]) -> Vec<RuleRow> {
    let mut next = current.to_vec();
    for row in change {
        match next.iter_mut().find(|held| held.rule_ref() == row.rule_ref()) {
            Some(held) => *held = row.clone(),
            None => next.push(row.clone()),
        }
    }
    next
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Order {
    Same,
    Stricter,
    Unordered,
}

impl Order {
    fn and(self, other: Order) -> Order {
        match (self, other) {
            (Order::Unordered, _) | (_, Order::Unordered) => Order::Unordered,
            (Order::Same, Order::Same) => Order::Same,
            _ => Order::Stricter,
        }
    }
}

/// Every current row must survive on its identity and demand no less. A deleted row, a widened exemption and any
/// edit of the requirement's text cannot be ordered; a lawful basis that provably admits only sends the old one
/// admitted, and more prohibited list sources, are stricter.
fn row_survival(current: &[RuleRow], proposed: &[RuleRow], delta: &mut Delta) {
    for row in current {
        let order = proposed.iter().find(|next| next.rule_ref() == row.rule_ref()).map_or(Order::Unordered, |next| row_order(row, next));
        match order {
            Order::Same => {}
            Order::Stricter => delta.tightened = true,
            Order::Unordered => delta.loosened = true,
        }
    }
}

fn row_order(current: &RuleRow, proposed: &RuleRow) -> Order {
    // The requirement, the exemption and the exemption's evidence (the old pack-wide binding, which was never
    // ordered either) must stay as they are.
    if (&current.requirement, current.b2b_exemption, current.exemption_evidence) != (&proposed.requirement, proposed.b2b_exemption, proposed.exemption_evidence) {
        return Order::Unordered;
    }
    let basis = match (&current.basis_requirement, &proposed.basis_requirement) {
        (None, None) => Order::Same,
        (Some(held), Some(next)) if held == next => Order::Same,
        (Some(held), Some(next)) if implies(next, held) => Order::Stricter,
        _ => Order::Unordered,
    };
    // The old pack-wide list of prohibited sources: a class taken away loosens, a class added tightens.
    let held: BTreeSet<&String> = current.prohibited_list_sources.iter().collect();
    let next: BTreeSet<&String> = proposed.prohibited_list_sources.iter().collect();
    let sources = if held == next {
        Order::Same
    } else if next.is_superset(&held) {
        Order::Stricter
    } else {
        Order::Unordered
    };
    basis.and(sources)
}

/// Compares every lane both sets make: each place either one names, each channel either one names, and one
/// channel neither names (the lane only rows of every channel reach). Naming a place the current rows do not is
/// not additive: the evaluator trusts any place a row names, so the addition takes that place OUT of the strict
/// place's rows and hands it to exactly the rows proposed. A lane the current rows leave uncovered asks at every
/// send; a change that covers it can let one through. A row added to a covered lane of a named place only adds a
/// requirement.
fn lane_delta(current: &[RuleRow], proposed: &[RuleRow], delta: &mut Delta) {
    let named_now = named_places(current);
    let named_next = named_places(proposed);
    let channels = lane_channels(current, proposed);
    for place in named_now.union(&named_next) {
        if named_now.contains(place) != named_next.contains(place) {
            delta.loosened = true;
            continue;
        }
        for channel in &channels {
            let held = matching_rows(current, place, channel);
            let next = matching_rows(proposed, place, channel);
            let covered = |rows: &[&RuleRow]| rows.iter().any(|row| row.kind == RuleKind::LawfulBasis);
            if !covered(&held) && covered(&next) {
                delta.loosened = true;
            }
            let held_refs: BTreeSet<RuleRef> = held.iter().map(|row| row.rule_ref()).collect();
            if next.iter().any(|row| !held_refs.contains(&row.rule_ref())) {
                delta.tightened = true;
            }
        }
    }
}

fn named_places(rows: &[RuleRow]) -> BTreeSet<&str> {
    rows.iter().map(|row| row.place.as_str()).filter(|place| *place != PLACE_NONE).collect()
}

/// Every channel either set names, normalized as a send's is, and one channel neither names.
fn lane_channels(current: &[RuleRow], proposed: &[RuleRow]) -> BTreeSet<String> {
    let mut channels: BTreeSet<String> =
        current.iter().chain(proposed).filter(|row| row.channel != CHANNEL_ANY).map(|row| normalize_token(&row.channel)).collect();
    let mut unnamed = String::from("unnamed_channel");
    while channels.contains(&unnamed) {
        unnamed.push('_');
    }
    channels.insert(unnamed);
    channels
}
