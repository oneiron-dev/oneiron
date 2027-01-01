//! The two-Owner moves of a pact with another vault (need G52): offer, match, narrow, re-sign, end, and the
//! scoped read of one pact. They extend the one [`Pact`] record of the fold, never a second copy of its
//! authority. Each move only ADDS to a set of the pact's moves, refused on what the act itself holds and never on
//! what was folded before, and the state is read from the sets: the same in every order of arrival.
//!
//! The rules (BLOCKED-22-PLAN, G52): an offer grants nothing; a pact is live only under terms of one epoch that
//! carry both Owners' own proofs over the exact parties, key records, terms and epoch; a narrowing (by either
//! Owner) counts only below the signed ceiling of its epoch; a widening is a higher epoch with both fresh proofs;
//! two different terms signed by both in the highest epoch suspend the pact; an end (by either Owner alone)
//! outranks every live epoch and is final. No offer, invite, label or date makes a pact live.

use crate::fold::{Decided, History, authority, refuse, signer};
use crate::judge::owner_grant_of;
use crate::types::{GrantState, GrantMove, Pact};
use crate::{GRANT_LIFE, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_decls::grant::{
    GrantBasis, GuestPower, PURPOSE_PACT_ENDING, PURPOSE_PACT_TERMS, PactEndKind, PactEnding,
    PactId, PactProof, PactShare, PactState, PactTerms, PactView,
};
use core_people::{PeoplePart, PersonId};
use core_rows::scope::Place;
use core_secret::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// `grant.act.pact_offer`: terms offered to the other vault, or received from it. Data only: it carries no
/// proof and grants nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactOffer {
    /// The other vault: one of the terms' parties.
    pub peer_vault: Id,
    pub terms: PactTerms,
}

/// `grant.act.pact_match` (epoch 1) and `grant.act.pact_resign` (a higher epoch): terms with the proof of each
/// party's Owner, by the key record the terms name for that party.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactSignedTerms {
    pub peer_vault: Id,
    pub terms: PactTerms,
    pub proofs: [PactProof; 2],
}

/// `grant.act.pact_narrow`: narrowed terms of one epoch. Signed by an Owner of this vault (`proof` is `None`),
/// or carrying the other Owner's proof over them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactNarrow {
    pub peer_vault: Id,
    pub terms: PactTerms,
    pub proof: Option<PactProof>,
}

/// `grant.act.pact_end_v2`: the end of a pact, by an Owner of this vault (`proof` is `None`) or carrying the
/// other Owner's proof over the ending. A new form beside `grant.act.pact_end`, whose bytes cannot grow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactEndV2 {
    pub peer_vault: Id,
    pub ending: PactEnding,
    pub proof: Option<PactEndProof>,
}

/// The other Owner's proof over an ending, with the key record it is made by. The fold checks the proof by this
/// key on what the act holds, so the same in every order; the end counts only once terms signed by both name
/// this key for the other vault. It reaches no pact made by `grant.act.pact_make`: such a pact has no key record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactEndProof {
    pub proof: PactProof,
    /// The stored public key of the other vault's Owner, as the terms name it.
    pub key: Vec<u8>,
}

/// What the two-Owner moves of one pact folded, as sets. Empty for a pact made by `grant.act.pact_make`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactMoves {
    offered: BTreeSet<PactTerms>,
    /// Terms whose two proofs were checked.
    signed: BTreeSet<PactTerms>,
    /// Narrowed terms, each with the other Owner's proof or `None` for this vault's Owner.
    narrowed: BTreeSet<(PactTerms, Option<PactProof>)>,
    endings: BTreeSet<(PactEndKind, Option<PactProof>)>,
    /// The acts that brought terms signed by both: a guest Grant is given only by an act that knows one of them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    signed_in: BTreeSet<core_vault::ActId>,
    /// The acts by which an Owner of this vault ended the pact: a guest Grant is refused to an act that knows one.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    ended_in: BTreeSet<core_vault::ActId>,
    /// Causal act provenance of signed terms: each act that folded both-signed terms.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    signed_acts: BTreeSet<(core_vault::ActId, PactTerms)>,
    /// Causal act provenance of peer-proof endings: each act that folded a peer-proof `PactEndV2`.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    peer_ended_acts: BTreeSet<(core_vault::ActId, PactEndKind, PactProof)>,
    /// The acts by which `grant.act.pact_make` created a legacy pact.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub made_in: BTreeSet<core_vault::ActId>,
    /// The acts by which `grant.act.pact_end` ended a pact.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub legacy_ended_in: BTreeSet<core_vault::ActId>,
}

