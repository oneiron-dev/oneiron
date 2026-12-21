// COPIED FROM crates/oneiron-crypto/src/envelope/seal.rs @ fc850abbb26
//! Sealing and opening, and the one key schedule every wrap type shares:
//!
//! - `W` = the 32-byte wrap secret: the KEK, Argon2id(passphrase), the keystore or
//!   passkey KEK, the recovered Shamir secret, or the hybrid combiner output;
//! - `K = HKDF-SHA256(salt = header salt, ikm = W, info = KEY_LABEL || H)`;
//! - `ciphertext = AEAD(K, header nonce, plaintext, aad = H)`,
//!   with one domain-separated block after `H` when extra AAD was bound;
//!
//! where `H` is the exact canonical header (every metadata field, the nonce and the
//! ciphertext length). The fresh 32-byte salt makes `K` unique per envelope, so even
//! AES-256-GCM's random 96-bit nonce never repeats under one key in practice.

use aes_gcm::Aes256Gcm;
use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{Aead, AeadInOut, KeyInit, Payload, inout::InOutBuf};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand_core::TryCryptoRng;
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use super::parts::{self, Bound, PartKey, PartRecipient};
use super::{
    CapsuleClass, CapsuleList, Envelope, Header, Kdf, Purpose, WrapParams, WrapType, check_ids,
    hybrid,
};
use crate::catalogue::draw_from;
use crate::codec::check_len;
use crate::error::{Error, Result};
use crate::keys::{
    Argon2Cost, HybridPublicKey, HybridSecretKey, Kek, Passphrase, RecoverySecret, fill,
};
use crate::stack_wipe::WipeBelowOnDrop;
use crate::suite::{Suite, SuiteId, SuiteKind, name_of};
use crate::{MAX_PLAINTEXT_LEN, TAG_LEN};

const KEY_LABEL: &[u8] = b"oneiron-crypto/v1/aead-key";
/// The label of a non-empty extra AAD's block after the header AAD.
const EXTRA_AAD_LABEL: &[u8] = b"oneiron-crypto/v1/extra-aad";
/// Stack bytes wiped after the HKDF key schedule, measured by stack painting
/// (`seal::tests`, x86_64 Linux, rustc 1.96, 2026-10-09): the schedule reached 1,480 bytes
/// below its caller in a release build and 3,992 in a dev build (this crate at opt-level
/// 0), so about 11x and 4x that.
const AEAD_KEY_STACK_WIPE: usize = 16 * 1024;
/// Stack bytes wiped after a payload cipher's call. Measured by stack painting
/// (`seal::payload_cipher_stack`, x86_64 Linux, rustc 1.96, 2026-12-02): a bare seal
/// and a bare open reached 23,424 bytes below their caller with XChaCha20-Poly1305
/// and 17,480 with AES-256-GCM with this crate at `opt-level` 0, and at most 6,360
/// at 1, 2 and 3 and in a release build.
const PAYLOAD_CIPHER_STACK_WIPE: usize = 64 * 1024;

/// What the writer states about a new envelope.
#[derive(Clone, Copy, Debug)]
pub struct SealParams<'a> {
    /// The payload AEAD suite.
    pub suite: SuiteId,
    pub purpose: Purpose,
    pub epoch: u64,
    pub key_id: &'a [u8],
    pub recipient: &'a [u8],
    pub vault_id: &'a [u8],
}

