//! The owner's export carries his secrets, and the way back in (second pass, gate-j1-8, gate-j1-9).
//!
//! DESIGN.md part 5: "his own export carries his secrets" ("all your data is all your data imo",
//! his, 17 Oct 2026), and "taking secrets out in bulk is a guarded act". Under SE-1 a value that
//! leaves custody is a receipted reveal, so an export is a reveal of each value it carries, in the
//! same two steps as a reveal:
//! 1. [`prepare_export`]: each kept value's record with the reveal counted, its receipt, and a
//!    ticket; the Gate commits them in the export act's commit;
//! 2. [`export_values`]: against the WITNESSED proof of that commit, every carried value is opened
//!    and sealed, all in one bundle ([`SealedValues`]), for the archive under the key the owner's
//!    export names ([`ArchiveKey`]). Replica carries the bundle as one file and never opens it.
//!
//! [`import_values`] opens a bundle with its archive key and puts each value back into custody
//! under the id it had, so the handles in the archive's rows name it again.
//!
//! The DEFAULT form of the Owner's own archive is not that sealed bundle (card T27): the archive
//! "is plaintext and in open formats", and it carries his kept values unless he unticked the box.
//! [`write_custody_section`] is that door, beside `reveal`: after the commit, against its witness,
//! Secret itself writes each kept value with its handle, bindings and placement to the archive's
//! port ([`CustodySection`]); with the box unticked [`write_custody_handles`] writes the handles
//! alone. [`import_kept_value`] puts one entry back. The sealed bundle stays as an option.

use crate::settings::{KEY_ARCHIVE_CARRIES_VALUES, LeavingGuards, refused_by_setting};
use super::{BodyDigest, CommitProof, CustodyReceipt, CustodyRecord, Handle, KEPT_VALUE_LIFE, Kept, PutAsk, PutBy, RevealBasis, SecretValue, ValueMove, ValueState, body_digest, must_be_kept, open_version, put_as};
use crate::broker::{Binding, Placement};
use crate::codec::{Reader, Writer};
use crate::envelope::{Envelope, Secret32, open_with, seal_with, wipe_vec};
use crate::keystore::file_keys::PURPOSE_ARCHIVE_SEAL;
use crate::{Keystore, SecretId, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use zeroize::Zeroizing;

/// The purpose under which the binding of a bundle of values to its archive is framed.
pub const PURPOSE_ARCHIVED_VALUES: Purpose = Purpose::new("secret.archived_values");
const BUNDLE_VERSION: u8 = 1;

/// The key an archive's values are sealed under: handed in as a value, never made or kept here
/// (the owner keeps it, or the host derives it from his passphrase). Not `Clone`, not serde.
/// TRIAL[secret-13]: no key-derivation function is in the manifest, so Secret cannot derive a key from a passphrase; the host hands in 32 bytes.
pub struct ArchiveKey {
    key: Secret32,
}

impl ArchiveKey {
    pub fn from_bytes(bytes: [u8; 32]) -> ArchiveKey {
        ArchiveKey { key: Secret32(bytes) }
    }
}

impl fmt::Debug for ArchiveKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ArchiveKey(..)")
    }
}

/// On what a take-out of values stands. The Gate judged it; Secret records it on each receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportBasis {
    /// The Owner's own export, by his act's id: "never held back by a paywall, a retention rule or
    /// a second approval" (DESIGN.md part 5, "Not limits").
    OwnersOwn { owner: Id, act: Id },
    /// A take-out by someone else: a guarded act the Owner said yes to.
    OwnerYes { by: Id, yes: Id },
}

impl ExportBasis {
    fn to(&self) -> Id {
        match self {
            ExportBasis::OwnersOwn { owner, .. } => *owner,
            ExportBasis::OwnerYes { by, .. } => *by,
        }
    }
    fn reveal_basis(&self) -> RevealBasis {
        match self {
            ExportBasis::OwnersOwn { act, .. } => RevealBasis::OwnerYes(*act),
            ExportBasis::OwnerYes { yes, .. } => RevealBasis::OwnerYes(*yes),
        }
    }
}

