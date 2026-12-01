//! Where lent and revealed bytes go (second pass, gate-j1-3: "`Ports` has no port for lent or
//! revealed bytes; they go to the host, never kept").
//!
//! A lend hands its bytes TO a [`Sandbox`]: the sandbox, or the writer of the file, the lend names
//! (T1 and T2 of ARCH-0069's ladder). A reveal hands them to a [`RevealRecipient`]: the person's or
//! the model's port. Both are traits of this crate, filled by the host through the Gate's ports;
//! each has an empty state that refuses ([`NoSandbox`]: no sandbox, no lend; [`NoRecipient`]: no
//! recipient, no reveal). The bytes are opened, given to the port, and wiped when the call returns:
//! the caller gets a receipt of what was handed, never the bytes. Both require the witnessed proof
//! of the commit that holds the lend row or the counted record (SE-7, SE-1, store-15).

use super::{CommitProof, CustodyRecord, LendRecord, LendState, PendingLend, PendingReveal, body_digest, cleanup_seen_done, must_be_kept, open_version};
use crate::keystore::witness::WitnessedCommit;
use crate::{Keystore, LendId, SecretId, words};
use core_base::register::Refusal;
use zeroize::Zeroizing;

/// What a lend hands its bytes to: the sandbox, or the writer of the file, the lend names.
pub trait Sandbox {
    /// Takes the bytes of one lend into the place `lend.target` names, until `lend.until`. The
    /// bytes are wiped as soon as this returns; the sandbox keeps them only where the lend says
    /// (SE-1). A refusal is passed back as it is, and no byte is then counted as handed over.
    fn take_lent_bytes(&mut self, lend: &LendRecord, bytes: &[u8]) -> Result<(), Refusal>;
    /// True once the clean-up of this ended lend is seen done: the sandbox torn down, the file
    /// seen gone ("the row stays until the file is seen gone", step 3, 1.2).
    fn cleanup_seen_done(&mut self, lend: &LendRecord) -> bool;
}

/// The refusal of a lend on a machine with no sandbox, written once: [`NoSandbox`] answers it, and the Gate
/// answers it before a row says that a lend is open.
pub fn no_sandbox() -> Refusal {
    Refusal::new(words::NO_SANDBOX, "no sandbox is filled on this machine: no lend")
}

/// The refusal of a reveal on a machine with no recipient, written once: [`NoRecipient`] answers it, and the
/// Gate answers it before the record counts a reveal.
pub fn no_recipient() -> Refusal {
    Refusal::new(words::NO_RECIPIENT, "no recipient of a reveal is filled on this machine: no reveal")
}

/// No sandbox: every lend is refused with `secret.no_sandbox`, and no clean-up is ever seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoSandbox;

// TRIAL[secret-20]: no sandbox never sees a clean-up done, and a lend row cannot say its bytes never left (`LendRecord` gets no new field): the Gate records that clean-up done itself.
impl Sandbox for NoSandbox {
    fn take_lent_bytes(&mut self, _lend: &LendRecord, _bytes: &[u8]) -> Result<(), Refusal> {
        Err(no_sandbox())
    }
    fn cleanup_seen_done(&mut self, _lend: &LendRecord) -> bool {
        false
    }
}

/// What a reveal hands its bytes to: the port of the person or the model the reveal names.
pub trait RevealRecipient {
    /// Takes the bytes of one receipted reveal. "A reveal ends the no-secret promise for its
    /// recipient" (ARCH-0069 `#broker-limits`). The bytes are wiped as soon as this returns.
    fn take_revealed_bytes(&mut self, secret: SecretId, version: u32, bytes: &[u8]) -> Result<(), Refusal>;
}

/// No recipient: every reveal is refused with `secret.no_recipient`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoRecipient;

impl RevealRecipient for NoRecipient {
    fn take_revealed_bytes(&mut self, _secret: SecretId, _version: u32, _bytes: &[u8]) -> Result<(), Refusal> {
        Err(no_recipient())
    }
}

/// What a lend handed over: which lend, which version, under which commit. No bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LendHandedOver {
    pub lend: LendId,
    pub version: u32,
    pub commit: WitnessedCommit,
}

/// What a reveal handed over. No bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevealHandedOver {
    pub secret: SecretId,
    pub version: u32,
    pub commit: WitnessedCommit,
}

/// Hands the bytes of a lend to `sandbox`, only against the witnessed commit of the lend row the
/// ticket was made for (SE-7). `lend` is that row as committed (its body is checked against the
/// ticket); `record` is the custody record as it stands. The bytes never reach the caller.
pub fn hand_over_to(
    sandbox: &mut dyn Sandbox,
    keystore: &Keystore,
    record: &CustodyRecord,
    lend: &LendRecord,
    pending: PendingLend,
    proof: &dyn CommitProof,
) -> Result<LendHandedOver, Refusal> {
    if lend.id != pending.lend || body_digest(lend) != pending.digest {
        return Err(Refusal::new(words::NOT_COMMITTED, "the lend given is not the lend row the ticket was made for"));
    }
    let commit = pending.digest.witnessed(keystore, proof)?;
    if record.id != pending.secret {
        return Err(Refusal::new(words::WRONG_SECRET, "the record is of another value"));
    }
    must_be_kept(record)?;
    if lend.state != LendState::Open || !record.open_lends.contains(&lend.id) {
        return Err(Refusal::new(words::LEND_NOT_OPEN, "the lend is no longer open"));
    }
    let bytes = Zeroizing::new(open_version(keystore, record, pending.version)?);
    sandbox.take_lent_bytes(lend, &bytes)?;
    Ok(LendHandedOver { lend: lend.id, version: pending.version, commit })
}

/// Asks the sandbox whether an ended lend's clean-up is done, and gives the lend recorded as
/// cleaned up when it is; refused with `secret.cleanup_not_seen` while it is not (the marker of
/// [`super::WORK_LEND_CLEANUP`] stays, and `tick` asks again).
pub fn cleanup_seen_by(sandbox: &mut dyn Sandbox, lend: &LendRecord) -> Result<LendRecord, Refusal> {
    if lend.state != LendState::Ended {
        return Err(Refusal::new(words::LEND_NOT_OPEN, "only an ended lend is cleaned up"));
    }
    if !sandbox.cleanup_seen_done(lend) {
        return Err(Refusal::new(words::CLEANUP_NOT_SEEN, "the sandbox has not seen the clean-up done; it is tried again"));
    }
    cleanup_seen_done(lend)
}

/// Hands the bytes of a reveal to `recipient`, only against the witnessed commit of the custody
/// record with the reveal counted (SE-1). `record` is that record as committed.
pub fn hand_reveal_to(
    recipient: &mut dyn RevealRecipient,
    keystore: &Keystore,
    record: &CustodyRecord,
    pending: PendingReveal,
    proof: &dyn CommitProof,
) -> Result<RevealHandedOver, Refusal> {
    if record.id != pending.secret {
        return Err(Refusal::new(words::WRONG_SECRET, "the record is of another value"));
    }
    if body_digest(record) != pending.digest {
        return Err(Refusal::new(words::NOT_COMMITTED, "the record given is not the counted record the ticket was made for"));
    }
    let commit = pending.digest.witnessed(keystore, proof)?;
    must_be_kept(record)?;
    let bytes = Zeroizing::new(open_version(keystore, record, pending.version)?);
    recipient.take_revealed_bytes(record.id, pending.version, &bytes)?;
    Ok(RevealHandedOver { secret: record.id, version: pending.version, commit })
}
