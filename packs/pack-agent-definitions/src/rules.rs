//! The pure rules of a definition, with no Memory and no Gate: the bounds of its fields, and whether a save widens
//! or tightens what is stored (ported from the old `agent_def/widening.rs` and `agent_def/models.rs`).

use crate::declaration::BOUNDS;
use crate::forms::Definition;
use crate::{keys, words};
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::{Name, Refusal};
use std::collections::BTreeSet;

/// The bound in force for `key`: the Setting's value at the act, else today's default.
pub fn bound_in_force(settings: &SettingsInForce, key: &Name) -> usize {
    let default = BOUNDS.iter().find(|(k, _)| k == key).map_or(0, |(_, v)| *v);
    let value = settings.get(key).and_then(|v| v.as_int()).unwrap_or(default);
    usize::try_from(value).unwrap_or(0)
}

/// Refuses a definition whose name is empty, a field over its byte bound, or a list over its count. The refusal
/// names the key that would let it through. (The old record asked past a bound and kept any length; the lead's
/// ruling of this build refuses.)
pub fn check_fields(fields: &Definition, settings: &SettingsInForce) -> Result<(), Refusal> {
    if fields.name.trim().is_empty() {
        return Err(Refusal::new(words::FIELD_EMPTY, "a definition's name is empty"));
    }
    let bytes = |what: &str, text: &str, key: Name| -> Result<(), Refusal> {
        let bound = bound_in_force(settings, &key);
        if text.len() > bound {
            return Err(Refusal::new(words::OVER_BOUND, format!("{what} has {} bytes, over the {bound} of the Setting {key}", text.len())));
        }
        Ok(())
    };
    let entries = |what: &str, count: usize| -> Result<(), Refusal> {
        let bound = bound_in_force(settings, &keys::LIST_MAX_ENTRIES);
        if count > bound {
            return Err(Refusal::new(words::OVER_BOUND, format!("{what} has {count} entries, over the {bound} of the Setting {}", keys::LIST_MAX_ENTRIES)));
        }
        Ok(())
    };
    bytes("the name", &fields.name, keys::NAME_MAX_BYTES)?;
    bytes("the description", &fields.description, keys::DESCRIPTION_MAX_BYTES)?;
    bytes("the instructions", &fields.instructions, keys::INSTRUCTIONS_MAX_BYTES)?;
    entries("the skills", fields.skills.len())?;
    entries("the connectors", fields.connectors.len())?;
    entries("the models", fields.models.len())?;
    entries("the bound's verbs", fields.bound.verbs.len())?;
    entries("the bound's places", fields.bound.places.len())?;
    entries("the dials", fields.dials.len())?;
    for skill in &fields.skills {
        bytes("a skill's name", &skill.name, keys::REFERENCE_MAX_BYTES)?;
        if let Some(v) = &skill.min_version {
            bytes("a skill's least version", v, keys::VERSION_MAX_BYTES)?;
        }
    }
    for model in &fields.models {
        bytes("a model's name", model, keys::MODEL_MAX_BYTES)?;
    }
    let references = fields.connectors.iter().map(String::as_str)
        .chain(fields.voice.as_deref())
        .chain(fields.persona_hole.as_deref())
        .chain(fields.seat.as_ref().map(Name::as_str))
        .chain(fields.bound.verbs.iter().map(Name::as_str))
        .chain(fields.dials.iter().map(|d| d.key.as_str()));
    for reference in references {
        bytes("a reference", reference, keys::REFERENCE_MAX_BYTES)?;
    }
    Ok(())
}

/// What a save changes against the version before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Change {
    /// The bound grew: a verb or a place it did not name, or its writes land where they waited.
    pub bound_widened: bool,
    /// The bound shrank: a verb or a place it named is gone, or its writes now wait.
    pub tightened: bool,
    /// The model list left what the version before names (FIX 4472, FIX 9558 of the old code).
    pub models_widened: bool,
}

impl Change {
    pub fn widened(&self) -> bool {
        self.bound_widened || self.models_widened
    }
}

/// Compares two versions. A first version (`prior` none) is a creation: it widens nothing.
pub fn compare(prior: Option<&Definition>, next: &Definition) -> Change {
    let Some(prior) = prior else { return Change::default() };
    let (old_verbs, new_verbs): (BTreeSet<_>, BTreeSet<_>) = (prior.bound.verbs.iter().collect(), next.bound.verbs.iter().collect());
    let (old_places, new_places): (BTreeSet<_>, BTreeSet<_>) = (prior.bound.places.iter().collect(), next.bound.places.iter().collect());
    // No places named is the place an agent is made at: naming places where none were named widens, and clearing
    // the named places tightens to the place it is made at.
    let places_widened = if old_places.is_empty() { !new_places.is_empty() } else { !new_places.is_subset(&old_places) && !new_places.is_empty() };
    let places_tightened = !old_places.is_empty() && (new_places.is_empty() || !old_places.is_subset(&new_places));
    Change {
        bound_widened: !new_verbs.is_subset(&old_verbs) || places_widened || (prior.bound.propose_only && !next.bound.propose_only),
        tightened: !old_verbs.is_subset(&new_verbs) || places_tightened || (!prior.bound.propose_only && next.bound.propose_only),
        models_widened: !models_within(prior, next),
    }
}

/// Whether `next`'s model choices stay within those `prior` holds (old FIX 9558): the list the same, or a list that
/// is not empty and names only models `prior` names. A cleared list falls back to the house's routing: outside.
pub fn models_within(prior: &Definition, next: &Definition) -> bool {
    next.models == prior.models || (!next.models.is_empty() && next.models.iter().all(|m| prior.models.contains(m)))
}
