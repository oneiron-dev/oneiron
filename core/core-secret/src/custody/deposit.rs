//! The deposit: how a value enters custody (card T27, SE-7 and SE-8).
//!
//! Custody lives in two places with no shared commit, the keystore and the Store, so a move that
//! ADDS has two phases in one order: the key and the sealed value are saved first, as pending, and
//! the commit then names them.
//! 1. [`deposit`]: the host hands the bytes of a put or a rotation to Secret BEFORE it calls the
//!    Gate. Secret seals them under a new wrapping key, saves the keystore, and gives back a
//!    [`PendingHandle`]. The act's input carries the handle; a value never rides in an act, so a
//!    held put holds a handle.
//! 2. [`put_deposited`] or [`rotate_deposited`]: the verb's body. PURE: it reads the pending
//!    deposit and gives the row bodies; the keystore is not written. The Gate commits them.
//!
//! A refused commit destroys nothing; what it had added stays pending and names nothing.
//! [`sweep_deposits`], at `open` and at `tick`, settles every pending deposit by ONE question per
//! deposit, never by a list of records: a committed record names it (it is kept, the pending mark
//! goes), an open act still names it (it waits), or neither (its key, its sealed value and its
//! entry of the known-value index are dropped).

// PORTED FROM crates/oneiron/src/secret_custody/storage_seal.rs (651 lines), the value at rest, FIX by FIX:
// - KS-6 / FIX-LIST 5687: each generation sealed under its own erasable key -> `deposit_for` makes one wrapping key per version.
// - the associated data binds the credential, its generation and its role -> `seal_binding` binds the value's id and the version's own key.
// - every write seals before the row is put, in the writer that minted the key -> the deposit is saved before any row names it (SC22).
// - an empty (revoked) value is stored empty, under no key -> `prepare_erase` drops every sealed version.
// - a read that needs no value never opens one -> a record's fields are plain; only a lend, a reveal, a use or the archive opens.
// - FIX-LIST 10671, a restore checks that a row opens before landing it -> fell away: nothing lands by itself; a row whose key is retired opens nothing and stays masked.
// - the stored and the plain DTO forms of one record -> one stored form (`row_body`), the value only ever as an `Envelope`.
use super::{CustodyReceipt, CustodyRecord, KEPT_VALUE_LIFE, Kept, KeptVersion, PURPOSE_KEPT_VALUE_SEAL, PutAsk, SecretValue, ValueMove, ValueState, must_be_kept, seal_binding};
use crate::envelope::{Envelope, ReceivingKey, Sealing, seal_for_machine};
use crate::policy::PolicyRead;
use crate::{Handle, Keystore, SecretId, WrapKeyHandle, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The handle of a pending deposit: the handle of the wrapping key its value is sealed under. It
/// is not secret and shows nothing; it rides in the input of the put or the rotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PendingHandle(pub WrapKeyHandle);

impl PendingHandle {
    /// The id of the kept value that a put of this deposit makes: one deposit, one id, so a put
    /// that is held, tried again or replayed names the same row, and "does a committed record name
    /// this deposit" is one read by key.
    pub fn secret_of_put(&self) -> SecretId {
        SecretId::of(&[&self.0.0.to_stored()])
    }
}

/// A pending deposit, as [`Keystore::pending_deposits`] lists it: its handle and the kept value
/// it is for (the value a put of it makes, or the value it rotates).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingDeposit {
    pub handle: PendingHandle,
    pub secret: SecretId,
}

/// Deposit, the first phase of a put (`rotates: None`) or of a rotation (`rotates`: the value it
/// rotates): the value sealed under a new wrapping key and remembered for masking, the keystore
/// saved, all before any act names it. The bytes are wiped when `value` drops here.
pub fn deposit(keystore: &mut Keystore, value: SecretValue, rotates: Option<SecretId>) -> Result<PendingHandle, Refusal> {
    deposit_for(
        keystore,
        &value,
        rotates,
        true,
        &mut crate::envelope::hedge::os_source(),
    )
}

