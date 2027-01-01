//! Person display names, aliases (including former spellings), and name lookup by distinct id.
//!
//! A person has one identity (`PersonId`) and one current shown name (`EntityBody::label`).
//! Distinct aliases — both former spellings kept by `people.rename` and aliases added by hand —
//! live directly on that same `people.person` entity as string fields `alias.0`, `alias.1`, ...
//! with no copies outside the entity's lifetime and no duplication of the current spelling.

use crate::{PeoplePart, PersonId, words};
use core_base::register::{Name, Refusal};
use core_rows::memory::EntityBody;
use core_rows::scope::Place;
use core_rows::store::{Batch, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Change a person's shown name while keeping their aliases and former spellings on the same entity.
pub const RENAME: Name = Name::new("people.rename");

/// Add and/or remove aliases of a person without changing their shown name.
pub const EDIT_ALIASES: Name = Name::new("people.edit_aliases");

/// The Grant power to change ANOTHER person's names, aliases and face (`people.rename`, `people.edit_aliases`,
/// `people.set_own_face` with another person named). Every Owner holds it through the Owner Grant; an Owner gives it to
/// a person or an agent with `grant.give`. No role holds it by default, so the self-service powers of the three verbs
/// (everyone renames themself) never stand for it.
pub const RENAME_OTHERS: Name = Name::new("people.rename_others");

const ALIAS_PREFIX: &str = "alias.";

/// Input of `people.rename`: postcard order `PersonId` then `String`; JSON `{person, label}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameArgs {
    pub person: PersonId,
    pub label: String,
}

/// Input of `people.edit_aliases`: postcard order `PersonId`, `Vec<String>` (`add`),
/// `Vec<String>` (`remove`); JSON `{"person": "<PersonId>", "add": [...], "remove": [...]}`
/// (`add` and `remove` default to `[]` when omitted in JSON).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditAliasesArgs {
    pub person: PersonId,
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

/// Outcome of finding a name across current labels and former aliases by distinct `PersonId`.
///
/// One distinct matching id resolves; two or more matching ids remain candidates rather than
/// forcing an arbitrary choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameMatch {
    None,
    One(PersonId),
    Many(Vec<PersonId>),
}

impl NameMatch {
    /// The uniquely resolved person, or `None` when absent or ambiguous.
    pub fn resolved(&self) -> Option<PersonId> {
        match self {
            NameMatch::One(id) => Some(*id),
            NameMatch::None | NameMatch::Many(_) => None,
        }
    }

    /// Candidate ids when multiple distinct persons match.
    pub fn candidates(&self) -> &[PersonId] {
        match self {
            NameMatch::Many(ids) => ids,
            NameMatch::None | NameMatch::One(_) => &[],
        }
    }
}

/// Parses a canonical alias field key (`"alias.0"`, `"alias.1"`, ...).
fn parse_alias_index(key: &str) -> Option<usize> {
    let rest = key.strip_prefix(ALIAS_PREFIX)?;
    let idx: usize = rest.parse().ok()?;
    (idx.to_string() == rest).then_some(idx)
}

fn alias_slots(body: &EntityBody) -> impl Iterator<Item = (usize, &str)> {
    body.fields.iter().filter_map(|(key, value)| {
        let index = parse_alias_index(key)?;
        (!value.is_empty() && *value != body.label).then_some((index, value.as_str()))
    })
}

// Edits preserve slot order, including alias.9 before alias.10.
fn ordered_aliases_of(body: &EntityBody) -> Vec<String> {
    let mut indexed: Vec<_> = alias_slots(body).collect();
    indexed.sort_unstable_by_key(|(index, _)| *index);
    let mut seen = BTreeSet::new();
    indexed
        .into_iter()
        .filter(|&(_, value)| seen.insert(value))
        .map(|(_, value)| value.to_owned())
        .collect()
}

fn write_aliases(body: &mut EntityBody, aliases: Vec<String>) {
    body.fields.retain(|key, _| parse_alias_index(key).is_none());
    for (index, alias) in aliases.into_iter().enumerate() {
        body.fields.insert(format!("{ALIAS_PREFIX}{index}"), alias);
    }
}

/// Reads distinct former spellings in lexical order, excluding the current label.
pub fn aliases_of(body: &EntityBody) -> Vec<String> {
    let aliases: BTreeSet<_> = alias_slots(body).map(|(_, value)| value).collect();
    aliases.into_iter().map(str::to_owned).collect()
}

/// Reads distinct former spellings of a person's stored entity row, ordered by exact string.
pub fn read_aliases(view: &dyn View, person: &PersonId) -> Vec<String> {
    super::read_person_with_aliases(view, person)
        .map(|(_, aliases)| aliases)
        .unwrap_or_default()
}

