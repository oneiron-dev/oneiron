//! The direction test of a change of the rows: a tightening, a refresh, or a loosening (or a change that cannot
//! be ordered). Port of the old `campaign/compliance/amend_semantics.rs` and the classification of `amend.rs`:
//! what EXECUTES is compared (the rows each place and channel selects, whether a lawful-basis row covers it, each
//! row's lawful basis as data, its exemption's evidence and its prohibited list sources), not which rows are
//! listed. Only a proven absence of any new pass is a tightening (COMP-I2). The old pack-wide dials are Settings
//! now; the core orders a change of a Setting by its compare rule.

use crate::forms::{CHANNEL_ANY, ChangeClass, PLACE_NONE, RuleKind, RuleRef, RuleRow};
use crate::judge::{implies, normalize_token, place_chain};
use std::collections::{BTreeMap, BTreeSet};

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
    let mut at: BTreeMap<RuleRef, usize> = next.iter().enumerate().map(|(i, row)| (row.rule_ref(), i)).collect();
    for row in change {
        match at.get(&row.rule_ref()) {
            Some(i) => next[*i] = row.clone(),
            None => {
                at.insert(row.rule_ref(), next.len());
                next.push(row.clone());
            }
        }
    }
    next
}

/// Whether `row` may take the place of `held`, the row in force of its identity, through tighten or loosen.
/// Two rules of the old code (`campaign/compliance/amend.rs`, the version must advance; and
/// `gate/dispatch_compliance/contracts.rs`, a change is bound to the version it was written against): the row
/// carries the held version plus one, so a change written against an older row, or carrying the same version, is
/// refused. And a row's verification (`verified_at`, its source) is not part of a change: only
/// `compliance.rules.verify` moves it, so no change of the rows makes a stale row fresh.
pub fn replaces(held: &RuleRow, row: &RuleRow) -> Result<(), String> {
    if (row.verified_at, &row.source) != (held.verified_at, &held.source) {
        return Err("a change keeps the verification (verified_at, source) of the row in force; compliance.rules.verify moves it".into());
    }
    if held.version.checked_add(1) != Some(row.version) {
        return Err(format!("the row in force has version {}; a row that replaces it carries the next version and no other", held.version));
    }
    Ok(())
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
    let next: BTreeMap<RuleRef, &RuleRow> = proposed.iter().map(|row| (row.rule_ref(), row)).collect();
    for row in current {
        let order = next.get(&row.rule_ref()).map_or(Order::Unordered, |next| row_order(row, next));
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
    let (held_at, next_at) = (by_place(current), by_place(proposed));
    let channels = lane_channels(current, proposed);
    let places: BTreeSet<&str> = held_at.keys().chain(next_at.keys()).copied().collect();
    for place in places {
        if held_at.contains_key(place) != next_at.contains_key(place) {
            delta.loosened = true;
            continue;
        }
        for channel in &channels {
            let held = lane_rows(&held_at, place, channel);
            let next = lane_rows(&next_at, place, channel);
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

/// The rows of each named place (the disposition row's `none` apart), read once for a set of rows.
fn by_place(rows: &[RuleRow]) -> BTreeMap<&str, Vec<&RuleRow>> {
    let mut at: BTreeMap<&str, Vec<&RuleRow>> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.place != PLACE_NONE) {
        at.entry(row.place.as_str()).or_default().push(row);
    }
    at
}

/// The rows that govern a place and a channel, as the evaluator selects them (`judge::matching_rows`): the rows
/// of the place and of each of its parents, of every channel or of this one. Looked up by place, not searched.
fn lane_rows<'a>(at: &BTreeMap<&str, Vec<&'a RuleRow>>, place: &str, channel: &str) -> Vec<&'a RuleRow> {
    let on_chain = place_chain(place).into_iter().filter_map(|step| at.get(step.as_str())).flatten();
    on_chain.filter(|row| row.channel == CHANNEL_ANY || row.channel == channel).copied().collect()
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
