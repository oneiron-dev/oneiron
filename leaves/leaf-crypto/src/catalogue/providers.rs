//! The rows of the catalogue and their providers. One provider per algorithm; a new
//! algorithm is one provider and one row here, never a new path through the callers.

use ml_kem::array::Array;
use ml_kem::{Decapsulate, DecapsulationKey1024, EncapsulationKey1024, KeyExport, ml_kem_1024};
use sha3::{Digest, Sha3_256};
use zeroize::{Zeroize, Zeroizing};

use super::known_answers::{self, KnownAnswer};
use super::{
    Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, Family, PartEncapsulation,
    PartKeyPair, PartKind, PartProvider, PartSizes,
};
use crate::error::{Error, Result};

const fn facts(
    id: AlgorithmId,
    name: &'static str,
    kind: PartKind,
    family: Family,
    sizes: PartSizes,
) -> AlgorithmFacts {
    AlgorithmFacts {
        id,
        name,
        kind,
        family,
        sizes,
        combiner_key: CombinerKey::Whole,
    }
}

const fn sizes(
    public_key: usize,
    secret_key: usize,
    encapsulation: usize,
    shared_secret: usize,
) -> PartSizes {
    PartSizes {
        public_key,
        secret_key,
        encapsulation,
        shared_secret,
    }
}

/// RFC 7748: a 32-byte scalar, a 32-byte u-coordinate, a 32-byte result.
pub(crate) const X25519_SIZES: PartSizes = sizes(32, 32, 32, 32);
/// FIPS 203, ML-KEM-1024. The private key is kept as the seed `d || z`.
pub(crate) const ML_KEM_1024_SIZES: PartSizes = sizes(1568, 64, 1568, 32);
const FRODO: frodo_kem::Algorithm = frodo_kem::Algorithm::FrodoKem1344Aes;
/// The provider crate's own parameters of FrodoKEM-1344-AES.
const FRODO_KEM_1344_AES_SIZES: PartSizes = {
    let p = FRODO.params();
    sizes(
        p.encryption_key_length,
        p.decryption_key_length,
        p.ciphertext_length,
        p.shared_secret_length,
    )
};
/// The provider crate's own sizes of HQC-5 (its `hqc256`).
const HQC_5_SIZES: PartSizes = sizes(
    hqc_kem::hqc256::PUBLIC_KEY_SIZE,
    hqc_kem::hqc256::SECRET_KEY_SIZE,
    hqc_kem::hqc256::CIPHERTEXT_SIZE,
    hqc_kem::hqc256::SHARED_SECRET_SIZE,
);

/// The facts of every row, in rising order of id.
pub(crate) const FACTS: [AlgorithmFacts; 4] = [
    facts(
        AlgorithmId::X25519,
        "x25519",
        PartKind::Classical,
        Family::EllipticCurve,
        X25519_SIZES,
    ),
    facts(
        AlgorithmId::ML_KEM_1024,
        "ml-kem-1024",
        PartKind::PostQuantum,
        Family::ModuleLattice,
        ML_KEM_1024_SIZES,
    ),
    facts(
        AlgorithmId::FRODO_KEM_1344_AES,
        "frodokem-1344-aes",
        PartKind::PostQuantum,
        Family::PlainLattice,
        FRODO_KEM_1344_AES_SIZES,
    ),
    facts(
        AlgorithmId::HQC_5,
        "hqc-5",
        PartKind::PostQuantum,
        Family::QuasiCyclicCode,
        HQC_5_SIZES,
    ),
];