/// The key a writer seals under; it fixes the wrap type.
pub enum SealKey<'a> {
    SymmetricKek(&'a Kek),
    Passphrase {
        passphrase: &'a Passphrase,
        cost: Argon2Cost,
    },
    DeviceKeystore(&'a Kek),
    Passkey(&'a Kek),
    ShamirRecovery {
        secret: &'a RecoverySecret,
        threshold: u8,
        shares: u8,
        share_set_id: [u8; 16],
    },
    Hybrid {
        recipient: &'a HybridPublicKey,
        kem_suite: SuiteId,
    },
    /// A capsule in the list form: every part of `recipients`, in rising order of
    /// algorithm id, under the class the writer worked out. The construction that
    /// combines the parts awaits its one outside review (the adaptive switch,
    /// version 2, part 4): nothing seals with this key by default.
    Parts {
        class: CapsuleClass,
        recipients: &'a [PartRecipient<'a>],
    },
}

/// The key a reader opens with. It must match the header's wrap type.
pub enum OpenKey<'a> {
    SymmetricKek(&'a Kek),
    Passphrase(&'a Passphrase),
    DeviceKeystore(&'a Kek),
    Passkey(&'a Kek),
    ShamirRecovery(&'a RecoverySecret),
    Hybrid(&'a HybridSecretKey),
    /// The recipient's keys for a capsule in the list form, one per part and in the
    /// list's order, with the class the reader worked out from the purpose and the
    /// recipient's role. A capsule stamped with another class is refused before any
    /// key is used, and so is one that was read from bytes with no class
    /// ([`Envelope::parse_as_class`] is the way from bytes to this key).
    Parts {
        class: CapsuleClass,
        keys: &'a [PartKey<'a>],
    },
}

/// What the reader expects. Every field is required: the header must match each one
/// before any key derivation runs. The envelope's own claims are never the
/// expectation.
#[derive(Clone, Copy, Debug)]
pub struct OpenPolicy<'a> {
    pub purpose: Purpose,
    pub vault_id: &'a [u8],
    pub recipient: &'a [u8],
    pub key_id: &'a [u8],
    /// Wrap types this reader accepts.
    pub wraps: &'a [WrapType],
    /// Payload AEAD suites this reader accepts.
    pub aead_suites: &'a [SuiteId],
    /// KEM suites this reader accepts for hybrid capsules.
    pub kem_suites: &'a [SuiteId],
    /// The reader's minimum accepted epoch (rollback floor).
    pub min_epoch: u64,
    /// The most Argon2id work this reader will do for a passphrase envelope; a header
    /// asking for more is refused before Argon2 runs.
    pub argon2_max: Argon2Cost,
}

impl OpenPolicy<'_> {
    /// Checks a header against what this reader expects, with no key: the payload
    /// cipher, the wrap, a capsule's exchange, the epoch floor, the purpose, then
    /// the vault, the recipient and the key id, refusing at the first that differs.
    /// Every open asks exactly this before its key is derived; a caller that
    /// derives a receiving key of its own asks it first. It reads the header alone:
    /// it reaches no key, runs no KDF and opens nothing, and a header that passes is
    /// still not authentic. The Argon2id budget of a passphrase envelope
    /// (`argon2_max`) is not asked here: the open asks it where the stretch would run.
    pub fn check_header(&self, h: &Header) -> Result<()> {
        if !self.aead_suites.contains(&h.suite) {
            return Err(Error::SuiteNotAccepted(name_of(h.suite)));
        }
        if !self.wraps.contains(&h.wrap) {
            return Err(Error::WrapNotAccepted(h.wrap));
        }
        if let Some(exchange) = h.wrap_params.exchange()
            && !self.kem_suites.contains(&exchange)
        {
            return Err(Error::SuiteNotAccepted(name_of(exchange)));
        }
        if h.epoch < self.min_epoch {
            return Err(Error::EpochBelowPolicyMinimum {
                epoch: h.epoch,
                min: self.min_epoch,
            });
        }
        if h.purpose != self.purpose {
            return Err(Error::PurposeMismatch {
                expected: self.purpose,
                found: h.purpose,
            });
        }
        if h.vault_id != self.vault_id {
            return Err(Error::VaultMismatch);
        }
        if h.recipient != self.recipient {
            return Err(Error::RecipientMismatch);
        }
        if h.key_id != self.key_id {
            return Err(Error::KeyIdMismatch);
        }
        Ok(())
    }
}

/// Seals `plaintext` under `key`: [`seal_with_aad`] with empty extra AAD. Salt
/// and nonce come from `rng`; an RNG failure is an error, never a weaker
/// envelope.
pub fn seal<R: TryCryptoRng + ?Sized>(
    params: &SealParams<'_>,
    key: SealKey<'_>,
    plaintext: &[u8],
    rng: &mut R,
) -> Result<Envelope> {
    seal_with_aad(params, key, plaintext, &[], rng)
}

/// Seals `plaintext` under `key`, binding `extra_aad` after the header in the
/// payload AEAD's associated data. An empty `extra_aad` seals exactly what
/// [`seal`] seals; a non-empty one appends one domain-separated block (the
/// `oneiron-crypto/v1/extra-aad` label, the bytes' `u64be` length, then the
/// bytes), so a wrong or missing extra AAD fails to open. Salt and nonce come
/// from `rng`; an RNG failure is an error, never a weaker envelope.
pub fn seal_with_aad<R: TryCryptoRng + ?Sized>(
    params: &SealParams<'_>,
    key: SealKey<'_>,
    plaintext: &[u8],
    extra_aad: &[u8],
    rng: &mut R,
) -> Result<Envelope> {
    seal_with_aad_inner(params, key, Plain::Slice(plaintext), extra_aad, rng)
}

/// Seals with the same key schedule, header and extra AAD as [`seal_with_aad`],
/// writing ciphertext directly into the supplied buffer and moving it into the
/// envelope. Its length must be `plaintext.len() + TAG_LEN`. The caller can
/// reserve this output fallibly; header, AAD and key derivation may still allocate.
/// The supplied buffer is wiped on error.
pub fn seal_with_aad_into<R: TryCryptoRng + ?Sized>(
    params: &SealParams<'_>,
    key: SealKey<'_>,
    plaintext: &[u8],
    extra_aad: &[u8],
    rng: &mut R,
    ciphertext: Vec<u8>,
) -> Result<Envelope> {
    let input = Plain::Into(plaintext, Zeroizing::new(ciphertext));
    seal_with_aad_inner(params, key, input, extra_aad, rng)
}

impl Envelope {
    /// Like [`seal_with_aad`], taking ownership of the plaintext buffer. Reserve
    /// `TAG_LEN` extra bytes to avoid reallocating it. Wiped on error.
    pub fn seal_with_aad_in_place<R: TryCryptoRng + ?Sized>(
        params: &SealParams<'_>,
        key: SealKey<'_>,
        plaintext: Vec<u8>,
        extra_aad: &[u8],
        rng: &mut R,
    ) -> Result<Self> {
        let input = Plain::InPlace(Zeroizing::new(plaintext));
        seal_with_aad_inner(params, key, input, extra_aad, rng)
    }

    /// Take back the cleared ciphertext allocation after writing an envelope.
    pub fn recycle(mut self) -> Vec<u8> {
        self.ciphertext.clear();
        self.ciphertext
    }
}

enum Plain<'a> {
    Slice(&'a [u8]),
    Into(&'a [u8], Zeroizing<Vec<u8>>),
    InPlace(Zeroizing<Vec<u8>>),
}

impl Plain<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Slice(bytes) | Self::Into(bytes, _) => bytes.len(),
            Self::InPlace(bytes) => bytes.len(),
        }
    }

    fn encrypt(self, header: &Header, key: &[u8; 32], aad: &[u8]) -> Result<Vec<u8>> {
        let suite = header.suite;
        let nonce = &header.nonce;
        match self {
            Self::Slice(bytes) => aead_seal(suite, key, nonce, aad, bytes),
            Self::Into(bytes, output) => {
                aead_seal_into(suite, key, nonce, aad, Some(bytes), output)
            }
            Self::InPlace(mut bytes) => {
                bytes.resize(header.ciphertext_len as usize, 0);
                aead_seal_into(suite, key, nonce, aad, None, bytes)
            }
        }
    }
}

fn seal_with_aad_inner<R: TryCryptoRng + ?Sized>(
    params: &SealParams<'_>,
    key: SealKey<'_>,
    plaintext: Plain<'_>,
    extra_aad: &[u8],
    rng: &mut R,
) -> Result<Envelope> {
    let suite = Suite::require(params.suite, &[SuiteKind::Aead], params.epoch)?;
    check_len("plaintext", plaintext.len(), 0, MAX_PLAINTEXT_LEN)?;
    // Before any draw and any key's use: an id out of its bound costs nothing.
    check_ids(params.key_id, params.recipient, params.vault_id)?;
    let mut salt = [0u8; 32];
    fill(rng, &mut salt)?;
    let mut nonce = vec![0u8; suite.nonce_len()];
    fill(rng, &mut nonce)?;

    // The parts a sender seals to may be no rows of the catalogue: the header's
    // check reads their facts from the sender's own values.
    let sealed_to: &[PartRecipient<'_>] = match &key {
        SealKey::Parts { recipients, .. } => recipients,
        _ => &[],
    };
    let (wrap, kdf, wrap_params, secret) = match key {
        SealKey::SymmetricKek(kek) => (
            WrapType::SymmetricKek,
            hkdf(salt),
            WrapParams::None,
            copy(kek.expose()),
        ),
        SealKey::DeviceKeystore(kek) => (
            WrapType::DeviceKeystore,
            hkdf(salt),
            WrapParams::None,
            copy(kek.expose()),
        ),
        SealKey::Passkey(kek) => (
            WrapType::Passkey,
            hkdf(salt),
            WrapParams::None,
            copy(kek.expose()),
        ),
        SealKey::ShamirRecovery {
            secret,
            threshold,
            shares,
            share_set_id,
        } => (
            WrapType::ShamirRecovery,
            hkdf(salt),
            WrapParams::Shamir {
                threshold,
                shares,
                share_set_id,
            },
            copy(secret.expose()),
        ),
        SealKey::Passphrase { passphrase, cost } => {
            cost.check()?;
            let mut secret = WrapSecret::default();
            argon2id(passphrase, &cost, &salt, &mut secret)?;
            (
                WrapType::Passphrase,
                Kdf::Argon2idHkdfSha256 { cost, salt },
                WrapParams::None,
                secret,
            )
        }
        SealKey::Hybrid {
            recipient,
            kem_suite,
        } => {
            Suite::require(kem_suite, &[SuiteKind::Kem], params.epoch)?;
            // The pair's key seals the pair: a list is sealed with `SealKey::Parts`.
            if kem_suite == CapsuleList::EXCHANGE {
                return Err(Error::WrongKeyForWrap {
                    wrap: WrapType::HybridCapsule,
                });
            }
            let mut secret = WrapSecret::default();
            let capsule = hybrid::encapsulate(recipient, rng, &mut secret)?;
            let wrap_params = WrapParams::Hybrid {
                kem_suite,
                x25519_ephemeral: capsule.x25519_ephemeral,
                mlkem_ciphertext: capsule.mlkem_ciphertext,
            };
            (WrapType::HybridCapsule, hkdf(salt), wrap_params, secret)
        }
        SealKey::Parts { class, recipients } => {
            Suite::require(CapsuleList::EXCHANGE, &[SuiteKind::Kem], params.epoch)?;
            let bound = Bound {
                class,
                purpose: params.purpose,
                vault_id: params.vault_id,
                recipient: params.recipient,
                epoch: params.epoch,
            };
            let mut secret = WrapSecret::default();
            let list = parts::seal(recipients, &bound, &mut draw_from(rng), &mut secret)?;
            (
                WrapType::HybridCapsule,
                hkdf(salt),
                WrapParams::Parts(list),
                secret,
            )
        }
    };

    let ciphertext_len =
        u32::try_from(plaintext.len() + TAG_LEN).map_err(|_| Error::Primitive("length"))?;
    let header = Header {
        suite: params.suite,
        wrap,
        purpose: params.purpose,
        epoch: params.epoch,
        key_id: params.key_id.to_vec(),
        recipient: params.recipient.to_vec(),
        vault_id: params.vault_id.to_vec(),
        kdf,
        wrap_params,
        nonce,
        ciphertext_len,
    };
    header.validate(&|id| {
        let to = sealed_to.iter().find(|to| to.part.facts.id == id)?;
        Some(to.part.facts)
    })?;
    let header_bytes = header.encode();
    let mut key = Zeroizing::new([0u8; 32]);
    aead_key(&secret, header.kdf.salt(), &header_bytes, &mut key)?;
    let aad = aad_with_extra(&header_bytes, extra_aad)?;
    let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<PAYLOAD_CIPHER_STACK_WIPE>);
    let ciphertext = plaintext.encrypt(&header, &key, &aad)?;
    if ciphertext.len() != header.ciphertext_len as usize {
        return Err(Error::Primitive("aead output length"));
    }
    Ok(Envelope {
        header,
        header_bytes,
        ciphertext,
        for_inspection: false,
    })
}

