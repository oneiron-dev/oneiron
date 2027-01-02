// COPIED FROM crates/oneiron-crypto/src/record/sign.rs @ fc850abbb26
//! Signing and verifying records. The signed message for every component is
//! `LABEL || transcript || subject`, where the transcript is the whole record minus
//! the signature bytes. Ed25519 is RFC 8032 pure Ed25519 verified with
//! `verify_strict`; SLH-DSA is FIPS 205 pure SLH-DSA-SHA2-256s with an empty context
//! and hedged signing (a fresh randomizer per signature); ML-DSA is FIPS 204 pure
//! ML-DSA-87 with an empty context and hedged signing (a fresh 32-byte `rnd` per
//! signature, Algorithm 2), served through either compiled-in catalogue provider
//! (`fastpq` by default, or `ml-dsa` 0.1.2).

use core::fmt;

use ed25519_dalek::Signer as _;
use ml_dsa::MlDsa87;
use rand_core::TryCryptoRng;
use slh_dsa::Sha2_256s;
use zeroize::Zeroizing;

use super::{
    RECORD_KINDS, RecordBody, SigPurpose, SignatureEntry, SignatureRecord, check_roster, roster,
};
use crate::catalogue::mldsa87::{
    FastPqSigningKey, MLDSA87_PUBLIC_KEY_LEN, MlDsa87ProviderId, active_mldsa87_provider,
    fastpq_verify_active, record_mldsa87_sign_provider, record_mldsa87_verify_provider,
    rustcrypto_verify, with_mldsa87_provider,
};
use crate::error::{Error, Result};
use crate::keys::fill;
use crate::stack_wipe::WipeBelowOnDrop;
use crate::suite::{Suite, SuiteId, SuiteKind, name_of};

const LABEL: &[u8] = b"oneiron-crypto/v1/sig";
const SLHDSA_N: usize = 32;
// The wipe sizes come from stack painting (`sign::tests`, x86_64 Linux, rustc 1.96,
// 2026-10-09). One size for every build, the deeper (unoptimized) build's: the size the
// painted-stack test proves is the size a release ships, and no flag changes what this crate
// compiles to.

/// Stack bytes wiped after an Ed25519 signature: the signer reached 62,248 bytes below its
/// caller in a release build and 152,728 in a dev build (this crate at opt-level 0), most
/// of it [`SigningKey::sign_message_inner`]'s own frame; so about 1.7x the deeper.
const ED25519_STACK_WIPE: usize = 256 * 1024;
/// Stack bytes wiped after an SLH-DSA signature: 188,056 bytes in a release build and
/// 464,504 in a dev build, so about 1.4x the deeper.
/// The same wipe follows a key made from seeds, which reached 6,440 and 7,568 bytes.
const SLHDSA_STACK_WIPE: usize = 640 * 1024;

/// Stack bytes wiped after an ML-DSA-87 signature and after a key made from its seed under the
/// first provider (`ml-dsa` 0.1.2): the signer reached 187,064 bytes below its caller in a
/// release build and 239,960 in a dev build, the key generation 263,816 and 296,048 (painted by
/// `sign::tests` on x86_64 Linux, rustc 1.96, 2026-12-04; `rho'` and `K` lay at 209,088 and
/// 248,176), so about 1.7x the deeper of the two. One size for both builds, so the size the
/// painted-stack test proves is the size a release ships.
const MLDSA87_STACK_WIPE: usize = 512 * 1024;

/// Stack bytes wiped in Rust after a second-provider (`fastpq`) ML-DSA-87 key generation or
/// signature: `fastpq_mldsa87_keygen_prepared` reaches 26–31 KiB (`avx2` 25,984 B, `portable`
/// 29,768 B, `zen` 30,584 B) and `fastpq_mldsa87_sign_prepared` reaches 61–72 KiB (`avx2`
/// 61,624 B, `zen` 66,232 B, `portable` 71,800 B), and `fastpq_mldsa.h` requires the caller to
/// clear its stack if signed inputs/`mu` are confidential (`mu` and `tr` sit ~60–65 KiB below the
/// caller). 128 KiB covers all four targets (dev and release) with safe headroom while keeping
/// x86_64 release signing well under 0.2 ms.
const MLDSA87_FASTPQ_STACK_WIPE: usize = 128 * 1024;

