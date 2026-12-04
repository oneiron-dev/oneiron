//! The three starts of step 2, part 4.5, as Vault's share of them: the first signed act, and the
//! chain on which the rooting commit's other acts are signed. The rows and acts of other notions
//! in that commit (People's binding and way back in, Machine's profile, Grant's and Setting's
//! batch acts) are theirs; the Gate puts the commit together.
//!
//! - Start A: the owner's own key signs the first act; the vault's id is its fingerprint.
//! - Start B: our host's key signs it; the Owner holds no key yet.
//! - Start C: no root yet. No signed act and no row of Vault's: [`VaultPart::made`]. "When the
//!   vault is rooted, the rooting install signs one batch act for the rows it holds" [doc,
//!   ARCH-0086 section 1.6]: the rooting is start A or start B over the rows it holds.

use crate::log::{Arrival, append_many};
use crate::part::{FirstAct, KIND_FIRST_ACT, PinnedFirstAct, PostQuantumPins, RootedBy, VaultPart};
use crate::{ActBody, ActId, SignedAct, VaultId, vault_id_of, words};
use core_base::register::{Name, Refusal};
use core_rows::scope::Moment;
use core_secret::{KeyHandle, Keystore, PublicKey, SignatureUse};
use core_rows::store::{Batch, View};
use serde::Serialize;

/// The body of a first act. `nonce` is handed in by the host: nothing below the Gate makes a
/// random number.
pub fn first_act_body(signer: PublicKey, nonce: [u8; 32], rooted_by: RootedBy, at: Moment) -> ActBody {
    ActBody {
        vault: None,
        kind: KIND_FIRST_ACT,
        payload: postcard::to_allocvec(&FirstAct { nonce, rooted_by }).expect("a first act's payload encodes"),
        signer,
        seq: 1,
        parents: Vec::new(),
        at,
        actor: None,
    }
}

/// The first act pins the root's keys of every part and is signed in format 2 under the root's rule (the switch's
/// piece 11): the pin is made while Ed25519 still holds, and the vault's id, the act's fingerprint, binds it.
fn sign_first(ks: &Keystore, key: &KeyHandle, nonce: [u8; 32], rooted_by: RootedBy, at: Moment) -> Result<SignedAct, Refusal> {
    let not_here = || Refusal::new(words::KEY_NOT_HERE, "the keystore does not hold this key");
    let keys = ks.signer_keys(key).ok_or_else(not_here)?;
    let pins = PostQuantumPins::of(&keys).ok_or_else(not_here)?;
    let mut body = first_act_body(keys.classical, nonce, rooted_by, at);
    body.payload = postcard::to_allocvec(&PinnedFirstAct { first: FirstAct { nonce, rooted_by }, pins }).expect("a first act's payload encodes");
    SignedAct::sign_for_use(body, ks, key, SignatureUse::Root).ok_or_else(not_here)
}

/// Start A: the owner's own key signs the first act ("A self-host vault roots in the owner's box").
pub fn start_a(ks: &Keystore, owner_key: &KeyHandle, nonce: [u8; 32], at: Moment) -> Result<Chain, Refusal> {
    Ok(Chain::after(sign_first(ks, owner_key, nonce, RootedBy::OwnerKey, at)?))
}

/// Start B: our host's key signs the first act ("Genesis is the host that runs the engine"). Our
/// host is no person of the vault; the first person holds no key yet.
pub fn start_b(ks: &Keystore, host_key: &KeyHandle, nonce: [u8; 32], at: Moment) -> Result<Chain, Refusal> {
    Ok(Chain::after(sign_first(ks, host_key, nonce, RootedBy::OurHost, at)?))
}

/// Start C: made, not rooted. Vault writes nothing in the first commit.
// CHOICE[C49]: three starts, one with no root yet; the rooting is one commit (`Chain::rooting_batch`).
pub fn start_c() -> VaultPart {
    VaultPart::made()
}

/// One signer's chain of acts in the rooting commit: the first act, then each act after the one
/// before (its number the next one, its parent the act before), all naming the new vault.
#[derive(Clone, Debug)]
pub struct Chain {
    vault: VaultId,
    signer: PublicKey,
    acts: Vec<SignedAct>,
}

impl Chain {
    pub fn after(first: SignedAct) -> Chain {
        Chain { vault: vault_id_of(&first), signer: first.body.signer, acts: vec![first] }
    }
    pub fn vault(&self) -> VaultId {
        self.vault
    }
    pub fn first(&self) -> &SignedAct {
        &self.acts[0]
    }
    pub fn acts(&self) -> &[SignedAct] {
        &self.acts
    }
    fn head(&self) -> ActId {
        self.acts.last().expect("a chain starts with its first act").id()
    }

    /// The body of the next act of this chain, for a kind of any notion; the payload is that
    /// kind's form.
    pub fn next_body<T: Serialize>(&self, kind: Name, payload: &T, at: Moment) -> ActBody {
        ActBody {
            vault: Some(self.vault),
            kind,
            payload: postcard::to_allocvec(payload).expect("a payload encodes"),
            signer: self.signer,
            seq: self.acts.len() as u64 + 1,
            parents: vec![self.head()],
            at,
            actor: None,
        }
    }

    /// Signs the next act and adds it to the chain.
    pub fn sign_next<T: Serialize>(&mut self, ks: &Keystore, key: &KeyHandle, kind: Name, payload: &T, at: Moment) -> Result<&SignedAct, Refusal> {
        let body = self.next_body(kind, payload, at);
        let act = SignedAct::sign(body, ks, key)
            .ok_or_else(|| Refusal::new(words::KEY_NOT_HERE, "the keystore does not hold the chain's signer"))?;
        self.acts.push(act);
        Ok(self.acts.last().expect("just pushed"))
    }

    /// Vault's share of the rooting commit: every act of the chain into the log, in one batch.
    /// The Gate joins it with the other notions' rows and folds the acts in the same commit.
    pub fn rooting_batch(&self, view: &dyn View) -> Result<Batch, Refusal> {
        let (batch, arrivals) = append_many(view, &self.acts)?;
        if arrivals.iter().any(|(_, a)| *a != Arrival::Framed) {
            return Err(Refusal::new(words::ALREADY_IN_LOG, "the rooting commit holds an act that is not new to the log"));
        }
        Ok(batch)
    }
}
