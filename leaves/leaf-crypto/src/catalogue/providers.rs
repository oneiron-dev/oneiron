//! The rows of the catalogue and their providers. One provider per algorithm; a new
//! algorithm is one provider and one row here, never a new path through the callers.

use ml_kem::array::Array;
use ml_kem::{Decapsulate, DecapsulationKey1024, EncapsulationKey1024, KeyExport, ml_kem_1024};
use zeroize::{Zeroize, Zeroizing};

use crate::keys::PartSecret;

use super::known_answers;
use super::{
    Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, Family, PartEncapsulation,
    PartKeyPair, PartKind, PartProvider, PartSizes,
};
use crate::error::{Error, Result};

const fn row<const WIPE: usize>(
    id: AlgorithmId,
    name: &'static str,
    kind: PartKind,
    family: Family,
    sizes: PartSizes,
    provider: &'static dyn PartProvider,
) -> Algorithm<'static> {
    Algorithm {
        facts: AlgorithmFacts {
            id,
            name,
            kind,
            family,
            sizes,
            combiner_key: CombinerKey::Whole,
        },
        provider,
        wipe: StackWipe {
            bytes: WIPE,
            run: zeroize::zeroize_stack::<WIPE>,
        },
        #[cfg(test)]
        stand_in: false,
    }
}

/// The stack wipe after each step of a row's provider: how many bytes below the
/// step's caller, and the function that wipes them. After each step that handles a
/// secret, [`Algorithm`] runs it, so the copies a step leaves of a private key, of
/// drawn randomness and of the part's secret do not outlive the step. The steps of a
/// provider are out of line (`#[inline(never)]`), so their frames lie below the
/// caller's. A part that is no row has none.
#[derive(Clone, Copy)]
pub(super) struct StackWipe {
    /// Read by the wipe's measurement (`catalogue::tests`) alone.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) bytes: usize,
    pub(super) run: fn(),
}

