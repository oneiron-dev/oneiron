//! Notion 4: **Secret** (DESIGN.md 3.16; step 2, 5.1 row 4 and seams 1, 3, 10; step 3, 1.2).
//!
//! The one decision it hides: custody, where secret bytes may exist and how they are lent.
//! Its lower part (step 2, choice 18): the keeping of keys and the ONE versioned format for sealed
//! envelopes and signatures. Exactly one module ever holds secret bytes: this crate.
//! CHOICE[C5]: Secret is its own notion, apart from Vault, and the one module that holds secret bytes.
//! CHOICE[C8]: its lower part keeps keys and defines the one format for sealed envelopes and signatures.
//!
//! Secret sits below the Store and below Vault. It cannot name the Store: custody records are given
//! as serde row bodies and pure moves; the Gate reads and writes them. A use, a lend and a reveal
//! are verbs judged at the Gate, which then calls Secret down. What Secret keeps itself, outside the
//! Store, is the machine's keystore ([`Keystore`]): private keys, the Store's file key, the wrapping
//! key of every version of a kept value, and the index of known values that masking reads.
//!
//! The parts:
//! - [`envelope`]: the one sealed format (the leaf's envelope in parts, bound to a purpose and to
//!   the thing it is for), and the ONE seal to a public key ([`seal_for`]; card T26), written
//!   under the read of the vault's crypto policy that each seal is handed.
//! - [`Keystore`]: in memory or in a folder on this machine, sealed under one machine key file.
//! - [`custody`]: the two lives of step 3, 1.2 (the kept value, a lend) as [`Life`] statics, the
//!   row bodies, and the moves put, rotate, take back, erase, reveal, lend, renew, end; masking.
//! - [`scan`]: the write-time scan with a short declared list of patterns, and the lift.
//! - [`broker`]: the binding a Grant must name, the pack's table of request classes (D10), the
//!   admitted use, the key placed for one request, and stripping of a brokered answer.
//! - [`acts`]: the rules of Secret's own kinds of signed act (step 2, seam 3).
//! - [`rule`]: the rule of a class of capsule (the encryption switch): its grammar and stored form, the check of
//!   a list against it, the comparison of two rules, and what a list stands on. It holds no secret bytes.
//! - [`signing`]: format 2 of the core's signature (the switch's piece 11), the rules per use as data, and the
//!   verdict that tells a legacy format-1 mark from a dual record.
//! - [`sealed_row`]: a stored row sealed to one machine's receiving key under the policy, and opened with that key.
//! - [`policy`]: the vault's crypto policy, one Setting key (`vault.crypto_policy`): its record, revision 1, its
//!   declaration with the order and the check Secret supplies, the class of a capsule, and the read a seal and
//!   an open of a capsule are handed. It holds no secret bytes.
//!
//! Second pass (NOTES.md, "Second pass"), all added beside the fixed surface: the witness of a
//! commit ([`CommitWitnessKey`], [`Keystore::verify_commit`]; store-15); the erase in two phases,
//! keys retired only after the commit (`custody::prepare_erase`, `finish_erase`, `resume_erases`;
//! gate-j1-5); the ports lent and revealed bytes go to (`custody::Sandbox`, `hand_over_to`,
//! `RevealRecipient`, `hand_reveal_to`; gate-j1-3); the owner's export of his values and the way
//! back in (`custody::export_values`, `import_values`; gate-j1-8, gate-j1-9); the seals of an image
//! and an archive ([`SealPurpose`]; replica-copies-7); the one draw of random bytes
//! ([`Keystore::random`]; gate-g6-1); the file key found by a name kept beside the store
//! ([`Keystore::file_key_for_folder`]; gate-g6-2); a use bound to the Grant's binding and the
//! verb's purpose (`broker::admit_bound_use`; gate-g7-11, gate-g7-12); wipes by `zeroize`.
//!
//! Core wave (NOTES.md, "Core wave, first run"): every primitive is `leaf-crypto`'s, called only
//! in [`envelope`] and in [`verify`] and `sign_with` here; a public key, a signature and an
//! envelope write themselves as one binary; [`PublicKey::id`] is the one id rule of a key; every
//! move of custody has two phases in one order (card T27: `custody::deposit`, `put_deposited`,
//! `rotate_deposited`, `sweep_deposits`, `write_custody_section`); a custody record and a lend have
//! a stored body with one reader each (`custody::row_body`).
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`PublicKey`],
//! [`Signature`], [`KeyHandle`], [`Keystore`] with `generate`, `public`, `sign`; [`verify`];
//! [`SIGNATURE_FORMAT`]; [`FileKey`] with `generate`, `seal`, `open` (the key for the Store's files).
//!
//! [`Life`]: core_base::register::Life

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Invariant, Name};
use serde::{Deserialize, Serialize};
use std::fmt;

pub mod acts;
pub mod broker;
mod codec;
pub mod custody;
pub mod envelope;
pub mod inventory;
pub mod keystore;
pub mod policy;
pub mod renewal;
pub mod rule;
pub mod scan;
pub mod sealed_row;
pub mod session_evidence;
pub mod settings;
pub mod signing;
pub mod world_key;

