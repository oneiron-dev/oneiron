//! Format 2 of the core's signature (the encryption switch, version 2: part 12, "Signatures"; FOR-THE-BUILDERS
//! version 2, piece 11): the leaf's dual record, a classical part and a post-quantum part, both required. It stands
//! beside format 1 (Ed25519 alone), never in its place: a format-1 signature still verifies, and its verdict says it
//! is a legacy, classical-only mark ([`SignatureVerdict::LegacyClassicalOnly`]), never equal to format 2.
//!
//! The post-quantum keys of a signing key are made from the 32-byte seed the keystore already keeps for it, each
//! under a label of its own ([`crate::Keystore::signer_keys`]): no stored byte of a keystore changes, and a key made
//! before this format has its post-quantum partners at once. A verifier needs those public keys through a path an
//! attacker did not control (part 12: "a rule cannot repair a pin"): [`SignerKeys`] is what a root record or a
//! machine's profile pins, and [`verify_verdict`] takes nothing of the post-quantum part from the signature itself.
//!
//! The rules per use are data ([`SIGNATURE_RULES`]): which parts a signature of each use must carry, and which dual
//! record is written for it. What it can NOT reach: no row, no Grant, no clock; it holds no secret beyond the call.

use crate::{PublicKey, Signature, PURPOSE_PUBLIC_KEY};
use core_base::fingerprint::{Id, Purpose};
use leaf_crypto::SuiteId;
pub use leaf_crypto::{
    MlDsa87ProviderId, MlDsa87ProviderStatus, activate_mldsa87_provider, active_mldsa87_provider,
    fastpq_kat_has_run, mldsa87_startup_status, rustcrypto_kat_has_run, select_mldsa87_provider,
    select_mldsa87_provider_with_kat, take_last_mldsa87_sign_provider,
    take_last_mldsa87_verify_provider, with_mldsa87_provider,
};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(test)]
use std::sync::Arc;
use zeroize::ZeroizeOnDrop;

/// The version of the second signature format: the leaf's dual record, classical and post-quantum together.
pub const SIGNATURE_FORMAT_DUAL: u8 = 2;

/// The labels the post-quantum seeds of a signing key are made under, from its kept 32-byte seed.
const LABEL_MLDSA87_SEED: &[u8] = b"core-secret/v2/signing/ml-dsa-87/xi";
const LABEL_SLHDSA_SECRET_SEEDS: &[u8] = b"core-secret/v2/signing/slh-dsa-sha2-256s/sk-seed+sk-prf";
const LABEL_SLHDSA_PUBLIC_SEED: &[u8] = b"core-secret/v2/signing/slh-dsa-sha2-256s/pk-seed";

/// What one part of a signature rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SignaturePart {
    /// Ed25519: an elliptic curve, which a large quantum computer breaks.
    Classical,
    /// SLH-DSA-SHA2-256s: a hash function alone.
    HashBased,
    /// ML-DSA-87: a module lattice.
    Lattice,
}

/// Canonical Setting/wire name for the Ed25519 + SLH-DSA-SHA2-256s dual suite.
pub const DUAL_SUITE_NAME_ED25519_SLHDSA: &str = "ed25519+slh-dsa-sha2-256s";
/// Canonical Setting/wire name for the Ed25519 + ML-DSA-87 dual suite.
pub const DUAL_SUITE_NAME_ED25519_MLDSA87: &str = "ed25519+ml-dsa-87";
/// The seeded default dual suite for group-commit batch receipt roots.
pub const SEED_BATCH_DUAL_SUITE: DualSuite = DualSuite::Ed25519SlhDsa;
/// All dual suites selectable for group-commit batch receipt roots under policy.
pub const BATCH_SELECTABLE_SUITES: [DualSuite; 2] =
    [DualSuite::Ed25519SlhDsa, DualSuite::Ed25519MlDsa87];

/// The two dual records of format 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DualSuite {
    /// Ed25519 + SLH-DSA-SHA2-256s, the leaf's `0x0203`: roots, releases, checkpoints, acts on the policy, marks,
    /// and the seeded default for group-commit batch receipt roots.
    Ed25519SlhDsa,
    /// Ed25519 + ML-DSA-87, the leaf's `0x0205`: direct v1 receipts, and selectable for group-commit batch roots.
    Ed25519MlDsa87,
}