impl StackWipe {
    pub(super) const NONE: Self = Self {
        bytes: 0,
        run: || {},
    };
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
const FRODO: frodo_kem_own::Algorithm = frodo_kem_own::Algorithm::FrodoKem1344Aes;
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

/// Every row, in rising order of id, each with its provider and its stack wipe: the
/// one table of the algorithms' code, for execution and for the wipe's measurement.
pub(crate) static ROWS: [Algorithm<'static>; 4] = [
    row::<X25519_WIPE>(
        AlgorithmId::X25519,
        "x25519",
        PartKind::Classical,
        Family::EllipticCurve,
        X25519_SIZES,
        &X25519,
    ),
    row::<ML_KEM_1024_WIPE>(
        AlgorithmId::ML_KEM_1024,
        "ml-kem-1024",
        PartKind::PostQuantum,
        Family::ModuleLattice,
        ML_KEM_1024_SIZES,
        &MlKem1024,
    ),
    row::<FRODO_KEM_1344_AES_WIPE>(
        AlgorithmId::FRODO_KEM_1344_AES,
        "frodokem-1344-aes",
        PartKind::PostQuantum,
        Family::PlainLattice,
        FRODO_KEM_1344_AES_SIZES,
        &FrodoKem1344Aes,
    ),
    row::<HQC_5_WIPE>(
        AlgorithmId::HQC_5,
        "hqc-5",
        PartKind::PostQuantum,
        Family::QuasiCyclicCode,
        HQC_5_SIZES,
        &Hqc5,
    ),
];

/// Stack bytes wiped after each step of a provider, one constant per provider for every
/// build (the dev build's, the deeper), as `keys` sizes the wipe of its seed expansion. Stack painting
/// (`catalogue::tests`, x86_64 Linux, rustc 1.96, 2026-12-01, the outside crates
/// optimised): the deepest of the three steps reached, below its caller, in a
/// release build and in a dev build (this crate at opt-level 0): X25519 2,504 and
/// 4,000 bytes; ML-KEM-1024 53,152 and 154,584; FrodoKEM-1344-AES 3,736 and 12,856;
/// HQC-5 183,808 and 346,312. Each constant is about twice its dev figure.
const X25519_WIPE: usize = 16 * 1024;
pub(crate) const ML_KEM_1024_WIPE: usize = 256 * 1024;
const FRODO_KEM_1344_AES_WIPE: usize = 32 * 1024;
const HQC_5_WIPE: usize = 640 * 1024;

/// Draws `N` bytes into guarded storage.
fn drawn<const N: usize>(draw: &mut Draw<'_>) -> Result<Zeroizing<[u8; N]>> {
    let mut bytes = Zeroizing::new([0u8; N]);
    draw(&mut *bytes)?;
    Ok(bytes)
}

/// The lengths were checked by [`Algorithm`]; a provider called past it refuses.
fn exact<const N: usize>(bytes: &[u8], refusal: Error) -> Result<[u8; N]> {
    bytes.try_into().map_err(|_| refusal)
}

/// The X25519 exchange and its check, the one place both run: `None` for a result
/// that a point of small order gives (non-contributory, RFC 7748 section 6.1).
pub(crate) fn x25519_exchange(
    secret: &x25519_dalek::StaticSecret,
    public: &x25519_dalek::PublicKey,
) -> Option<x25519_dalek::SharedSecret> {
    let shared = secret.diffie_hellman(public);
    shared.was_contributory().then_some(shared)
}

/// ML-KEM-1024 encapsulation with a drawn `m` (FIPS 203, ML-KEM.Encaps), the one
/// place it runs: the encapsulation and the secret in guarded storage.
pub(crate) fn ml_kem_encapsulate(
    key: &EncapsulationKey1024,
    m: &[u8; 32],
) -> (ml_kem_1024::Ciphertext, Zeroizing<[u8; 32]>) {
    let (encapsulation, mut shared) = key.encapsulate_deterministic(&Array::from(*m));
    let secret = guarded(shared.as_slice());
    shared.as_mut_slice().zeroize();
    (encapsulation, secret)
}

/// ML-KEM-1024 decapsulation, the one place it runs. It rejects implicitly: a
/// tampered encapsulation gives a secret that opens nothing.
pub(crate) fn ml_kem_decapsulate(
    key: &DecapsulationKey1024,
    encapsulation: &[u8],
) -> Result<Zeroizing<[u8; 32]>> {
    let encapsulation =
        ml_kem_1024::Ciphertext::try_from(encapsulation).map_err(|_| Error::OpenFailed)?;
    let mut shared = key.decapsulate(&encapsulation);
    let secret = guarded(shared.as_slice());
    shared.as_mut_slice().zeroize();
    Ok(secret)
}

fn guarded(secret: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(secret);
    out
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
            secret_key: PartSecret::from_slice(secret.as_bytes()),
        })
    }

    /// Refuses a recipient key that yields a non-contributory result.
    #[inline(never)]
    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let recipient =
            x25519_dalek::PublicKey::from(exact::<32>(public_key, Error::KemKeyRejected)?);
        let ephemeral = x25519_dalek::StaticSecret::from(*drawn::<32>(draw)?);
        let shared = x25519_exchange(&ephemeral, &recipient).ok_or(Error::KemKeyRejected)?;
        Ok(PartEncapsulation {
            encapsulation: x25519_dalek::PublicKey::from(&ephemeral)
                .as_bytes()
                .to_vec(),
            shared_secret: PartSecret::from_slice(shared.as_bytes()),
        })
    }

    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<PartSecret> {
        let secret = Zeroizing::new(exact::<32>(secret_key, Error::OpenFailed)?);
        let ephemeral =
            x25519_dalek::PublicKey::from(exact::<32>(encapsulation, Error::OpenFailed)?);
        let shared = x25519_exchange(&x25519_dalek::StaticSecret::from(*secret), &ephemeral)
            .ok_or(Error::OpenFailed)?;
        Ok(PartSecret::from_slice(shared.as_bytes()))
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
            secret_key: PartSecret::from_slice(&*seed),
        })
    }

    /// Runs the FIPS 203 encapsulation-key check. `m` is drawn here, as the provider
    /// crate's own randomized call does, so a failed draw stays an error.
    #[inline(never)]
    fn encapsulate(&self, public_key: &[u8], draw: &mut Draw<'_>) -> Result<PartEncapsulation> {
        let key = Array::try_from(public_key).map_err(|_| Error::KemKeyRejected)?;
        let key = EncapsulationKey1024::new(&key).map_err(|_| Error::KemKeyRejected)?;
        let m = drawn::<32>(draw)?;
        let (encapsulation, shared) = ml_kem_encapsulate(&key, &m);
        Ok(PartEncapsulation {
            encapsulation: encapsulation.to_vec(),
            shared_secret: PartSecret::from_slice(&*shared),
        })
    }

    /// Rejects implicitly: a tampered encapsulation gives a secret that opens nothing.
    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<PartSecret> {
        let shared = ml_kem_decapsulate(&Self::secret(secret_key)?, encapsulation)?;
        Ok(PartSecret::from_slice(&*shared))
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

/// FrodoKEM-1344 with AES, on the in-tree `frodo-kem-own` copy (derived from
/// `frodo-kem` 0.1.0). The in-tree copy wipes `fin_k` and every intermediate secret
/// heap buffer via `Zeroizing`, implements `Drop` on `DecryptionKey` and
/// `SharedSecret` (in addition to the `Zeroizing` holders kept here), and expands
/// matrix `A` 8 rows at a time for `s * A + e` with zero secret-dependent branch
/// or index. Nothing fills this row in by default (`0x0101` stays default).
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
        let secret = Zeroizing::new(secret);
        if rng.failed {
            return Err(Error::Rng);
        }
        Ok(PartKeyPair {
            public_key: public.value().to_vec(),
            secret_key: PartSecret::from_slice(secret.value()),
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
        let shared = Zeroizing::new(shared);
        Ok(PartEncapsulation {
            encapsulation: encapsulation.value().to_vec(),
            shared_secret: PartSecret::from_slice(shared.value()),
        })
    }

    /// Rejects implicitly: a tampered encapsulation gives a secret that opens nothing.
    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<PartSecret> {
        let key = Zeroizing::new(
            FRODO
                .decryption_key_from_bytes(secret_key)
                .map_err(|_| Error::OpenFailed)?,
        );
        let encapsulation = FRODO
            .ciphertext_from_bytes(encapsulation)
            .map_err(|_| Error::OpenFailed)?;
        let (shared, _message) = FRODO
            .decapsulate(&key, &encapsulation)
            .map(|(shared, message)| (Zeroizing::new(shared), Zeroizing::new(message)))
            .map_err(|_| Error::OpenFailed)?;
        Ok(PartSecret::from_slice(shared.value()))
    }

    fn self_test(&self) -> Result<()> {
        known_answers::check(self, &known_answers::FRODO_KEM_1344_AES)
    }
}

/// HQC-5, on the provider crate `hqc-kem` 0.1.0-rc.0, whose private key and shared
/// secret types wipe themselves on drop (a real `Drop`, read in its `types.rs`), so
/// they need no holder here.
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
            secret_key: PartSecret::from_slice(secret.as_ref()),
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
            shared_secret: PartSecret::from_slice(shared.as_ref()),
        })
    }

    /// Rejects implicitly: a tampered encapsulation gives a secret that opens nothing.
    #[inline(never)]
    fn decapsulate(&self, secret_key: &[u8], encapsulation: &[u8]) -> Result<PartSecret> {
        let key = hqc_kem::hqc256::DecapsulationKey::try_from(secret_key)
            .map_err(|_| Error::OpenFailed)?;
        let encapsulation =
            hqc_kem::hqc256::Ciphertext::try_from(encapsulation).map_err(|_| Error::OpenFailed)?;
        Ok(PartSecret::from_slice(
            key.decapsulate(&encapsulation).as_ref(),
        ))
    }

    fn self_test(&self) -> Result<()> {
        known_answers::check(self, &known_answers::HQC_5)
    }
}

