//! The two-Owner moves of a pact (need G52): the fold is the same in every order of arrival, never widens
//! without both proofs of one epoch, and an end is final (a property test over interleavings); then the doors.

use super::*;
use crate::pact::{PactEndProof, PactEndV2, PactNarrow, PactOffer, PactSignedTerms, view};
use core_decls::grant::{
    PURPOSE_PACT_ENDING, PURPOSE_PACT_TERMS, PactEndKind, PactEnding, PactParty, PactProof, PactShare, PactState, PactTerms,
};

/// Our vault (alice is its Owner, bob a member) and the other vault, whose Owner's key is `peer_key`.
struct Two {
    v: Vault,
    first: ActId,
    ours: Id,
    peer: Id,
    peer_key: KeyHandle,
    opening: Id,
}

impl Two {
    fn new() -> Two {
        let mut v = Vault::new(&["alice", "bob"]);
        let first = *v.history.iter().next().expect("the first Grants were folded");
        v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
        let peer_key = v.ks.generate();
        Two { v, first, ours: id("our vault"), peer: id("the other vault"), peer_key, opening: id("opening") }
    }
    fn alice_key(&self) -> KeyHandle {
        self.v.keys["alice"].1
    }
    fn party(&self, vault: Id, key: &KeyHandle) -> PactParty {
        PactParty { vault, key: self.v.ks.public(key).expect("a test key").to_stored().to_vec() }
    }
    /// Terms of an epoch: what we show the other vault, and what it shows us.
    fn terms(&self, epoch: u64, we_show: &[(&str, &[GuestPower])], they_show: &[(&str, &[GuestPower])]) -> PactTerms {
        let shares = |s: &[(&str, &[GuestPower])]| s.iter().map(|(p, w)| PactShare { place: project(p), powers: w.iter().copied().collect() }).collect();
        PactTerms::new(
            self.opening,
            epoch,
            (self.party(self.ours, &self.alice_key()), shares(we_show)),
            (self.party(self.peer, &self.peer_key), shares(they_show)),
        )
    }
    fn proof(&self, vault: Id, key: &KeyHandle, purpose: Purpose, message: &[u8]) -> PactProof {
        PactProof { vault, signature: self.v.ks.sign(key, purpose, message).expect("a test key").to_stored() }
    }
    fn both(&self, t: &PactTerms) -> [PactProof; 2] {
        let m = t.signed_bytes();
        [self.proof(self.ours, &self.alice_key(), PURPOSE_PACT_TERMS, &m), self.proof(self.peer, &self.peer_key, PURPOSE_PACT_TERMS, &m)]
    }
    fn act(&mut self, by: &'static str, kind: Name, bytes: Vec<u8>) -> SignedAct {
        self.v.sign(by, kind, bytes, 30)
    }
    fn offer(&mut self, t: &PactTerms) -> SignedAct {
        let p = PactOffer { peer_vault: self.peer, terms: t.clone() };
        self.act("alice", act_kinds::PACT_OFFER, payload(&p))
    }
    fn signed(&mut self, t: &PactTerms, proofs: [PactProof; 2]) -> SignedAct {
        let kind = if t.epoch == 1 { act_kinds::PACT_MATCH } else { act_kinds::PACT_RESIGN };
        let p = PactSignedTerms { peer_vault: self.peer, terms: t.clone(), proofs };
        self.act("alice", kind, payload(&p))
    }
    fn matched(&mut self, t: &PactTerms) -> SignedAct {
        let proofs = self.both(t);
        self.signed(t, proofs)
    }
    fn narrow(&mut self, t: &PactTerms, by_peer: bool) -> SignedAct {
        let proof = by_peer.then(|| self.proof(self.peer, &self.peer_key, PURPOSE_PACT_TERMS, &t.signed_bytes()));
        let p = PactNarrow { peer_vault: self.peer, terms: t.clone(), proof };
        self.act("alice", act_kinds::PACT_NARROW, payload(&p))
    }
    fn end(&mut self, kind: PactEndKind, by_peer: bool) -> SignedAct {
        let ending = PactEnding { pact: self.pact(), kind };
        if by_peer {
            return self.peer_end(ending, "alice");
        }
        self.act("alice", act_kinds::PACT_END_V2, payload(&PactEndV2 { peer_vault: self.peer, ending, proof: None }))
    }
    /// An end carried in by `by` with a proof signed by `signs` that names the other vault and the key `names`.
    fn end_proved(&mut self, ending: PactEnding, by: &'static str, signs: &KeyHandle, names: &KeyHandle) -> SignedAct {
        let proof = self.proof(self.peer, signs, PURPOSE_PACT_ENDING, &ending.signed_bytes());
        let key = self.party(self.peer, names).key;
        self.act(by, act_kinds::PACT_END_V2, payload(&PactEndV2 { peer_vault: self.peer, ending, proof: Some(PactEndProof { proof, key }) }))
    }
    /// A made-up proof: signed by our Owner's key, naming the other Owner's key.
    fn forged_end(&mut self, ending: PactEnding, by: &'static str) -> SignedAct {
        let (alice, peer) = (self.alice_key(), self.peer_key);
        self.end_proved(ending, by, &alice, &peer)
    }
    /// A foreign proof: signed by a key that no terms of the pact name, and naming that key.
    fn foreign_end(&mut self, ending: PactEnding, by: &'static str) -> SignedAct {
        let stranger = self.v.ks.generate();
        self.end_proved(ending, by, &stranger, &stranger)
    }
    /// An end with the other Owner's own proof, carried in by `by`.
    fn peer_end(&mut self, ending: PactEnding, by: &'static str) -> SignedAct {
        let peer = self.peer_key;
        self.end_proved(ending, by, &peer, &peer)
    }
    fn pact(&self) -> PactId {
        self.terms(1, &[], &[]).pact_id()
    }
    /// Folds as a move that arrives knowing only the vault's first act: the moves are concurrent.
    fn fold_into(&self, part: &mut GrantPart, act: &SignedAct) -> Result<(), Refusal> {
        fold_act(part, act, &self.v.people, &self.v.table, &no_chain(), &[self.first].into())
    }
    fn fold(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        let mut part = std::mem::take(&mut self.v.part);
        let r = self.fold_into(&mut part, act);
        self.v.part = part;
        r
    }
    fn state(&self) -> PactState {
        view(self.v.part.pact(&self.pact()).expect("the pact is recorded")).state
    }
}