const fn row(facts: AlgorithmFacts, provider: &'static dyn PartProvider) -> Algorithm<'static> {
    Algorithm { facts, provider }
}

/// Every row: the facts above, each with its provider behind its stack wipe.
pub(super) static ROWS: [Algorithm<'static>; 4] = [
    row(FACTS[0], &Wiped::<_, X25519_WIPE>(X25519)),
    row(FACTS[1], &Wiped::<_, ML_KEM_1024_WIPE>(MlKem1024)),
    row(
        FACTS[2],
        &Wiped::<_, FRODO_KEM_1344_AES_WIPE>(FrodoKem1344Aes),
    ),
    row(FACTS[3], &Wiped::<_, HQC_5_WIPE>(Hqc5)),
];

/// Stack bytes wiped after each step of a provider, one constant per provider and
/// build, as `keys` sizes the wipe of its seed expansion. Stack painting
/// (`catalogue::tests`, x86_64 Linux, rustc 1.96, 2026-12-01, the outside crates
/// optimised): the deepest of the three steps reached, below its caller, in a
/// release build and in a dev build (this crate at opt-level 0): X25519 2,504 and
/// 4,000 bytes; ML-KEM-1024 53,152 and 154,584; FrodoKEM-1344-AES 3,736 and 12,856;
/// HQC-5 183,808 and 346,312. Each constant is about twice its figure.
const fn wipe(release: usize, dev: usize) -> usize {
    if cfg!(debug_assertions) { dev } else { release }
}
const X25519_WIPE: usize = wipe(8 * 1024, 16 * 1024);
const ML_KEM_1024_WIPE: usize = wipe(96 * 1024, 256 * 1024);
const FRODO_KEM_1344_AES_WIPE: usize = wipe(16 * 1024, 32 * 1024);
const HQC_5_WIPE: usize = wipe(384 * 1024, 640 * 1024);

/// Each row's bare provider and its wipe, for the test that measures them.
#[cfg(test)]
pub(super) static BARE: [(&dyn PartProvider, usize); 4] = [
    (&X25519, X25519_WIPE),
    (&MlKem1024, ML_KEM_1024_WIPE),
    (&FrodoKem1344Aes, FRODO_KEM_1344_AES_WIPE),
    (&Hqc5, HQC_5_WIPE),
];

/// A provider behind its stack wipe: after each step that handles a secret, the `N`
/// bytes of stack below the step's caller are wiped, so the copies a step leaves of
/// a private key, of drawn randomness and of the part's secret do not outlive it.
/// The steps of the provider inside are out of line (`#[inline(never)]`), so their
/// frames lie below this one.
struct Wiped<P, const N: usize>(P);

impl<P: PartProvider, const N: usize> PartProvider for Wiped<P, N> {
    fn sizes(&self) -> PartSizes {
        self.0.sizes()
    }

    fn generate_key(&self, draw: &mut Draw<'_>) -> Result<PartKeyPair> {
        let keys = self.0.generate_key(draw);
        zeroize::zeroize_stack::<N>();
        keys
    }

    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let sealed = self.0.encapsulate(public_key, draw);
        zeroize::zeroize_stack::<N>();
        sealed
    }

    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let shared_secret = self.0.decapsulate(secret_key, encapsulation);
        zeroize::zeroize_stack::<N>();
        shared_secret
    }

    fn self_test(&self) -> Result<()> {
        self.0.self_test()
    }
}

/// Draws `N` bytes into guarded storage.
fn drawn<const N: usize>(draw: &mut Draw<'_>) -> Result<Zeroizing<[u8; N]>> {
    let mut bytes = Zeroizing::new([0u8; N]);
    draw(&mut *bytes)?;
    Ok(bytes)
}

fn guarded(bytes: &[u8]) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(bytes.to_vec())
}

/// The lengths were checked by [`Algorithm`]; a provider called past it refuses.
fn exact<const N: usize>(bytes: &[u8], refusal: Error) -> Result<[u8; N]> {
    bytes.try_into().map_err(|_| refusal)
}

struct X25519;

impl PartProvider for X25519 {
    fn sizes(&self) -> PartSizes {
        X25519_SIZES
    }

    #[inline(never)]
    fn generate_key(&self, draw: &mut Draw<'_>) -> Result<PartKeyPair> {
        let secret = x25519_dalek::StaticSecret::from(*drawn::<32>(draw)?);
        Ok(PartKeyPair {
            public_key: x25519_dalek::PublicKey::from(&secret).as_bytes().to_vec(),
            secret_key: guarded(secret.as_bytes()),
        })
    }

    /// Refuses a recipient key that yields a non-contributory result.
    #[inline(never)]
    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let recipient =
            x25519_dalek::PublicKey::from(exact::<32>(public_key, Error::KemKeyRejected)?);
        let ephemeral = x25519_dalek::StaticSecret::from(*drawn::<32>(draw)?);
        let shared = ephemeral.diffie_hellman(&recipient);
        if !shared.was_contributory() {
            return Err(Error::KemKeyRejected);
        }
        Ok(PartEncapsulation {
            encapsulation: x25519_dalek::PublicKey::from(&ephemeral)
                .as_bytes()
                .to_vec(),
            shared_secret: guarded(shared.as_bytes()),
        })
    }

    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let secret = Zeroizing::new(exact::<32>(secret_key, Error::OpenFailed)?);
        let ephemeral =
            x25519_dalek::PublicKey::from(exact::<32>(encapsulation, Error::OpenFailed)?);
        let shared = x25519_dalek::StaticSecret::from(*secret).diffie_hellman(&ephemeral);
        if !shared.was_contributory() {
            return Err(Error::OpenFailed);
        }
        Ok(guarded(shared.as_bytes()))
    }

    fn self_test(&self) -> Result<()> {
        known_answers::check(self, &known_answers::X25519)
    }
}

