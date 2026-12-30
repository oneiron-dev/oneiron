//! Integration test for `one-switch-shows-who-may-here` (`done.sh` target: `power_switch`).
//!
//! Proves all three MUST PROVE scenarios on a fresh local rooted vault with `pack-vault-federation`
//! (`fed.offer.make`) across two sibling Projects `P` and `Q`, two named agents plus a later role
//! member, comparing `grant.who_may` and `grant.set_power` against actual persisted-log
//! `Folded::act_power_at` judgements and full Setting rows + Setting log history across every write.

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

fn who_may_offer_make(vault: &mut Vault, place: Place) -> (WhoMayAnswer, Vec<u8>) {
    let (bytes, _) = done(
        vault.owner_answer(
            WHO_MAY,
            &WhoMayArgs {
                verb: Some(verbs::OFFER_MAKE),
            },
            place,
        ),
        &WHO_MAY,
    );
    assert!(
        !bytes
            .windows(b"owner_open".len())
            .any(|w| w == b"owner_open"),
        "grant.who_may must never leak former owner_open Setting keys"
    );
    assert!(
        !bytes
            .windows(b"setting.key.".len())
            .any(|w| w == b"setting.key."),
        "grant.who_may must never leak setting.key.* names"
    );
    (decode(&bytes), bytes)
}

fn assert_who_may_matches_judgements(
    vault: &mut Vault,
    place: Place,
    holders: &[Holder],
) -> WhoMayAnswer {
    let (who, _) = who_may_offer_make(vault, place);
    assert_eq!(who.acts.len(), 1);
    let act = &who.acts[0];
    assert_eq!(act.verb, verbs::OFFER_MAKE);
    assert_eq!(act.power, Name::new("fed.power.offer.make"));
    assert_eq!(act.ordinary_power, verbs::OFFER_MAKE);
    assert!(act.risky);
    assert_eq!(act.effect_checks.class, Some(classes::REVERSIBLE_WORK));

    for &holder in holders {
        let judge = vault.act_power_judgement(&verbs::OFFER_MAKE, holder, place);
        let listed = act.holders.iter().find(|h| h.holder == holder);
        match (judge, listed) {
            (ActPowerJudgement::Allowed(allowed), Some(standing)) => {
                assert!(!allowed.proposal_only);
                // Every non-proposal source from Folded::act_power_at must appear in who_may.
                for src in &allowed.sources {
                    match src {
                        ActPowerSource::Owner { grant } => {
                            assert!(
                                standing.reasons.iter().any(
                                    |r| matches!(r, PowerReason::Owner { grant: g } if g == grant)
                                ),
                                "missing Owner reason {grant:?} for {holder:?}: {standing:?}"
                            );
                        }
                        ActPowerSource::Role {
                            role,
                            membership_grant,
                            role_reach,
                            ..
                        } => {
                            assert!(
                                standing.reasons.iter().any(|r| matches!(
                                    r,
                                    PowerReason::Role {
                                        role: r_name,
                                        membership_grant: mg,
                                        role_reach: rr,
                                        ..
                                    } if r_name == role && mg == membership_grant && rr == role_reach
                                )),
                                "missing Role reason ({role}, {membership_grant:?}) for {holder:?}: {standing:?}"
                            );
                        }
                        ActPowerSource::Explicit {
                            grant,
                            giver,
                            reach,
                            ..
                        } => {
                            assert!(
                                standing.reasons.iter().any(|r| matches!(
                                    r,
                                    PowerReason::Named {
                                        grant: g,
                                        giver: gv,
                                        reach: rc,
                                        vault_wide_migrated: false,
                                        ..
                                    } if g == grant && gv == giver && rc == reach
                                )),
                                "missing Named reason {grant:?} for {holder:?}: {standing:?}"
                            );
                        }
                        ActPowerSource::LegacyVaultOpening { grant, .. } => {
                            assert!(
                                standing.reasons.iter().any(|r| matches!(
                                    r,
                                    PowerReason::Named {
                                        grant: g,
                                        vault_wide_migrated: true,
                                        ..
                                    } if g == grant
                                )),
                                "missing LegacyVaultOpening reason {grant:?}"
                            );
                        }
                    }
                }
            }
            (ActPowerJudgement::Missing(_), None) => {}
            (judge, listed) => {
                panic!(
                    "grant.who_may disagreed with Folded::act_power_at for {holder:?} at {place:?}: judge={judge:?}, listed={listed:?}"
                );
            }
        }
    }
    who
}

