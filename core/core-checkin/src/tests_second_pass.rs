use super::*;
use core_decls::setting::{AbsentEnd, SetBy, Value};
use core_setting::Direction;

fn erase() -> Act {
    act(classes::ERASE, &[effects::ERASE], Undo::OneWay)
}

#[test]
fn the_quorum_and_an_agent_rungs_wait_are_settings() {
    let decls = setting_keys();
    let setting = |key| decls.iter().find(|d| d.name == key).expect("declared setting");
    assert_eq!(setting(keys::QUORUM_HOLDERS).default, Value::Int(0));
    let wait = setting(keys::AGENT_RUNG_WAIT_MS);
    assert_eq!((&wait.default, wait.absent), (&Value::Int(600_000), Some(AbsentEnd::Loosest)));
    assert_eq!(agent_rung_wait_of(&wait.default), Some(600_000));

    let a = send("1");
    let candidates = [
        candidate("bot", PersonKind::Agent, roles::OWNER),
        candidate("parent1", PersonKind::Human, roles::OWNER),
    ].into();
    let values = LadderValues {
        owners: vec![person("parent1")],
        spawn_parent: Some(SpawnParent {
            agent: person("kid").0, parent: person("bot").0, work: WorkId(id("work")),
        }),
        ..ladder_values(&candidates)
    };
    let expected = |agent_ms| [
        rung(RungKind::Grantor, "bot", agent_ms),
        rung(RungKind::Owners, "parent1", Some(1_000)),
    ];
    let never = BTreeSet::new();
    let rows = ModeRows::default();
    let defaults = shipped_role_defaults();
    let chain = chain_of("p1", None);
    for (value, agent_ms) in [(Value::Absent, None), (Value::Int(50), Some(50))] {
        assert_eq!(agent_rung_wait_of(&value), agent_ms);
        let waits = RungWaits { person_ms: 1_000, agent_ms };
        let l = ladder_with_waits(AskTo::Ladder, &values, &a, &never, &rows, &defaults, &chain, waits);
        assert_eq!(l.rungs, expected(agent_ms));
    }
    let same = ladder(AskTo::Ladder, &values, &a, &never, &rows, &defaults, &chain, 1_000);
    assert_eq!(same.rungs, expected(Some(1_000)));
}