/// Opaque ML-DSA-87 signing key backed by either compiled-in catalogue provider. Zeroizes on drop.
pub struct MlDsa87SigningKey(MlDsa87SigningKeyInner);

enum MlDsa87SigningKeyInner {
    RustCrypto(Box<ml_dsa::ExpandedSigningKey<MlDsa87>>),
    FastPq(Box<FastPqSigningKey>),
}

impl MlDsa87SigningKey {
    fn is_fastpq(&self) -> bool {
        matches!(self.0, MlDsa87SigningKeyInner::FastPq(_))
    }

    fn verifying_key(&self) -> MlDsa87VerifyingKey {
        let mut pk = Box::new([0u8; MLDSA87_PUBLIC_KEY_LEN]);
        match &self.0 {
            MlDsa87SigningKeyInner::RustCrypto(key) => {
                pk.copy_from_slice(key.verifying_key().encode().as_slice());
            }
            MlDsa87SigningKeyInner::FastPq(key) => {
                pk.copy_from_slice(key.pk());
            }
        }
        MlDsa87VerifyingKey(pk)
    }
}

/// Opaque ML-DSA-87 verifying key (exact 2,592-byte FIPS 204 public key). Verification dispatches
/// through the active ML-DSA-87 catalogue provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MlDsa87VerifyingKey(Box<[u8; MLDSA87_PUBLIC_KEY_LEN]>);

impl MlDsa87VerifyingKey {
    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != MLDSA87_PUBLIC_KEY_LEN {
            return Err(Error::FieldLength {
                field: "ml-dsa-87 public key",
                len: bytes.len(),
                min: MLDSA87_PUBLIC_KEY_LEN,
                max: MLDSA87_PUBLIC_KEY_LEN,
            });
        }
        let mut out = Box::new([0u8; MLDSA87_PUBLIC_KEY_LEN]);
        out.copy_from_slice(bytes);
        Ok(Self(out))
    }

    fn to_bytes(&self) -> Vec<u8> {
        self.0.to_vec()
    }

    fn verify_message_with(
        &self,
        provider: MlDsa87ProviderId,
        message: &[u8],
        signature: &[u8],
    ) -> bool {
        record_mldsa87_verify_provider(provider);
        match provider {
            MlDsa87ProviderId::FastPq => fastpq_verify_active(&self.0, message, &[], signature),
            MlDsa87ProviderId::RustCrypto => rustcrypto_verify(&self.0, message, &[], signature),
        }
    }

    fn verify_message(&self, message: &[u8], signature: &[u8]) -> bool {
        self.verify_message_with(active_mldsa87_provider(), message, signature)
    }
}

/// A signing key of one signature suite. Zeroizes on drop.
pub enum SigningKey {
    Ed25519(Box<ed25519_dalek::SigningKey>),
    SlhDsaSha2_256s(Box<slh_dsa::SigningKey<Sha2_256s>>),
    /// ML-DSA-87 in its expanded/prepared form, made from a 32-byte seed (FIPS 204 `xi`).
    MlDsa87(MlDsa87SigningKey),
}

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SigningKey({}, redacted)", name_of(self.suite()))
    }
}

impl SigningKey {
    /// A fresh Ed25519 key.
    pub fn generate_ed25519<R: TryCryptoRng + ?Sized>(rng: &mut R) -> Result<Self> {
        let mut seed = Zeroizing::new([0u8; 32]);
        fill(rng, &mut *seed)?;
        Ok(Self::Ed25519(Box::new(
            ed25519_dalek::SigningKey::from_bytes(&seed),
        )))
    }