pub use broker::PlacementKind;
pub use custody::{
    CommitProof, CustodyRecord, Handle, KEPT_VALUE_LIFE, LEND_LIFE, LendRecord, LendState,
    ListedSecret, SecretValue, ValueState, committed_body_digest,
};
pub use envelope::{
    ENVELOPE_FORMAT, Envelope, PURPOSE_RECEIVING_KEY, ReceivingKey, Sealing, seal_for,
    seal_for_from, seal_for_machine, seal_for_machine_from,
};
pub use inventory::{
    ActiveKeyRecords, CapsuleContext, HandedKeyRecord, InInventory, KeyCommitment,
    KeyRecordsToOpen, NO_KEY_RECORD_HANDED, NamedRecord, OpenContext, Protects, Registered,
    Registration, StoredKind, capsule_id, declared_class, in_inventory, key_record_reference,
    ways_to_every_key,
};
pub use keystore::file_keys::{
    FILE_KEY_NAME_FILE, PURPOSE_ARCHIVE_SEAL, PURPOSE_IMAGE_SEAL, SealPurpose,
};
pub use keystore::owner_confirm::{ConfirmedOwnerSignature, OwnerActClass, OwnerConfirmError};
pub use keystore::part_keys::{Draw, PURPOSE_PART_KEY};
pub use keystore::presence::{
    LOCAL_CONFIRM_WINDOW_MINUTES, LOCAL_CONFIRM_WINDOW_SECS, LocalConfirmMethod,
    LocalConfirmStatus, read_local_confirm_status,
};
pub use keystore::witness::{
    CommitWitness, CommitWitnessKey, PURPOSE_COMMIT_WITNESS, WitnessedCommit,
};
pub use keystore::{
    BlobTaint, FILE_SEAL_FORMAT, FileKey, Keystore, LocalUnlockError, PurposeSigner,
};
pub use policy::{CapsuleClass, PolicyRead, PolicyStanding, WaitsFor, class_of};
/// The id and the facts of an algorithm of the catalogue, through the one door to the leaf: a crate above Secret names
/// `core_secret::AlgorithmId` (`AlgorithmId::X25519`, `AlgorithmId::ML_KEM_1024`, ...) and never the leaf.
pub use rule::{AlgorithmFacts, AlgorithmId};
pub use sealed_row::{PURPOSE_SEALED_ROW, seal_row_for_machine};
pub use signing::{
    DualSuite, SIGNATURE_FORMAT_DUAL, SIGNATURE_RULES, SignaturePart, SignatureRule, SignatureUse,
    SignatureVerdict, SignerKeys, classical_part_verifies, parts_named, rule_of, verify_verdict,
    verify_verdict_with_provider,
};

/// The stored form of an [`AlgorithmId`], for a field of a stored or signed form:
/// `#[serde(with = "core_secret::algorithm_id_form")] algorithm: AlgorithmId`. The leaf's id has no
/// serde form of its own (the leaf names no serde); this writes and reads exactly what the plain
/// newtype `AlgorithmId(pub u16)` would. It checks no id against the catalogue: a reader of a
/// stored form gives one verdict on every build.
pub mod algorithm_id_form {
    use super::AlgorithmId;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(rename = "AlgorithmId")]
    struct Stored(u16);

    pub fn serialize<S: Serializer>(id: &AlgorithmId, to: S) -> Result<S::Ok, S::Error> {
        Stored(id.0).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<AlgorithmId, D::Error> {
        Stored::deserialize(from).map(|stored| AlgorithmId(stored.0))
    }
}

core_base::typed_id!(
    /// A kept value in custody. Made from random bytes, never from the value (SE-6).
    pub SecretId, "secret.kept_value"
);
core_base::typed_id!(
    /// One lend of a kept value.
    pub LendId, "secret.lend"
);
core_base::typed_id!(
    /// The handle of a wrapping key in the keystore: one per version of a kept value. Made from
    /// random bytes, never from the key.
    pub WrapKeyHandle, "secret.wrapping_key"
);
core_base::typed_id!(
    /// The name of a file key, made with it from random bytes and kept beside the store's files,
    /// so the key is found before the store opens (gate-g6-2). Not secret.
    pub FileKeyName, "secret.file_key_name"
);

/// The version of the signature format. Format 1: the leaf's signature record, suite Ed25519. A
/// new format (a passkey's P-256, a second suite) is added beside it, never in its place: format 2,
/// the leaf's dual record, is [`SIGNATURE_FORMAT_DUAL`] ([`signing`]).
pub const SIGNATURE_FORMAT: u8 = 1;

const SIGNING_SUITE: leaf_crypto::SuiteId = leaf_crypto::SuiteId::SIG_ED25519_V1;
// CHOICE[leaf-header]: the leaf's record names one of the old engine's six purposes; this crate's own purpose is framed into the signed bytes, so every record carries the same one.
const RECORD_PURPOSE: leaf_crypto::SigPurpose = leaf_crypto::SigPurpose::Receipt;
const RECORD_EPOCH: u64 = 1;

/// A public key (format 1: Ed25519). Safe to store, show and send. In a binary form it writes
/// itself as ONE binary of 33 bytes (the format byte, then the key), as an `Id` does; a row that
/// holds one needs no adapter.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PublicKey {
    format: u8,
    bytes: [u8; 32],
}

