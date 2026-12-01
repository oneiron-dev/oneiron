//! Custody of a kept value, and its lends (step 3, 1.2: "Two lives: the kept value, and a lend of
//! it").
//!
//! Each move here is called by the Gate after it judged the act. A move gives back the row bodies
//! the Gate writes ([`CustodyRecord`] in [`TABLE_CUSTODY`], [`LendRecord`] in [`TABLE_LEND`]) and
//! the body of the receipt ([`CustodyReceipt`]); it writes no row. The keystore is Secret's own, the
//! other store of custody's state, and the two share no commit. So every move has TWO PHASES in ONE
//! order, by its direction (card T27, SE-7): what ADDS is saved in the keystore first, as pending,
//! and the commit then names it ([`deposit`], then [`put_deposited`] or [`rotate_deposited`]); what
//! DESTROYS commits its intent first and destroys after it ([`prepare_erase`], then
//! [`finish_erase`]; [`take_back`] or a rotation, then [`retire_after`]); what LETS BYTES OUT commits its record and receipt first and hands the bytes
//! to a port after it ([`hand_over_to`], [`hand_reveal_to`], [`write_custody_section`]). A step cut
//! between its two phases is finished at `open` ([`resume_retires`], [`sweep_deposits`]). Neither
//! phase needs the Store's writer held: the first is done before the commit, the second after it.
//!
//! The bytes of a kept value leave custody in three ways only, each against a value the caller
//! cannot make by itself (SE-1, SE-7):
//! - a lend: [`lend`] or [`renew`] gives a [`PendingLend`]; [`hand_over`] gives the [`LentValue`]
//!   only against a [`CommitProof`] that holds the committed lend row;
//! - a reveal: [`reveal`] gives a [`PendingReveal`]; [`hand_reveal`] gives the [`RevealedValue`]
//!   only against a [`CommitProof`] that holds the committed custody row with the reveal counted;
//! - a use without showing: [`crate::broker::admit_use`] gives an admitted use, consumed by
//!   [`crate::broker::place`], which places the bytes into one request for the broker's send.
//!
//! TRIAL[secret-9]: the types hold "no path from a kept value to plain bytes but these three"; they cannot hold "no other module ever holds the bytes" (an exposed `&[u8]` can be copied; a written value was in the writer's hands first).
//!
//! Second pass (NOTES.md, "Second pass"): every move that destroys runs in two phases, after the
//! commit and against its witness ([`prepare_erase`], [`finish_erase`], [`resume_erases`]); lent
//! and revealed bytes go to a port, never to the caller ([`hand_over_to`], [`hand_reveal_to`]);
//! the owner's export carries his values sealed for the archive ([`prepare_export`],
//! [`export_values`], [`import_values`]).

mod deposit;
mod erase_after_commit;
mod export;
mod handing;

pub use deposit::{
    DepositsSwept, PURPOSE_TRAVELLING_VALUE, PendingDeposit, PendingHandle, ResolvedDeposit, deposit, deposit_travelled, put_deposited, put_resolved, resolve_deposit, rotate_deposited, rotate_resolved,
    seal_value_for_custody, sweep_deposits,
};
pub use erase_after_commit::{ErasePrepared, EraseTicket, KeysRetired, WORK_RETIRE_KEYS, finish_erase, prepare_erase, resume_erases, resume_retires, retire_after};
pub use export::{
    ArchiveKey, CarriedCustody, CustodySection, ExportAsk, ExportBasis, ExportOpened, ImportAsk, PURPOSE_ARCHIVED_VALUES, PendingExport,
    SealedValues, export_values, import_kept_value, import_values, prepare_export, write_custody_handles, write_custody_section, write_custody_section_under,
};
pub use handing::{LendHandedOver, NoRecipient, NoSandbox, RevealHandedOver, RevealRecipient, Sandbox, cleanup_seen_by, hand_over_to, hand_reveal_to, no_recipient, no_sandbox};

use crate::settings::{KEY_LEND_NEEDS_BASIS, KEY_REVEAL_NEEDS_BASIS, LeavingGuards, refused_by_setting};
use crate::envelope::wipe_vec;
use crate::keystore::witness::CommitWitness;
use crate::{Keystore, LendId, SecretId, WrapKeyHandle, words};
use crate::broker::{Binding, Placement};
use crate::envelope::Envelope;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Life, Name, Refusal, Row};
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// The table of custody records, one per kept value.
pub const TABLE_CUSTODY: Name = Name::new("secret.custody");
pub const KIND_CUSTODY_RECORD: Name = Name::new("secret.custody_record");
/// The table of lends.
pub const TABLE_LEND: Name = Name::new("secret.lend");
pub const KIND_LEND: Name = Name::new("secret.lend_record");
/// The work owed when a lend ends: its clean-up, "tried again until it is seen done" (step 3, 1.2).
/// The Gate writes `Batch::owe(WORK_LEND_CLEANUP, <the lend's id, stored>)`.
pub const WORK_LEND_CLEANUP: Name = Name::new("secret.lend_cleanup");

/// The purpose a kept value's version is sealed for.
pub const PURPOSE_KEPT_VALUE_SEAL: Purpose = Purpose::new("secret.kept_value_seal");
/// The purpose of the digest of a committed row body ([`committed_body_digest`]).
pub const PURPOSE_COMMITTED_BODY: Purpose = Purpose::new("secret.committed_body");

