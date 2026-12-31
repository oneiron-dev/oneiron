//! Person display names, aliases (including former spellings), and name lookup by distinct id.
//!
//! A person has one identity (`PersonId`) and one current shown name (`EntityBody::label`).
//! Distinct aliases — both former spellings kept by `people.rename` and aliases added by hand —
//! live directly on that same `people.person` entity as string fields `alias.0`, `alias.1`, ...
//! with no copies outside the entity's lifetime and no duplication of the current spelling.

use crate::{PeoplePart, PersonId, words};
use core_base::register::{Name, Refusal};
use core_rows::memory::{EntityBody, read_entity};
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

/// Reads distinct former spellings in their numeric `alias.<n>` slot order, excluding empty
/// values and the current `body.label`.
fn ordered_aliases_of(body: &EntityBody) -> Vec<String> {
    let mut indexed: Vec<(usize, &str)> = body
        .fields
        .iter()
        .filter_map(|(k, v)| parse_alias_index(k).map(|i| (i, v.as_str())))
        .collect();
    indexed.sort_by_key(|(i, _)| *i);
    let mut out = Vec::with_capacity(indexed.len());
    for (_, value) in indexed {
        if value.is_empty() || value == body.label || out.iter().any(|seen| seen == value) {
            continue;
        }
        out.push(value.to_string());
    }
    out
}

/// Reads distinct former spellings from a `people.person` entity body, ordered by exact string
/// and never duplicating the current `body.label`.
pub fn aliases_of(body: &EntityBody) -> Vec<String> {
    let set: BTreeSet<String> = body
        .fields
        .iter()
        .filter(|(k, v)| parse_alias_index(k).is_some() && !v.is_empty() && *v != &body.label)
        .map(|(_, v)| v.clone())
        .collect();
    set.into_iter().collect()
}

