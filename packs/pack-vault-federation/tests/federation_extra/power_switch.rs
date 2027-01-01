use core_gate::core_body::part_b::act_switch::{
    DesiredPower, PowerReason, SET_POWER, SetPowerAnswer, SetPowerArgs, SourceRef, SwitchTarget,
    WHO_MAY, WhoMayAnswer, WhoMayArgs,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder, powers, roles};
use core_pack_api::rows::scope::Place;
use core_vault::log::log_place;
use pack_vault_federation::{body, declaration, verbs};
use proofs_host::{
    ActPowerJudgement, ActPowerSource, Build, Giver, GrantId, Reach, Vault, decode, done, refused,
};

const POWER: Name = Name::new("fed.power.offer.make");
const UNREADABLE: Name = Name::new("grant.payload_unreadable");

fn switch(
    target: SwitchTarget,
    reach: Reach,
    desired: DesiredPower,
    observed: Vec<SourceRef>,
) -> SetPowerArgs {
    SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target,
        reach,
        desired,
        observed,
    }
}

/// Compare the public catalogue with the Grant judgements folded from the
/// persisted log. A proposal does not authorize a direct call.
fn catalogue(v: &mut Vault, place: Place, holders: &[Holder]) -> WhoMayAnswer {
    let args = WhoMayArgs {
        verb: Some(verbs::OFFER_MAKE),
    };
    let (bytes, _) = done(v.owner_answer(WHO_MAY, &args, place), &WHO_MAY);
    for private in ["owner_open", "setting.key."] {
        assert!(
            !bytes
                .windows(private.len())
                .any(|s| s == private.as_bytes())
        );
    }
    let who: WhoMayAnswer = decode(&bytes);
    assert_eq!(who.acts.len(), 1);
    let act = &who.acts[0];
    assert_eq!(act.verb, verbs::OFFER_MAKE);
    assert_eq!(act.power, POWER);
    assert_eq!(act.ordinary_power, verbs::OFFER_MAKE);
    assert!(act.risky);
    assert_eq!(act.effect_checks.class, Some(classes::REVERSIBLE_WORK));
    for &holder in holders {
        let judgement = v.act_power_judgement(&verbs::OFFER_MAKE, holder, place);
        let listed = act.holders.iter().find(|s| s.holder == holder);
        match (judgement, listed) {
            (ActPowerJudgement::Allowed(allowed), Some(standing)) => {
                assert!(!allowed.proposal_only);
                for source in &allowed.sources {
                    let matches = |reason: &PowerReason| match source {
                        ActPowerSource::Owner { grant } => {
                            matches!(reason,PowerReason::Owner{grant:g} if grant==g)
                        }
                        ActPowerSource::Role {
                            role,
                            membership_grant,
                            role_reach,
                            ..
                        } => matches!(reason,PowerReason::Role{
                            role:r,membership_grant:g,role_reach:reach,..
                        } if role==r && membership_grant==g && role_reach==reach),
                        ActPowerSource::Explicit {
                            grant,
                            giver,
                            reach,
                            ..
                        } => matches!(reason,PowerReason::Named{
                            grant:g,giver:from,reach:at,vault_wide_migrated:false,..
                        } if grant==g && giver==from && reach==at),
                        ActPowerSource::LegacyVaultOpening { grant, .. } => {
                            matches!(reason,PowerReason::Named{
                            grant:g,vault_wide_migrated:true,..
                        } if grant==g)
                        }
                    };
                    assert!(
                        standing.reasons.iter().any(matches),
                        "{source:?} missing from {standing:?}"
                    );
                }
            }
            (ActPowerJudgement::Missing(_), None) => {}
            pair => {
                panic!("catalogue and judgement disagree for {holder:?} at {place:?}: {pair:?}")
            }
        }
    }
    who
}

