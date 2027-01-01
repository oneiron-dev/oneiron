use super::*;

#[test]
fn a_standing_yes_is_a_grant_that_names_the_guard_and_covers_nothing_else() {
    use GuardedEffect::*;
    let deputy = actor("deputy", PersonKind::Human, roles::DEPUTY);
    let agent = actor("agent", PersonKind::Agent, roles::DEPUTY);
    let decide = |a: &Act, who: &Actor, power: &Verdict, owners, granted: &[GuardedEffect]| {
        let guards = Guards { granted: granted.iter().copied().collect(), ..Guards::default() };
        decide_under(a, who, power, &mode_in(Mode::NeverAsk), Some(port::Sureness::Sure), owners, &guards)
    };
    let yes = yes();
    let missing = Refusal::new(words::NO_SUCH_ASK, "no Grant gives the power");
    let no = Verdict::No(missing.clone());
    let human_guards = [
        SignAsVault, VaultDelete, Erase, OwnershipTransfer, KeysOrRecoveryChange,
        SecurityControlOff, SecretsOutInBulk, ProtectedRefMoveOrDelete,
    ];
    let work = |effects: &[Name]| act(classes::REVERSIBLE_WORK, effects, Undo::OneWay);
    let all = work(&GuardedEffect::ALL.map(GuardedEffect::name));
    assert_eq!(all.guarded(deputy.kind), human_guards.into());
    assert_eq!(all.guarded(agent.kind), GuardedEffect::ALL.into());
    for guard in human_guards {
        let one = work(&[guard.name()]);
        asked(decide(&one, &deputy, &yes, 1, &[]), AskTo::Ladder, Mode::AlwaysAsk);
        for other in human_guards.into_iter().filter(|g| *g != guard) {
            let both = work(&[guard.name(), other.name()]);
            asked(decide(&one, &deputy, &yes, 1, &[other]), AskTo::Ladder, Mode::AlwaysAsk);
            asked(decide(&both, &deputy, &yes, 1, &[guard]), AskTo::Ladder, Mode::AlwaysAsk);
        }
        let expected = Decision::Go(GoBasis::GuardGranted(vec![guard]));
        assert_eq!(decide(&one, &deputy, &yes, 1, &[guard]), expected);
        assert_eq!(decide(&one, &deputy, &no, 1, &[guard]), Decision::Refuse(missing.clone()));
        if matches!(guard, VaultDelete | Erase) {
            let held = decide(&one, &deputy, &yes, 2, &[guard]);
            let plan = asked(held, AskTo::OtherOwners, Mode::AlwaysAsk);
            assert_eq!((plan.proof.answer, plan.proof.window_ms), (None, Some(7 * DAY_MS as u64)));
        }
        asked(decide(&one, &deputy, &yes, 1, &[]), AskTo::Ladder, Mode::AlwaysAsk);
    }
    let grant = [WorldWideningByAgent];
    let wide = work(&[effects::WORLD_WIDENING]);
    assert_eq!(decide(&wide, &agent, &yes, 1, &grant), Decision::Go(GoBasis::GuardGranted(grant.to_vec())));
    let both = act(classes::ERASE, &[effects::WORLD_WIDENING, effects::ERASE], Undo::OneWay);
    asked(decide(&both, &agent, &yes, 1, &grant), AskTo::Ladder, Mode::AlwaysAsk);
    asked(decide(&both, &agent, &yes, 1, &[Erase]), AskTo::Affected, Mode::AlwaysAsk);
    assert_eq!(kinds().len(), 6);
}
