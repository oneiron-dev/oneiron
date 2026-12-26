//! `grant.pact_resign`: a standing pact is widened only by terms of a later epoch that both Owners signed as they are.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::GuestPower::{Propose, Read};
use core_grant::act_kinds;
use core_grant::fold::PactEnd;
use core_grant::pact::PactSignedTerms;
use core_grant::words::*;
use laboratory::*;

const RESIGN: Name = Name::new("grant.pact_resign");

/// The re-signing is refused with this word and no pact changes.
#[track_caller]
fn not_taken(home: &mut Lab, signed: &PactSignedTerms, word: Name) {
    let before = home.gate.folded.grant.clone();
    assert_eq!(refused(home.call(OWNER, RESIGN, signed)).word, word);
    assert_eq!(home.gate.folded.grant, before);
}

#[test]
fn grant_pact_resign() {
    let (mut home, peer) = (Lab::rooted(), Lab::rooted());
    let place = world("ours");
    let agreed = |home: &Lab, epoch, powers: &[_]| {
        signed_by_both(home, &peer, &terms(home, &peer, epoch, place, powers))
    };
    let first = agreed(&home, 1, &[Read]);
    let wider = agreed(&home, 2, &[Read, Propose]);
    not_taken(&mut home, &wider, UNKNOWN_PACT);
    home.owner_signs(act_kinds::PACT_OFFER, &offer(&peer, &wider.terms));
    not_taken(&mut home, &wider, PACT_NOT_STANDING);

    let pact = home.match_pact(&peer, &first.terms);
    home.give_guest(pact, &peer, place, &[Read, Propose]);
    let may_propose = |home: &Lab| home.guest_may(pact, &peer, Propose, place);
    assert_eq!(may_propose(&home), Err(GUEST_NEVER_WIDENS));

    let mut wrong_peer = wider.clone();
    wrong_peer.peer_vault = home.party().vault;
    not_taken(&mut home, &wrong_peer, PACT_TERMS_MALFORMED);
    let narrower = agreed(&home, 2, &[Read]);
    for (side, other) in [(0, &first), (1, &narrower)] {
        let mut reused = wider.clone();
        reused.proofs[side] = other.proofs[side].clone();
        not_taken(&mut home, &reused, PACT_PROOF_INVALID);
    }

    home.owner(RESIGN, &wider);
    assert_eq!(may_propose(&home), Ok(()));
    for not_later in [&narrower, &first] {
        not_taken(&mut home, not_later, PACT_TERMS_MALFORMED);
    }
    let view = home.gate.folded.grant.pact_view(&pact).unwrap();
    assert_eq!((view.epoch, view.in_force), (2, Some(wider.terms)));

    home.owner_signs(act_kinds::PACT_END, &PactEnd { pact });
    let third = agreed(&home, 3, &[Read, Propose]);
    not_taken(&mut home, &third, PACT_NOT_STANDING);
}
