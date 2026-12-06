// PORTED FROM crates/oneiron-authority/src/authority/root_appointment.rs @ fc850abbb26 and crates/oneiron/src/authority/host_re_root.rs @ fc850abbb26 (a root moves only from its holder, on its chain; an appointment only by the kit's anchor: tests the_root_is_handed_on_by_the_root_alone, va_11_*, va_7_*)
//! Vault's own kinds of signed act and its part of the folded state (step 2, 3.3; step 3, 1.4:
//! "Vault: the first act, a move of the root, an appointed root, a join of branches").
//!
//! The Gate folds. For every act, in the order of [`crate::order::fold_order`]: [`fold_frame`]
//! (the frame against Vault's part: the vault's id, the signer's sequence), then the standing of
//! the signer (People, Machine, Grant, with the [`Ancestry`] handed to them), then the rule of the
//! notion whose kind it is; for Vault's kinds, [`fold_act`].

use crate::life::{ROOT_LIFE, RootMove, RootState};
use crate::order::Ancestry;
use crate::words;
use crate::{ActId, SignedAct, VaultId};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::act::{ActParts, FoldRule};
use core_secret::{PublicKey, Signature, SignatureVerdict, SignerKeys};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The first signed act: it makes the vault's id (its fingerprint) and its root.
pub const KIND_FIRST_ACT: Name = Name::new("vault.first_act");
/// The root handed on by the key that is the root now.
pub const KIND_ROOT_HANDED_ON: Name = Name::new("vault.root_handed_on");
/// A root appointed by the anchor in the owner's printed kit, after a fork left no root key.
pub const KIND_ROOT_APPOINTED: Name = Name::new("vault.root_appointed");
/// A join of branches: an act whose parents are several heads, that changes nothing else.
pub const KIND_BRANCHES_JOINED: Name = Name::new("vault.branches_joined");
/// The root's post-quantum keys pinned in a vault rooted before format 2: the root's one act signed both ways.
pub const KIND_SIGNER_PINNED: Name = Name::new("vault.signer_pinned");

/// Vault's own kinds of signed act. None of the four is an end of standing (card T2): each makes, moves or keeps the
/// root, or joins branches; a hand-over takes the root from one key only to give it to another.
// CHOICE[C7]: Vault holds the frame and these four kinds; every other kind's rule is its notion's, and the Gate folds.
// CHOICE[C24]: Vault does not answer "is this an owner's proof"; Grant does, with People.
pub const ACT_KINDS: &[Name] = &[KIND_FIRST_ACT, KIND_ROOT_HANDED_ON, KIND_ROOT_APPOINTED, KIND_BRANCHES_JOINED, KIND_SIGNER_PINNED];

/// How the vault is rooted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RootedBy {
    /// Start A: the owner's own key signed the first act ("A self-host vault roots in the owner's box").
    OwnerKey,
    /// Start B: our host's key signed it ("A managed vault roots in the host we run").
    OurHost,
}

/// The payload of the first signed act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstAct {
    /// Handed in by the host. Two first acts of one key still make two vaults (VA-1: "The genesis
    /// entry includes a random 256-bit nonce").
    pub nonce: [u8; 32],
    pub rooted_by: RootedBy,
}

/// The public keys of a signer's post-quantum parts as a vault pins them (the switch's piece 11; design part 12, "a
/// rule cannot repair a pin"): the classical key is the act's signer. Both are whole, so the payload stays positional.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostQuantumPins {
    /// SLH-DSA-SHA2-256s, 64 bytes.
    pub hash_based: Vec<u8>,
    /// ML-DSA-87, 2,592 bytes.
    pub lattice: Vec<u8>,
}

impl PostQuantumPins {
    /// The post-quantum keys of `keys`; `None` unless it holds both.
    pub fn of(keys: &SignerKeys) -> Option<PostQuantumPins> {
        Some(PostQuantumPins { hash_based: keys.hash_based.clone()?, lattice: keys.lattice.clone()? })
    }
    /// The signer's keys of every part: `classical` with these.
    pub fn with(&self, classical: PublicKey) -> SignerKeys {
        SignerKeys { classical, hash_based: Some(self.hash_based.clone()), lattice: Some(self.lattice.clone()) }
    }
}

/// The payload of a first act made since format 2: the first act's fields, then the root's post-quantum pins. A reader
/// of [`FirstAct`] reads the leading fields of it as before; the vault's id, the fingerprint of the act, binds the pins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedFirstAct {
    pub first: FirstAct,
    pub pins: PostQuantumPins,
}