/// Reads distinct former spellings of a person's stored entity row, ordered by exact string.
pub fn read_aliases(view: &dyn View, person: &PersonId) -> Vec<String> {
    let Some((_, body)) = read_entity(view, &super::entity_of(person)) else {
        return Vec::new();
    };
    if super::PersonRow::from_body(*person, &body).is_none() {
        return Vec::new();
    }
    aliases_of(&body)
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
    let alias_keys: Vec<String> = body
        .fields
        .keys()
        .filter(|k| parse_alias_index(k).is_some())
        .cloned()
        .collect();
    for key in alias_keys {
        body.fields.remove(&key);
    }
    let previous = std::mem::replace(&mut body.label, label.to_string());
    aliases.retain(|existing| existing != label);
    if !previous.is_empty()
        && previous != label
        && !aliases.iter().any(|existing| existing == &previous)
    {
        aliases.push(previous);
    }
    for (idx, alias) in aliases.into_iter().enumerate() {
        body.fields.insert(format!("{ALIAS_PREFIX}{idx}"), alias);
    }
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
    if add.iter().any(|alias| remove.iter().any(|r| r == alias)) {
        return Err(Refusal::new(
            words::BAD_PAYLOAD,
            "an alias cannot be both added and removed in one call",
        ));
    }
    let mut aliases = ordered_aliases_of(body);
    let alias_keys: Vec<String> = body
        .fields
        .keys()
        .filter(|k| parse_alias_index(k).is_some())
        .cloned()
        .collect();
    for key in alias_keys {
        body.fields.remove(&key);
    }
    aliases.retain(|existing| !remove.iter().any(|r| r == existing));
    for alias in add {
        if alias != &body.label && !aliases.iter().any(|existing| existing == alias) {
            aliases.push(alias.clone());
        }
    }
    for (idx, alias) in aliases.into_iter().enumerate() {
        body.fields.insert(format!("{ALIAS_PREFIX}{idx}"), alias);
    }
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
    match ids.len() {
        0 => NameMatch::None,
        1 => NameMatch::One(ids.into_iter().next().expect("checked len == 1")),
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
    let mut ids = BTreeSet::new();
    for (person, label) in labels {
        if label == name {
            ids.insert(*person);
        }
    }
    for (person, alias) in aliases {
        if alias == name {
            ids.insert(*person);
        }
    }
    match_from_ids(ids)
}

/// Finds `name` among the in-vault roster's current labels and former aliases by distinct id.
pub fn find_in_view(view: &dyn View, part: &PeoplePart, name: &str) -> NameMatch {
    let mut ids = BTreeSet::new();
    for person in part.everyone_in() {
        let Some((row, aliases)) = super::read_person_with_aliases(view, &person) else {
            continue;
        };
        if row.label == name || aliases.iter().any(|alias| alias == name) {
            ids.insert(person);
        }
    }
    match_from_ids(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::PutOutHow;
    use crate::person::{
        KIND_PERSON, PersonRow, first_person, let_back_in, part_from_rows, person_draft,
        person_draft_bound, put_out, read_person, set_face,
    };
    use crate::{PersonKind, Standing};
    use core_base::fingerprint::Id;
    use core_rows::memory::entity_draft;
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{Change, Stamp};
    use core_secret::Keystore;
    use core_store::Store;

    fn place() -> Place {
        Place::whole_world(Id::of(
            core_base::fingerprint::Purpose::new("test.world"),
            &[b"world"],
        ))
    }

    fn person_id(tag: &str) -> PersonId {
        PersonId::of(&[tag.as_bytes()])
    }

    fn stamp(ms: u64) -> Stamp {
        Stamp {
            who: Id::of(core_base::fingerprint::Purpose::new("test.who"), &[b"who"]),
            when: Moment(ms),
            basis: Id::of(
                core_base::fingerprint::Purpose::new("test.basis"),
                &[b"basis"],
            ),
            machine: Id::of(
                core_base::fingerprint::Purpose::new("test.machine"),
                &[b"machine"],
            ),
        }
    }

    fn apply(handle: &mut core_store::WriteHandle, batch: Batch, ms: u64) {
        handle
            .apply(Change::from_batch(batch, &stamp(ms)))
            .expect("batch applies");
    }

    #[test]
    fn rename_face_and_standing_rewrites_preserve_all_unrelated_fields_and_bindings() {
        let (store, mut handle) = Store::open_in_memory();
        let owner = person_id("owner");
        let agent = person_id("agent");
        apply(
            &mut handle,
            first_person(owner, PersonKind::Human, "Orla", place()),
            1,
        );

        let mut ks = Keystore::in_memory();
        let kh = ks.generate();
        let pk = ks.public(&kh).unwrap();
        let row = PersonRow {
            person: agent,
            kind: PersonKind::Agent,
            standing: Standing::In,
            label: "Pip".into(),
            first: false,
            face: Some(9),
        };
        let bound = crate::invitee::RowBinding::Key(pk);
        apply(
            &mut handle,
            Batch::new().put(person_draft_bound(&row, &bound, place())),
            2,
        );

        let part = part_from_rows(&store.snapshot());
        assert_eq!(part.person_of_key(&pk), Some(agent));

        apply(
            &mut handle,
            rename(&store.snapshot(), &part, agent, "Scout", place()).unwrap(),
            3,
        );
        let snap = store.snapshot();
        assert_eq!(read_person(&snap, &agent).unwrap().face, Some(9));
        assert_eq!(part_from_rows(&snap).person_of_key(&pk), Some(agent));
        assert_eq!(read_aliases(&snap, &agent), vec!["Pip".to_string()]);

        // Face change preserves aliases and key binding.
        let part = part_from_rows(&snap);
        apply(
            &mut handle,
            set_face(&snap, &part, agent, Some(12), place()).unwrap(),
            4,
        );
        let snap = store.snapshot();
        assert_eq!(read_person(&snap, &agent).unwrap().face, Some(12));
        assert_eq!(read_aliases(&snap, &agent), vec!["Pip".to_string()]);
        assert_eq!(part_from_rows(&snap).person_of_key(&pk), Some(agent));

        // Put out and let back in preserve label, face, aliases, and unrooted key binding.
        let part = part_from_rows(&snap);
        let out = put_out(&snap, &part, agent, PutOutHow::Remove, place(), false).unwrap();
        apply(&mut handle, out.batch, 5);
        let snap = store.snapshot();
        let part_out = part_from_rows(&snap);
        assert!(!part_out.is_in(&agent));
        assert_eq!(
            rename(&snap, &part_out, agent, "WhileOut", place())
                .unwrap_err()
                .word,
            words::PERSON_NOT_IN
        );

        let back = let_back_in(&snap, &part_out, agent, place(), false).unwrap();
        apply(&mut handle, back.batch, 6);
        let snap = store.snapshot();
        let restored = read_person(&snap, &agent).unwrap();
        assert_eq!(restored.label, "Scout");
        assert_eq!(restored.face, Some(12));
        assert_eq!(read_aliases(&snap, &agent), vec!["Pip".to_string()]);
        assert_eq!(part_from_rows(&snap).person_of_key(&pk), Some(agent));
    }

    #[test]
    fn find_name_resolves_unique_and_keeps_ambiguous_candidates_without_forced_choice() {
        let (store, mut handle) = Store::open_in_memory();
        let a = person_id("a");
        let b = person_id("b");
        apply(
            &mut handle,
            first_person(a, PersonKind::Agent, "Shared", place()),
            1,
        );
        let b_row = PersonRow {
            person: b,
            kind: PersonKind::Agent,
            standing: Standing::In,
            label: "Bravo".into(),
            first: false,
            face: None,
        };
        apply(
            &mut handle,
            Batch::new().put(person_draft(&b_row, place())),
            2,
        );

        let part = part_from_rows(&store.snapshot());
        apply(
            &mut handle,
            rename(&store.snapshot(), &part, a, "Alpha", place()).unwrap(),
            3,
        );
        let snap = store.snapshot();
        assert_eq!(find_in_view(&snap, &part, "Alpha"), NameMatch::One(a));
        assert_eq!(find_in_view(&snap, &part, "Shared"), NameMatch::One(a));
        assert_eq!(find_in_view(&snap, &part, "Missing"), NameMatch::None);

        // B takes A's former name: lookup across labels and aliases returns both candidates.
        apply(
            &mut handle,
            rename(&snap, &part, b, "Shared", place()).unwrap(),
            4,
        );
        let snap = store.snapshot();
        let mut both = vec![a, b];
        both.sort();
        assert_eq!(
            find_in_view(&snap, &part, "Shared"),
            NameMatch::Many(both.clone())
        );
        assert_eq!(find_in_view(&snap, &part, "Bravo"), NameMatch::One(b));

        // Duplicate entries for the same id still resolve to that single distinct id.
        assert_eq!(
            find_in_pairs("Alpha", &[(a, "Alpha".into())], &[(a, "Alpha".into())],),
            NameMatch::One(a)
        );
        assert_eq!(
            find_in_pairs("Shared", &[(b, "Shared".into())], &[(a, "Shared".into())],),
            NameMatch::Many(both)
        );
    }

    #[test]
    fn no_alias_limit_and_numeric_slot_order_past_ten() {
        let (store, mut handle) = Store::open_in_memory();
        let p = person_id("many");
        let mut body = EntityBody::new(KIND_PERSON, "name-0")
            .with("kind", "agent")
            .with("standing", "in")
            .with("custom_unrelated", "kept");
        apply(
            &mut handle,
            Batch::new().put(entity_draft(super::super::entity_of(&p), place(), &body)),
            1,
        );
        let part = part_from_rows(&store.snapshot());
        for i in 1..=12 {
            let next = format!("name-{i}");
            apply(
                &mut handle,
                rename(&store.snapshot(), &part, p, &next, place()).unwrap(),
                1 + i as u64,
            );
        }
        let snap = store.snapshot();
        let (_, stored) = read_entity(&snap, &super::super::entity_of(&p)).unwrap();
        assert_eq!(stored.label, "name-12");
        assert_eq!(
            stored.fields.get("custom_unrelated").map(String::as_str),
            Some("kept")
        );
        assert_eq!(
            stored.fields.get("alias.10").map(String::as_str),
            Some("name-10")
        );
        assert_eq!(
            stored.fields.get("alias.11").map(String::as_str),
            Some("name-11")
        );
        assert_eq!(read_aliases(&snap, &p).len(), 12);
        // Also check direct apply_rename normalization preserves unrelated fields.
        body.fields.insert("alias.0".into(), "name-0".into());
        apply_rename(&mut body, "name-1").unwrap();
        assert_eq!(
            body.fields.get("custom_unrelated").map(String::as_str),
            Some("kept")
        );
        assert_eq!(
            body.fields.get("alias.0").map(String::as_str),
            Some("name-0")
        );
    }

    #[test]
    fn edit_aliases_adds_removes_keeps_shown_name_and_joins_rename_list() {
        let (store, mut handle) = Store::open_in_memory();
        let p = person_id("ariadne");
        let mut ks = Keystore::in_memory();
        let kh = ks.generate();
        let pk = ks.public(&kh).unwrap();
        let row = PersonRow {
            person: p,
            kind: PersonKind::Human,
            standing: Standing::In,
            label: "Ariadne".into(),
            first: false,
            face: Some(7),
        };
        let bound = crate::invitee::RowBinding::Key(pk);
        apply(
            &mut handle,
            Batch::new().put(person_draft_bound(&row, &bound, place())),
            1,
        );
        let part = part_from_rows(&store.snapshot());

        // Add aliases without changing shown name, face, or unrooted key binding.
        apply(
            &mut handle,
            edit_aliases(
                &store.snapshot(),
                &part,
                p,
                &["Ari".into(), "Ariadne".into(), "Ari".into()],
                &[],
                place(),
            )
            .unwrap(),
            2,
        );
        let snap = store.snapshot();
        let after_add = read_person(&snap, &p).unwrap();
        assert_eq!(after_add.label, "Ariadne");
        assert_eq!(after_add.face, Some(7));
        assert_eq!(part_from_rows(&snap).person_of_key(&pk), Some(p));
        assert_eq!(read_aliases(&snap, &p), vec!["Ari".to_string()]);

        // Rename moves old shown name into the same list while keeping hand-set aliases.
        apply(
            &mut handle,
            rename(&snap, &part, p, "Ariadne II", place()).unwrap(),
            3,
        );
        let snap = store.snapshot();
        assert_eq!(read_person(&snap, &p).unwrap().label, "Ariadne II");
        assert_eq!(
            read_aliases(&snap, &p),
            vec!["Ari".to_string(), "Ariadne".to_string()]
        );

        // Remove both a former spelling and a hand-set alias; removing absent alias keeps others.
        apply(
            &mut handle,
            edit_aliases(
                &snap,
                &part,
                p,
                &["Naxos".into()],
                &["Ariadne".into(), "Absent".into()],
                place(),
            )
            .unwrap(),
            4,
        );
        let snap = store.snapshot();
        assert_eq!(read_person(&snap, &p).unwrap().label, "Ariadne II");
        assert_eq!(
            read_aliases(&snap, &p),
            vec!["Ari".to_string(), "Naxos".to_string()]
        );

        // No ceiling past ten aliases; dense numeric slots kept.
        let many: Vec<String> = (0..12).map(|i| format!("nick-{i}")).collect();
        apply(
            &mut handle,
            edit_aliases(&snap, &part, p, &many, &[], place()).unwrap(),
            5,
        );
        let snap = store.snapshot();
        let (_, stored) = read_entity(&snap, &super::super::entity_of(&p)).unwrap();
        assert_eq!(
            stored.fields.get("alias.10").map(String::as_str),
            Some("nick-8")
        );
        assert_eq!(read_aliases(&snap, &p).len(), 14);

        // Blank alias and contradictory add+remove are refused; put-out person is refused.
        assert_eq!(
            edit_aliases(&snap, &part, p, &["   ".into()], &[], place())
                .unwrap_err()
                .word,
            words::BAD_PAYLOAD
        );
        assert_eq!(
            edit_aliases(&snap, &part, p, &["Ari".into()], &["Ari".into()], place())
                .unwrap_err()
                .word,
            words::BAD_PAYLOAD
        );
        let empty_part = PeoplePart::default();
        assert_eq!(
            edit_aliases(&snap, &empty_part, p, &["Other".into()], &[], place())
                .unwrap_err()
                .word,
            words::PERSON_NOT_IN
        );

        // An unreadable entity row yields no aliases.
        let corrupt = person_id("corrupt");
        let bad = core_rows::store::Draft {
            key: super::super::row_key(&corrupt),
            kind: KIND_PERSON,
            place: place(),
            body: b"not-an-entity".to_vec(),
            readers: None,
        };
        apply(&mut handle, Batch::new().put(bad), 6);
        assert!(read_aliases(&store.snapshot(), &corrupt).is_empty());
    }
}
