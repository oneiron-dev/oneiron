//! The four verbs about pacts are the Owner's, each opened by its own key; and a pact's signed act by another person
//! counts only for what the key opens: the end from this side and the re-signing of a pact its signer knew.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::GuestPower::{Propose, Read};
use core_decls::grant::{PactEndKind, PactEnding, PactId, PactState, PactTerms, powers};
use core_gate::core_body::part_b::grant_hosted_guests::HOSTED_GUESTS;
use core_gate::core_body::part_b::grant_pact_disconnect::PACT_DISCONNECT;
use core_gate::core_body::part_b::grant_pact_scoped::PACT_SCOPED;
use core_gate::core_body::part_b::words::OWNERS_ONLY;
use core_gate::open::vault_place;
use core_grant::fold::{GuestTakeBack, PactEnd, act_kinds};
use core_grant::pact::{PactEndV2, PactSignedTerms};
use core_grant::words::*;
use core_vault::{Verdict, log};
use laboratory::*;

const PACT_RESIGN: Name = Name::new("grant.pact_resign");

fn agreed(home: &Lab, peer: &Lab, tag: &str, epoch: u64) -> PactTerms {
    let mut terms = terms(home, peer, epoch, world("ours"), &[Read, Propose]);
    terms.opening = id(tag);
    terms
}

/// One more standing pact, and the terms that re-sign it.
fn pact(home: &mut Lab, peer: &Lab) -> (PactId, PactSignedTerms) {
    let tag = format!("pact {}", home.clock);
    let first = agreed(home, peer, &tag, 1);
    let pact = home.match_pact(peer, &first);
    home.give_guest(pact, peer, world("ours"), &[Read]);
    (
        pact,
        signed_by_both(home, peer, &agreed(home, peer, &tag, 2)),
    )
}

#[test]
fn owner_key_pacts() {
    let (mut home, peer) = (Lab::rooted(), Lab::rooted());
    let (standing, _) = pact(&mut home, &peer);
    let reads = Closed::Says(vec![0]);
    home.opens_by_its_key(
        (&HOSTED_GUESTS, &HOSTED_GUESTS, &PACT_SCOPED),
        reads.clone(),
        |_| (),
    );
    home.opens_by_its_key((&PACT_SCOPED, &powers::READ, &HOSTED_GUESTS), reads, |_| {
        standing
    });
    let writes = Closed::Refused(OWNERS_ONLY);
    home.opens_by_its_key(
        (&PACT_DISCONNECT, &PACT_DISCONNECT, &PACT_RESIGN),
        writes.clone(),
        |home| pact(home, &peer).0,
    );
    home.opens_by_its_key(
        (&PACT_RESIGN, &PACT_RESIGN, &PACT_DISCONNECT),
        writes,
        |home| pact(home, &peer).1,
    );
}

#[test]
fn opening_signal_pacts() {
    let (mut home, peer) = (Lab::rooted(), Lab::rooted());
    let (known, wider) = pact(&mut home, &peer);
    let unknown = signed_by_both(&home, &peer, &agreed(&home, &peer, "unknown", 2));
    let ends = [known, unknown.terms.pact_id()];
    home.is_refused_before_it_waits(&PACT_DISCONNECT, &PACT_DISCONNECT, vault_place(), &ends);
    let widens = [wider, unknown];
    home.is_refused_before_it_waits(&PACT_RESIGN, &PACT_RESIGN, vault_place(), &widens);
}

#[test]
fn a_pacts_act_by_another_counts_only_for_what_the_key_opens() {
    let (mut home, peer) = (Lab::rooted(), Lab::rooted());
    let [mina, nils] =
        ["Mina", "Nils"].map(|who| home.let_in(who, &[PACT_DISCONNECT, PACT_RESIGN]));
    let tessa = home.let_in("Tessa", &[powers::READ]);
    let (first, wider) = pact(&mut home, &peer);
    let ending = |pact, kind| {
        let ending = PactEnding { pact, kind };
        encode(&PactEndV2 {
            peer_vault: peer.party().vault,
            ending,
            proof: None,
        })
    };
    let leave = |pact| {
        (
            act_kinds::PACT_END_V2,
            ending(pact, PactEndKind::Disconnect),
        )
    };
    let resign = (act_kinds::PACT_RESIGN, encode(&wider));
    let closed = log::heads(&home.rows());
    home.give_role(mina.holder(), core_decls::grant::roles::MEMBER);
    home.open_to_all(&PACT_DISCONNECT, true);
    home.open_to_all(&PACT_RESIGN, true);
    let opened = log::heads(&home.rows());
    let (later, later_wider) = pact(&mut home, &peer);

    // a pact its signer did not know when they signed
    for (kind, payload) in [leave(later), (act_kinds::PACT_RESIGN, encode(&later_wider))] {
        let act = home.sign(&nils, kind, payload, Some(opened.clone()));
        assert!(matches!(home.receive(act), Verdict::CountsForNothing(_)));
    }

    let new = signed_by_both(&home, &peer, &agreed(&home, &peer, "new", 1));
    let grant = *home
        .gate
        .folded
        .grant
        .pact(&first)
        .unwrap()
        .guests
        .keys()
        .next()
        .unwrap();
    let nothing = |word| Verdict::CountsForNothing(word);
    let nowhere = PactId::of(&[b"no such pact"]);
    for (who, (kind, payload), parents, verdict) in [
        // signed before the key was open, or by one without the verb's own power
        (&mina, leave(first), Some(&closed), nothing(OWNER_ONLY)),
        (&mina, resign.clone(), Some(&closed), nothing(OWNER_ONLY)),
        (&tessa, leave(first), None, nothing(OWNER_ONLY)),
        (&tessa, resign.clone(), None, nothing(OWNER_ONLY)),
        (&mina, leave(nowhere), None, nothing(UNKNOWN_PACT)),
        // the other moves of a pact stay the Owner's
        (
            &mina,
            (act_kinds::PACT_OFFER, encode(&offer(&peer, &new.terms))),
            None,
            nothing(OWNER_ONLY),
        ),
        (
            &mina,
            (act_kinds::PACT_MATCH, encode(&new)),
            None,
            nothing(OWNER_ONLY),
        ),
        (
            &mina,
            (act_kinds::PACT_END_V2, ending(first, PactEndKind::Dissolve)),
            None,
            nothing(OWNER_ONLY),
        ),
        // what the key opens
        (&mina, resign, None, Verdict::Counted),
        // and it makes nobody the maker of the pact
        (
            &mina,
            (act_kinds::PACT_END, encode(&PactEnd { pact: first })),
            None,
            nothing(NOT_YOURS_TO_TAKE_BACK),
        ),
        (
            &mina,
            (
                act_kinds::GUEST_TAKE_BACK,
                encode(&GuestTakeBack { pact: first, grant }),
            ),
            None,
            nothing(NOT_YOURS_TO_TAKE_BACK),
        ),
        (&mina, leave(first), None, Verdict::Proved),
    ] {
        let act = home.sign(who, kind.clone(), payload, parents.cloned());
        assert_eq!(home.receive(act), verdict, "{kind}");
    }
    home.open_to_all(&PACT_DISCONNECT, false);
    home.open_to_all(&PACT_RESIGN, false);
    let home = home.reopen();
    let view = |pact| home.gate.folded.grant.pact_view(&pact).unwrap();
    assert_eq!(
        (view(first).state, view(first).epoch),
        (PactState::Disconnected, 2)
    );
    assert_eq!((view(later).state, view(later).epoch), (PactState::Live, 1));
}