#[test]
fn power_switch() {
    use DesiredPower::{Off, On};
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    let owner_id = v.owner_person();
    let owner = Holder::person(owner_id);
    let offer = verbs::OFFER_MAKE;
    let missing = Name::new("grant.missing_power");
    let ask = WhoMayArgs {
        verb: Some(offer.clone()),
    };
    let before: WhoMayAnswer = v.owner(WHO_MAY, &WhoMayArgs { verb: None }, log_place());
    assert!(!before.acts.iter().any(|a| a.verb == offer));
    assert_eq!(
        refused(v.owner_answer(WHO_MAY, &ask, log_place())).word,
        missing
    );

    v.install(&declaration());
    let [p, q] = ["P", "Q"].map(|name| v.start_project(name, log_place().world));
    let member = |v: &mut Vault, name: &str| {
        let a = v.let_in_agent(name, None);
        v.name_agent(a.person);
        let holder = Holder::person(a.person);
        let id = v.give_of_kind(
            holder,
            Some(roles::MEMBER),
            &[],
            Reach::Vault,
            GrantKind::Ordinary,
        );
        v.give(
            holder,
            None,
            &[verbs::OFFER_MAKE, powers::READ],
            Reach::Vault,
        );
        (a, (holder, id))
    };
    let (agent, a) = member(&mut v, "A");
    let (_, b) = member(&mut v, "B");
    let baseline = v.setting_history_snapshot();
    let set = |v: &mut Vault, request: &SetPowerArgs, changed| {
        let r: SetPowerAnswer = v.owner(SET_POWER, request, p);
        assert_eq!((r.changed, r.effective), (changed, request.desired == On));
        assert_eq!(v.setting_history_snapshot(), baseline);
        r
    };
    let role = || SwitchTarget::Role(roles::MEMBER);
    let person = || SwitchTarget::Holder(a.0);
    let at = Reach::At(p);
    let role_on = |v: &mut Vault, reach| {
        let req = switch(role(), reach, On, vec![]);
        let on = set(v, &req, true).role_membership.unwrap();
        assert_eq!((&on.role, on.reach), (&roles::MEMBER, reach));
        set(v, &req, false);
        on.switch.source_ref
    };
    let role_off = |v: &mut Vault, reach, source| {
        let r = set(v, &switch(role(), reach, Off, vec![source]), true);
        assert!(r.role_membership.is_none());
    };
    let check = |v: &mut Vault,
                 place,
                 members: &[(Holder, GrantId)],
                 role_reach: Option<Reach>,
                 named: Option<GrantId>| {
        let mut holders = vec![owner];
        holders.extend(members.iter().map(|m| m.0));
        let who = catalogue(v, place, &holders);
        let act = &who.acts[0];
        assert_eq!(act.roles.len(), usize::from(role_reach.is_some()));
        let count = if role_reach.is_some() {
            members.len()
        } else {
            usize::from(named.is_some())
        };
        assert_eq!(act.holders.len(), 1 + count);
        let standing = |h| act.holders.iter().find(|s| s.holder == h).unwrap();
        assert!(matches!(
            standing(owner).reasons.as_slice(),
            [PowerReason::Owner { .. }]
        ));
        for &(h, membership) in members {
            let personal = named.filter(|_| h == a.0);
            if role_reach.is_none() && personal.is_none() {
                assert!(!act.holders.iter().any(|s| s.holder == h));
                continue;
            }
            let s = standing(h);
            assert!(s.ordinary_eligible);
            let mut reasons = s.reasons.iter();
            if let Some(r) = role_reach {
                assert_eq!(act.roles[0].role, roles::MEMBER);
                assert!(matches!(reasons.next(), Some(PowerReason::Role {
                    role, membership_grant, role_reach, ..
                }) if *role == roles::MEMBER && *membership_grant == membership && *role_reach == r));
            }
            if let Some(id) = personal {
                assert!(matches!(reasons.next(), Some(PowerReason::Named {
                    grant, giver, reach, migrated: false, vault_wide_migrated: false, ..
                }) if *grant == id && *giver == Giver::Person(owner_id) && *reach == at));
            }
            assert!(reasons.next().is_none());
        }
        who
    };
    check(&mut v, p, &[a, b], None, None);
    role_on(&mut v, Reach::Vault);
    check(&mut v, p, &[a, b], Some(Reach::Vault), None);
    let (_, c) = member(&mut v, "C");
    let members = [a, b, c];
    let see = |v: &mut Vault, place, r, n| check(v, place, &members, r, n);
    let shown = see(&mut v, p, Some(Reach::Vault), None);
    let unauthorized = switch(SwitchTarget::Holder(b.0), at, On, vec![]);
    assert_eq!(
        refused(v.call_as(&agent.key, SET_POWER, &unauthorized, p)).word,
        missing
    );
    role_off(
        &mut v,
        Reach::Vault,
        shown.acts[0].roles[0].switch.source_ref.clone(),
    );
    see(&mut v, p, None, None);
    role_on(&mut v, at);
    let local = see(&mut v, p, Some(at), None);
    see(&mut v, q, None, None);
    role_off(&mut v, at, local.acts[0].roles[0].switch.source_ref.clone());

    for role_source in [false, true] {
        let source = role_source.then(|| role_on(&mut v, at));
        let req = switch(person(), at, On, vec![]);
        let on = set(&mut v, &req, true);
        set(&mut v, &req, false);
        let expected = named_grant(&on, role_source, Giver::Person(owner_id), at);
        see(&mut v, p, source.as_ref().map(|_| at), Some(expected));
        see(&mut v, q, None, None);
        let mine: WhoMayAnswer = decode(&done(v.call_as(&agent.key, WHO_MAY, &ask, p), &WHO_MAY).0);
        assert_eq!(mine.acts[0].holders.len(), 1);
        assert_eq!(mine.acts[0].holders[0].holder, a.0);
        if let Some(source) = source {
            role_off(&mut v, at, source);
            see(&mut v, p, None, Some(expected));
            see(&mut v, q, None, None);
        }
        let off = set(
            &mut v,
            &switch(person(), at, Off, vec![SourceRef::Grant(expected)]),
            true,
        );
        assert!(off.resulting_reasons.is_empty());
        see(&mut v, p, None, None);
    }
    v.reopen();
    assert_eq!(v.setting_history_snapshot(), baseline);
    see(&mut v, p, None, None);
}

