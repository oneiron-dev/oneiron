//! The pure rules of a facet: what its fields may hold beside its definition, how its state moves, and what a run of it
//! is given of the definition and the facet together. A facet only narrows: a name its definition has not is refused
//! when it is saved, and gives nothing when the definition loses it later.

use crate::forms::{
    Bound, Definition, FacetRecord, FacetSaveArgs, FacetStamp, FacetState, FacetTombstone, SkillRef,
};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
pub use core_pack_api::carry::facet_policy::{FACET_SLUG_MAX, facet_key, is_facet_slug};
use core_pack_api::carry::facet_policy::{FacetGrantCeiling, canonical_places};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use std::collections::BTreeSet;

/// The ceilings in code of a facet's own fields.
pub mod ceilings {
    /// Bytes of its display name.
    pub const DISPLAY_NAME_BYTES: usize = 256;
    /// Bytes of its role prompt.
    pub const ROLE_PROMPT_BYTES: usize = 65_536;
    /// Bytes of one reference: a preset picture, a badge, a skill, a model.
    pub const REFERENCE_BYTES: usize = 4096;
    /// Entries of one list of its ceiling or its filter.
    pub const LIST_ENTRIES: usize = 4096;
}

/// The key of a facet's row: the person's stored id first, so one scan reads a person's facets.
pub fn facet_row_key(person: &Id, facet: &Id) -> RowKey {
    RowKey::new(
        kinds::FACET,
        [person.to_stored(), facet.to_stored()].concat(),
    )
}

/// The key of a facet's tombstone.
pub fn tombstone_row_key(person: &Id, facet: &Id) -> RowKey {
    RowKey::new(kinds::FACET_TOMBSTONE, facet_row_key(person, facet).key)
}

fn invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::INVALID_FACET, why)
}

/// Refuses an id that is no slug.
pub fn check_slug(facet_id: &str) -> Result<(), Refusal> {
    if is_facet_slug(facet_id) {
        return Ok(());
    }
    Err(invalid(format!(
        "facet_id is 1 to {FACET_SLUG_MAX} small letters, digits, `_` or `-`, the first a letter or a digit"
    )))
}

fn over(what: &str, has: usize, most: usize) -> Result<(), Refusal> {
    if has <= most {
        return Ok(());
    }
    let why = format!("{what} has {has}, over the ceiling {most} of the pack's code");
    Err(Refusal::new(words::OVER_CEILING, why))
}

/// Refuses a facet whose fields are over a ceiling in code, or name what its definition has not.
pub fn check_facet(args: &FacetSaveArgs, of: &Definition) -> Result<(), Refusal> {
    check_slug(&args.facet_id)?;
    if args.display_name.trim().is_empty() {
        return Err(Refusal::new(
            words::FIELD_EMPTY,
            "a facet's display_name is empty",
        ));
    }
    over(
        "the bytes of display_name",
        args.display_name.len(),
        ceilings::DISPLAY_NAME_BYTES,
    )?;
    over(
        "the bytes of role_prompt",
        args.role_prompt.len(),
        ceilings::ROLE_PROMPT_BYTES,
    )?;
    let ceiling = &args.grant_ceiling;
    let count = |set: &Option<BTreeSet<String>>| set.as_ref().map_or(0, BTreeSet::len);
    for (what, entries) in [
        ("skill_filter", count(&args.skill_filter)),
        ("allowed_skills", count(&ceiling.allowed_skills)),
        ("allowed_models", count(&ceiling.allowed_models)),
        (
            "allowed_verbs",
            ceiling.allowed_verbs.as_ref().map_or(0, BTreeSet::len),
        ),
        (
            "allowed_places",
            ceiling.allowed_places.as_ref().map_or(0, Vec::len),
        ),
        ("line_maxima", ceiling.line_maxima.len()),
    ] {
        over(
            &format!("the entries of {what}"),
            entries,
            ceilings::LIST_ENTRIES,
        )?;
    }
    let sets = [
        &args.skill_filter,
        &ceiling.allowed_skills,
        &ceiling.allowed_models,
    ];
    let references = sets.into_iter().flatten().flatten().map(String::as_str);
    let references = references
        .chain(args.avatar.preset.as_deref())
        .chain(args.avatar.badge_hint.as_deref())
        .chain(args.model_slot.as_deref());
    for reference in references {
        over(
            "the bytes of a reference",
            reference.len(),
            ceilings::REFERENCE_BYTES,
        )?;
    }

    let skills: BTreeSet<&str> = of.skills.iter().map(|skill| skill.name.as_str()).collect();
    for (field, set) in [
        ("skill_filter", &args.skill_filter),
        ("allowed_skills", &ceiling.allowed_skills),
    ] {
        if let Some(other) = set
            .iter()
            .flatten()
            .find(|name| !skills.contains(name.as_str()))
        {
            return Err(invalid(format!(
                "{field} names a skill the definition has not: {other}"
            )));
        }
    }
    if !of.models.is_empty()
        && let Some(other) = ceiling
            .allowed_models
            .iter()
            .flatten()
            .find(|name| !of.models.contains(name))
    {
        return Err(invalid(format!(
            "allowed_models names a model the definition has not: {other}"
        )));
    }
    if let Some(slot) = &args.model_slot
        && effective_models(of, ceiling).is_some_and(|models| !models.contains(slot))
    {
        return Err(invalid(format!(
            "model_slot names a model the facet may not use: {slot}"
        )));
    }
    if !of.bound.places.is_empty() {
        let outside = |place: &&_| {
            !core_pack_api::rows::scope::Place::is_inside_one_of(place, &of.bound.places)
        };
        if ceiling
            .allowed_places
            .iter()
            .flatten()
            .any(|place| outside(&place))
        {
            return Err(invalid(
                "allowed_places names a place outside those of the definition's bound",
            ));
        }
    }
    Ok(())
}

