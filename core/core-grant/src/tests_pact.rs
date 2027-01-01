use super::*;
use crate::pact::{PactEndProof, PactEndV2, PactNarrow, PactOffer, PactSignedTerms};
use core_decls::grant::{
    PURPOSE_PACT_ENDING, PURPOSE_PACT_TERMS, PactEndKind, PactEnding, PactParty, PactProof, PactShare, PactState, PactTerms,
};

pub(crate) struct PactVaults {
    pub(crate) v: Vault,
    pub(crate) peer: Id,
    peer_key: KeyHandle,
}

impl PactVaults {
    fn new() -> Self {
        let mut v = Vault::new(&["alice", "bob"]);
        v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
        Self::with_peer(v)
    }

    pub(crate) fn with_peer(mut v: Vault) -> Self {
        let peer_key = v.ks.generate();
        Self { v, peer: id("the other vault"), peer_key }
    }

    fn party(&self, vault: Id, key: &KeyHandle) -> PactParty {
        PactParty { vault, key: self.v.ks.public(key).unwrap().to_stored().to_vec() }
    }

    pub(crate) fn terms_for(
        &self, opening: Id, epoch: u64, ours: BTreeSet<PactShare>, theirs: BTreeSet<PactShare>,
    ) -> PactTerms {
        let us = self.party(id("our vault"), &self.v.keys["alice"].1);
        let peer = self.party(self.peer, &self.peer_key);
        PactTerms::new(opening, epoch, (us, ours), (peer, theirs))
    }

    fn terms(&self, epoch: u64, we_show: &[(&str, &[GuestPower])], they_show: &[(&str, &[GuestPower])]) -> PactTerms {
        let shares = |rows: &[(&str, &[GuestPower])]| rows.iter().map(|(place, powers)| PactShare {
            place: project(place), powers: powers.iter().copied().collect(),
        }).collect();
        self.terms_for(id("opening"), epoch, shares(we_show), shares(they_show))
    }
    fn proof(&self, vault: Id, key: &KeyHandle, purpose: Purpose, message: &[u8]) -> PactProof {
        PactProof { vault, signature: self.v.ks.sign(key, purpose, message).expect("a test key").to_stored() }
    }
    pub(crate) fn both(&self, t: &PactTerms) -> [PactProof; 2] {
        let m = t.signed_bytes();
        [
            self.proof(id("our vault"), &self.v.keys["alice"].1, PURPOSE_PACT_TERMS, &m),
            self.proof(self.peer, &self.peer_key, PURPOSE_PACT_TERMS, &m),
        ]
    }
    fn act(&mut self, kind: Name, bytes: Vec<u8>) -> SignedAct {
        self.v.sign("alice", kind, bytes, 30)
    }
    fn offer(&mut self, t: &PactTerms) -> SignedAct {
        let p = PactOffer { peer_vault: self.peer, terms: t.clone() };
        self.act(act_kinds::PACT_OFFER, payload(&p))
    }
    fn signed(&mut self, t: &PactTerms, proofs: [PactProof; 2]) -> SignedAct {
        let kind = if t.epoch == 1 { act_kinds::PACT_MATCH } else { act_kinds::PACT_RESIGN };
        let p = PactSignedTerms { peer_vault: self.peer, terms: t.clone(), proofs };
        self.act(kind, payload(&p))
    }
    fn matched(&mut self, t: &PactTerms) -> SignedAct {
        let proofs = self.both(t);
        self.signed(t, proofs)
    }
    fn narrow(&mut self, terms: PactTerms) -> SignedAct {
        let proof = self.proof(self.peer, &self.peer_key, PURPOSE_PACT_TERMS, &terms.signed_bytes());
        let body = PactNarrow { peer_vault: self.peer, terms, proof: Some(proof) };
        self.act(act_kinds::PACT_NARROW, payload(&body))
    }
    pub(crate) fn peer_disconnect(&self, pact: PactId) -> PactEndV2 {
        let ending = PactEnding { pact, kind: PactEndKind::Disconnect };
        let proof = self.proof(self.peer, &self.peer_key, PURPOSE_PACT_ENDING, &ending.signed_bytes());
        let key = self.party(self.peer, &self.peer_key).key;
        PactEndV2 { peer_vault: self.peer, ending, proof: Some(PactEndProof { proof, key }) }
    }
    fn pact(&self) -> PactId {
        self.terms(1, &[], &[]).pact_id()
    }
    // These concurrent moves know only the vault's first act.
    fn fold(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        self.v.fold_knowing(act, &[self.v.first.id()].into())
    }
    fn state(&self) -> PactState {
        self.v.part.pact_view(&self.pact()).expect("recorded pact").state
    }
}