impl PactMoves {
    pub fn is_empty(&self) -> bool {
        self.offered.is_empty() && self.signed.is_empty() && self.narrowed.is_empty() && self.endings.is_empty()
    }
}

/// The signer, when an Owner of this vault: offering, accepting and ending are the Owner's (vault-federation §6.7).
fn owner_signs(part: &crate::GrantPart, d: &Decided, people: &PeoplePart) -> Result<PersonId, Refusal> {
    let by = signer(d)?;
    owner_grant_of(by, &authority(part, d), people).map(|_| by).ok_or_else(|| refuse(words::OWNER_ONLY, "only an Owner moves a pact with another vault"))
}

/// Owner's own act first ([`owner_signs`]); otherwise, when `allow_open` holds for a proved
/// non-Owner signer, evaluates `opening` lazily and lets only a verified `Named` or `SettingOpen`
/// opening proceed without becoming the pact's `made_by`.
fn owner_or_opened(
    part: &crate::GrantPart,
    d: &Decided,
    people: &PeoplePart,
    allow_open: bool,
    opening: impl FnOnce() -> GrantBasis,
) -> Result<Option<PersonId>, Refusal> {
    match owner_signs(part, d, people) {
        Ok(by) => Ok(Some(by)),
        Err(refusal) if allow_open && signer(d).is_ok() => {
            let basis = opening();
            if basis.is_granted() && !basis.is_direct_owner() {
                Ok(None)
            } else {
                Err(refusal)
            }
        }
        Err(refusal) => Err(refusal),
    }
}

/// Looks up an existing pact that was known live at `d`'s parents, preserving its real `made_by`
/// and refusing to fabricate a record out of order for a delegated local move.
fn known_live_pact_mut<'a>(
    part: &'a mut crate::GrantPart,
    id: &PactId,
    peer_vault: &Id,
    d: &Decided,
    require_signed: bool,
) -> Result<&'a mut Pact, Refusal> {
    let pact = part
        .pacts
        .get_mut(id)
        .ok_or_else(|| refuse(words::UNKNOWN_PACT, "no such pact"))?;
    if pact.peer_vault != *peer_vault {
        return Err(refuse(
            words::PACT_TERMS_MALFORMED,
            "the pact names another vault",
        ));
    }
    if !known_live_at_parents(pact, d, require_signed) {
        return Err(refuse(
            words::PACT_NOT_STANDING,
            "only a known live pact may be moved under an Owner opening",
        ));
    }
    Ok(pact)
}

/// Whether `pact` was created by legacy `grant.act.pact_make` rather than two-Owner moves.
fn is_legacy_pact(pact: &Pact) -> bool {
    !pact.moves.made_in.is_empty() || pact.moves.is_empty()
}

