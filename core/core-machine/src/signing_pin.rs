//! A machine's pinned signing key (the owner's ruling ENC-SWITCH-SIGNATURES; the encryption switch's design, part
//! 12): the ML-DSA-87 key beside the machine's Ed25519 key, under which its receipts are signed. A reader on ANOTHER
//! machine judges a receipt by this pin, never by a key the receipt's own signature carries.
//!
//! The pin is a signed act of the machine's own key, `machine.signing_key_pinned`. The act is signed as every act of
//! a machine is, and carries the same key's DUAL signature (Ed25519 + ML-DSA-87, the rule of receipts) over the
//! vault, the machine and the key pinned: the holder of the machine's key proves that it holds the pinned key too,
//! and a key that cannot verify is never pinned. A pin is not replaced: an act that saw another key pinned for the
//! machine is refused, and two different pins made apart leave the machine with NO trusted pin.

use crate::acts::{Handed, Seen, refuse, saw};
use crate::{MachineId, MachinePart, words};
use core_base::fingerprint::Purpose;
use core_base::register::Refusal;
use core_people::ActDraft;
use core_secret::{KeyHandle, Keystore, Signature, SignatureUse, SignatureVerdict, SignerKeys};
use core_vault::VaultId;
use serde::{Deserialize, Serialize};

/// The purpose of the dual signature that proves a machine's pin.
pub const PURPOSE_SIGNING_PIN: Purpose = Purpose::new("machine.signing_key_pinned");

/// The payload of `machine.signing_key_pinned`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningKeyPinned {
    pub machine: MachineId,
    /// The machine's ML-DSA-87 public key.
    pub lattice: Vec<u8>,
    /// The machine's own dual signature over [`pin_message`]: Ed25519 + ML-DSA-87, by the key pinned.
    pub proof: Signature,
}

/// What the proof signs: the vault, the machine and the key pinned. A proof of another vault or machine proves nothing.
pub fn pin_message(vault: VaultId, machine: MachineId, lattice: &[u8]) -> Vec<u8> {
    [&vault.0.to_stored()[..], &machine.0.to_stored()[..], lattice].concat()
}

/// The draft of this machine's pin, made with its kept key: `None` when the key is not kept here. The private half
/// never leaves the keystore; the draft carries the public key and the proof.
pub fn signing_pin_draft(keystore: &Keystore, key: &KeyHandle, vault: VaultId) -> Option<ActDraft> {
    let machine = MachineId::of_key(&keystore.public(key)?);
    let lattice = keystore.signer_keys(key)?.lattice?;
    let proof = keystore.sign_for_use(key, SignatureUse::Receipt, PURPOSE_SIGNING_PIN, &pin_message(vault, machine, &lattice))?;
    Some(ActDraft::of(crate::acts::KIND_SIGNING_KEY_PINNED, &SigningKeyPinned { machine, lattice, proof }))
}

/// `machine.signing_key_pinned`: signed by the machine's own key while it stands, with a proof that meets the rule
/// of receipts under the key pinned, in an act that names its vault.
pub(crate) fn pinned(p: &mut MachinePart, act: &Seen<'_>, x: SigningKeyPinned, h: &Handed<'_>) -> Result<(), Refusal> {
    crate::acts::live_machine(p, &x.machine)?;
    if p.machine_of_key(&act.signer) != Some(x.machine) || !p.stood_for(&x.machine, &act.id, act.parents, h.ancestry) {
        return refuse(words::SIGNER_NOT_ALLOWED, "a machine pins its own signing key, signed by its signing key");
    }
    let Some(vault) = act.vault else {
        return refuse(words::KEY_RECORD_OTHER_VAULT, "a pin binds its vault: this act names none");
    };
    let keys = SignerKeys { classical: act.signer, hash_based: None, lattice: Some(x.lattice.clone()) };
    let verdict = core_secret::verify_verdict(&keys, PURPOSE_SIGNING_PIN, &pin_message(vault, x.machine, &x.lattice), &x.proof);
    if !matches!(verdict, SignatureVerdict::Dual(_)) || !verdict.meets(core_secret::rule_of(SignatureUse::Receipt)) {
        return refuse(words::BAD_SIGNATURE, "the pin's proof is not this machine's dual signature under the key it pins, for this vault");
    }
    let stated = p.signing_pins.entry(x.machine).or_default();
    if stated.iter().any(|(other, by)| *other != x.lattice && by.iter().any(|seen| saw(act.parents, h.ancestry, seen))) {
        return refuse(words::KNOWN_KEY, "a machine's pinned signing key is not replaced");
    }
    stated.entry(x.lattice).or_default().insert(act.id);
    Ok(())
}

