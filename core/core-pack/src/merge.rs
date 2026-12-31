//! Split and merge proposals use ordinary declarations. Audit their exact parents before
//! comparing capabilities; shared intent or membership alone never authorizes a merge.

use crate::{
    Access, ActorClass, BodyForm, Declaration, HookAt, HookDecl, Pin, PortDecl, VerbDecl,
    VerbPattern, validate::check_lineage, words,
};
use core_base::register::{Name, Refusal};
use std::collections::{BTreeMap, BTreeSet};

/// One capability that needs the Owner's approval, ordered by category and then by name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MergeWidening {
    GrantAskedPower(Name),
    VerbPower { verb: Name, power: Name },
    VerbGuardedEffect { verb: Name, effect: Name },
    VerbClass { verb: Name, class: Name },
    VerbCallers { verb: Name },
    HookAdded { name: Name },
    HeardKindAdded(Name),
    PortOfferedAdded(Name),
    PortFilledAdded(Name),
    BringAdded(Name),
    BodyFormEscalated { from: String, to: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeAudit {
    pub non_widening: bool,
    pub widened: Vec<MergeWidening>,
    pub requires_owner_approval: bool,
}

/// Check the proposed lineage against the admitted declarations, not just their names.
fn check_parents(parents: &[&Declaration], merged: &Declaration) -> Result<(), Refusal> {
    check_lineage(merged)?;
    if !(1..=2).contains(&parents.len()) || merged.parents.len() != parents.len() {
        return Err(Refusal::new(
            words::LINEAGE_UNFIT,
            "a split must pin its one parent and a merge must pin both parents",
        ));
    }
    let pins: BTreeSet<_> = parents.iter().map(|p| p.pin()).collect();
    // The declared pins are distinct and the counts match, so inclusion proves equality.
    if !merged.parents.iter().all(|pin| pins.contains(pin)) {
        return Err(Refusal::new(
            words::LINEAGE_UNFIT,
            format!("{} does not pin the parents being audited", merged.name),
        ));
    }
    Ok(())
}

fn body_tier(body: BodyForm) -> (u8, &'static str) {
    match body {
        BodyForm::None => (0, "None"),
        BodyForm::Sandboxed { .. } => (1, "Sandboxed"),
        BodyForm::Wasm { .. } => (2, "Wasm"),
        BodyForm::Organ { .. } => (3, "Organ"),
        BodyForm::Compiled => (4, "Compiled"),
    }
}

fn same_access(parent: &VerbDecl, merged: &VerbDecl) -> bool {
    match (&parent.access, &merged.access) {
        (Access::Read, Access::Read) => true,
        (Access::Write { class, .. }, Access::Write { class: c, .. }) => class == c,
        _ => false,
    }
}

fn admits_pair(parent: &VerbDecl, merged: &VerbDecl) -> bool {
    parent.power == merged.power && parent.callers == merged.callers && same_access(parent, merged)
}

// Every declaration of an existing name must agree. Only a new name can use a sibling.
fn parents_admit(
    same_name: &[&VerbDecl],
    on_power: &[&VerbDecl],
    admits: impl Fn(&VerbDecl) -> bool,
) -> bool {
    if same_name.is_empty() {
        on_power.iter().copied().any(admits)
    } else {
        same_name.iter().copied().all(admits)
    }
}

fn audit_verb_access(
    verb: &VerbDecl,
    same_name: &[&VerbDecl],
    on_power: &[&VerbDecl],
    widened: &mut BTreeSet<MergeWidening>,
) {
    let mut class_widened = false;
    if let Access::Write { class, .. } = &verb.access
        && !parents_admit(same_name, on_power, |v| {
            v.power == verb.power && same_access(v, verb)
        })
    {
        widened.insert(MergeWidening::VerbClass {
            verb: verb.name.clone(),
            class: class.clone(),
        });
        class_widened = true;
    }
    if on_power.is_empty() && verb.callers.is_holders_of_power() {
        return;
    }
    // A class change alone should not also be reported as a caller change.
    let callers_admitted = parents_admit(same_name, on_power, |v| {
        if class_widened {
            v.power == verb.power && v.callers == verb.callers
        } else {
            admits_pair(v, verb)
        }
    });
    if !callers_admitted {
        widened.insert(MergeWidening::VerbCallers {
            verb: verb.name.clone(),
        });
    }
}

fn audit_verbs(
    parents: &[&Declaration],
    merged: &Declaration,
    widened: &mut BTreeSet<MergeWidening>,
) {
    let mut by_power: BTreeMap<&Name, Vec<&VerbDecl>> = BTreeMap::new();
    let mut by_name: BTreeMap<&Name, Vec<&VerbDecl>> = BTreeMap::new();
    let mut effects: BTreeSet<&Name> = BTreeSet::new();
    for verb in parents.iter().flat_map(|p| &p.verbs) {
        by_power.entry(&verb.power).or_default().push(verb);
        by_name.entry(&verb.name).or_default().push(verb);
        effects.extend(&verb.effects);
    }
    for verb in &merged.verbs {
        let name = &verb.name;
        let on_power = by_power
            .get(&verb.power)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let same_name = by_name.get(name).map(Vec::as_slice).unwrap_or_default();
        if on_power.is_empty() {
            widened.insert(MergeWidening::VerbPower {
                verb: name.clone(),
                power: verb.power.clone(),
            });
        }
        for effect in &verb.effects {
            if !effects.contains(effect) {
                widened.insert(MergeWidening::VerbGuardedEffect {
                    verb: name.clone(),
                    effect: effect.clone(),
                });
            }
        }
        audit_verb_access(verb, same_name, on_power, widened);
    }
}

fn covers_pattern(old: &VerbPattern, new: &VerbPattern) -> bool {
    match new {
        VerbPattern::Exact(name) => old.matches(name),
        VerbPattern::Under(prefix) => {
            matches!(old, VerbPattern::Under(parent) if prefix.is_under(parent))
        }
    }
}

/// Each selector must be covered in the same phase, including its key restrictions.
fn covered_at<'a>(at: &HookAt, mut allowed: impl Iterator<Item = &'a HookAt> + Clone) -> bool {
    let selector = match at {
        HookAt::Host { .. } => return allowed.any(|old| old == at),
        HookAt::Before(s) | HookAt::After(s) => s,
    };
    if selector.verbs.is_empty() {
        return false;
    }
    let selectors = allowed.filter_map(|old| match old {
        HookAt::Before(s) | HookAt::After(s) if old.phase() == at.phase() => Some(s),
        _ => None,
    });
    selector.verbs.iter().all(|pattern| {
        let mut matching = selectors
            .clone()
            .filter(|s| s.verbs.iter().any(|old| covers_pattern(old, pattern)));
        if selector.keys.is_empty() {
            return matching.any(|s| s.keys.is_empty());
        }
        selector.keys.iter().all(|key| {
            matching
                .clone()
                .any(|s| s.keys.is_empty() || s.keys.contains(key))
        })
    })
}

