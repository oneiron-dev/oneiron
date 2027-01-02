//! The facet a run is of (`lab` of `@mira:lab`), as agent-definitions resolves it at each try. What a facet's run is
//! sent is the facet's: its prompt, its models, its lane of memory and its name on what is said. Where the facet is not
//! given whole (none of that name, one switched off or deleted, no power to read it), nothing of the agent's own stands
//! in for it: no model is called and nothing is said.

use super::encode;
use crate::forms::agentdef::{FacetResolveArgs, FacetResolvedOut};
use crate::forms::{Bind, SeatRun};
use crate::{outside, words};
use core_pack_api::base::register::Name;
use core_pack_api::carry::facet_policy::{MemoryLanePolicy, facet_key};
use core_pack_api::{ActInput, CoreCalls, InnerCall};

/// `Ok(None)`: the run names no facet. Err: it names one, and it is not to be had; or it is a child's, which is made
/// from a definition of its own.
pub(super) fn of_run(
    core: &dyn CoreCalls,
    run: &SeatRun,
) -> Result<Option<FacetResolvedOut>, Name> {
    let Some(facet_id) = &run.facet_id else {
        return Ok(None);
    };
    if run.child.is_some() {
        return Err(words::DEFINITION_NOT_SHOWN);
    }
    let asked = ActInput {
        args: encode(&FacetResolveArgs {
            core_person: run.agent,
            facet_id: facet_id.clone(),
            live: None,
        }),
        ..ActInput::default()
    };
    let InnerCall::Done(bytes) = core.call_verb(&outside::AGENTDEF_FACET_RESOLVE, &asked.encode())
    else {
        return Err(words::DEFINITION_NOT_SHOWN);
    };
    postcard::from_bytes::<FacetResolvedOut>(&bytes)
        .ok()
        .filter(|facet| {
            let stamp = &facet.stamp;
            stamp.person == run.agent
                && stamp.facet_id == *facet_id
                && stamp.facet_key == facet_key(run.agent, facet_id)
        })
        .map(Some)
        .ok_or(words::DEFINITION_NOT_SHOWN)
}

/// The models its call may go to: the one the run was given (the dispatcher kept it with the try), else the facet's own,
/// then the others the definition and the facet both allow, by name. Err: they allow none, or not the one that is asked.
pub(super) fn bind(run: &SeatRun, facet: &FacetResolvedOut) -> Result<Bind, Name> {
    let role = outside::MODEL_ROLE.to_owned();
    let first = run.model_slot.as_ref().or(facet.model_slot.as_ref());
    let models = match (&facet.effective_models, first) {
        (None, None) => return Ok(Bind::Role(role)),
        (None, Some(slot)) => vec![slot.clone()],
        (Some(allowed), first) => {
            if allowed.is_empty() || first.is_some_and(|slot| !allowed.contains(slot)) {
                return Err(words::DEFINITION_NOT_SHOWN);
            }
            let others = allowed.iter().filter(|model| Some(*model) != first);
            first.into_iter().chain(others).cloned().collect()
        }
    };
    Ok(Bind::Scoped { role, models })
}

/// What it recalls of its person's memory.
pub(super) fn lanes(facet: &FacetResolvedOut) -> MemoryLanePolicy {
    MemoryLanePolicy {
        person: facet.stamp.person,
        facet_key: facet.stamp.facet_key,
        mode: facet.memory_sharing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::RunRef;
    use crate::forms::agentdef::VersionRef;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use forms_talk::FacetStamp;

    fn run(model_slot: Option<&str>) -> SeatRun {
        let agent = Id::of(Purpose::new("loop.test"), &[b"mira"]);
        SeatRun {
            run: RunRef::OfAgent { agent, n: 1 },
            id: agent,
            agent,
            landed: 0,
            wakes: vec![],
            line: None,
            recipe: None,
            wrap_at: None,
            child: None,
            left: None,
            facet_id: Some("lab".into()),
            model_slot: model_slot.map(Into::into),
        }
    }

    fn facet(slot: Option<&str>, models: Option<&[&str]>) -> FacetResolvedOut {
        let person = run(None).agent;
        FacetResolvedOut {
            made: VersionRef {
                definition: person,
                version: 1,
            },
            revision: 1,
            effective_prompt: String::new(),
            effective_skills: vec![],
            effective_models: models.map(|of| of.iter().map(|m| (*m).into()).collect()),
            effective_ceiling: Default::default(),
            effective_authority: None,
            seat: crate::PACK,
            model_slot: slot.map(Into::into),
            memory_sharing: Default::default(),
            qualified_handle: "mira:lab".into(),
            stamp: FacetStamp {
                person,
                facet_id: "lab".into(),
                facet_key: facet_key(person, "lab"),
                display_name: "Mira".into(),
                avatar: Default::default(),
            },
        }
    }

    #[test]
    fn a_facet_is_bound_to_the_models_it_is_allowed_with_the_one_asked_first_or_to_none() {
        let role = || outside::MODEL_ROLE.to_owned();
        let of =
            |run_slot, slot, models: Option<&[&str]>| bind(&run(run_slot), &facet(slot, models));
        let scoped = |models: &[&str]| {
            let models = models.iter().map(|model| (*model).into()).collect();
            Ok(Bind::Scoped {
                role: role(),
                models,
            })
        };
        let all: &[&str] = &["a", "b", "c"];
        assert_eq!(of(None, None, None), Ok(Bind::Role(role())));
        assert_eq!(of(None, Some("b"), None), scoped(&["b"]));
        assert_eq!(of(Some("c"), Some("b"), None), scoped(&["c"]));
        assert_eq!(of(None, None, Some(all)), scoped(&["a", "b", "c"]));
        assert_eq!(of(None, Some("b"), Some(all)), scoped(&["b", "a", "c"]));
        assert_eq!(
            of(Some("c"), Some("b"), Some(all)),
            scoped(&["c", "a", "b"])
        );
        for (run_slot, slot, models) in [
            (None, None, &[][..]),
            (None, Some("b"), &[][..]),
            (None, Some("d"), all),
            (Some("d"), Some("b"), all),
        ] {
            let bound = of(run_slot, slot, Some(models));
            assert_eq!(
                bound,
                Err(words::DEFINITION_NOT_SHOWN),
                "{run_slot:?} {slot:?}"
            );
        }
    }
}
