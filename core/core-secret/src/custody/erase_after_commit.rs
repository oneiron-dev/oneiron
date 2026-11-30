//! The erase in two phases (second pass; gate-j1-5, secret-4).
//!
//! Custody spans two stores of state with no one commit: the keystore (Secret's own) and the
//! custody rows (the Store's). The only order that loses nothing: what is ADDED goes into the
//! keystore before a row names it, and what is DESTROYED leaves the keystore only after the row
//! that releases it has committed. So an erase is:
//! 1. [`prepare_erase`]: the rows (the record reading "erased", its sealed bytes dropped; every open
//!    lend ended) and a ticket. Nothing in the keystore changes. The Gate commits the rows with the
//!    receipt and the marker `Batch::owe(WORK_RETIRE_KEYS, <the value's id, stored>)`;
//! 2. [`finish_erase`]: the wrapping keys retired and the value's entries of the known-value index
//!    dropped, only against the witnessed proof of that commit; the Gate then clears the marker;
//! 3. after a crash between the two, the committed record reads "erased" while its keys are still
//!    kept, and its marker is still there: [`resume_erases`], at `open` or `tick`, finishes it.
//!
//! A prepared erase whose commit is refused, stale, or held for an ask destroyed nothing.
//! "Erasing" is not a state of its own: `ValueState` gets no new variant (others match on it). It
//! is the committed record reading `Erased` while the keystore still holds a key it names.

use super::{Closed, CommitProof, CustodyReceipt, CustodyRecord, EndReason, KEPT_VALUE_LIFE, LendRecord, ValueMove, ValueState, body_digest, end_every_open_lend};
use crate::{Keystore, SecretId, WrapKeyHandle, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};

/// The work owed by an erase's commit until its keys are retired. The Gate writes
/// `Batch::owe(WORK_RETIRE_KEYS, <the value's id, stored>)` in the erase's commit and clears it once
/// [`finish_erase`] or [`resume_erases`] has retired the keys.
pub const WORK_RETIRE_KEYS: Name = Name::new("secret.retire_keys");

/// The ticket of a prepared erase: which value, the digest of its record reading "erased", and the
/// wrapping keys to retire. Not `Clone`, not serde; consumed by [`finish_erase`].
#[derive(Debug)]
pub struct EraseTicket {
    secret: SecretId,
    digest: Id,
    wraps: Vec<WrapKeyHandle>,
}

impl EraseTicket {
    pub fn secret(&self) -> SecretId {
        self.secret
    }
}

/// A prepared erase: the rows to commit (as a take back gives them) and the ticket.
#[derive(Debug)]
pub struct ErasePrepared {
    pub closed: Closed,
    pub ticket: EraseTicket,
}

/// What retiring a value's keys did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeysRetired {
    pub secret: SecretId,
    /// Wrapping keys retired by this call (0 when an earlier call had retired them all).
    pub retired: u32,
}

/// Erase, first phase (row "erase", from kept or taken back): the record as it will read once
/// erased (state erased, every version's sealed bytes dropped, no open lend) and every open lend
/// ended (SE-5). PURE: the keystore is not touched, so nothing is lost if the commit never lands.
pub fn prepare_erase(record: &CustodyRecord, open_lends: &[LendRecord]) -> Result<ErasePrepared, Refusal> {
    let state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Erase, ValueState::Erased)?;
    // TRIAL[secret-7]: the table's "any" is read as "kept or taken back", and an erase ends every open lend as a take back does.
    let ended = end_every_open_lend(record, open_lends, EndReason::Erased)?;
    let mut next = record.clone();
    for v in &mut next.versions {
        v.sealed = None;
    }
    next.state = state;
    next.open_lends.clear();
    let receipt = CustodyReceipt::Erased {
        secret: record.id,
        versions_retired: u32::try_from(next.versions.len()).expect("fewer than 2^32 versions"),
        lends_ended: ended.iter().map(|l| l.id).collect(),
    };
    let ticket = EraseTicket { secret: record.id, digest: body_digest(&next), wraps: next.versions.iter().map(|v| v.wrap).collect() };
    Ok(ErasePrepared { closed: Closed { record: next, ended, receipt }, ticket })
}

/// Erase, second phase: every version's wrapping key retired and the value's entries of the
/// known-value index dropped (SE-6), only against the WITNESSED proof of the commit that put the
/// record reading "erased" (refused with `secret.witness_missing`, `secret.witness_invalid` or
/// `secret.not_committed` otherwise, and then nothing is retired).
// CHOICE[C30]: in an erase Secret retires the keys; Memory, the Store, Replica and the Gate do the rest.
pub fn finish_erase(keystore: &mut Keystore, ticket: EraseTicket, proof: &dyn CommitProof) -> Result<KeysRetired, Refusal> {
    keystore.verify_commit(proof, &ticket.digest)?;
    let retired = retire_unsaved(keystore, ticket.secret, &ticket.wraps);
    // A failed save leaves the keys retired in memory and the change unsaved: the marker stays, and
    // `resume_erases` saves it at the next `tick`.
    keystore
        .save_changes()
        .map_err(|r| Refusal::new(words::KEYSTORE_IO, format!("{}; the keys are retired here and their save is owed", r.why)))?;
    Ok(KeysRetired { secret: ticket.secret, retired })
}

/// Finishes every erase a crash left half done: for each record handed in that reads "erased" with
/// every sealed version dropped (the record [`prepare_erase`] gives), the keys it names that are
/// still kept are retired and its index entries dropped; the keystore is saved. A record that does
/// not read so is left alone and not listed, so its marker stays. Idempotent.
///
/// The records are the Gate's to read from its view: the record of each `WORK_RETIRE_KEYS` marker.
/// TRIAL[secret-12]: no proof outlives the process that committed, so Secret cannot check that a record handed here was committed; only a record that reads erased is ever acted on.
pub fn resume_erases(keystore: &mut Keystore, records: &[CustodyRecord]) -> Result<Vec<KeysRetired>, Refusal> {
    let mut done = Vec::new();
    for record in records {
        if record.state != ValueState::Erased || record.versions.iter().any(|v| v.sealed.is_some()) {
            continue;
        }
        let wraps: Vec<WrapKeyHandle> = record.versions.iter().map(|v| v.wrap).collect();
        let retired = retire_unsaved(keystore, record.id, &wraps);
        done.push(KeysRetired { secret: record.id, retired });
    }
    keystore.save_changes()?;
    Ok(done)
}

/// Retires the keys still kept and drops the index entries, in memory; the caller saves.
fn retire_unsaved(keystore: &mut Keystore, secret: SecretId, wraps: &[WrapKeyHandle]) -> u32 {
    let mut retired = 0;
    for w in wraps {
        if keystore.holds_wrapping_key(w) {
            keystore.retire(w);
            retired += 1;
        }
    }
    keystore.forget_values_of(&secret);
    retired
}