const R: &[GuestPower] = &[GuestPower::Read];
const RP: &[GuestPower] = &[GuestPower::Read, GuestPower::Propose];

#[test]
fn a_guest_counts_only_inside_the_terms_in_force() {
    let mut t = PactVaults::new();
    let e1 = t.terms(1, &[("north", R), ("south", R)], &[("east", RP)]);
    let m = t.matched(&e1);
    t.fold(&m).unwrap();
    let guest = id("guest");
    let knows_match: BTreeSet<ActId> = [t.v.first.id(), m.id()].into();
    for place in ["north", "south", "east"] {
        let gg = GuestGive { pact: t.pact(), guest, powers: [GuestPower::Read, GuestPower::Propose].into(), place: project(place) };
        let give = t.act(act_kinds::GUEST_GIVE, payload(&gg));
        t.v.fold_knowing(&give, &knows_match).unwrap();
    }
    let judge = |t: &PactVaults, power, place| {
        judge_guest(t.pact(), guest, power, &project(place), &t.v.part).map_err(|r| r.word)
    };
    assert!(judge(&t, GuestPower::Read, "north").is_ok());
    assert_eq!(judge(&t, GuestPower::Propose, "north"), Err(words::GUEST_NEVER_WIDENS), "the terms show reading only");
    assert_eq!(judge(&t, GuestPower::Read, "east"), Err(words::GUEST_NEVER_WIDENS), "east is what the other vault shows us");
    let n = t.narrow(t.terms(1, &[("south", R)], &[("east", RP)]));
    t.fold(&n).unwrap();
    assert_eq!(judge(&t, GuestPower::Read, "north"), Err(words::GUEST_NEVER_WIDENS));
    assert!(judge(&t, GuestPower::Read, "south").is_ok());
    let old_end = t.act(act_kinds::PACT_END, payload(&PactEnd { pact: t.pact() }));
    t.fold(&old_end).unwrap();
    let r = t.matched(&t.terms(2, &[("south", R)], &[]));
    t.fold(&r).unwrap();
    assert_eq!(t.state(), PactState::Dissolved);
    assert_eq!(judge(&t, GuestPower::Read, "south"), Err(words::PACT_NOT_STANDING));
    assert!(t.v.part.pact(&t.pact()).unwrap().guests.values().all(|g| g.state == GrantState::Ended));
}

#[test]
fn a_pact_with_its_moves_reads_back_from_its_stored_form() {
    let mut t = PactVaults::new();
    let e1 = t.terms(1, &[("north", R)], &[]);
    let end = t.peer_disconnect(e1.pact_id());
    for act in [t.offer(&e1), t.matched(&e1), t.narrow(e1), t.act(act_kinds::PACT_END_V2, payload(&end))] {
        t.fold(&act).unwrap();
    }
    let pact = t.v.part.pact(&t.pact()).unwrap().clone();
    let (store, mut write) = Store::open_in_memory();
    let stamp = Stamp { who: id("gate"), when: Moment(1), basis: id("receipt"), machine: id("machine") };
    let batch = rows::rewrite_rows(&store.snapshot(), &t.v.part, &Place::whole_world(world()));
    write.apply(Change::from_batch(batch, &stamp)).unwrap();
    let row = core_rows::store::View::get(&store.snapshot(), &core_rows::store::RowKey::by_id(rows::TABLE_GUEST, pact.id.0)).expect("the writer put the pact's row");
    assert_eq!(row.read_in_form::<Pact>().ok(), Some(pact.clone()), "in the stored form with names");
    assert_eq!(rows::read_body::<Pact>(&row), Some(pact));
}

// Guards against an epoch 1 pact going live on terms the peer Owner never signed.
#[test]
fn a_match_needs_both_owners_proofs_over_the_exact_terms() {
    let mut t = PactVaults::new();
    let terms = t.terms(1, &[("north", R)], &[("south", R)]);
    let [ours, theirs] = t.both(&terms);
    let half = t.signed(&terms, [ours.clone(), ours.clone()]);
    assert_eq!(t.fold(&half).unwrap_err().word, words::PACT_PROOF_INVALID);
    let [_, other_epoch] = t.both(&t.terms(2, &[("north", R)], &[("south", R)]));
    let replayed = t.signed(&terms, [ours.clone(), other_epoch]);
    assert_eq!(t.fold(&replayed).unwrap_err().word, words::PACT_PROOF_INVALID);
    assert!(t.v.part.pact(&t.pact()).is_none(), "nothing was recorded");
    let good = t.signed(&terms, [theirs, ours]);
    t.fold(&good).unwrap();
    assert_eq!(t.state(), PactState::Live);
}
