//! Another person's move of a pact, under an opening of the Owner's, is judged by the pact its signer knew: ended,
//! suspended or never seen by them it is refused; and moves made without knowing of each other come to the same pact
//! in whatever order they arrive.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::GuestPower::Read;
use core_decls::grant::{
    PURPOSE_PACT_ENDING, PactEndKind, PactEnding, PactId, PactProof, PactState,
};
use core_gate::core_body::part_b::grant_pact_disconnect::PACT_DISCONNECT;
use core_grant::act_kinds::*;
use core_grant::fold::{PactEnd, PactMake};
use core_grant::pact::{PactEndProof, PactEndV2, PactSignedTerms};
use core_grant::words::{PACT_NOT_STANDING, PACT_PROOF_INVALID};
use core_vault::{SignedAct, Verdict, log};
use laboratory::*;

const PACT_RESIGN_VERB: Name = Name::new("grant.pact_resign");

type Move = (Name, Vec<u8>);

/// Two vaults, a person of the first whom both moves are open to, and one who brings what the other side signed.
struct Two {
    home: Lab,
    peer: Lab,
    mina: Device,
    bringer: Device,
}

impl Two {
    fn new() -> Two {
        let (mut home, peer) = (Lab::rooted(), Lab::rooted());
        let mina = home.let_in("Mina", &[PACT_DISCONNECT, PACT_RESIGN_VERB]);
        let bringer = home.let_in("Otto", &[]);
        home.open_to(&mina, &PACT_DISCONNECT);
        home.give_role(mina.holder(), core_decls::grant::roles::MEMBER);
        home.open_to_all(&PACT_RESIGN_VERB, true);
        Two {
            home,
            peer,
            mina,
            bringer,
        }
    }

    /// The terms of the pact `tag` at `epoch` over a world, signed by both Owners.
    fn terms(&self, tag: &str, epoch: u64, of: &str) -> PactSignedTerms {
        let mut agreed = terms(&self.home, &self.peer, epoch, world(of), &[Read]);
        agreed.opening = id(tag);
        signed_by_both(&self.home, &self.peer, &agreed)
    }

    fn matched(&mut self, tag: &str) -> PactId {
        let first = self.terms(tag, 1, "a");
        self.home.owner_signs(PACT_MATCH, &first);
        first.terms.pact_id()
    }

    fn resign(&self, tag: &str, epoch: u64) -> Move {
        (PACT_RESIGN, encode(&self.terms(tag, epoch, "a")))
    }

    fn end(&self, pact: PactId, kind: PactEndKind, proof: Option<PactEndProof>) -> Move {
        let (peer_vault, ending) = (self.peer.party().vault, PactEnding { pact, kind });
        (
            PACT_END_V2,
            encode(&PactEndV2 {
                peer_vault,
                ending,
                proof,
            }),
        )
    }

    fn leave(&self, pact: PactId) -> Move {
        self.end(pact, PactEndKind::Disconnect, None)
    }

    /// Mina's signature under a move, on all that the vault holds now.
    fn signed(&mut self, (kind, payload): Move) -> SignedAct {
        self.home.sign(&self.mina, kind, payload, None)
    }

    fn moves(&mut self, act: Move) -> Verdict {
        let act = self.signed(act);
        self.home.receive(act)
    }

    /// The end of a pact by the other side arrives, signed there by its Owner or by a stranger.
    fn ended_there(&mut self, pact: PactId, kind: PactEndKind, by_its_owner: bool) -> Verdict {
        let bytes = PactEnding { pact, kind }.signed_bytes();
        let stranger = Device::new(self.peer.owner);
        let gate = &self.peer.gate;
        let (keys, key) = match by_its_owner {
            true => (&gate.keystore, gate.signing_key.unwrap()),
            false => (&stranger.keys, stranger.key),
        };
        let signature = keys.sign(&key, PURPOSE_PACT_ENDING, &bytes).unwrap();
        let proof = PactEndProof {
            proof: PactProof {
                vault: self.peer.party().vault,
                signature: signature.to_stored(),
            },
            key: keys.public(&key).unwrap().to_stored().to_vec(),
        };
        let (kind, end) = self.end(pact, kind, Some(proof));
        let act = self.home.sign(&self.bringer, kind, end, None);
        self.home.receive(act)
    }