impl DualSuite {
    /// Canonical stable text name of this suite (used in Setting overrides and diagnostics).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ed25519SlhDsa => DUAL_SUITE_NAME_ED25519_SLHDSA,
            Self::Ed25519MlDsa87 => DUAL_SUITE_NAME_ED25519_MLDSA87,
        }
    }

    /// Parses a canonical dual suite name; rejects unknown names without guessing or substituting.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            DUAL_SUITE_NAME_ED25519_SLHDSA => Some(Self::Ed25519SlhDsa),
            DUAL_SUITE_NAME_ED25519_MLDSA87 => Some(Self::Ed25519MlDsa87),
            _ => None,
        }
    }

    /// Whether this dual suite is selectable for group-commit batch receipt roots.
    pub const fn is_batch_selectable(self) -> bool {
        matches!(self, Self::Ed25519SlhDsa | Self::Ed25519MlDsa87)
    }

    /// The leaf's suite of the record.
    pub const fn leaf_suite(self) -> SuiteId {
        match self {
            Self::Ed25519SlhDsa => SuiteId::SIG_DUAL_ED25519_SLHDSA_SHA2_256S_V1,
            Self::Ed25519MlDsa87 => SuiteId::SIG_DUAL_ED25519_MLDSA87_V1,
        }
    }

    /// The parts a record of this suite carries, classical first.
    pub const fn parts(self) -> &'static [SignaturePart] {
        match self {
            Self::Ed25519SlhDsa => &[SignaturePart::Classical, SignaturePart::HashBased],
            Self::Ed25519MlDsa87 => &[SignaturePart::Classical, SignaturePart::Lattice],
        }
    }

    const fn post_quantum_suite(self) -> SuiteId {
        match self {
            Self::Ed25519SlhDsa => SuiteId::SIG_SLHDSA_SHA2_256S_V1,
            Self::Ed25519MlDsa87 => SuiteId::SIG_MLDSA87_V1,
        }
    }

    fn of_leaf(suite: SuiteId) -> Option<Self> {
        [Self::Ed25519SlhDsa, Self::Ed25519MlDsa87].into_iter().find(|dual| dual.leaf_suite() == suite)
    }
}

/// A use of the core's signature that has a rule of its own (part 12's table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SignatureUse {
    /// An act that roots a vault or changes its root.
    Root,
    Release,
    Checkpoint,
    BackupCommitment,
    /// An act on the policy key `vault.crypto_policy`.
    PolicyAct,
    /// Our mark list.
    MarkList,
    /// A receipt of the Gate (direct v1).
    Receipt,
    /// A group-commit batch receipt root (v2): seeded to Ed25519 + SLH-DSA-SHA2-256s, with
    /// Ed25519 + ML-DSA-87 selectable under an authorized policy suite override.
    ReceiptBatch,
    /// Every other signed act: frequent, and under a hash-signed checkpoint once the batching is built.
    FrequentAct,
}

/// The rule of one use, as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignatureRule {
    pub use_of: SignatureUse,
    /// Every part a signature of this use must carry; a verdict meets the rule when it names each one.
    pub needs: &'static [SignaturePart],
    /// The dual record written for this use; `None`: format 1.
    pub written: Option<DualSuite>,
    /// The rule in one plain line.
    pub says: &'static str,
}

const CLASSICAL_AND_HASH: &[SignaturePart] = &[SignaturePart::Classical, SignaturePart::HashBased];

/// The rules per use (part 12; the owner's ruling ENC-SWITCH-SIGNATURES of 3 Dec 2026 for receipts). One row per
/// [`SignatureUse`], in its order.
pub const SIGNATURE_RULES: [SignatureRule; 9] = {
    use SignatureUse::*;
    const HASH: Option<DualSuite> = Some(DualSuite::Ed25519SlhDsa);
    const RARE: &str = "at least 1 classical and at least 1 hash-based part";
    [
        SignatureRule { use_of: Root, needs: CLASSICAL_AND_HASH, written: HASH, says: RARE },
        SignatureRule { use_of: Release, needs: CLASSICAL_AND_HASH, written: HASH, says: RARE },
        SignatureRule { use_of: Checkpoint, needs: CLASSICAL_AND_HASH, written: HASH, says: RARE },
        SignatureRule { use_of: BackupCommitment, needs: CLASSICAL_AND_HASH, written: HASH, says: RARE },
        SignatureRule { use_of: PolicyAct, needs: CLASSICAL_AND_HASH, written: HASH, says: RARE },
        SignatureRule { use_of: MarkList, needs: CLASSICAL_AND_HASH, written: HASH, says: RARE },
        SignatureRule {
            use_of: Receipt,
            needs: &[SignaturePart::Classical, SignaturePart::Lattice],
            written: Some(DualSuite::Ed25519MlDsa87),
            says: "at least 1 classical and at least 1 lattice part (ML-DSA-87)",
        },
        SignatureRule {
            use_of: ReceiptBatch,
            needs: CLASSICAL_AND_HASH,
            written: Some(SEED_BATCH_DUAL_SUITE),
            says: "at least 1 classical and 1 hash-based part (seed Ed25519+SLH-DSA; ML-DSA-87 via policy)",
        },
        SignatureRule {
            use_of: FrequentAct,
            needs: &[SignaturePart::Classical],
            written: None,
            says: "at least 1 classical part; the act lies under a hash-signed checkpoint once the batching is built",
        },
    ]
};

/// The rule of a use.
pub fn rule_of(use_of: SignatureUse) -> &'static SignatureRule {
    SIGNATURE_RULES.iter().find(|rule| rule.use_of == use_of).expect("every use has a row")
}

/// A signer's public keys of every part, as a root record or a machine's profile pins them. The classical key is
/// the signer's one id ([`PublicKey::id`]); each post-quantum key is checked for its exact size when it is used.
/// Every field is written, an absent pin as its own tag, so a positional encoding never moves a pin into another
/// pin's position; a named form without a pin's field reads it as absent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignerKeys {
    pub classical: PublicKey,
    /// SLH-DSA-SHA2-256s, 64 bytes.
    #[serde(default)]
    pub hash_based: Option<Vec<u8>>,
    /// ML-DSA-87, 2,592 bytes.
    #[serde(default)]
    pub lattice: Option<Vec<u8>>,
}