// Read in pieces no further than its 33 bytes.
codec::one_binary!(
    PublicKey,
    "a public key",
    PublicKey::to_stored,
    PublicKey::from_stored,
    |_: &[u8], _: usize| Some((0, 33))
);

impl PublicKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.bytes
    }
    pub fn format(&self) -> u8 {
        self.format
    }
    /// The ONE id rule of a public key, the same on every machine: the signer of an act
    /// (`core_rows::act::ActParts::signer`), the handle of the key in a keystore ([`KeyHandle`]),
    /// the root a vault keeps and a machine's name (card T26) are all this id.
    pub fn id(&self) -> Id {
        Id::of(PURPOSE_PUBLIC_KEY, &[&[self.format], &self.bytes])
    }
    /// The stored form: the format byte, then the 32 bytes of the key.
    pub fn to_stored(&self) -> [u8; 33] {
        let mut stored = [self.format; 33];
        stored[1..].copy_from_slice(&self.bytes);
        stored
    }
    /// Reads the stored form. `None` for another length or a format this build does not know.
    pub fn from_stored(stored: &[u8]) -> Option<PublicKey> {
        let (format, bytes) = stored.split_first()?;
        (*format == SIGNATURE_FORMAT).then_some(PublicKey {
            format: *format,
            bytes: bytes.try_into().ok()?,
        })
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({})", self.id().short())
    }
}

/// The purpose under which a public key's id is made.
pub const PURPOSE_PUBLIC_KEY: Purpose = Purpose::new("secret.public_key");

/// A signature in the one versioned format. In a binary form it writes itself as ONE binary (the
/// format byte, then the leaf's signature record).
#[derive(Clone, PartialEq, Eq)]
pub struct Signature {
    format: u8,
    bytes: Vec<u8>,
}

codec::one_binary!(
    Signature,
    "a signature",
    Signature::to_stored,
    Signature::from_stored
);

impl Signature {
    /// The stored form: the format byte, then the signature record.
    pub fn to_stored(&self) -> Vec<u8> {
        [&[self.format][..], &self.bytes[..]].concat()
    }
    /// Reads the stored form. `None` when there is no format byte; [`verify`] judges the rest.
    pub fn from_stored(stored: &[u8]) -> Option<Signature> {
        stored.split_first().map(|(format, bytes)| Signature {
            format: *format,
            bytes: bytes.to_vec(),
        })
    }
    /// The format byte: [`SIGNATURE_FORMAT`] or [`SIGNATURE_FORMAT_DUAL`] for a signature this build makes.
    pub fn format(&self) -> u8 {
        self.format
    }
    /// The bytes after the format byte: the leaf's signature record.
    pub(crate) fn record(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn of_format(format: u8, bytes: Vec<u8>) -> Signature {
        Signature { format, bytes }
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Signature(format {}, {} bytes)",
            self.format,
            self.bytes.len()
        )
    }
}

/// What is signed: the format version, the purpose, and the message, framed by Fingerprint's rule
/// so that a signature made for one purpose never verifies for another.
pub(crate) fn signed_bytes(purpose: Purpose, message: &[u8]) -> [u8; 32] {
    *Id::of(purpose, &[&[SIGNATURE_FORMAT], message]).as_bytes()
}

/// Checks a signature. Pure: no key is held. The ONE verifier of the core: the leaf's strict
/// record parser and its strict Ed25519 check, for this key's id as the record's signer. Format 1
/// alone: a format-2 signature is judged by [`verify_verdict`] against the signer's pinned keys, and
/// is false here, so no caller that holds only the classical key counts it as checked.
pub fn verify(key: &PublicKey, purpose: Purpose, message: &[u8], signature: &Signature) -> bool {
    if key.format != SIGNATURE_FORMAT || signature.format != SIGNATURE_FORMAT {
        return false;
    }
    let Ok(leaf_key) = leaf_crypto::VerifyingKey::from_bytes(SIGNING_SUITE, &key.bytes) else {
        return false;
    };
    let Ok(record) = leaf_crypto::SignatureRecord::parse(&signature.bytes) else {
        return false;
    };
    let signer = key.id().to_stored();
    let policy = leaf_crypto::VerifyPolicy {
        suite: SIGNING_SUITE,
        purpose: RECORD_PURPOSE,
        signer: &signer,
        min_epoch: RECORD_EPOCH,
    };
    record
        .verify(
            &signed_bytes(purpose, message),
            &policy,
            &[(&signer[..], &leaf_key)],
        )
        .is_ok()
}

/// Signs with the key made from `seed`, whose public key is `public`.
pub(crate) fn sign_with(
    seed: &[u8; 32],
    public: &PublicKey,
    purpose: Purpose,
    message: &[u8],
) -> Signature {
    let key = leaf_crypto::SigningKey::ed25519_from_seed(seed);
    let signer = public.id().to_stored();
    let record = leaf_crypto::sign(
        SIGNING_SUITE,
        RECORD_PURPOSE,
        RECORD_EPOCH,
        &signer,
        &signed_bytes(purpose, message),
        &[(&signer[..], &key)],
        &mut getrandom::SysRng,
    )
    .expect("an Ed25519 record of a whole key and a 33-byte signer is signed");
    Signature {
        format: SIGNATURE_FORMAT,
        bytes: record.to_bytes(),
    }
}

