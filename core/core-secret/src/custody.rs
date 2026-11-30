//! Custody of a kept value, and its lends (step 3, 1.2: "Two lives: the kept value, and a lend of
//! it").
//!
//! Each move here is called by the Gate after it judged the act. A move gives back the row bodies
//! the Gate writes ([`CustodyRecord`] in [`TABLE_CUSTODY`], [`LendRecord`] in [`TABLE_LEND`]) and
//! the body of the receipt ([`CustodyReceipt`]); it writes no row. A move that makes or retires a
//! key also changes the keystore, which is Secret's own and lies outside the Store: the keystore is
//! saved FIRST, before any row names a new key, and a key is retired before the row says "erased".
//! TRIAL[secret-4]: custody spans two stores (the keystore here, the rows in the Store) with no one commit; the order above is the mend.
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

mod erase_after_commit;
mod export;
mod handing;

pub use erase_after_commit::{ErasePrepared, EraseTicket, KeysRetired, WORK_RETIRE_KEYS, finish_erase, prepare_erase, resume_erases};
pub use export::{
    ArchiveKey, ExportAsk, ExportBasis, ExportOpened, ImportAsk, PURPOSE_ARCHIVED_VALUES, PendingExport, SealedValues, export_values,
    import_values, prepare_export,
};
pub use handing::{LendHandedOver, NoRecipient, NoSandbox, RevealHandedOver, RevealRecipient, Sandbox, cleanup_seen_by, hand_over_to, hand_reveal_to};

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
        Row { from: ValueState::Absent, by: ValueMove::Put, to: ValueState::Kept, keeps: &["SE-1", "SE-2"] },
        Row { from: ValueState::Kept, by: ValueMove::Use, to: ValueState::Kept, keeps: &["SE-1", "SE-3"] },
        Row { from: ValueState::Kept, by: ValueMove::Lend, to: ValueState::Kept, keeps: &["SE-1", "SE-3", "SE-7"] },
        Row { from: ValueState::Kept, by: ValueMove::Reveal, to: ValueState::Kept, keeps: &["SE-1", "SE-3"] },
        Row { from: ValueState::Kept, by: ValueMove::Rotate, to: ValueState::Kept, keeps: &["SE-4", "SE-5"] },
        Row { from: ValueState::Kept, by: ValueMove::TakeBack, to: ValueState::TakenBack, keeps: &["SE-4", "SE-5"] },
        Row { from: ValueState::Kept, by: ValueMove::Erase, to: ValueState::Erased, keeps: &["SE-5", "SE-6"] },
        Row { from: ValueState::TakenBack, by: ValueMove::Erase, to: ValueState::Erased, keeps: &["SE-6"] },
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
/// trait for its commit answer (NOTES.md, "For the lead"); the bytes of a lend or a reveal are
/// handed over only against it. TRIAL[secret-5]: the shape forces the order only as far as the implementer cannot be faked (today `Committed { pub seq }` can be).
///
/// Second pass (store-15): a proof made by a store's writer that holds this keystore's
/// [`crate::CommitWitnessKey`] carries a [`CommitWitness`], which only that holder can make and
/// [`Keystore::verify_commit`] checks. The moves of the second pass require it; the first pass's
/// [`hand_over`] and [`hand_reveal`] check it whenever there is one, and require it once the
/// keystore gave its witness key.
pub trait CommitProof {
    fn holds_body(&self, digest: &Id) -> bool;
    /// The witness of this commit by the store's writer. The default: none.
    fn witness(&self) -> Option<&CommitWitness> {
        None
    }
}

/// The check of the first pass's hand-overs: the witness when the proof carries one or the
/// keystore gave its witness key (then a proof that only says yes is refused), else the proof's
/// own answer.
fn check_commit(keystore: &Keystore, proof: &dyn CommitProof, digest: &Id, unproved: &str) -> Result<(), Refusal> {
    if proof.witness().is_some() || keystore.gave_witness_key() {
        return keystore.verify_commit(proof, digest).map(|_| ());
    }
    if proof.holds_body(digest) { Ok(()) } else { Err(Refusal::new(words::NOT_COMMITTED, unproved.to_string())) }
}

/// The digest of a row body, as the Store's [`CommitProof`] compares it.
pub fn committed_body_digest(body: &[u8]) -> Id {
    Id::of(PURPOSE_COMMITTED_BODY, &[body])
}

fn body_digest<T: Serialize>(value: &T) -> Id {
    committed_body_digest(&postcard::to_allocvec(value).expect("a row body encodes"))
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
}

/// On what a reveal stands: "a caller under a covering Grant, or with an Owner's yes".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RevealBasis {
    CoveringGrant(Id),
    OwnerYes(Id),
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

fn seal_binding(secret: SecretId, version: u32) -> Vec<u8> {
    let mut b = secret.0.to_stored().to_vec();
    b.extend_from_slice(&version.to_le_bytes());
    b
}

