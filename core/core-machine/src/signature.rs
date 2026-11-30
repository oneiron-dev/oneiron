// PORTED FROM crates/oneiron/src/machine_signature.rs @ fc850abbb26
//! A machine's own signature over what it states to the vault's other machines (a job's receipt,
//! a call's receipt). One key path: [`sign_statement`] signs with the machine's signing key in
//! Secret's keystore and names the machine by that key, and [`check_statement`] checks a signature
//! against the key the machine's record holds in this part now. Machine supplies the purpose and
//! the statement; Secret signs and verifies, and the purpose is the domain of the signed bytes.
//!
//! What is not brought: the trait with a store behind it and its error for "the statement names
//! another machine than this install". A machine's name is its key's (design chapter 1, Machine),
//! so the signer's name is derived from the key that signed and cannot differ from it.

use crate::{MachineId, MachinePart, MachineStanding, words};
use core_base::fingerprint::Purpose;
use core_base::register::Refusal;
use core_secret::{KeyHandle, Keystore, Signature};

/// Signs `statement` as this machine: its name (the key's) and its signature under `purpose`.
/// `None`: the keystore holds no such key.
pub fn sign_statement(keystore: &Keystore, key: &KeyHandle, purpose: Purpose, statement: &[u8]) -> Option<(MachineId, Signature)> {
    let machine = MachineId::of_key(&keystore.public(key)?);
    Some((machine, keystore.sign(key, purpose, statement)?))
}

/// Checks that `signature` is `machine`'s over `statement` under `purpose`, against the key its
/// record holds in this part now. A machine with no record, or one that was removed, states
/// nothing here.
pub fn check_statement(part: &MachinePart, machine: &MachineId, purpose: Purpose, statement: &[u8], signature: &Signature) -> Result<(), Refusal> {
    let record = part.record(machine).ok_or_else(|| Refusal::new(words::UNKNOWN_MACHINE, "no machine of this vault with a key by that name"))?;
    if record.standing == MachineStanding::Removed {
        return Err(Refusal::new(words::REMOVED, "this machine was removed, for good"));
    }
    if !core_secret::verify(&record.key, purpose, statement, signature) {
        return Err(Refusal::new(words::BAD_SIGNATURE, "the signature is not this machine's over this statement"));
    }
    Ok(())
}