// ---------------------------------------------------------------------------------------------
// The two lives (step 3, 1.2)
// ---------------------------------------------------------------------------------------------

/// The states of a kept value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueState {
    Absent,
    Kept,
    TakenBack,
    Erased,
}

/// The moves of a kept value. "Lifted out of a write" is the same row as put (step 3, 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueMove {
    Put,
    Use,
    Lend,
    Reveal,
    /// The Owner's own archive carries the value (card T27: the fourth receipted way out).
    Archive,
    Rotate,
    TakeBack,
    Erase,
}

/// The life of a kept value, in the order of step 3's table 1.2. The table's row "use, with no
/// binding" is the refusal of the row "use": it changes no state, so it is the Refusal with the
/// word `secret.no_binding` that [`crate::broker::admit_use`] gives, not a row of its own.
pub static KEPT_VALUE_LIFE: Life<ValueState, ValueMove> = Life {
    of: "Secret, step 3 1.2 (the kept value)",
    rows: &[
        Row { from: ValueState::Absent, by: ValueMove::Put, to: ValueState::Kept, keeps: &["SE-1", "SE-2", "SE-7", "SE-8"] },
        Row { from: ValueState::Kept, by: ValueMove::Use, to: ValueState::Kept, keeps: &["SE-1", "SE-3"] },
        Row { from: ValueState::Kept, by: ValueMove::Lend, to: ValueState::Kept, keeps: &["SE-1", "SE-3", "SE-7"] },
        Row { from: ValueState::Kept, by: ValueMove::Reveal, to: ValueState::Kept, keeps: &["SE-1", "SE-3", "SE-7"] },
        Row { from: ValueState::Kept, by: ValueMove::Archive, to: ValueState::Kept, keeps: &["SE-1", "SE-7", "SE-9"] },
        Row { from: ValueState::Kept, by: ValueMove::Rotate, to: ValueState::Kept, keeps: &["SE-4", "SE-5", "SE-7", "SE-8"] },
        Row { from: ValueState::Kept, by: ValueMove::TakeBack, to: ValueState::TakenBack, keeps: &["SE-4", "SE-5"] },
        Row { from: ValueState::Kept, by: ValueMove::Erase, to: ValueState::Erased, keeps: &["SE-5", "SE-6", "SE-7"] },
        Row { from: ValueState::TakenBack, by: ValueMove::Erase, to: ValueState::Erased, keeps: &["SE-6", "SE-7"] },
    ],
};

/// The states of a lend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LendState {
    Absent,
    Open,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LendMove {
    Lend,
    Renew,
    End,
}

/// The life of a lend, in the order of step 3's table 1.2.
pub static LEND_LIFE: Life<LendState, LendMove> = Life {
    of: "Secret, step 3 1.2 (a lend)",
    rows: &[
        Row { from: LendState::Absent, by: LendMove::Lend, to: LendState::Open, keeps: &["SE-1", "SE-7"] },
        Row { from: LendState::Open, by: LendMove::Renew, to: LendState::Open, keeps: &["SE-3", "SE-5", "SE-7"] },
        Row { from: LendState::Open, by: LendMove::End, to: LendState::Ended, keeps: &["SE-5"] },
    ],
};

// ---------------------------------------------------------------------------------------------
// Values that hold secret bytes. None is Clone, Debug-with-bytes, or serde (SE-1).
// ---------------------------------------------------------------------------------------------

/// A value handed to custody: by the owner at a put or a rotation, or by the write-time scan.
/// Wiped when dropped.
pub struct SecretValue {
    bytes: Vec<u8>,
}

impl SecretValue {
    pub fn new(bytes: Vec<u8>) -> SecretValue {
        SecretValue { bytes }
    }
    pub fn from_text(text: &str) -> SecretValue {
        SecretValue { bytes: text.as_bytes().to_vec() }
    }
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        wipe_vec(&mut self.bytes);
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(..)")
    }
}

/// The bytes of an open lend, as handed into a sandbox or a file. Wiped when dropped. Made only by
/// [`hand_over`].
pub struct LentValue {
    lend: LendId,
    version: u32,
    bytes: Vec<u8>,
}

impl LentValue {
    pub fn lend(&self) -> LendId {
        self.lend
    }
    pub fn version(&self) -> u32 {
        self.version
    }
    /// The bytes, for the one writer into the sandbox or the file. Here they leave custody, under
    /// the lend that was committed first (SE-1, SE-7).
    pub fn expose(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for LentValue {
    fn drop(&mut self) {
        wipe_vec(&mut self.bytes);
    }
}

impl fmt::Debug for LentValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LentValue(lend {}, version {})", self.lend, self.version)
    }
}

/// The bytes of a receipted reveal. Wiped when dropped. Made only by [`hand_reveal`].
pub struct RevealedValue {
    secret: SecretId,
    bytes: Vec<u8>,
}