/// Whether `pact` was known live at `d`'s parents:
/// - For a legacy `pact_make` pact: never satisfies `require_signed`; otherwise live on linear
///   history while standing with no endings, and on rooted history iff its `pact_make` act is
///   known in `d.history` and no local end (`legacy_ended_in` or `ended_in`) is known.
/// - For a two-Owner pact: live on linear history iff `view(pact).state == PactState::Live`; on
///   rooted history iff `d.history` knows at least one signed terms set whose highest epoch is not
///   suspended, knows no local end, and knows no peer-proof end that verifies against any signed
///   terms set known in `d.history`.
fn known_live_at_parents(pact: &Pact, d: &Decided, require_signed: bool) -> bool {
    let m = &pact.moves;
    if is_legacy_pact(pact) {
        if require_signed {
            return false;
        }
        return match d.history {
            History::Linear => pact.standing && m.endings.is_empty(),
            h => {
                m.made_in.iter().any(|a| h.knows(a))
                    && !m.legacy_ended_in.iter().any(|a| h.knows(a))
                    && !m.ended_in.iter().any(|a| h.knows(a))
            }
        };
    }
    match d.history {
        History::Linear => view(pact).state == PactState::Live,
        h => {
            let known_signed: BTreeSet<&PactTerms> = if !m.signed_acts.is_empty() {
                m.signed_acts
                    .iter()
                    .filter(|(a, _)| h.knows(a))
                    .map(|(_, t)| t)
                    .collect()
            } else if m.signed_in.iter().any(|a| h.knows(a)) {
                m.signed.iter().collect()
            } else {
                BTreeSet::new()
            };
            let max_epoch = known_signed.iter().map(|t| t.epoch).max().unwrap_or(0);
            if max_epoch == 0 {
                return false;
            }
            if known_signed.iter().filter(|t| t.epoch == max_epoch).count() != 1 {
                return false;
            }
            if m.ended_in.iter().any(|a| h.knows(a))
                || m.legacy_ended_in.iter().any(|a| h.knows(a))
            {
                return false;
            }
            let peer_ended_by_known_act =
                m.peer_ended_acts.iter().any(|(act_id, kind, proof)| {
                    if !h.knows(act_id) {
                        return false;
                    }
                    let message = PactEnding {
                        pact: pact.id,
                        kind: *kind,
                    }
                    .signed_bytes();
                    known_signed
                        .iter()
                        .any(|t| proves(t, proof, PURPOSE_PACT_ENDING, &message))
                });
            if peer_ended_by_known_act {
                return false;
            }
            let legacy_peer_ended = m.endings.iter().any(|(kind, proof)| {
                let Some(proof) = proof else {
                    return false;
                };
                if m.peer_ended_acts
                    .iter()
                    .any(|(_, k, p)| k == kind && p == proof)
                {
                    return false;
                }
                let message = PactEnding {
                    pact: pact.id,
                    kind: *kind,
                }
                .signed_bytes();
                known_signed
                    .iter()
                    .any(|t| proves(t, proof, PURPOSE_PACT_ENDING, &message))
            });
            !legacy_peer_ended
        }
    }
}

/// What a set of terms must hold on its own: two different vaults in the one order, the other vault among them,
/// an epoch from 1.
fn check_terms(terms: &PactTerms, peer_vault: &Id) -> Result<(), Refusal> {
    if terms.parties[0].vault >= terms.parties[1].vault {
        return Err(refuse(words::PACT_TERMS_MALFORMED, "the terms name two different vaults, the lower id first"));
    }
    if terms.party_of(peer_vault).is_none() {
        return Err(refuse(words::PACT_TERMS_MALFORMED, "the other vault is not a party of the terms"));
    }
    if terms.epoch == 0 {
        return Err(refuse(words::PACT_TERMS_MALFORMED, "an epoch counts from 1"));
    }
    Ok(())
}

/// Whether `proof` is the proof of the party it names, by that party's key record in `terms`, over `message`.
fn proves(terms: &PactTerms, proof: &PactProof, purpose: core_base::fingerprint::Purpose, message: &[u8]) -> bool {
    terms.party_of(&proof.vault).is_some_and(|i| verifies(&terms.parties[i].key, proof, purpose, message))
}

/// Whether `proof`'s signature over `message` is made by the stored public key `key`.
fn verifies(key: &[u8], proof: &PactProof, purpose: core_base::fingerprint::Purpose, message: &[u8]) -> bool {
    let (Some(key), Some(signature)) = (PublicKey::from_stored(key), Signature::from_stored(&proof.signature)) else {
        return false;
    };
    core_secret::verify(&key, purpose, message, &signature)
}

/// The pact's record, made on its first move. A record names one other vault for its whole life.
fn record<'a>(part: &'a mut crate::GrantPart, id: PactId, peer_vault: Id, by: Option<PersonId>) -> Result<&'a mut Pact, Refusal> {
    let pact = part.pacts.entry(id).or_insert_with(|| Pact {
        id,
        peer_vault,
        made_by: by.unwrap_or(PersonId(peer_vault)),
        standing: false,
        guests: BTreeMap::new(),
        moves: PactMoves::default(),
    });
    if pact.peer_vault != peer_vault {
        return Err(refuse(words::PACT_TERMS_MALFORMED, "the pact names another vault"));
    }
    // The least of this vault's Owners who moved it, sorted by value so the same in every order (the lead's
    // ruling 6); the other vault's id while only the other Owner has.
    if let Some(by) = by {
        pact.made_by = if pact.made_by == PersonId(peer_vault) { by } else { pact.made_by.min(by) };
    }
    Ok(pact)
}

