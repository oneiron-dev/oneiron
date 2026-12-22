//! Pacts between two vaults of a test: the terms both Owners sign, and acts the Owner signs outside every verb.

use super::{Lab, encode, id};
use core_base::register::Name;
use core_decls::grant::{
    GuestPower, PURPOSE_PACT_TERMS, PactId, PactParty, PactProof, PactShare, PactTerms,
};
use core_grant::fold::GuestGive;
use core_grant::pact::{PactOffer, PactSignedTerms};
use core_grant::{GrantId, act_kinds, judge_guest};
use core_rows::scope::Place;
use core_vault::{ActBody, ActId, SignedAct, Verdict, log};
use serde::Serialize;

impl Lab {
    /// This vault's Owner as a party of a pact.
    pub fn party(&self) -> PactParty {
        let key = self
            .gate
            .keystore
            .public(&self.gate.signing_key.unwrap())
            .unwrap();
        PactParty {
            vault: self.gate.folded.vault.vault().unwrap().0,
            key: key.to_stored().to_vec(),
        }
    }

    /// The Owner's signature under the terms.
    pub fn proof_of_terms(&self, terms: &PactTerms) -> PactProof {
        let key = self.gate.signing_key.unwrap();
        let bytes = terms.signed_bytes();
        let signature = self
            .gate
            .keystore
            .sign(&key, PURPOSE_PACT_TERMS, &bytes)
            .unwrap();
        PactProof {
            vault: self.party().vault,
            signature: signature.to_stored(),
        }
    }

    /// An act the Owner signs outside every verb, on what the vault holds now, which counts.
    pub fn owner_signs(&mut self, kind: Name, payload: &impl Serialize) -> ActId {
        self.this_machine_signs(kind, encode(payload))
    }

    /// The same with the payload's bytes, by whichever key this machine signs with (on a hosted vault our host's).
    pub fn this_machine_signs(&mut self, kind: Name, payload: Vec<u8>) -> ActId {
        let key = self.gate.signing_key.unwrap();
        let signer = self.gate.keystore.public(&key).unwrap();
        let rows = self.rows();
        let mut parents = log::heads(&rows);
        parents.sort();
        let body = ActBody {
            vault: self.gate.folded.vault.vault(),
            kind,
            payload,
            signer,
            seq: log::signer_seq(&rows, &signer).unwrap().last + 1,
            parents,
            at: self.next().authority,
            actor: None,
        };
        let act = SignedAct::sign(body, &self.gate.keystore, &key).unwrap();
        let act_id = act.id();
        let verdict = self.receive(act);
        assert!(
            matches!(verdict, Verdict::Counted | Verdict::Proved),
            "{verdict:?}"
        );
        act_id
    }

    /// The pact of these terms comes to stand, signed by both Owners.
    pub fn match_pact(&mut self, peer: &Lab, terms: &PactTerms) -> PactId {
        let signed = signed_by_both(self, peer, terms);
        self.owner_signs(act_kinds::PACT_MATCH, &signed);
        terms.pact_id()
    }

    /// The Owner lets the first person of `peer` in as a guest under the pact.
    pub fn give_guest(
        &mut self,
        pact: PactId,
        peer: &Lab,
        place: Place,
        powers: &[GuestPower],
    ) -> GrantId {
        let give = GuestGive {
            pact,
            guest: peer.owner.0,
            powers: powers.iter().copied().collect(),
            place,
        };
        let act = self.owner_signs(act_kinds::GUEST_GIVE, &give);
        GrantId::of(&[&act.0.to_stored()])
    }

    /// Whether the first person of `peer` may use `power` at `place` now, as the fold judges a guest.
    pub fn guest_may(
        &self,
        pact: PactId,
        peer: &Lab,
        power: GuestPower,
        place: Place,
    ) -> Result<(), Name> {
        let may = judge_guest(pact, peer.owner.0, power, &place, &self.gate.folded.grant);
        may.map(|_| ()).map_err(|refusal| refusal.word)
    }
}

/// The terms of the pact of these two vaults at `epoch`: `here` shares `place` with these powers.
pub fn terms(here: &Lab, peer: &Lab, epoch: u64, place: Place, powers: &[GuestPower]) -> PactTerms {
    let powers = powers.iter().copied().collect();
    let ours = (here.party(), [PactShare { place, powers }].into());
    PactTerms::new(id("pact"), epoch, ours, (peer.party(), Default::default()))
}

/// The same terms signed by both Owners.
pub fn signed_by_both(here: &Lab, peer: &Lab, terms: &PactTerms) -> PactSignedTerms {
    PactSignedTerms {
        peer_vault: peer.party().vault,
        terms: terms.clone(),
        proofs: [here.proof_of_terms(terms), peer.proof_of_terms(terms)],
    }
}

/// The offer of these terms to `peer`.
pub fn offer(peer: &Lab, terms: &PactTerms) -> PactOffer {
    PactOffer {
        peer_vault: peer.party().vault,
        terms: terms.clone(),
    }
}