impl RevealedValue {
    pub fn secret(&self) -> SecretId {
        self.secret
    }
    /// The bytes, for the person or the model the reveal names. "A reveal ends the no-secret
    /// promise for its recipient" (ARCH-0069 `#broker-limits`).
    pub fn expose(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for RevealedValue {
    fn drop(&mut self) {
        wipe_vec(&mut self.bytes);
    }
}

impl fmt::Debug for RevealedValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RevealedValue(secret {})", self.secret)
    }
}

// ---------------------------------------------------------------------------------------------
// The proof that a commit landed (SE-7)
// ---------------------------------------------------------------------------------------------

/// What a commit gives back, as Secret can check it: whether the commit held a put of a row whose
/// body has this digest ([`committed_body_digest`] of the body bytes).
///
/// Secret sits below the Store and cannot name `core_rows::store::Committed`. The Store implements this
/// trait for its commit answer, only to CARRY the proof: the proof itself is the [`CommitWitness`]
/// (card T27, SE-9), which only the store's writer that holds this keystore's
/// [`crate::CommitWitnessKey`] can make and [`Keystore::verify_commit`] checks. What `holds_body`
/// answers counts for nothing in a move of the two-phase order. Only the Store implements this
/// trait (the workspace's boundary check holds that).
pub trait CommitProof {
    fn holds_body(&self, digest: &Id) -> bool;
    /// The witness of this commit by the store's writer. The default: none.
    fn witness(&self) -> Option<&CommitWitness> {
        None
    }
}

/// The check of the two hand-overs that still give bytes to the caller: the witness when the proof
/// carries one or the keystore gave its witness key, else the proof's own answer.
// TRIAL[join-b05-2]: the branch without a witness stays only until the Gate's `open` hands the Store's writer this keystore's witness key (card T27); then `hand_over`, `hand_reveal` and this check go, and `hand_over_to` and `hand_reveal_to` are the only doors.
fn check_commit(keystore: &Keystore, proof: &dyn CommitProof, digest: &BodyDigest, unproved: &str) -> Result<(), Refusal> {
    if proof.witness().is_some() || keystore.gave_witness_key() {
        return digest.witnessed(keystore, proof).map(|_| ());
    }
    if proof.holds_body(&digest.in_form) || proof.holds_body(&digest.positional) { Ok(()) } else { Err(Refusal::new(words::NOT_COMMITTED, unproved.to_string())) }
}

/// The digest of a row body, as the Store's [`CommitProof`] compares it.
pub fn committed_body_digest(body: &[u8]) -> Id {
    Id::of(PURPOSE_COMMITTED_BODY, &[body])
}

/// The stored body of one of Secret's rows: the stored form, version 1, with fields by name
/// (`core_rows::form`; the Gate writes it as the row's body, as `Draft::in_form` does). Read back
/// with the one reader of its kind: [`read_custody_record`], [`read_lend_record`].
pub fn row_body<T: Serialize>(row: &T) -> Vec<u8> {
    core_rows::form::encode(row).expect("a custody row has canonical bytes")
}

fn read_row<T: Serialize + serde::de::DeserializeOwned>(body: &[u8], what: &str) -> Result<T, Refusal> {
    core_rows::form::decode(body).map_err(|e| Refusal::new(words::ROW_UNREADABLE, format!("{what} does not read: {e}")))
}

/// The one reader of a custody record's stored body.
pub fn read_custody_record(body: &[u8]) -> Result<CustodyRecord, Refusal> {
    read_row(body, "a custody record")
}

/// The one reader of a lend's stored body.
pub fn read_lend_record(body: &[u8]) -> Result<LendRecord, Refusal> {
    read_row(body, "a lend")
}

/// The digest of a row body a commit must hold, in the stored form and in the positional form.
// TRIAL[join-b05-3]: the positional digest stays only until the Gate writes Secret's rows with `row_body`; a commit that holds either form of the row is taken until then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BodyDigest {
    in_form: Id,
    positional: Id,
}

impl BodyDigest {
    /// Checks the witnessed commit for the row in either form.
    pub(crate) fn witnessed(&self, keystore: &Keystore, proof: &dyn CommitProof) -> Result<crate::WitnessedCommit, Refusal> {
        keystore.verify_commit(proof, &self.in_form).or_else(|_| keystore.verify_commit(proof, &self.positional))
    }
}

fn body_digest<T: Serialize>(value: &T) -> BodyDigest {
    BodyDigest { in_form: committed_body_digest(&row_body(value)), positional: committed_body_digest(&postcard::to_allocvec(value).expect("a row body encodes")) }
}

// ---------------------------------------------------------------------------------------------
// Row bodies
// ---------------------------------------------------------------------------------------------

/// The handle left in the place of a value (ARCH-0069 `#handles-in-fields`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Handle(pub SecretId);

impl Handle {
    /// The text that stands in a write where the value stood.
    pub fn text(&self) -> String {
        format!("[secret:{}]", self.0.id().short())
    }
}

/// One version of a kept value: its wrapping key's handle and the sealed bytes. After an erase the
/// sealed bytes are dropped and the wrapping key is retired.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptVersion {
    pub number: u32,
    pub made: Moment,
    pub wrap: WrapKeyHandle,
    pub sealed: Option<Envelope>,
}