impl fmt::Debug for SignerKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SignerKeys({:?}, hash-based {}, lattice {})", self.classical, self.hash_based.is_some(), self.lattice.is_some())
    }
}

impl SignerKeys {
    /// Whether every post-quantum key it holds reads as a key of its suite, as the leaf reads one: checked before a pin
    /// stands, since a rule cannot repair a pin. An absent key reads.
    pub fn well_formed(&self) -> bool {
        let reads = |dual: DualSuite, key: &Option<Vec<u8>>| key.as_ref().is_none_or(|key| leaf_crypto::VerifyingKey::from_bytes(dual.post_quantum_suite(), key).is_ok());
        reads(DualSuite::Ed25519SlhDsa, &self.hash_based) && reads(DualSuite::Ed25519MlDsa87, &self.lattice)
    }

    /// Only the classical key: a signer pinned before format 2. Every format-2 signature of it is refused.
    pub fn classical_only(classical: PublicKey) -> Self {
        Self { classical, hash_based: None, lattice: None }
    }

    /// Public key bytes pinned for `dual`'s post-quantum part, if present.
    pub fn post_quantum_bytes(&self, dual: DualSuite) -> Option<&[u8]> {
        self.post_quantum(dual)
    }

    /// True when this pin record carries a post-quantum public key for `dual`.
    pub fn has_pin_for(&self, dual: DualSuite) -> bool {
        self.post_quantum(dual).is_some()
    }

    /// True when this pin record carries a syntactically valid post-quantum public key for `dual`.
    pub fn has_valid_pin_for(&self, dual: DualSuite) -> bool {
        self.post_quantum(dual).is_some_and(|key| {
            leaf_crypto::VerifyingKey::from_bytes(dual.post_quantum_suite(), key).is_ok()
        })
    }

    fn post_quantum(&self, dual: DualSuite) -> Option<&[u8]> {
        match dual {
            DualSuite::Ed25519SlhDsa => self.hash_based.as_deref(),
            DualSuite::Ed25519MlDsa87 => self.lattice.as_deref(),
        }
    }
}

/// Why a dual signature could not be produced without silently substituting another suite or format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DualSignUnavailable {
    /// The requested signing key handle is not kept in this keystore.
    KeyNotKept,
    /// A required trusted post-quantum pin for the requested dual suite is missing or invalid.
    MissingPin(DualSuite),
    /// The pinned classical or post-quantum key does not match the kept signing key.
    SignerMismatch,
    /// The host randomness draw failed while signing the hedged post-quantum part.
    DrawFailed,
}

/// Explicit verification outcome when valid evidence for BOTH parts of a specific [`DualSuite`]
/// is required (such as v2 group-commit batch roots). Distinguishes a missing trusted post-quantum
/// pin from a cryptographic or structural refusal, and never substitutes classical-only or another
/// suite as verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DualEvidenceVerdict {
    /// Both the classical part and the required post-quantum part verified against pinned keys.
    Verified(DualSuite),
    /// The classical part verified, but the trusted pin for `DualSuite`'s post-quantum key is
    /// absent. Never reported as verified.
    MissingPin(DualSuite),
    /// Not a valid dual signature of the required suite, purpose, signer, or message (including
    /// format-1 classical-only, wrong suite, malformed pin, or corruption in either part).
    Refused,
}

impl DualEvidenceVerdict {
    /// True only when valid evidence for BOTH parts of the required dual suite verified.
    pub const fn is_verified(&self) -> bool {
        matches!(self, Self::Verified(_))
    }

    /// The verified dual suite, or `None` for missing pin or refusal.
    pub const fn verified_suite(&self) -> Option<DualSuite> {
        match self {
            Self::Verified(suite) => Some(*suite),
            Self::MissingPin(_) | Self::Refused => None,
        }
    }

    /// The dual suite whose post-quantum pin was missing, if unavailable for that reason.
    pub const fn missing_pin(&self) -> Option<DualSuite> {
        match self {
            Self::MissingPin(suite) => Some(*suite),
            Self::Verified(_) | Self::Refused => None,
        }
    }
}

/// What a verification found. Format 1 and format 2 are never reported alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignatureVerdict {
    /// Not this signer's signature over this message for this purpose, or a format or record this build does not read.
    Refused,
    /// Format 1: Ed25519 alone verified. A legacy, classical-only mark: the caller shows it.
    LegacyClassicalOnly,
    /// Format 2: every part of this dual record verified against the signer's pinned keys.
    Dual(DualSuite),
}

