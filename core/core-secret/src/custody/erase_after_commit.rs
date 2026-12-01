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

use super::{BodyDigest, Closed, CommitProof, CustodyReceipt, CustodyRecord, EndReason, KEPT_VALUE_LIFE, LendRecord, ValueMove, ValueState, body_digest, end_every_open_lend};
use crate::{Keystore, SecretId, WrapKeyHandle, words};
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
    digest: BodyDigest,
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
    ticket.digest.witnessed(keystore, proof)?;
    let retired = retire_unsaved(keystore, &ticket.wraps);
    keystore.forget_values_of(&ticket.secret);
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
    let erased: Vec<CustodyRecord> = records.iter().filter(|r| reads_erased(r)).cloned().collect();
    resume_retires(keystore, &erased)
}

fn reads_erased(record: &CustodyRecord) -> bool {
    record.state == ValueState::Erased && record.versions.iter().all(|v| v.sealed.is_none())
}

/// The keys a committed record no longer needs: every version's when it reads erased or taken
/// back; every version's but the newest when it reads kept (the old key of a rotation). The newest
/// version's key is kept only while that version still holds sealed bytes: a login the issuer ended
/// ([`crate::renewal::end_login`]) reads kept with none, and its last key goes too.
// CHOICE[T27]: the card names "the old key of a rotation" and "a take-back" among the moves that destroy after their commit; read here as: the wrapping keys go, the sealed bytes stay in the record until an erase, and the index of known values stays so the values stay masked (SE-4).
fn no_longer_needed(record: &CustodyRecord) -> Vec<WrapKeyHandle> {
    let newest = record.version();
    let keeps_newest = record.state == ValueState::Kept;
    record.versions.iter().filter(|v| !(keeps_newest && v.number == newest && v.sealed.is_some())).map(|v| v.wrap).collect()
}

/// The second phase of a take-back and of a rotation (card T27, SE-7): against the WITNESSED proof
/// of the commit that put `committed` (the record reading "taken back", or the record with its new
/// version), the keys it no longer needs are retired. From then on a custody record from an older
/// image opens nothing of a taken-back value and no old version of a rotated one (SE-4 "also after
/// a restore"). A take-back or a rotation whose commit is refused retired nothing. The Gate owes
/// the step with `Batch::owe(WORK_RETIRE_KEYS, <the value's id, stored>)`, as an erase does.
pub fn retire_after(keystore: &mut Keystore, committed: &CustodyRecord, proof: &dyn CommitProof) -> Result<KeysRetired, Refusal> {
    body_digest(committed).witnessed(keystore, proof)?;
    let retired = retire_unsaved(keystore, &no_longer_needed(committed));
    keystore
        .save_changes()
        .map_err(|r| Refusal::new(words::KEYSTORE_IO, format!("{}; the keys are retired here and their save is owed", r.why)))?;
    Ok(KeysRetired { secret: committed.id, retired })
}

/// Finishes every retirement a stop left half done, at `open` or `tick`: for each committed record
/// handed in (the record of each `WORK_RETIRE_KEYS` marker), the keys it no longer needs are
/// retired, and the index entries too when it reads erased. Idempotent. A record older than the
/// committed one asks for no key that the newer one still needs (versions only grow, and a state
/// never goes back), so it cannot destroy a live key.
pub fn resume_retires(keystore: &mut Keystore, records: &[CustodyRecord]) -> Result<Vec<KeysRetired>, Refusal> {
    let mut done = Vec::new();
    for record in records {
        let retired = retire_unsaved(keystore, &no_longer_needed(record));
        if reads_erased(record) {
            keystore.forget_values_of(&record.id);
        }
        done.push(KeysRetired { secret: record.id, retired });
    }
    keystore.save_changes()?;
    Ok(done)
}

/// Retires the keys still kept, in memory; the caller saves.
fn retire_unsaved(keystore: &mut Keystore, wraps: &[WrapKeyHandle]) -> u32 {
    let mut retired = 0;
    for w in wraps {
        if keystore.holds_wrapping_key(w) {
            keystore.retire(w);
            retired += 1;
        }
    }
    retired
}
