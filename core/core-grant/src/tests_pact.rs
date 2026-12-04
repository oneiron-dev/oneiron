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

/// THE PROPERTY (need G52, the plan's item 3): over interleavings of the five moves from the two Owners (and
/// moves that must not count: a half proof, a non-Owner's offer, a member's end with a made-up or a foreign
/// proof), the pact folds to the same record in every order of arrival; at every step a live pact stands under
/// terms both Owners proved in one epoch, in force below them; once ended it stays ended; and the ends with a
/// made-up or foreign proof change nothing the pact shows (folded beside them, the pact reads the same). A guest
/// give that knows the case's matches folds at any point after them, and the record is still the same.
#[test]
fn a_pact_folds_the_same_in_every_order_never_widens_without_both_proofs_and_an_end_is_final() {
    let mut t = Two::new();
    let make = t.act("alice", act_kinds::PACT_MAKE, payload(&PactMake { peer_vault: t.peer }));
    t.fold(&make).unwrap();
    let made = PactId::of(&[&make.id().0.to_stored()]);
    let places = ["north", "south", "east"];
    let mut draw = Draw(0x5eed_0052);
    let (mut saw_live, mut saw_ended, mut saw_suspended) = (false, false, false);
    for case in 0..40 {
        let shares = |d: &mut Draw| -> Vec<(&str, &[GuestPower])> {
            (0..1 + d.next(3)).map(|_| (places[d.next(3)], if d.next(2) == 0 { R } else { RP })).collect()
        };
        let mut acts = Vec::new();
        let mut bad = Vec::new();
        let mut matched = Vec::new();
        let mut proved: Vec<PactTerms> = Vec::new();
        for _ in 0..3 + draw.next(4) {
            let epoch = 1 + draw.next(3) as u64;
            let terms = t.terms(epoch, &shares(&mut draw), &shares(&mut draw));
            match draw.next(9) {
                0 => acts.push(t.offer(&terms)),
                1 | 2 => {
                    proved.push(terms.clone());
                    matched.push(acts.len());
                    acts.push(t.matched(&terms));
                }
                3 => {
                    // A half: the other Owner's proof is over other terms. It must never count.
                    let other = t.terms(epoch, &[("west", RP)], &[]);
                    let [ours, _] = t.both(&terms);
                    let [_, theirs] = t.both(&other);
                    acts.push(t.signed(&terms, [ours, theirs]));
                }
                4 | 5 => acts.push(t.narrow(&terms, draw.next(2) == 0)),
                6 => acts.push(t.end(if draw.next(2) == 0 { PactEndKind::Disconnect } else { PactEndKind::Dissolve }, draw.next(2) == 0)),
                7 => acts.push(t.act("bob", act_kinds::PACT_OFFER, payload(&PactOffer { peer_vault: t.peer, terms }))),
                _ => {
                    let ending = PactEnding { pact: if draw.next(2) == 0 { t.pact() } else { made }, kind: PactEndKind::Dissolve };
                    bad.push(if draw.next(2) == 0 { t.forged_end(ending, "bob") } else { t.foreign_end(ending, "bob") });
                }
            }
        }
        let mut first: Option<Option<Pact>> = None;
        let orders = 60;
        let gg = GuestGive { pact: t.pact(), guest: id("guest"), powers: [GuestPower::Read].into(), place: project("north") };
        let give = t.act("alice", act_kinds::GUEST_GIVE, payload(&gg));
        let knows: BTreeSet<ActId> = matched.iter().map(|&i| acts[i].id()).chain([t.first]).collect();
        let shows = |part: &GrantPart| part.pact_view(&t.pact()).map(|v| (v.state == PactState::Live, v.state.is_ended(), v.ceiling, v.in_force));
        for _ in 0..orders {
            let all: Vec<&SignedAct> = acts.iter().chain(bad.iter()).collect();
            let mut order: Vec<usize> = (0..all.len()).collect();
            for i in (1..order.len()).rev() {
                order.swap(i, draw.next(i + 1));
            }
            let after = order.iter().rposition(|i| matched.contains(i)).map_or(0, |p| p + 1);
            let at = after + draw.next(order.len() + 1 - after);
            order.insert(at, usize::MAX);
            let mut part = t.v.part.clone();
            let mut clean = t.v.part.clone();
            let mut ended = false;
            for &i in &order {
                if i == usize::MAX {
                    for p in [&mut part, &mut clean] {
                        let _ = fold_act(p, &give, &t.v.people, &t.v.table, &no_chain(), &knows);
                    }
                } else {
                    let _ = t.fold_into(&mut part, all[i]);
                    if i < acts.len() {
                        let _ = t.fold_into(&mut clean, all[i]);
                    }
                }
                if clean.pact(&t.pact()).is_some() {
                    assert_eq!(shows(&part), shows(&clean), "case {case}: an end with a made-up or foreign proof changed the pact");
                }
                assert!(part.pact(&made).is_some_and(|p| p.standing && p.moves.is_empty()), "case {case}: a pact made by pact_make was ended");
                let Some(p) = part.pact(&t.pact()) else { continue };
                let seen = view(p);
                assert!(!ended || seen.state.is_ended(), "case {case}: an end was undone");
                ended = seen.state.is_ended();
                saw_ended |= ended;
                saw_suspended |= seen.state == PactState::Suspended;
                assert_eq!(p.standing, seen.state == PactState::Live, "case {case}: standing is the live state");
                assert!(!ended || p.guests.values().all(|g| g.state == GrantState::Ended), "case {case}: a guest outlived the end");
                if let (Some(c), Some(f)) = (&seen.ceiling, &seen.in_force) {
                    saw_live = true;
                    assert!(proved.contains(c), "case {case}: live under terms that lack both proofs");
                    assert!((0..2).all(|s| below(&f.shows[s], &c.shows[s])), "case {case}: the terms in force widen the ceiling");
                }
            }
            let folded = part.pact(&t.pact()).cloned();
            match &first {
                None => first = Some(folded),
                Some(f) => assert_eq!(f, &folded, "case {case}: another order folds another pact"),
            }
        }
    }
    assert!(saw_live && saw_ended && saw_suspended, "the draw met every state: live {saw_live}, ended {saw_ended}, suspended {saw_suspended}");
}