    /// A fresh SLH-DSA-SHA2-256s key: FIPS 205 slh_keygen, with the three seeds drawn
    /// from `rng` (so an RNG failure stays an error).
    pub fn generate_slhdsa_sha2_256s<R: TryCryptoRng + ?Sized>(rng: &mut R) -> Result<Self> {
        let mut seeds = Zeroizing::new([0u8; 3 * SLHDSA_N]);
        fill(rng, &mut *seeds)?;
        let seed =
            |at: usize| -> &[u8; 32] { seeds[at..at + SLHDSA_N].try_into().expect("32 bytes") };
        Ok(Self::slhdsa_sha2_256s_from_seeds(
            seed(0),
            seed(SLHDSA_N),
            seed(2 * SLHDSA_N),
        ))
    }

    /// A fresh ML-DSA-87 key: FIPS 204 ML-DSA.KeyGen, its 32-byte seed drawn from `rng`
    /// (so an RNG failure stays an error).
    pub fn generate_mldsa87<R: TryCryptoRng + ?Sized>(rng: &mut R) -> Result<Self> {
        let mut seed = Zeroizing::new([0u8; 32]);
        fill(rng, &mut *seed)?;
        Ok(Self::mldsa87_from_seed(&seed))
    }

    /// The ML-DSA-87 key FIPS 204 ML-DSA.KeyGen_internal makes from this 32-byte seed
    /// (`xi`): for a key kept as its seed and remade when it signs, never stored whole.
    /// Uses the active ML-DSA-87 provider and wipes the stack the key generation ran on.
    pub fn mldsa87_from_seed(seed: &[u8; 32]) -> Self {
        Self::mldsa87_from_seed_with(active_mldsa87_provider(), seed)
    }

