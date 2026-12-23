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

/// The two dual records of format 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DualSuite {
    /// Ed25519 + SLH-DSA-SHA2-256s, the leaf's `0x0203`: roots, releases, checkpoints, acts on the policy, marks.
    Ed25519SlhDsa,
    /// Ed25519 + ML-DSA-87, the leaf's `0x0205`: receipts.
    Ed25519MlDsa87,
}

impl DualSuite {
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
    /// A receipt of the Gate.
    Receipt,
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
pub const SIGNATURE_RULES: [SignatureRule; 8] = {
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

    fn post_quantum(&self, dual: DualSuite) -> Option<&[u8]> {
        match dual {
            DualSuite::Ed25519SlhDsa => self.hash_based.as_deref(),
            DualSuite::Ed25519MlDsa87 => self.lattice.as_deref(),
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

/// The pinned keys of the signing key made from `seed`, whose classical key is `public`,
/// optionally overriding the ML-DSA-87 provider without touching global state.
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

/// Signs in format 2 under `dual` with the key made from `seed`, whose classical key is `public`,
/// optionally overriding the ML-DSA-87 provider without touching global state. Every random byte
/// (each part's hedge) comes from `rng`, the caller's; `None` when it fails.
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
    let keys = [(&signer[..], &classical), (&pq_id[..], &post_quantum)];
    let subject = signed_bytes_dual(purpose, message);
    let record = leaf_crypto::sign(
        dual.leaf_suite(),
        crate::RECORD_PURPOSE,
        crate::RECORD_EPOCH,
        &signer,
        &subject,
        &keys,
        rng,
    )
    .ok()?;
    Some(Signature::of_format(SIGNATURE_FORMAT_DUAL, record.to_bytes()))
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
