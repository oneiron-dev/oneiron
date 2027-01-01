//! Single policy decision for Owner-only access (`Direct`, `Named { grant, giver }`, or
//! `Closed`), for live calls ([`owner_access`]) and historical signed acts
//! ([`owner_access_at`]).

use super::{
    AtParents, candidates, is_owner, is_owner_grant, owner_grant_at, setting_key_power, version_of,
};
use crate::ends::{ActAt, stands_for};
use crate::fold::GrantPart;
use crate::types::{Giver, Grant, GrantId, Holder, Reach, ReachRule};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{OwnerAccess, OwnerAccessBound, owner_open_key};
use core_decls::setting::Value;
use core_people::{PeoplePart, PersonId};
use core_rows::scope::Moment;
use core_rows::store::Batch;
use core_scope::ParentChain;

/// Live inputs for the single Owner-access decision ([`owner_access`]).
pub struct OwnerAccessIn<'a> {
    /// Proved live person acting for self in their own direct call (`None` for machines, packs,
    /// guests, invitees, carried/forwarded/nested calls, or calls acting for another holder).
    pub caller: Option<PersonId>,
    /// Whether the caller satisfies any stronger direct-Owner prerequisite (such as owner-grade
    /// proof, human-only, or signing key presence) required by this check.
    pub direct_eligible: bool,
    /// Verb whose Owner-only branch is checked (`owner_open_key(verb)`).
    pub verb: &'a Name,
    /// Effective reach of the call (`Reach::At(place)` or `Reach::Vault`).
    pub at: &'a Reach,
    pub grants: &'a GrantPart,
    pub people: &'a PeoplePart,
    pub chain: &'a ParentChain,
    /// Authority clock used for Grant expiry checks.
    pub authority_now: Moment,
    /// Recording clock used for app/agent Grant pause checks.
    pub recording_now: Moment,
    /// Value in force of `grant.agent_access_pauses_after_unused_ms`.
    pub pause_after: &'a Value,
    /// Retained for callers reading the old Setting. It grants no authority.
    pub setting_open: bool,
}

/// Historical inputs for signed-act fold checks ([`owner_access_at`]), evaluated at the act's
/// own parents and stamp with no wall clock so replay stays deterministic.
pub struct OwnerAccessAtIn<'a> {
    pub caller: Option<PersonId>,
    pub direct_eligible: bool,
    pub verb: &'a Name,
    pub at: &'a Reach,
    pub grants: &'a GrantPart,
    pub people: &'a PeoplePart,
    pub chain: &'a ParentChain,
    pub act_moment: Moment,
    pub act: &'a ActAt<'a>,
    /// Replaying a legacy Setting alone never grants authority.
    pub setting_open: bool,
}

/// Single policy decision for Owner-only access.
pub fn owner_access(
    input: &OwnerAccessIn<'_>,
    last_use_of: impl Fn(&GrantId) -> Option<Moment>,
) -> OwnerAccess {
    let Some(person) = input.caller.filter(|p| input.people.is_in(p)) else {
        return OwnerAccess::Closed;
    };
    if input.direct_eligible && is_owner(person, input.grants, input.people) {
        return OwnerAccess::Direct;
    }
    if let Some((grant, giver)) = named_grant(input, person, &last_use_of) {
        return OwnerAccess::Named { grant, giver };
    }
    OwnerAccess::Closed
}