/// [`deposit`] with every random byte from the draw handed in (the host's): the new wrapping key and its handle,
/// the seal of the value, the key of the index of known values where this is its first value, and the seal of the
/// keystore's file. Refused with `secret.draw_gave_no_bytes`, the keystore as it was, when the draw gives none
/// before the save, and with `secret.wrapping_handle_occupied` when it repeats the seed of a kept key's handle; a save that fails is refused as [`Keystore::save_with`] refuses it, and the deposit it staged
/// is rolled back (its key, its pending entry, its entry of the index of known values, the index's key where the
/// deposit made it).
pub fn deposit_from(keystore: &mut Keystore, value: SecretValue, rotates: Option<SecretId>, draw: &mut crate::Draw<'_>) -> Result<PendingHandle, Refusal> {
    deposit_for(keystore, &value, rotates, true, &mut crate::envelope::DrawRng(draw))
}

/// [`deposit_from`] on a borrowed [`SecretValue`]: seals and saves the deposit without consuming
/// or copying the caller's value, so a caller that must keep the value on a refused deposit
/// (such as [`crate::renewal::deposit_replaced`]) clears it only once the deposit succeeds.
pub(crate) fn deposit_borrowed_from(
    keystore: &mut Keystore,
    value: &SecretValue,
    rotates: Option<SecretId>,
    draw: &mut crate::Draw<'_>,
) -> Result<PendingHandle, Refusal> {
    deposit_for(
        keystore,
        value,
        rotates,
        true,
        &mut crate::envelope::DrawRng(draw),
    )
}

/// The purpose a put's or a rotation's value is sealed for when its act must travel.
pub const PURPOSE_TRAVELLING_VALUE: Purpose = Purpose::new("secret.travelling_value");

/// Seals the value of a put or a rotation for the machine that holds custody, when the act must
/// travel there (card T27: "the value goes sealed for the machine that holds custody"). The act
/// carries the envelope; `binding` is what the act is (its request's id), so the envelope opens
/// for that act alone. Only that machine's [`deposit_travelled`] opens it.
pub fn seal_value_for_custody(policy: &PolicyRead, to: &ReceivingKey, value: &SecretValue, binding: &[u8]) -> Result<Sealing, Refusal> {
    if value.is_empty() {
        return Err(Refusal::new(words::EMPTY_VALUE, "an empty value cannot be kept"));
    }
    seal_for_machine(policy, to, PURPOSE_TRAVELLING_VALUE, binding, value.bytes())
}

/// [`seal_value_for_custody`] to the custody machine's signed key records (the encryption switch, design part 3):
/// `records` is a [`crate::CapsuleContext`] whose `key_records` and `expected_slot` name Machine's state and that
/// machine's slot. Under a list other than X25519 + ML-KEM-1024 the value is sealed in the list form to the ACTIVE
/// record of every part (it waits while one is missing). ONLY `key_records` and `expected_slot` are taken from
/// `records`: the class is the door's ("between your machines"), whatever role or declared class the context names,
/// and the value is registered as a payload. It can NOT reach a private key: records are ids and public bytes.
pub fn seal_value_for_custody_to_records(policy: &PolicyRead, records: &crate::CapsuleContext, to: &ReceivingKey, value: &SecretValue, binding: &[u8]) -> Result<Sealing, Refusal> {
    if value.is_empty() {
        return Err(Refusal::new(words::EMPTY_VALUE, "an empty value cannot be kept"));
    }
    let context = crate::CapsuleContext { key_records: records.key_records, expected_slot: records.expected_slot, ..crate::CapsuleContext::between_machines(crate::Protects::Payload) };
    crate::seal_for(policy, &context, to, PURPOSE_TRAVELLING_VALUE, binding, value.bytes())
}