/// The payload of [`KIND_SIGNER_PINNED`]: the act is signed in format 1, which every machine already counts, and
/// `proof` is the same key's format-2 signature, under the root's rule, over the vault and the keys pinned
/// ([`crate::signer_pinned_message`]): the act is signed both ways.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignerPinned {
    pub pins: PostQuantumPins,
    pub proof: Signature,
}

/// The payload of a hand-over of the root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootHandedOn {
    pub to: PublicKey,
}

/// The payload of a hand-over by a root whose keys are pinned (the switch's piece 11): the hand-over's fields, then the
/// incoming root's post-quantum pins with that root's own proof over them ([`SignerPinned`], under the vault's id). A
/// reader of [`RootHandedOn`] reads the leading fields as before; the outgoing root's dual signature binds the whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedRootHandedOn {
    pub handed: RootHandedOn,
    pub pinned: SignerPinned,
}

/// The payload of an appointed root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootAppointed {
    pub to: PublicKey,
}

/// The payload of a join of branches: nothing; the heads it joins are its parents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchesJoined;

/// The key that is the root, by the id of the key, and the act that made it the root. The key's bytes stay with Secret
/// and with the act that named it: Vault's rule reads an act's parts (`ActParts`), which carry the signer by key id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootKey {
    pub key: Id,
    pub since: ActId,
}

/// The root with its key's bytes, for the Gate's readers of [`VaultPart::root`] that sign with the root or compare it
/// with a public key.
// TRIAL[join-b07-9]: the Gate's readers of `VaultPart::root` (core-gate-read fold.rs, folded.rs, judge.rs; core-gate call/sign.rs, open.rs; core-gate-bodies core_body vault.rs, machine.rs, part_b.rs) still take a public key; once they read `root_key` by id, this goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootPublicKey {
    pub key: PublicKey,
    pub since: ActId,
}

/// One step of the root's succession.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Succession {
    pub act: ActId,
    /// The root before; `None` for an appointment after a fork left none.
    pub from: Option<PublicKey>,
    pub to: PublicKey,
}

/// Vault's part of the folded state: the root and its succession, how the vault is rooted, and
/// each signer's sequence (step 2, 4.3, the row "Vault").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultPart {
    state: RootState,
    vault: Option<VaultId>,
    first: Option<ActId>,
    rooted_by: Option<RootedBy>,
    root: Option<RootKey>,
    succession: Vec<Succession>,
    /// Hand-overs that fenced one another (VA-6): none installed its successor.
    fenced: Vec<ActId>,
    seqs: BTreeMap<PublicKey, (u64, ActId)>,
    /// The first act's signer, by its id (TRIAL[join-b07-9]: kept for [`VaultPart::root`] alone).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    keys: BTreeMap<Id, PublicKey>,
    /// The post-quantum keys pinned for a signer, by its key's id: by the first act made since format 2, or by the
    /// root's [`KIND_SIGNER_PINNED`]. A pin is made once and never replaced.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pins: BTreeMap<Id, PostQuantumPins>,
    /// The act that made each pin, by the signer's key id: an act is judged by the pins among its own ancestors
    /// ([`VaultPart::verdict_among`]). A pin with no act here was made before this field and stands for every act.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pinned_by: BTreeMap<Id, ActId>,
    /// Pins a key OFFERED before the act that binds it ([`fold_pins_offered`]), by the offer's id: the key, the pins,
    /// the offer's signer, and the acts naming the key that vouched for it ([`vouch_for_offer`]). Taken at the
    /// binding only when the binding itself, or the act it binds for, vouched for it ([`take_pins_at_binding`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    offered: BTreeMap<ActId, Offer>,
    /// The pins of a key bound by an act BESIDE the binding that counted (two bindings of one key on two branches, S3
    /// of the pin line), by that act: they stand for the acts that descend from it ([`VaultPart::pins_among`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pinned_beside: BTreeMap<ActId, (Id, PostQuantumPins)>,
    /// The hand-over of the root the frame verified last as a dual signature under the root's rule ([`fold_frame`]),
    /// for the rule that reads an act's parts alone ([`VaultRule`]). Never stored: the frame runs before every fold.
    #[serde(skip)]
    root_dual_framed: Option<ActId>,
}