struct MlKem1024;

impl MlKem1024 {
    fn secret(seed: &[u8]) -> Result<DecapsulationKey1024> {
        let seed = Zeroizing::new(exact::<64>(seed, Error::OpenFailed)?);
        Ok(DecapsulationKey1024::from_seed(Array::from(*seed)))
    }
}

impl PartProvider for MlKem1024 {
    fn sizes(&self) -> PartSizes {
        ML_KEM_1024_SIZES
    }

    #[inline(never)]
    fn generate_key(&self, draw: &mut Draw<'_>) -> Result<PartKeyPair> {
        let seed = drawn::<64>(draw)?;
        let secret = Self::secret(&*seed)?;
        Ok(PartKeyPair {
            public_key: secret.encapsulation_key().to_bytes().to_vec(),
            secret_key: guarded(&*seed),
        })
    }

    /// Runs the FIPS 203 encapsulation-key check. `m` is drawn here, as the provider
    /// crate's own randomized call does, so a failed draw stays an error.
    #[inline(never)]
    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let key = Array::try_from(public_key).map_err(|_| Error::KemKeyRejected)?;
        let key = EncapsulationKey1024::new(&key).map_err(|_| Error::KemKeyRejected)?;
        let m = drawn::<32>(draw)?;
        let (encapsulation, mut shared) = key.encapsulate_deterministic(&Array::from(*m));
        let shared_secret = guarded(shared.as_slice());
        shared.as_mut_slice().zeroize();
        Ok(PartEncapsulation {
            encapsulation: encapsulation.to_vec(),
            shared_secret,
        })
    }

    /// Rejects implicitly: a tampered encapsulation gives a secret that opens nothing.
    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let encapsulation =
            ml_kem_1024::Ciphertext::try_from(encapsulation).map_err(|_| Error::OpenFailed)?;
        let mut shared = Self::secret(secret_key)?.decapsulate(&encapsulation);
        let shared_secret = guarded(shared.as_slice());
        shared.as_mut_slice().zeroize();
        Ok(shared_secret)
    }

    fn self_test(&self) -> Result<()> {
        known_answers::check(self, &known_answers::ML_KEM_1024)
    }
}

/// A CSPRNG over a [`Draw`] for a provider crate that takes one that cannot fail. A
/// failed draw is recorded and the buffer zero-filled; the caller looks at `failed`
/// and throws the result away, so a failed draw is an error, never a weaker key.
struct DrawRng<'a, 'b> {
    draw: &'a mut Draw<'b>,
    failed: bool,
}

impl rand_core::TryRng for DrawRng<'_, '_> {
    type Error = core::convert::Infallible;

    fn try_next_u32(&mut self) -> core::result::Result<u32, Self::Error> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> core::result::Result<u64, Self::Error> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> core::result::Result<(), Self::Error> {
        if (self.draw)(dst).is_err() {
            self.failed = true;
            dst.fill(0);
        }
        Ok(())
    }
}

impl rand_core::TryCryptoRng for DrawRng<'_, '_> {}

struct FrodoKem1344Aes;

impl PartProvider for FrodoKem1344Aes {
    fn sizes(&self) -> PartSizes {
        FRODO_KEM_1344_AES_SIZES
    }

    #[inline(never)]
    fn generate_key(&self, draw: &mut Draw<'_>) -> Result<PartKeyPair> {
        let mut rng = DrawRng {
            draw,
            failed: false,
        };
        let (public, secret) = FRODO.generate_keypair(&mut rng);
        if rng.failed {
            return Err(Error::Rng);
        }
        Ok(PartKeyPair {
            public_key: public.value().to_vec(),
            secret_key: guarded(secret.value()),
        })
    }