/// [`deposit_travelled`] of a value sealed in EITHER form, opened by the key records its parts name
/// ([`Keystore::open_sealed_to_key_records`]): what [`seal_value_for_custody_to_records`] sealed opens here. Only
/// `key_records` and `slot` are taken from `context`: the class is the door's ("between your machines"), as at the seal.
pub fn deposit_travelled_by_records(keystore: &mut Keystore, policy: &PolicyRead, context: &crate::OpenContext<'_>, sealed: &Envelope, binding: &[u8], rotates: Option<SecretId>) -> Result<PendingHandle, Refusal> {
    let between = crate::OpenContext { by_role: crate::CapsuleClass::BetweenYourMachines, declared: None, ..*context };
    let value = SecretValue::new(keystore.open_sealed_to_key_records(policy, &between, PURPOSE_TRAVELLING_VALUE, binding, sealed)?);
    deposit_for(
        keystore,
        &value,
        rotates,
        true,
        &mut crate::envelope::hedge::os_source(),
    )
}

/// [`seal_value_for_custody`] with every random byte of the seal from the draw handed in (the host's).
pub fn seal_value_for_custody_from(policy: &PolicyRead, to: &ReceivingKey, value: &SecretValue, binding: &[u8], draw: &mut crate::Draw<'_>) -> Result<Sealing, Refusal> {
    if value.is_empty() {
        return Err(Refusal::new(words::EMPTY_VALUE, "an empty value cannot be kept"));
    }
    crate::envelope::seal_for_machine_from(policy, to, PURPOSE_TRAVELLING_VALUE, binding, value.bytes(), draw)
}

/// [`deposit`] of a value that travelled sealed for this machine: opened with this keystore's
/// receiving key inside Secret and deposited at once; the plain bytes go nowhere else. `policy` is
/// the read of the vault's crypto policy made for this open.
pub fn deposit_travelled(keystore: &mut Keystore, policy: &PolicyRead, sealed: &Envelope, binding: &[u8], rotates: Option<SecretId>) -> Result<PendingHandle, Refusal> {
    let value = SecretValue::new(keystore.open_sealed_for_this_machine(policy, PURPOSE_TRAVELLING_VALUE, binding, sealed)?);
    deposit_for(
        keystore,
        &value,
        rotates,
        true,
        &mut crate::envelope::hedge::os_source(),
    )
}

/// [`deposit_travelled`] with every random byte of the deposit from the draw handed in ([`deposit_from`]).
pub fn deposit_travelled_from(keystore: &mut Keystore, policy: &PolicyRead, sealed: &Envelope, binding: &[u8], rotates: Option<SecretId>, draw: &mut crate::Draw<'_>) -> Result<PendingHandle, Refusal> {
    let value = SecretValue::new(keystore.open_sealed_for_this_machine(policy, PURPOSE_TRAVELLING_VALUE, binding, sealed)?);
    deposit_for(keystore, &value, rotates, true, &mut crate::envelope::DrawRng(draw))
}