impl<'a> OwnerAccessIn<'a> {
    /// Bound one-act Owner-access decision.
    ///
    /// Keeps [`owner_access`] unchanged whenever an ordinary opening (`Direct` or `Named`)
    /// already stands. When the ordinary branch is [`OwnerAccess::Closed`], admits
    /// a local `Once` opening only when a live caller's top-level `resume` `(ask, held_act,
    /// effect)` matches the Gate `opening` `(ask, actor, owner_open_key, scope, held_act, effect)`
    /// and `verify_spend` prepares a non-empty Check-in spend [`Batch`] at the current snapshot.
    pub fn owner_access_bound<A: Copy + Eq>(
        &self,
        last_use_of: impl Fn(&GrantId) -> Option<Moment>,
        resume: Option<(A, Id, Id)>,
        opening: Option<(A, PersonId, Name, Reach, Id, Id)>,
        verify_spend: impl FnOnce(A, Id, Id) -> Option<Batch>,
    ) -> OwnerAccessBound<A> {
        let ordinary = owner_access(self, last_use_of);
        if ordinary.is_open() {
            return OwnerAccessBound::from_ordinary(ordinary);
        }
        let Some((ask, held_act, effect)) = self.matched_once_evidence(resume, opening) else {
            return OwnerAccessBound::closed();
        };
        match verify_spend(ask, held_act, effect) {
            Some(spend) => OwnerAccessBound::from_once(ask, spend),
            None => OwnerAccessBound::closed(),
        }
    }

    fn matched_once_evidence<A: Copy + Eq>(
        &self,
        resume: Option<(A, Id, Id)>,
        opening: Option<(A, PersonId, Name, Reach, Id, Id)>,
    ) -> Option<(A, Id, Id)> {
        let person = self.caller.filter(|p| self.people.is_in(p))?;
        let key = owner_open_key(self.verb.as_str())?;
        let (resume_ask, resume_act, resume_effect) = resume?;
        let (open_ask, open_actor, open_key, open_scope, open_act, open_effect) = opening?;
        let matched = resume_ask == open_ask
            && open_actor == person
            && open_key == key
            && open_scope == *self.at
            && resume_act == open_act
            && resume_effect == open_effect;
        matched.then_some((resume_ask, resume_act, resume_effect))
    }
}

/// Historical counterpart of [`owner_access`] at an act's parents for signed-act fold checks.
pub fn owner_access_at(input: &OwnerAccessAtIn<'_>) -> OwnerAccess {
    let Some(person) = input.caller.filter(|p| input.people.is_in(p)) else {
        return OwnerAccess::Closed;
    };
    let at_parents = Some(AtParents::of_act(input.act));
    if input.direct_eligible
        && owner_grant_at(person, input.grants, input.people, at_parents).is_some()
    {
        return OwnerAccess::Direct;
    }
    if let Some((grant, giver)) = named_grant_at(input, person, at_parents) {
        return OwnerAccess::Named { grant, giver };
    }
    OwnerAccess::Closed
}

fn named_grant(
    input: &OwnerAccessIn<'_>,
    person: PersonId,
    last_use_of: &impl Fn(&GrantId) -> Option<Moment>,
) -> Option<(GrantId, PersonId)> {
    let key = owner_open_key(input.verb.as_str())?;
    let power = setting_key_power(&key)?;
    let branch_power = crate::act_power::act_power_name(input.verb.as_str());
    input
        .grants
        .standing_of(&Holder::person(person))
        .into_iter()
        .filter(|g| {
            grant_matches_power_and_reach(
                g,
                person,
                &power,
                branch_power.as_ref(),
                input.at,
                input.chain,
                input.authority_now,
            )
        })
        .filter(|g| {
            crate::access::paused(
                g,
                last_use_of(&g.id),
                input.pause_after,
                input.people,
                input.recording_now,
            )
            .is_ok()
        })
        .filter_map(|g| {
            strict_owner_giver(g, person, input.grants, input.people).map(|giver| (g.id, giver))
        })
        .min_by_key(|(id, _)| *id)
}

fn grant_matches_power_and_reach(
    g: &Grant,
    person: PersonId,
    power: &Name,
    branch_power: Option<&Name>,
    at: &Reach,
    chain: &ParentChain,
    now: Moment,
) -> bool {
    if g.holder != Holder::person(person) {
        return false;
    }
    if !g.powers.contains(power) {
        return false;
    }
    if g.kind.ends().is_some_and(|ends| now >= ends) {
        return false;
    }
    if !g.reach.reaches(at, chain) {
        return false;
    }
    !g.narrowings.iter().any(|n| {
        (n.removes.contains(power) || branch_power.is_some_and(|bp| n.removes.contains(bp)))
            && n.at.reaches(at, chain)
    })
}

