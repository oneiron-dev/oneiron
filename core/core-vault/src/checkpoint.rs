// PORTED FROM crates/oneiron/src/authority/checkpoint_image/mod.rs @ fc850abbb26 (the head comment as specification; the quorum policy as data: test a_checkpoint_is_taken_only_as_pinned_and_with_the_pinned_quorum)
//! The container of a checkpoint (step 2, 3.3) and the checks a joining machine runs (step 2,
//! 4.5, "A machine that joins later").
//!
//! A checkpoint is a sealed image of the folded state. Vault holds its container: which acts it
//! covers, the quorum policy as data, the fingerprint of the image, and the attestations. What
//! the image holds is every notion's part, put together by the Gate. The checkpoint policy as a
//! signed act is Replica's kind (step 2, 3.3); the count of the 19 Oct 2026 ruling is here as
//! data a policy is made from.

use crate::{ActId, SignedAct, VaultId, part::KIND_FIRST_ACT, vault_id_of, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

core_base::typed_id!(
    /// The id of a checkpoint: the fingerprint of its header.
    pub CheckpointId, "vault.checkpoint"
);

pub const PURPOSE_CHECKPOINT_ATTESTATION: Purpose = Purpose::new("vault.checkpoint_attestation");
pub const PURPOSE_CHECKPOINT_COVERED: Purpose = Purpose::new("vault.checkpoint_covered");
pub const PURPOSE_CHECKPOINT_IMAGE: Purpose = Purpose::new("vault.checkpoint_image");

/// The version of the fold a checkpoint was made under.
pub const FOLD_RULE: u32 = 1;

/// Who must sign a checkpoint, as data.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuorumPolicy {
    /// The eligible roots, ascending, once each. Workers and holders of a Grant do not vote.
    pub eligible: Vec<PublicKey>,
    /// How many distinct eligible roots must sign.
    pub required: u32,
}

impl QuorumPolicy {
    /// A self-host or relay vault: "one signature when one or two eligible roots exist, and two
    /// distinct signatures from three roots on" (owner ruling CHECKPOINT QUORUM = C, 19 Oct 2026).
    /// A stricter policy is made with [`QuorumPolicy::at_least`].
    pub fn owner_roots(eligible: impl IntoIterator<Item = PublicKey>) -> QuorumPolicy {
        let eligible: Vec<PublicKey> = eligible.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        let required = if eligible.len() >= 3 { 2 } else { 1 };
        QuorumPolicy { eligible, required }
    }

    /// A hosted vault: "our host key always signs checkpoints by default" (QUORUM-HOST-ROOT = C,
    /// 5 Nov 2026).
    pub fn our_host(host: PublicKey) -> QuorumPolicy {
        QuorumPolicy { eligible: vec![host], required: 1 }
    }

    /// The same roots with a stricter count; a count can only rise.
    pub fn at_least(mut self, required: u32) -> QuorumPolicy {
        self.required = self.required.max(required);
        self
    }

    /// True when `attestations` hold signatures over `header` by at least `required` distinct
    /// eligible roots.
    pub fn is_met(&self, header: &CheckpointHeader, attestations: &[Attestation]) -> bool {
        let bytes = header.canonical();
        let signers: BTreeSet<PublicKey> = attestations
            .iter()
            .filter(|a| self.eligible.contains(&a.signer))
            .filter(|a| core_secret::verify(&a.signer, PURPOSE_CHECKPOINT_ATTESTATION, &bytes, &a.signature))
            .map(|a| a.signer)
            .collect();
        self.required > 0 && signers.len() as u64 >= u64::from(self.required)
    }
}

/// The header of a sealed image of the folded state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointHeader {
    pub vault: VaultId,
    /// The heads of the covered set: the set is these acts and all their ancestors.
    pub heads: Vec<ActId>,
    /// The fingerprint of the covered set's ids, ascending (the set travels beside the image).
    pub covered: Id,
    pub count: u64,
    pub fold_rule: u32,
    pub quorum: QuorumPolicy,
    /// The fingerprint of the image.
    pub content: Id,
}

impl CheckpointHeader {
    fn canonical(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a checkpoint header encodes")
    }
    pub fn id(&self) -> CheckpointId {
        CheckpointId::of(&[&self.canonical()])
    }
}

/// One root's signature over a header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attestation {
    pub signer: PublicKey,
    pub signature: Signature,
}

/// A checkpoint as it travels: the header, the attestations, the covered set and the image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedCheckpoint {
    pub header: CheckpointHeader,
    pub attestations: Vec<Attestation>,
    /// The ids of every act the image covers, ascending.
    pub covered: Vec<ActId>,
    /// The sealed image of the folded state; its form is the Gate's.
    pub image: Vec<u8>,
}

fn covered_print(covered: &[ActId]) -> Id {
    let bytes: Vec<u8> = covered.iter().flat_map(|a| a.0.to_stored()).collect();
    Id::of(PURPOSE_CHECKPOINT_COVERED, &[&bytes])
}