/// What the Gate hands to Vault's rule (step 2, 4.1 rule 2).
// CHOICE[T2]: the frame judges no standing; the Gate proves each end on its own branch (`Ancestry::branch_of`) and judges every other act against the proved ends (`Ancestry::reaches`), with the ancestry of the whole log.
#[derive(Clone, Copy, Debug)]
pub struct Handed<'a> {
    /// The ancestry of the WHOLE log this machine holds, not only of the acts folded so far:
    /// VA-11 counts "every end ... which this machine holds".
    pub ancestry: &'a Ancestry,
    /// The anchor key of the owner's printed kit, from People's part (the recovery root is
    /// People's, step 2, 3.3). `None` when the vault has none.
    // TRIAL[vault-11]: the appointment of a root is Vault's kind, but its signer's standing (the kit's anchor) is People's part.
    pub kit_anchor: Option<PublicKey>,
}

impl VaultPart {
    /// The part of an empty folder, before the first commit.
    pub fn empty() -> VaultPart {
        VaultPart {
            state: RootState::EmptyFolder,
            vault: None,
            first: None,
            rooted_by: None,
            root: None,
            succession: Vec::new(),
            fenced: Vec::new(),
            seqs: BTreeMap::new(),
            keys: BTreeMap::new(),
            pins: BTreeMap::new(),
            pinned_by: BTreeMap::new(),
            offered: BTreeMap::new(),
            pinned_beside: BTreeMap::new(),
            root_dual_framed: None,
        }
    }

    /// The part after the first commit: made, not rooted (start C, and every vault before its
    /// rooting). The first commit writes no row of Vault's: no signed act, no vault id.
    pub fn made() -> VaultPart {
        let mut p = VaultPart::empty();
        p.state = ROOT_LIFE
            .go(RootState::EmptyFolder, RootMove::FirstCommit, RootState::MadeNotRooted)
            .expect("the first commit is a row of the root table");
        p
    }

    pub fn state(&self) -> RootState {
        self.state
    }
    pub fn vault(&self) -> Option<VaultId> {
        self.vault
    }
    pub fn first(&self) -> Option<ActId> {
        self.first
    }
    pub fn rooted_by(&self) -> Option<RootedBy> {
        self.rooted_by
    }
    /// The key that is the root now, by its id.
    pub fn root_key(&self) -> Option<RootKey> {
        self.root
    }
    /// The root with its key's bytes (TRIAL[join-b07-9]). The bytes are those of the first act's signer or of the
    /// last hand-over or appointment that named the key: both are in the part.
    pub fn root(&self) -> Option<RootPublicKey> {
        let r = self.root?;
        Some(RootPublicKey { key: self.public_key_of(&r.key)?, since: r.since })
    }
    fn public_key_of(&self, id: &Id) -> Option<PublicKey> {
        let named = self.succession.iter().rev().map(|s| s.to).chain(self.keys.values().copied());
        named.chain(self.seqs.keys().copied()).find(|k| k.id() == *id)
    }
    pub fn succession(&self) -> &[Succession] {
        &self.succession
    }
    pub fn fenced(&self) -> &[ActId] {
        &self.fenced
    }
    pub fn is_rooted(&self) -> bool {
        self.vault.is_some()
    }
    /// The keys of every part pinned for `signer`; `None` for a signer pinned before format 2 (its acts read legacy).
    pub fn pins_of(&self, signer: &PublicKey) -> Option<SignerKeys> {
        self.pins.get(&signer.id()).map(|pins| pins.with(*signer))
    }
    /// The verdict of an act's signature against its signer's pins: a vault rooted before format 2 and not pinned
    /// since judges by the classical key alone, so every verdict of it says legacy.
    pub fn verdict_of(&self, act: &SignedAct) -> SignatureVerdict {
        act.verify_verdict(&self.pins_of(&act.body.signer).unwrap_or_else(|| SignerKeys::classical_only(act.body.signer)))
    }
    /// The same verdict against the signer's pins made AMONG THE ACT'S OWN ANCESTORS (`ancestry`, the whole log's): a
    /// pin made by an act it did not see is not its pin, so the verdict, and the line it meets, are a function of the
    /// act's ancestry alone and alike in every order of arrival.
    pub fn verdict_among(&self, act: &SignedAct, ancestry: &crate::Ancestry) -> SignatureVerdict {
        let pins = self.pins_among(&act.body.signer, ancestry, &act.id());
        act.verify_verdict(&pins.unwrap_or_else(|| SignerKeys::classical_only(act.body.signer)))
    }
    /// The keys of every part pinned for `signer` by an act among the ancestors of `act` (`ancestry`, the whole
    /// log's): a pin made by an act `act` did not see is not counted for it. `None` where no such pin stands.
    pub fn pins_among(&self, signer: &PublicKey, ancestry: &crate::Ancestry, act: &ActId) -> Option<SignerKeys> {
        let seen = self.pinned_by.get(&signer.id()).is_none_or(|by| ancestry.is_ancestor(by, act));
        let beside = || self.pinned_beside.iter().find(|(by, (key, _))| *key == signer.id() && ancestry.is_ancestor(by, act)).map(|(_, (_, pins))| pins.with(*signer));
        self.pins_of(signer).filter(|_| seen).or_else(beside)
    }
    /// The act from which the pins of the key of this id stand (its binding, the root's own pin act, the first act or
    /// a hand-over); `None` for a key not pinned, or pinned before the act was kept.
    pub fn pinned_by(&self, key: &Id) -> Option<ActId> {
        self.pinned_by.get(key).copied()
    }
    /// The signer's last sequence number in the fold, and its act.
    pub fn seq_of(&self, signer: &PublicKey) -> Option<(u64, ActId)> {
        self.seqs.get(signer).copied()
    }