fn hook_covered(parents: &[&Declaration], hook: &HookDecl) -> bool {
    use ActorClass::{Agent, Human, System};
    if hook.outcomes.is_empty() {
        return false;
    }
    let actors: &[ActorClass] = if hook.actors.is_empty() {
        &[Human, Agent, System]
    } else {
        &hook.actors
    };
    // Keep the outcome paired with its selector: permission to stop A and observe B
    // is not permission to stop B.
    for actor in actors {
        for outcome in &hook.outcomes {
            let allowed = parents.iter().flat_map(|p| &p.hooks).filter(|h| {
                (h.actors.is_empty() || h.actors.contains(actor)) && h.outcomes.contains(outcome)
            });
            if !covered_at(&hook.at, allowed.map(|h| &h.at)) {
                return false;
            }
        }
    }
    true
}

fn port_covered(parents: &[&Declaration], port: &PortDecl) -> bool {
    let mut offers = parents.iter().flat_map(|p| &p.ports_offered).filter(|old| {
        old.name == port.name && old.input == port.input && old.output == port.output
    });
    if port.operations.is_empty() {
        return offers.next().is_some();
    }
    port.operations
        .iter()
        .all(|op| offers.clone().any(|old| old.operations.contains(op)))
}

fn additions<'a, T: Ord>(
    items: &'a [T],
    inherited: impl Iterator<Item = &'a T>,
) -> impl Iterator<Item = &'a T> {
    let union: BTreeSet<_> = inherited.collect();
    items.iter().filter(move |item| !union.contains(*item))
}

