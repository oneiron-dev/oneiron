//! CK27, CK22: what an ask discloses, and to whom.

use super::*;

/// A notice goes to the people of the rung the ask stands on and to nobody else: a rung not reached
/// yet is told nothing, and a rung the ask left is not told again. It carries the ask's id, its
/// class and the fingerprint of the effect, and nothing of the act's input.
#[test]
fn a_notice_tells_only_the_rung_the_ask_stands_on() {
    let mut v = Vault::new();
    let a = act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    let ask = v.open(&ladder_plan(Mode::AlwaysAsk, Silence::Hold), &a, &asker("agent"), two_rungs(), 0);
    let first = notice(&v.view(), ask).expect("an open ask owes a notice");
    assert_eq!(first, port::Notice { ask, to: vec![person("holder1"), person("holder2")], rung: 0, class: a.class.clone(), effect: a.effect, held: false });
    assert!(open_asks(&v.view(), person("owner1")).is_empty(), "a rung not reached lists nothing");
    v.apply(on_due(&v.view(), ask, &here(1_000)).unwrap()).unwrap();
    assert_eq!(notice(&v.view(), ask).map(|n| (n.to, n.rung)), Some((vec![person("owner1")], 1)));
    v.apply(answer(&v.view(), &given(ask, "owner1", Reply::Deny), &live(), &here(1_500)).unwrap().batch).unwrap();
    assert_eq!(notice(&v.view(), ask), None, "a settled ask tells nobody");
}