/// The custody record of one kept value: a row of [`TABLE_CUSTODY`], keyed by its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyRecord {
    pub id: SecretId,
    pub state: ValueState,
    pub place: Place,
    /// The account, destination and purpose each use must name one of (DESIGN.md 4.3 item 10).
    pub bindings: Vec<Binding>,
    /// How the broker carries the value in a request: the broker's own, never a pack's (step 2, 3.10).
    pub placement: Placement,
    /// A use or a lend of this value can incur a charge, so it needs a hold (TRIAL[secret-6]).
    pub paid: bool,
    pub versions: Vec<KeptVersion>,
    /// Every open lend of this value, so a take back can be refused when one is not ended (SE-5).
    pub open_lends: BTreeSet<LendId>,
    /// How many receipted reveals the value has had ("kept; shown once more").
    pub reveals: u32,
}

impl CustodyRecord {
    pub fn handle(&self) -> Handle {
        Handle(self.id)
    }
    /// The newest version's number (0 when there is none).
    pub fn version(&self) -> u32 {
        self.versions.last().map_or(0, |v| v.number)
    }
    fn version_entry(&self, number: u32) -> Option<&KeptVersion> {
        self.versions.iter().find(|v| v.number == number)
    }
}

/// Where a lend puts the bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LendTarget {
    /// Into the memory of a sandbox, named by its id (T1 on ARCH-0069's ladder).
    Sandbox(Id),
    /// Into a file on this machine (T2), at this path. "The row stays until the file is seen gone".
    File(String),
}

/// On what a lend stands: step 3, 1.2, "a caller under a further Grant, or with an Owner's yes".
/// The Gate judged it; Secret records which one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LendBasis {
    FurtherGrant(Id),
    OwnerYes(Id),
    /// No basis was named, and the Owner had relaxed the risky Setting `secret.lend_needs_basis`.
    /// Secret writes it on a lend's row and receipt; a caller that names it is refused at
    /// [`lend_under`]: a caller's basis never says that a guard is relaxed, the Gate hands in the
    /// guard in force apart.
    GuardRelaxed,
}

impl LendBasis {
    /// The relaxed Setting under which a lend with no basis went, when it did.
    pub fn relaxed_setting(&self) -> Option<core_base::register::Name> {
        matches!(self, LendBasis::GuardRelaxed).then_some(KEY_LEND_NEEDS_BASIS)
    }
}

/// On what a reveal stands: "a caller under a covering Grant, or with an Owner's yes".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevealBasis {
    CoveringGrant(Id),
    OwnerYes(Id),
    /// No basis was named, and the Owner had relaxed the risky Setting `secret.reveal_needs_basis`.
    /// Secret writes it on a reveal's receipt; a caller that names it is refused at
    /// [`reveal_under`], as [`LendBasis::GuardRelaxed`].
    GuardRelaxed,
}

impl RevealBasis {
    /// The relaxed Setting under which a reveal with no basis went, when it did.
    pub fn relaxed_setting(&self) -> Option<core_base::register::Name> {
        matches!(self, RevealBasis::GuardRelaxed).then_some(KEY_REVEAL_NEEDS_BASIS)
    }
}

/// The refusal of a caller that names a relaxed guard as its own basis.
fn caller_named_relaxed_guard(word: core_base::register::Name, key: core_base::register::Name) -> Refusal {
    refused_by_setting(word, key, "a caller's basis never says that a guard is relaxed: send no basis, and the guard in force decides")
}

/// Why a lend ended (step 3, 1.2: "at the lend's cutoff (`tick`), at the end of the work, or on a
/// take-back"; and at an erase).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndReason {
    Cutoff,
    WorkEnded,
    TakenBack,
    Erased,
}

/// A lend: a row of [`TABLE_LEND`], keyed by its id. It carries what its receipt says: who holds
/// it, where, until when, and on what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LendRecord {
    pub id: LendId,
    pub secret: SecretId,
    pub state: LendState,
    /// The version handed over; a renew hands the newest (SE-5).
    pub version: u32,
    pub holder: Id,
    pub target: LendTarget,
    pub until: Moment,
    pub basis: LendBasis,
    /// The hold on a line for a paid value, by id (Line is above Secret).
    pub hold: Option<Id>,
    pub renewals: u32,
    pub ended: Option<EndReason>,
    /// The clean-up of the sandbox or the file has been seen done.
    pub cleaned_up: bool,
}

impl LendRecord {
    /// True when the lend is open and its cutoff has passed: `tick` ends it.
    pub fn cutoff_passed(&self, now: Moment) -> bool {
        self.state == LendState::Open && now >= self.until
    }
    /// True when the lend has ended and its clean-up is not yet seen done.
    pub fn cleanup_owed(&self) -> bool {
        self.state == LendState::Ended && !self.cleaned_up
    }
}

/// Who put a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PutBy {
    Owner(Id),
    /// The core's scan of a write.
    Scan,
}