impl Envelope {
    /// Opens what [`seal`] sealed: [`Envelope::open_with_aad`] with empty extra AAD.
    pub fn open(&self, key: OpenKey<'_>, policy: &OpenPolicy<'_>) -> Result<Zeroizing<Vec<u8>>> {
        self.open_with_aad(key, policy, &[])
    }

    /// Checks the header against the reader's policy, then derives the key and opens,
    /// checking `extra_aad` exactly as [`seal_with_aad`] bound it: empty opens what
    /// [`seal`] sealed, and any other expectation opens only its own envelopes.
    /// Every cryptographic failure is [`Error::OpenFailed`].
    pub fn open_with_aad(
        &self,
        key: OpenKey<'_>,
        policy: &OpenPolicy<'_>,
        extra_aad: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>> {
        let (key, rejected) = self.opening_key(key, policy)?;
        let aad = aad_with_extra(&self.header_bytes, extra_aad)?;
        let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<PAYLOAD_CIPHER_STACK_WIPE>);
        let opened = aead_open(
            self.header.suite,
            &key,
            &self.header.nonce,
            &aad,
            &self.ciphertext,
        );
        // F4: a rejected list ran the same key schedule and cipher; its flag drops what the cipher gave, wiped.
        opened.and_then(|plaintext| if rejected { Err(Error::OpenFailed) } else { Ok(plaintext) })
    }