impl SignatureVerdict {
    /// The parts that signed: none for a refusal.
    pub const fn parts(&self) -> &'static [SignaturePart] {
        match self {
            Self::Refused => &[],
            Self::LegacyClassicalOnly => &[SignaturePart::Classical],
            Self::Dual(dual) => dual.parts(),
        }
    }

    /// The format that verified: `None` for a refusal.
    pub const fn format(&self) -> Option<u8> {
        match self {
            Self::Refused => None,
            Self::LegacyClassicalOnly => Some(crate::SIGNATURE_FORMAT),
            Self::Dual(_) => Some(SIGNATURE_FORMAT_DUAL),
        }
    }

    /// Whether this is the legacy, classical-only mark of format 1.
    pub const fn is_legacy(&self) -> bool {
        matches!(self, Self::LegacyClassicalOnly)
    }

    /// Whether the parts that signed cover every part the rule needs.
    pub fn meets(&self, rule: &SignatureRule) -> bool {
        !matches!(self, Self::Refused) && rule.needs.iter().all(|part| self.parts().contains(part))
    }
}

/// Checks a signature of any format this build reads against the signer's pinned keys. Pure: no key is held.
/// Format 1 is the ONE verifier of the core ([`crate::verify`]) and is reported legacy; format 2 is the leaf's
/// strict record parser and every part of its dual record, the post-quantum part against the PINNED key alone.
pub fn verify_verdict(keys: &SignerKeys, purpose: Purpose, message: &[u8], signature: &Signature) -> SignatureVerdict {
    match signature.format() {
        crate::SIGNATURE_FORMAT if crate::verify(&keys.classical, purpose, message, signature) => SignatureVerdict::LegacyClassicalOnly,
        SIGNATURE_FORMAT_DUAL => verify_dual(keys, purpose, message, signature.record()).map_or(SignatureVerdict::Refused, SignatureVerdict::Dual),
        _ => SignatureVerdict::Refused,
    }
}

/// Like [`verify_verdict`], deterministically scoping any ML-DSA-87 verification through `provider`
/// without reading or mutating process-global provider state.
pub fn verify_verdict_with_provider(
    provider: MlDsa87ProviderId,
    keys: &SignerKeys,
    purpose: Purpose,
    message: &[u8],
    signature: &Signature,
) -> SignatureVerdict {
    with_mldsa87_provider(provider, || verify_verdict(keys, purpose, message, signature))
}

/// The parts a signature NAMES, read from its format and its record's suite without a key: what a reader shows
/// beside the verdict ([`verify_verdict`] proves them). Empty for a format or a record this build does not read.
pub fn parts_named(signature: &Signature) -> &'static [SignaturePart] {
    match signature.format() {
        crate::SIGNATURE_FORMAT => &[SignaturePart::Classical],
        SIGNATURE_FORMAT_DUAL => leaf_crypto::SignatureRecord::parse(signature.record()).ok().and_then(|record| DualSuite::of_leaf(record.suite())).map_or(&[], DualSuite::parts),
        _ => &[],
    }
}

/// Whether the CLASSICAL part of a format-2 signature verifies under `classical`, which needs no pin: what a log
/// asks of a dual act whose signer's pins it does not hold yet, before it holds the act aside. It proves that part
/// alone and is never a verdict: the act counts only by [`verify_verdict`] against the pins. False for format 1 and
/// for a record this build does not read.
pub fn classical_part_verifies(classical: &PublicKey, purpose: Purpose, message: &[u8], signature: &Signature) -> bool {
    let Some(record) = (signature.format() == SIGNATURE_FORMAT_DUAL).then(|| leaf_crypto::SignatureRecord::parse(signature.record()).ok()).flatten() else { return false };
    let Some(dual) = DualSuite::of_leaf(record.suite()) else { return false };
    let Ok(key) = leaf_crypto::VerifyingKey::from_bytes(SuiteId::SIG_ED25519_V1, classical.as_bytes()) else { return false };
    let signer = classical.id().to_stored();
    let policy = leaf_crypto::VerifyPolicy { suite: dual.leaf_suite(), purpose: crate::RECORD_PURPOSE, signer: &signer, min_epoch: crate::RECORD_EPOCH };
    record.verify_one(&signed_bytes_dual(purpose, message), &policy, &signer, &key).is_ok()
}

/// Whether `signature` is an Ed25519 signature of `key` over exactly `message`, by RFC 8032 read strictly: for bytes
/// that somebody outside signed with a tool of their own. False, and never a panic, for a key that is not 32 bytes or a
/// signature that is not 64, for a key or an `R` of small order, and for a key, an `R` or an `S` that is not in its one
/// canonical encoding. No purpose is mixed in: what the core itself signs is checked by [`verify_verdict`].
pub fn verify_ed25519_raw(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    is_canonical_ed25519_key(key)
        && leaf_crypto::VerifyingKey::from_bytes(SuiteId::SIG_ED25519_V1, key)
            .is_ok_and(|key| key.verify_message(message, signature))
}

/// Whether the 32 bytes encode a `y` below the field's prime, 2^255 - 19. The leaf's reader takes the few above it as
/// well, so one key would have two names.
fn is_canonical_ed25519_key(key: &[u8]) -> bool {
    let Ok([low, middle @ .., high]) = <&[u8; 32]>::try_from(key) else {
        return false;
    };
    high & 0x7f != 0x7f || middle.iter().any(|byte| *byte != 0xff) || *low < 0xed
}

