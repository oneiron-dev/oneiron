//! `decide`, the call the Gate makes until it reads the guard switches (the stand-in mark on `decide`).

use super::*;

/// The door the Gate still calls: for every guarded effect and both kinds of actor it decides as
/// `decide_with_guards` does with every guard but erase switched off and no guard granted. So an
/// Owner's erase is held for his own confirm, his other guarded acts go, and anyone else asks.
#[test]
fn the_gates_stand_in_decides_as_the_design_does_with_every_guard_but_erase_off() {
    let off: BTreeSet<GuardedEffect> = GuardedEffect::ALL.into_iter().filter(|g| *g != GuardedEffect::Erase).collect();
    let stand_in = Guards { off, granted: BTreeSet::new() };
    let classes = act_classes();
    for g in GuardedEffect::ALL {
        for who in [actor("owner", PersonKind::Human, roles::OWNER), actor("deputy", PersonKind::Human, roles::DEPUTY)] {
            let a = act(classes::REVERSIBLE_WORK, &[g.name()], Undo::OneWay);
            let (power, mode) = (yes(), mode_in(Mode::NeverAsk));
            let input = DecideIn { act: &a, actor: &who, power: &power, mode: &mode, class: classes.iter().find(|c| c.class == a.class), standing: None, model: None, live_owners: 1, veto_window_ms: 7 * DAY_MS as u64 };
            let d = decide(&input);
            assert_eq!(d, decide_with_guards(&input, &stand_in));
            if g.switch_key().is_none() {
                // An agent's widening of a world has no switch, and for a person it is no guarded act.
                continue;
            }
            match (who.is_owner, g) {
                (true, GuardedEffect::Erase) => assert!(matches!(d, Decision::Ask(p) if p.to == AskTo::OwnProof(who.person))),
                (true, _) => assert_eq!(d, Decision::Go(GoBasis::GuardOff(vec![g]))),
                (false, _) => assert!(matches!(d, Decision::Ask(p) if p.to == AskTo::Ladder)),
            }
        }
    }
}