#[test]
fn quorum_holders_populates_ladder_and_affected_plans() {
    for (value, expected) in [
        (Value::Int(0), None),
        (Value::Int(1), None),
        (Value::Int(2), Some(2)),
        (Value::Int(3), Some(3)),
        (Value::Int(i64::MAX), Some(u32::MAX)),
        (Value::Int(-1), Some(u32::MAX)),
        (Value::Bool(false), Some(u32::MAX)),
        (Value::Absent, Some(u32::MAX)),
    ] {
        assert_eq!(quorum_of(&value), expected, "{value:?}");
    }
    assert_eq!(quorum_of_int(None), Some(u32::MAX));
    assert_eq!(quorum_of_int(Some(-5)), Some(u32::MAX));
    assert_eq!(quorum_of_int(Some(0)), None);
    assert_eq!(quorum_of_int(Some(1)), None);
    assert_eq!(quorum_of_int(Some(2)), Some(2));

    let agent = actor("agent", PersonKind::Agent, roles::DEPUTY);
    let owner = actor("owner", PersonKind::Human, roles::OWNER);
    let work = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    let widening = widening(classes::MEMBER_ADD, Undo::Undoable);
    let own = |standing_yes| Act {
        own_data: Some(OwnData { about: owner.person, standing_yes }),
        ..work.clone()
    };
    let power = yes();
    let mode = mode_in(Mode::AlwaysAsk);
    let base = input(&work, &agent, &power, &mode, &[]);
    let guards = Guards::default();
    let expect = |decision: Decision, to, quorum| {
        let Decision::Ask(plan) = decision else { panic!("expected {to:?} ask, got {decision:?}") };
        assert_eq!((plan.to, plan.proof.quorum), (to, quorum));
        plan.proof.window_ms
    };
    for (act, actor, to, multi) in [
        (&work, &agent, AskTo::Ladder, true),
        (&widening, &agent, AskTo::Affected, true),
        (&own(false), &agent, AskTo::OwnData(owner.person), false),
        (&erase(), &owner, AskTo::OwnProof(owner.person), false),
    ] {
        for quorum_holders in [None, Some(0), Some(1), Some(2)] {
            let case = DecideIn { act, actor, quorum_holders, ..base };
            let expected = (multi && quorum_holders == Some(2)).then_some(2);
            expect(decide_with_guards(&case, &guards), to, expected);
        }
    }
    let read = Act { reads_only: true, ..work.clone() };
    let read_case = DecideIn { act: &read, quorum_holders: Some(2), ..base };
    assert_eq!(decide_with_guards(&read_case, &guards), Decision::Go(GoBasis::Read));
    assert_eq!(ask_the_payer(owner.person, None).proof.quorum, None);

    let guest = ContributorSubject {
        person: person("guest"),
        kind: ContributorKind::Human,
        mode: Mode::AlwaysAsk,
        rate_exceeded: false,
        spend_exceeded: false,
    };
    let mut granted_erase = Guards::default();
    granted_erase.granted.insert(GuardedEffect::Erase);
    for (act_case, expected_window) in [(&work, None), (&erase(), Some(100))] {
        let up_in = DecideIn {
            act: act_case,
            mode: &mode_in(Mode::NeverAsk),
            live_owners: 2,
            veto_window_ms: 100,
            quorum_holders: Some(3),
            ..base
        };
        let automatic = decide_with_guards(&up_in, &granted_erase);
        let proposal = decide::require_proposal_ask(&up_in, automatic);
        let (contributed, _) = decide_with_contributors(
            &up_in,
            &granted_erase,
            ContributorBasis::Contributors,
            false,
            std::slice::from_ref(&guest),
        );
        for decision in [proposal, contributed] {
            assert_eq!(expect(decision, AskTo::Ladder, Some(3)), expected_window);
        }
    }

    let own_case = DecideIn { act: &own(true), quorum_holders: Some(3), ..base };
    let proposal = decide::require_proposal_ask(&own_case, Decision::Go(GoBasis::OwnDataYes));
    expect(proposal, AskTo::OwnData(owner.person), None);
    let mut existing = ladder_plan(Mode::AskWhenUnsure, Silence::GoAheadWithUndo);
    existing.proof.quorum = Some(4);
    let preserved = decide::require_proposal_ask(&base, Decision::Ask(existing));
    expect(preserved, AskTo::Ladder, Some(4));
}

fn decide_guarded(act: &Act, actor: &Actor, owners: usize, guards: &Guards) -> Decision {
    decide_under(act, actor, &yes(), &mode_in(Mode::NeverAsk), None, owners, guards)
}

// Guards against a guard-off erase skipping the other owners' veto window.
#[test]
fn a_guard_switched_off_never_skips_the_veto_window_for_an_erase() {
    let owner1 = actor("owner1", PersonKind::Human, roles::OWNER);
    let off = Guards { off: [GuardedEffect::Erase].into_iter().collect(), granted: BTreeSet::new() };
    assert_eq!(decide_guarded(&erase(), &owner1, 1, &off), Decision::Go(GoBasis::GuardOff(vec![GuardedEffect::Erase])));
    let Decision::Ask(plan) = decide_guarded(&erase(), &owner1, 2, &off) else { panic!("the veto window still runs") };
    assert_eq!((plan.to, plan.proof.answer, plan.proof.window_ms), (AskTo::OtherOwners, None, Some(7 * DAY_MS as u64)));
}

// Guards against a risky change that cannot be compared landing with no ask.
#[test]
fn a_risky_setting_change_that_cannot_be_compared_reaches_the_guarded_effect() {
    let off: BTreeSet<Name> = [effects::SECURITY_CONTROL_OFF].into_iter().collect();
    assert_eq!(setting_change_reaches(SetBy::Risky, Direction::CannotCompare), off);
    assert_eq!(setting_change_reaches(SetBy::Risky, Direction::Loosens), off);
    assert!(setting_change_reaches(SetBy::Risky, Direction::Tightens).is_empty(), "tightening is free");
    assert!(setting_change_reaches(SetBy::Normal, Direction::CannotCompare).is_empty(), "a normal key is no security control");
}
