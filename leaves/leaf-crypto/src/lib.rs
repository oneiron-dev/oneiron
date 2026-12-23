// COPIED FROM crates/oneiron-crypto/src/lib.rs @ fc850abbb26
//! The oneiron crypto contract: one versioned format for sealed envelopes and
//! signature records, a suite table that fails closed, and a strict parser.
//!
//! This crate depends on nothing in `oneiron`. It builds no vault encryption; the
//! engine lanes that need encryption (DEK custody, the vault at rest, backups,
//! signatures, capsules) call into it. The byte format, the suite table and the
//! key schedule are specified in `README.md` next to this crate.
//!
//! The algorithms a capsule's parts may name are the rows of one closed table, the
//! catalogue ([`catalogue`]): every size is read from a row and every algorithm's code
//! is reached through its row ([`Algorithm`]). A capsule is the pair of `0x0101` or a
//! list of parts ([`CapsuleList`]).
//!
//! Every refusal is a typed [`Error`]. No error, `Debug` or `Display` output carries
//! key bytes or plaintext; secret types zeroize on drop.

/// The crate's own tests name it as a caller does.
#[cfg(test)]
extern crate self as leaf_crypto;

mod catalogue;
mod codec;
/// The tests that seal to stand-in parts and open them: inside the crate, where
/// alone a stand-in that a list's seal and open take can be made.
#[cfg(test)]
mod capsule_parts_tests;
mod envelope;
mod error;
mod keys;
mod nonce;
mod record;
#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[doc(hidden)]
pub mod stack_probe;
mod stack_wipe;
mod stretch;
mod suite;

pub use crate::catalogue::{
    Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, FASTPQ_EXCLUDED_TARGETS, Family,
    FastPqTarget, Group, KEM_X25519_MLKEM1024_V1_PARTS, MLDSA87_FIRST_PROVIDER_TARGET,
    MLDSA87_PUBLIC_KEY_LEN, MLDSA87_SECRET_KEY_LEN, MLDSA87_SIGNATURE_LEN, MlDsa87ProviderEntry,
    MlDsa87ProviderId, MlDsa87ProviderStatus, PartEncapsulation, PartKeyPair, PartKind,
    PartProvider, PartSizes, activate_mldsa87_provider, activate_mldsa87_provider_with_kat,
    active_mldsa87_provider, algorithm, catalogue, draw_from, facts_of,
    fastpq_check_excluded_target, fastpq_kat_has_run, fastpq_keygen_for_target,
    fastpq_prepared_roundtrip_for_target, fastpq_raw_target_compiled, fastpq_raw_target_supported,
    fastpq_sign_for_target, fastpq_verify_for_target, mldsa87_provider, mldsa87_providers,
    mldsa87_startup_status, parts_of, rustcrypto_kat_has_run, select_mldsa87_provider,
    select_mldsa87_provider_with_kat, take_last_mldsa87_sign_provider,
    take_last_mldsa87_verify_provider, with_mldsa87_provider,
};
pub use crate::envelope::{
    CapsuleClass, CapsuleList, CapsulePart, Envelope, Header, HeaderRef, KEY_RECORD_REFERENCE_LEN,
    Kdf, ONEV_HEADER_PREFIX_MAX, ONEV_HEADER_PREFIX_MIN, OpenKey, OpenPolicy, PartKey,
    PartRecipient, Purpose, SealKey, SealParams, WrapParams, WrapType, seal, seal_with_aad,
    seal_with_aad_into,
};
pub use crate::error::{Error, Result};
pub use crate::keys::{
    Argon2Cost, HYBRID_PUBLIC_KEY_LEN, HybridPublicKey, HybridSecretKey, Kek, PartSecret,
    Passphrase, RecoverySecret, StretchedPassphrase,
};
pub use crate::nonce::NonceLedger;
pub use crate::record::{
    CheckpointRef, RecordBody, SigPurpose, SignatureEntry, SignatureRecord, SigningKey,
    VerifyPolicy, VerifyingKey, sign,
};
pub use crate::stretch::stretch_passphrase;
pub use crate::suite::{Suite, SuiteId, SuiteKind, SuiteStatus, suite_table};

/// Upper bound on any identifier field (key id, recipient id, vault id, signer id).
pub const MAX_ID_LEN: usize = 64;
/// Upper bound on the plaintext one envelope seals. Larger artifacts are split by
/// their owner into several envelopes.
pub const MAX_PLAINTEXT_LEN: usize = 16 * 1024 * 1024;
/// AEAD tag length of every allowed AEAD suite.
pub const TAG_LEN: usize = 16;