/// What an export asks: on what it stands, and the archive the bundle is bound to.
#[derive(Clone, Copy, Debug)]
pub struct ExportAsk {
    pub basis: ExportBasis,
    /// The archive's own id (its manifest names it); the bundle opens only for it.
    pub archive: Id,
}

/// The ticket of an export whose values are not yet sealed. Not `Clone`, not serde.
#[derive(Debug)]
pub struct PendingExport {
    archive: Id,
    entries: Vec<(SecretId, u32, BodyDigest)>,
}

/// A prepared export: each carried value's record with the reveal counted and its receipt (the
/// Gate commits both), the values not carried with their state, and the ticket.
#[derive(Debug)]
pub struct ExportOpened {
    pub records: Vec<CustodyRecord>,
    pub receipts: Vec<CustodyReceipt>,
    /// Values taken back or erased: custody is closed, so they are not carried (no reveal is made
    /// from them, step 3, 1.2).
    pub not_carried: Vec<(SecretId, ValueState)>,
    pub pending: PendingExport,
}

/// Export, first step: every kept value of `records` is counted as a reveal to the person the
/// basis names (SE-1: "where a receipted reveal put them"). Pure; nothing leaves yet.
// TRIAL[secret-16]: an export carries the newest version of each kept value only (a reveal shows the newest); old versions and taken-back values stay behind, so the imported vault cannot mask an old version (SE-4 across an export).
pub fn prepare_export(records: &[CustodyRecord], ask: ExportAsk) -> Result<ExportOpened, Refusal> {
    let mut seen = BTreeSet::new();
    let mut opened = ExportOpened { records: Vec::new(), receipts: Vec::new(), not_carried: Vec::new(), pending: PendingExport { archive: ask.archive, entries: Vec::new() } };
    for record in records {
        if !seen.insert(record.id) {
            return Err(Refusal::new(words::WRONG_SECRET, "a value is named twice in one export"));
        }
        if record.state != ValueState::Kept {
            opened.not_carried.push((record.id, record.state));
            continue;
        }
        let mut next = record.clone();
        next.state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Archive, ValueState::Kept)?;
        next.reveals += 1;
        let version = next.version();
        opened.pending.entries.push((next.id, version, body_digest(&next)));
        opened.receipts.push(CustodyReceipt::Revealed {
            secret: next.id,
            version,
            to: ask.basis.to(),
            why: format!("carried in the archive {}", ask.archive.short()),
            basis: ask.basis.reveal_basis(),
        });
        opened.records.push(next);
    }
    Ok(opened)
}

/// What a value carries into the archive besides its bytes: what custody needs to keep it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedCustody {
    pub place: Place,
    pub bindings: Vec<Binding>,
    pub placement: Placement,
    pub paid: bool,
}

impl CarriedCustody {
    fn of(record: &CustodyRecord) -> CarriedCustody {
        CarriedCustody { place: record.place, bindings: record.bindings.clone(), placement: record.placement.clone(), paid: record.paid }
    }
}

/// The port of the archive's custody section: the host's writer of the archive. Bytes handed here
/// leave custody (the fourth receipted way out; the manifest and the receipt say that the file
/// holds keys). `value` is `None` when the Owner left his secrets out: the handle alone.
pub trait CustodySection {
    fn take_kept_value(&mut self, handle: Handle, custody: &CarriedCustody, value: Option<&[u8]>) -> Result<(), Refusal>;
}

/// The custody section with the box ticked (the default): each carried value's newest version,
/// with its handle, bindings and placement, written to the port only against the WITNESSED proof
/// of the commit that holds every counted record. Gives the number of values written.
pub fn write_custody_section(section: &mut dyn CustodySection, keystore: &Keystore, records: &[CustodyRecord], pending: PendingExport, proof: &dyn CommitProof) -> Result<u32, Refusal> {
    write_custody_section_under(section, keystore, records, pending, proof, &LeavingGuards::DEFAULTS)
}

