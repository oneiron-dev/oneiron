//! A rule across keys (card T30): every key is set, read and folded alone, so a rule that holds between keys (one
//! source per calendar system; a line's cap within the vault's) can be broken by two acts that each were valid, on two
//! machines that did not see each other. The core cannot hold the pair back; it reads a broken combination as the
//! strictest instead, the way an unreadable row reads (SG-2), and names the rule broken.

use crate::compare::{Direction, direction_under, meet_of};
use crate::key::KeyTable;
use crate::read::{InForce, ReadAt, Source, value_in_force};
use crate::slot::SlotStanding;
use crate::Value;
use core_base::register::{Name, Refusal};
use core_rows::store::View;
use core_decls::setting::{AcrossKeys, RuleAcrossKeys};
use std::collections::BTreeMap;

/// The rule of a rule across keys (its form is `core_decls::setting::AcrossKeys`): what its keys read at when it is
/// broken.
pub trait AcrossKeysRules {
    /// The values the keys read at when the rule is broken, from the values in force: `None` when it holds. Pure.
    /// Two sources both on: every one of them reads its strictest. A key wider than its bound: the meet of the two.
    fn repair(&self, keys: &KeyTable, values: &BTreeMap<Name, Value>) -> Option<BTreeMap<Name, Value>>;
}

impl AcrossKeysRules for AcrossKeys {
    fn repair(&self, keys: &KeyTable, values: &BTreeMap<Name, Value>) -> Option<BTreeMap<Name, Value>> {
        match self {
            AcrossKeys::AtMostOneOn(ks) => {
                let on = ks.iter().filter(|k| values.get(*k).and_then(Value::as_bool) == Some(true)).count();
                (on > 1).then(|| ks.iter().filter_map(|k| Some((k.clone(), keys.get(k)?.strictest.clone()))).collect())
            }
            AcrossKeys::NoWiderThan { key, than } => {
                let decl = keys.get(key)?;
                let (v, bound) = (values.get(key)?, values.get(than)?);
                let wider = matches!(direction_under(decl, keys.supplied(key), bound, v), Direction::Loosens | Direction::CannotCompare);
                wider.then(|| {
                    let met = meet_of(decl, v, bound).unwrap_or_else(|| decl.strictest.clone());
                    BTreeMap::from([(key.clone(), met)])
                })
            }
        }
    }
}

/// The values in force of the keys of `rules`, read from one view at `at`, with every broken rule read as its repair.
/// A value a broken rule changed names [`Source::BrokenRule`]; the second list names the rules broken.
pub fn values_under_rules(
    view: &dyn View,
    keys: &KeyTable,
    at: &ReadAt,
    rules: &[RuleAcrossKeys],
) -> Result<(BTreeMap<Name, InForce>, Vec<Name>), Refusal> {
    let mut read = BTreeMap::new();
    for key in rules.iter().flat_map(|r| r.rule.keys()) {
        if !read.contains_key(&key) {
            let in_force = value_in_force(view, keys, &key, at)?;
            read.insert(key, in_force);
        }
    }
    let mut broken: Vec<Name> = Vec::new();
    // A repair narrows a key that another rule reads (A <= B <= C with 8, 10, 5: B reads 5, and then A is wider than
    // B), so the rules are judged again against the repaired values until none moves a value. A repair only narrows,
    // so this ends; past the bound every key of a broken rule reads its strictest.
    for _ in 0..=rules.len().saturating_mul(read.len()) {
        let values: BTreeMap<Name, Value> = read.iter().map(|(k, f)| (k.clone(), f.value.clone())).collect();
        let mut moved = false;
        for r in rules {
            let Some(repair) = r.rule.repair(keys, &values) else { continue };
            if !broken.contains(&r.name) {
                broken.push(r.name.clone());
            }
            for (k, v) in repair {
                let (Some(f), Some(decl)) = (read.get_mut(&k), keys.get(&k)) else { continue };
                // Two broken rules on one key: the stricter of their repairs.
                let value = match f.source {
                    Source::BrokenRule => meet_of(decl, &f.value, &v).unwrap_or_else(|| decl.strictest.clone()),
                    _ => v,
                };
                moved |= value != f.value || f.source != Source::BrokenRule;
                *f = InForce { value, source: Source::BrokenRule, standing: SlotStanding::Conflict };
            }
        }
        if !moved {
            return held_after_repair(keys, rules, read, broken);
        }
    }
    for r in rules.iter().filter(|r| broken.contains(&r.name)) {
        for k in r.rule.keys() {
            if let (Some(f), Some(decl)) = (read.get_mut(&k), keys.get(&k)) {
                *f = InForce { value: decl.strictest.clone(), source: Source::BrokenRule, standing: SlotStanding::Conflict };
            }
        }
    }
    held_after_repair(keys, rules, read, broken)
}

/// A repair that moves nothing more is no proof that the rules hold: a rule its keys' strictest values still break
/// (two sources whose strictest is "on") cannot be repaired, and the read is refused, naming the rule.
fn held_after_repair(
    keys: &KeyTable,
    rules: &[RuleAcrossKeys],
    read: BTreeMap<Name, InForce>,
    broken: Vec<Name>,
) -> Result<(BTreeMap<Name, InForce>, Vec<Name>), Refusal> {
    let values: BTreeMap<Name, Value> = read.iter().map(|(k, f)| (k.clone(), f.value.clone())).collect();
    match rules.iter().find(|r| r.rule.repair(keys, &values).is_some()) {
        Some(r) => Err(Refusal::new(
            crate::words::DECLARATION_INVALID,
            format!("the rule across keys {} still breaks at its keys' strictest values", r.name),
        )),
        None => Ok((read, broken)),
    }
}