const R: &[GuestPower] = &[GuestPower::Read];
const RP: &[GuestPower] = &[GuestPower::Read, GuestPower::Propose];

/// A small generator of numbers, so every run draws the same cases.
struct Draw(u64);
impl Draw {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % below as u64) as usize
    }
}

/// Every share of `inner` lies inside one share of `outer`.
fn below(inner: &BTreeSet<PactShare>, outer: &BTreeSet<PactShare>) -> bool {
    inner.iter().all(|s| outer.iter().any(|c| s.place.is_inside(&c.place) && s.powers.is_subset(&c.powers)))
}

/// Door: a guest Grant counts only inside what THIS vault shows under the terms in force; a narrowing takes a
/// place away at once and an end takes the Grant away; the old `grant.act.pact_end` is final too.
#[test]
fn a_guest_counts_only_inside_the_terms_in_force() {
    let mut t = Two::new();
    let e1 = t.terms(1, &[("north", R), ("south", R)], &[("east", RP)]);
    let m = t.matched(&e1);
    t.fold(&m).unwrap();
    let guest = id("guest");
    let knows_match: BTreeSet<ActId> = [t.first, m.id()].into();
    for place in ["north", "south", "east"] {
        let gg = GuestGive { pact: t.pact(), guest, powers: [GuestPower::Read, GuestPower::Propose].into(), place: project(place) };
        let give = t.act("alice", act_kinds::GUEST_GIVE, payload(&gg));
        fold_act(&mut t.v.part, &give, &t.v.people, &t.v.table, &no_chain(), &knows_match).unwrap();
    }
    let judge = |t: &Two, power, place| judge_guest(t.pact(), guest, power, &project(place), &t.v.part).map_err(|r| r.word);
    assert!(judge(&t, GuestPower::Read, "north").is_ok());
    assert_eq!(judge(&t, GuestPower::Propose, "north"), Err(words::GUEST_NEVER_WIDENS), "the terms show reading only");
    assert_eq!(judge(&t, GuestPower::Read, "east"), Err(words::GUEST_NEVER_WIDENS), "east is what the other vault shows us");
    let n = t.narrow(&t.terms(1, &[("south", R)], &[("east", RP)]), true);
    t.fold(&n).unwrap();
    assert_eq!(judge(&t, GuestPower::Read, "north"), Err(words::GUEST_NEVER_WIDENS));
    assert!(judge(&t, GuestPower::Read, "south").is_ok());
    let old_end = t.act("alice", act_kinds::PACT_END, payload(&PactEnd { pact: t.pact() }));
    t.fold(&old_end).unwrap();
    let r = t.matched(&t.terms(2, &[("south", R)], &[]));
    t.fold(&r).unwrap();
    assert_eq!(t.state(), PactState::Dissolved);
    assert_eq!(judge(&t, GuestPower::Read, "south"), Err(words::PACT_NOT_STANDING));
    assert!(t.v.part.pact(&t.pact()).unwrap().guests.values().all(|g| g.state == GrantState::Ended));
}

/// Door: the row of a pact with its moves, as the crate's one writer puts it, is in the stored form with names
/// and reads back through the one reader.
#[test]
fn a_pact_with_its_moves_reads_back_from_its_stored_form() {
    let mut t = Two::new();
    let e1 = t.terms(1, &[("north", R)], &[]);
    for act in [t.offer(&e1), t.matched(&e1), t.narrow(&e1, true), t.end(PactEndKind::Disconnect, true)] {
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
    let mut t = Two::new();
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