/// After every move: the pact stands only when live; an end takes every guest Grant under it away.
pub(crate) fn settle(pact: &mut Pact) -> Result<(), Refusal> {
    let state = view(pact).state;
    pact.standing = state == PactState::Live;
    if state.is_ended() {
        end_guests(pact)?;
    }
    Ok(())
}

/// Takes every standing guest Grant under an ended pact away.
pub(crate) fn end_guests(pact: &mut Pact) -> Result<(), Refusal> {
    for g in pact.guests.values_mut().filter(|g| g.state == GrantState::Standing) {
        g.state = GRANT_LIFE.go(g.state, GrantMove::TakeBack, GrantState::Ended)?;
    }
    Ok(())
}

pub(crate) fn offer(part: &mut crate::GrantPart, p: PactOffer, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    let by = owner_signs(part, d, people)?;
    check_terms(&p.terms, &p.peer_vault)?;
    let pact = record(part, p.terms.pact_id(), p.peer_vault, Some(by))?;
    pact.moves.offered.insert(p.terms);
    settle(pact)
}

/// A match (`first`: epoch 1) or a re-signing (a higher epoch): both proofs over these exact terms.
pub(crate) fn sign(
    part: &mut crate::GrantPart,
    p: PactSignedTerms,
    d: &Decided,
    people: &PeoplePart,
    first: bool,
    opening: impl FnOnce() -> GrantBasis,
) -> Result<(), Refusal> {
    let by = owner_or_opened(part, d, people, !first, opening)?;
    check_terms(&p.terms, &p.peer_vault)?;
    if first != (p.terms.epoch == 1) {
        return Err(refuse(words::PACT_TERMS_MALFORMED, "a match signs epoch 1; a re-signing signs a higher epoch"));
    }
    let message = p.terms.signed_bytes();
    let both = p.terms.parties.iter().all(|party| p.proofs.iter().any(|proof| proof.vault == party.vault && proves(&p.terms, proof, PURPOSE_PACT_TERMS, &message)));
    if !both {
        return Err(refuse(words::PACT_PROOF_INVALID, "a pact needs both Owners' own proofs over these exact terms"));
    }
    let pact = match by {
        Some(owner) => record(part, p.terms.pact_id(), p.peer_vault, Some(owner))?,
        None => known_live_pact_mut(part, &p.terms.pact_id(), &p.peer_vault, d, true)?,
    };
    if let Some(act_id) = d.act_id {
        pact.moves.signed_acts.insert((act_id, p.terms.clone()));
    }
    pact.moves.signed.insert(p.terms);
    pact.moves.signed_in.extend(d.act_id);
    settle(pact)
}

pub(crate) fn narrow(part: &mut crate::GrantPart, p: PactNarrow, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    check_terms(&p.terms, &p.peer_vault)?;
    let by = match &p.proof {
        None => Some(owner_signs(part, d, people)?),
        Some(proof) if proof.vault == p.peer_vault && proves(&p.terms, proof, PURPOSE_PACT_TERMS, &p.terms.signed_bytes()) => None,
        Some(_) => return Err(refuse(words::PACT_PROOF_INVALID, "a narrowing carries the other Owner's proof over it")),
    };
    let pact = record(part, p.terms.pact_id(), p.peer_vault, by)?;
    pact.moves.narrowed.insert((p.terms, p.proof));
    settle(pact)
}