/// [`write_custody_section`] under the values in force of Secret's Settings, which the Gate reads:
/// with `archive_carries_values` off no value is written and the refusal names that Setting (the
/// Gate writes [`write_custody_handles`] instead).
pub fn write_custody_section_under(
    section: &mut dyn CustodySection,
    keystore: &Keystore,
    records: &[CustodyRecord],
    pending: PendingExport,
    proof: &dyn CommitProof,
    guards: &LeavingGuards,
) -> Result<u32, Refusal> {
    if !guards.archive_carries_values {
        return Err(refused_by_setting(words::ARCHIVE_VALUES_OFF, KEY_ARCHIVE_CARRIES_VALUES, "the archive carries handles only"));
    }
    let carried = carried_records(keystore, records, &pending, proof)?;
    for (record, version) in &carried {
        let mut value = open_version(keystore, record, *version)?;
        let taken = section.take_kept_value(record.handle(), &CarriedCustody::of(record), Some(&value));
        wipe_vec(&mut value);
        taken?;
    }
    Ok(u32::try_from(carried.len()).expect("fewer than 2^32 values"))
}

/// The custody section with the box unticked: every kept value's handle, bindings and placement,
/// and no value. Nothing leaves custody, so it needs no commit and counts no reveal.
pub fn write_custody_handles(section: &mut dyn CustodySection, records: &[CustodyRecord]) -> Result<u32, Refusal> {
    let mut written = 0;
    for record in records.iter().filter(|r| r.state == ValueState::Kept) {
        section.take_kept_value(record.handle(), &CarriedCustody::of(record), None)?;
        written += 1;
    }
    Ok(written)
}

/// The way back in for one entry of a custody section: the value kept again under the id its
/// handle names (version 1 here), with the bindings, placement and paid mark it had. The keystore
/// is saved before the record is given back, so the row may name the key.
pub fn import_kept_value(keystore: &mut Keystore, handle: Handle, custody: CarriedCustody, value: SecretValue, by: Id, now: Moment) -> Result<Kept, Refusal> {
    let kept = import_unsaved(keystore, handle, custody, value, by, now)?;
    keystore.save_changes()?;
    Ok(kept)
}

/// One value kept again, the keystore not yet saved: the caller saves before any row names a key.
fn import_unsaved(keystore: &mut Keystore, handle: Handle, custody: CarriedCustody, value: SecretValue, by: Id, now: Moment) -> Result<Kept, Refusal> {
    let ask = PutAsk { place: custody.place, bindings: custody.bindings, placement: custody.placement, paid: custody.paid, by: PutBy::Owner(by), now };
    put_as(keystore, handle.0, value, ask)
}

/// Every check of an export's second step, before any value is opened: each carried value's
/// record is the counted one the ticket was made for, the witnessed commit holds it, it is kept.
fn carried_records<'r>(keystore: &Keystore, records: &'r [CustodyRecord], pending: &PendingExport, proof: &dyn CommitProof) -> Result<Vec<(&'r CustodyRecord, u32)>, Refusal> {
    let mut carried = Vec::with_capacity(pending.entries.len());
    for (secret, version, digest) in &pending.entries {
        let record = records
            .iter()
            .find(|r| r.id == *secret)
            .ok_or_else(|| Refusal::new(words::WRONG_SECRET, "the record of a carried value was not given"))?;
        if body_digest(record) != *digest {
            return Err(Refusal::new(words::NOT_COMMITTED, "the record given is not the counted record the ticket was made for"));
        }
        digest.witnessed(keystore, proof)?;
        must_be_kept(record)?;
        carried.push((record, *version));
    }
    Ok(carried)
}

/// The values of an archive, sealed under its [`ArchiveKey`] for [`crate::SealPurpose::Archive`]
/// and bound to the archive's id. Ciphertext only: it may be written into the archive as a file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedValues {
    archive: Id,
    count: u32,
    sealed: Envelope,
}

impl SealedValues {
    pub fn archive(&self) -> Id {
        self.archive
    }
    pub fn count(&self) -> u32 {
        self.count
    }
    /// The bytes of the archive's file.
    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("sealed values encode")
    }
    pub fn from_bytes(bytes: &[u8]) -> Option<SealedValues> {
        postcard::from_bytes(bytes).ok()
    }
}

impl fmt::Debug for SealedValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SealedValues(archive {}, {} values, {} bytes)", self.archive.short(), self.count, self.sealed.as_bytes().len())
    }
}

fn bundle_binding(archive: &Id) -> Vec<u8> {
    Id::of(PURPOSE_ARCHIVED_VALUES, &[&archive.to_stored()]).to_stored().to_vec()
}