/// Door: an offer prepares data only. It grants nothing: no guest Grant can be given under it.
#[test]
fn an_offer_grants_nothing() {
    let mut t = Two::new();
    let terms = t.terms(1, &[("north", R)], &[]);
    let offer = t.offer(&terms);
    t.fold(&offer).unwrap();
    assert_eq!(t.v.part.pact_view(&t.pact()).map(|v| v.state), Some(PactState::Offered));
    let gg = GuestGive { pact: t.pact(), guest: id("guest"), powers: [GuestPower::Read].into(), place: project("north") };
    let give = t.act("alice", act_kinds::GUEST_GIVE, payload(&gg));
    assert_eq!(t.fold(&give).unwrap_err().word, words::PACT_NOT_STANDING);
    let v = view(t.v.part.pact(&t.pact()).unwrap());
    assert_eq!((v.ceiling, v.in_force, v.offered), (None, None, vec![terms]));
}

/// Door: a match needs both Owners' own proofs over the exact terms, by the key records the terms name, and an
/// Owner of this vault to make it.
#[test]
fn a_match_needs_both_owners_proofs_over_the_exact_terms() {
    let mut t = Two::new();
    let terms = t.terms(1, &[("north", R)], &[("south", R)]);
    let [ours, theirs] = t.both(&terms);
    // One proof only, twice.
    let half = t.signed(&terms, [ours.clone(), ours.clone()]);
    assert_eq!(t.fold(&half).unwrap_err().word, words::PACT_PROOF_INVALID);
    // The other Owner's proof over another epoch of the same shows.
    let [_, other_epoch] = t.both(&t.terms(2, &[("north", R)], &[("south", R)]));
    let replayed = t.signed(&terms, [ours.clone(), other_epoch]);
    assert_eq!(t.fold(&replayed).unwrap_err().word, words::PACT_PROOF_INVALID);
    // A key record the other Owner did not sign with.
    let mut swapped = terms.clone();
    swapped.parties[terms.party_of(&t.peer).unwrap()].key = t.party(t.peer, &t.alice_key()).key;
    let [ours_s, _] = t.both(&swapped);
    let theirs_s = t.proof(t.peer, &t.peer_key, PURPOSE_PACT_TERMS, &swapped.signed_bytes());
    let wrong_key = t.signed(&swapped, [ours_s, theirs_s]);
    assert_eq!(t.fold(&wrong_key).unwrap_err().word, words::PACT_PROOF_INVALID);
    // A member who is not an Owner neither offers nor matches (vault-federation §6.7).
    let by_bob = t.act("bob", act_kinds::PACT_MATCH, payload(&PactSignedTerms { peer_vault: t.peer, terms: terms.clone(), proofs: [ours.clone(), theirs.clone()] }));
    assert_eq!(t.fold(&by_bob).unwrap_err().word, words::OWNER_ONLY);
    assert!(t.v.part.pact(&t.pact()).is_none(), "nothing was recorded");
    let good = t.signed(&terms, [theirs, ours]);
    t.fold(&good).unwrap();
    assert_eq!(t.state(), PactState::Live);
    assert_eq!(view(t.v.part.pact(&t.pact()).unwrap()).ceiling, Some(terms));
    // Our Owner who signs the other half with her own key makes a second set of terms of epoch 1: the pact is
    // suspended, never live under them.
    let m = swapped.signed_bytes();
    let both_ours = [t.proof(t.ours, &t.alice_key(), PURPOSE_PACT_TERMS, &m), t.proof(t.peer, &t.alice_key(), PURPOSE_PACT_TERMS, &m)];
    let forged = t.signed(&swapped, both_ours);
    t.fold(&forged).unwrap();
    assert_eq!(t.state(), PactState::Suspended);
}