/// Either Owner ends a pact alone. An end with the other Owner's proof is checked at fold, on every kind of pact:
/// a known signer carries it, the proof is the other vault's by the key it carries, and the pact is not one made by
/// `grant.act.pact_make` (no key record proves an end of it). When the pact is read, the end counts only once terms
/// signed by both name that key, so an end that arrives first still counts once the terms arrive.
pub(crate) fn end(
    part: &mut crate::GrantPart,
    p: PactEndV2,
    d: &Decided,
    people: &PeoplePart,
    opening: impl FnOnce() -> GrantBasis,
) -> Result<(), Refusal> {
    let pact = match &p.proof {
        None => match owner_or_opened(
            part,
            d,
            people,
            p.ending.kind == PactEndKind::Disconnect,
            opening,
        )? {
            Some(owner) => record(part, p.ending.pact, p.peer_vault, Some(owner))?,
            None => known_live_pact_mut(part, &p.ending.pact, &p.peer_vault, d, false)?,
        },
        Some(e) => {
            signer(d)?;
            let made_by_pact_make = part.pacts.get(&p.ending.pact).is_some_and(is_legacy_pact);
            if made_by_pact_make || e.proof.vault != p.peer_vault || !verifies(&e.key, &e.proof, PURPOSE_PACT_ENDING, &p.ending.signed_bytes()) {
                return Err(refuse(words::PACT_PROOF_INVALID, "an end carries the other Owner's own proof over it, by a key of the pact's terms"));
            }
            record(part, p.ending.pact, p.peer_vault, None)?
        }
    };
    match p.proof {
        None => {
            pact.moves.ended_in.extend(d.act_id);
            pact.moves.endings.insert((p.ending.kind, None));
        }
        Some(e) => {
            if let Some(act_id) = d.act_id {
                pact.moves
                    .peer_ended_acts
                    .insert((act_id, p.ending.kind, e.proof.clone()));
            }
            pact.moves.endings.insert((p.ending.kind, Some(e.proof)));
        }
    }
    settle(pact)
}

/// The end of a pact by `grant.act.pact_end`, kept as an end by this vault's Owner, so no later move revives it.
pub(crate) fn end_by_owner(pact: &mut Pact, d: &Decided) {
    pact.moves.ended_in.extend(d.act_id);
    pact.moves.endings.insert((PactEndKind::Dissolve, None));
}

/// Whether `s` lies inside one share of `of`: its place inside that share's place, its powers among its powers.
fn covered(s: &PactShare, of: &BTreeSet<PactShare>) -> bool {
    of.iter().any(|c| s.place.is_inside(&c.place) && s.powers.is_subset(&c.powers))
}

/// The ceiling met with every narrowing of its epoch over the same parties: each side keeps what lies inside the
/// ceiling and inside every narrowing. A narrowing above the ceiling widens nothing.
fn in_force(ceiling: &PactTerms, moves: &PactMoves) -> PactTerms {
    let narrowings: Vec<&PactTerms> =
        moves.narrowed.iter().map(|(t, _)| t).filter(|t| t.epoch == ceiling.epoch && t.parties == ceiling.parties).collect();
    let mut terms = ceiling.clone();
    for (i, side) in terms.shows.iter_mut().enumerate() {
        let candidates = ceiling.shows[i].iter().chain(narrowings.iter().flat_map(|n| n.shows[i].iter()));
        *side = candidates.filter(|s| covered(s, &ceiling.shows[i]) && narrowings.iter().all(|n| covered(s, &n.shows[i]))).cloned().collect();
    }
    terms
}

/// The highest epoch signed by both Owners (0 when none) and every set of terms signed in it.
fn highest(m: &PactMoves) -> (u64, Vec<&PactTerms>) {
    let epoch = m.signed.iter().map(|t| t.epoch).max().unwrap_or(0);
    (epoch, m.signed.iter().filter(|t| t.epoch == epoch).collect())
}

/// The scoped read of one pact (need G52): its state, epoch, signed ceiling, terms in force and open offers.
/// It reads the pact's own record, never the vault's Grants, roster or rows.
pub fn view(pact: &Pact) -> PactView {
    let m = &pact.moves;
    let (epoch, top) = highest(m);
    let counts = |(kind, proof): &(PactEndKind, Option<PactProof>)| {
        let message = PactEnding { pact: pact.id, kind: *kind }.signed_bytes();
        proof.as_ref().is_none_or(|proof| m.signed.iter().any(|t| proves(t, proof, PURPOSE_PACT_ENDING, &message))).then_some(*kind)
    };
    let end = m.endings.iter().filter_map(counts).max();
    let state = match (end, top.len()) {
        (Some(PactEndKind::Dissolve), _) => PactState::Dissolved,
        (Some(PactEndKind::Disconnect), _) => PactState::Disconnected,
        (None, 1) => PactState::Live,
        (None, 0) if m.is_empty() && pact.standing => PactState::Live,
        (None, 0) if m.is_empty() => PactState::Dissolved,
        (None, 0) => PactState::Offered,
        (None, _) => PactState::Suspended,
    };
    let ceiling = (state == PactState::Live).then(|| top.first().map(|t| (*t).clone())).flatten();
    PactView {
        pact: pact.id,
        peer_vault: pact.peer_vault,
        state,
        epoch,
        in_force: ceiling.as_ref().map(|c| in_force(c, m)),
        ceiling,
        offered: m.offered.iter().filter(|t| !m.signed.contains(t)).cloned().collect(),
    }
}