#[cfg(test)]
mod tests {
    use crate::replay::{replay, slice_rng};
    use crate::{AlgorithmId, algorithm};
    use std::sync::Mutex;

    /// Serializes FrodoKEM oracle and timing tests so they do not contend on sibling
    /// hyperthreads during `cargo test --release -p leaf-crypto frodokem_own_copy`.
    static FRODO_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn deterministic_bytes(len: usize, seed: u8, salt: u8) -> Vec<u8> {
        (0..len)
            .map(|i| {
                let x = (i as u32)
                    .wrapping_mul(37)
                    .wrapping_add(u32::from(seed).wrapping_mul(131))
                    .wrapping_add(u32::from(salt));
                (x ^ (x >> 8)) as u8
            })
            .collect()
    }

    // Compare the local copy and the public catalogue row to the independently
    // pinned frodo-kem 0.1.0 release for every draw.
    #[test]
    fn frodokem_own_copy_matches_upstream_oracle_byte_for_byte() {
        let _guard = FRODO_TEST_LOCK.lock().expect("FrodoKEM test lock");
        let own = frodo_kem_own::Algorithm::FrodoKem1344Aes;
        let oracle = frodo_kem_oracle::Algorithm::FrodoKem1344Aes;
        let row = algorithm(AlgorithmId::FRODO_KEM_1344_AES).expect("row");
        let params = own.params();
        let key_len = params.bytes_seed_a + 3 * params.shared_secret_length;

        for seed in 0u8..5 {
            // Avoid printing full keys or secrets on a failed comparison.
            let same = |what: &str, value: &[u8], expected: &[u8]| {
                assert!(value == expected, "{what} seed {seed}");
            };
            let draw = deterministic_bytes(key_len, seed, 1);
            let (pk, sk) = own.generate_keypair(&mut slice_rng(&draw));
            let (ref_pk, ref_sk) = oracle.generate_keypair(&mut slice_rng(&draw));
            let pair = row.generate_key(&mut replay(&draw)).expect("provider key");
            same("public key", pk.value(), ref_pk.value());
            same("secret key", sk.value(), ref_sk.value());
            same("provider public key", &pair.public_key, ref_pk.value());
            let private = pair.secret_key.expose();
            same("provider secret key", private, ref_sk.value());

            let msg = deterministic_bytes(params.message_length, seed, 2);
            let salt = deterministic_bytes(params.salt_length, seed, 3);
            let (ct, ss) = own.encapsulate(&pk, &msg, &salt).expect("encap");
            let (ref_ct, ref_ss) = oracle.encapsulate(&ref_pk, &msg, &salt).expect("oracle");
            let draw = [msg.as_slice(), salt.as_slice()].concat();
            let enc = row
                .encapsulate(&pair.public_key, &mut replay(&draw))
                .expect("provider");
            same("ciphertext", ct.value(), ref_ct.value());
            same("secret", ss.value(), ref_ss.value());
            same("provider ciphertext", &enc.encapsulation, ref_ct.value());
            same(
                "provider secret",
                enc.shared_secret.expose(),
                ref_ss.value(),
            );

            let draw = deterministic_bytes(params.message_length + params.salt_length, seed, 4);
            let (random_ct, random_ss) = own
                .encapsulate_with_rng(&pk, &mut slice_rng(&draw))
                .expect("encap rng");
            let (expected_ct, expected_ss) = oracle
                .encapsulate_with_rng(&ref_pk, &mut slice_rng(&draw))
                .expect("oracle rng");
            same("rng ciphertext", random_ct.value(), expected_ct.value());
            same("rng secret", random_ss.value(), expected_ss.value());

            let (opened, mu) = own.decapsulate(&sk, &ct).expect("decap");
            let (expected, ref_mu) = oracle.decapsulate(&ref_sk, &ref_ct).expect("oracle decap");
            let provider = row
                .decapsulate(private, &enc.encapsulation)
                .expect("provider");
            same("decapsulation", opened.value(), expected.value());
            same("roundtrip", opened.value(), ref_ss.value());
            same("provider decapsulation", provider.expose(), ref_ss.value());
            same("decapsulation message", &mu, &ref_mu);
            same("recovered message", &mu, &msg);

            let i = usize::from(seed);
            for (region, at) in [
                ("c1", 100 + i * 17),
                ("c2", 21_504 + i * 11),
                ("salt", 21_632 + i * 7),
            ] {
                let mut changed = ct.value().to_vec();
                changed[at] ^= 1;
                let bad = own.ciphertext_from_bytes(&changed).expect("ciphertext");
                let ref_bad = oracle.ciphertext_from_bytes(&changed).expect("oracle");
                let (rejected, mu) = own.decapsulate(&sk, &bad).expect("reject");
                let (expected, ref_mu) = oracle.decapsulate(&ref_sk, &ref_bad).expect("oracle");
                let provider = row.decapsulate(private, &changed).expect("provider reject");
                same(region, rejected.value(), expected.value());
                same(region, &mu, &ref_mu);
                same(region, provider.expose(), expected.value());
                assert!(
                    rejected.value() != ref_ss.value(),
                    "implicit rejection {region} seed {seed}"
                );
            }
        }
    }