/// Export, second step: against the WITNESSED proof of the commit that holds every counted
/// record, each carried value's newest version is opened and the whole is sealed for the archive.
/// `records` are the counted records as committed (each is checked against the ticket).
pub fn export_values(keystore: &Keystore, records: &[CustodyRecord], pending: PendingExport, proof: &dyn CommitProof, key: &ArchiveKey) -> Result<SealedValues, Refusal> {
    // Every check before any value is opened; the buffer is sized so that it never grows (a grown
    // buffer leaves an unwiped copy behind).
    let mut carried = Vec::with_capacity(pending.entries.len());
    let mut size = 1 + 4;
    for (record, version) in carried_records(keystore, records, &pending, proof)? {
        let custody = postcard::to_allocvec(&CarriedCustody::of(record)).expect("a custody's public part encodes");
        let sealed_len = record.version_entry(version).and_then(|v| v.sealed.as_ref()).map_or(0, |s| s.as_bytes().len());
        size += 33 + 4 + 4 + custody.len() + 4 + sealed_len;
        carried.push((record, version, custody));
    }
    let mut w = Writer::with_capacity(size);
    w.u8(BUNDLE_VERSION);
    w.count(carried.len());
    for (record, version, custody) in carried {
        let mut value = open_version(keystore, record, version)?;
        w.id(&record.id.0);
        w.u32(version);
        w.bytes(&custody);
        w.bytes(&value);
        wipe_vec(&mut value);
    }
    let sealed = seal_with(&key.key.0, PURPOSE_ARCHIVE_SEAL, &bundle_binding(&pending.archive), &w.buf);
    let count = u32::try_from(pending.entries.len()).expect("fewer than 2^32 values");
    Ok(SealedValues { archive: pending.archive, count, sealed })
}

/// What an import asks: the archive the bundle must be bound to, who brings it in, and when.
#[derive(Clone, Copy, Debug)]
pub struct ImportAsk {
    pub archive: Id,
    pub by: Id,
    pub now: Moment,
}

/// The way back in: opens the bundle with its archive key (refused with `secret.archive_unreadable`
/// for another key, another archive, changed bytes or an unknown form) and puts each value into
/// custody under the id it had (version 1 here), with the bindings, placement and paid mark it had.
/// The keystore is saved before the records are given back, so the rows may name the keys.
pub fn import_values(keystore: &mut Keystore, values: &SealedValues, key: &ArchiveKey, ask: ImportAsk) -> Result<Vec<Kept>, Refusal> {
    let unreadable = |why: &str| Refusal::new(words::ARCHIVE_UNREADABLE, why.to_string());
    if values.archive != ask.archive {
        return Err(unreadable("the values were sealed for another archive"));
    }
    let plain = Zeroizing::new(
        open_with(&key.key.0, PURPOSE_ARCHIVE_SEAL, &bundle_binding(&ask.archive), values.sealed.as_bytes())
            .ok_or_else(|| unreadable("the values do not open under this archive key"))?,
    );
    let mut r = Reader::new(&plain);
    if r.u8() != Some(BUNDLE_VERSION) {
        return Err(unreadable("the values are of an unknown form"));
    }
    let count = r.u32().ok_or_else(|| unreadable("the values' count does not read"))?;
    if count != values.count {
        return Err(unreadable("the values hold another count than their label"));
    }
    let mut kept = Vec::new();
    for _ in 0..count {
        let secret = r.id().map(SecretId).ok_or_else(|| unreadable("a value's id does not read"))?;
        let _version = r.u32().ok_or_else(|| unreadable("a value's version does not read"))?;
        let custody: CarriedCustody = r
            .bytes()
            .and_then(|b| postcard::from_bytes(b).ok())
            .ok_or_else(|| unreadable("a value's custody does not read"))?;
        let value = r.bytes().ok_or_else(|| unreadable("a value's bytes do not read"))?;
        kept.push(import_unsaved(keystore, Handle(secret), custody, SecretValue::new(value.to_vec()), ask.by, ask.now)?);
    }
    if !r.is_done() {
        return Err(unreadable("the values hold bytes after their last value"));
    }
    // Every key is kept before any row names it.
    keystore.save_changes()?;
    Ok(kept)
}