    /// Makes an ML-DSA-87 key from `seed` using an explicitly selected catalogue provider.
    pub fn mldsa87_from_seed_with(provider: MlDsa87ProviderId, seed: &[u8; 32]) -> Self {
        match provider {
            MlDsa87ProviderId::FastPq => {
                let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<MLDSA87_FASTPQ_STACK_WIPE>);
                Self::mldsa87_from_seed_fastpq_inner(seed)
            }
            MlDsa87ProviderId::RustCrypto => {
                let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<MLDSA87_STACK_WIPE>);
                Self::mldsa87_from_seed_rustcrypto_inner(seed)
            }
        }
    }

    /// Out of line, so its frames sit below [`Self::mldsa87_from_seed_with`]'s and the wipe covers them.
    #[inline(never)]
    fn mldsa87_from_seed_rustcrypto_inner(seed: &[u8; 32]) -> Self {
        let xi = Zeroizing::new(ml_dsa::B32::from(*seed));
        Self::MlDsa87(MlDsa87SigningKey(MlDsa87SigningKeyInner::RustCrypto(
            Box::new(ml_dsa::ExpandedSigningKey::<MlDsa87>::from_seed(&xi)),
        )))
    }

    /// Out of line, keeping its Rust frame tiny so `MLDSA87_FASTPQ_STACK_WIPE` covers all Rust locals
    /// while `fastpq` wipes its own C/assembly stack and registers.
    #[inline(never)]
    fn mldsa87_from_seed_fastpq_inner(seed: &[u8; 32]) -> Self {
        match FastPqSigningKey::from_seed(seed) {
            Ok(key) => Self::MlDsa87(MlDsa87SigningKey(MlDsa87SigningKeyInner::FastPq(Box::new(
                key,
            )))),
            // Reachable only with estimated probability ~2^-320 if a sampler hits its bound.
            // `mldsa87_from_seed_rustcrypto_inner` reaches ~296 KiB of stack, deeper than
            // `MLDSA87_FASTPQ_STACK_WIPE`, so arm the full `MLDSA87_STACK_WIPE` guard here.
            Err(_) => {
                let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<MLDSA87_STACK_WIPE>);
                Self::mldsa87_from_seed_rustcrypto_inner(seed)
            }
        }
    }

    /// The ML-DSA-87 key whose seed `xi` is the first 32 bytes of SHA-512(`label` || `kept`):
    /// for a key remade from one kept seed under a label of its part. The digest is made in
    /// the frames the key generation's wipe covers, on a guard, so neither the kept seed's
    /// block nor the derived seed is left below the caller.
    pub fn mldsa87_from_kept_seed(label: &[u8], kept: &[u8; 32]) -> Self {
        Self::mldsa87_from_kept_seed_with(active_mldsa87_provider(), label, kept)
    }

    /// Like [`Self::mldsa87_from_kept_seed`], selecting an explicit catalogue provider.
    pub fn mldsa87_from_kept_seed_with(
        provider: MlDsa87ProviderId,
        label: &[u8],
        kept: &[u8; 32],
    ) -> Self {
        match provider {
            MlDsa87ProviderId::FastPq => {
                let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<MLDSA87_FASTPQ_STACK_WIPE>);
                Self::mldsa87_from_kept_seed_fastpq_inner(label, kept)
            }
            MlDsa87ProviderId::RustCrypto => {
                let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<MLDSA87_STACK_WIPE>);
                Self::mldsa87_from_kept_seed_rustcrypto_inner(label, kept)
            }
        }
    }

    #[inline(never)]
    fn mldsa87_from_kept_seed_rustcrypto_inner(label: &[u8], kept: &[u8; 32]) -> Self {
        let xi = derived_from_kept(label, kept);
        Self::mldsa87_from_seed_rustcrypto_inner(first_half(&xi))
    }

    #[inline(never)]
    fn mldsa87_from_kept_seed_fastpq_inner(label: &[u8], kept: &[u8; 32]) -> Self {
        let xi = derived_from_kept(label, kept);
        Self::mldsa87_from_seed_fastpq_inner(first_half(&xi))
    }

    /// The SLH-DSA-SHA2-256s key whose `sk_seed` and `sk_prf` are the two halves of
    /// SHA-512(`secret_label` || `kept`) and whose `pk_seed` is the first half of
    /// SHA-512(`public_label` || `kept`), made as [`Self::mldsa87_from_kept_seed`] is.
    pub fn slhdsa_sha2_256s_from_kept_seed(
        secret_label: &[u8],
        public_label: &[u8],
        kept: &[u8; 32],
    ) -> Self {
        let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<SLHDSA_STACK_WIPE>);
        Self::slhdsa_sha2_256s_from_kept_seed_inner(secret_label, public_label, kept)
    }

    #[inline(never)]
    fn slhdsa_sha2_256s_from_kept_seed_inner(
        secret_label: &[u8],
        public_label: &[u8],
        kept: &[u8; 32],
    ) -> Self {
        let (secret, public) = (
            derived_from_kept(secret_label, kept),
            derived_from_kept(public_label, kept),
        );
        let (sk_seed, sk_prf) = (
            first_half(&secret),
            secret[32..].try_into().expect("32 of 64 bytes"),
        );
        Self::slhdsa_sha2_256s_from_seeds_inner(sk_seed, sk_prf, first_half(&public))
    }

    /// The Ed25519 key with this RFC 8032 seed: for a key kept as its seed.
    pub fn ed25519_from_seed(seed: &[u8; 32]) -> Self {
        Self::Ed25519(Box::new(ed25519_dalek::SigningKey::from_bytes(seed)))
    }

    /// The SLH-DSA-SHA2-256s key FIPS 205 slh_keygen_internal makes from these three
    /// seeds: for a key kept as seeds and remade when it signs, never stored whole.
    /// Then wipes the stack the key generation ran on, as after a signature: its WOTS+
    /// chains start from `sk_seed`.
    pub fn slhdsa_sha2_256s_from_seeds(
        sk_seed: &[u8; 32],
        sk_prf: &[u8; 32],
        pk_seed: &[u8; 32],
    ) -> Self {
        let key = Self::slhdsa_sha2_256s_from_seeds_inner(sk_seed, sk_prf, pk_seed);
        zeroize::zeroize_stack::<SLHDSA_STACK_WIPE>();
        key
    }

    /// Out of line, so its frames sit below [`Self::slhdsa_sha2_256s_from_seeds`]'s and the
    /// wipe covers them.
    #[inline(never)]
    fn slhdsa_sha2_256s_from_seeds_inner(
        sk_seed: &[u8; 32],
        sk_prf: &[u8; 32],
        pk_seed: &[u8; 32],
    ) -> Self {
        let key = slh_dsa::SigningKey::<Sha2_256s>::slh_keygen_internal(sk_seed, sk_prf, pk_seed);
        Self::SlhDsaSha2_256s(Box::new(key))
    }

    pub fn suite(&self) -> SuiteId {
        match self {
            Self::Ed25519(_) => SuiteId::SIG_ED25519_V1,
            Self::SlhDsaSha2_256s(_) => SuiteId::SIG_SLHDSA_SHA2_256S_V1,
            Self::MlDsa87(_) => SuiteId::SIG_MLDSA87_V1,
        }
    }

    /// Returns the catalogue provider backing an ML-DSA-87 signing key, or `None` for other suites.
    pub fn mldsa87_provider(&self) -> Option<MlDsa87ProviderId> {
        match self {
            Self::MlDsa87(key) => Some(match key.0 {
                MlDsa87SigningKeyInner::RustCrypto(_) => MlDsa87ProviderId::RustCrypto,
                MlDsa87SigningKeyInner::FastPq(_) => MlDsa87ProviderId::FastPq,
            }),
            _ => None,
        }
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        match self {
            Self::Ed25519(key) => VerifyingKey::Ed25519(key.verifying_key()),
            Self::SlhDsaSha2_256s(key) => {
                let vk: &slh_dsa::VerifyingKey<Sha2_256s> = (**key).as_ref();
                VerifyingKey::SlhDsaSha2_256s(Box::new(vk.clone()))
            }
            Self::MlDsa87(key) => VerifyingKey::MlDsa87(key.verifying_key()),
        }
    }

    /// Signs, then wipes the stack the signer ran on. SLH-DSA-SHA2's PRF_msg is
    /// HMAC-SHA-512 keyed by SK.prf, and `hmac` leaves the padded key block in a plain
    /// stack value; upstream asks callers to erase it (RustCrypto/meta#38). The same wipe
    /// takes whatever else the signers leave there, such as WOTS+/FORS values and the
    /// Ed25519 nonce. The wipe is on a guard ([`WipeBelowOnDrop`]), so it also runs when the
    /// caller's generator unwinds in a draw. Best effort: register copies and spills in this
    /// frame are not reached.
    fn sign_message<R: TryCryptoRng + ?Sized>(
        &self,
        message: &[u8],
        rng: &mut R,
    ) -> Result<Vec<u8>> {
        if let Self::MlDsa87(key) = self
            && key.is_fastpq()
        {
            let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<MLDSA87_FASTPQ_STACK_WIPE>);
            return Self::sign_mldsa87_fastpq_inner(key, message, rng);
        }
        let _wipe = WipeBelowOnDrop(match self {
            Self::Ed25519(_) => zeroize::zeroize_stack::<ED25519_STACK_WIPE>,
            Self::SlhDsaSha2_256s(_) => zeroize::zeroize_stack::<SLHDSA_STACK_WIPE>,
            Self::MlDsa87(_) => zeroize::zeroize_stack::<MLDSA87_STACK_WIPE>,
        });
        self.sign_message_inner(message, rng)
    }

    #[inline(never)]
    fn sign_mldsa87_fastpq_inner<R: TryCryptoRng + ?Sized>(
        key: &MlDsa87SigningKey,
        message: &[u8],
        rng: &mut R,
    ) -> Result<Vec<u8>> {
        let MlDsa87SigningKeyInner::FastPq(fastpq) = &key.0 else {
            return Err(Error::Primitive("ml-dsa sign"));
        };
        record_mldsa87_sign_provider(MlDsa87ProviderId::FastPq);
        let mut rnd = Zeroizing::new([0u8; 32]);
        fill(rng, &mut *rnd)?;
        fastpq.sign_to_vec(message, &[], &rnd)
    }

    /// Out of line, so its frames sit below [`Self::sign_message`]'s and the wipe after it
    /// covers them.
    #[inline(never)]
    fn sign_message_inner<R: TryCryptoRng + ?Sized>(
        &self,
        message: &[u8],
        rng: &mut R,
    ) -> Result<Vec<u8>> {
        match self {
            Self::Ed25519(key) => Ok(key.sign(message).to_bytes().to_vec()),
            Self::SlhDsaSha2_256s(key) => {
                let mut randomizer = [0u8; SLHDSA_N];
                fill(rng, &mut randomizer)?;
                let signature = key
                    .try_sign_with_context(message, &[], Some(&randomizer))
                    .map_err(|_| Error::Primitive("slh-dsa sign"))?;
                Ok(signature.to_vec())
            }
            Self::MlDsa87(key) => match &key.0 {
                MlDsa87SigningKeyInner::RustCrypto(key) => {
                    record_mldsa87_sign_provider(MlDsa87ProviderId::RustCrypto);
                    key.sign_randomized(message, &[], rng)
                        .map(|signature| signature.encode().to_vec())
                        .map_err(|_| Error::Primitive("ml-dsa sign"))
                }
                MlDsa87SigningKeyInner::FastPq(_) => {
                    Self::sign_mldsa87_fastpq_inner(key, message, rng)
                }
            },
        }
    }
}