fn verify_dual(keys: &SignerKeys, purpose: Purpose, message: &[u8], record: &[u8]) -> Option<DualSuite> {
    let record = leaf_crypto::SignatureRecord::parse(record).ok()?;
    let dual = DualSuite::of_leaf(record.suite())?;
    let classical = leaf_crypto::VerifyingKey::from_bytes(SuiteId::SIG_ED25519_V1, keys.classical.as_bytes()).ok()?;
    let pinned = keys.post_quantum(dual)?;
    let post_quantum = leaf_crypto::VerifyingKey::from_bytes(dual.post_quantum_suite(), pinned).ok()?;
    let (signer, pq_id) = (keys.classical.id().to_stored(), post_quantum_key_id(dual, pinned).to_stored());
    let policy = leaf_crypto::VerifyPolicy { suite: dual.leaf_suite(), purpose: crate::RECORD_PURPOSE, signer: &signer, min_epoch: crate::RECORD_EPOCH };
    let verifying = [(&signer[..], &classical), (&pq_id[..], &post_quantum)];
    record.verify(&signed_bytes_dual(purpose, message), &policy, &verifying).ok().map(|()| dual)
}

/// Verifies a dual signature requiring valid evidence for BOTH parts of `expected_suite` against
/// trusted `keys`.
///
/// - Rejects format-1 classical-only signatures and records of any other dual suite as `Refused`.
/// - Checks the classical part first: a forged classical signature is always `Refused`, even if a
///   post-quantum pin is absent.
/// - When the classical part is valid under `keys.classical` and the required post-quantum pin is
///   absent, returns [`DualEvidenceVerdict::MissingPin`] (never substituting classical-only or
///   another suite).
/// - When the post-quantum pin is present, verifies BOTH components via strict record verification
///   and returns [`DualEvidenceVerdict::Verified`] only when both pass.
pub fn verify_dual_evidence(
    keys: &SignerKeys,
    expected_suite: DualSuite,
    purpose: Purpose,
    message: &[u8],
    signature: &Signature,
) -> DualEvidenceVerdict {
    if signature.format() != SIGNATURE_FORMAT_DUAL {
        return DualEvidenceVerdict::Refused;
    }
    let Ok(record) = leaf_crypto::SignatureRecord::parse(signature.record()) else {
        return DualEvidenceVerdict::Refused;
    };
    let Some(dual) = DualSuite::of_leaf(record.suite()) else {
        return DualEvidenceVerdict::Refused;
    };
    if dual != expected_suite {
        return DualEvidenceVerdict::Refused;
    }
    let Ok(classical) =
        leaf_crypto::VerifyingKey::from_bytes(SuiteId::SIG_ED25519_V1, keys.classical.as_bytes())
    else {
        return DualEvidenceVerdict::Refused;
    };
    let signer = keys.classical.id().to_stored();
    let policy = leaf_crypto::VerifyPolicy {
        suite: dual.leaf_suite(),
        purpose: crate::RECORD_PURPOSE,
        signer: &signer,
        min_epoch: crate::RECORD_EPOCH,
    };
    let subject = signed_bytes_dual(purpose, message);
    let Some(pinned) = keys.post_quantum(dual) else {
        return match record.verify_one(&subject, &policy, &signer, &classical) {
            Ok(()) => DualEvidenceVerdict::MissingPin(dual),
            Err(_) => DualEvidenceVerdict::Refused,
        };
    };
    let Ok(post_quantum) =
        leaf_crypto::VerifyingKey::from_bytes(dual.post_quantum_suite(), pinned)
    else {
        return DualEvidenceVerdict::Refused;
    };
    let pq_id = post_quantum_key_id(dual, pinned).to_stored();
    let verifying = [(&signer[..], &classical), (&pq_id[..], &post_quantum)];
    match record.verify(&subject, &policy, &verifying) {
        Ok(()) => DualEvidenceVerdict::Verified(dual),
        Err(_) => DualEvidenceVerdict::Refused,
    }
}

/// Like [`verify_dual_evidence`], deterministically scoping any ML-DSA-87 verification through
/// `provider` without reading or mutating process-global provider state.
pub fn verify_dual_evidence_with_provider(
    provider: MlDsa87ProviderId,
    keys: &SignerKeys,
    expected_suite: DualSuite,
    purpose: Purpose,
    message: &[u8],
    signature: &Signature,
) -> DualEvidenceVerdict {
    with_mldsa87_provider(provider, || {
        verify_dual_evidence(keys, expected_suite, purpose, message, signature)
    })
}

/// What format 2 signs: the format version, the purpose and the message, framed by Fingerprint's rule as format 1
/// frames them, so that no signature of one format is read as the other's.
fn signed_bytes_dual(purpose: Purpose, message: &[u8]) -> [u8; 32] {
    *Id::of(purpose, &[&[SIGNATURE_FORMAT_DUAL], message]).as_bytes()
}

/// The key id a post-quantum part is named by inside the record: its suite and its bytes, under the public key's
/// purpose.
fn post_quantum_key_id(dual: DualSuite, public: &[u8]) -> Id {
    Id::of(PURPOSE_PUBLIC_KEY, &[&dual.post_quantum_suite().0.to_be_bytes(), public])
}