/// A handle to a private key kept in a [`Keystore`]: for a signing key the id of its public key
/// ([`PublicKey::id`]); for a part key of a key record the id of its algorithm and public bytes
/// ([`Keystore::part_key`]).
/// The handle is not the key: it can be stored and passed, and shows nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KeyHandle(pub Id);

/// The public key of the signing key made from `seed`.
pub(crate) fn public_of(seed: &[u8; 32]) -> PublicKey {
    let bytes = leaf_crypto::SigningKey::ed25519_from_seed(seed)
        .verifying_key()
        .to_bytes();
    PublicKey {
        format: SIGNATURE_FORMAT,
        bytes: bytes.try_into().expect("an Ed25519 public key is 32 bytes"),
    }
}

// ---------------------------------------------------------------------------------------------
// Purposes, words, invariants, kinds
// ---------------------------------------------------------------------------------------------

/// Every purpose this crate declares, for `core_base::fingerprint::check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<Purpose> {
    vec![
        PURPOSE_PUBLIC_KEY,
        PURPOSE_RECEIVING_KEY,
        PURPOSE_PART_KEY,
        SecretId::PURPOSE,
        LendId::PURPOSE,
        WrapKeyHandle::PURPOSE,
        envelope::PURPOSE_ENVELOPE_FRAME,
        envelope::hedge::PURPOSE_HEDGE_KEY,
        envelope::hedge::PURPOSE_HEDGE_SEED,
        envelope::hedge::PURPOSE_HEDGE_BLOCK,
        custody::PURPOSE_KEPT_VALUE_SEAL,
        custody::PURPOSE_COMMITTED_BODY,
        keystore::PURPOSE_KNOWN_VALUE,
        keystore::PURPOSE_FILE_PIECE,
        keystore::PURPOSE_KEYSTORE_FILE,
        keystore::local_unlock::PURPOSE_LOCAL_UNLOCK_AUTH,
        keystore::local_unlock::PURPOSE_LOCAL_UNLOCK_OWNER_KEY,
        keystore::PURPOSE_KIT_AUTHORITY_KEY,
        keystore::PURPOSE_KIT_SECOND_KEY,
        FileKeyName::PURPOSE,
        PURPOSE_COMMIT_WITNESS,
        PURPOSE_IMAGE_SEAL,
        PURPOSE_ARCHIVE_SEAL,
        custody::PURPOSE_ARCHIVED_VALUES,
        custody::PURPOSE_TRAVELLING_VALUE,
        world_key::PURPOSE_WORLD_KEY_WRAP,
        world_key::PURPOSE_WORLD_KEY_COMMITMENT,
        world_key::PURPOSE_WORLD_KEY_BINDING,
        inventory::PURPOSE_CAPSULE,
        inventory::PURPOSE_KEY_COMMITMENT,
        inventory::PURPOSE_CAPSULE_BOUND_TO,
        sealed_row::PURPOSE_SEALED_ROW,
        session_evidence::PURPOSE_SESSION_SPAN_ID,
        session_evidence::PURPOSE_SESSION_SPAN_SEAL,
        session_evidence::PURPOSE_SESSION_UPLOAD_SEAL,
        session_evidence::PURPOSE_SESSION_UPLOAD_PREFIX,
        session_evidence::PURPOSE_SESSION_KEPT_SNAPSHOT,
    ]
}