/// SHA-512(`label` || `kept`), in a buffer wiped on drop.
fn derived_from_kept(label: &[u8], kept: &[u8; 32]) -> Zeroizing<[u8; 64]> {
    use sha2::{Digest, Sha512};
    Zeroizing::new(<[u8; 64]>::from(
        Sha512::new().chain_update(label).chain_update(kept).finalize(),
    ))
}

/// The first 32 of 64 bytes, borrowed in place: no copy is left in the caller's frame.
fn first_half(bytes: &[u8; 64]) -> &[u8; 32] {
    bytes[..32].try_into().expect("32 of 64 bytes")
}

/// A verifying key of one signature suite.
#[derive(Clone, Debug, PartialEq)]
pub enum VerifyingKey {
    Ed25519(ed25519_dalek::VerifyingKey),
    SlhDsaSha2_256s(Box<slh_dsa::VerifyingKey<Sha2_256s>>),
    MlDsa87(MlDsa87VerifyingKey),
}

// Every variant's equality is equality of the key's values.
impl Eq for VerifyingKey {}

impl VerifyingKey {
    pub fn suite(&self) -> SuiteId {
        match self {
            Self::Ed25519(_) => SuiteId::SIG_ED25519_V1,
            Self::SlhDsaSha2_256s(_) => SuiteId::SIG_SLHDSA_SHA2_256S_V1,
            Self::MlDsa87(_) => SuiteId::SIG_MLDSA87_V1,
        }
    }

