//! Whom a turn is addressed to: people, and the facets of theirs that were named. `@mira:lab` names the person whose
//! handle is `mira`, and of her facets `lab`. The turn keeps the person alone; the facet stands beside it.

use crate::forms::{Addressed, FacetMention};
use crate::turn_plan::{PlanRefused, RosterMember};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::carry::facet_policy::is_facet_slug;
use std::collections::BTreeSet;

/// The people, each once and in the order they were first named, and the facets, each once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Addressees {
    pub people: Vec<Id>,
    /// Each of somebody in `people`. Somebody named with a facet and without one is in `people` once and here once.
    pub facets: Vec<FacetMention>,
}

/// The handle of a person and what stands after its last colon; `None`: there is no colon. Whether that is a facet's id
/// is for [`is_facet_slug`] to say.
pub fn split_facet(handle: &str) -> Option<(&str, &str)> {
    handle.rsplit_once(':')
}

/// The one member of the room a handle names, without regard to a facet: a shown name first, and an alias only where
/// nobody shows it.
fn named(
    roster: &[RosterMember],
    aliases: &[(Id, String)],
    handle: &str,
) -> Result<Option<Id>, PlanRefused> {
    let one = |found: BTreeSet<Id>| match found.len() {
        0 | 1 => Ok(found.first().copied()),
        _ => Err(PlanRefused::HandleNamesMany(handle.to_string())),
    };
    let shows = |member: &&RosterMember| member.handles.iter().any(|held| held == handle);
    let shown: Vec<Id> = roster
        .iter()
        .filter(shows)
        .map(|member| member.person)
        .collect();
    if shown.len() > 1 {
        return Err(PlanRefused::HandleNamesMany(handle.to_string()));
    }
    if let [person] = shown[..] {
        return Ok(Some(person));
    }
    let here = |who: &Id| roster.iter().any(|member| member.person == *who);
    let by_alias = aliases
        .iter()
        .filter(|(who, alias)| alias == handle && here(who));
    one(by_alias.map(|(who, _)| *who).collect())
}

/// Resolves what a turn is addressed to (`turn_plan::resolve_addressed_with_aliases` says how a person is found).
///
/// A handle is read whole first, so a name with a colon in it still reaches its person. Where the whole names one person
/// and the part before the colon names another, it names nobody for sure and is refused: nobody can take the facets of
/// another by calling themself `mira:lab`.
pub fn resolve_addressees(
    roster: &[RosterMember],
    aliases: &[(Id, String)],
    addressed: &[Addressed],
) -> Result<Addressees, PlanRefused> {
    let mut found = Addressees::default();
    let (mut people, mut facets) = (BTreeSet::new(), BTreeSet::new());
    for one in addressed {
        let (person, facet) = match one {
            Addressed::Person(person) => {
                if !roster.iter().any(|member| member.person == *person) {
                    return Err(PlanRefused::NotInRoom(*person));
                }
                (*person, None)
            }
            Addressed::Handle(typed) => by_handle(roster, aliases, typed)?,
        };
        if people.insert(person) {
            found.people.push(person);
        }
        if let Some(facet) = facet
            && facets.insert((facet.person, facet.facet_id.clone()))
        {
            found.facets.push(facet);
        }
    }
    Ok(found)
}