    /// OWN-OPEN (VA-3), Vault's share: after a change, the vault keeps a root key, or the anchor of the owner's printed
    /// kit can appoint one (a vault rooted by the owner's key, `RootAppointed`). The Gate runs it beside People's,
    /// Grant's and Secret's shares in the commit of a change of keys, owners or recovery (choice C25): it is a check
    /// of the commit, never a rule of the fold. A vault not yet rooted is one machine and passes.
    pub fn root_way_remains(&self, kit_anchor: Option<PublicKey>) -> Result<(), Refusal> {
        let appointable = self.rooted_by == Some(RootedBy::OwnerKey) && kit_anchor.is_some();
        if !self.is_rooted() || self.root.is_some() || appointable {
            return Ok(());
        }
        Err(Refusal::new(words::NO_ROOT_WAY, "after this change the vault has no root key and no kit's anchor can appoint one"))
    }

    /// The owner's first key is enrolled and bound (People's two acts of start B counted): from
    /// now on the account alone no longer vouches (ARCH-0096 section 1.5). The Gate calls it when
    /// People's rule has counted the owner's own binding; the root key stays our host's.
    pub fn owner_key_enrolled(&mut self) -> Result<(), Refusal> {
        self.state = ROOT_LIFE.go(self.state, RootMove::OwnersFirstKey, RootState::Rooted)?;
        Ok(())
    }
}

/// The frame against the folded state, for every act of every kind, in fold order: the vault's
/// id and the signer's sequence. The Gate calls it before the standing and the kind's rule. It
/// answers with the act's parts, verified here, for every notion's `FoldRule` (card T2: each
/// signature is checked once in the fold).
pub fn fold_frame(part: &mut VaultPart, act: &SignedAct) -> Result<ActParts, Refusal> {
    if !act.counts(part.pins_of(&act.body.signer).as_ref()) {
        return Err(Refusal::new(words::BAD_SIGNATURE, "the signature is not the signer's over this act"));
    }
    match act.body.vault {
        None => {
            if part.first.is_some() {
                return Err(Refusal::new(words::SECOND_FIRST_ACT, "this vault already has its first act"));
            }
            if act.body.kind != KIND_FIRST_ACT || act.body.seq != 1 || !act.body.parents.is_empty() {
                return Err(Refusal::new(words::FIRST_ACT_MALFORMED, "an act that names no vault must be a first act"));
            }
        }
        Some(v) => match part.vault {
            None => return Err(Refusal::new(words::NOT_ROOTED, "the vault has no first act yet")),
            Some(ours) if ours != v => return Err(Refusal::new(words::WRONG_VAULT, "the act names another vault")),
            Some(_) => {}
        },
    }
    let expected = part.seqs.get(&act.body.signer).map(|(s, _)| s + 1).unwrap_or(1);
    if act.body.seq != expected {
        let word = if act.body.seq < expected { words::SEQUENCE_REUSED } else { words::SEQUENCE_GAP };
        return Err(Refusal::new(word, format!("the signer's next number is {expected}, not {}", act.body.seq)));
    }
    part.seqs.insert(act.body.signer, (act.body.seq, act.id()));
    part.root_dual_framed = root_dual(part, act).then(|| act.id());
    Ok(act.parts_as_framed())
}

/// Vault's rule for its own kinds, in the one form of a notion's rule (card T1). `Err` means the act counts for
/// nothing, with the word why; a refusal leaves the part as it was.
pub struct VaultRule;