    /// The key's encoding, as [`VerifyingKey::from_bytes`] reads it.
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Ed25519(key) => key.to_bytes().to_vec(),
            Self::SlhDsaSha2_256s(key) => key.to_bytes().to_vec(),
            Self::MlDsa87(key) => key.to_bytes(),
        }
    }

    /// Parses a public key of `suite` (Ed25519: 32 bytes; SLH-DSA-SHA2-256s: 64;
    /// ML-DSA-87: 2,592). A length one byte over or under is refused before anything
    /// is decoded or allocated for it.
    pub fn from_bytes(suite: SuiteId, bytes: &[u8]) -> Result<Self> {
        match suite {
            SuiteId::SIG_ED25519_V1 => {
                let bytes: [u8; 32] = bytes.try_into().map_err(|_| Error::FieldLength {
                    field: "ed25519 public key",
                    len: bytes.len(),
                    min: 32,
                    max: 32,
                })?;
                ed25519_dalek::VerifyingKey::from_bytes(&bytes)
                    .map(Self::Ed25519)
                    .map_err(|_| Error::Primitive("ed25519 public key"))
            }
            SuiteId::SIG_SLHDSA_SHA2_256S_V1 => {
                slh_dsa::VerifyingKey::<Sha2_256s>::try_from(bytes)
                    .map(|key| Self::SlhDsaSha2_256s(Box::new(key)))
                    .map_err(|_| Error::FieldLength {
                        field: "slh-dsa public key",
                        len: bytes.len(),
                        min: 64,
                        max: 64,
                    })
            }
            SuiteId::SIG_MLDSA87_V1 => MlDsa87VerifyingKey::from_bytes(bytes).map(Self::MlDsa87),
            other => {
                let suite = Suite::allowed(other)?;
                Err(Error::WrongSuiteKind {
                    suite: suite.name,
                    expected: SuiteKind::Signature,
                    actual: suite.kind,
                })
            }
        }
    }

    /// Whether `signature` is this key's over exactly `message`: no label, purpose or epoch is added, so it is for
    /// bytes signed outside this format. A record of ours is checked by [`SignatureRecord::verify`]. Ed25519 is
    /// checked with `verify_strict`: a small-order key or `R` and a non-canonical `S` are false.
    pub fn verify_message(&self, message: &[u8], signature: &[u8]) -> bool {
        match self {
            Self::Ed25519(key) => <[u8; 64]>::try_from(signature).is_ok_and(|sig| {
                key.verify_strict(message, &ed25519_dalek::Signature::from_bytes(&sig))
                    .is_ok()
            }),
            Self::SlhDsaSha2_256s(key) => slh_dsa::Signature::<Sha2_256s>::try_from(signature)
                .is_ok_and(|sig| key.try_verify_with_context(message, &[], &sig).is_ok()),
            Self::MlDsa87(key) => key.verify_message(message, signature),
        }
    }
}