#[test]
fn power_switch() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let owner_person = vault.owner_person();
    let owner = Holder::person(owner_person);
    let world = log_place().world;

    // Active catalogue only: linked-but-uninstalled federation pack is NOT visible before install.
    let pre_install: WhoMayAnswer = vault.owner(WHO_MAY, &WhoMayArgs { verb: None }, log_place());
    assert!(
        !pre_install.acts.iter().any(|a| a.verb == verbs::OFFER_MAKE),
        "uninstalled linked pack must not appear in grant.who_may"
    );
    let pre_missing = refused(vault.owner_answer(
        WHO_MAY,
        &WhoMayArgs {
            verb: Some(verbs::OFFER_MAKE),
        },
        log_place(),
    ));
    assert_eq!(pre_missing.word, Name::new("grant.missing_power"));

    // Install pack-vault-federation and start two sibling Projects P and Q.
    vault.install(&declaration());
    let project_p = vault.start_project("P", world);
    let project_q = vault.start_project("Q", world);

    // Admit two agents, name both on this machine, give Member role and ordinary fixture access
    // (`fed.offer.make` + `grant.read`), NEVER the privileged `fed.power.offer.make`.
    let agent_a = vault.let_in_agent("AgentA", None);
    let agent_b = vault.let_in_agent("AgentB", None);
    vault.name_agent(agent_a.person);
    vault.name_agent(agent_b.person);
    let holder_a = Holder::person(agent_a.person);
    let holder_b = Holder::person(agent_b.person);

    let member_grant_a = vault.give_of_kind(
        holder_a,
        Some(roles::MEMBER),
        &[],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let member_grant_b = vault.give_of_kind(
        holder_b,
        Some(roles::MEMBER),
        &[],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    vault.give(
        holder_a,
        None,
        &[verbs::OFFER_MAKE, powers::READ],
        Reach::Vault,
    );
    vault.give(
        holder_b,
        None,
        &[verbs::OFFER_MAKE, powers::READ],
        Reach::Vault,
    );

    // Baseline Setting rows and Setting signed-act history: must remain identical across every switch write.
    let settings_baseline = vault.setting_history_snapshot();

    // Baseline at `project_p`: only the Owner holds `fed.power.offer.make`.
    let base_p =
        assert_who_may_matches_judgements(&mut vault, project_p, &[owner, holder_a, holder_b]);
    assert!(base_p.acts[0].roles.is_empty());
    assert_eq!(base_p.acts[0].holders.len(), 1);
    assert_eq!(base_p.acts[0].holders[0].holder, owner);
    assert!(matches!(
        base_p.acts[0].holders[0].reasons.as_slice(),
        [PowerReason::Owner { .. }]
    ));

    // -----------------------------------------------------------------------------------------
    // MUST PROVE 1: Switch on fed.offer.make for a role containing two eligible actors,
    // include a later role member, read who may at P, switch off; compare Setting rows/history.
    // -----------------------------------------------------------------------------------------
    let role_on_args = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Role(roles::MEMBER),
        reach: Reach::Vault,
        desired: DesiredPower::On,
        observed: Vec::new(),
    };
    let role_on: SetPowerAnswer = vault.owner(SET_POWER, &role_on_args, project_p);
    assert!(role_on.changed && role_on.effective);
    let role_mem = role_on
        .role_membership
        .as_ref()
        .expect("role membership returned after switch on");
    assert_eq!(
        (&role_mem.role, role_mem.reach),
        (&roles::MEMBER, Reach::Vault)
    );
    assert_eq!(
        vault.setting_history_snapshot(),
        settings_baseline,
        "role switch on must write zero Setting rows or Setting acts"
    );

    // Repeat of desired On does not toggle or duplicate.
    let role_on_repeat: SetPowerAnswer = vault.owner(SET_POWER, &role_on_args, project_p);
    assert!(!role_on_repeat.changed && role_on_repeat.effective);
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);

    let who_role_p =
        assert_who_may_matches_judgements(&mut vault, project_p, &[owner, holder_a, holder_b]);
    assert_eq!(who_role_p.acts[0].roles.len(), 1);
    assert_eq!(who_role_p.acts[0].roles[0].role, roles::MEMBER);
    assert_eq!(who_role_p.acts[0].holders.len(), 3);
    for (holder, expected_mg) in [(holder_a, member_grant_a), (holder_b, member_grant_b)] {
        let standing = who_role_p.acts[0]
            .holders
            .iter()
            .find(|h| h.holder == holder)
            .expect("role member present in who_may");
        assert!(standing.ordinary_eligible);
        assert!(matches!(
            standing.reasons.as_slice(),
            [PowerReason::Role { role, membership_grant, role_reach, .. }]
                if *role == roles::MEMBER && *membership_grant == expected_mg && *role_reach == Reach::Vault
        ));
    }

    // Later role member admitted AFTER the role switch automatically inherits the role power.
    let agent_c = vault.let_in_agent("AgentC", None);
    vault.name_agent(agent_c.person);
    let holder_c = Holder::person(agent_c.person);
    let member_grant_c = vault.give_of_kind(
        holder_c,
        Some(roles::MEMBER),
        &[],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    vault.give(
        holder_c,
        None,
        &[verbs::OFFER_MAKE, powers::READ],
        Reach::Vault,
    );
    let who_with_c = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert_eq!(who_with_c.acts[0].holders.len(), 4);
    let standing_c = who_with_c.acts[0]
        .holders
        .iter()
        .find(|h| h.holder == holder_c)
        .expect("later role member inherits role power");
    assert!(standing_c.ordinary_eligible);
    assert!(matches!(
        standing_c.reasons.as_slice(),
        [PowerReason::Role { role, membership_grant, .. }]
            if *role == roles::MEMBER && *membership_grant == member_grant_c
    ));

    // Holding the act power via a role does NOT grant authority to distribute it via grant.set_power.
    let unauth = refused(vault.call_as(
        &agent_a.key,
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Holder(holder_b),
            reach: Reach::At(project_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        },
        project_p,
    ));
    assert_eq!(unauth.word, Name::new("grant.missing_power"));

    // Switch OFF the role using its observed SourceRef.
    let role_ref = who_with_c.acts[0].roles[0].switch.source_ref.clone();
    let role_off: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::Vault,
            desired: DesiredPower::Off,
            observed: vec![role_ref],
        },
        project_p,
    );
    assert!(role_off.changed && !role_off.effective && role_off.role_membership.is_none());
    assert_eq!(
        vault.setting_history_snapshot(),
        settings_baseline,
        "role switch off must write zero Setting rows or Setting acts"
    );

    let who_after_role_off = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert!(who_after_role_off.acts[0].roles.is_empty());
    assert_eq!(who_after_role_off.acts[0].holders.len(), 1);
    assert_eq!(who_after_role_off.acts[0].holders[0].holder, owner);

    // Project-scoped role switch at P must stay scoped to P and never reach sibling Q.
    let role_on_p: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(project_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        },
        project_p,
    );
    assert!(role_on_p.changed && role_on_p.effective);
    let who_role_only_p = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert_eq!(who_role_only_p.acts[0].holders.len(), 4);
    let who_role_only_q = assert_who_may_matches_judgements(
        &mut vault,
        project_q,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert!(who_role_only_q.acts[0].roles.is_empty());
    assert_eq!(who_role_only_q.acts[0].holders.len(), 1);
    let role_p_off: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(project_p),
            desired: DesiredPower::Off,
            observed: vec![who_role_only_p.acts[0].roles[0].switch.source_ref.clone()],
        },
        project_p,
    );
    assert!(role_p_off.changed && !role_p_off.effective);
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);

    // -----------------------------------------------------------------------------------------
    // MUST PROVE 2: Switch on for the named actor in Project P. The same read in P shows Owner
    // and named Grant id, not in sibling Q. Off removes that source.
    // -----------------------------------------------------------------------------------------
    let holder_on_p_args = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Holder(holder_a),
        reach: Reach::At(project_p),
        desired: DesiredPower::On,
        observed: Vec::new(),
    };
    let holder_on_p: SetPowerAnswer = vault.owner(SET_POWER, &holder_on_p_args, project_p);
    assert!(holder_on_p.changed && holder_on_p.effective);
    let named_grant_p: GrantId = match holder_on_p.resulting_reasons.as_slice() {
        [
            PowerReason::Named {
                grant,
                giver,
                reach,
                migrated: false,
                vault_wide_migrated: false,
                ..
            },
        ] => {
            assert_eq!(*giver, Giver::Person(owner_person));
            assert_eq!(*reach, Reach::At(project_p));
            *grant
        }
        other => panic!("expected one exact Named grant reason at P, got {other:?}"),
    };
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);

    // Repeat of desired On does not duplicate.
    let holder_on_repeat: SetPowerAnswer = vault.owner(SET_POWER, &holder_on_p_args, project_p);
    assert!(!holder_on_repeat.changed && holder_on_repeat.effective);

    // Same read in P shows Owner and agent_a with exact named Grant id; sibling Q shows Owner only.
    let who_named_p = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert_eq!(who_named_p.acts[0].holders.len(), 2);
    let a_in_p = who_named_p.acts[0]
        .holders
        .iter()
        .find(|h| h.holder == holder_a)
        .expect("agent_a present at P");
    assert!(a_in_p.ordinary_eligible);
    assert!(matches!(
        a_in_p.reasons.as_slice(),
        [PowerReason::Named { grant, giver, reach, .. }]
            if *grant == named_grant_p && *giver == Giver::Person(owner_person) && *reach == Reach::At(project_p)
    ));

    let who_named_q = assert_who_may_matches_judgements(
        &mut vault,
        project_q,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert_eq!(who_named_q.acts[0].holders.len(), 1);
    assert_eq!(who_named_q.acts[0].holders[0].holder, owner);

    // Non-Owner calling grant.who_may sees only self, never Owner or other holders.
    let non_owner_who: WhoMayAnswer = decode(
        &done(
            vault.call_as(
                &agent_a.key,
                WHO_MAY,
                &WhoMayArgs {
                    verb: Some(verbs::OFFER_MAKE),
                },
                project_p,
            ),
            &WHO_MAY,
        )
        .0,
    );
    assert_eq!(non_owner_who.acts[0].holders.len(), 1);
    assert_eq!(non_owner_who.acts[0].holders[0].holder, holder_a);

    // Off removes that named source.
    let holder_off_p: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Holder(holder_a),
            reach: Reach::At(project_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(named_grant_p)],
        },
        project_p,
    );
    assert!(
        holder_off_p.changed
            && !holder_off_p.effective
            && holder_off_p.resulting_reasons.is_empty()
    );
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);

    let who_after_named_off = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert_eq!(who_after_named_off.acts[0].holders.len(), 1);
    assert_eq!(who_after_named_off.acts[0].holders[0].holder, owner);

    // -----------------------------------------------------------------------------------------
    // MUST PROVE 3: With both role and personal sources on, remove just the role.
    // The read and Grant decision retain the named source; one off ends that too.
    // -----------------------------------------------------------------------------------------
    let both_role_on: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(project_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        },
        project_p,
    );
    assert!(both_role_on.changed && both_role_on.effective);
    let both_role_ref = both_role_on
        .role_membership
        .as_ref()
        .expect("role membership")
        .switch
        .source_ref
        .clone();

    let both_personal_on: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Holder(holder_a),
            reach: Reach::At(project_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        },
        project_p,
    );
    assert!(both_personal_on.changed && both_personal_on.effective);
    assert_eq!(
        both_personal_on.resulting_reasons.len(),
        2,
        "agent_a must report both Role and Named reasons"
    );
    assert!(matches!(
        both_personal_on.resulting_reasons[0],
        PowerReason::Role { .. }
    ));
    let personal_id_3 = match &both_personal_on.resulting_reasons[1] {
        PowerReason::Named { grant, .. } => *grant,
        other => panic!("expected Named reason second (Owner < Role < Named), got {other:?}"),
    };

    let who_both_p = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    let a_both = who_both_p.acts[0]
        .holders
        .iter()
        .find(|h| h.holder == holder_a)
        .expect("agent_a has both sources");
    assert_eq!(a_both.reasons.len(), 2);
    assert!(matches!(a_both.reasons[0], PowerReason::Role { .. }));
    assert!(
        matches!(a_both.reasons[1], PowerReason::Named { grant, .. } if grant == personal_id_3)
    );

    // Remove JUST the role: read and Folded::act_power_at retain agent_a's named source at P,
    // while agent_b and agent_c lose access and sibling Q has only Owner.
    let remove_role_only: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(project_p),
            desired: DesiredPower::Off,
            observed: vec![both_role_ref],
        },
        project_p,
    );
    assert!(remove_role_only.changed && !remove_role_only.effective);
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);

    let who_retained_p = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert!(who_retained_p.acts[0].roles.is_empty());
    assert_eq!(who_retained_p.acts[0].holders.len(), 2);
    let a_retained = who_retained_p.acts[0]
        .holders
        .iter()
        .find(|h| h.holder == holder_a)
        .expect("agent_a retains named source after role removal");
    assert!(matches!(
        a_retained.reasons.as_slice(),
        [PowerReason::Named { grant, reach, .. }]
            if *grant == personal_id_3 && *reach == Reach::At(project_p)
    ));
    let who_retained_q = assert_who_may_matches_judgements(
        &mut vault,
        project_q,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert_eq!(who_retained_q.acts[0].holders.len(), 1);

    // One off ends the named source too.
    let end_personal: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Holder(holder_a),
            reach: Reach::At(project_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(personal_id_3)],
        },
        project_p,
    );
    assert!(
        end_personal.changed
            && !end_personal.effective
            && end_personal.resulting_reasons.is_empty()
    );
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);

    let who_final_p = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert!(who_final_p.acts[0].roles.is_empty());
    assert_eq!(who_final_p.acts[0].holders.len(), 1);
    assert_eq!(who_final_p.acts[0].holders[0].holder, owner);

    // Reopen/replay from disk: persisted log agrees after restart.
    vault.reopen();
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);
    let who_reopened = assert_who_may_matches_judgements(
        &mut vault,
        project_p,
        &[owner, holder_a, holder_b, holder_c],
    );
    assert_eq!(who_reopened.acts[0].holders.len(), 1);
    assert_eq!(who_reopened.acts[0].holders[0].holder, owner);
}