/// The words a refusal of Secret can end in.
pub mod words {
    use core_base::register::Name;
    /// The value is not in custody now: it was taken back or erased.
    pub const NOT_KEPT: Name = Name::new("secret.not_kept");
    /// An empty value cannot be kept.
    pub const EMPTY_VALUE: Name = Name::new("secret.empty_value");
    /// A use names no binding: "A missing binding refuses the call" (ARCH-0069 `#broker-grant-check`).
    pub const NO_BINDING: Name = Name::new("secret.no_binding");
    /// The binding the Grant names is not one of the kept value's bindings.
    pub const BINDING_NOT_ON_RECORD: Name = Name::new("secret.binding_not_on_record");
    /// The request goes to a host the binding does not name.
    pub const WRONG_DESTINATION: Name = Name::new("secret.wrong_destination");
    /// A paid use or lend names no hold on a line (LN-4). The one paid use that needs none is a paid read no line
    /// covers (`broker::admit_uncovered_paid_read`).
    pub const PAID_WITHOUT_HOLD: Name = Name::new("secret.paid_without_hold");
    /// A lend names neither a further Grant nor an Owner's yes.
    pub const LEND_WITHOUT_BASIS: Name = Name::new("secret.lend_without_basis");
    /// A reveal names neither a covering Grant nor an Owner's yes.
    pub const REVEAL_WITHOUT_BASIS: Name = Name::new("secret.reveal_without_basis");
    /// The Setting `secret.archive_carries_values` is off: the archive carries handles only.
    pub const ARCHIVE_VALUES_OFF: Name = Name::new("secret.archive_values_off");
    /// The end of a lend is not later than now.
    pub const LEND_END_NOT_LATER: Name = Name::new("secret.lend_end_not_later");
    /// The lend is not open.
    pub const LEND_NOT_OPEN: Name = Name::new("secret.lend_not_open");
    /// A lend, a ticket or a record of another kept value was given.
    pub const WRONG_SECRET: Name = Name::new("secret.wrong_secret");
    /// The commit that must come before the bytes does not hold the row (SE-7).
    pub const NOT_COMMITTED: Name = Name::new("secret.not_committed");
    /// A take back or an erase was not given every open lend of the value (SE-5).
    pub const OPEN_LENDS_UNLISTED: Name = Name::new("secret.open_lends_unlisted");
    /// The sealed bytes cannot be opened here: the wrapping key is retired or not on this machine.
    pub const CANNOT_OPEN: Name = Name::new("secret.cannot_open");
    /// The keystore folder could not be read or written.
    pub const KEYSTORE_IO: Name = Name::new("secret.keystore_io");
    /// Another process holds the keystore folder.
    pub const KEYSTORE_LOCKED: Name = Name::new("secret.keystore_locked");
    /// The keystore file does not open under the machine key, or is not of a known form.
    pub const KEYSTORE_DAMAGED: Name = Name::new("secret.keystore_damaged");
    /// The keystore file is there and the machine key file is not.
    pub const MACHINE_KEY_MISSING: Name = Name::new("secret.machine_key_missing");
    /// A signed act of a kind Secret does not keep.
    pub const ACT_KIND_UNKNOWN: Name = Name::new("secret.act_kind_unknown");
    /// The payload of a signed act does not read as its kind's payload.
    pub const ACT_UNREADABLE: Name = Name::new("secret.act_unreadable");
    /// The signer had not the standing the kind needs, in the state before the act.
    pub const SIGNER_WITHOUT_STANDING: Name = Name::new("secret.signer_without_standing");
    /// A request's path is not plain, so the pack's table cannot sort it.
    pub const PATH_NOT_PLAIN: Name = Name::new("secret.path_not_plain");
    /// A value the broker cannot watch for in an answer is not placed on a request.
    pub const VALUE_NOT_WATCHABLE: Name = Name::new("secret.value_not_watchable");
    /// A world key's wrap does not open for this machine, this binding and this pad.
    pub const WORLD_KEY_UNOPENED: Name = Name::new("secret.world_key_unopened");
    /// A wrap names a machine that may not hold the world's key.
    pub const RECIPIENT_MAY_NOT_HOLD: Name = Name::new("secret.recipient_may_not_hold");
    /// The act goes back behind what the folded state already holds; it counts for nothing.
    pub const ACT_STALE: Name = Name::new("secret.act_stale");
    /// The act was already counted (a request or its result, a second time).
    pub const ACT_REPEATED: Name = Name::new("secret.act_repeated");
    /// The act names something the folded state does not hold yet; it waits for proof.
    pub const ACT_WAITS_FOR_PROOF: Name = Name::new("secret.act_waits_for_proof");
    /// The proof carries no witness of the store's writer, where one is required (store-15).
    pub const WITNESS_MISSING: Name = Name::new("secret.witness_missing");
    /// The witness is not this keystore's: another keystore's key, another store, or changed.
    pub const WITNESS_INVALID: Name = Name::new("secret.witness_invalid");
    /// This keystore already gave its one witness key in this process.
    pub const WITNESS_ALREADY_GIVEN: Name = Name::new("secret.witness_already_given");
    /// No sandbox is filled: no lend (gate-j1-3).
    pub const NO_SANDBOX: Name = Name::new("secret.no_sandbox");
    /// No recipient of a reveal is filled: no reveal (gate-j1-3).
    pub const NO_RECIPIENT: Name = Name::new("secret.no_recipient");
    /// The sandbox has not seen an ended lend's clean-up done yet.
    pub const CLEANUP_NOT_SEEN: Name = Name::new("secret.cleanup_not_seen");
    /// No file key of that name is kept on this machine.
    pub const FILE_KEY_UNKNOWN: Name = Name::new("secret.file_key_unknown");
    /// A store's folder holds files and no file key's name (gate-g6-2).
    pub const FILE_KEY_NAME_MISSING: Name = Name::new("secret.file_key_name_missing");
    /// The file key's name beside a store does not read.
    pub const FILE_KEY_NAME_UNREADABLE: Name = Name::new("secret.file_key_name_unreadable");
    /// An archive's sealed values do not open under the key and the archive given, or are not of a known form.
    pub const ARCHIVE_UNREADABLE: Name = Name::new("secret.archive_unreadable");
    /// The stored body of a custody record or a lend does not read in the stored form, or a sealed row opened to bytes
    /// that are no stored row.
    pub const ROW_UNREADABLE: Name = Name::new("secret.row_unreadable");
    /// No pending deposit of that handle is kept on this machine: it was swept, or made elsewhere.
    pub const NO_DEPOSIT: Name = Name::new("secret.no_deposit");
    /// The deposit is already a version of the value it rotates.
    pub const DEPOSIT_ALREADY_NAMED: Name = Name::new("secret.deposit_already_named");
    /// The bytes given as a machine's receiving key are not a whole key of the suite (card T26).
    pub const RECEIVING_KEY_UNREADABLE: Name = Name::new("secret.receiving_key_unreadable");
    /// The envelope was not sealed for this machine's receiving key, or for another purpose or thing.
    pub const NOT_SEALED_FOR_THIS_MACHINE: Name = Name::new("secret.not_sealed_for_this_machine");
    /// The verb declares no purpose for a use of a kept value (gate-g7-12).
    pub const NO_DECLARED_PURPOSE: Name = Name::new("secret.no_declared_purpose");
    /// The Grant's binding names another purpose than the one the verb declared.
    pub const PURPOSE_NOT_DECLARED: Name = Name::new("secret.purpose_not_declared");
    /// The algorithm id is no row of the catalogue: no key is made for it.
    pub const ALGORITHM_UNKNOWN: Name = Name::new("secret.algorithm_unknown");
    /// The algorithm's provider gave no key of the catalogue's sizes: nothing was kept.
    pub const PART_KEY_NOT_MADE: Name = Name::new("secret.part_key_not_made");
    /// Nothing was sealed to a public key: the seal waits until the crypto policy is settled.
    pub const SEAL_WAITS_FOR_POLICY: Name = Name::new("secret.seal_waits_for_policy");
    /// A registration of the inventory is of another capsule than the one it was read with.
    pub const REGISTRATION_OF_ANOTHER_CAPSULE: Name =
        Name::new("secret.registration_of_another_capsule");
    /// A capsule's list and object epoch are not under the crypto policy's "read" or "leaving": nothing was opened.
    pub const CAPSULE_POINT_NOT_READ: Name = Name::new("secret.capsule_point_not_read");
    /// An act on the crypto policy clears it, or writes a value that is no policy.
    pub const POLICY_UNREADABLE: Name = Name::new("secret.policy_unreadable");
    /// Condition 1: the act is not one revision higher than the act in force, or ends a fork and is not the Owner's.
    pub const POLICY_NOT_NEXT: Name = Name::new("secret.policy_not_next");
    /// Condition 2: the act is signed below the signature line of the revision before it.
    pub const POLICY_SIGNED_BELOW: Name = Name::new("secret.policy_signed_below");
    /// The act asks the next act for a signature format this build does not make.
    pub const POLICY_SIGNATURE_FORMAT_NOT_MADE: Name =
        Name::new("secret.policy_signature_format_not_made");
    /// The act asks the next act for a signature line above the one its own signature meets.
    pub const POLICY_LINE_ABOVE_ITS_OWN: Name = Name::new("secret.policy_line_above_its_own");
    /// The act raises the signature line to format 2 while a key of an Owner holds no hash-based pins, or while no
    /// key signs as an Owner (a hosted vault before the Owner's first key is bound and pinned).
    pub const POLICY_LINE_OWNER_KEY_NOT_PINNED: Name =
        Name::new("secret.policy_line_owner_key_not_pinned");
    /// The act asks the next act on the policy for a signature line above format 1 and the build allows no raise of
    /// the line (`core_pack::Tables::line_raise_allowed`, off by default): the pins of a second key are not built yet.
    pub const POLICY_LINE_RAISE_NOT_BUILT: Name = Name::new("secret.policy_line_raise_not_built");
    /// A close of the policy's window would drop a live capsule (or a registration that does not read) that the
    /// call does not name as dropped.
    pub const POLICY_CLOSE_DROPS_UNNAMED: Name = Name::new("secret.policy_close_drops_unnamed");
    /// Condition 3: a written list or a list under "read" fails its class's rule or names what it may not.
    pub const POLICY_LIST_FAILS: Name = Name::new("secret.policy_list_fails");
    /// Condition 4: "read" does not hold what the revision writes at its own epoch.
    pub const POLICY_WRITTEN_NOT_READ: Name = Name::new("secret.policy_written_not_read");
    /// Condition 5: a point the revision before did not cover stands in the coverage.
    pub const POLICY_POINT_RETURNS: Name = Name::new("secret.policy_point_returns");
    /// Condition 6: a point leaves the coverage outside a close.
    pub const POLICY_LEAVES_WITHOUT_CLOSE: Name = Name::new("secret.policy_leaves_without_close");
    /// Condition 7: an algorithm is lifted in an act that is not the Owner's alone, made for that.
    pub const POLICY_LIFT_NOT_THE_OWNERS_ALONE: Name =
        Name::new("secret.policy_lift_not_the_owners_alone");
    /// Condition 8: an act under a Grant does more than tighten.
    pub const POLICY_GRANT_ONLY_TIGHTENS: Name = Name::new("secret.policy_grant_only_tightens");
    /// A login names the secret of its client, and that value is not in custody, or the issuer refused the client.
    pub const CLIENT_NOT_CONNECTED: Name = Name::new("secret.client_not_connected");
    /// The issuer ended a login that renews itself: no request is made for it until the Owner connects it again.
    pub const LOGIN_ENDED: Name = Name::new("secret.login_ended");
    /// The keystore file opens, and the part keys at its end are not as this build writes them.
    pub const KEYSTORE_PART_KEYS_NOT_READ: Name = Name::new("secret.keystore_part_keys_not_read");
    /// A seal was told that it wraps a key, and the bytes it was handed are not that key.
    pub const WRAP_NOT_OF_ITS_KEY: Name = Name::new("secret.wrap_not_of_its_key");
    /// The draw handed to a deposit gave no random bytes; nothing was kept.
    pub const DRAW_GAVE_NO_BYTES: Name = Name::new("secret.draw_gave_no_bytes");
    /// The draw handed to a deposit repeated the seed of the handle of a wrapping key that is kept; nothing was kept.
    pub const WRAPPING_HANDLE_OCCUPIED: Name = Name::new("secret.wrapping_handle_occupied");
    /// A seal's declared class is neither the class the recipient's role gives nor the raise to "kept for years".
    pub const DECLARED_CLASS_CONFLICTS: Name = Name::new("secret.declared_class_conflicts");
    /// An issuer answered, as a login's short-lived value, the login's kept value or the secret of its client.
    pub const SHORT_LIVED_VALUE_REPEATS_A_KEPT_ONE: Name =
        Name::new("secret.short_lived_value_repeats_a_kept_one");
    /// The key records handed to a seal are not one active record for each part of the list, of one recipient and purpose.
    pub const KEY_RECORDS_NOT_ONE_ACTIVE_SET: Name =
        Name::new("secret.key_records_not_one_active_set");
    /// A part of a capsule names a key record that is not ONE record of the recipient the open expects, for the
    /// key purpose and the algorithm of that part: nothing was opened.
    pub const KEY_RECORD_NOT_THE_RECIPIENTS: Name =
        Name::new("secret.key_record_not_the_recipients");
    /// A part of a capsule names a key record of the recipient that opens nothing now (staged, or retired with no
    /// live capsule naming it): nothing was opened.
    pub const KEY_RECORD_OPENS_NOTHING: Name = Name::new("secret.key_record_opens_nothing");
    /// A capsule in the list form is stamped with another class than the one its reader works out from the
    /// recipient's role and the purpose's declaration: nothing was opened.
    pub const CAPSULE_CLASS_DIFFERS: Name = Name::new("secret.capsule_class_differs");
    /// The bytes that would leave after every mark was written still held a known value: nothing of the answer is handed on.
    pub const ANSWER_WITHHELD: Name = Name::new("secret.answer_withheld");
    /// A value to keep holds the text of a mark that is written in place of a value; nothing was kept.
    pub const VALUE_HOLDS_A_MARK: Name = Name::new("secret.value_holds_a_mark");
    /// A pack's put holds content of a pattern of the scan (`scan::first_pattern_in`); nothing of it is stored.
    pub const CONTENT_HOLDS_A_SECRET: Name = Name::new("secret.content_holds_a_secret");
}