    fn state(&self, pact: PactId) -> (PactState, u64) {
        let view = self.home.gate.folded.grant.pact_view(&pact).unwrap();
        (view.state, view.epoch)
    }

    /// Both moves of Mina's are refused, and the pact stays as it was.
    fn refuses_both(&mut self, tag: &str, pact: PactId) {
        let before = self.state(pact);
        for act in [self.resign(tag, 9), self.leave(pact)] {
            assert_eq!(self.moves(act), NOT_STANDING);
        }
        assert_eq!(self.state(pact), before);
    }
}

const NOT_STANDING: Verdict = Verdict::CountsForNothing(PACT_NOT_STANDING);

#[test]
fn owner_key_pacts_live_parents() {
    let mut two = Two::new();
    for (kind, state) in [
        (PactEndKind::Disconnect, PactState::Disconnected),
        (PactEndKind::Dissolve, PactState::Dissolved),
    ] {
        // a proof by a key that is not in the terms ends nothing; one by the other Owner does, at once
        let tag = format!("{kind:?}");
        let pact = two.matched(&tag);
        two.ended_there(pact, kind, false);
        assert_eq!(two.moves(two.resign(&tag, 2)), Verdict::Counted);
        two.ended_there(pact, kind, true);
        assert_eq!(two.state(pact), (state, 2));
        two.refuses_both(&tag, pact);

        // the re-signing that did not know of the end counts, before the end or after it, and lifts nothing
        let came_to = [true, false].map(|end_first| {
            let tag = format!("{kind:?} {end_first}");
            let pact = two.matched(&tag);
            let resigned = two.signed(two.resign(&tag, 2));
            if end_first {
                two.ended_there(pact, kind, true);
            }
            assert_eq!(two.home.receive(resigned), Verdict::Counted);
            if !end_first {
                two.ended_there(pact, kind, true);
            }
            two.state(pact)
        });
        assert_eq!(came_to, [came_to[0]; 2]);
        assert_eq!(came_to[0].0, state);
    }
}

/// Two terms of one epoch suspend a pact: until the Owner signs a later one nobody else moves it.
#[test]
fn a_suspended_pact_waits_for_the_owner() {
    let mut two = Two::new();
    let pact = two.matched("two terms");
    let other = two.terms("two terms", 1, "b");
    two.home.owner_signs(PACT_MATCH, &other);
    assert_eq!(two.state(pact).0, PactState::Suspended);
    two.refuses_both("two terms", pact);
    two.home
        .owner_signs(PACT_RESIGN, &two.terms("two terms", 2, "a"));
    assert_eq!(two.moves(two.resign("two terms", 3)), Verdict::Counted);
    assert_eq!(two.state(pact), (PactState::Live, 3));
}

/// A pact of the older form, made by the Owner alone and with no key of the other side in it.
#[test]
fn a_pact_of_the_older_form_ends_the_same_way() {
    let mut two = Two::new();
    let peer_vault = two.peer.party().vault;
    let blind = log::heads(&two.home.rows());
    let make = |two: &mut Two| {
        let made = two.home.owner_signs(PACT_MAKE, &PactMake { peer_vault });
        PactId::of(&[&made.0.to_stored()])
    };
    let unknown = make(&mut two);
    let (kind, end) = two.leave(unknown);
    let act = two.home.sign(&two.mina, kind, end, Some(blind));
    assert!(matches!(
        two.home.receive(act),
        Verdict::CountsForNothing(_)
    ));
    assert_eq!(two.state(unknown).0, PactState::Live);

    for owner_first in [true, false] {
        let pact = make(&mut two);
        let left = two.signed(two.leave(pact));
        if owner_first {
            two.home.owner_signs(PACT_END, &PactEnd { pact });
        }
        assert_eq!(two.home.receive(left), Verdict::Proved);
        if !owner_first {
            assert_eq!(two.moves(two.leave(pact)), NOT_STANDING, "left once");
            two.home.owner_signs(PACT_END, &PactEnd { pact });
        }
        assert_eq!(two.state(pact).0, PactState::Dissolved);
        let there = two.ended_there(pact, PactEndKind::Dissolve, true);
        assert_eq!(there, Verdict::CountsForNothing(PACT_PROOF_INVALID));
    }
}