    /// Opens with the same policy and extra AAD as [`Self::open_with_aad`], writing
    /// directly into `plaintext` instead of allocating a plaintext Vec. Its length
    /// must equal the envelope's plaintext length. On any error it is wiped.
    /// Header parsing, AAD construction and key derivation may still allocate.
    pub fn open_with_aad_into(
        &self,
        key: OpenKey<'_>,
        policy: &OpenPolicy<'_>,
        extra_aad: &[u8],
        plaintext: &mut [u8],
    ) -> Result<()> {
        let opened = (|| {
            let (key, rejected) = self.opening_key(key, policy)?;
            let aad = aad_with_extra(&self.header_bytes, extra_aad)?;
            let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<PAYLOAD_CIPHER_STACK_WIPE>);
            aead_open_into(
                self.header.suite,
                &key,
                &self.header.nonce,
                &aad,
                &self.ciphertext,
                plaintext,
            )?;
            // F4: a rejected list ran the same key schedule and cipher; its flag refuses, and the plaintext is wiped below.
            if rejected { Err(Error::OpenFailed) } else { Ok(()) }
        })();
        if opened.is_err() {
            plaintext.zeroize();
        }
        opened
    }

    /// The payload key, in wiped heap storage: returning the holder moves a pointer,
    /// never the key's bytes. With it the reject flag of a list's open (F4,
    /// [`parts::open`]): the key is derived all the same, and the caller refuses
    /// after the payload cipher ran.
    fn opening_key(&self, key: OpenKey<'_>, policy: &OpenPolicy<'_>) -> Result<(WrapSecret, bool)> {
        let h = &self.header;
        policy.check_header(h)?;
        let mut rejected = false;

        let secret = match (key, &h.kdf, &h.wrap_params) {
            (OpenKey::SymmetricKek(kek), _, _) if h.wrap == WrapType::SymmetricKek => {
                copy(kek.expose())
            }
            (OpenKey::DeviceKeystore(kek), _, _) if h.wrap == WrapType::DeviceKeystore => {
                copy(kek.expose())
            }
            (OpenKey::Passkey(kek), _, _) if h.wrap == WrapType::Passkey => copy(kek.expose()),
            (OpenKey::ShamirRecovery(secret), _, _) if h.wrap == WrapType::ShamirRecovery => {
                copy(secret.expose())
            }
            (OpenKey::Passphrase(passphrase), Kdf::Argon2idHkdfSha256 { cost, salt }, _) => {
                cost.check_budget(&policy.argon2_max)?;
                let mut secret = WrapSecret::default();
                argon2id(passphrase, cost, salt, &mut secret)?;
                secret
            }
            (
                OpenKey::Hybrid(secret_key),
                _,
                WrapParams::Hybrid {
                    x25519_ephemeral,
                    mlkem_ciphertext,
                    ..
                },
            ) => {
                let mut secret = WrapSecret::default();
                hybrid::decapsulate(secret_key, x25519_ephemeral, mlkem_ciphertext, &mut secret)?;
                secret
            }
            (OpenKey::Parts { class, keys }, _, WrapParams::Parts(list)) => {
                // Read with no class: the class handed in here was never judged on
                // the bytes, so nothing of the list reaches a key.
                if self.for_inspection {
                    return Err(Error::ReadForInspection);
                }
                let bound = Bound {
                    class,
                    purpose: h.purpose,
                    vault_id: &h.vault_id,
                    recipient: &h.recipient,
                    epoch: h.epoch,
                };
                let mut secret = WrapSecret::default();
                rejected = parts::open(list, keys, &bound, &mut secret)?;
                secret
            }
            _ => return Err(Error::WrongKeyForWrap { wrap: h.wrap }),
        };
        let mut key = WrapSecret::default();
        aead_key(&secret, h.kdf.salt(), &self.header_bytes, &mut key)?;
        Ok((key, rejected))
    }
}

