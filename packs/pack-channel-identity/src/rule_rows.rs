//! The rule rows as the value of the Setting `identity.select.rules`: a list of maps, one per row.
//!
//! A row: `id` (text), `relationship` and `face` (their words), `priority` (a whole number), `enabled`,
//! `updated_at`, and, when the row names one address, `platform` and `address`. Where a row applies is the place
//! its value is set at (the nearest place's value is the one a selection reads), so every row read here has the
//! vault's scope. The old rule set's own revision counter and classes of writer are Setting's (a stale change is
//! refused there).

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;

use crate::selection::{Face, Relationship, RuleScope, SelectionRefusal, SelectionRule};

const RELATIONSHIPS: [(Relationship, &str); 6] = [
    (Relationship::WorkDeal, "work_deal"),
    (Relationship::SchedulingLogistics, "scheduling_logistics"),
    (Relationship::CampaignOutreach, "campaign_outreach"),
    (Relationship::TransactionalSystem, "transactional_system"),
    (Relationship::PersonalFriends, "personal_friends"),
    (Relationship::GroupSpace, "group_space"),
];

const FACES: [(Face, &str); 6] = [
    (Face::OwnerAccount, "owner_account"),
    (Face::AgentNamedAddress, "agent_named_address"),
    (Face::SideDomainAddress, "side_domain_address"),
    (Face::HouseIdentity, "house_identity"),
    (Face::CompanionIdentity, "companion_identity"),
    (Face::NamedGroupParticipant, "named_group_participant"),
];

fn word_of<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(item, _)| *item == value).map_or("", |(_, word)| word)
}

fn by_word<T: Copy>(table: &[(T, &'static str)], word: &str) -> Option<T> {
    table.iter().find(|(_, item)| *item == word).map(|(value, _)| *value)
}

/// The rule rows as a Setting's value. `address_of` gives a named address back as its platform and address.
pub fn rules_to_value(rules: &[SelectionRule<Id>], address_of: impl Fn(&Id) -> Option<(String, String)>) -> Value {
    Value::List(
        rules
            .iter()
            .map(|rule| {
                let mut row = BTreeMap::new();
                row.insert("id".to_owned(), Value::Text(rule.id.clone()));
                row.insert("relationship".to_owned(), Value::Text(word_of(&RELATIONSHIPS, rule.relationship).to_owned()));
                row.insert("face".to_owned(), Value::Text(word_of(&FACES, rule.face).to_owned()));
                row.insert("priority".to_owned(), Value::Int(i64::from(rule.priority)));
                row.insert("enabled".to_owned(), Value::Bool(rule.enabled));
                row.insert("updated_at".to_owned(), Value::Int(i64::try_from(rule.updated_at).unwrap_or(i64::MAX)));
                if let Some((platform, address)) = rule.pinned_address.as_ref().and_then(&address_of) {
                    row.insert("platform".to_owned(), Value::Text(platform));
                    row.insert("address".to_owned(), Value::Text(address));
                }
                Value::Map(row)
            })
            .collect(),
    )
}

/// The rule rows a Setting's value holds. `id_of` makes the id of a named address from its platform and address.
///
/// # Errors
/// [`SelectionRefusal::RuleOutOfForm`] for a value that is no list of rows, a row with an unknown word, a
/// missing field, or half of a named address.
pub fn rules_from_value(value: &Value, id_of: impl Fn(&str, &str) -> Id) -> Result<Vec<SelectionRule<Id>>, SelectionRefusal> {
    let out_of_form = SelectionRefusal::RuleOutOfForm;
    let rows = value.as_list().ok_or(out_of_form)?;
    rows.iter()
        .map(|row| {
            let row = row.as_map().ok_or(out_of_form)?;
            let text = |name: &str| row.get(name).and_then(Value::as_text);
            let pinned_address = match (text("platform"), text("address")) {
                (Some(platform), Some(address)) => Some(id_of(platform, address)),
                (None, None) => None,
                _ => return Err(out_of_form),
            };
            Ok(SelectionRule {
                id: text("id").ok_or(out_of_form)?.to_owned(),
                relationship: text("relationship").and_then(|word| by_word(&RELATIONSHIPS, word)).ok_or(out_of_form)?,
                scope: RuleScope::Vault,
                face: text("face").and_then(|word| by_word(&FACES, word)).ok_or(out_of_form)?,
                pinned_address,
                priority: row.get("priority").map_or(Some(0), |v| v.as_int().and_then(|n| i32::try_from(n).ok())).ok_or(out_of_form)?,
                enabled: row.get("enabled").map_or(Some(true), Value::as_bool).ok_or(out_of_form)?,
                updated_at: row.get("updated_at").map_or(Some(0), |v| v.as_int().and_then(|n| u64::try_from(n).ok())).ok_or(out_of_form)?,
            })
        })
        .collect()
}