    /// The provider crate's plain encapsulation takes the message and the salt from
    /// its caller: both are drawn here.
    #[inline(never)]
    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let key = FRODO
            .encryption_key_from_bytes(public_key)
            .map_err(|_| Error::KemKeyRejected)?;
        let params = FRODO.params();
        let mut randomness = Zeroizing::new(vec![0u8; params.message_length + params.salt_length]);
        draw(&mut randomness)?;
        let (message, salt) = randomness.split_at(params.message_length);
        let (encapsulation, shared) = FRODO
            .encapsulate(&key, message, salt)
            .map_err(|_| Error::Primitive("frodokem encapsulation"))?;
        Ok(PartEncapsulation {
            encapsulation: encapsulation.value().to_vec(),
            shared_secret: guarded(shared.value()),
        })
    }

    /// Rejects implicitly: a tampered encapsulation gives a secret that opens nothing.
    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let key = FRODO
            .decryption_key_from_bytes(secret_key)
            .map_err(|_| Error::OpenFailed)?;
        let encapsulation = FRODO
            .ciphertext_from_bytes(encapsulation)
            .map_err(|_| Error::OpenFailed)?;
        let (shared, mut message) = FRODO
            .decapsulate(&key, &encapsulation)
            .map_err(|_| Error::OpenFailed)?;
        message.zeroize();
        Ok(guarded(shared.value()))
    }

    fn self_test(&self) -> Result<()> {
        known_answers::check(self, &known_answers::FRODO_KEM_1344_AES)
    }
}

struct Hqc5;

impl PartProvider for Hqc5 {
    fn sizes(&self) -> PartSizes {
        HQC_5_SIZES
    }

    /// Draws the 32-byte seed the provider crate's own randomized call draws.
    #[inline(never)]
    fn generate_key(&self, draw: &mut Draw<'_>) -> Result<PartKeyPair> {
        let seed = drawn::<32>(draw)?;
        let (public, secret) = hqc_kem::Hqc256::generate_key_deterministic(&seed);
        Ok(PartKeyPair {
            public_key: public.as_ref().to_vec(),
            secret_key: guarded(secret.as_ref()),
        })
    }

    /// Draws the message, then the salt, as the provider crate's own randomized call
    /// does.
    #[inline(never)]
    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let key = hqc_kem::hqc256::EncapsulationKey::try_from(public_key)
            .map_err(|_| Error::KemKeyRejected)?;
        let message = drawn::<{ hqc_kem::hqc256::MESSAGE_SIZE }>(draw)?;
        let salt = drawn::<{ hqc_kem::hqc256::SALT_SIZE }>(draw)?;
        let (encapsulation, shared) = key
            .encapsulate_deterministic(&*message, &salt)
            .map_err(|_| Error::Primitive("hqc encapsulation"))?;
        Ok(PartEncapsulation {
            encapsulation: encapsulation.as_ref().to_vec(),
            shared_secret: guarded(shared.as_ref()),
        })
    }

    /// Rejects implicitly: a tampered encapsulation gives a secret that opens nothing.
    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let key = hqc_kem::hqc256::DecapsulationKey::try_from(secret_key)
            .map_err(|_| Error::OpenFailed)?;
        let encapsulation =
            hqc_kem::hqc256::Ciphertext::try_from(encapsulation).map_err(|_| Error::OpenFailed)?;
        Ok(guarded(key.decapsulate(&encapsulation).as_ref()))
    }

    fn self_test(&self) -> Result<()> {
        known_answers::check(self, &known_answers::HQC_5)
    }
}

/// SHA3-256 of `bytes`.
pub(super) fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha3_256::digest(bytes).into()
}

/// Runs one provider against its known answer: the key made from the fixed draw, the
/// encapsulation and the secret made from the fixed draw, and the same secret back
/// from the private key.
pub(super) fn check_known_answer(provider: &dyn PartProvider, known: &KnownAnswer) -> Result<()> {
    const REFUSAL: Error = Error::Primitive("known answer");
    let keys = provider.generate_key(&mut known_answers::replay(known.key_draw))?;
    let sealed = provider.encapsulate(
        &keys.public_key,
        &mut known_answers::replay(known.encapsulation_draw),
    )?;
    let opened = provider.decapsulate(&keys.secret_key, &sealed.encapsulation)?;
    let sizes = provider.sizes();
    let holds = digest(&keys.public_key) == known.public_key_sha3_256
        && digest(&sealed.encapsulation) == known.encapsulation_sha3_256
        && sealed.shared_secret[..] == known.shared_secret
        && opened[..] == known.shared_secret
        && keys.public_key.len() == sizes.public_key
        && keys.secret_key.len() == sizes.secret_key
        && sealed.encapsulation.len() == sizes.encapsulation
        && opened.len() == sizes.shared_secret;
    if holds { Ok(()) } else { Err(REFUSAL) }
}