fn hkdf(salt: [u8; 32]) -> Kdf {
    Kdf::HkdfSha256 { salt }
}

/// Where a wrap secret is held until the key schedule has read it, and an open's
/// payload key until the payload cipher has: 32 bytes on the heap, wiped there
/// when dropped. Moving the holder moves a pointer, never the bytes; the pair's
/// combine (`hybrid`), the combine of a list (`parts`), the passphrase stretch and
/// the key schedule write into it by reference.
type WrapSecret = Box<Zeroizing<[u8; 32]>>;

fn copy(bytes: &[u8; 32]) -> WrapSecret {
    let mut secret = WrapSecret::default();
    secret.copy_from_slice(bytes);
    secret
}

/// Stack bytes wiped after the passphrase stretch. Measured by stack painting
/// (`seal::tests`, x86_64 Linux, rustc 1.96, 2026-12-02): the stretch reached
/// 14,376 bytes below its caller with this crate at `opt-level` 0 and about 12,000
/// at 1 and at 3, and left a copy of its output there (the provider's last hash).
const ARGON2ID_STACK_WIPE: usize = 32 * 1024;

/// Argon2id v0x13, 32-byte output, written into `out`, the caller's wiped storage;
/// then the stack the stretch ran on is wiped, on every path (a return or an
/// unwind: the wipe is on a guard), to [`ARGON2ID_STACK_WIPE`] bytes. The caller has bounded `cost`. The work memory is
/// allocated here, fallibly, and wiped on drop (the provider frees its own unwiped).
pub(crate) fn argon2id(
    passphrase: &Passphrase,
    cost: &Argon2Cost,
    salt: &[u8; 32],
    out: &mut [u8; 32],
) -> Result<()> {
    let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<ARGON2ID_STACK_WIPE>);
    argon2id_inner(passphrase, cost, salt, out)
}

