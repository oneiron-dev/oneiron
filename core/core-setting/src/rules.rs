//! A rule across keys (card T30): every key is set, read and folded alone, so a rule that holds between keys (one
//! source per calendar system; a line's cap within the vault's) can be broken by two acts that each were valid, on two
//! machines that did not see each other. The core cannot hold the pair back; it reads a broken combination as the
//! strictest instead, the way an unreadable row reads (SG-2), and names the rule broken.

use crate::compare::{Direction, direction, meet};
use crate::key::KeyTable;
use crate::read::{InForce, ReadAt, Source, value_in_force};
use crate::slot::SlotStanding;
use crate::Value;
use core_base::register::{Name, Refusal};
use core_rows::store::View;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// TRIAL[seam-B10s2-a]: a rule across keys has no declared form in core-decls; it stands here until the seam carries it beside KeyDecl.
/// What a rule across keys asks of their values in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcrossKeys {
    /// Of these keys (each a `Bool` whose `true` turns a thing on), at most one is on.
    AtMostOneOn(Vec<Name>),
    /// The first key's value is no wider than the second's, by the first key's rule.
    NoWiderThan { key: Name, than: Name },
}

/// A rule across keys, by its name, as a pack or the core declares it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleAcrossKeys {
    pub name: Name,
    pub rule: AcrossKeys,
}

impl AcrossKeys {
    /// The keys the rule reads.
    pub fn keys(&self) -> Vec<Name> {
        match self {
            AcrossKeys::AtMostOneOn(ks) => ks.clone(),
            AcrossKeys::NoWiderThan { key, than } => vec![key.clone(), than.clone()],
        }
    }

    /// The values the keys read at when the rule is broken, from the values in force: `None` when it holds. Pure.
    /// Two sources both on: every one of them reads its strictest. A key wider than its bound: the meet of the two.
    pub fn repair(&self, keys: &KeyTable, values: &BTreeMap<Name, Value>) -> Option<BTreeMap<Name, Value>> {
        match self {
            AcrossKeys::AtMostOneOn(ks) => {
                let on = ks.iter().filter(|k| values.get(*k).and_then(Value::as_bool) == Some(true)).count();
                (on > 1).then(|| ks.iter().filter_map(|k| Some((k.clone(), keys.get(k)?.strictest.clone()))).collect())
            }
            AcrossKeys::NoWiderThan { key, than } => {
                let decl = keys.get(key)?;
                let (v, bound) = (values.get(key)?, values.get(than)?);
                let wider = matches!(direction(decl.rule, bound, v), Direction::Loosens | Direction::CannotCompare);
                wider.then(|| {
                    let met = meet(decl.rule, v, bound).unwrap_or_else(|| decl.strictest.clone());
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
    let values: BTreeMap<Name, Value> = read.iter().map(|(k, f)| (k.clone(), f.value.clone())).collect();
    let mut broken = Vec::new();
    for r in rules {
        let Some(repair) = r.rule.repair(keys, &values) else { continue };
        broken.push(r.name.clone());
        for (k, v) in repair {
            let (Some(f), Some(decl)) = (read.get_mut(&k), keys.get(&k)) else { continue };
            // Two broken rules on one key: the stricter of their repairs.
            let value = match f.source {
                Source::BrokenRule => meet(decl.rule, &f.value, &v).unwrap_or_else(|| decl.strictest.clone()),
                _ => v,
            };
            *f = InForce { value, source: Source::BrokenRule, standing: SlotStanding::Conflict };
        }
    }
    Ok((read, broken))
}
