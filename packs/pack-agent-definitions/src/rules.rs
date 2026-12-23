//! The pure rules of a definition, with no Memory and no Gate: the bounds of its fields, and whether a save widens
//! or tightens what is stored (ported from the old `agent_def/widening.rs` and `agent_def/models.rs`).

pub mod tree;

use crate::forms::{Definition, DefinitionWithEntries};
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use std::collections::BTreeSet;

/// The ceilings in code of the bytes and entries a caller chooses (the chief's rule 5: they keep the process alive
/// and are no policy; set high above the old record's numbers, which asked past a bound and kept any length).
pub mod ceilings {
    /// Bytes of a definition's name, of one reference (a skill, a connector, a model, the voice, the persona hole,
    /// the seat, a verb of the bound, a dial's key), of a skill's least version, and of a model entry's name and of
    /// its line of guidance.
    pub const NAME_BYTES: usize = 4096;
    /// Bytes of its description.
    pub const DESCRIPTION_BYTES: usize = 65_536;
    /// Bytes of its instructions (the document).
    pub const INSTRUCTIONS_BYTES: usize = 1 << 20;
    /// Entries of one list (skills, connectors, models, the bound's verbs and places, dials).
    pub const LIST_ENTRIES: usize = 4096;
}

/// Refuses a definition whose name is empty, or a field over its ceiling in code; the refusal names the ceiling.
pub fn check_fields(fields: &Definition) -> Result<(), Refusal> {
    if fields.name.trim().is_empty() {
        return Err(Refusal::new(words::FIELD_EMPTY, "a definition's name is empty"));
    }
    let bytes = |what: &str, text: &str, ceiling: usize, named: &str| -> Result<(), Refusal> {
        if text.len() > ceiling {
            return Err(Refusal::new(words::OVER_CEILING, format!("{what} has {} bytes, over the ceiling {named} ({ceiling}) of the pack's code", text.len())));
        }
        Ok(())
    };
    let entries = |what: &str, count: usize| -> Result<(), Refusal> {
        if count > ceilings::LIST_ENTRIES {
            return Err(Refusal::new(words::OVER_CEILING, format!("{what} has {count} entries, over the ceiling LIST_ENTRIES ({}) of the pack's code", ceilings::LIST_ENTRIES)));
        }
        Ok(())
    };
    bytes("the name", &fields.name, ceilings::NAME_BYTES, "NAME_BYTES")?;
    bytes("the description", &fields.description, ceilings::DESCRIPTION_BYTES, "DESCRIPTION_BYTES")?;
    bytes("the instructions", &fields.instructions, ceilings::INSTRUCTIONS_BYTES, "INSTRUCTIONS_BYTES")?;
    for (what, count) in [
        ("the skills", fields.skills.len()),
        ("the connectors", fields.connectors.len()),
        ("the models", fields.models.len()),
        ("the bound's verbs", fields.bound.verbs.len()),
        ("the bound's places", fields.bound.places.len()),
        ("the dials", fields.dials.len()),
    ] {
        entries(what, count)?;
    }
    let references = fields.skills.iter().flat_map(|s| std::iter::once(s.name.as_str()).chain(s.min_version.as_deref()))
        .chain(fields.connectors.iter().map(String::as_str))
        .chain(fields.models.iter().map(String::as_str))
        .chain(fields.voice.as_deref())
        .chain(fields.persona_hole.as_deref())
        .chain(fields.seat.as_ref().map(Name::as_str))
        .chain(fields.bound.verbs.iter().map(Name::as_str))
        .chain(fields.dials.iter().map(|d| d.key.as_str()));
    for reference in references {
        bytes("a reference", reference, ceilings::NAME_BYTES, "NAME_BYTES")?;
    }
    Ok(())
}

/// [`check_fields`], and for models saved with labels that a wake can choose each: a name of its own in the letters
/// of a wake's tag, one line of guidance, and an id that is one word and no option. A list of ids alone is held to
/// the old fields' rules only. The refusal gives the entry's place in the list, none of its text.
pub fn check_version(fields: &DefinitionWithEntries) -> Result<(), Refusal> {
    check_fields(fields)?;
    let mut names = BTreeSet::new();
    for (at, (label, model)) in fields.labels().iter().zip(&fields.models).enumerate() {
        if label.name.len().max(label.when.len()) > ceilings::NAME_BYTES {
            let named = format!(
                "the ceiling NAME_BYTES ({}) of the pack's code",
                ceilings::NAME_BYTES
            );
            let why = format!("the name or the guidance of model_entries[{at}] is over {named}");
            return Err(Refusal::new(words::OVER_CEILING, why));
        }
        let what = if !is_entry_name(&label.name) {
            "name is not a letter or a digit followed by letters, digits, `.`, `_` or `-`"
        } else if !names.insert(&label.name) {
            "name is taken by an entry before it"
        } else if label.when.trim().is_empty() || !is_one_line(&label.when) {
            "when is not one line of text"
        } else if model.is_empty() || model.starts_with('-') || !is_one_word(model) {
            "model is not one model id"
        } else {
            continue;
        };
        let why = format!("model_entries[{at}]: {what}");
        return Err(Refusal::new(words::INPUT_UNREADABLE, why));
    }
    Ok(())
}

fn is_entry_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn is_one_line(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

fn is_one_word(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || c.is_whitespace())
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