    #[test]
    fn frodokem_own_copy_seal_under_two_ms() {
        let _guard = FRODO_TEST_LOCK.lock().expect("FrodoKEM test lock");
        use getrandom::SysRng;

        let payload = b"a 256-bit data key would go here";
        let params = crate::SealParams {
            suite: crate::SuiteId::XCHACHA20POLY1305_V1,
            purpose: crate::Purpose::EscrowRecipient,
            epoch: 2,
            key_id: b"recipient-key-1",
            recipient: b"escrow-e",
            vault_id: b"vault-1",
        };
        let exchanges = [
            crate::SuiteId::KEM_X25519_MLKEM1024_V1,
            crate::SuiteId::KEM_PART_LIST_V1,
        ];
        let policy = crate::OpenPolicy {
            purpose: params.purpose,
            vault_id: params.vault_id,
            recipient: params.recipient,
            key_id: params.key_id,
            wraps: &[crate::WrapType::HybridCapsule],
            aead_suites: &[params.suite],
            kem_suites: &exchanges,
            min_epoch: 1,
            argon2_max: crate::Argon2Cost::RFC9106_SECOND,
        };
        let class = crate::CapsuleClass::KeptForYears;
        let rows = [
            AlgorithmId::X25519,
            AlgorithmId::ML_KEM_1024,
            AlgorithmId::FRODO_KEM_1344_AES,
        ]
        .map(|id| crate::algorithm(id).expect("row"));
        let keys = rows.map(|row| {
            row.generate_key(&mut crate::draw_from(&mut SysRng))
                .expect("key")
        });
        let recipients = [0, 1, 2].map(|i| crate::PartRecipient {
            part: rows[i],
            public_key: &keys[i].public_key,
            key_record: [7; 16],
        });
        let open_keys = [0, 1, 2].map(|i| crate::PartKey {
            part: rows[i],
            secret_key: &keys[i].secret_key,
            public_key: &keys[i].public_key,
        });

        let seal = || {
            let key = crate::SealKey::Parts {
                class,
                recipients: &recipients,
            };
            crate::seal(&params, key, payload, &mut SysRng).expect("seal")
        };
        let key = crate::OpenKey::Parts {
            class,
            keys: &open_keys,
        };
        assert_eq!(seal().open(key, &policy).expect("open").as_slice(), payload);

        #[cfg(all(not(debug_assertions), target_arch = "x86_64"))]
        {
            use std::time::{Duration, Instant};

            let trial_median = || {
                const RUNS: usize = 31;
                for _ in 0..2 {
                    std::hint::black_box(seal());
                }
                let mut times = [Duration::ZERO; RUNS];
                for elapsed in &mut times {
                    let start = Instant::now();
                    std::hint::black_box(seal());
                    *elapsed = start.elapsed();
                }
                times.sort();
                times[RUNS / 2]
            };

            // A fresh thread for each trial avoids repeatedly timing a contended
            // hyperthread. Contention can only raise the measured median.
            const TRIALS: usize = 7;
            let limit = Duration::from_micros(2_000);
            let mut best_median = Duration::MAX;
            for trial in 0..TRIALS {
                if trial > 0 {
                    std::thread::sleep(Duration::from_millis(50));
                }
                let median = std::thread::scope(|scope| {
                    scope
                        .spawn(trial_median)
                        .join()
                        .expect("timing trial thread")
                });
                best_median = best_median.min(median);
                if best_median < limit {
                    break;
                }
            }
            assert!(
                best_median < limit,
                "pair + FrodoKEM-1344 median seal took {} us across {TRIALS} trials (limit < 2000 us)",
                best_median.as_micros()
            );
        }
    }
}
