//! `grant.pact_disconnect`: the Owner signs one end alone, and both shares and every guest's authority stop with it.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::GuestPower::Read;
use core_decls::grant::{PactId, PactState};
use core_gate::core_body::part_b::grant_pact_disconnect::PACT_DISCONNECT;
use core_grant::pact::PactEndV2;
use core_grant::{GrantState, act_kinds, words};
use core_vault::log;
use laboratory::*;

#[test]
fn grant_pact_disconnect() {
    let (mut home, peer) = (Lab::rooted(), Lab::rooted());
    let place = world("ours");
    let agreed = terms(&home, &peer, 1, place, &[Read]);
    let pact = home.match_pact(&peer, &agreed);
    let grant = home.give_guest(pact, &peer, place, &[Read]);
    assert_eq!(home.guest_may(pact, &peer, Read, place), Ok(()));

    let unknown = PactId::of(&[b"unknown"]);
    let refusal = refused(home.call(OWNER, PACT_DISCONNECT, &unknown));
    assert_eq!(refusal.word, words::UNKNOWN_PACT);

    let receipt = home.owner(PACT_DISCONNECT, &pact);
    let act = log::act(&home.rows(), &receipt.acts[0]).unwrap();
    assert_eq!(act.body.kind, act_kinds::PACT_END_V2);
    let end: PactEndV2 = decode(&act.body.payload);
    assert_eq!((end.peer_vault, end.proof), (peer.party().vault, None));
    let grants = &home.gate.folded.grant;
    let view = grants.pact_view(&pact).unwrap();
    assert_eq!((view.state, view.in_force), (PactState::Disconnected, None));
    let guests = &grants.pact(&pact).unwrap().guests;
    assert_eq!(guests[&grant].state, GrantState::Ended);
    let may = home.guest_may(pact, &peer, Read, place);
    assert_eq!(may, Err(words::PACT_NOT_STANDING));
}