impl FoldRule for VaultRule {
    type Part = VaultPart;
    type Handed<'a> = Handed<'a>;
    fn kinds(&self) -> &[Name] {
        ACT_KINDS
    }
    fn fold_act(&self, part: &mut VaultPart, act: &ActParts, handed: &Handed<'_>) -> Result<(), Refusal> {
        let root_dual = part.root_dual_framed == Some(ActId(act.id));
        fold_parts(part, act, handed, root_dual)
    }
}

/// Vault's rule for a signed act the frame has verified ([`fold_frame`] first). TRIAL[join-b07-9]: the Gate's fold
/// and its replica body still hand a whole signed act; they move to [`VaultRule`] with `SignedAct::parts`.
pub fn fold_act(part: &mut VaultPart, act: &SignedAct, handed: &Handed<'_>) -> Result<(), Refusal> {
    let parts = act.parts_as_framed();
    fold_parts(part, &parts, handed, root_dual(part, act))?;
    if parts.kind == KIND_FIRST_ACT {
        part.keys.insert(parts.signer, act.body.signer);
    }
    Ok(())
}

/// Whether `act` is a hand-over of the root whose own signature, against its signer's pins, is a dual record under the
/// root's rule. Only a hand-over is judged by its verdict in the fold: the frame counted every act already.
fn root_dual(part: &VaultPart, act: &SignedAct) -> bool {
    act.body.kind == KIND_ROOT_HANDED_ON && part.verdict_of(act).meets(core_secret::rule_of(core_secret::SignatureUse::Root))
}