impl MachinePart {
    /// The TRUSTED keys a machine's receipts are judged by: its key of Machine's record with the one ML-DSA-87 key
    /// it pinned. `None` while it pinned none, and when two different pins were made apart: then no pin is trusted.
    /// A removed machine keeps its pin: what it signed while it stood is still judged. It gives public keys only.
    pub fn signing_keys_of(&self, machine: &MachineId) -> Option<SignerKeys> {
        let stated = self.signing_pins.get(machine)?;
        let (lattice, _) = stated.iter().next().filter(|_| stated.len() == 1)?;
        Some(SignerKeys { classical: self.machines.get(machine)?.key, hash_based: None, lattice: Some(lattice.clone()) })
    }

    /// Whether the machine has pinned a signing key in a signed act of its own (`machine.signing_key_pinned`), trusted
    /// or not: then stating its pin again publishes nothing new. A vault written before machines pinned their keys
    /// holds a machine's receiving key and no pin for it.
    pub fn has_pinned_a_signing_key(&self, machine: &MachineId) -> bool {
        self.signing_pins.get(machine).is_some_and(|pins| !pins.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{PLAIN, World, word};
    use core_grant::Reach;

    /// The promise: a machine that pinned its key is judged by that pin, and its dual signature verifies under
    /// it. The doors: a pin signed by another key than the machine's, a proof made for another vault, a second
    /// pin of another key that saw the first; and two different pins made apart leave no trusted pin.
    #[test]
    fn a_machine_pins_the_key_its_receipts_are_signed_with_and_no_other_key_pins_for_it() {
        let mut w = World::start_a();
        let owner = w.owner_key.clone();
        let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
        assert!(w.part.signing_keys_of(&laptop).is_none(), "no pin yet");
        let draft = signing_pin_draft(&w.ks, &laptop_key, w.vault).expect("the key is kept here");

        let by_the_owner = w.sign_next(&owner, draft.clone());
        assert_eq!(word(w.fold(&by_the_owner, PLAIN)), words::SIGNER_NOT_ALLOWED);
        let other_vault = signing_pin_draft(&w.ks, &laptop_key, VaultId(MachineId::of(&[b"another vault"]).0)).unwrap();
        let wrong = w.sign_next(&laptop_key, other_vault);
        assert_eq!(word(w.fold(&wrong, PLAIN)), words::BAD_SIGNATURE);
        assert!(w.part.signing_keys_of(&laptop).is_none());

        let pin = w.sign_next(&laptop_key, draft);
        w.fold(&pin, PLAIN).unwrap();
        let pinned = w.part.signing_keys_of(&laptop).expect("pinned");
        assert_eq!(pinned.lattice, w.ks.signer_keys(&laptop_key).unwrap().lattice);
        let signed = w.ks.sign_for_use(&laptop_key, SignatureUse::Receipt, PURPOSE_SIGNING_PIN, b"a receipt's head").unwrap();
        assert!(matches!(core_secret::verify_verdict(&pinned, PURPOSE_SIGNING_PIN, b"a receipt's head", &signed), SignatureVerdict::Dual(_)));

        // A second key cannot be pinned by the fold (a proof under another key does not verify with the machine's
        // classical key), so the reader's rule for two pins made apart is shown on the facts themselves.
        let mut apart = w.part.clone();
        apart.signing_pins.get_mut(&laptop).unwrap().insert(vec![7; 8], [pin.id()].into());
        assert!(apart.signing_keys_of(&laptop).is_none(), "two different pins: none is trusted");
    }
}