/// What the verifier requires. The record's own suite is never the expectation: a
/// root that must be dual-signed is verified with the dual suite here.
#[derive(Clone, Copy, Debug)]
pub struct VerifyPolicy<'a> {
    /// The exact record suite required (single or dual).
    pub suite: SuiteId,
    pub purpose: SigPurpose,
    pub signer: &'a [u8],
    pub min_epoch: u64,
}

fn message(transcript: &[u8], subject: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(LABEL.len() + transcript.len() + subject.len());
    out.extend_from_slice(LABEL);
    out.extend_from_slice(transcript);
    out.extend_from_slice(subject);
    out
}

/// Signs `subject` under `suite`. `keys` pairs each key with its key id and must
/// hold a key for every suite the record's roster requires.
pub fn sign<R: TryCryptoRng + ?Sized>(
    suite: SuiteId,
    purpose: SigPurpose,
    epoch: u64,
    signer: &[u8],
    subject: &[u8],
    keys: &[(&[u8], &SigningKey)],
    rng: &mut R,
) -> Result<SignatureRecord> {
    let record_suite = Suite::require(suite, RECORD_KINDS, epoch)?;
    let mut chosen = Vec::new();
    let mut entries = Vec::new();
    for &component in roster(record_suite) {
        let spec = Suite::require(component, &[SuiteKind::Signature], epoch)?;
        let (key_id, key) = keys
            .iter()
            .find(|(_, key)| key.suite() == component)
            .ok_or(Error::SigningKeyMissing(spec.name))?;
        chosen.push(*key);
        entries.push(SignatureEntry {
            suite: component,
            key_id: key_id.to_vec(),
            signature: vec![0; spec.signature_len],
        });
    }
    let mut record = SignatureRecord {
        suite,
        purpose,
        epoch,
        signer: signer.to_vec(),
        body: RecordBody::Signatures(entries),
    };
    record.validate()?;
    let message = message(&record.transcript(), subject);
    let RecordBody::Signatures(entries) = &mut record.body else {
        return Err(Error::Primitive("record body"));
    };
    for (entry, key) in entries.iter_mut().zip(chosen) {
        entry.signature = key.sign_message(&message, rng)?;
    }
    record.validate()?;
    Ok(record)
}