/// The body of a receipt of a custody move. It never holds a value (SE-1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustodyReceipt {
    Put { secret: SecretId, version: u32, by: PutBy },
    Used { secret: SecretId, version: u32, binding: Binding, host: String, method: String, path: String, class: Option<crate::broker::RequestClass>, hold: Option<Id> },
    Lent { lend: LendId, secret: SecretId, version: u32, holder: Id, target: LendTarget, until: Moment, basis: LendBasis },
    Renewed { lend: LendId, version: u32, until: Moment },
    Ended { lend: LendId, why: EndReason },
    Revealed { secret: SecretId, version: u32, to: Id, why: String, basis: RevealBasis },
    Rotated { secret: SecretId, from: u32, to: u32, by: Id },
    TakenBack { secret: SecretId, by: Id, lends_ended: Vec<LendId> },
    Erased { secret: SecretId, versions_retired: u32, lends_ended: Vec<LendId> },
}

// ---------------------------------------------------------------------------------------------
// Moves of the kept value
// ---------------------------------------------------------------------------------------------

pub(crate) fn must_be_kept(record: &CustodyRecord) -> Result<(), Refusal> {
    match record.state {
        ValueState::Kept => Ok(()),
        ValueState::TakenBack => Err(Refusal::new(words::NOT_KEPT, "the value was taken back")),
        ValueState::Erased => Err(Refusal::new(words::NOT_KEPT, "the value was erased")),
        ValueState::Absent => Err(Refusal::new(words::NOT_KEPT, "the value is not in custody")),
    }
}

/// What a version's sealed bytes are bound to: the kept value's id and the version's own wrapping
/// key (one key, one version), so a record of another value that names this key opens nothing.
fn seal_binding(secret: &SecretId, wrap: &WrapKeyHandle) -> [u8; 66] {
    let mut binding = [0u8; 66];
    binding[..33].copy_from_slice(&secret.0.to_stored());
    binding[33..].copy_from_slice(&wrap.0.to_stored());
    binding
}

/// Opens one version of a kept value. Crate-private: only a lend, a reveal or a placed use calls it.
pub(crate) fn open_version(keystore: &Keystore, record: &CustodyRecord, number: u32) -> Result<Vec<u8>, Refusal> {
    let v = record
        .version_entry(number)
        .ok_or_else(|| Refusal::new(words::CANNOT_OPEN, format!("the value has no version {number}")))?;
    let sealed = v.sealed.as_ref().ok_or_else(|| Refusal::new(words::CANNOT_OPEN, "the sealed bytes were dropped"))?;
    keystore
        .open_under(&v.wrap, PURPOSE_KEPT_VALUE_SEAL, &seal_binding(&record.id, &v.wrap), sealed)
        .ok_or_else(|| Refusal::new(words::CANNOT_OPEN, "the wrapping key is retired or not on this machine"))
}

/// What a put asks.
#[derive(Clone, Debug)]
pub struct PutAsk {
    pub place: Place,
    pub bindings: Vec<Binding>,
    pub placement: Placement,
    pub paid: bool,
    pub by: PutBy,
    pub now: Moment,
}

/// A value newly kept: the record to write, the handle to leave in its place, the receipt.
#[derive(Clone, Debug)]
pub struct Kept {
    pub record: CustodyRecord,
    pub handle: Handle,
    pub receipt: CustodyReceipt,
}

/// Put in one call: [`deposit`], then [`put_deposited`]. The value is in the caller's hands and
/// the keystore is written inside the verb.
// TRIAL[join-b05-1]: kept for the Gate's put body and the scan's lift until the host deposits before `call` and `secret.put_args` carries the handle (card T27, SE-8).
pub fn put(keystore: &mut Keystore, value: SecretValue, ask: PutAsk) -> Result<Kept, Refusal> {
    let pending = deposit(keystore, value, None)?;
    put_deposited(keystore, pending, ask)
}

/// A put under the id a value had in the archive it comes back from. The caller saves the
/// keystore before any row names the key.
fn put_as(keystore: &mut Keystore, id: SecretId, value: SecretValue, ask: PutAsk) -> Result<Kept, Refusal> {
    let state = KEPT_VALUE_LIFE.go(ValueState::Absent, ValueMove::Put, ValueState::Kept)?;
    let pending = deposit::deposit_for(keystore, &value, Some(id), false)?;
    deposit::kept_from(&deposit::resolve_deposit(keystore, pending)?, id, state, ask)
}

/// Rotate in one call: [`deposit`], then [`rotate_deposited`].
// TRIAL[join-b05-1]: kept for the Gate's rotate body until the host deposits before `call` (card T27, SE-8).
pub fn rotate(keystore: &mut Keystore, record: &CustodyRecord, value: SecretValue, by: Id, now: Moment) -> Result<(CustodyRecord, CustodyReceipt), Refusal> {
    must_be_kept(record)?;
    let pending = deposit(keystore, value, Some(record.id))?;
    rotate_deposited(keystore, record, pending, by, now)
}

/// The result of a take back or an erase: the record, every lend that was open (now ended), and the
/// receipt.
#[derive(Clone, Debug)]
pub struct Closed {
    pub record: CustodyRecord,
    pub ended: Vec<LendRecord>,
    pub receipt: CustodyReceipt,
}

