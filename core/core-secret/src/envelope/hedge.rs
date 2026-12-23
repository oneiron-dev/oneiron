//! The ONE hedged randomness generator for every seal in `core-secret`.
//!
//! Every seal draws 32 fresh bytes from its entropy source (the operating system or a caller's
//! supplied `TryCryptoRng`, failing closed on error) and mixes them via domain-separated,
//! length-prefixed BLAKE3 ([`Id::of_secret`], zeroizing its hash state) with:
//! 1. A 32-byte secret kept by this machine/process (against a weak or predictable OS source), and
//! 2. Everything bound to the seal: format, cipher suite, leaf purpose, epoch/policy revision,
//!    header identifiers, key/recipient/key-record commitment, Secret's purpose and binding,
//!    message/part framing, and the sealed plaintext chunk (against a repeated RNG source, such as
//!    a machine or VM restored twice from one snapshot).
//!
//! Both leaf sealing call sites ([`seal_part`] and [`seal_part_in_place`]) live here and accept
//! ONLY `&mut HedgedRng`, so an unhedged seal cannot be constructed outside this module.

#[cfg(test)]
mod tests;

use super::Secret32;
use core_base::fingerprint::{Id, Purpose};
use rand_core::TryCryptoRng;
use std::fmt;
use std::sync::OnceLock;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const HEDGE_DOMAIN: &[u8] = b"core-secret/hedge-v1";

/// Purpose for committing the sealing key and recipient parameters into the hedge.
pub(crate) const PURPOSE_HEDGE_KEY: Purpose = Purpose::new("secret.hedge_key");
/// Purpose for deriving one seal part's 32-byte hedged generator seed.
pub(crate) const PURPOSE_HEDGE_SEED: Purpose = Purpose::new("secret.hedge_seed");
/// Purpose for counter-mode expansion of one 32-byte block from a hedged seed.
pub(crate) const PURPOSE_HEDGE_BLOCK: Purpose = Purpose::new("secret.hedge_block");

/// Stack capacity for [`HedgedRng::from_draw`] slice assembly so common seals never heap-allocate.
const STACK_PARTS_CAP: usize = 32;

/// Computes a domain-separated, length-prefixed BLAKE3 digest via [`Id::of_secret`] and keeps the
/// resulting 32 bytes in zero-on-drop storage.
#[inline]
fn hash_secret(purpose: Purpose, parts: &[&[u8]]) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(*Id::of_secret(purpose, parts).as_bytes())
}

/// The 32-byte machine/process secret initialized once from the OS CSPRNG.
///
/// Fails closed if the OS source gives no bytes. Static storage is reclaimed at process exit;
/// every per-seal [`HedgedRng`] and temporary draw/digest buffer is wiped immediately on drop.
static MACHINE_SECRET: OnceLock<Option<Secret32>> = OnceLock::new();

pub(crate) fn machine_secret() -> Result<&'static [u8; 32], leaf_crypto::Error> {
    MACHINE_SECRET
        .get_or_init(|| {
            let mut secret = Secret32([0u8; 32]);
            getrandom::fill(&mut secret.0).ok().map(|()| secret)
        })
        .as_ref()
        .map(|secret| &secret.0)
        .ok_or(leaf_crypto::Error::Rng)
}

/// The raw operating-system entropy source fed ONLY into [`HedgedRng`] (or key generation in a
/// deposit). Never passed directly into `leaf_crypto::seal*`.
pub(crate) struct SystemSource;

pub(crate) fn os_source() -> SystemSource {
    SystemSource
}

impl rand_core::TryRng for SystemSource {
    type Error = leaf_crypto::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = Zeroizing::new([0u8; 4]);
        self.try_fill_bytes(&mut *bytes)?;
        Ok(u32::from_le_bytes(*bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = Zeroizing::new([0u8; 8]);
        self.try_fill_bytes(&mut *bytes)?;
        Ok(u64::from_le_bytes(*bytes))
    }

    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), Self::Error> {
        getrandom::fill(bytes).map_err(|_| leaf_crypto::Error::Rng)
    }
}

impl TryCryptoRng for SystemSource {}

/// Draws 32 fresh bytes from `source` into wiped storage, failing closed on any RNG error.
pub(crate) fn draw_raw(
    source: &mut (impl TryCryptoRng + ?Sized),
) -> Result<Zeroizing<[u8; 32]>, leaf_crypto::Error> {
    let mut draw = Zeroizing::new([0u8; 32]);
    source
        .try_fill_bytes(&mut *draw)
        .map_err(|_| leaf_crypto::Error::Rng)?;
    Ok(draw)
}

/// Domain-separated commitment to a seal's key and recipient/key-record parameters, computed once
/// per seal and wiped on drop.
#[derive(Zeroize, ZeroizeOnDrop)]
pub(crate) struct KeyContext {
    digest: [u8; 32],
}