/// The post-quantum signing key of `dual`'s part, made from the kept seed under that part's label: the leaf derives
/// the part's seed inside the frames its wipe covers.
fn post_quantum_signing_key(
    seed: &[u8; 32],
    dual: DualSuite,
    mldsa87: Option<MlDsa87ProviderId>,
) -> leaf_crypto::SigningKey {
    match dual {
        DualSuite::Ed25519MlDsa87 => match mldsa87 {
            Some(provider) => leaf_crypto::SigningKey::mldsa87_from_kept_seed_with(
                provider,
                LABEL_MLDSA87_SEED,
                seed,
            ),
            None => leaf_crypto::SigningKey::mldsa87_from_kept_seed(LABEL_MLDSA87_SEED, seed),
        },
        DualSuite::Ed25519SlhDsa => leaf_crypto::SigningKey::slhdsa_sha2_256s_from_kept_seed(
            LABEL_SLHDSA_SECRET_SEEDS, LABEL_SLHDSA_PUBLIC_SEED, seed,
        ),
    }
}

/// Identifies one post-quantum expanded key slot for a kept signing key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PqCacheKey {
    /// Ed25519 + SLH-DSA-SHA2-256s (provider-independent).
    SlhDsa,
    /// Ed25519 + ML-DSA-87 under an explicit effective catalogue provider.
    MlDsa87(MlDsa87ProviderId),
}

impl PqCacheKey {
    /// Resolves the cache slot key for `(dual, mldsa87)`.
    /// For `Ed25519MlDsa87`, resolves `None` to the active provider so thread-local
    /// (`with_mldsa87_provider`) and process-global provider switches cannot hit another
    /// provider's entry; when `Some(provider)` is given, global provider state is never read.
    /// For `Ed25519SlhDsa`, `mldsa87` is ignored and ML-DSA-87 provider state is never touched.
    pub(crate) fn resolve(dual: DualSuite, mldsa87: Option<MlDsa87ProviderId>) -> Self {
        match dual {
            DualSuite::Ed25519SlhDsa => Self::SlhDsa,
            DualSuite::Ed25519MlDsa87 => {
                Self::MlDsa87(mldsa87.unwrap_or_else(active_mldsa87_provider))
            }
        }
    }
}

/// Cached deterministic post-quantum signing key with its precomputed public key bytes and `pq_id`.
///
/// Secret key material lives solely inside `signing_key: leaf_crypto::SigningKey`, whose drop
/// zeroizes all secret bytes (both ML-DSA-87 providers and SLH-DSA-SHA2-256s). Not `Clone` and not
/// `Serialize`: never copied, logged, or persisted to disk.
struct CachedPqKey {
    signing_key: leaf_crypto::SigningKey,
    verifying_key: Vec<u8>,
    pq_id: [u8; 33],
    #[cfg(test)]
    live_counter: Arc<AtomicUsize>,
}

impl ZeroizeOnDrop for CachedPqKey {}

impl fmt::Debug for CachedPqKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CachedPqKey({:?})", self.signing_key)
    }
}

#[cfg(test)]
impl Drop for CachedPqKey {
    fn drop(&mut self) {
        self.live_counter.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Read-only cached signing counters for one kept signing key slot: holds only counts, never secret
/// bytes or expanded key material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CachedSigningStats {
    /// Number of cold post-quantum key derivations performed for this kept key.
    pub pq_derivations: usize,
    /// Number of completed `Ed25519 + SLH-DSA-SHA2-256s` dual signatures produced from this cache.
    pub slhdsa_signs: usize,
    /// Number of completed `Ed25519 + ML-DSA-87` dual signatures produced from this cache.
    pub mldsa87_signs: usize,
}

impl CachedSigningStats {
    /// Total completed dual signatures across all post-quantum suites.
    pub const fn total_dual_signs(self) -> usize {
        self.slhdsa_signs + self.mldsa87_signs
    }

    /// Completed dual signatures for `suite`.
    pub const fn signs_for(self, suite: DualSuite) -> usize {
        match suite {
            DualSuite::Ed25519SlhDsa => self.slhdsa_signs,
            DualSuite::Ed25519MlDsa87 => self.mldsa87_signs,
        }
    }
}

/// Process-only cache of expanded signing keys for ONE kept signing key slot.
///
/// Owned by the keystore's entry for that key, so unloading, replacing, locking, or closing the
/// keystore drops and zeroizes every cached [`leaf_crypto::SigningKey`] alongside its seed.
/// Not `Clone` and not `Serialize`: never persisted to disk and never logged.
pub(crate) struct ExpandedSigningCache {
    signer_id: [u8; 33],
    classical: OnceLock<leaf_crypto::SigningKey>,
    slhdsa: OnceLock<CachedPqKey>,
    mldsa87_rustcrypto: OnceLock<CachedPqKey>,
    mldsa87_fastpq: OnceLock<CachedPqKey>,
    #[cfg(test)]
    live_pq_keys: Arc<AtomicUsize>,
    pq_derivations: AtomicUsize,
    slhdsa_signs: AtomicUsize,
    mldsa87_signs: AtomicUsize,
}

impl ZeroizeOnDrop for ExpandedSigningCache {}

impl fmt::Debug for ExpandedSigningCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ExpandedSigningCache(redacted)")
    }
}

