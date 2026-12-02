//! The owner's ruling ERASE-WAIT (2 Dec 2026): with two or more Owners an erase or a vault's delete goes on its
//! ordinary confirm; the wait is the Setting `checkin.veto_window_ms`, off by default.

use super::*;

/// The default of the key, as its declaration gives it to every vault.
fn default_window() -> u64 {
    let decl = setting_keys().into_iter().find(|k| k.name == keys::VETO_WINDOW_MS).expect("Check-in declares the window");
    u64::try_from(decl.default.as_int().expect("a length")).expect("not below 0")
}

/// With two Owners and the window at its default: the Owner's own erase and vault delete ask his own proof and no
/// window, and a Deputy's erase asks the ladder and no window; nothing is put to the other Owners.
#[test]
fn with_two_owners_and_the_default_window_an_erase_asks_its_confirm_and_no_wait() {
    assert_eq!(default_window(), 0, "the wait is off by default");
    let classes_decl = act_classes();
    for (class, effect) in [(classes::ERASE, effects::ERASE), (classes::VAULT_DELETE, effects::VAULT_DELETE)] {
        let a = act(class.clone(), &[effect], Undo::OneWay);
        let decl = classes_decl.iter().find(|c| c.class == class);
        for who in [actor("owner1", PersonKind::Human, roles::OWNER), actor("dep", PersonKind::Agent, roles::DEPUTY)] {
            let input = DecideIn { act: &a, actor: &who, power: &yes(), mode: &mode_in(Mode::AlwaysAsk), class: decl, standing: None, model: None, live_owners: 2, veto_window_ms: default_window() };
            let Decision::Ask(plan) = decide_with_guards(&input, &Guards::default()) else { panic!("an erase is confirmed") };
            let to = if who.is_owner { AskTo::OwnProof(who.person) } else { AskTo::Ladder };
            assert_eq!((plan.to, plan.proof.window_ms, plan.proof.answer.is_some()), (to, None, true), "{class}: its confirm, no window");
        }
    }
}
