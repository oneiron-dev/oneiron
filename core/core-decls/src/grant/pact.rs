//! A pact between two vaults (need G52): the terms both Owners sign, an Owner's proof over them, how a pact
//! ends, and the state a pact is in. Data only: the fold of a pact's moves and every judgement under a pact are
//! `core-grant`'s (`core_grant::pact`); the Gate signs (step J6). A pack prepares and shows these; it can NOT sign
//! a proof, make a pact live, or reach any row of a vault through them.

use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

core_base::typed_id!(
    /// The id of a pact with another vault, under which guest Grants are given. A pact of two-Owner terms has the
    /// same id in both vaults ([`PactTerms::pact_id`]).
    pub PactId, "grant.pact"
);

/// What a guest Grant may give. "Cannot widen is an encoding fact" (ARCH-0043 `#guest-grants`): the type holds
/// only reading and proposing back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GuestPower {
    Read,
    Propose,
}

/// One party of a pact: a vault, and the key record its Owner's proofs are checked by. `key` is the stored form
/// of a public key (its format byte, then the key), never bytes of a fixed length (the switch's design v2, part 6).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PactParty {
    pub vault: Id,
    pub key: Vec<u8>,
}

/// One thing a party shows the other: a place (with what lies under it) and what the other vault's guests may do
/// there. It can NOT name a roster, a Grant, a secret or a log: a place only.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PactShare {
    pub place: Place,
    pub powers: BTreeSet<GuestPower>,
}

/// The terms of one epoch of a pact: the two parties with their key records, in the order of their vault ids,
/// and what each shows the other. Both Owners sign exactly these bytes ([`PactTerms::signed_bytes`]); a pact is
/// live only under terms that carry both proofs. No expiry and no label: a date or a name grants nothing.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PactTerms {
    /// Chosen by the vault that offers first; with the two vaults it makes the pact's id. A pact made again after
    /// an end has a new one.
    pub opening: Id,
    /// 1 for the first match; a re-signing (a widening, a new key record) is a higher epoch.
    pub epoch: u64,
    /// The two vaults, the lower id first.
    pub parties: [PactParty; 2],
    /// `shows[i]`: what `parties[i]` shows the other party.
    pub shows: [BTreeSet<PactShare>; 2],
}

/// The purpose under which an Owner signs a pact's terms.
pub const PURPOSE_PACT_TERMS: Purpose = Purpose::new("grant.pact_terms");
/// The purpose under which an Owner signs the end of a pact.
pub const PURPOSE_PACT_ENDING: Purpose = Purpose::new("grant.pact_ending");

impl PactTerms {
    /// Terms of two parties, each with what it shows the other, put in the one order (the lower vault id first)
    /// whoever writes them.
    pub fn new(opening: Id, epoch: u64, a: (PactParty, BTreeSet<PactShare>), b: (PactParty, BTreeSet<PactShare>)) -> PactTerms {
        let (first, second) = if a.0.vault <= b.0.vault { (a, b) } else { (b, a) };
        PactTerms { opening, epoch, parties: [first.0, second.0], shows: [first.1, second.1] }
    }
    /// The pact's id: of the two vaults and the opening, so terms of every epoch name the same pact.
    pub fn pact_id(&self) -> PactId {
        PactId::of(&[&self.parties[0].vault.to_stored(), &self.parties[1].vault.to_stored(), &self.opening.to_stored()])
    }
    /// The index of a vault among the parties.
    pub fn party_of(&self, vault: &Id) -> Option<usize> {
        self.parties.iter().position(|p| p.vault == *vault)
    }
    /// The bytes an Owner signs: the stored form of the terms (`core_rows::form`), signed under
    /// [`PURPOSE_PACT_TERMS`].
    pub fn signed_bytes(&self) -> Vec<u8> {
        core_rows::form::encode(self).expect("terms hold ids, bytes, places and sets, which have a stored form")
    }
}

/// One Owner's own proof over a pact statement (terms, or an end): the signature, in the stored form of a
/// signature, by the key record of the party `vault`. A proof says nothing by itself: `core-grant` checks it
/// against the key record the terms name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PactProof {
    pub vault: Id,
    pub signature: Vec<u8>,
}

/// How a pact ends. Either Owner ends it alone and an end is final; nothing is erased on either side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PactEndKind {
    /// Both directions stop; what arrived stays, marked stale.
    Disconnect,
    /// Both directions stop and the pact is over for good. Outranks a disconnect.
    Dissolve,
}

/// What an Owner signs to end a pact ([`PURPOSE_PACT_ENDING`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PactEnding {
    pub pact: PactId,
    pub kind: PactEndKind,
}

impl PactEnding {
    /// The bytes an Owner signs to end a pact.
    pub fn signed_bytes(&self) -> Vec<u8> {
        core_rows::form::encode(self).expect("an ending holds an id and a kind, which have a stored form")
    }
}

/// A pact's state, as `core-grant` folds it from the pact's moves. The order of rank, highest first: dissolved,
/// disconnected, then the epoch of a live pact (need G52). Only `Live` lets a guest Grant count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PactState {
    /// Terms offered, sent or received, and no epoch signed by both Owners: grants nothing.
    Offered,
    /// The highest epoch signed by both Owners has exactly one set of terms.
    Live,
    /// The highest epoch signed by both Owners has two different sets of terms: nothing counts until a higher
    /// epoch is signed by both.
    Suspended,
    Disconnected,
    Dissolved,
}

impl PactState {
    /// Whether the state is an end (final).
    pub fn is_ended(&self) -> bool {
        matches!(self, PactState::Disconnected | PactState::Dissolved)
    }
}

/// The scoped read of one pact: its own record and nothing of the vault's Grants, roster or rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactView {
    pub pact: PactId,
    /// The other vault.
    pub peer_vault: Id,
    pub state: PactState,
    /// The highest epoch signed by both Owners; 0 when none.
    pub epoch: u64,
    /// The terms of that epoch: the signed ceiling. `None` unless live.
    pub ceiling: Option<PactTerms>,
    /// The terms in force: the ceiling met with every narrowing of its epoch. `None` unless live.
    pub in_force: Option<PactTerms>,
    /// Terms offered and not (yet) signed by both, in their stored order. They grant nothing.
    pub offered: Vec<PactTerms>,
}
