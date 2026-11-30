//! CK21: the list of open asks, from one view.

use super::*;

/// Every waiting ask the person was reached on is listed, a held one beside an open one, and no
/// closed one; a person on a rung not yet reached sees only the ask whose ladder was used up.
#[test]
fn the_list_of_open_asks_holds_a_held_ask_beside_an_open_one() {
    let mut v = Vault::new();
    let plan = ladder_plan(Mode::AlwaysAsk, Silence::Hold);
    let held = |n: &str| Act { held_act: id(n), ..act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent) };
    let mut open_one = |n: &str| v.open(&plan, &held(n), &asker("agent"), two_rungs(), 0);
    let (waits, used_up, closed) = (open_one("waits"), open_one("used-up"), open_one("closed"));
    for now in [1_000, 2_000] {
        v.apply(on_due(&v.view(), used_up, &here(now)).unwrap()).unwrap();
    }
    v.apply(withdraw(&v.view(), closed, WithdrawReason::RunCancelled, &here(3)).unwrap()).unwrap();
    let listed = |name: &str| open_asks(&v.view(), person(name)).into_iter().map(|a| (a.id, a.state)).collect::<BTreeMap<_, _>>();
    assert_eq!(listed("holder1"), [(waits, AskState::Open), (used_up, AskState::Held)].into_iter().collect());
    assert_eq!(listed("owner1"), [(used_up, AskState::Held)].into_iter().collect());
}