/// Out of line, so its frames sit below [`argon2id`]'s and the wipe after it covers them.
#[inline(never)]
fn argon2id_inner(
    passphrase: &Passphrase,
    cost: &Argon2Cost,
    salt: &[u8; 32],
    out: &mut [u8; 32],
) -> Result<()> {
    let params = Params::new(cost.m_kib, cost.t, u32::from(cost.p), Some(32))
        .map_err(|_| Error::Primitive("argon2id parameters"))?;
    let mut memory: Zeroizing<Vec<Block>> = Zeroizing::new(Vec::new());
    memory
        .try_reserve_exact(params.block_count())
        .map_err(|_| Error::OutOfMemory)?;
    memory.resize(params.block_count(), Block::default());
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(passphrase.expose(), salt, out, memory.as_mut_slice())
        .map_err(|_| Error::Primitive("argon2id"))
}

/// Writes `K` into `key`, then wipes the stack the key schedule ran on: `hkdf` and
/// `hmac` leave the PRK, the padded HMAC key blocks and the output blocks in plain stack
/// values, and upstream asks callers to erase them (RustCrypto/meta#38). Best effort:
/// register copies and spills in this frame are not reached.
fn aead_key(
    secret: &[u8; 32],
    salt: &[u8; 32],
    header_bytes: &[u8],
    key: &mut [u8; 32],
) -> Result<()> {
    let derived = aead_key_inner(secret, salt, header_bytes, key);
    zeroize::zeroize_stack::<AEAD_KEY_STACK_WIPE>();
    derived
}