/// Every word of [`words`].
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NOT_KEPT,
        EMPTY_VALUE,
        NO_BINDING,
        BINDING_NOT_ON_RECORD,
        WRONG_DESTINATION,
        PAID_WITHOUT_HOLD,
        LEND_WITHOUT_BASIS,
        REVEAL_WITHOUT_BASIS,
        ARCHIVE_VALUES_OFF,
        LEND_END_NOT_LATER,
        LEND_NOT_OPEN,
        WRONG_SECRET,
        NOT_COMMITTED,
        OPEN_LENDS_UNLISTED,
        CANNOT_OPEN,
        KEYSTORE_IO,
        KEYSTORE_LOCKED,
        KEYSTORE_DAMAGED,
        MACHINE_KEY_MISSING,
        ACT_KIND_UNKNOWN,
        ACT_UNREADABLE,
        SIGNER_WITHOUT_STANDING,
        PATH_NOT_PLAIN,
        VALUE_NOT_WATCHABLE,
        WORLD_KEY_UNOPENED,
        RECIPIENT_MAY_NOT_HOLD,
        ACT_STALE,
        ACT_REPEATED,
        ACT_WAITS_FOR_PROOF,
        WITNESS_MISSING,
        WITNESS_INVALID,
        WITNESS_ALREADY_GIVEN,
        NO_SANDBOX,
        NO_RECIPIENT,
        CLEANUP_NOT_SEEN,
        FILE_KEY_UNKNOWN,
        FILE_KEY_NAME_MISSING,
        FILE_KEY_NAME_UNREADABLE,
        ARCHIVE_UNREADABLE,
        ROW_UNREADABLE,
        NO_DEPOSIT,
        DEPOSIT_ALREADY_NAMED,
        RECEIVING_KEY_UNREADABLE,
        NOT_SEALED_FOR_THIS_MACHINE,
        NO_DECLARED_PURPOSE,
        PURPOSE_NOT_DECLARED,
        ALGORITHM_UNKNOWN,
        PART_KEY_NOT_MADE,
        SEAL_WAITS_FOR_POLICY,
        REGISTRATION_OF_ANOTHER_CAPSULE,
        CAPSULE_POINT_NOT_READ,
        POLICY_UNREADABLE,
        POLICY_NOT_NEXT,
        POLICY_SIGNED_BELOW,
        POLICY_SIGNATURE_FORMAT_NOT_MADE,
        POLICY_LINE_ABOVE_ITS_OWN,
        POLICY_LINE_OWNER_KEY_NOT_PINNED,
        POLICY_LINE_RAISE_NOT_BUILT,
        POLICY_CLOSE_DROPS_UNNAMED,
        POLICY_LIST_FAILS,
        POLICY_WRITTEN_NOT_READ,
        POLICY_POINT_RETURNS,
        POLICY_LEAVES_WITHOUT_CLOSE,
        POLICY_LIFT_NOT_THE_OWNERS_ALONE,
        POLICY_GRANT_ONLY_TIGHTENS,
        CLIENT_NOT_CONNECTED,
        LOGIN_ENDED,
        KEYSTORE_PART_KEYS_NOT_READ,
        WRAP_NOT_OF_ITS_KEY,
        KEY_RECORDS_NOT_ONE_ACTIVE_SET,
        KEY_RECORD_NOT_THE_RECIPIENTS,
        KEY_RECORD_OPENS_NOTHING,
        CAPSULE_CLASS_DIFFERS,
        DRAW_GAVE_NO_BYTES,
        WRAPPING_HANDLE_OCCUPIED,
        DECLARED_CLASS_CONFLICTS,
        SHORT_LIVED_VALUE_REPEATS_A_KEPT_ONE,
        ANSWER_WITHHELD,
        VALUE_HOLDS_A_MARK,
        CONTENT_HOLDS_A_SECRET,
    ]
}