#[test]
fn unnamed_agent_on_is_idempotent_and_blind_off_refuses() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let world = log_place().world;
    vault.install(&declaration());
    let project_p = vault.start_project("P", world);

    // Admit an agent WITHOUT naming this machine for it, in a vault whose agents act only where named
    // (`core_machine::agent_reach == Proposes`).
    vault.agents_act_only_where_named();
    let agent_unnamed = vault.let_in_agent("AgentUnnamed", None);
    let holder_u = Holder::person(agent_unnamed.person);
    let bp = Name::new("fed.power.offer.make");

    // Genuine Proposal Grant must remain excluded from standing named Grant checks.
    vault.give_of_kind(
        holder_u,
        None,
        &[bp.clone()],
        Reach::At(project_p),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    let settings_baseline = vault.setting_history_snapshot();

    let on_args = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Holder(holder_u),
        reach: Reach::At(project_p),
        desired: DesiredPower::On,
        observed: Vec::new(),
    };
    let on1: SetPowerAnswer = vault.owner(SET_POWER, &on_args, project_p);
    assert!(on1.changed && !on1.effective && on1.resulting_reasons.is_empty());

    let standing_bp = |v: &mut Vault| -> Vec<GrantId> {
        v.standing_grants()
            .into_iter()
            .filter(|g| {
                g.holder == holder_u
                    && !g.kind.is_proposal()
                    && g.powers.contains(&bp)
                    && g.reach == Reach::At(project_p)
            })
            .map(|g| g.id)
            .collect()
    };
    let after_on1 = standing_bp(&mut vault);
    assert_eq!(after_on1.len(), 1);
    let standing_id = after_on1[0];

    // Repeating DesiredPower::On must be a no-op with zero duplicate Give Grants.
    let on2: SetPowerAnswer = vault.owner(SET_POWER, &on_args, project_p);
    assert!(!on2.changed && !on2.effective);
    assert_eq!(standing_bp(&mut vault), vec![standing_id]);

    // Blind DesiredPower::Off (`observed: []`) must refuse while the standing named Grant exists.
    let blind_off = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Holder(holder_u),
        reach: Reach::At(project_p),
        desired: DesiredPower::Off,
        observed: Vec::new(),
    };
    let blind_refusal = refused(vault.owner_answer(SET_POWER, &blind_off, project_p));
    assert_eq!(blind_refusal.word, Name::new("grant.payload_unreadable"));
    assert_eq!(standing_bp(&mut vault), vec![standing_id]);

    // Passing the observed standing Grant id removes it cleanly.
    let exact_off: SetPowerAnswer = vault.owner(
        SET_POWER,
        &SetPowerArgs {
            verb: verbs::OFFER_MAKE,
            target: SwitchTarget::Holder(holder_u),
            reach: Reach::At(project_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(standing_id)],
        },
        project_p,
    );
    assert!(exact_off.changed && !exact_off.effective);
    assert!(standing_bp(&mut vault).is_empty());

    // Once only the genuine Proposal Grant remains, empty-observed Off is a clean no-op.
    let noop_off: SetPowerAnswer = vault.owner(SET_POWER, &blind_off, project_p);
    assert!(!noop_off.changed && !noop_off.effective);
    assert_eq!(vault.setting_history_snapshot(), settings_baseline);
}