/// Out of line, so its frames sit below [`aead_key`]'s and the wipe after it covers them.
#[inline(never)]
fn aead_key_inner(
    secret: &[u8; 32],
    salt: &[u8; 32],
    header_bytes: &[u8],
    key: &mut [u8; 32],
) -> Result<()> {
    Hkdf::<Sha256>::new(Some(salt), secret)
        .expand_multi_info(&[KEY_LABEL, header_bytes], key)
        .map_err(|_| Error::Primitive("hkdf"))
}

/// The payload AEAD's associated data: the canonical header bytes, then, only
/// for a non-empty `extra_aad`, one domain-separated block: the label, the
/// extra bytes' `u64be` length, then the bytes. Empty extra AAD seals and
/// opens exactly today's `H`.
fn aad_with_extra(header_bytes: &[u8], extra_aad: &[u8]) -> Result<Vec<u8>> {
    if extra_aad.is_empty() {
        return Ok(header_bytes.to_vec());
    }
    let len = u64::try_from(extra_aad.len()).map_err(|_| Error::Primitive("length"))?;
    let mut aad =
        Vec::with_capacity(header_bytes.len() + EXTRA_AAD_LABEL.len() + 8 + extra_aad.len());
    aad.extend_from_slice(header_bytes);
    aad.extend_from_slice(EXTRA_AAD_LABEL);
    aad.extend_from_slice(&len.to_be_bytes());
    aad.extend_from_slice(extra_aad);
    Ok(aad)
}

/// The four calls of the payload ciphers are out of line. A cipher keeps copies of
/// the payload key in frames of its own (AES-256's key schedule starts with both raw
/// halves of the key), on a seal, an open and a refused open, and no holder of this
/// crate reaches them: each caller holds a [`WipeBelowOnDrop`] of
/// [`PAYLOAD_CIPHER_STACK_WIPE`] bytes over the call, whose frames lie below the
/// caller's, so the wipe runs when the cipher returns, refuses or unwinds. What a
/// cipher's crate keeps on the heap is not reached by a stack wipe.
#[inline(never)]
fn aead_seal(
    suite: SuiteId,
    key: &[u8; 32],
    nonce: &[u8],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let payload = Payload {
        msg: plaintext,
        aad,
    };
    let out = match suite {
        SuiteId::XCHACHA20POLY1305_V1 => {
            let nonce = XNonce::try_from(nonce).map_err(|_| Error::Primitive("nonce"))?;
            XChaCha20Poly1305::new_from_slice(key)
                .map_err(|_| Error::Primitive("key"))?
                .encrypt(&nonce, payload)
        }
        SuiteId::AES256GCM_V1 => {
            let nonce = aes_gcm::aead::Nonce::<Aes256Gcm>::try_from(nonce)
                .map_err(|_| Error::Primitive("nonce"))?;
            Aes256Gcm::new_from_slice(key)
                .map_err(|_| Error::Primitive("key"))?
                .encrypt(&nonce, payload)
        }
        _ => return Err(Error::Primitive("aead suite")),
    };
    out.map_err(|_| Error::Primitive("aead seal"))
}