/// The invariants of Secret (step 3, 1.2; SE-7 to SE-9 as card T27 mends them, SE-10 from card T26), by id.
pub const INVARIANTS: &[Invariant] = &[
    Invariant {
        id: "SE-1",
        says: "Secret bytes exist only in custody, where an open lend says, where a receipted reveal put them, and in the Owner's own archive, unless he left its secrets out.",
    },
    Invariant {
        id: "SE-2",
        says: "Custody rows do not travel between machines as ordinary rows, and a custody row is not closed by another machine's delete mark alone.",
    },
    Invariant {
        id: "SE-3",
        says: "Every use is judged at the Gate when it happens: the Grant live, the binding current.",
    },
    Invariant {
        id: "SE-4",
        says: "A value that was rotated or taken back stays masked wherever it once appeared, also after a restore.",
    },
    Invariant {
        id: "SE-5",
        says: "A take-back ends every open lend. A rotation reaches a process that holds the old value only when its lend is renewed.",
    },
    Invariant {
        id: "SE-6",
        says: "An erased secret leaves no fingerprint anywhere.",
    },
    Invariant {
        id: "SE-7",
        says: "Every move of custody has two phases. A key or a sealed value is saved before the row that names it. A key is destroyed, and bytes are handed over, only after the commit that says so, against the Store's witness of that commit. A step cut between the two is finished at open. A refused commit destroys nothing and lets nothing out.",
    },
    Invariant {
        id: "SE-8",
        says: "The value of a put or a rotation is handed to Secret and never carried in an act's input; a held act holds a handle.",
    },
    Invariant {
        id: "SE-9",
        says: "Only the Store's writer can make the proof of a commit.",
    },
    Invariant {
        id: "SE-10",
        says: "A file key never leaves its machine. What leaves is sealed under a key of its own, wrapped for its readers.",
    },
];