impl KeyContext {
    /// Commits a 32-byte symmetric sealing key (KEK / machine key / file key / wrapping key).
    pub(crate) fn symmetric(key: &[u8; 32]) -> Self {
        let digest = hash_secret(PURPOSE_HEDGE_KEY, &[&[1], key]);
        Self { digest: *digest }
    }

    /// Commits a `0x0101` hybrid public key and its KEM suite.
    pub(crate) fn hybrid(
        recipient: &leaf_crypto::HybridPublicKey,
        kem_suite: leaf_crypto::SuiteId,
    ) -> Self {
        let suite = kem_suite.0.to_be_bytes();
        let recipient_bytes = recipient.to_bytes();
        let digest = hash_secret(PURPOSE_HEDGE_KEY, &[&[2], &suite, &recipient_bytes]);
        Self { digest: *digest }
    }

    /// Commits a multi-part list capsule class and every part's `(algorithm, public_key, key_record)`.
    pub(crate) fn parts(
        class: leaf_crypto::CapsuleClass,
        recipients: &[leaf_crypto::PartRecipient<'_>],
    ) -> Self {
        let class_byte = [class as u8];
        let count = (recipients.len() as u64).to_be_bytes();
        let alg_ids: Vec<[u8; 2]> = recipients
            .iter()
            .map(|r| r.part.facts.id.0.to_be_bytes())
            .collect();
        let mut parts: Vec<&[u8]> = Vec::with_capacity(3 + recipients.len() * 3);
        parts.push(&[3]);
        parts.push(&class_byte);
        parts.push(&count);
        for (r, alg_id) in recipients.iter().zip(&alg_ids) {
            parts.push(alg_id);
            parts.push(r.public_key);
            parts.push(&r.key_record);
        }
        let digest = hash_secret(PURPOSE_HEDGE_KEY, &parts);
        Self { digest: *digest }
    }

    /// Commits any [`leaf_crypto::SealKey`] via its publicly inspectable parameters.
    ///
    /// Symmetric seals pass the raw 32-byte key directly through [`KeyContext::symmetric`] so the
    /// key bytes themselves are mixed into the hedge without exposing `leaf_crypto::Kek`.
    pub(crate) fn of(key: &leaf_crypto::SealKey<'_>) -> Self {
        match key {
            leaf_crypto::SealKey::Hybrid {
                recipient,
                kem_suite,
            } => Self::hybrid(recipient, *kem_suite),
            leaf_crypto::SealKey::Parts { class, recipients } => Self::parts(*class, recipients),
            leaf_crypto::SealKey::SymmetricKek(_) => Self {
                digest: *hash_secret(PURPOSE_HEDGE_KEY, &[&[1]]),
            },
            leaf_crypto::SealKey::DeviceKeystore(_) => Self {
                digest: *hash_secret(PURPOSE_HEDGE_KEY, &[&[4]]),
            },
            leaf_crypto::SealKey::Passkey(_) => Self {
                digest: *hash_secret(PURPOSE_HEDGE_KEY, &[&[5]]),
            },
            leaf_crypto::SealKey::ShamirRecovery {
                threshold,
                shares,
                share_set_id,
                ..
            } => {
                let params = [*threshold, *shares];
                Self {
                    digest: *hash_secret(PURPOSE_HEDGE_KEY, &[&[6], &params, share_set_id]),
                }
            }
            leaf_crypto::SealKey::Passphrase { cost, .. } => {
                let m = cost.m_kib.to_be_bytes();
                let t = cost.t.to_be_bytes();
                let p = [cost.p];
                Self {
                    digest: *hash_secret(PURPOSE_HEDGE_KEY, &[&[7], &m, &t, &p]),
                }
            }
        }
    }

    fn as_bytes(&self) -> &[u8; 32] {
        &self.digest
    }
}

/// Every bound field and payload slice mixed into one part's [`HedgedRng`].
pub(crate) struct PartContext<'a> {
    pub(crate) params: &'a leaf_crypto::SealParams<'a>,
    pub(crate) key: &'a KeyContext,
    pub(crate) purpose: Purpose,
    pub(crate) binding: &'a [u8],
    pub(crate) plain_len: usize,
    pub(crate) part_index: usize,
    pub(crate) part_count: usize,
    /// Empty for part 0 (which draws `seal_id` from this generator); the 16-byte `seal_id` for
    /// every subsequent part (`part_index >= 1`).
    pub(crate) seal_id: &'a [u8],
    /// The plaintext of this part (the whole plaintext for any 1-part seal <= `MAX_PLAINTEXT_LEN`).
    pub(crate) chunk: &'a [u8],
}

/// Hedged pseudorandom generator for sealing: one 32-byte seed expanded in counter mode with
/// domain-separated BLAKE3, wiped on drop.
#[derive(Zeroize, ZeroizeOnDrop)]
pub(crate) struct HedgedRng {
    seed: [u8; 32],
    counter: u64,
}

impl fmt::Debug for HedgedRng {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HedgedRng(..)")
    }
}