/// Ends every open lend of `record`. Refused unless `open_lends` holds exactly the lends the
/// record lists as open (SE-5): the Gate cannot leave one out.
fn end_every_open_lend(record: &CustodyRecord, open_lends: &[LendRecord], why: EndReason) -> Result<Vec<LendRecord>, Refusal> {
    let mut given = BTreeSet::new();
    let mut ended = Vec::new();
    for lend in open_lends {
        if lend.secret != record.id {
            return Err(Refusal::new(words::WRONG_SECRET, "a lend of another value was given"));
        }
        if !record.open_lends.contains(&lend.id) || lend.state != LendState::Open {
            return Err(Refusal::new(words::LEND_NOT_OPEN, format!("the lend {} is not open", lend.id)));
        }
        let mut e = lend.clone();
        e.state = LEND_LIFE.go(lend.state, LendMove::End, LendState::Ended)?;
        e.ended = Some(why);
        given.insert(lend.id);
        ended.push(e);
    }
    if given != record.open_lends {
        return Err(Refusal::new(
            words::OPEN_LENDS_UNLISTED,
            format!("{} open lends were not given; every one must end", record.open_lends.len() - given.len()),
        ));
    }
    Ok(ended)
}

/// Take back (row "take back"): custody closed; every open lend ended (SE-5). The sealed bytes
/// stay until an erase; no use, lend, reveal or rotation is made from a taken-back value, and its
/// values stay masked (SE-4).
pub fn take_back(record: &CustodyRecord, open_lends: &[LendRecord], by: Id) -> Result<Closed, Refusal> {
    must_be_kept(record)?;
    let state = KEPT_VALUE_LIFE.go(record.state, ValueMove::TakeBack, ValueState::TakenBack)?;
    let ended = end_every_open_lend(record, open_lends, EndReason::TakenBack)?;
    let mut next = record.clone();
    next.state = state;
    next.open_lends.clear();
    let receipt = CustodyReceipt::TakenBack { secret: record.id, by, lends_ended: ended.iter().map(|l| l.id).collect() };
    Ok(Closed { record: next, ended, receipt })
}

/// Erase (row "erase", from kept or taken back): the wrapping key of every version retired, so the
/// sealed bytes can never be opened in any copy that holds them; the sealed bytes dropped from the
/// record; every entry of the known-value index for this value dropped (SE-6). Open lends end.
///
/// The keys are retired and the keystore saved BEFORE the record is handed back: if the Gate's
/// commit then fails, the record still reads "kept" but opens nothing, and the Gate runs the
/// erase again (retiring is idempotent).
///
// TRIAL[join-b05-2]: the erase in one call destroys before the commit; it stays only until the Gate's erase body calls `prepare_erase` and `finish_erase` alone, then it goes.
/// UNSAFE TO CALL BEFORE THE COMMIT (gate-j1-5, secret-4): the keys are gone the moment this
/// returns, so an erase whose commit is then refused, goes stale or is held for an ask has already
/// destroyed a value with no copy. Use [`prepare_erase`], then [`finish_erase`] against the
/// witnessed commit, and [`resume_erases`] after a crash. Kept for the crates built against it.
pub fn erase(keystore: &mut Keystore, record: &CustodyRecord, open_lends: &[LendRecord]) -> Result<Closed, Refusal> {
    let state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Erase, ValueState::Erased)?;
    // TRIAL[secret-7]: the table's "any" is read as "kept or taken back", and an erase ends every open lend as a take back does.
    let ended = end_every_open_lend(record, open_lends, EndReason::Erased)?;
    let mut next = record.clone();
    // CHOICE[C30]: in an erase Secret retires the keys; Memory, the Store, Replica and the Gate do the rest.
    for v in &mut next.versions {
        keystore.retire(&v.wrap);
        v.sealed = None;
    }
    keystore.forget_values_of(&record.id);
    keystore.save_changes()?;
    next.state = state;
    next.open_lends.clear();
    let receipt = CustodyReceipt::Erased {
        secret: record.id,
        versions_retired: u32::try_from(next.versions.len()).expect("fewer than 2^32 versions"),
        lends_ended: ended.iter().map(|l| l.id).collect(),
    };
    Ok(Closed { record: next, ended, receipt })
}

// ---------------------------------------------------------------------------------------------
// Reveal
// ---------------------------------------------------------------------------------------------

/// What a reveal asks: to whom, why, and on what basis the Gate admitted it.
#[derive(Clone, Debug)]
pub struct RevealAsk {
    pub to: Id,
    pub why: String,
    pub basis: Option<RevealBasis>,
}

/// The ticket of a reveal not yet handed over. Not `Clone`; consumed by [`hand_reveal`].
#[derive(Debug)]
pub struct PendingReveal {
    secret: SecretId,
    version: u32,
    digest: BodyDigest,
}

#[derive(Debug)]
pub struct RevealOpened {
    /// The custody record with the reveal counted. The Gate commits it with the receipt.
    pub record: CustodyRecord,
    pub receipt: CustodyReceipt,
    pub pending: PendingReveal,
}

/// Reveal (row "reveal"): "a receipt of who, where and why. It cannot be taken back". The bytes
/// come later, from [`hand_reveal`], once the counted record is committed.
pub fn reveal(record: &CustodyRecord, ask: RevealAsk) -> Result<RevealOpened, Refusal> {
    reveal_under(record, ask, &LeavingGuards::DEFAULTS)
}