/// `root_dual`: [`root_dual`] of the act, judged where the signed act is held.
fn fold_parts(part: &mut VaultPart, act: &ActParts, handed: &Handed<'_>, root_dual: bool) -> Result<(), Refusal> {
    let id = ActId(act.id);
    let kind = &act.kind;
    if *kind == KIND_FIRST_ACT {
        let first: FirstAct = read(act)?;
        if part.first.is_some() {
            return Err(Refusal::new(words::SECOND_FIRST_ACT, "this vault already has its first act"));
        }
        let (by, to) = match first.rooted_by {
            RootedBy::OwnerKey => (RootMove::RootWithOwnerKey, RootState::Rooted),
            RootedBy::OurHost => (RootMove::RootOnOurHost, RootState::RootedNoOwnerKey),
        };
        part.state = ROOT_LIFE.go(part.state, by, to)?;
        part.vault = Some(crate::vault_id_of_first(&id));
        part.first = Some(id);
        part.rooted_by = Some(first.rooted_by);
        part.root = Some(RootKey { key: act.signer, since: id });
        if let Ok(pinned) = read::<PinnedFirstAct>(act) {
            part.pins.insert(act.signer, pinned.pins);
            part.pinned_by.insert(act.signer, id);
        }
        Ok(())
    } else if *kind == KIND_SIGNER_PINNED {
        let pinned: SignerPinned = read(act)?;
        let root = root_signs(part, act, handed.ancestry)?;
        let (Some(vault), Some(classical)) = (part.vault, part.public_key_of(&root.key)) else {
            return Err(Refusal::new(words::NOT_THE_ROOT, "the vault has no root key now"));
        };
        if part.pins.contains_key(&root.key) {
            return Err(Refusal::new(words::SIGNER_ALREADY_PINNED, "the root's post-quantum keys are pinned already; a pin is never replaced"));
        }
        if !crate::pins_proved(vault, classical, &pinned) {
            return Err(Refusal::new(words::BAD_SIGNATURE, "the proof is not the root's dual signature over the vault and the keys it pins"));
        }
        part.pins.insert(root.key, pinned.pins);
        part.pinned_by.insert(root.key, id);
        Ok(())
    } else if *kind == KIND_ROOT_HANDED_ON {
        let handed_on: RootHandedOn = read(act)?;
        let root = root_signs(part, act, handed.ancestry)?;
        // The switch's piece 11: a root whose keys are pinned hands over by its dual signature under them, and the act
        // names the incoming root's pins with that root's own proof; a pin stands proved or not at all.
        let incoming = read::<PinnedRootHandedOn>(act).ok();
        if part.pins.contains_key(&root.key) && (!root_dual || incoming.is_none()) {
            let why = "the root's keys are pinned: it hands the root on only by its dual signature under them, naming the incoming root's pins and their proof";
            return Err(Refusal::new(words::ROOT_HAND_OVER_UNPROVEN, why));
        }
        if let Some(incoming) = &incoming {
            let vault = part.vault.ok_or_else(|| Refusal::new(words::NOT_ROOTED, "the vault has no first act yet"))?;
            if !crate::pins_proved(vault, handed_on.to, &incoming.pinned) {
                return Err(Refusal::new(words::BAD_SIGNATURE, "the incoming root's pins are not proved by its own dual signature over this vault"));
            }
            if part.pins.get(&handed_on.to.id()).is_some_and(|pins| *pins != incoming.pinned.pins) {
                return Err(Refusal::new(words::SIGNER_ALREADY_PINNED, "the incoming root's keys are pinned already; a pin is never replaced"));
            }
        }
        // VA-6: another hand-over by the same root that this machine holds and that neither
        // builds on this one nor is built on by it fences this one.
        let rivals: Vec<ActId> = handed
            .ancestry
            .acts_of(&KIND_ROOT_HANDED_ON, &root.key)
            .into_iter()
            .filter(|h| handed.ancestry.concurrent(h, &id))
            .collect();
        if !rivals.is_empty() {
            // TRIAL[vault-6]: the first hand-over in fold order counts as closing the fence; the rivals then count for nothing.
            part.state = ROOT_LIFE.go(part.state, RootMove::HandOversConflict, RootState::RootedNoRootKey)?;
            part.root = None;
            part.fenced.push(id);
            part.fenced.extend(rivals);
            part.fenced.sort();
            part.fenced.dedup();
            return Ok(());
        }
        let from = part.public_key_of(&root.key);
        part.state = ROOT_LIFE.go(part.state, RootMove::HandRootOn, RootState::Rooted)?;
        part.succession.push(Succession { act: id, from, to: handed_on.to });
        part.root = Some(RootKey { key: handed_on.to.id(), since: id });
        if let Some(incoming) = incoming {
            part.pins.insert(handed_on.to.id(), incoming.pinned.pins);
            part.pinned_by.entry(handed_on.to.id()).or_insert(id);
        }
        Ok(())
    } else if *kind == KIND_ROOT_APPOINTED {
        let appointed: RootAppointed = read(act)?;
        let next = ROOT_LIFE.go(part.state, RootMove::AppointRoot, RootState::Rooted)?;
        if part.rooted_by != Some(RootedBy::OwnerKey) {
            // "on a vault he hosts himself or runs over a relay" (step 3, 1.4); no staff override (VA-7).
            return Err(Refusal::new(words::APPOINTMENT_NOT_HERE, "a root is appointed only on a vault rooted by the owner's key"));
        }
        if handed.kit_anchor.map(|k| k.id()) != Some(act.signer) {
            return Err(Refusal::new(words::NOT_THE_ANCHOR, "only the anchor in the owner's printed kit appoints a root"));
        }
        part.state = next;
        part.succession.push(Succession { act: id, from: None, to: appointed.to });
        part.root = Some(RootKey { key: appointed.to.id(), since: id });
        Ok(())
    } else if *kind == KIND_BRANCHES_JOINED {
        let _: BranchesJoined = read(act)?;
        if act.parents.len() < 2 {
            return Err(Refusal::new(words::JOIN_MALFORMED, "a join of branches has two or more parents"));
        }
        Ok(())
    } else {
        Err(Refusal::new(words::NOT_VAULT_KIND, format!("{kind} is not a kind of Vault's")))
    }
}

/// A key's pins offered and not yet taken ([`VaultPart`]'s `offered`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Offer {
    key: PublicKey,
    pins: PostQuantumPins,
    signer: PublicKey,
    /// The acts that vouched for the offer: each named the key, has the offer among its parents and the offer's signer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    vouched_by: Vec<ActId>,
}

/// The payload of [`KIND_SIGNER_PINNED`] by a key that VOUCHES for another's pins (the enroller, on a device that
/// does not keep the key it enrols): [`SignerPinned`]'s fields, the key's OWN proof, then the key they pin. A reader of
/// [`SignerPinned`] reads the leading fields as before; [`offered_pins`] reads either form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinOffered {
    pub pinned: SignerPinned,
    pub key: PublicKey,
}

/// The key a [`KIND_SIGNER_PINNED`] act offers pins for, with its pins: the key [`PinOffered`] names, else the act's
/// signer. Nothing is proved here ([`fold_pins_offered`] proves).
pub fn offered_pins(act: &SignedAct) -> Option<(PublicKey, SignerPinned)> {
    if act.body.kind != KIND_SIGNER_PINNED {
        return None;
    }
    match act.read::<PinOffered>() {
        Some(offered) => Some((offered.key, offered.pinned)),
        None => act.read::<SignerPinned>().map(|pinned| (act.body.signer, pinned)),
    }
}

