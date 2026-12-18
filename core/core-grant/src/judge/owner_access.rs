//! Single policy decision for Owner-only access (`Direct`, `Named { grant, giver }`,
//! `SettingOpen`, or `Closed`), for live calls ([`owner_access`]) and historical signed acts
//! ([`owner_access_at`]).

use super::{
    AtParents, candidates, is_owner, is_owner_grant, owner_grant_at, setting_key_power, version_of,
};
use crate::ends::{ActAt, stands_for};
use crate::fold::GrantPart;
use crate::types::{Giver, Grant, GrantId, Holder, Reach, ReachRule};
use core_base::register::Name;
use core_decls::grant::{OwnerAccess, owner_open_key};
use core_decls::setting::Value;
use core_people::{PeoplePart, PersonId};
use core_rows::scope::Moment;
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
    /// Whether the effective risky Setting key `<first>.owner_open.<rest>` is `true`.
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
    if input.setting_open {
        return OwnerAccess::SettingOpen;
    }
    OwnerAccess::Closed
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
    if input.setting_open {
        return OwnerAccess::SettingOpen;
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
    let holder = Holder::person(person);
    input
        .grants
        .standing_of(&holder)
        .into_iter()
        .filter(|g| grant_opens_live(g, person, &power, input, last_use_of))
        .filter_map(|g| {
            strict_owner_giver(g, person, input.grants, input.people).map(|giver| (g.id, giver))
        })
        .min_by_key(|(id, _)| *id)
}

fn grant_opens_live(
    g: &Grant,
    person: PersonId,
    power: &Name,
    input: &OwnerAccessIn<'_>,
    last_use_of: &impl Fn(&GrantId) -> Option<Moment>,
) -> bool {
    if !grant_matches_power_and_reach(g, person, power, input.at, input.chain, input.authority_now)
    {
        return false;
    }
    crate::access::paused(
        g,
        last_use_of(&g.id),
        input.pause_after,
        input.people,
        input.recording_now,
    )
    .is_ok()
}

fn grant_matches_power_and_reach(
    g: &Grant,
    person: PersonId,
    power: &Name,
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
    !g.narrowings
        .iter()
        .any(|n| n.removes.contains(power) && n.at.reaches(at, chain))
}