/// The record a save makes: a new one, or `standing` with the fields said and its next revision. A save does not change
/// the state.
pub fn saved(args: FacetSaveArgs, standing: Option<&FacetRecord>, at: Moment) -> FacetRecord {
    FacetRecord {
        facet_key: facet_key(args.core_person, &args.facet_id),
        facet_id: args.facet_id,
        agent_definition: args.agent_definition,
        core_person: args.core_person,
        display_name: args.display_name,
        avatar: args.avatar,
        role_prompt: args.role_prompt,
        skill_filter: args.skill_filter,
        grant_ceiling: args.grant_ceiling.canonical(),
        model_slot: args.model_slot,
        seat: args.seat,
        memory_sharing: args.memory_sharing,
        state: standing.map_or(FacetState::Active, |facet| facet.state),
        revision: standing.map_or(1, |facet| facet.revision + 1),
        created_at: standing.map_or(at, |facet| facet.created_at),
        updated_at: at,
    }
}

/// True when a facet may go from one state to the other. A deleted facet is only ever erased, and an erased one is
/// nothing any more.
pub fn may_become(from: FacetState, to: FacetState) -> bool {
    use FacetState::*;
    match from {
        Active | Disabled => true,
        Deleted => matches!(to, Deleted | Erased),
        Erased => to == Erased,
    }
}

/// What is left of a facet in `state`. Of an erased one no word is kept but its id.
pub fn tombstone_of(facet: &FacetRecord, state: FacetState, at: Moment) -> FacetTombstone {
    let erased = state == FacetState::Erased;
    FacetTombstone {
        person: facet.core_person,
        facet_id: facet.facet_id.clone(),
        facet_key: facet.facet_key,
        last_display_name: if erased {
            String::new()
        } else {
            facet.display_name.clone()
        },
        state,
        updated_at: at,
    }
}

pub fn stamp_of(facet: &FacetRecord) -> FacetStamp {
    FacetStamp {
        person: facet.core_person,
        facet_id: facet.facet_id.clone(),
        facet_key: facet.facet_key,
        display_name: facet.display_name.clone(),
        avatar: facet.avatar.clone(),
    }
}

/// The definition's instructions, then the facet's own.
pub fn effective_prompt(of: &Definition, role_prompt: &str) -> String {
    let said = [of.instructions.as_str(), role_prompt];
    let said: Vec<&str> = said
        .into_iter()
        .filter(|text| !text.trim().is_empty())
        .collect();
    said.join("\n\n")
}

/// The definition's skills that both the filter and the ceiling let through.
pub fn effective_skills(of: &Definition, facet: &FacetRecord) -> Vec<SkillRef> {
    let sets = [&facet.skill_filter, &facet.grant_ceiling.allowed_skills];
    let passes = |skill: &&SkillRef| {
        sets.iter()
            .all(|set| set.as_ref().is_none_or(|set| set.contains(&skill.name)))
    };
    of.skills.iter().filter(passes).cloned().collect()
}

/// The models of the definition that the ceiling lets through. A definition that names none leaves it to the house, and
/// the ceiling then holds alone.
pub fn effective_models(of: &Definition, ceiling: &FacetGrantCeiling) -> Option<BTreeSet<String>> {
    let named = (!of.models.is_empty()).then(|| of.models.iter().cloned().collect::<BTreeSet<_>>());
    match (named, &ceiling.allowed_models) {
        (Some(named), Some(allowed)) => Some(&named & allowed),
        (named, allowed) => named.or_else(|| allowed.clone()),
    }
}