/// A deposit for a given kept value (`None`: the value a put of it makes). Without `save` the
/// caller saves before any row names the key.
pub(super) fn deposit_for(keystore: &mut Keystore, value: &SecretValue, secret: Option<SecretId>, save: bool, rng: &mut (impl rand_core::TryCryptoRng + ?Sized)) -> Result<PendingHandle, Refusal> {
    if value.is_empty() {
        return Err(Refusal::new(words::EMPTY_VALUE, "an empty value cannot be kept"));
    }
    if let Some(mark) = crate::broker::mark_held(value.bytes()) {
        // Which mark, in words: the mark's own text would be the refused value where the value is the mark.
        return Err(Refusal::new(words::VALUE_HOLDS_A_MARK, format!("the value holds {mark}, the text that is written in place of a value: a mark in an answer could then not be told from the value, so nothing was kept")));
    }
    let no_bytes = || Refusal::new(words::DRAW_GAVE_NO_BYTES, "the draw handed in gave no random bytes for the deposit; nothing was kept and the keystore is as it was");
    let (saved_before, had_index_key) = (keystore.is_saved(), keystore.has_index_key());
    let wrap = keystore.make_wrapping_key_from(rng).map_err(|why| match why {
        crate::keystore::NoWrappingKey::DrawGaveNoBytes => no_bytes(),
        crate::keystore::NoWrappingKey::HandleOccupied => Refusal::new(words::WRAPPING_HANDLE_OCCUPIED, "the draw handed in repeated the seed of the handle of a wrapping key that is kept; a kept key is never replaced, so nothing was kept and the keystore is as it was"),
    })?;
    let handle = PendingHandle(wrap);
    let secret = secret.unwrap_or_else(|| handle.secret_of_put());
    let sealed = keystore.seal_under_from(&wrap, PURPOSE_KEPT_VALUE_SEAL, &seal_binding(&secret, &wrap), value.bytes(), rng);
    let Some((sealed, known)) = sealed.and_then(|sealed| Some((sealed, keystore.remember_value_from(secret, value.bytes(), rng)?))) else {
        // The draw ended after the key was made: the key goes, and the keystore is as saved as it was.
        keystore.roll_back_deposit_just_made(&wrap, had_index_key, saved_before);
        return Err(no_bytes());
    };
    keystore.add_deposit(wrap, secret, sealed.into_bytes(), Some(known));
    if save && let Err(refused) = keystore.save_changes_from(rng) {
        // No handle is given, so nothing of the deposit stays staged for a later save: the pending deposit, its
        // entry of the index of known values, its key and the index's key where this deposit made it go, and
        // the keystore is as saved as it was.
        keystore.roll_back_deposit_just_made(&wrap, had_index_key, saved_before);
        return Err(refused);
    }
    Ok(handle)
}

/// A pending deposit read out of the keystore before the verb's body runs: the value it is for,
/// its wrapping key's handle and its sealed bytes. It holds only ciphertext; the body takes it as
/// an immutable value and never the keystore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedDeposit {
    pub handle: PendingHandle,
    pub secret: SecretId,
    pub sealed: Envelope,
}

/// Reads a pending deposit by its handle (the host does this before `call`, beside the deposit).
/// Refused with `secret.no_deposit` when this keystore holds no pending deposit of the handle.
pub fn resolve_deposit(keystore: &Keystore, pending: PendingHandle) -> Result<ResolvedDeposit, Refusal> {
    let (secret, sealed) = keystore
        .deposit_of(&pending.0)
        .ok_or_else(|| Refusal::new(words::NO_DEPOSIT, "no pending deposit of this handle is kept on this machine"))?;
    let sealed = Envelope::from_borrowed(sealed).ok_or_else(|| Refusal::new(words::CANNOT_OPEN, "the deposit's sealed bytes do not read"))?;
    Ok(ResolvedDeposit { handle: pending, secret, sealed })
}

/// The version a resolved deposit becomes: its wrapping key's handle and its sealed bytes.
fn deposited_version(deposit: &ResolvedDeposit, secret: SecretId, number: u32, now: Moment) -> Result<KeptVersion, Refusal> {
    if deposit.secret != secret {
        return Err(Refusal::new(words::WRONG_SECRET, "the deposit was made for another kept value"));
    }
    Ok(KeptVersion { number, made: now, wrap: deposit.handle.0, sealed: Some(deposit.sealed.clone()) })
}

/// Put (step 3, 1.2, row 1), the second phase: absent to kept, version 1, from a pending deposit.
/// "Never a claim": only the handle goes on. PURE: the keystore is read, not written.
pub fn put_deposited(keystore: &Keystore, pending: PendingHandle, ask: PutAsk) -> Result<Kept, Refusal> {
    put_resolved(&resolve_deposit(keystore, pending)?, ask)
}