/// [`reveal`] under the values in force of Secret's Settings, which the Gate reads: with
/// `reveal_needs_basis` on (the default) a reveal that names no basis is refused, and the refusal
/// names the Setting that would let it through; with it relaxed, the receipt's basis is
/// [`RevealBasis::GuardRelaxed`], which names that Setting. The caller's basis and the guards in
/// force come apart: a caller that names the relaxed guard itself is refused, whatever the guard.
pub fn reveal_under(record: &CustodyRecord, ask: RevealAsk, guards: &LeavingGuards) -> Result<RevealOpened, Refusal> {
    must_be_kept(record)?;
    let state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Reveal, ValueState::Kept)?;
    let basis = match ask.basis {
        Some(RevealBasis::GuardRelaxed) => return Err(caller_named_relaxed_guard(words::REVEAL_WITHOUT_BASIS, KEY_REVEAL_NEEDS_BASIS)),
        Some(basis) => basis,
        None if !guards.reveal_needs_basis => RevealBasis::GuardRelaxed,
        None => return Err(refused_by_setting(words::REVEAL_WITHOUT_BASIS, KEY_REVEAL_NEEDS_BASIS, "a reveal needs a covering Grant or an Owner's yes")),
    };
    let mut next = record.clone();
    next.state = state;
    next.reveals += 1;
    let version = next.version();
    let pending = PendingReveal { secret: next.id, version, digest: body_digest(&next) };
    let receipt = CustodyReceipt::Revealed { secret: next.id, version, to: ask.to, why: ask.why, basis };
    Ok(RevealOpened { record: next, receipt, pending })
}

/// Hands over the bytes of a reveal, only against the commit that holds the counted record.
///
/// The bytes come back to the caller: [`hand_reveal_to`] gives them to a recipient port instead
/// (gate-j1-3). The witness is checked as [`CommitProof`] says.
pub fn hand_reveal(keystore: &Keystore, record: &CustodyRecord, pending: PendingReveal, proof: &dyn CommitProof) -> Result<RevealedValue, Refusal> {
    check_commit(keystore, proof, &pending.digest, "the reveal's record is not committed; no bytes before it (SE-1)")?;
    if record.id != pending.secret {
        return Err(Refusal::new(words::WRONG_SECRET, "the record is of another value"));
    }
    must_be_kept(record)?;
    let bytes = open_version(keystore, record, pending.version)?;
    Ok(RevealedValue { secret: record.id, bytes })
}

// ---------------------------------------------------------------------------------------------
// The lend
// ---------------------------------------------------------------------------------------------

/// What a lend asks.
#[derive(Clone, Debug)]
pub struct LendAsk {
    pub holder: Id,
    pub target: LendTarget,
    pub until: Moment,
    pub now: Moment,
    pub basis: Option<LendBasis>,
    /// The hold on a line, when the value is paid. Line is above Secret: an id, not a lean.
    pub hold: Option<Id>,
}

/// The ticket of a lend whose bytes are not yet handed over. Not `Clone`, not serde: it lives in
/// the one call that made the lend and is consumed by [`hand_over`].
#[derive(Debug)]
pub struct PendingLend {
    lend: LendId,
    secret: SecretId,
    version: u32,
    digest: BodyDigest,
}

impl PendingLend {
    pub fn lend(&self) -> LendId {
        self.lend
    }
}

/// A lend made or renewed: the custody record and the lend to commit, the receipt, the ticket.
#[derive(Debug)]
pub struct LendOpened {
    pub record: CustodyRecord,
    pub lend: LendRecord,
    pub receipt: CustodyReceipt,
    pub pending: PendingLend,
}

fn pending_for(lend: &LendRecord) -> PendingLend {
    PendingLend { lend: lend.id, secret: lend.secret, version: lend.version, digest: body_digest(lend) }
}

/// Lend (row "lend"): a lend with its end and a receipt of who and where, written before the bytes
/// are handed over (SE-7). The Gate commits `record`, `lend` and the receipt in one commit, then
/// calls [`hand_over`] with that commit's proof.
pub fn lend(record: &CustodyRecord, ask: LendAsk) -> Result<LendOpened, Refusal> {
    lend_under(record, ask, &LeavingGuards::DEFAULTS)
}

