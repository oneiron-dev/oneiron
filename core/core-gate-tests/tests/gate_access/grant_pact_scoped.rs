//! `grant.pact_scoped` shows the Owner one pact: the signed ceiling, the shares in force and the offers that wait,
//! each apart. To anybody else the pact is unknown, whatever Grant they hold.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::GuestPower::{Propose, Read};
use core_decls::grant::{PactEndKind, PactEnding, PactId, PactState, PactView, powers};
use core_gate::core_body::part_b::grant_pact_scoped::PACT_SCOPED;
use core_grant::act_kinds;
use core_grant::pact::{PactEndV2, PactNarrow};
use laboratory::*;

fn seen<'a>(lab: &mut Lab, who: impl Into<Option<&'a Device>>, pact: PactId) -> Option<PactView> {
    lab.read(who, PACT_SCOPED, &pact)
}

#[test]
fn grant_pact_scoped() {
    let (mut home, peer) = (Lab::rooted(), Lab::rooted());
    let peer_vault = peer.party().vault;
    let make = |home: &Lab, epoch, powers: &[_]| terms(home, &peer, epoch, world("ours"), powers);
    let ceiling = make(&home, 1, &[Read, Propose]);
    let narrowed = make(&home, 1, &[Read]);
    let offered = make(&home, 2, &[Propose]);
    let pact = ceiling.pact_id();

    home.owner_signs(act_kinds::PACT_OFFER, &offer(&peer, &ceiling));
    let view = seen(&mut home, OWNER, pact).unwrap();
    assert_eq!((view.state, view.epoch), (PactState::Offered, 0));
    assert_eq!((view.in_force, view.offered), (None, vec![ceiling.clone()]));

    home.match_pact(&peer, &ceiling);
    let narrow = PactNarrow {
        peer_vault,
        terms: narrowed.clone(),
        proof: None,
    };
    home.owner_signs(act_kinds::PACT_NARROW, &narrow);
    home.owner_signs(act_kinds::PACT_OFFER, &offer(&peer, &offered));
    let view = seen(&mut home, OWNER, pact).unwrap();
    assert_eq!((view.state, view.epoch), (PactState::Live, 1));
    assert_eq!(view.ceiling, Some(ceiling));
    assert_eq!(view.in_force, Some(narrowed.clone()));
    assert_eq!(view.offered, vec![offered]);

    let reader = home.let_in("Reader", &[powers::READ, PACT_SCOPED]);
    assert_eq!(seen(&mut home, &reader, pact), None);
    let unknown = PactId::of(&[b"unknown"]);
    assert_eq!(seen(&mut home, OWNER, unknown), None);

    // Two matches of one epoch suspend the pact; an end outranks both.
    home.match_pact(&peer, &narrowed);
    let view = seen(&mut home, OWNER, pact).unwrap();
    assert_eq!((view.state, view.in_force), (PactState::Suspended, None));
    let kind = PactEndKind::Disconnect;
    let end = PactEndV2 {
        peer_vault,
        ending: PactEnding { pact, kind },
        proof: None,
    };
    home.owner_signs(act_kinds::PACT_END_V2, &end);
    let view = seen(&mut home, OWNER, pact).unwrap();
    assert_eq!((view.state, view.in_force), (PactState::Disconnected, None));
}