/// The switch's piece 11 at a key's ENROLMENT, BOUND TO THE ENROLMENT (the switch review: a key bound after a raise,
/// and a forged first act): a key that is not the root offers its post-quantum keys by a
/// [`KIND_SIGNER_PINNED`] act BEFORE the act that binds it to its person, and the pins stand only where that act has
/// the offer among its ancestors ([`take_pins_at_binding`]): its signer vouched for exactly these pins by signing over
/// its parents. The offer's proof is the key's own dual signature over the vault and the keys. `bound`: the key's
/// binding act is folded already (an offer after it was vouched by nobody and counts for nothing). What it can NOT
/// reach: the root's pins (the root pins by its own act), a pin made before (never replaced), or any key's standing.
pub fn fold_pins_offered(part: &mut VaultPart, act: &SignedAct, bound: bool) -> Result<(), Refusal> {
    let (key, pinned) = offered_pins(act).ok_or_else(|| Refusal::new(words::NOT_VAULT_KIND, "the act offers no pins that read"))?;
    if part.pins.contains_key(&key.id()) {
        return Err(Refusal::new(words::SIGNER_ALREADY_PINNED, "the key's post-quantum keys are pinned already; a pin is never replaced"));
    }
    if part.root.is_some_and(|root| root.key == key.id()) {
        return Err(Refusal::new(words::NOT_THE_ROOT, "the root pins its keys by its own act"));
    }
    if bound {
        return Err(Refusal::new(words::PIN_NOT_AT_ENROLMENT, "the act that bound this key is held already and does not build on this pin: a key pins before it is bound"));
    }
    let vault = part.vault.ok_or_else(|| Refusal::new(words::NOT_ROOTED, "the vault has no first act yet"))?;
    if !crate::pins_proved(vault, key, &pinned) {
        return Err(Refusal::new(words::BAD_SIGNATURE, "the proof is not the key's own dual signature over the vault and the keys it pins"));
    }
    part.offered.insert(act.id(), Offer { key, pins: pinned.pins, signer: act.body.signer, vouched_by: Vec::new() });
    Ok(())
}

/// The keys with pins offered and not yet taken ([`fold_pins_offered`]).
pub fn keys_offered(part: &VaultPart) -> Vec<PublicKey> {
    let mut keys: Vec<PublicKey> = part.offered.values().map(|offer| offer.key).collect();
    keys.sort();
    keys.dedup();
    keys
}

/// An act that names `key` (its enrolment, its binding, the hold of a way back that brings it in), signed by
/// `signer` with `parents`, VOUCHES for the offer of the key's pins that is one of its parents and that the same key
/// signed: the signer stated exactly those pins by signing over the offer's id. The offer keeps the voucher `by`: only
/// the act that binds the key, or the act it binds for, makes its pins stand ([`take_pins_at_binding`]). An offer some
/// other key signed, or one the act only reaches through older acts, is vouched by nobody. True when an offer is vouched.
pub fn vouch_for_offer(part: &mut VaultPart, key: &PublicKey, signer: &PublicKey, parents: &[ActId], by: ActId) -> bool {
    let mut vouched = false;
    for parent in parents {
        if let Some(offer) = part.offered.get_mut(parent).filter(|offer| offer.key == *key && offer.signer == *signer) {
            offer.vouched_by.push(by);
            vouched = true;
        }
    }
    vouched
}

/// The pins of `key` stand from `bound`, the act that bound the key to its person, when the offers among its ancestors
/// that `vouchers` vouched for ([`vouch_for_offer`]) name ONE set of pins: `vouchers` is the binding itself, and the act
/// it binds for (the enrolment a hosted binding binds, the hold a way back's landing lands). An offer another act or
/// another signer vouched for never pins; two vouched offers with different pins pin none. The pins are judged for an
/// act only where `bound` is among its ancestors ([`VaultPart::pins_among`]). Every offer of the key is spent. True
/// when the key is pinned by it.
pub fn take_pins_at_binding(part: &mut VaultPart, key: &PublicKey, bound: ActId, vouchers: &[ActId], ancestry: &Ancestry) -> bool {
    let Some(pins) = vouched_pins(part, key, bound, vouchers, ancestry).filter(|_| !part.pins.contains_key(&key.id())) else { return false };
    part.pins.insert(key.id(), pins);
    part.pinned_by.insert(key.id(), bound);
    true
}

