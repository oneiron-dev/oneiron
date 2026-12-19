//! The direct Owner's inventory is a projection of the Grants already shown, not an
//! access decision for the caller or a history of one-time approvals.

use crate::types::CoreFacts;
use core_base::register::Name;
use core_decls::grant::{OwnerAccess, keys};
use core_decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_grant::judge::OwnerAccessIn;
use core_grant::{Grant, GrantId, GrantState, HolderPerson};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_scope::ParentChain;
use serde::de::{SeqAccess, Visitor, value::SeqAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

/// Join `grant` to `Shown.grants` for the holder and giver. Its scope is that Grant's
/// reach less the narrowings removing `setting_key_power(key)`, not a second, wider copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantOpening {
    pub grant: GrantId,
    pub key: Name,
    /// Authority time of the introducing give, when the evidence is available.
    pub since: Option<Moment>,
}

pub(super) fn shown(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    grants: &[(Grant, GrantState)],
) -> Vec<GrantOpening> {
    if facts.owner_access() != OwnerAccess::Direct {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (grant, _) in grants {
        append_openings(view, facts, grant, &mut out);
    }
    out
}

fn append_openings(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    grant: &Grant,
    out: &mut Vec<GrantOpening>,
) {
    let mut names = core_grant::fold::opening_names(grant)
        .filter(|(key, _)| registered(facts, key))
        .peekable();
    if names.peek().is_none() {
        return;
    }
    // Test at the root of this Grant's own reach, not where the Owner asked. If a
    // narrowing covers that root it covers the whole Grant; smaller cuts stay visible.
    let place = core_grant::rows::place_of(&grant.reach, &super::super::vault_place());
    let Ok(chain) = crate::core_body::chain_at(view, &place) else {
        return;
    };
    let pause_after = pause_after(view, facts, &chain);
    let grants = &facts.folded.grant;
    for (key, verb) in names {
        let input = OwnerAccessIn {
            caller: grant.holder.as_person(),
            direct_eligible: false,
            verb: &verb,
            at: &grant.reach,
            grants,
            people: &facts.folded.people,
            chain: &chain,
            authority_now: facts.times.authority,
            recording_now: facts.times.recording,
            pause_after: &pause_after,
            setting_open: false,
        };
        if input.named_candidate(grant.id, |id| core_grant::access::last_use_of(view, id)) {
            let since = grants.opening_since(&grant.id, &key, &chain, |act| {
                core_vault::log::act(view, &act).map(|a| a.body.at)
            });
            out.push(GrantOpening {
                grant: grant.id,
                key,
                since,
            });
        }
    }
}

/// The Gate's owner_open declaration shape. A spelling alone, an ordinary guard
/// key or even a risky flag of another shape is not a registered control.
fn registered(facts: &CoreFacts<'_>, key: &Name) -> bool {
    facts.tables.keys.get(key).is_some_and(|decl| {
        decl.value_type == ValueType::Bool
            && decl.default == Value::Bool(false)
            && decl.strictest == Value::Bool(false)
            && decl.rule == CompareRule::FalseIsStricter
            && decl.set_by == SetBy::Risky
            && decl.places == [PlaceKind::Vault]
    })
}

fn pause_after(view: &dyn View, facts: &CoreFacts<'_>, chain: &ParentChain) -> Value {
    let key = keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    let table = &facts.tables.keys;
    if table.get(&key).is_none() {
        return Value::Absent;
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        ..core_setting::ReadAt::vault()
    };
    core_setting::value_in_force(view, table, &key, &at)
        .map(|v| v.value)
        .unwrap_or(Value::Int(0))
}

/// Serde's field default handles a missing map field. Positional postcard instead
/// reports EOF reading the list length when the old reply stops after `ends`.
/// Once the list has started, a truncated entry must still fail to decode.
pub(super) fn read_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<GrantOpening>, D::Error> {
    let mut started = false;
    match d.deserialize_seq(OpeningList(&mut started)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(Vec::new())
        }
        result => result,
    }
}

struct OpeningList<'a>(&'a mut bool);

impl<'de> Visitor<'de> for OpeningList<'_> {
    type Value = Vec<GrantOpening>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a list of Grant openings")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        *self.0 = true;
        Vec::deserialize(SeqAccessDeserializer::new(seq))
    }
}