/// Seals an image: the header names the covered set, its heads, the policy and the image's
/// fingerprint. `covered` must be closed under ancestry; the Gate builds it from the log.
pub fn seal(vault: VaultId, heads: Vec<ActId>, covered: BTreeSet<ActId>, quorum: QuorumPolicy, image: Vec<u8>) -> SealedCheckpoint {
    let covered: Vec<ActId> = covered.into_iter().collect();
    let mut heads = heads;
    heads.sort();
    heads.dedup();
    let header = CheckpointHeader {
        vault,
        heads,
        covered: covered_print(&covered),
        count: covered.len() as u64,
        fold_rule: FOLD_RULE,
        quorum,
        content: Id::of(PURPOSE_CHECKPOINT_IMAGE, &[&image]),
    };
    SealedCheckpoint { header, attestations: Vec::new(), covered, image }
}

/// The checkpoint of a history as a machine holds it, which owner-authorized pairing pins ("a challenge-bound pin to
/// the exact checkpoint", identity hub `#checkpoints`): it covers every act of `acts`, its heads are the acts that no
/// other of them names as a parent, and its image is the acts themselves in id order. It is made from that history
/// alone, so a machine that holds the same history makes the same checkpoint, and a history with one act more,
/// one act less or another act makes another. Roots attest it with [`attest`]; [`check_checkpoint`] takes it only
/// as pinned.
pub fn of_history(vault: VaultId, acts: &[SignedAct], quorum: QuorumPolicy) -> SealedCheckpoint {
    let by_id: std::collections::BTreeMap<ActId, &SignedAct> = acts.iter().map(|act| (act.id(), act)).collect();
    let named: BTreeSet<ActId> = by_id.values().flat_map(|act| act.body.parents.iter().copied()).collect();
    let heads = by_id.keys().filter(|id| !named.contains(id)).copied().collect();
    let image = postcard::to_allocvec(&by_id.values().collect::<Vec<_>>()).expect("the acts of a history encode");
    seal(vault, heads, by_id.keys().copied().collect(), quorum, image)
}

/// A root signs a header.
pub fn attest(ks: &Keystore, key: &KeyHandle, header: &CheckpointHeader) -> Option<Attestation> {
    let signer = ks.public(key)?;
    let signature = ks.sign(key, PURPOSE_CHECKPOINT_ATTESTATION, &header.canonical())?;
    Some(Attestation { signer, signature })
}

/// What a joining machine is given at pairing, on the owner's yes: "a challenge-bound pin to the
/// exact checkpoint, vault genesis, eligible authority roots and quorum policy" (identity hub
/// `#checkpoints`). The challenge is the pairing's (Machine's).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingPin {
    pub vault: VaultId,
    /// `None` when the joining machine takes the whole log from the first act.
    pub checkpoint: Option<CheckpointId>,
    pub quorum: QuorumPolicy,
}

/// The joining machine's first check: the first signed act fingerprints to the vault id it was
/// given at pairing.
pub fn check_first_act(first: &SignedAct, pin: &PairingPin) -> Result<(), Refusal> {
    let b = &first.body;
    if !first.verify() {
        return Err(Refusal::new(words::BAD_SIGNATURE, "the first act's signature does not verify"));
    }
    if b.vault.is_some() || b.kind != KIND_FIRST_ACT || b.seq != 1 || !b.parents.is_empty() {
        return Err(Refusal::new(words::FIRST_ACT_MALFORMED, "this is not a first act"));
    }
    if vault_id_of(first) != pin.vault {
        return Err(Refusal::new(words::FIRST_ACT_NOT_PINNED, "the first act does not fingerprint to the vault id given at pairing"));
    }
    Ok(())
}

/// The joining machine's check of a checkpoint: it is of the pinned vault and is the pinned
/// checkpoint; its covered set and image match the header; and the pinned policy is met. "A
/// received checkpoint cannot choose its own trusted signer set": the pin's policy is used, and
/// a header that names another is refused.
pub fn check_checkpoint(sealed: &SealedCheckpoint, pin: &PairingPin) -> Result<(), Refusal> {
    let h = &sealed.header;
    if h.vault != pin.vault {
        return Err(Refusal::new(words::WRONG_VAULT, "the checkpoint is of another vault"));
    }
    if pin.checkpoint.is_some_and(|c| c != h.id()) {
        return Err(Refusal::new(words::CHECKPOINT_NOT_PINNED, "this is not the checkpoint given at pairing"));
    }
    if h.quorum != pin.quorum {
        return Err(Refusal::new(words::CHECKPOINT_NOT_PINNED, "the checkpoint names a quorum other than the one given at pairing"));
    }
    let ascending = sealed.covered.windows(2).all(|w| w[0] < w[1]);
    if !ascending
        || covered_print(&sealed.covered) != h.covered
        || sealed.covered.len() as u64 != h.count
        || !h.heads.iter().all(|x| sealed.covered.binary_search(x).is_ok())
    {
        return Err(Refusal::new(words::CHECKPOINT_CONTENT, "the covered set does not match the header"));
    }
    if Id::of(PURPOSE_CHECKPOINT_IMAGE, &[&sealed.image]) != h.content {
        return Err(Refusal::new(words::CHECKPOINT_CONTENT, "the image does not match the header"));
    }
    if !pin.quorum.is_met(h, &sealed.attestations) {
        return Err(Refusal::new(words::CHECKPOINT_QUORUM, "too few eligible roots signed the checkpoint"));
    }
    Ok(())
}