/// Door: a match signs epoch 1 and a re-signing a higher epoch; widening needs the higher epoch with both fresh
/// proofs. A narrowing never widens, whoever sends it.
#[test]
fn narrowing_stays_below_the_ceiling_and_widening_needs_a_new_epoch_with_both_proofs() {
    let mut t = Two::new();
    let e1 = t.terms(1, &[("north", RP), ("south", R)], &[]);
    let m = t.matched(&e1);
    t.fold(&m).unwrap();
    // A narrowing that tries to add east and Propose at south: only what lies inside the ceiling stays.
    let wider = t.terms(1, &[("north", R), ("south", RP), ("east", R)], &[]);
    let n = t.narrow(&wider, true);
    t.fold(&n).unwrap();
    let v = view(t.v.part.pact(&t.pact()).unwrap());
    assert_eq!(v.in_force, Some(t.terms(1, &[("north", R), ("south", R)], &[])), "only what lies inside both stays");
    // The two narrowings meet, whoever sends them.
    let ours = t.terms(1, &[("south", R)], &[]);
    let n2 = t.narrow(&ours, false);
    t.fold(&n2).unwrap();
    assert_eq!(view(t.v.part.pact(&t.pact()).unwrap()).in_force, Some(t.terms(1, &[("south", R)], &[])));
    // A match of epoch 2 is no match; a re-signing of epoch 1 is no re-signing.
    let e2 = t.terms(2, &[("north", RP), ("south", RP), ("east", R)], &[]);
    let wrong = PactSignedTerms { peer_vault: t.peer, terms: e2.clone(), proofs: t.both(&e2) };
    let as_match = t.act("alice", act_kinds::PACT_MATCH, payload(&wrong));
    assert_eq!(t.fold(&as_match).unwrap_err().word, words::PACT_TERMS_MALFORMED);
    let r = t.matched(&e2);
    t.fold(&r).unwrap();
    let v = view(t.v.part.pact(&t.pact()).unwrap());
    assert_eq!((v.epoch, v.in_force.as_ref()), (2, Some(&e2)), "epoch 2 is the new ceiling, its narrowings start empty");
    // A replayed epoch 1 changes nothing.
    t.fold(&m).unwrap();
    assert_eq!(view(t.v.part.pact(&t.pact()).unwrap()).ceiling, Some(e2));
}

/// Door: two different terms both signed in the highest epoch suspend the pact; a higher epoch signed by both
/// lifts it.
#[test]
fn same_epoch_conflicting_terms_suspend_the_pact() {
    let mut t = Two::new();
    let a = t.terms(1, &[("north", R)], &[]);
    let b = t.terms(1, &[("south", R)], &[]);
    for terms in [&a, &b] {
        let act = t.matched(terms);
        t.fold(&act).unwrap();
    }
    assert_eq!(t.state(), PactState::Suspended);
    assert!(!t.v.part.pact(&t.pact()).unwrap().standing);
    let c = t.terms(2, &[("north", R)], &[]);
    let act = t.matched(&c);
    t.fold(&act).unwrap();
    assert_eq!(t.state(), PactState::Live);
}