fn by_handle(
    roster: &[RosterMember],
    aliases: &[(Id, String)],
    typed: &str,
) -> Result<(Id, Option<FacetMention>), PlanRefused> {
    let handle = typed.strip_prefix('@').unwrap_or(typed);
    let nobody = || PlanRefused::HandleNamesNobody(handle.to_string());
    if handle.is_empty() {
        return Err(nobody());
    }
    let whole = named(roster, aliases, handle)?;
    let Some((base, facet_id)) = split_facet(handle).filter(|(base, _)| !base.is_empty()) else {
        return whole.map(|person| (person, None)).ok_or_else(nobody);
    };
    let facet = |person| FacetMention {
        person,
        facet_id: facet_id.to_string(),
        handle: handle.to_string(),
    };
    match (whole, is_facet_slug(facet_id)) {
        (Some(person), false) => Ok((person, None)),
        (Some(person), true) => match named(roster, aliases, base)? {
            None => Ok((person, None)),
            Some(of) if of == person => Ok((person, Some(facet(person)))),
            Some(_) => Err(PlanRefused::HandleNamesMany(handle.to_string())),
        },
        (None, slug) => {
            let person = named(roster, aliases, base)?.ok_or_else(nobody)?;
            if slug {
                Ok((person, Some(facet(person))))
            } else {
                Err(PlanRefused::InvalidFacet(handle.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("test.facet_mentions"), &[&[n]])
    }
    fn room(shown: &[(u8, &str)]) -> Vec<RosterMember> {
        let member = |(n, name): &(u8, &str)| RosterMember {
            person: id(*n),
            handles: vec![name.to_string()],
        };
        shown.iter().map(member).collect()
    }
    fn to(handles: &[&str]) -> Vec<Addressed> {
        handles
            .iter()
            .map(|handle| Addressed::Handle(handle.to_string()))
            .collect()
    }
    fn facet(n: u8, facet_id: &str, handle: &str) -> FacetMention {
        FacetMention {
            person: id(n),
            facet_id: facet_id.into(),
            handle: handle.into(),
        }
    }

    #[test]
    fn two_facets_of_one_person_are_one_person_and_two_facets() {
        let roster = room(&[(1, "mira"), (2, "lin")]);
        let typed = to(&["@mira:lab", "mira:daily", "@mira:lab", "@mira", "@lin"]);
        let found = resolve_addressees(&roster, &[], &typed).unwrap();
        assert_eq!(found.people, [id(1), id(2)]);
        assert_eq!(
            found.facets,
            [facet(1, "lab", "mira:lab"), facet(1, "daily", "mira:daily")]
        );
        let plain = resolve_addressees(&roster, &[], &to(&["@mira"])).unwrap();
        assert_eq!((plain.people, plain.facets), (vec![id(1)], vec![]));
    }

    #[test]
    fn the_person_is_found_by_an_alias_too() {
        let (roster, aliases) = (
            room(&[(1, "Mira")]),
            [(id(1), "mira".to_string()), (id(9), "gone".to_string())],
        );
        let found = resolve_addressees(&roster, &aliases, &to(&["@mira:lab"])).unwrap();
        assert_eq!(found.facets, [facet(1, "lab", "mira:lab")]);
        let gone = resolve_addressees(&roster, &aliases, &to(&["@gone:lab"]));
        assert_eq!(gone, Err(PlanRefused::HandleNamesNobody("gone:lab".into())));
    }

    #[test]
    fn what_is_no_facet_is_refused_by_its_handle() {
        let roster = room(&[(1, "mira")]);
        let refused = |handle: &str| resolve_addressees(&roster, &[], &to(&[handle])).unwrap_err();
        for handle in [
            "mira:",
            "mira:bad space",
            "mira:Lab",
            "mira:-lab",
            "mira:lab!",
        ] {
            assert_eq!(refused(handle), PlanRefused::InvalidFacet(handle.into()));
        }
        for handle in ["nobody:lab", ":lab", "mira:lab:x", ""] {
            assert_eq!(
                refused(handle),
                PlanRefused::HandleNamesNobody(handle.into())
            );
        }
    }

    #[test]
    fn a_name_with_a_colon_reaches_its_person_and_takes_no_facet_of_another() {
        let alone = room(&[(3, "night:owl")]);
        let found = resolve_addressees(&alone, &[], &to(&["@night:owl"])).unwrap();
        assert_eq!((found.people, found.facets), (vec![id(3)], vec![]));
        let owl = resolve_addressees(&alone, &[], &to(&["@night:owl:lab"])).unwrap();
        assert_eq!(owl.facets, [facet(3, "lab", "night:owl:lab")]);
        let taken = resolve_addressees(
            &room(&[(1, "mira"), (3, "mira:lab")]),
            &[],
            &to(&["@mira:lab"]),
        );
        assert_eq!(taken, Err(PlanRefused::HandleNamesMany("mira:lab".into())));
    }
}