impl ExpandedSigningCache {
    #[cfg(not(test))]
    pub(crate) fn new(public: &PublicKey) -> Self {
        Self {
            signer_id: public.id().to_stored(),
            classical: OnceLock::new(),
            slhdsa: OnceLock::new(),
            mldsa87_rustcrypto: OnceLock::new(),
            mldsa87_fastpq: OnceLock::new(),
            pq_derivations: AtomicUsize::new(0),
            slhdsa_signs: AtomicUsize::new(0),
            mldsa87_signs: AtomicUsize::new(0),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_live_counter(
        public: &PublicKey,
        live_pq_keys: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            signer_id: public.id().to_stored(),
            classical: OnceLock::new(),
            slhdsa: OnceLock::new(),
            mldsa87_rustcrypto: OnceLock::new(),
            mldsa87_fastpq: OnceLock::new(),
            live_pq_keys,
            pq_derivations: AtomicUsize::new(0),
            slhdsa_signs: AtomicUsize::new(0),
            mldsa87_signs: AtomicUsize::new(0),
        }
    }

    fn classical(&self, seed: &[u8; 32]) -> &leaf_crypto::SigningKey {
        self.classical
            .get_or_init(|| leaf_crypto::SigningKey::ed25519_from_seed(seed))
    }

    fn pq_slot(&self, key: PqCacheKey) -> &OnceLock<CachedPqKey> {
        match key {
            PqCacheKey::SlhDsa => &self.slhdsa,
            PqCacheKey::MlDsa87(MlDsa87ProviderId::RustCrypto) => &self.mldsa87_rustcrypto,
            PqCacheKey::MlDsa87(MlDsa87ProviderId::FastPq) => &self.mldsa87_fastpq,
        }
    }

    fn post_quantum(
        &self,
        seed: &[u8; 32],
        dual: DualSuite,
        mldsa87: Option<MlDsa87ProviderId>,
    ) -> &CachedPqKey {
        let key = PqCacheKey::resolve(dual, mldsa87);
        self.pq_slot(key).get_or_init(|| {
            let provider = match key {
                PqCacheKey::SlhDsa => None,
                PqCacheKey::MlDsa87(provider) => Some(provider),
            };
            let signing_key = post_quantum_signing_key(seed, dual, provider);
            let verifying_key = signing_key.verifying_key().to_bytes();
            let pq_id = post_quantum_key_id(dual, &verifying_key).to_stored();
            self.pq_derivations.fetch_add(1, Ordering::SeqCst);
            #[cfg(test)]
            self.live_pq_keys.fetch_add(1, Ordering::SeqCst);
            CachedPqKey {
                signing_key,
                verifying_key,
                pq_id,
                #[cfg(test)]
                live_counter: Arc::clone(&self.live_pq_keys),
            }
        })
    }

    pub(crate) fn verifying_key_for(
        &self,
        seed: &[u8; 32],
        dual: DualSuite,
        mldsa87: Option<MlDsa87ProviderId>,
    ) -> &[u8] {
        self.post_quantum(seed, dual, mldsa87).verifying_key.as_slice()
    }

    fn record_dual_sign(&self, dual: DualSuite) {
        match dual {
            DualSuite::Ed25519SlhDsa => self.slhdsa_signs.fetch_add(1, Ordering::SeqCst),
            DualSuite::Ed25519MlDsa87 => self.mldsa87_signs.fetch_add(1, Ordering::SeqCst),
        };
    }

    pub(crate) fn stats(&self) -> CachedSigningStats {
        CachedSigningStats {
            pq_derivations: self.pq_derivations.load(Ordering::SeqCst),
            slhdsa_signs: self.slhdsa_signs.load(Ordering::SeqCst),
            mldsa87_signs: self.mldsa87_signs.load(Ordering::SeqCst),
        }
    }

    #[cfg(test)]
    pub(crate) fn has_pq_cached(&self, key: PqCacheKey) -> bool {
        self.pq_slot(key).get().is_some()
    }
}

/// The pinned keys of the signing key made from `seed`, whose classical key is `public`,
/// reusing and populating `cache` for both post-quantum parts.
pub(crate) fn signer_keys_cached(
    seed: &[u8; 32],
    public: &PublicKey,
    cache: &ExpandedSigningCache,
    mldsa87: Option<MlDsa87ProviderId>,
) -> SignerKeys {
    let hash_based = cache
        .post_quantum(seed, DualSuite::Ed25519SlhDsa, mldsa87)
        .verifying_key
        .clone();
    let lattice = cache
        .post_quantum(seed, DualSuite::Ed25519MlDsa87, mldsa87)
        .verifying_key
        .clone();
    SignerKeys {
        classical: *public,
        hash_based: Some(hash_based),
        lattice: Some(lattice),
    }
}

/// The pinned keys of the signing key made from `seed` for ONE dual suite alone, reusing and
/// populating only that suite's slot in `cache` (for `Ed25519MlDsa87`, no `SLH-DSA` keypair is
/// computed).
pub(crate) fn signer_keys_for_cached(
    seed: &[u8; 32],
    public: &PublicKey,
    cache: &ExpandedSigningCache,
    dual: DualSuite,
    mldsa87: Option<MlDsa87ProviderId>,
) -> SignerKeys {
    let pq = cache
        .post_quantum(seed, dual, mldsa87)
        .verifying_key
        .clone();
    match dual {
        DualSuite::Ed25519SlhDsa => SignerKeys {
            classical: *public,
            hash_based: Some(pq),
            lattice: None,
        },
        DualSuite::Ed25519MlDsa87 => SignerKeys {
            classical: *public,
            hash_based: None,
            lattice: Some(pq),
        },
    }
}

fn sign_dual_parts(
    dual: DualSuite,
    signer: &[u8; 33],
    classical: &leaf_crypto::SigningKey,
    pq_id: &[u8; 33],
    post_quantum: &leaf_crypto::SigningKey,
    subject: &[u8; 32],
    rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
) -> Option<Signature> {
    let keys = [(&signer[..], classical), (&pq_id[..], post_quantum)];
    let record = leaf_crypto::sign(
        dual.leaf_suite(),
        crate::RECORD_PURPOSE,
        crate::RECORD_EPOCH,
        signer,
        subject,
        &keys,
        rng,
    )
    .ok()?;
    Some(Signature::of_format(
        SIGNATURE_FORMAT_DUAL,
        record.to_bytes(),
    ))
}

/// Signs in format 2 under `dual` reusing `cache` for the classical and expanded post-quantum
/// signing keys and precomputed `pq_id`. Every random byte (each part's hedge) comes fresh from
/// `rng`, the caller's; `None` when it fails.
pub(crate) fn sign_dual_cached(
    seed: &[u8; 32],
    cache: &ExpandedSigningCache,
    dual: DualSuite,
    purpose: Purpose,
    message: &[u8],
    mldsa87: Option<MlDsa87ProviderId>,
    rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
) -> Option<Signature> {
    let classical = cache.classical(seed);
    let post_quantum = cache.post_quantum(seed, dual, mldsa87);
    let subject = signed_bytes_dual(purpose, message);
    let signed = sign_dual_parts(
        dual,
        &cache.signer_id,
        classical,
        &post_quantum.pq_id,
        &post_quantum.signing_key,
        &subject,
        rng,
    )?;
    cache.record_dual_sign(dual);
    Some(signed)
}

/// The pinned keys of the signing key made from `seed`, whose classical key is `public`,
/// optionally overriding the ML-DSA-87 provider without touching global state.
#[cfg(test)]
pub(crate) fn signer_keys_of_with(
    seed: &[u8; 32],
    public: &PublicKey,
    mldsa87: Option<MlDsa87ProviderId>,
) -> SignerKeys {
    let public_of = |dual| {
        post_quantum_signing_key(seed, dual, mldsa87)
            .verifying_key()
            .to_bytes()
    };
    SignerKeys {
        classical: *public,
        hash_based: Some(public_of(DualSuite::Ed25519SlhDsa)),
        lattice: Some(public_of(DualSuite::Ed25519MlDsa87)),
    }
}

/// The pinned keys of the signing key made from `seed`, whose classical key is `public`.
#[cfg(test)]
pub(crate) fn signer_keys_of(seed: &[u8; 32], public: &PublicKey) -> SignerKeys {
    signer_keys_of_with(seed, public, None)
}

/// Signs in format 2 under `dual` with fresh uncached derivation from `seed`, whose classical key
/// is `public`, optionally overriding the ML-DSA-87 provider without touching global state. Every
/// random byte (each part's hedge) comes from `rng`, the caller's; `None` when it fails.
#[cfg(test)]
pub(crate) fn sign_dual_with(
    seed: &[u8; 32],
    public: &PublicKey,
    dual: DualSuite,
    purpose: Purpose,
    message: &[u8],
    mldsa87: Option<MlDsa87ProviderId>,
    rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
) -> Option<Signature> {
    let classical = leaf_crypto::SigningKey::ed25519_from_seed(seed);
    let post_quantum = post_quantum_signing_key(seed, dual, mldsa87);
    let pq_id = post_quantum_key_id(dual, &post_quantum.verifying_key().to_bytes()).to_stored();
    let signer = public.id().to_stored();
    let subject = signed_bytes_dual(purpose, message);
    sign_dual_parts(
        dual,
        &signer,
        &classical,
        &pq_id,
        &post_quantum,
        &subject,
        rng,
    )
}

/// Signs in format 2 under `dual` with the key made from `seed`, whose classical key is `public`.
/// Every random byte (each part's hedge) comes from `rng`, the caller's; `None` when it fails.
#[cfg(test)]
pub(crate) fn sign_dual(
    seed: &[u8; 32],
    public: &PublicKey,
    dual: DualSuite,
    purpose: Purpose,
    message: &[u8],
    rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
) -> Option<Signature> {
    sign_dual_with(seed, public, dual, purpose, message, None, rng)
}

#[cfg(test)]
#[path = "signing/tests.rs"]
mod tests;