/// Door (the MED of the second reading): a guest give is judged on the pact as the give's own ancestors knew
/// it, so a give and a suspending match fold to the same record in either order; the guest counts again once a
/// higher epoch signed by both makes the pact live.
#[test]
fn a_guest_give_folds_alike_before_or_after_a_suspending_match() {
    let mut t = Two::new();
    let (a, b) = (t.terms(1, &[("north", R)], &[]), t.terms(1, &[("south", R)], &[]));
    let (first, second) = (t.matched(&a), t.matched(&b));
    let (guest, room) = (id("guest"), project("north"));
    let gg = GuestGive { pact: t.pact(), guest, powers: [GuestPower::Read].into(), place: room };
    let give = t.act("alice", act_kinds::GUEST_GIVE, payload(&gg));
    let knows_first: BTreeSet<ActId> = [t.first, first.id()].into();
    let mut records = Vec::new();
    for give_before_second in [true, false] {
        let mut part = t.v.part.clone();
        t.fold_into(&mut part, &first).unwrap();
        if give_before_second {
            fold_act(&mut part, &give, &t.v.people, &t.v.table, &no_chain(), &knows_first).unwrap();
            t.fold_into(&mut part, &second).unwrap();
        } else {
            t.fold_into(&mut part, &second).unwrap();
            fold_act(&mut part, &give, &t.v.people, &t.v.table, &no_chain(), &knows_first).unwrap();
        }
        assert_eq!(view(part.pact(&t.pact()).unwrap()).state, PactState::Suspended);
        assert_eq!(judge_guest(t.pact(), guest, GuestPower::Read, &room, &part).unwrap_err().word, words::PACT_NOT_STANDING);
        records.push(part.pact(&t.pact()).cloned());
    }
    assert_eq!(records[0], records[1], "the give folds alike in either order");
    let c = t.matched(&t.terms(2, &[("north", R)], &[]));
    t.fold(&first).unwrap();
    t.fold(&second).unwrap();
    fold_act(&mut t.v.part, &give, &t.v.people, &t.v.table, &no_chain(), &knows_first).unwrap();
    t.fold(&c).unwrap();
    assert!(judge_guest(t.pact(), guest, GuestPower::Read, &room, &t.v.part).is_ok(), "live again under epoch 2");
    // A give whose ancestors know no terms signed by both is refused, whatever was folded before it.
    let blind = t.act("alice", act_kinds::GUEST_GIVE, payload(&gg));
    assert_eq!(t.fold(&blind).unwrap_err().word, words::PACT_NOT_STANDING);
}

/// Door (the first MED of the third reading): a guest give under an ENDED two-Owner pact is refused again
/// (`PACT_NOT_STANDING`), never folded and ended at once: in a rooted vault when the give's ancestors know an end
/// by this vault's Owner, and on one machine (every earlier act known) whichever Owner ended it.
#[test]
fn a_guest_give_under_an_ended_pact_is_refused() {
    let gives = |t: &mut Two| {
        let gg = GuestGive { pact: t.pact(), guest: id("guest"), powers: [GuestPower::Read].into(), place: project("north") };
        (gg.clone(), t.act("alice", act_kinds::GUEST_GIVE, payload(&gg)))
    };
    let mut t = Two::new();
    let m = t.matched(&t.terms(1, &[("north", R)], &[]));
    t.fold(&m).unwrap();
    let ours = t.end(PactEndKind::Dissolve, false);
    t.fold(&ours).unwrap();
    let (_, give) = gives(&mut t);
    let knows_end: BTreeSet<ActId> = [t.first, m.id(), ours.id()].into();
    let r = fold_act(&mut t.v.part, &give, &t.v.people, &t.v.table, &no_chain(), &knows_end);
    assert_eq!(r.unwrap_err().word, words::PACT_NOT_STANDING, "a give that knows our Owner's end");
    assert!(t.v.part.pact(&t.pact()).unwrap().guests.is_empty(), "no dead guest is written");
    for by_peer in [false, true] {
        let mut u = Two::new();
        let m = u.matched(&u.terms(1, &[("north", R)], &[]));
        u.fold(&m).unwrap();
        let end = u.end(PactEndKind::Disconnect, by_peer);
        u.fold(&end).unwrap();
        let (gg, _) = gives(&mut u);
        let alice = u.v.keys["alice"].0;
        let d = Decided { signer: Some(alice), unsigned: None, seed: id("receipt"), act_id: None, at: core_rows::scope::Moment(0), history: History::Linear, root_holder: None, owning: true };
        let r = crate::fold::apply(&mut u.v.part, &act_kinds::GUEST_GIVE, &payload(&gg), &d, &u.v.people, &u.v.table, &no_chain());
        assert_eq!(r.unwrap_err().word, words::PACT_NOT_STANDING, "on one machine, ended by the other Owner: {by_peer}");
    }
}