/// The declaration of one kind of row of Secret, in the terms this crate can name.
///
/// TRIAL[secret-1]: `core_rows::store::kinds::KindDecl` is above Secret and cannot be named here; the Gate turns each of these into a `KindDecl`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindOfRow {
    pub name: Name,
    pub table: Name,
    /// The reason its rows stay on one machine (the custody's kinds stay: SE-2); empty for a kind whose rows TRAVEL.
    pub stays_on_one_machine: &'static str,
}

/// Secret's kinds of row. The custody's two stay on the machine that holds the custody (SE-2; ARCH-0069
/// `#custody-seal-built`: "raw custody rows stay out of replication"). A capsule's registration TRAVELS with the
/// vault's rows (the encryption switch's design, part 9), so every machine answers the question "which live rows
/// are not under read" from the same rows; it holds no key byte and no plain byte.
pub fn kinds() -> Vec<KindOfRow> {
    vec![
        KindOfRow {
            name: inventory::KIND_CAPSULE_REGISTRATION,
            table: inventory::TABLE_CAPSULE_REGISTRATION,
            stays_on_one_machine: "",
        },
        KindOfRow {
            name: custody::KIND_CUSTODY_RECORD,
            table: custody::TABLE_CUSTODY,
            stays_on_one_machine: "custody rows stay out of replication; a peer cannot prove the owner wrote a custody body (SE-2)",
        },
        KindOfRow {
            name: custody::KIND_LEND,
            table: custody::TABLE_LEND,
            stays_on_one_machine: "a lend is of bytes handed over on this machine; its clean-up runs here (SE-2)",
        },
    ]
}

#[test]
fn secret_purposes_and_words_include_session_evidence_and_policy_raise() {
    use std::collections::BTreeSet;

    let purposes = purposes();
    let distinct: BTreeSet<_> = purposes.iter().collect();
    assert_eq!(distinct.len(), purposes.len());
    assert!(distinct.contains(&session_evidence::PURPOSE_SESSION_UPLOAD_PREFIX));
    assert!(distinct.contains(&session_evidence::PURPOSE_SESSION_KEPT_SNAPSHOT));

    let words = words();
    let distinct: BTreeSet<_> = words.iter().collect();
    assert_eq!(distinct.len(), words.len());
    assert!(distinct.contains(&words::POLICY_LINE_RAISE_NOT_BUILT));
}

#[cfg(test)]
mod tests;
