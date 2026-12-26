// PORTED FROM the old engine's bypass.rs and bypass_lifecycle.rs (crates/oneiron/src, the folder of the standing yes) @ fc850abbb26: the cases, as properties
//! The standing yes (card T10): a Grant of the Owner's that names a guard. Check-in keeps no row and
//! no lifetime for it: the Gate hands the guards such a Grant names in `Guards.granted`, call by call.

use super::*;

fn decide_as(a: &Act, who: &Actor, power: &Verdict, owners: usize, guards: &Guards) -> Decision {
    // The mode handed in is the loosest and the model is sure: nothing but the Grant may open a guarded act.
    decide_under(a, who, power, &mode_in(Mode::NeverAsk), Some(port::Sureness::Sure), owners, guards)
}
fn granted(guards: &[GuardedEffect]) -> Guards {
    Guards { off: BTreeSet::new(), granted: guards.iter().copied().collect() }
}
fn asks_the_ladder(d: &Decision) -> bool {
    matches!(d, Decision::Ask(p) if p.to == AskTo::Ladder && p.mode == Mode::AlwaysAsk)
}

#[test]
fn a_standing_yes_is_a_grant_that_names_the_guard_and_covers_nothing_else() {
    let deputy = actor("deputy", PersonKind::Human, roles::DEPUTY);
    let effects = GuardedEffect::ALL.map(GuardedEffect::name);
    let all = act(classes::REVERSIBLE_WORK, &effects, Undo::OneWay);
    let switched: Vec<_> = all.guarded(deputy.kind).into_iter().collect();
    for (n, g) in switched.iter().copied().enumerate() {
        let other = switched[(n + 1) % switched.len()];
        let a = act(classes::REVERSIBLE_WORK, &[g.name()], Undo::OneWay);
        // Nothing makes one by default, and a Grant that names another guard covers nothing here.
        assert!(asks_the_ladder(&decide_as(&a, &deputy, &yes(), 1, &Guards::default())));
        assert!(asks_the_ladder(&decide_as(&a, &deputy, &yes(), 1, &granted(&[other]))));
        // Under the Grant the act goes, and the go names the guard it went under (the receipt's "bypassed").
        assert_eq!(decide_as(&a, &deputy, &yes(), 1, &granted(&[g])), Decision::Go(GoBasis::GuardGranted(vec![g])));
        // An act that reaches a second guard needs that one named too.
        let both = act(classes::REVERSIBLE_WORK, &[g.name(), other.name()], Undo::OneWay);
        assert!(asks_the_ladder(&decide_as(&both, &deputy, &yes(), 1, &granted(&[g]))));
        // It supplies no power (CK-7), and it never skips the other Owners' window.
        let no = Verdict::No(Refusal::new(words::NO_SUCH_ASK, "no Grant gives the power"));
        assert!(matches!(decide_as(&a, &deputy, &no, 1, &granted(&[g])), Decision::Refuse(_)));
        if matches!(g, GuardedEffect::VaultDelete | GuardedEffect::Erase) {
            let with_two = decide_as(&a, &deputy, &yes(), 2, &granted(&[g]));
            assert!(matches!(with_two, Decision::Ask(p) if p.to == AskTo::OtherOwners && p.proof.answer.is_none() && p.proof.window_ms.is_some()));
        }
        // Taken back, the same act asks again at the next call: the lifetime is the Grant's alone.
        assert!(asks_the_ladder(&decide_as(&a, &deputy, &yes(), 1, &granted(&[]))));
    }
    // An agent also reaches the widening guard. Its Grant covers that effect alone.
    let agent = actor("agent", PersonKind::Agent, roles::DEPUTY);
    let guard = GuardedEffect::WorldWideningByAgent;
    let widening = act(classes::REVERSIBLE_WORK, &[effects::WORLD_WIDENING], Undo::OneWay);
    let covered = granted(&[guard]);
    assert_eq!(
        decide_as(&widening, &agent, &yes(), 1, &covered),
        Decision::Go(GoBasis::GuardGranted(vec![guard]))
    );
    let both = act(classes::ERASE, &[effects::WORLD_WIDENING, effects::ERASE], Undo::OneWay);
    assert!(asks_the_ladder(&decide_as(&both, &agent, &yes(), 1, &covered)));
    let erase_only = granted(&[GuardedEffect::Erase]);
    assert!(matches!(
        decide_as(&both, &agent, &yes(), 1, &erase_only),
        Decision::Ask(p) if p.to == AskTo::Affected
    ));
    // Check-in stores nothing for a standing yes: its rows are the ask, an answer passed on, a mode row, and a
    // person's sudo mode (card T23-FIRST-KEY), and the activity entry of an erase (the ruling ERASE-WAIT).
    assert_eq!(kinds().len(), 6);
}