fn giver_and_parent(
    grant: &Grant,
    holder: PersonId,
    people: &PeoplePart,
) -> Option<(PersonId, GrantId)> {
    let Giver::Person(giver) = grant.giver else {
        return None;
    };
    if giver == holder || !people.is_in(&giver) {
        return None;
    }
    Some((giver, grant.parent?))
}

/// Strict provenance: distinct `Giver::Person` who is currently a live Owner AND whose standing
/// Owner Grant is `g.parent` (`grant.parent == Some(own_standing)`).
pub(crate) fn strict_owner_giver(
    g: &Grant,
    holder: PersonId,
    grants: &GrantPart,
    people: &PeoplePart,
) -> Option<PersonId> {
    let (giver, parent) = giver_and_parent(g, holder, people)?;
    let parent_is_live_owner = grants
        .standing_of(&Holder::person(giver))
        .into_iter()
        .any(|own| is_owner_grant(own) && own.id == parent);
    parent_is_live_owner.then_some(giver)
}

fn named_grant_at(
    input: &OwnerAccessAtIn<'_>,
    person: PersonId,
    at_parents: Option<AtParents<'_>>,
) -> Option<(GrantId, PersonId)> {
    let key = owner_open_key(input.verb.as_str())?;
    let power = setting_key_power(&key)?;
    let branch_power = crate::act_power::act_power_name(input.verb.as_str());
    let holder = Holder::person(person);
    candidates(input.grants, &holder, at_parents)
        .into_iter()
        .filter_map(|g| version_of(input.grants, &g.id, at_parents))
        .filter(|g| !g.kind.is_proposal())
        .filter(|g| {
            grant_matches_power_and_reach(
                g,
                person,
                &power,
                branch_power.as_ref(),
                input.at,
                input.chain,
                input.act_moment,
            )
        })
        .filter_map(|g| {
            strict_owner_giver_at(&g, person, input.grants, input.people, at_parents)
                .map(|giver| (g.id, giver))
        })
        .min_by_key(|(id, _)| *id)
}