/// Mutates a `people.person` entity body in place to set `label` as its current shown name
/// and keep all distinct former spellings in dense `alias.0`, `alias.1`, ... fields without
/// duplicating the current spelling or disturbing unrelated fields.
pub fn apply_rename(body: &mut EntityBody, label: &str) -> Result<(), Refusal> {
    if label.trim().is_empty() {
        return Err(Refusal::new(
            words::BAD_PAYLOAD,
            "a person's shown name cannot be blank",
        ));
    }
    let mut aliases = ordered_aliases_of(body);
    let previous = std::mem::replace(&mut body.label, label.to_owned());
    aliases.retain(|alias| alias != label);
    if !previous.is_empty() && previous != label {
        aliases.push(previous);
    }
    write_aliases(body, aliases);
    Ok(())
}

/// Changes a person's shown name in place over the entity row's stored revision and place.
/// Keeps all unrelated fields (including face and unrooted key/account bindings) and records
/// distinct former spellings as `alias.0`, `alias.1`, ... on that same entity.
pub fn rename(
    view: &dyn View,
    part: &PeoplePart,
    person: PersonId,
    label: &str,
    _place: Place,
) -> Result<Batch, Refusal> {
    if !part.is_in(&person) {
        return Err(Refusal::new(
            words::PERSON_NOT_IN,
            "only a person who is in may be renamed",
        ));
    }
    super::update_person_body(view, person, |body| apply_rename(body, label))
}

/// Mutates a `people.person` entity body in place to add and/or remove aliases in the dense
/// `alias.0`, `alias.1`, ... list without changing `body.label` or disturbing unrelated fields.
pub fn apply_edit_aliases(
    body: &mut EntityBody,
    add: &[String],
    remove: &[String],
) -> Result<(), Refusal> {
    if add.iter().any(|alias| alias.trim().is_empty()) {
        return Err(Refusal::new(
            words::BAD_PAYLOAD,
            "a person's alias cannot be blank",
        ));
    }
    let removed: BTreeSet<_> = remove.iter().collect();
    if add.iter().any(|alias| removed.contains(alias)) {
        return Err(Refusal::new(
            words::BAD_PAYLOAD,
            "an alias cannot be both added and removed in one call",
        ));
    }
    let mut aliases = ordered_aliases_of(body);
    aliases.retain(|alias| !removed.contains(alias));
    let mut known: BTreeSet<_> = aliases.iter().collect();
    let additions: Vec<_> = add
        .iter()
        .filter(|&alias| alias != &body.label && known.insert(alias))
        .cloned()
        .collect();
    aliases.extend(additions);
    write_aliases(body, aliases);
    Ok(())
}

/// Adds and/or removes aliases on a person's stored entity row in place over its read revision
/// and stored place without changing their shown name, unrelated fields, or unrooted bindings.
pub fn edit_aliases(
    view: &dyn View,
    part: &PeoplePart,
    person: PersonId,
    add: &[String],
    remove: &[String],
    _place: Place,
) -> Result<Batch, Refusal> {
    if !part.is_in(&person) {
        return Err(Refusal::new(
            words::PERSON_NOT_IN,
            "only a person who is in may change aliases",
        ));
    }
    super::update_person_body(view, person, |body| apply_edit_aliases(body, add, remove))
}

fn match_from_ids(ids: BTreeSet<PersonId>) -> NameMatch {
    match (ids.first(), ids.len()) {
        (None, _) => NameMatch::None,
        (Some(id), 1) => NameMatch::One(*id),
        _ => NameMatch::Many(ids.into_iter().collect()),
    }
}

/// Finds `name` across current `(PersonId, label)` pairs and former `(PersonId, alias)` pairs
/// by distinct `PersonId`.
pub fn find_in_pairs(
    name: &str,
    labels: &[(PersonId, String)],
    aliases: &[(PersonId, String)],
) -> NameMatch {
    let ids = labels
        .iter()
        .chain(aliases)
        .filter_map(|(person, spelling)| (spelling == name).then_some(*person))
        .collect();
    match_from_ids(ids)
}

/// Finds `name` among the in-vault roster's current labels and former aliases by distinct id.
pub fn find_in_view(view: &dyn View, part: &PeoplePart, name: &str) -> NameMatch {
    let mut ids = BTreeSet::new();
    for person in part.everyone_in() {
        let Some(stored) = super::StoredPerson::read(view, person) else {
            continue;
        };
        if stored.body.label == name || alias_slots(&stored.body).any(|(_, alias)| alias == name) {
            ids.insert(person);
        }
    }
    match_from_ids(ids)
}