/// Whether act `d` may give a guest Grant under `pact`, judged on the pact as the act's own ancestors knew it, so
/// the same in every order of arrival: a pact made by `grant.act.pact_make` while it stands; a pact of two Owners
/// once the act knows terms signed by both and no end by this vault's Owner. On one machine every earlier act is
/// known: there the pact is judged as folded, and an end by either Owner refuses. A suspension can be undone, so
/// it refuses no give: the guest counts only while the pact stands, inside the terms in force ([`lets_guest`]).
/// An end by the other Owner that a rooted give does not know ends the guest at once ([`settle`]).
pub(crate) fn gives_under(pact: &Pact, d: &Decided) -> bool {
    let m = &pact.moves;
    match d.history {
        _ if m.is_empty() => pact.standing,
        History::Linear => !m.signed.is_empty() && !view(pact).state.is_ended(),
        h => m.signed_in.iter().any(|a| h.knows(a)) && !m.ended_in.iter().any(|a| h.knows(a)),
    }
}

/// Whether a STANDING pact's terms in force let the other vault's guests use `power` at `place`: inside what THIS
/// vault shows the other. A pact made by `grant.act.pact_make` has no terms and is judged by its guest Grants alone.
/// Standing already says no end counts, so no proof is checked again here.
pub(crate) fn lets_guest(pact: &Pact, power: GuestPower, place: &Place) -> bool {
    if pact.moves.is_empty() {
        return true;
    }
    let (_, top) = highest(&pact.moves);
    let [ceiling] = top[..] else { return false };
    let terms = in_force(ceiling, &pact.moves);
    let Some(peer) = terms.party_of(&pact.peer_vault) else { return false };
    terms.shows[1 - peer].iter().any(|s| s.powers.contains(&power) && place.is_inside(&s.place))
}

#[cfg(test)]
mod owner_open_tests {
    use super::*;
    use crate::fold::{Handed, PactMake, SignerProves, act_kinds, fold_act_proved_rooted_opened, payload};
    use crate::tests::{Vault, tests_pact::PactVaults};
    use crate::GrantId;
    use core_base::fingerprint::Purpose;
    use core_base::register::Name;
    use core_people::{HowProved, Rooting};
    use core_rows::scope::Moment;
    use core_scope::ParentChain;
    use core_vault::{ActId, SignedAct};

    fn tid(s: &str) -> Id {
        Id::of(Purpose::new("grant.pact.owner_open_test"), &[s.as_bytes()])
    }

    fn no_opening() -> GrantBasis {
        panic!("this act must never consult the Owner opening")
    }

    fn fixture() -> PactVaults {
        let mut pair = PactVaults::with_peer(Vault::unbound(&["alice", "bob"], &[]));
        let first = pair.v.first.clone();
        pair.proved("alice", &first, &BTreeSet::new(), no_opening).unwrap();
        pair
    }

    impl PactVaults {
        fn proved(
            &mut self,
            by: &str,
            act: &SignedAct,
            history: &BTreeSet<ActId>,
            opening: impl FnOnce() -> GrantBasis,
        ) -> Result<(), Refusal> {
            let owner = self.v.person("alice");
            let handed = Handed {
                people: &self.v.people, role_table: &self.v.table, chain: &ParentChain::default(),
                history, rooting: Rooting::None,
            };
            let proof = SignerProves::Person {
                actor: self.v.person(by), by: HowProved::OwnKey, owner_grade: true,
            };
            fold_act_proved_rooted_opened(&mut self.v.part, act, &proof, &handed, Some(owner), opening)
        }