/// [`put_deposited`] on a deposit the host resolved before the body: the body takes no keystore.
pub fn put_resolved(deposit: &ResolvedDeposit, ask: PutAsk) -> Result<Kept, Refusal> {
    let state = KEPT_VALUE_LIFE.go(ValueState::Absent, ValueMove::Put, ValueState::Kept)?;
    kept_from(deposit, deposit.handle.secret_of_put(), state, ask)
}

pub(super) fn kept_from(deposit: &ResolvedDeposit, id: SecretId, state: ValueState, ask: PutAsk) -> Result<Kept, Refusal> {
    let version = deposited_version(deposit, id, 1, ask.now)?;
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

/// Rotate (row "rotate"), the second phase: the owner's act, never by itself. The deposit becomes
/// the next version under its own wrapping key; the old versions stay sealed and their values stay
/// masked (SE-4). An open lend keeps the old value until it is renewed (SE-5). PURE.
pub fn rotate_deposited(keystore: &Keystore, record: &CustodyRecord, pending: PendingHandle, by: Id, now: Moment) -> Result<(CustodyRecord, CustodyReceipt), Refusal> {
    must_be_kept(record)?;
    rotate_resolved(record, &resolve_deposit(keystore, pending)?, by, now)
}

/// [`rotate_deposited`] on a deposit the host resolved before the body: the body takes no keystore.
pub fn rotate_resolved(record: &CustodyRecord, deposit: &ResolvedDeposit, by: Id, now: Moment) -> Result<(CustodyRecord, CustodyReceipt), Refusal> {
    must_be_kept(record)?;
    let state = KEPT_VALUE_LIFE.go(record.state, ValueMove::Rotate, ValueState::Kept)?;
    if record.versions.iter().any(|v| v.wrap == deposit.handle.0) {
        return Err(Refusal::new(words::DEPOSIT_ALREADY_NAMED, "this deposit is already a version of the value"));
    }
    let from = record.version();
    let to = from + 1;
    let version = deposited_version(deposit, record.id, to, now)?;
    let mut next = record.clone();
    next.state = state;
    next.versions.push(version);
    Ok((next, CustodyReceipt::Rotated { secret: record.id, from, to, by }))
}

/// What a sweep of the pending deposits did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DepositsSwept {
    /// Named by a committed record: kept, the pending mark gone.
    pub kept: u32,
    /// Still named by an open act: left pending.
    pub waiting: u32,
    /// Named by nothing: the key, the sealed value and the index entry dropped.
    pub dropped: u32,
}

/// Settles every pending deposit of this keystore (at `open`, and at `tick`). For each one the
/// Gate answers ONE read by key, `record_of(the deposit's kept value)`: the committed custody
/// record of that id, or none. A deposit that a version of that record names is kept. Otherwise it
/// waits while `open_acts` holds its handle (a held put, an act in flight), and is dropped when no
/// open act names it. A read that fails stops the sweep with nothing dropped: a deposit is never
/// dropped because a list was short.
pub fn sweep_deposits(
    keystore: &mut Keystore,
    open_acts: &BTreeSet<PendingHandle>,
    record_of: &dyn Fn(&SecretId) -> Result<Option<CustodyRecord>, Refusal>,
) -> Result<DepositsSwept, Refusal> {
    let mut swept = DepositsSwept::default();
    let mut fates = Vec::new();
    for d in keystore.pending_deposits() {
        let named = record_of(&d.secret)?.is_some_and(|r| r.id == d.secret && r.versions.iter().any(|v| v.wrap == d.handle.0));
        fates.push((d.handle, named));
    }
    for (handle, named) in fates {
        if named {
            keystore.settle_deposit(&handle.0, true);
            swept.kept += 1;
        } else if open_acts.contains(&handle) {
            swept.waiting += 1;
        } else {
            keystore.settle_deposit(&handle.0, false);
            swept.dropped += 1;
        }
    }
    keystore.save_changes()?;
    Ok(swept)
}