/// Door (the third LOW of the third reading): a member's end with a foreign proof, folded on a pact of
/// `grant.act.pact_make` BEFORE the make arrives, ends nothing: the make's record replaces what the end made,
/// and the pact stands with its guest.
#[test]
fn a_bad_end_folded_before_the_pact_make_leaves_the_pact_standing() {
    let mut t = Two::new();
    let make = t.act("alice", act_kinds::PACT_MAKE, payload(&PactMake { peer_vault: t.peer }));
    let made = PactId::of(&[&make.id().0.to_stored()]);
    let early = t.foreign_end(PactEnding { pact: made, kind: PactEndKind::Dissolve }, "bob");
    t.fold(&early).unwrap();
    t.fold(&make).unwrap();
    let gg = GuestGive { pact: made, guest: id("guest"), powers: [GuestPower::Read].into(), place: project("north") };
    let give = t.act("alice", act_kinds::GUEST_GIVE, payload(&gg));
    t.fold(&give).unwrap();
    let pact = t.v.part.pact(&made).expect("the make is recorded");
    assert!(pact.standing && pact.moves.is_empty(), "the early end left no mark on the made pact");
    assert!(judge_guest(made, id("guest"), GuestPower::Read, &project("north"), &t.v.part).is_ok());
}

/// Door: either Owner ends a pact alone; the end outranks every epoch, dissolved outranks disconnected, and a
/// guest Grant under it ends with it. The other Owner's end counts once its key is known, in either order, and
/// never with a proof by another key.
#[test]
fn an_end_by_either_owner_is_final_and_takes_the_guests() {
    let mut t = Two::new();
    let e1 = t.terms(1, &[("north", R)], &[]);
    let dissolve = PactEnding { pact: t.pact(), kind: PactEndKind::Dissolve };
    let forged_end = t.forged_end(dissolve.clone(), "bob");
    assert_eq!(t.fold(&forged_end).unwrap_err().word, words::PACT_PROOF_INVALID, "a made-up proof is refused at fold");
    let foreign_end = t.foreign_end(dissolve, "bob");
    t.fold(&foreign_end).unwrap();
    let theirs = t.end(PactEndKind::Disconnect, true);
    t.fold(&theirs).unwrap();
    assert_eq!(t.state(), PactState::Offered, "no key is known yet: neither end counts");
    let m = t.matched(&e1);
    t.fold(&m).unwrap();
    assert_eq!(t.state(), PactState::Disconnected, "the foreign dissolve never counts; the real disconnect does");
    let ours = t.end(PactEndKind::Dissolve, false);
    t.fold(&ours).unwrap();
    assert_eq!(t.state(), PactState::Dissolved);
    let e2 = t.terms(2, &[("north", RP)], &[]);
    let r = t.matched(&e2);
    t.fold(&r).unwrap();
    assert_eq!(t.state(), PactState::Dissolved, "no epoch revives an ended pact");
    // A member cannot end it on their own word.
    let mut u = Two::new();
    let by_bob = u.act("bob", act_kinds::PACT_END_V2, payload(&PactEndV2 { peer_vault: u.peer, ending: PactEnding { pact: u.pact(), kind: PactEndKind::Dissolve }, proof: None }));
    assert_eq!(u.fold(&by_bob).unwrap_err().word, words::OWNER_ONLY);
}

/// Door (the HIGH of the second reading): an end that carries a proof is checked at fold, by its signer and its
/// proof, on every kind of pact. A pact made by `grant.act.pact_make` has no key record to prove an end by: no
/// end with a proof, made-up or signed, ends it, and its guests keep their Grant.
#[test]
fn an_end_with_a_proof_never_ends_a_pact_made_by_pact_make() {
    let mut t = Two::new();
    let make = t.act("alice", act_kinds::PACT_MAKE, payload(&PactMake { peer_vault: t.peer }));
    t.fold(&make).unwrap();
    let made = PactId::of(&[&make.id().0.to_stored()]);
    let (guest, room) = (id("guest"), project("north"));
    let gg = GuestGive { pact: made, guest, powers: [GuestPower::Read].into(), place: room };
    let give = t.act("alice", act_kinds::GUEST_GIVE, payload(&gg));
    t.fold(&give).unwrap();
    let ending = PactEnding { pact: made, kind: PactEndKind::Dissolve };
    let made_up = t.forged_end(ending.clone(), "bob");
    let signed = t.peer_end(ending, "bob");
    for end in [made_up, signed] {
        assert_eq!(t.fold(&end).unwrap_err().word, words::PACT_PROOF_INVALID);
        assert!(judge_guest(made, guest, GuestPower::Read, &room, &t.v.part).is_ok(), "the pact still stands");
    }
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