        fn submit(
            &mut self,
            by: &str,
            kind: Name,
            payload: Vec<u8>,
            history: &BTreeSet<ActId>,
            opening: impl FnOnce() -> GrantBasis,
        ) -> Result<ActId, Refusal> {
            let act = self.v.sign(by, kind, payload, 101 + self.v.seq);
            let before = self.v.part.clone();
            if let Err(error) = self.proved(by, &act, history, opening) {
                assert_eq!(self.v.part, before);
                return Err(error);
            }
            Ok(act.id())
        }

        fn read_terms(&self, tag: &str, epoch: u64) -> PactTerms {
            let share: BTreeSet<_> = [PactShare {
                place: Place::whole_world(tid("world")), powers: [GuestPower::Read].into(),
            }].into();
            self.terms_for(tid(tag), epoch, share.clone(), share)
        }

        fn proven_terms(&self, terms: PactTerms) -> Vec<u8> {
            let proofs = self.both(&terms);
            payload(&PactSignedTerms { peer_vault: self.peer, terms, proofs })
        }

        fn match_pact(&mut self, terms: PactTerms) -> ActId {
            let body = self.proven_terms(terms);
            let base = [self.v.first.id()].into();
            self.submit("alice", act_kinds::PACT_MATCH, body, &base, no_opening).unwrap()
        }

        fn peer_end(&mut self, pact: PactId) {
            let body = payload(&self.peer_disconnect(pact));
            let base = [self.v.first.id()].into();
            self.submit("bob", act_kinds::PACT_END_V2, body, &base, no_opening).unwrap();
        }

        fn end(&self, pact: PactId, kind: PactEndKind) -> Vec<u8> {
            let ending = PactEnding { pact, kind };
            payload(&PactEndV2 { peer_vault: self.peer, ending, proof: None })
        }

        fn delegated(
            &mut self,
            kind: Name,
            body: Vec<u8>,
            history: &BTreeSet<ActId>,
        ) -> Result<ActId, Refusal> {
            let giver = Some(self.v.person("alice"));
            self.submit("bob", kind, body, history, || GrantBasis::Explicit {
                grant: GrantId::of(&[b"delegated-pact"]),
                giver,
            })
        }

        fn disconnect(&mut self, pact: PactId, history: &BTreeSet<ActId>) -> Result<ActId, Refusal> {
            let body = self.end(pact, PactEndKind::Disconnect);
            self.delegated(act_kinds::PACT_END_V2, body, history)
        }
    }

    #[test]
    fn owner_and_peer_proof_acts_never_consult_opening_and_peer_end_stays_out_of_order() {
        let mut fx = fixture();
        let terms = fx.read_terms("ooo-peer", 1);
        let pact = terms.pact_id();
        fx.peer_end(pact);
        fx.match_pact(terms);
        assert_eq!(fx.v.part.pact_view(&pact).unwrap().state, PactState::Disconnected);

        let terms = fx.read_terms("owner-lazy", 1);
        let pact = terms.pact_id();
        let known = [fx.v.first.id(), fx.match_pact(terms)].into();
        let renew = fx.proven_terms(fx.read_terms("owner-lazy", 2));
        fx.submit("alice", act_kinds::PACT_RESIGN, renew, &known, no_opening).unwrap();
        let end = fx.end(pact, PactEndKind::Disconnect);
        fx.submit("alice", act_kinds::PACT_END_V2, end, &known, no_opening).unwrap();
        let dissolve = fx.end(pact, PactEndKind::Dissolve);
        let denied = fx.submit("bob", act_kinds::PACT_END_V2, dissolve, &known, no_opening);
        assert_eq!(denied.unwrap_err().word, words::OWNER_ONLY);
    }