/// [`lend`] under the values in force of Secret's Settings, which the Gate reads: with
/// `lend_needs_basis` on (the default) a lend that names no basis is refused, and the refusal names
/// the Setting that would let it through; with it relaxed, the lend's basis is
/// [`LendBasis::GuardRelaxed`], which names that Setting. A caller that names the relaxed guard
/// itself is refused, whatever the guard.
pub fn lend_under(record: &CustodyRecord, ask: LendAsk, guards: &LeavingGuards) -> Result<LendOpened, Refusal> {
    must_be_kept(record)?;
    let value_state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Lend, ValueState::Kept)?;
    let lend_state = LEND_LIFE.go(LendState::Absent, LendMove::Lend, LendState::Open)?;
    let basis = match ask.basis {
        Some(LendBasis::GuardRelaxed) => return Err(caller_named_relaxed_guard(words::LEND_WITHOUT_BASIS, KEY_LEND_NEEDS_BASIS)),
        Some(basis) => basis,
        None if !guards.lend_needs_basis => LendBasis::GuardRelaxed,
        None => return Err(refused_by_setting(words::LEND_WITHOUT_BASIS, KEY_LEND_NEEDS_BASIS, "a lend needs a further Grant or an Owner's yes")),
    };
    // CHOICE[C15]: a paid value is lent only against the hold the Gate made on the payer's line.
    if record.paid && ask.hold.is_none() {
        return Err(Refusal::new(words::PAID_WITHOUT_HOLD, "a paid value is lent only against a hold on its line (LN-4)"));
    }
    if ask.until <= ask.now {
        return Err(Refusal::new(words::LEND_END_NOT_LATER, "a lend's end must be later than now"));
    }
    let lend = LendRecord {
        id: LendId::of(&[&crate::envelope::fresh_bytes32()]),
        secret: record.id,
        state: lend_state,
        version: record.version(),
        holder: ask.holder,
        target: ask.target,
        until: ask.until,
        basis,
        hold: ask.hold,
        renewals: 0,
        ended: None,
        cleaned_up: false,
    };
    let mut next = record.clone();
    next.state = value_state;
    next.open_lends.insert(lend.id);
    let receipt = CustodyReceipt::Lent {
        lend: lend.id,
        secret: record.id,
        version: lend.version,
        holder: lend.holder,
        target: lend.target.clone(),
        until: lend.until,
        basis,
    };
    let pending = pending_for(&lend);
    Ok(LendOpened { record: next, lend, receipt, pending })
}

/// Renew (row "renew"): a later end, and the newest version of the value (SE-5: this is how a
/// rotation reaches a holder). The Gate judged the Grant and the binding again (SE-3).
pub fn renew(record: &CustodyRecord, lend: &LendRecord, until: Moment, now: Moment) -> Result<LendOpened, Refusal> {
    must_be_kept(record)?;
    if lend.secret != record.id {
        return Err(Refusal::new(words::WRONG_SECRET, "the lend is of another value"));
    }
    if lend.state != LendState::Open || !record.open_lends.contains(&lend.id) {
        return Err(Refusal::new(words::LEND_NOT_OPEN, "only an open lend is renewed"));
    }
    let state = LEND_LIFE.go(lend.state, LendMove::Renew, LendState::Open)?;
    if until <= now {
        return Err(Refusal::new(words::LEND_END_NOT_LATER, "a lend's end must be later than now"));
    }
    let mut next = lend.clone();
    next.state = state;
    next.version = record.version();
    next.until = until;
    next.renewals += 1;
    let receipt = CustodyReceipt::Renewed { lend: next.id, version: next.version, until };
    let pending = pending_for(&next);
    Ok(LendOpened { record: record.clone(), lend: next, receipt, pending })
}

/// Hands over the bytes of a lend, only against the commit that holds the lend's row (SE-7). A
/// crash before this call leaves a lend with no bytes out, never bytes out with no lend.
///
/// The bytes come back to the CALLER: [`hand_over_to`] gives them to a sandbox and never to a
/// caller (gate-j1-3). The witness is checked as [`CommitProof`] says.
pub fn hand_over(keystore: &Keystore, record: &CustodyRecord, pending: PendingLend, proof: &dyn CommitProof) -> Result<LentValue, Refusal> {
    check_commit(keystore, proof, &pending.digest, "the lend is not committed; no bytes before it (SE-7)")?;
    if record.id != pending.secret {
        return Err(Refusal::new(words::WRONG_SECRET, "the record is of another value"));
    }
    must_be_kept(record)?;
    if !record.open_lends.contains(&pending.lend) {
        return Err(Refusal::new(words::LEND_NOT_OPEN, "the lend is no longer open"));
    }
    let bytes = open_version(keystore, record, pending.version)?;
    Ok(LentValue { lend: pending.lend, version: pending.version, bytes })
}

/// End (row "end"): by the core at the cutoff, at the end of the work, or on a take back. The
/// clean-up is owed: the Gate writes a marker of [`WORK_LEND_CLEANUP`], and the row stays until the
/// clean-up is seen done ([`cleanup_seen_done`]).
pub fn end(record: &CustodyRecord, lend: &LendRecord, why: EndReason) -> Result<(CustodyRecord, LendRecord, CustodyReceipt), Refusal> {
    if lend.secret != record.id {
        return Err(Refusal::new(words::WRONG_SECRET, "the lend is of another value"));
    }
    if lend.state != LendState::Open {
        return Err(Refusal::new(words::LEND_NOT_OPEN, "only an open lend ends"));
    }
    let mut ended = lend.clone();
    ended.state = LEND_LIFE.go(lend.state, LendMove::End, LendState::Ended)?;
    ended.ended = Some(why);
    let mut next = record.clone();
    next.open_lends.remove(&lend.id);
    Ok((next, ended, CustodyReceipt::Ended { lend: lend.id, why }))
}

/// Records that an ended lend's clean-up was seen done (the sandbox torn down, the file seen
/// gone). Not a move of the table: the lend stays "ended"; the marker of work owed can go.
pub fn cleanup_seen_done(lend: &LendRecord) -> Result<LendRecord, Refusal> {
    if lend.state != LendState::Ended {
        return Err(Refusal::new(words::LEND_NOT_OPEN, "only an ended lend is cleaned up"));
    }
    let mut next = lend.clone();
    next.cleaned_up = true;
    Ok(next)
}