#[test]
fn single_grant_take_back_on_child_project_from_parent_reach() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let owner = Holder::person(vault.owner_person());
    let world = log_place().world;
    vault.install(&declaration());
    let parent_p = vault.start_project("Parent", world);
    let child_p = vault.start_child_project("Child", parent_p, world);
    let sibling_q = vault.start_project("Sibling", world);

    let bob = vault.let_in("Bob", None);
    let carol = vault.let_in("Carol", None);
    let holder_bob = Holder::person(bob.person);
    let holder_carol = Holder::person(carol.person);
    let bp = Name::new("fed.power.offer.make");

    let g_child = vault.give_of_kind(
        holder_bob,
        None,
        &[bp.clone()],
        Reach::At(child_p),
        GrantKind::Ordinary,
    );
    let g_sibling = vault.give_of_kind(
        holder_bob,
        None,
        &[bp],
        Reach::At(sibling_q),
        GrantKind::Ordinary,
    );
    vault.give(
        holder_bob,
        None,
        &[verbs::OFFER_MAKE, powers::READ],
        Reach::Vault,
    );
    // Non-Owner, non-giver, non-holder caller scoped strictly to `Reach::At(parent_p)`.
    vault.give(
        holder_carol,
        None,
        &[powers::GIVE, powers::TAKE_BACK],
        Reach::At(parent_p),
    );
    vault.never_ask_for(classes::WIDEN_OTHERS_GRANT);

    let before_child = assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert!(
        before_child.acts[0]
            .holders
            .iter()
            .any(|h| h.holder == holder_bob)
    );

    // Single-Grant TakeBack (`acts.len() == 1`) requested at parent Project must succeed.
    let off_child = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Holder(holder_bob),
        reach: Reach::At(parent_p),
        desired: DesiredPower::Off,
        observed: vec![SourceRef::Grant(g_child)],
    };
    let (bytes, _) = done(
        vault.call_signed(&carol.key, SET_POWER, &off_child, parent_p),
        &SET_POWER,
    );
    let ans: SetPowerAnswer = decode(&bytes);
    assert!(ans.changed && !ans.effective);
    assert!(!vault.standing_grants().iter().any(|g| g.id == g_child));

    let after_child = assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert_eq!(after_child.acts[0].holders.len(), 1);
    assert_eq!(after_child.acts[0].holders[0].holder, owner);

    // Unrelated sibling Grant is still refused from parent_p and remains standing.
    let off_sib = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Holder(holder_bob),
        reach: Reach::At(parent_p),
        desired: DesiredPower::Off,
        observed: vec![SourceRef::Grant(g_sibling)],
    };
    let sib_refusal = refused(vault.call_signed(&carol.key, SET_POWER, &off_sib, parent_p));
    assert_eq!(sib_refusal.word, Name::new("grant.payload_unreadable"));
    assert!(vault.standing_grants().iter().any(|g| g.id == g_sibling));

    vault.reopen();
    let reopened = assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert_eq!(reopened.acts[0].holders.len(), 1);
    assert_eq!(reopened.acts[0].holders[0].holder, owner);
}