pub(crate) fn strict_owner_giver_at(
    g: &Grant,
    holder: PersonId,
    grants: &GrantPart,
    people: &PeoplePart,
    at: Option<AtParents<'_>>,
) -> Option<PersonId> {
    let (giver, parent) = giver_and_parent(g, holder, people)?;
    let parent_stood = candidates(grants, &Holder::person(giver), at)
        .into_iter()
        .any(|own| {
            is_owner_grant(own)
                && own.id == parent
                && at.is_none_or(|a| match &a.act {
                    Some(act) => stands_for(grants, &own.id, act),
                    None => grants.stood_at(&own.id, a.parents, a.ancestry),
                })
        });
    parent_stood.then_some(giver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Vault;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Place;
    use core_rows::store::{Expected, RowKey};

    fn id(s: &str) -> Id {
        Id::of(Purpose::new("test.grant.owner_access"), &[s.as_bytes()])
    }

    #[test]
    fn owner_access_bound_once_matching_and_precedence() {
        let mut v = Vault::new(&["ann", "bob", "carol"]);
        let (ann, bob, carol) = (v.person("ann"), v.person("bob"), v.person("carol"));
        let verb = Name::new("vault.receipts");
        let key = owner_open_key(verb.as_str()).unwrap();
        let bare = v.part.clone();
        let power = setting_key_power(&key).unwrap();
        let grant = v.give("ann", "bob", None, &[power]).unwrap();
        let scope = Reach::At(Place::whole_world(id("a")));
        let live = OwnerAccessIn {
            caller: Some(bob),
            direct_eligible: true,
            verb: &verb,
            at: &scope,
            grants: &bare,
            people: &v.people,
            chain: &ParentChain::default(),
            authority_now: Moment(100),
            recording_now: Moment(100),
            pause_after: &Value::Absent,
            setting_open: false,
        };
        let (ask, held, effect) = (7u64, id("held"), id("eff"));
        let resume = Some((ask, held, effect));
        let opening = |by, at| Some((ask, by, key.clone(), at, held, effect));
        let row = RowKey::by_id(Name::new("checkin.ask"), id("spend-7"));
        let spend = Batch::new().expect(row.clone(), Expected::Absent).delete(row);
        let verify = |a, h, e| {
            assert_eq!((a, h, e), (ask, held, effect));
            Some(spend.clone())
        };
        let never = |_, _, _| -> Option<Batch> { panic!("unexpected spend verification") };
        let closed = |result: OwnerAccessBound<u64>| {
            assert_eq!(result.ordinary(), OwnerAccess::Closed);
            assert_eq!(result.once(), None);
            assert!(!result.is_open());
            assert_eq!(result.into_spend(), Batch::new());
        };
        let once = |input: &OwnerAccessIn<'_>, person, at| {
            input.owner_access_bound(|_| None, resume, opening(person, at), verify)
        };
        let accepted = once(&live, bob, scope);
        assert_eq!(accepted, once(&live, bob, scope));
        assert_eq!(accepted.ordinary(), OwnerAccess::Closed);
        assert_eq!(accepted.once(), Some(ask));
        assert!(accepted.is_open());
        assert_eq!(accepted.grant(), None);
        assert_eq!(accepted.into_spend(), spend);
        assert_eq!(owner_access(&live, |_| None), OwnerAccess::Closed);

        for result in [None, Some(Batch::new())] {
            closed(live.owner_access_bound(|_| None, resume, opening(bob, scope), |_, _, _| result));
        }
        for evidence in [
            None,
            Some((99, held, effect)),
            Some((ask, id("other-held"), effect)),
            Some((ask, held, id("other-eff"))),
        ] {
            closed(live.owner_access_bound(|_| None, evidence, opening(bob, scope), never));
        }
        let other_key = owner_open_key("memory.owner_access").unwrap();
        for evidence in [
            None,
            opening(carol, scope),
            Some((ask, bob, other_key, scope, held, effect)),
            Some((ask, bob, verb.clone(), scope, held, effect)),
            opening(bob, Reach::At(Place::whole_world(id("b")))),
            opening(bob, Reach::Vault),
        ] {
            closed(live.owner_access_bound(|_| None, resume, evidence, never));
        }

        let child = Place::whole_world(id("child"));
        let ancestors = ParentChain { ancestors: vec![(0, child), (1, Place::whole_world(id("a")))] };
        let vault = OwnerAccessIn { at: &Reach::Vault, ..live };
        for input in [
            OwnerAccessIn { caller: None, ..live },
            OwnerAccessIn { caller: Some(PersonId::of(&[b"ghost"])), ..live },
            OwnerAccessIn { verb: &Name::new("nodot"), ..live },
            OwnerAccessIn { at: &Reach::At(child), chain: &ancestors, ..live },
            vault,
        ] {
            closed(input.owner_access_bound(|_| None, resume, opening(bob, scope), never));
        }
        let matched = once(&OwnerAccessIn { at: &Reach::Vault, ..live }, bob, Reach::Vault);
        assert_eq!(matched.once(), Some(ask));
        assert!(matched.is_open());

        let retired = OwnerAccessIn { setting_open: true, ..live };
        closed(retired.owner_access_bound(|_| None, None, None, never));
        let owner = OwnerAccessIn { caller: Some(ann), ..live };
        let program = OwnerAccessIn { direct_eligible: false, ..owner };
        let confirmed = once(&program, ann, scope);
        assert_eq!(confirmed.ordinary(), OwnerAccess::Closed);
        assert_eq!(confirmed.once(), Some(ask));
        assert!(confirmed.is_open());

        let named = OwnerAccessIn { grants: &v.part, ..live };
        for (input, who, expected, grant_id) in [
            (owner, ann, OwnerAccess::Direct, None),
            (named, bob, OwnerAccess::Named { grant, giver: ann }, Some(grant)),
        ] {
            let result = input.owner_access_bound(|_| None, resume, opening(who, scope), never);
            assert_eq!(result.ordinary(), expected);
            assert_eq!(result.grant(), grant_id);
            assert_eq!(result.once(), None);
            assert!(result.is_open());
            assert_eq!(result.into_spend(), Batch::new());
        }
    }
}