    #[test]
    fn delegated_local_disconnect_and_resign_require_known_live_pact_at_parents() {
        let mut fx = fixture();
        let base = [fx.v.first.id()].into();
        let unknown = PactId::of(&[b"missing-pact"]);
        assert_eq!(fx.disconnect(unknown, &base).unwrap_err().word, words::UNKNOWN_PACT);
        assert!(fx.v.part.pact(&unknown).is_none());

        let terms = fx.read_terms("offered-only", 1);
        let offered = terms.pact_id();
        let offer = payload(&PactOffer { peer_vault: fx.peer, terms });
        let id = fx.submit("alice", act_kinds::PACT_OFFER, offer, &base, no_opening).unwrap();
        let denied = fx.disconnect(offered, &[fx.v.first.id(), id].into());
        assert_eq!(denied.unwrap_err().word, words::PACT_NOT_STANDING);
        assert_eq!(fx.v.part.pact_view(&offered).unwrap().state, PactState::Offered);

        let terms = fx.read_terms("live-pact", 1);
        let pact = terms.pact_id();
        let matched = fx.match_pact(terms);
        let renew = fx.proven_terms(fx.read_terms("live-pact", 2));
        let denied = fx.disconnect(pact, &base);
        assert_eq!(denied.unwrap_err().word, words::PACT_NOT_STANDING);
        assert_eq!(fx.v.part.pact_view(&pact).unwrap().state, PactState::Live);
        let denied = fx.delegated(act_kinds::PACT_RESIGN, renew.clone(), &base);
        assert_eq!(denied.unwrap_err().word, words::PACT_NOT_STANDING);
        assert_eq!(fx.v.part.pact_view(&pact).unwrap().epoch, 1);

        let known = [fx.v.first.id(), matched].into();
        fx.delegated(act_kinds::PACT_RESIGN, renew, &known).unwrap();
        assert_eq!(fx.v.part.pact_view(&pact).unwrap().epoch, 2);
        assert_eq!(fx.v.part.pact(&pact).unwrap().made_by, fx.v.person("alice"));
        let end = fx.disconnect(pact, &known).unwrap();
        assert_eq!(fx.v.part.pact_view(&pact).unwrap().state, PactState::Disconnected);
        assert_eq!(fx.v.part.pact(&pact).unwrap().made_by, fx.v.person("alice"));
        let duplicate = fx.disconnect(pact, &[fx.v.first.id(), matched, end].into());
        assert_eq!(duplicate.unwrap_err().word, words::PACT_NOT_STANDING);
    }

    #[test]
    fn live_parents_legacy_bytes_fallback_linear_history_and_stored_form() {
        let mut fx = fixture();
        let terms = fx.read_terms("stored-peer", 1);
        let pact_id = terms.pact_id();
        let matched = fx.match_pact(terms);
        fx.peer_end(pact_id);
        let pact = fx.v.part.pact(&pact_id).unwrap().clone();
        assert!(!pact.moves.signed_acts.is_empty());
        assert!(!pact.moves.peer_ended_acts.is_empty());

        let payload = payload(&PactMake { peer_vault: fx.peer });
        let made = fx.submit("alice", act_kinds::PACT_MAKE, payload, &[fx.v.first.id()].into(), no_opening)
            .unwrap();
        let made_id = PactId::of(&[&made.0.to_stored()]);
        let legacy = fx.v.part.pact(&made_id).unwrap();
        for original in [&pact, legacy] {
            let encoded = core_rows::form::encode(original).unwrap();
            let decoded: Pact = core_rows::form::decode(&encoded).unwrap();
            assert_eq!(&decoded, original);
        }

        // Older rows lack act-indexed proof sets. The one-machine carrier has
        // no delegated opening hook, so exercise its compatibility rule directly.
        let mut ended = pact.clone();
        ended.moves.signed_acts.clear();
        ended.moves.peer_ended_acts.clear();
        let mut live = ended.clone();
        live.moves.endings.clear();
        live.standing = true;
        let mut concurrent = legacy.clone();
        concurrent.moves.endings.insert((PactEndKind::Disconnect, None));
        assert!(!concurrent.moves.is_empty());

        let knows_match = [fx.v.first.id(), matched].into();
        let knows_make = [fx.v.first.id(), made].into();
        let match_history = History::Ancestors(&knows_match);
        let make_history = History::Ancestors(&knows_make);
        for (record, history, ordinary, signed) in [
            (&ended, match_history, false, false),
            (&live, match_history, true, true),
            (legacy, History::Linear, true, false),
            (&pact, History::Linear, false, false),
            (legacy, make_history, true, false),
            (&concurrent, make_history, true, false),
        ] {
            let decision = Decided {
                signer: Some(fx.v.person("bob")),
                unsigned: None,
                seed: tid("seed"),
                act_id: None,
                at: Moment(201),
                history,
                root_holder: Some(fx.v.person("alice")),
                owning: true,
            };
            assert_eq!(known_live_at_parents(record, &decision, false), ordinary);
            assert_eq!(known_live_at_parents(record, &decision, true), signed);
        }
    }
}