#[test]
fn wider_reach_off_narrows_child_compound_grant_at_grant_reach() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let owner = Holder::person(vault.owner_person());
    let world = log_place().world;
    vault.install(&declaration());
    let parent_p = vault.start_project("Parent", world);
    let child_p = vault.start_child_project("Child", parent_p, world);

    let bob = vault.let_in("Bob", None);
    let holder_bob = Holder::person(bob.person);
    let bp = Name::new("fed.power.offer.make");

    // Compound Grant with extra power (`powers::READ` + `bp`) scoped to Child, switched off at Parent.
    let g_pow = vault.give_of_kind(
        holder_bob,
        None,
        &[powers::READ, bp.clone()],
        Reach::At(child_p),
        GrantKind::Ordinary,
    );
    let who_before = assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert!(
        who_before.acts[0]
            .holders
            .iter()
            .any(|h| h.holder == holder_bob)
    );

    let off_from_parent = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Holder(holder_bob),
        reach: Reach::At(parent_p),
        desired: DesiredPower::Off,
        observed: vec![SourceRef::Grant(g_pow)],
    };
    let r_pow: SetPowerAnswer = vault.owner(SET_POWER, &off_from_parent, parent_p);
    assert!(r_pow.changed && !r_pow.effective);

    let standing_pow = vault
        .standing_grants()
        .into_iter()
        .find(|g| g.id == g_pow)
        .expect("compound Grant must stay standing after narrowing");
    assert!(standing_pow.powers.contains(&powers::READ));
    assert!(
        standing_pow
            .narrowings
            .iter()
            .any(|n| n.at == Reach::At(child_p) && n.removes.contains(&bp))
    );
    let who_after_pow =
        assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert_eq!(who_after_pow.acts[0].holders.len(), 1);
    // Bob's remaining `powers::READ` on `g_pow` at `child_p` still works.
    done(
        vault.call_as(
            &bob.key,
            WHO_MAY,
            &WhoMayArgs {
                verb: Some(verbs::OFFER_MAKE),
            },
            child_p,
        ),
        &WHO_MAY,
    );
    // Repeating Off at Parent is idempotent via `already_narrowed`.
    let r_pow_rep: SetPowerAnswer = vault.owner(SET_POWER, &off_from_parent, parent_p);
    assert!(!r_pow_rep.changed && !r_pow_rep.effective);

    // Compound Grant carrying a role (`roles::MEMBER` + `bp`) scoped to Child, switched off at Vault.
    let g_role = vault.give_of_kind(
        holder_bob,
        Some(roles::MEMBER),
        &[bp.clone()],
        Reach::At(child_p),
        GrantKind::Ordinary,
    );
    let who_role_before =
        assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert!(
        who_role_before.acts[0]
            .holders
            .iter()
            .any(|h| h.holder == holder_bob)
    );

    let off_from_vault = SetPowerArgs {
        verb: verbs::OFFER_MAKE,
        target: SwitchTarget::Holder(holder_bob),
        reach: Reach::Vault,
        desired: DesiredPower::Off,
        observed: vec![SourceRef::Grant(g_role)],
    };
    let r_role: SetPowerAnswer = vault.owner(SET_POWER, &off_from_vault, log_place());
    assert!(r_role.changed && !r_role.effective);

    let standing_role = vault
        .standing_grants()
        .into_iter()
        .find(|g| g.id == g_role)
        .expect("compound role Grant must stay standing after narrowing");
    assert_eq!(standing_role.role, Some(roles::MEMBER));
    assert!(
        standing_role
            .narrowings
            .iter()
            .any(|n| n.at == Reach::At(child_p) && n.removes.contains(&bp))
    );
    let who_role_after =
        assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert_eq!(who_role_after.acts[0].holders.len(), 1);
    let r_role_rep: SetPowerAnswer = vault.owner(SET_POWER, &off_from_vault, log_place());
    assert!(!r_role_rep.changed && !r_role_rep.effective);

    vault.reopen();
    let reopened = assert_who_may_matches_judgements(&mut vault, child_p, &[owner, holder_bob]);
    assert_eq!(reopened.acts[0].holders.len(), 1);
}