/// The bound of a definition as a ceiling: a list it leaves empty names nothing to hold to.
fn ceiling_of_bound(bound: &Bound) -> FacetGrantCeiling {
    FacetGrantCeiling {
        allowed_verbs: (!bound.verbs.is_empty())
            .then(|| bound.verbs.iter().cloned().collect::<BTreeSet<Name>>()),
        allowed_places: (!bound.places.is_empty()).then(|| canonical_places(&bound.places)),
        propose_only: bound.propose_only,
        ..FacetGrantCeiling::default()
    }
}

/// The ceilings of the definition's bound and of the facet together, with the skills and models that are left.
pub fn effective_ceiling(of: &Definition, facet: &FacetRecord) -> FacetGrantCeiling {
    let skills = effective_skills(of, facet)
        .into_iter()
        .map(|skill| skill.name)
        .collect();
    FacetGrantCeiling {
        allowed_skills: Some(skills),
        allowed_models: effective_models(of, &facet.grant_ceiling),
        ..ceiling_of_bound(&of.bound).meet(&facet.grant_ceiling)
    }
}

/// `mira:lab`, for the facet `lab` of a definition named `Mira`.
pub fn qualified_handle(of: &Definition, facet_id: &str) -> String {
    let words: Vec<String> = of.name.split_whitespace().map(str::to_lowercase).collect();
    format!("{}:{facet_id}", words.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::FacetAvatar;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::carry::facet_policy::MemorySharingMode;
    use core_pack_api::rows::scope::{Axis, Place};

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("test.facets"), &[&[n]])
    }
    fn set(names: &[&str]) -> Option<BTreeSet<String>> {
        Some(names.iter().map(|name| name.to_string()).collect())
    }
    fn mira() -> Definition {
        let skill = |name: &str| SkillRef {
            name: name.into(),
            min_version: None,
        };
        Definition {
            name: "Mira".into(),
            instructions: "You are Mira.".into(),
            skills: vec![skill("papers"), skill("calendar")],
            models: vec!["big".into(), "small".into()],
            ..Definition::default()
        }
    }
    fn lab() -> FacetSaveArgs {
        FacetSaveArgs {
            agent_definition: id(1),
            core_person: id(2),
            facet_id: "lab".into(),
            revision: None,
            display_name: "Mira · Lab".into(),
            avatar: FacetAvatar::default(),
            role_prompt: "Read papers.".into(),
            skill_filter: set(&["papers"]),
            grant_ceiling: FacetGrantCeiling::default(),
            model_slot: Some("big".into()),
            seat: None,
            memory_sharing: MemorySharingMode::IsolatedNotes,
        }
    }
    fn refused(args: FacetSaveArgs) -> Option<Name> {
        check_facet(&args, &mira()).err().map(|no| no.word)
    }

    #[test]
    fn a_facet_names_only_what_its_definition_has_and_stays_under_the_ceilings() {
        assert_eq!(refused(lab()), None);
        let ceiling = |ceiling| FacetSaveArgs {
            grant_ceiling: ceiling,
            ..lab()
        };
        for args in [
            FacetSaveArgs {
                facet_id: "Lab".into(),
                ..lab()
            },
            FacetSaveArgs {
                facet_id: "".into(),
                ..lab()
            },
            FacetSaveArgs {
                skill_filter: set(&["papers", "lasers"]),
                ..lab()
            },
            FacetSaveArgs {
                model_slot: Some("huge".into()),
                ..lab()
            },
            ceiling(FacetGrantCeiling {
                allowed_skills: set(&["lasers"]),
                ..Default::default()
            }),
            ceiling(FacetGrantCeiling {
                allowed_models: set(&["huge"]),
                ..Default::default()
            }),
            ceiling(FacetGrantCeiling {
                allowed_models: set(&["small"]),
                ..Default::default()
            }),
            ceiling(FacetGrantCeiling {
                allowed_models: set(&[]),
                ..Default::default()
            }),
        ] {
            assert_eq!(
                refused(args.clone()),
                Some(words::INVALID_FACET),
                "{args:?}"
            );
        }
        assert_eq!(
            refused(FacetSaveArgs {
                display_name: " ".into(),
                ..lab()
            }),
            Some(words::FIELD_EMPTY)
        );
        for (name, prompt, no) in [
            (256, 65_536, None),
            (257, 0, Some(words::OVER_CEILING)),
            (1, 65_537, Some(words::OVER_CEILING)),
        ] {
            let args = FacetSaveArgs {
                display_name: "n".repeat(name),
                role_prompt: "p".repeat(prompt),
                ..lab()
            };
            assert_eq!(refused(args), no);
        }
        let world = Place::whole_world(id(3));
        let project = Place {
            project: Axis::One(id(4)),
            ..world
        };
        let bound = Definition {
            bound: Bound {
                places: vec![project],
                ..Bound::default()
            },
            ..mira()
        };
        let at = |place| {
            ceiling(FacetGrantCeiling {
                allowed_places: Some(vec![place]),
                ..Default::default()
            })
        };
        assert!(check_facet(&at(project), &bound).is_ok());
        assert_eq!(
            check_facet(&at(world), &bound).unwrap_err().word,
            words::INVALID_FACET
        );
    }

    #[test]
    fn what_a_definition_loses_its_facet_loses_and_an_empty_filter_leaves_nothing() {
        let facet = saved(lab(), None, Moment(1));
        let named = |of: &Definition, facet: &FacetRecord| {
            effective_skills(of, facet)
                .into_iter()
                .map(|skill| skill.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(named(&mira(), &facet), ["papers"]);
        let without = Definition {
            skills: mira().skills.split_off(1),
            ..mira()
        };
        assert!(named(&without, &facet).is_empty());
        assert!(
            named(
                &mira(),
                &FacetRecord {
                    skill_filter: set(&[]),
                    ..facet.clone()
                }
            )
            .is_empty()
        );
        assert_eq!(
            named(
                &mira(),
                &FacetRecord {
                    skill_filter: None,
                    ..facet.clone()
                }
            ),
            ["papers", "calendar"]
        );

        let only = |models: &[&str]| FacetGrantCeiling {
            allowed_models: set(models),
            ..Default::default()
        };
        let house = Definition {
            models: vec![],
            ..mira()
        };
        assert_eq!(
            effective_models(&mira(), &only(&["small"])),
            set(&["small"])
        );
        assert_eq!(effective_models(&mira(), &only(&[])), set(&[]));
        assert_eq!(
            effective_models(&house, &FacetGrantCeiling::default()),
            None
        );
        assert_eq!(effective_models(&house, &only(&["small"])), set(&["small"]));
    }

    #[test]
    fn the_bound_of_the_definition_holds_its_facets_too() {
        let (a, b) = (Name::new("notes.a"), Name::new("notes.b"));
        let bound = Bound {
            verbs: vec![a.clone()],
            places: vec![],
            propose_only: true,
        };
        let of = Definition { bound, ..mira() };
        let args = FacetSaveArgs {
            grant_ceiling: FacetGrantCeiling {
                allowed_verbs: Some([a.clone(), b].into()),
                ..Default::default()
            },
            ..lab()
        };
        let ceiling = effective_ceiling(&of, &saved(args, None, Moment(1)));
        assert_eq!(
            (ceiling.allowed_verbs, ceiling.propose_only),
            (Some([a].into()), true)
        );
        assert_eq!(
            (ceiling.allowed_places, ceiling.allowed_skills),
            (None, set(&["papers"]))
        );
    }

    #[test]
    fn a_deleted_facet_is_only_erased_and_an_erased_one_keeps_no_word() {
        use FacetState::*;
        let all = [Active, Disabled, Deleted, Erased];
        let to = |from| {
            all.into_iter()
                .filter(|to| may_become(from, *to))
                .collect::<Vec<_>>()
        };
        assert_eq!((to(Active), to(Disabled)), (all.to_vec(), all.to_vec()));
        assert_eq!(
            (to(Deleted), to(Erased)),
            (vec![Deleted, Erased], vec![Erased])
        );
        let facet = saved(lab(), None, Moment(1));
        assert_eq!(
            tombstone_of(&facet, Deleted, Moment(2)).last_display_name,
            "Mira · Lab"
        );
        assert_eq!(
            tombstone_of(&facet, Erased, Moment(2)).last_display_name,
            ""
        );
    }

    #[test]
    fn the_prompt_and_the_handle_are_the_definitions_then_the_facets() {
        assert_eq!(
            effective_prompt(&mira(), "Read papers."),
            "You are Mira.\n\nRead papers."
        );
        assert_eq!(effective_prompt(&mira(), " "), "You are Mira.");
        assert_eq!(qualified_handle(&mira(), "lab"), "mira:lab");
        let named = Definition {
            name: " Night  Owl ".into(),
            ..mira()
        };
        assert_eq!(qualified_handle(&named, "lab"), "night-owl:lab");
    }
}