impl HedgedRng {
    /// Deterministic hedged generator from an explicit 32-byte draw, explicit 32-byte machine
    /// secret, and domain-separated, length-prefixed bound inputs (`what`).
    pub(crate) fn from_draw(draw: [u8; 32], machine_secret: &[u8; 32], what: &[&[u8]]) -> Self {
        let draw = Zeroizing::new(draw);
        let total = 3 + what.len();
        let seed = if total <= STACK_PARTS_CAP {
            let mut parts: [&[u8]; STACK_PARTS_CAP] = [&[]; STACK_PARTS_CAP];
            parts[0] = HEDGE_DOMAIN;
            parts[1] = &draw[..];
            parts[2] = machine_secret;
            parts[3..total].copy_from_slice(what);
            hash_secret(PURPOSE_HEDGE_SEED, &parts[..total])
        } else {
            let mut parts = Vec::with_capacity(total);
            parts.push(HEDGE_DOMAIN);
            parts.push(&draw[..]);
            parts.push(machine_secret);
            parts.extend_from_slice(what);
            hash_secret(PURPOSE_HEDGE_SEED, &parts)
        };
        Self {
            seed: *seed,
            counter: 0,
        }
    }

    /// Builds a [`HedgedRng`] for one envelope part from an already-drawn 32-byte system draw and
    /// an explicit machine secret.
    pub(crate) fn for_part_from_draw(
        draw: [u8; 32],
        machine_secret: &[u8; 32],
        ctx: &PartContext<'_>,
    ) -> Self {
        let format = [super::ENVELOPE_FORMAT];
        let suite = ctx.params.suite.0.to_be_bytes();
        let leaf_purpose = (ctx.params.purpose as u16).to_be_bytes();
        let epoch = ctx.params.epoch.to_be_bytes();
        let plain_len = (ctx.plain_len as u64).to_be_bytes();
        let part_index = (ctx.part_index as u64).to_be_bytes();
        let part_count = (ctx.part_count as u64).to_be_bytes();
        let what: [&[u8]; 15] = [
            &format,
            &suite,
            &leaf_purpose,
            &epoch,
            ctx.params.key_id,
            ctx.params.recipient,
            ctx.params.vault_id,
            ctx.key.as_bytes(),
            ctx.purpose.as_str().as_bytes(),
            ctx.binding,
            &plain_len,
            &part_index,
            &part_count,
            ctx.seal_id,
            ctx.chunk,
        ];
        Self::from_draw(draw, machine_secret, &what)
    }

    /// Draws 32 fresh bytes from `source` (failing closed on RNG error) and builds a [`HedgedRng`]
    /// for one envelope part using `machine_secret`.
    pub(crate) fn for_part_with_secret(
        source: &mut (impl TryCryptoRng + ?Sized),
        machine_secret: &[u8; 32],
        ctx: &PartContext<'_>,
    ) -> Result<Self, leaf_crypto::Error> {
        let draw = draw_raw(source)?;
        Ok(Self::for_part_from_draw(*draw, machine_secret, ctx))
    }
}

impl rand_core::TryRng for HedgedRng {
    type Error = leaf_crypto::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = Zeroizing::new([0u8; 4]);
        self.try_fill_bytes(&mut *bytes)?;
        Ok(u32::from_le_bytes(*bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = Zeroizing::new([0u8; 8]);
        self.try_fill_bytes(&mut *bytes)?;
        Ok(u64::from_le_bytes(*bytes))
    }

    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), Self::Error> {
        for chunk in out.chunks_mut(32) {
            self.counter = self.counter.checked_add(1).ok_or(leaf_crypto::Error::Rng)?;
            let counter_bytes = self.counter.to_be_bytes();
            let block = hash_secret(PURPOSE_HEDGE_BLOCK, &[&self.seed, &counter_bytes]);
            chunk.copy_from_slice(&block[..chunk.len()]);
        }
        Ok(())
    }
}

impl TryCryptoRng for HedgedRng {}

/// The ONE call site in `core-secret` for `leaf_crypto::seal_with_aad`: accepts ONLY a
/// [`HedgedRng`].
pub(crate) fn seal_part(
    params: &leaf_crypto::SealParams<'_>,
    key: leaf_crypto::SealKey<'_>,
    plaintext: &[u8],
    aad: &[u8],
    rng: &mut HedgedRng,
) -> Result<leaf_crypto::Envelope, leaf_crypto::Error> {
    leaf_crypto::seal_with_aad(params, key, plaintext, aad, rng)
}

/// The ONE call site in `core-secret` for `leaf_crypto::Envelope::seal_with_aad_in_place`:
/// accepts ONLY a [`HedgedRng`].
pub(crate) fn seal_part_in_place(
    params: &leaf_crypto::SealParams<'_>,
    key: leaf_crypto::SealKey<'_>,
    plaintext: Vec<u8>,
    aad: &[u8],
    rng: &mut HedgedRng,
) -> Result<leaf_crypto::Envelope, leaf_crypto::Error> {
    leaf_crypto::Envelope::seal_with_aad_in_place(params, key, plaintext, aad, rng)
}