/// Out of line and under its caller's wipe, as [`aead_seal`].
#[inline(never)]
fn aead_seal_into(
    suite: SuiteId,
    key: &[u8; 32],
    nonce: &[u8],
    aad: &[u8],
    plaintext: Option<&[u8]>,
    mut ciphertext: Zeroizing<Vec<u8>>,
) -> Result<Vec<u8>> {
    let tag_at = ciphertext
        .len()
        .checked_sub(TAG_LEN)
        .ok_or(Error::Primitive("aead output length"))?;
    let (output, tag_output) = ciphertext.split_at_mut(tag_at);
    let buffer = match plaintext {
        Some(bytes) => InOutBuf::new(bytes, output)
            .map_err(|_| Error::Primitive("aead output length"))?,
        None => InOutBuf::from(output),
    };
    let tag = match suite {
        SuiteId::XCHACHA20POLY1305_V1 => {
            let nonce = XNonce::try_from(nonce).map_err(|_| Error::Primitive("nonce"))?;
            XChaCha20Poly1305::new_from_slice(key)
                .map_err(|_| Error::Primitive("key"))?
                .encrypt_inout_detached(&nonce, aad, buffer)
        }
        SuiteId::AES256GCM_V1 => {
            let nonce = aes_gcm::aead::Nonce::<Aes256Gcm>::try_from(nonce)
                .map_err(|_| Error::Primitive("nonce"))?;
            Aes256Gcm::new_from_slice(key)
                .map_err(|_| Error::Primitive("key"))?
                .encrypt_inout_detached(&nonce, aad, buffer)
        }
        _ => return Err(Error::Primitive("aead suite")),
    }
    .map_err(|_| Error::Primitive("aead seal"))?;
    tag_output.copy_from_slice(&tag);
    Ok(std::mem::take(&mut *ciphertext))
}

/// Out of line and under its caller's wipe, as [`aead_seal`].
#[inline(never)]
fn aead_open(
    suite: SuiteId,
    key: &[u8; 32],
    nonce: &[u8],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let payload = Payload {
        msg: ciphertext,
        aad,
    };
    let out = match suite {
        SuiteId::XCHACHA20POLY1305_V1 => {
            let nonce = XNonce::try_from(nonce).map_err(|_| Error::OpenFailed)?;
            XChaCha20Poly1305::new_from_slice(key)
                .map_err(|_| Error::OpenFailed)?
                .decrypt(&nonce, payload)
        }
        SuiteId::AES256GCM_V1 => {
            let nonce = aes_gcm::aead::Nonce::<Aes256Gcm>::try_from(nonce)
                .map_err(|_| Error::OpenFailed)?;
            Aes256Gcm::new_from_slice(key)
                .map_err(|_| Error::OpenFailed)?
                .decrypt(&nonce, payload)
        }
        _ => return Err(Error::OpenFailed),
    };
    out.map(Zeroizing::new).map_err(|_| Error::OpenFailed)
}

/// Out of line and under its caller's wipe, as [`aead_seal`].
#[inline(never)]
fn aead_open_into(
    suite: SuiteId,
    key: &[u8; 32],
    nonce: &[u8],
    aad: &[u8],
    ciphertext: &[u8],
    plaintext: &mut [u8],
) -> Result<()> {
    let tag_at = ciphertext
        .len()
        .checked_sub(TAG_LEN)
        .ok_or(Error::OpenFailed)?;
    let (ciphertext, tag) = ciphertext.split_at(tag_at);
    let tag = chacha20poly1305::Tag::try_from(tag).map_err(|_| Error::OpenFailed)?;
    let buffer = InOutBuf::new(ciphertext, plaintext).map_err(|_| Error::OpenFailed)?;
    let opened = match suite {
        SuiteId::XCHACHA20POLY1305_V1 => {
            let nonce = XNonce::try_from(nonce).map_err(|_| Error::OpenFailed)?;
            XChaCha20Poly1305::new_from_slice(key)
                .map_err(|_| Error::OpenFailed)?
                .decrypt_inout_detached(&nonce, aad, buffer, &tag)
        }
        SuiteId::AES256GCM_V1 => {
            let nonce = aes_gcm::aead::Nonce::<Aes256Gcm>::try_from(nonce)
                .map_err(|_| Error::OpenFailed)?;
            Aes256Gcm::new_from_slice(key)
                .map_err(|_| Error::OpenFailed)?
                .decrypt_inout_detached(&nonce, aad, buffer, &tag)
        }
        _ => return Err(Error::OpenFailed),
    };
    opened.map_err(|_| Error::OpenFailed)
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
mod payload_cipher_stack;