/// Audit a one-parent split or two-parent merge. Invalid lineage is a refusal, not an
/// approvable capability change. This does not replace ordinary declaration validation.
pub fn audit_merge(parents: &[&Declaration], merged: &Declaration) -> Result<MergeAudit, Refusal> {
    use MergeWidening::*;
    check_parents(parents, merged)?;
    let mut widened = BTreeSet::new();
    for power in &merged.grant_asked.powers {
        if !parents.iter().any(|p| p.grant_asked.powers.contains(power)) {
            widened.insert(GrantAskedPower(power.clone()));
        }
    }
    audit_verbs(parents, merged, &mut widened);
    for hook in &merged.hooks {
        if !hook_covered(parents, hook) {
            widened.insert(HookAdded {
                name: hook.name.clone(),
            });
        }
    }
    for port in &merged.ports_offered {
        if !port_covered(parents, port) {
            widened.insert(PortOfferedAdded(port.name.clone()));
        }
    }
    for kind in additions(&merged.hears, parents.iter().flat_map(|p| &p.hears)) {
        widened.insert(HeardKindAdded(kind.clone()));
    }
    for port in additions(
        &merged.ports_filled,
        parents.iter().flat_map(|p| &p.ports_filled),
    ) {
        widened.insert(PortFilledAdded(port.clone()));
    }
    for pin in additions(&merged.brings, parents.iter().flat_map(|p| &p.brings)) {
        widened.insert(BringAdded(pin.name.clone()));
    }
    let (max, from) = parents
        .iter()
        .map(|p| body_tier(p.body))
        .max()
        .expect("checked parents");
    let (tier, to) = body_tier(merged.body);
    if tier > max {
        widened.insert(BodyFormEscalated {
            from: from.into(),
            to: to.into(),
        });
    }
    let non_widening = widened.is_empty();
    Ok(MergeAudit {
        non_widening,
        widened: widened.into_iter().collect(),
        requires_owner_approval: !non_widening,
    })
}

/// Refuse a proposal that Coach cannot make without the Owner.
pub fn require_non_widening_merge(
    parents: &[&Declaration],
    merged: &Declaration,
) -> Result<(), Refusal> {
    let audit = audit_merge(parents, merged)?;
    if !audit.non_widening {
        return Err(Refusal::new(
            words::MERGE_WIDENED,
            format!(
                "{} needs Owner approval for {:?}",
                merged.name, audit.widened
            ),
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverlapReason {
    SharedIntent {
        shared_tokens: Vec<String>,
        jaccard_ppm: u32,
    },
    SharedBrings {
        shared_packs: Vec<Name>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackOverlap {
    pub pack_a: Pin,
    pub pack_b: Pin,
    pub reasons: Vec<OverlapReason>,
}

fn intent_tokens(intent: &str) -> BTreeSet<String> {
    intent
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| word.len() >= 3)
        .map(str::to_ascii_lowercase)
        .filter(|word| {
            !matches!(
                word.as_str(),
                "the" | "and" | "for" | "with" | "from" | "that" | "this"
            )
        })
        .collect()
}

fn shared_intent(
    a: &BTreeSet<String>,
    b: &BTreeSet<String>,
    threshold: u32,
) -> Option<OverlapReason> {
    let shared_tokens: Vec<_> = a.intersection(b).cloned().collect();
    let shared = shared_tokens.len();
    if shared < 2 {
        return None;
    }
    let union = a.len() + b.len() - shared;
    let jaccard_ppm = (shared as u64 * 1_000_000 / union as u64) as u32;
    (jaccard_ppm >= threshold).then_some(OverlapReason::SharedIntent {
        shared_tokens,
        jaccard_ppm,
    })
}

/// Sorted pairs of distinct pack names, with intent first and bundle membership second.
/// Membership overlap uses names alone; the merge audit checks the full pins.
pub fn detect_overlapping_packs(
    installed: &[&Declaration],
    min_intent_jaccard_ppm: u32,
) -> Vec<PackOverlap> {
    let mut candidates = BTreeMap::new();
    for pack in installed {
        let tokens = intent_tokens(pack.intent().unwrap_or_default());
        if tokens.len() >= 2 || !pack.brings.is_empty() {
            let brings: BTreeSet<_> = pack.brings.iter().map(|p| &p.name).collect();
            candidates.insert(pack.pin(), (tokens, brings));
        }
    }
    let mut pairs = Vec::new();
    let mut remaining = candidates.iter();
    while let Some((a, (tokens, brings))) = remaining.next() {
        for (b, (other_tokens, other_brings)) in remaining.clone() {
            if a.name == b.name {
                continue;
            }
            let mut reasons = Vec::new();
            reasons.extend(shared_intent(tokens, other_tokens, min_intent_jaccard_ppm));
            let shared_packs: Vec<_> = brings
                .intersection(other_brings)
                .copied()
                .cloned()
                .collect();
            if !shared_packs.is_empty() {
                reasons.push(OverlapReason::SharedBrings { shared_packs });
            }
            if !reasons.is_empty() {
                pairs.push(PackOverlap {
                    pack_a: a.clone(),
                    pack_b: b.clone(),
                    reasons,
                });
            }
        }
    }
    pairs
}