impl SignatureRecord {
    /// Verifies the record over `subject` against the verifier's policy. Every
    /// component the policy's suite requires must be present and must verify under a
    /// key from `keys` with the entry's suite and key id. A checkpoint reference never
    /// verifies in v1.
    pub fn verify(
        &self,
        subject: &[u8],
        policy: &VerifyPolicy<'_>,
        keys: &[(&[u8], &VerifyingKey)],
    ) -> Result<()> {
        let entries = self.framed_for(policy)?;
        let message = message(&self.transcript(), subject);
        for entry in entries {
            let name = name_of(entry.suite);
            let (_, key) = keys
                .iter()
                .find(|(key_id, key)| {
                    *key_id == entry.key_id.as_slice() && key.suite() == entry.suite
                })
                .ok_or(Error::VerifyingKeyMissing(name))?;
            if !key.verify_message(&message, &entry.signature) {
                return Err(Error::SignatureInvalid(name));
            }
        }
        Ok(())
    }

    /// Like [`Self::verify`], deterministically dispatching any ML-DSA-87 component through
    /// `provider` without reading or mutating process-global provider state.
    pub fn verify_with_mldsa87_provider(
        &self,
        provider: MlDsa87ProviderId,
        subject: &[u8],
        policy: &VerifyPolicy<'_>,
        keys: &[(&[u8], &VerifyingKey)],
    ) -> Result<()> {
        with_mldsa87_provider(provider, || self.verify(subject, policy, keys))
    }

    /// Verifies the ONE component of the record that `key` signs (its suite and key id) over `subject`, after the
    /// same checks of suite, purpose, signer, epoch and roster as [`Self::verify`]. It proves that part alone, never
    /// the record: a caller that holds one key of a dual signer uses it to refuse what that key did not sign.
    pub fn verify_one(
        &self,
        subject: &[u8],
        policy: &VerifyPolicy<'_>,
        key_id: &[u8],
        key: &VerifyingKey,
    ) -> Result<()> {
        let entries = self.framed_for(policy)?;
        let name = name_of(key.suite());
        let entry = entries
            .iter()
            .find(|entry| entry.key_id.as_slice() == key_id && entry.suite == key.suite())
            .ok_or(Error::VerifyingKeyMissing(name))?;
        match key.verify_message(&message(&self.transcript(), subject), &entry.signature) {
            true => Ok(()),
            false => Err(Error::SignatureInvalid(name)),
        }
    }

    /// Like [`Self::verify_one`], deterministically dispatching an ML-DSA-87 component through
    /// `provider` without reading or mutating process-global provider state.
    pub fn verify_one_with_mldsa87_provider(
        &self,
        provider: MlDsa87ProviderId,
        subject: &[u8],
        policy: &VerifyPolicy<'_>,
        key_id: &[u8],
        key: &VerifyingKey,
    ) -> Result<()> {
        with_mldsa87_provider(provider, || self.verify_one(subject, policy, key_id, key))
    }

    /// The checks every verification makes before a signature is read: the policy's suite, purpose, signer and
    /// epoch, a suite of signatures, and its roster. Gives the record's entries.
    fn framed_for(&self, policy: &VerifyPolicy<'_>) -> Result<&[SignatureEntry]> {
        if self.suite != policy.suite {
            return Err(Error::SuiteNotAccepted(name_of(self.suite)));
        }
        if self.purpose != policy.purpose {
            return Err(Error::SigPurposeMismatch {
                expected: policy.purpose,
                found: self.purpose,
            });
        }
        if self.signer != policy.signer {
            return Err(Error::SignerMismatch);
        }
        if self.epoch < policy.min_epoch {
            return Err(Error::EpochBelowPolicyMinimum {
                epoch: self.epoch,
                min: policy.min_epoch,
            });
        }
        let suite = Suite::require(self.suite, RECORD_KINDS, self.epoch)?;
        let RecordBody::Signatures(entries) = &self.body else {
            return Err(Error::CheckpointRefUnverified);
        };
        check_roster(suite, entries)?;
        Ok(entries)
    }
}

#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
mod tests;
#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
mod tests_doors;