/// Seals one version under a new wrapping key and remembers its value for masking. With `save`,
/// the keystore is saved before the version is given back; without, the caller saves before any
/// row names the key.
fn keep_version(keystore: &mut Keystore, secret: SecretId, number: u32, value: &SecretValue, now: Moment, save: bool) -> Result<KeptVersion, Refusal> {
    let wrap = keystore.make_wrapping_key();
    let sealed = keystore
        .seal_under(&wrap, PURPOSE_KEPT_VALUE_SEAL, &seal_binding(secret, number), value.bytes())
        .expect("the wrapping key was made just above");
    keystore.remember_value(secret, number, value.bytes());
    if save {
        // The key is kept before any row names it.
        keystore.save_changes()?;
    }
    Ok(KeptVersion { number, made: now, wrap, sealed: Some(sealed) })
}

/// Opens one version of a kept value. Crate-private: only a lend, a reveal or a placed use calls it.
pub(crate) fn open_version(keystore: &Keystore, record: &CustodyRecord, number: u32) -> Result<Vec<u8>, Refusal> {
    let v = record
        .version_entry(number)
        .ok_or_else(|| Refusal::new(words::CANNOT_OPEN, format!("the value has no version {number}")))?;
    let sealed = v.sealed.as_ref().ok_or_else(|| Refusal::new(words::CANNOT_OPEN, "the sealed bytes were dropped"))?;
    keystore
        .open_under(&v.wrap, PURPOSE_KEPT_VALUE_SEAL, &seal_binding(record.id, number), sealed)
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

/// Put (step 3, 1.2, row 1): absent to kept, version 1. "Never a claim": the value is sealed in
/// custody and only its handle goes on.
///
/// Safe to call before the commit: it only ADDS (a wrapping key and an entry of the known-value
/// index, saved first). A put whose commit is refused leaves an orphan key, and no data is lost.
// TRIAL[secret-17]: an orphan key of a refused put is not collected: a refused commit does not prove the change did not land, and collecting by "every record listed" destroys a live key when the list is short.
pub fn put(keystore: &mut Keystore, value: SecretValue, ask: PutAsk) -> Result<Kept, Refusal> {
    put_as(keystore, SecretId::of(&[&crate::envelope::fresh_bytes32()]), value, ask, true)
}

/// A put under a given id: a fresh one, or the id a value had in the archive it comes back from.
fn put_as(keystore: &mut Keystore, id: SecretId, value: SecretValue, ask: PutAsk, save: bool) -> Result<Kept, Refusal> {
    let state = KEPT_VALUE_LIFE.go(ValueState::Absent, ValueMove::Put, ValueState::Kept)?;
    if value.is_empty() {
        return Err(Refusal::new(words::EMPTY_VALUE, "an empty value cannot be kept"));
    }
    let version = keep_version(keystore, id, 1, &value, ask.now, save)?;
    let record = CustodyRecord {
        id,
        state,
        place: ask.place,
        bindings: ask.bindings,
        placement: ask.placement,
        paid: ask.paid,
        versions: vec![version],
        open_lends: BTreeSet::new(),
        reveals: 0,
    };
    let receipt = CustodyReceipt::Put { secret: id, version: 1, by: ask.by };
    Ok(Kept { handle: Handle(id), record, receipt })
}

/// Rotate (row "rotate"): the owner's act, never by itself. Nothing in this crate rotates on a
/// time or a count; the Gate calls this only for the owner's act. The next version is sealed under
/// its own new wrapping key; the old versions stay sealed, and their values stay masked (SE-4). An
/// open lend keeps the old value until it is renewed (SE-5).
///
/// Safe to call before the commit: it only ADDS a version (its key saved first) and destroys
/// nothing; a rotation whose commit is refused leaves an orphan key and the record as it was.
pub fn rotate(keystore: &mut Keystore, record: &CustodyRecord, value: SecretValue, by: Id, now: Moment) -> Result<(CustodyRecord, CustodyReceipt), Refusal> {
    must_be_kept(record)?;
    let state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Rotate, ValueState::Kept)?;
    if value.is_empty() {
        return Err(Refusal::new(words::EMPTY_VALUE, "an empty value cannot be kept"));
    }
    let from = record.version();
    let to = from + 1;
    let version = keep_version(keystore, record.id, to, &value, now, true)?;
    let mut next = record.clone();
    next.state = state;
    next.versions.push(version);
    Ok((next, CustodyReceipt::Rotated { secret: record.id, from, to, by }))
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
    digest: Id,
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
    must_be_kept(record)?;
    let state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Reveal, ValueState::Kept)?;
    let basis = ask
        .basis
        .ok_or_else(|| Refusal::new(words::REVEAL_WITHOUT_BASIS, "a reveal needs a covering Grant or an Owner's yes"))?;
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
    digest: Id,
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
    must_be_kept(record)?;
    let value_state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Lend, ValueState::Kept)?;
    let lend_state = LEND_LIFE.go(LendState::Absent, LendMove::Lend, LendState::Open)?;
    let basis = ask
        .basis
        .ok_or_else(|| Refusal::new(words::LEND_WITHOUT_BASIS, "a lend needs a further Grant or an Owner's yes"))?;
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