/// S3 of the pin line, two bindings of one key on two branches: `bound` binds the key BESIDE the binding that counted
/// (People's `note_bound_beside`), and the pins it vouched for ([`take_pins_at_binding`]'s rule) stand for the acts that
/// descend from it ([`VaultPart::pins_among`]), never for the key's other acts. True when it pins.
pub fn take_pins_beside(part: &mut VaultPart, key: &PublicKey, bound: ActId, vouchers: &[ActId], ancestry: &Ancestry) -> bool {
    let Some(pins) = vouched_pins(part, key, bound, vouchers, ancestry) else { return false };
    part.pinned_beside.insert(bound, (key.id(), pins));
    true
}

/// The one set of pins of `key` that `vouchers` vouched for among `bound`'s ancestors, or none; every offer of the key
/// among those ancestors is spent, and an offer on a branch beside `bound` stays for a binding on its branch.
fn vouched_pins(part: &mut VaultPart, key: &PublicKey, bound: ActId, vouchers: &[ActId], ancestry: &Ancestry) -> Option<PostQuantumPins> {
    let mut vouched: Vec<&PostQuantumPins> = Vec::new();
    for (id, offer) in &part.offered {
        if offer.key == *key && offer.vouched_by.iter().any(|by| vouchers.contains(by)) && ancestry.is_ancestor(id, &bound) && !vouched.contains(&&offer.pins) {
            vouched.push(&offer.pins);
        }
    }
    let pins = match vouched.as_slice() {
        [one] => Some((*one).clone()),
        _ => None,
    };
    part.offered.retain(|id, offer| offer.key != *key || !ancestry.is_ancestor(id, &bound));
    pins
}

/// The pins a key brings IN the act that binds it, which that key itself signs (an invitee's accept): the act vouches
/// for its own pins, and they stand from it when they are the key's own dual signature over the vault and the keys.
/// What it can NOT reach: a key pinned already (a pin is never replaced), the root, any key but `key`. True when the
/// key is pinned by it.
pub fn pin_at_own_binding(part: &mut VaultPart, key: &PublicKey, pinned: &SignerPinned, bound: ActId) -> bool {
    let Some(vault) = part.vault else { return false };
    if part.pins.contains_key(&key.id()) || part.root.is_some_and(|root| root.key == key.id()) || !crate::pins_proved(vault, *key, pinned) {
        return false;
    }
    part.pins.insert(key.id(), pinned.pins.clone());
    part.pinned_by.insert(key.id(), bound);
    true
}

/// The owner's ruling of 1 Dec 2026: the holder of the root always stays. An end of standing (card T2) that would
/// take standing from the key that is the root now counts for nothing: the root leaves only by a hand-over, which
/// settles by VA-6. So two Owners removing each other never leave the vault without an Owner: the root's holder
/// stays, in every arrival order. The Gate asks this with the keys an end would take standing from, before the end
/// is proved.
pub fn end_spares_root(part: &VaultPart, taken: &[PublicKey]) -> Result<(), Refusal> {
    match part.root {
        Some(root) if taken.iter().any(|k| k.id() == root.key) => {
            Err(Refusal::new(words::ROOT_STAYS, "an end does not take standing from the root's holder; the root is handed on"))
        }
        _ => Ok(()),
    }
}

/// The signer is the root now, and the act that made it the root is among this act's ancestors
/// (VA-11, for the one power Vault keeps: the root's).
fn root_signs(part: &VaultPart, act: &ActParts, ancestry: &Ancestry) -> Result<RootKey, Refusal> {
    let root = part.root.ok_or_else(|| Refusal::new(words::NOT_THE_ROOT, "the vault has no root key now"))?;
    if root.key != act.signer {
        return Err(Refusal::new(words::NOT_THE_ROOT, "the signer is not the root now"));
    }
    if !ancestry.is_ancestor(&root.since, &ActId(act.id)) {
        return Err(Refusal::new(words::NOT_ON_ROOT_CHAIN, "the act does not build on the act that made its signer the root"));
    }
    Ok(root)
}

fn read<T: for<'a> Deserialize<'a>>(act: &ActParts) -> Result<T, Refusal> {
    postcard::from_bytes(&act.payload).map_err(|_| Refusal::new(words::PAYLOAD_UNREADABLE, format!("the payload is not a {}", act.kind)))
}