fn named_grant(r: &SetPowerAnswer, role_source: bool, owner: Giver, project: Reach) -> GrantId {
    let mut reasons = r.resulting_reasons.iter();
    if role_source {
        assert!(matches!(reasons.next(), Some(PowerReason::Role { .. })));
    }
    let Some(PowerReason::Named {
        grant,
        giver,
        reach,
        migrated: false,
        vault_wide_migrated: false,
        ..
    }) = reasons.next()
    else {
        panic!("expected exactly one named grant in {r:?}");
    };
    assert_eq!((giver, *reach), (&owner, project));
    assert!(reasons.next().is_none());
    *grant
}

#[test]
fn unnamed_agent_on_is_idempotent_and_blind_off_refuses() {
    use DesiredPower::{Off, On};
    let mut v = super::vault();
    let p = v.start_project("P", log_place().world);
    v.agents_act_only_where_named();
    let holder = Holder::person(v.let_in_agent("unnamed", None).person);
    let reach = Reach::At(p);
    let proposal = v.give_of_kind(
        holder,
        None,
        &[POWER],
        reach,
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    let baseline = v.setting_history_snapshot();
    let request = |state, observed| switch(SwitchTarget::Holder(holder), reach, state, observed);
    let standing = |v: &mut Vault| {
        v.standing_grants()
            .into_iter()
            .filter(|g| {
                g.holder == holder
                    && !g.kind.is_proposal()
                    && g.powers.contains(&POWER)
                    && g.reach == reach
            })
            .map(|g| g.id)
            .collect::<Vec<_>>()
    };
    let mut expected = Vec::new();
    for first in [true, false] {
        let on: SetPowerAnswer = v.owner(SET_POWER, &request(On, vec![]), p);
        assert_eq!(on.changed, first);
        assert!(!on.effective && on.resulting_reasons.is_empty());
        if first {
            expected = standing(&mut v);
            assert_eq!(expected.len(), 1);
        }
        assert_eq!(standing(&mut v), expected);
    }
    let blind = request(Off, vec![]);
    assert_eq!(
        refused(v.owner_answer(SET_POWER, &blind, p)).word,
        UNREADABLE
    );
    assert_eq!(standing(&mut v), expected);
    let exact = request(Off, vec![SourceRef::Grant(expected[0])]);
    for (request, changed) in [(exact, true), (blind, false)] {
        let off: SetPowerAnswer = v.owner(SET_POWER, &request, p);
        assert_eq!((off.changed, off.effective), (changed, false));
        assert!(standing(&mut v).is_empty());
    }
    assert!(
        v.standing_grants()
            .iter()
            .any(|g| g.id == proposal && g.kind.is_proposal())
    );
    assert_eq!(v.setting_history_snapshot(), baseline);
}

#[test]
fn single_grant_take_back_on_child_project_from_parent_reach() {
    let mut v = super::vault();
    let owner = Holder::person(v.owner_person());
    let world = log_place().world;
    let p = v.start_project("Parent", world);
    let child = v.start_child_project("Child", p, world);
    let sibling = v.start_project("Sibling", world);
    let bob = Holder::person(v.let_in("Bob", None).person);
    let carol = v.let_in("Carol", None);
    let [grant, other] = [child, sibling]
        .map(|place| v.give_of_kind(bob, None, &[POWER], Reach::At(place), GrantKind::Ordinary));
    v.give(bob, None, &[verbs::OFFER_MAKE, powers::READ], Reach::Vault);
    v.give(
        Holder::person(carol.person),
        None,
        &[powers::GIVE, powers::TAKE_BACK],
        Reach::At(p),
    );
    v.never_ask_for(classes::WIDEN_OTHERS_GRANT);
    let count = |v: &mut Vault| catalogue(v, child, &[owner, bob]).acts[0].holders.len();
    assert_eq!(count(&mut v), 2);
    let remove = |v: &mut Vault, id| {
        let args = switch(
            SwitchTarget::Holder(bob),
            Reach::At(p),
            DesiredPower::Off,
            vec![SourceRef::Grant(id)],
        );
        v.call_signed(&carol.key, SET_POWER, &args, p)
    };
    let changed: SetPowerAnswer = decode(&done(remove(&mut v, grant), &SET_POWER).0);
    assert!(changed.changed && !changed.effective);
    assert!(!v.standing_grants().iter().any(|g| g.id == grant));
    assert_eq!(count(&mut v), 1);
    assert_eq!(refused(remove(&mut v, other)).word, UNREADABLE);
    assert!(v.standing_grants().iter().any(|g| g.id == other));
    v.reopen();
    assert_eq!(count(&mut v), 1);
}

#[test]
fn wider_reach_off_narrows_child_compound_grant_at_grant_reach() {
    let mut v = super::vault();
    let owner = Holder::person(v.owner_person());
    let world = log_place().world;
    let p = v.start_project("Parent", world);
    let child = v.start_child_project("Child", p, world);
    let bob = v.let_in("Bob", None);
    let holder = Holder::person(bob.person);
    let count = |v: &mut Vault| catalogue(v, child, &[owner, holder]).acts[0].holders.len();
    for (role, powers, at, reach) in [
        (None, vec![powers::READ, POWER], p, Reach::At(p)),
        (Some(roles::MEMBER), vec![POWER], log_place(), Reach::Vault),
    ] {
        let id = v.give_of_kind(
            holder,
            role.clone(),
            &powers,
            Reach::At(child),
            GrantKind::Ordinary,
        );
        assert_eq!(count(&mut v), 2);
        let off = switch(
            SwitchTarget::Holder(holder),
            reach,
            DesiredPower::Off,
            vec![SourceRef::Grant(id)],
        );
        for changed in [true, false] {
            let answer: SetPowerAnswer = v.owner(SET_POWER, &off, at);
            assert_eq!((answer.changed, answer.effective), (changed, false));
            let grant = v
                .standing_grants()
                .into_iter()
                .find(|g| g.id == id)
                .unwrap();
            assert_eq!(grant.role, role);
            assert!(
                grant
                    .narrowings
                    .iter()
                    .any(|n| n.at == Reach::At(child) && n.removes.contains(&POWER))
            );
            if role.is_none() {
                assert!(grant.powers.contains(&powers::READ));
                let ask = WhoMayArgs {
                    verb: Some(verbs::OFFER_MAKE),
                };
                done(v.call_as(&bob.key, WHO_MAY, &ask, child), &WHO_MAY);
            }
            assert_eq!(count(&mut v), 1);
        }
    }
    v.reopen();
    assert_eq!(count(&mut v), 1);
}