/// Strict provenance: distinct `Giver::Person` who is currently a live Owner AND whose standing
/// Owner Grant is `g.parent` (`grant.parent == Some(own_standing)`).
fn strict_owner_giver(
    g: &Grant,
    holder: PersonId,
    grants: &GrantPart,
    people: &PeoplePart,
) -> Option<PersonId> {
    let Giver::Person(giver) = g.giver else {
        return None;
    };
    if giver == holder || !people.is_in(&giver) {
        return None;
    }
    let parent = g.parent?;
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
    let holder = Holder::person(person);
    candidates(input.grants, &holder, at_parents)
        .into_iter()
        .filter_map(|g| version_of(input.grants, &g.id, at_parents))
        .filter(|g| {
            grant_matches_power_and_reach(
                g,
                person,
                &power,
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

fn strict_owner_giver_at(
    g: &Grant,
    holder: PersonId,
    grants: &GrantPart,
    people: &PeoplePart,
    at: Option<AtParents<'_>>,
) -> Option<PersonId> {
    let Giver::Person(giver) = g.giver else {
        return None;
    };
    if giver == holder || !people.is_in(&giver) {
        return None;
    }
    let parent = g.parent?;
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
    use crate::fold::{FirstGrants, Give, Narrow, TakeBack, act_kinds, fold_act, payload};
    use crate::role_table::{default_role_table, roles};
    use crate::types::{EndChoice, GrantKind};
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::powers;
    use core_people::PersonKind;
    use core_rows::scope::Place;
    use core_secret::{KeyHandle, Keystore};
    use core_vault::{ActBody, ActId, SignedAct};
    use std::collections::{BTreeMap, BTreeSet};

    const P: Purpose = Purpose::new("test.grant.owner_access");
    const VERB: Name = Name::new("vault.receipts");

    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn world(s: &str) -> Place {
        Place::whole_world(id(s))
    }

    fn open_power() -> Name {
        setting_key_power(&owner_open_key(VERB.as_str()).expect("key")).expect("power")
    }

    struct Bench {
        ks: Keystore,
        keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
        people: PeoplePart,
        grants: GrantPart,
        history: BTreeSet<ActId>,
        seq: u64,
    }

    impl Bench {
        fn new(humans: &[&'static str], agents: &[&'static str]) -> Self {
            let mut b = Self {
                ks: Keystore::in_memory(),
                keys: BTreeMap::new(),
                people: PeoplePart::default(),
                grants: GrantPart::default(),
                history: BTreeSet::new(),
                seq: 0,
            };
            for (name, kind) in humans
                .iter()
                .map(|h| (*h, PersonKind::Human))
                .chain(agents.iter().map(|a| (*a, PersonKind::Agent)))
            {
                let p = PersonId::of(&[name.as_bytes()]);
                let h = b.ks.generate();
                b.people.admit(p, kind);
                b.people.bind_key(p, b.ks.public(&h).expect("key"));
                b.keys.insert(name, (p, h));
            }
            let first = b.person(humans[0]);
            b.fold(
                humans[0],
                act_kinds::FIRST_GRANTS,
                payload(&FirstGrants {
                    first_person: first,
                    defaults: vec![],
                    build_table: [1; 32],
                }),
                10,
            )
            .expect("first grants");
            b
        }

        fn person(&self, name: &str) -> PersonId {
            self.keys[name].0
        }

        fn fold(
            &mut self,
            by: &str,
            kind: Name,
            payload: Vec<u8>,
            at: u64,
        ) -> Result<ActId, core_base::register::Refusal> {
            self.seq += 1;
            let h = self.keys[by].1;
            let body = ActBody {
                vault: None,
                kind,
                payload,
                signer: self.ks.public(&h).expect("key"),
                seq: self.seq,
                parents: self.history.iter().copied().collect(),
                at: Moment(at),
                actor: None,
            };
            let act = SignedAct::sign(body, &self.ks, &h).expect("sign");
            let known = self.history.clone();
            fold_act(
                &mut self.grants,
                &act,
                &self.people,
                &default_role_table(),
                &ParentChain::default(),
                &known,
            )?;
            self.history.insert(act.id());
            Ok(act.id())
        }

        fn give(
            &mut self,
            by: &str,
            to: &str,
            powers_list: &[Name],
            reach: Reach,
            kind: GrantKind,
            at: u64,
        ) -> GrantId {
            let g = Give {
                holder: Holder::person(self.person(to)),
                role: None,
                powers: powers_list.iter().cloned().collect(),
                reach,
                kind,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            let act = self
                .fold(by, act_kinds::GIVE, payload(&g), at)
                .expect("give folds");
            GrantId::of(&[&act.0.to_stored()])
        }

        fn make_owner(&mut self, by: &str, to: &str, at: u64) -> GrantId {
            let g = Give {
                holder: Holder::person(self.person(to)),
                role: Some(roles::OWNER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            let act = self
                .fold(by, act_kinds::GIVE, payload(&g), at)
                .expect("make owner");
            GrantId::of(&[&act.0.to_stored()])
        }

        fn take_back(&mut self, by: &str, grant: GrantId, at: u64) {
            self.fold(by, act_kinds::TAKE_BACK, payload(&TakeBack { grant }), at)
                .expect("take back");
        }

        fn check(
            &self,
            caller: Option<PersonId>,
            at: Reach,
            now: u64,
            pause_after: Value,
            last_uses: &BTreeMap<GrantId, Moment>,
            setting_open: bool,
        ) -> OwnerAccess {
            let input = OwnerAccessIn {
                caller,
                direct_eligible: true,
                verb: &VERB,
                at: &at,
                grants: &self.grants,
                people: &self.people,
                chain: &ParentChain::default(),
                authority_now: Moment(now),
                recording_now: Moment(now),
                pause_after: &pause_after,
                setting_open,
            };
            owner_access(&input, |id| last_uses.get(id).copied())
        }
    }

    #[test]
    fn direct_named_setting_open_and_strict_provenance() {
        let mut b = Bench::new(&["ann", "bob", "carol"], &["ava"]);
        let (ann, bob, carol, ava) = (
            b.person("ann"),
            b.person("bob"),
            b.person("carol"),
            b.person("ava"),
        );
        let no_uses = BTreeMap::new();

        assert_eq!(
            b.check(
                Some(ann),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Direct
        );
        assert_eq!(
            b.check(
                None,
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                true,
            ),
            OwnerAccess::Closed
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed
        );

        let bare_key = owner_open_key(VERB.as_str()).expect("key");
        b.give(
            "ann",
            "bob",
            &[bare_key],
            Reach::Vault,
            GrantKind::Ordinary,
            20,
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed
        );

        b.give(
            "ann",
            "carol",
            &[powers::GIVE, open_power()],
            Reach::Vault,
            GrantKind::Ordinary,
            30,
        );
        b.give(
            "carol",
            "bob",
            &[open_power()],
            Reach::Vault,
            GrantKind::Ordinary,
            40,
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed
        );
        let carol_owner = b.make_owner("ann", "carol", 50);
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed,
            "grant given before carol was promoted stays closed"
        );

        let g_carol = b.give(
            "carol",
            "bob",
            &[open_power()],
            Reach::At(world("a")),
            GrantKind::Ordinary,
            60,
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Named {
                grant: g_carol,
                giver: carol,
            }
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("b")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed,
            "outside reach stays closed"
        );

        let g_ann = b.give(
            "ann",
            "bob",
            &[open_power()],
            Reach::At(world("a")),
            GrantKind::Ordinary,
            70,
        );
        let expected = if g_carol < g_ann {
            OwnerAccess::Named {
                grant: g_carol,
                giver: carol,
            }
        } else {
            OwnerAccess::Named {
                grant: g_ann,
                giver: ann,
            }
        };
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            expected,
            "least eligible grant id selected"
        );

        b.take_back("ann", carol_owner, 80);
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Named {
                grant: g_ann,
                giver: ann,
            }
        );

        let narrow = Narrow {
            grant: g_ann,
            at: Reach::At(world("a")),
            removes: [open_power()].into_iter().collect(),
            lower_maxima: BTreeMap::new(),
        };
        b.fold("ann", act_kinds::NARROW, payload(&narrow), 85)
            .expect("narrow");
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed
        );

        let g_exp = b.give(
            "ann",
            "bob",
            &[open_power()],
            Reach::Vault,
            GrantKind::OrdinaryEnding {
                end: EndChoice::At(Moment(200)),
            },
            90,
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                199,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Named {
                grant: g_exp,
                giver: ann,
            }
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                200,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed
        );
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                200,
                Value::Absent,
                &no_uses,
                true,
            ),
            OwnerAccess::SettingOpen
        );
        assert_eq!(
            b.check(
                Some(ann),
                Reach::At(world("a")),
                200,
                Value::Absent,
                &no_uses,
                true,
            ),
            OwnerAccess::Direct,
            "direct Owner keeps Direct even when SettingOpen is true"
        );

        let g_ava = b.give(
            "ann",
            "ava",
            &[open_power()],
            Reach::Vault,
            GrantKind::Ordinary,
            100,
        );
        let mut uses = BTreeMap::new();
        uses.insert(g_ava, Moment(100));
        assert_eq!(
            b.check(
                Some(ava),
                Reach::At(world("a")),
                150,
                Value::Int(100),
                &uses,
                false,
            ),
            OwnerAccess::Named {
                grant: g_ava,
                giver: ann,
            }
        );
        assert_eq!(
            b.check(
                Some(ava),
                Reach::At(world("a")),
                200,
                Value::Int(100),
                &uses,
                false,
            ),
            OwnerAccess::Closed,
            "paused agent grant closes"
        );
        uses.insert(g_ava, Moment(200));
        assert_eq!(
            b.check(
                Some(ava),
                Reach::At(world("a")),
                250,
                Value::Int(100),
                &uses,
                false,
            ),
            OwnerAccess::Named {
                grant: g_ava,
                giver: ann,
            },
            "resumed agent grant opens again"
        );
    }

    #[test]
    fn build_root_and_self_give_never_open() {
        let mut b = Bench::new(&["ann", "bob"], &[]);
        let bob = b.person("bob");
        let no_uses = BTreeMap::new();
        let build_grant = Grant::new(
            GrantId::of(&[b"build_default"]),
            Holder::person(bob),
            None,
            [open_power()].into_iter().collect(),
            Reach::Vault,
            Giver::Build { table: [9; 32] },
            None,
            GrantKind::Ordinary,
        );
        let root_grant = Grant::new(
            GrantId::of(&[b"root_given"]),
            Holder::person(bob),
            None,
            [open_power()].into_iter().collect(),
            Reach::Vault,
            Giver::Root,
            None,
            GrantKind::Ordinary,
        );
        let self_grant = Grant::new(
            GrantId::of(&[b"self_given"]),
            Holder::person(bob),
            None,
            [open_power()].into_iter().collect(),
            Reach::Vault,
            Giver::Person(bob),
            Some(GrantId::of(&[b"fake_parent"])),
            GrantKind::Ordinary,
        );
        for g in [build_grant, root_grant, self_grant] {
            b.grants.insert(g, crate::types::GrantState::Standing, None);
        }
        assert_eq!(
            b.check(
                Some(bob),
                Reach::At(world("a")),
                100,
                Value::Absent,
                &no_uses,
                false,
            ),
            OwnerAccess::Closed
        );
    }
}
