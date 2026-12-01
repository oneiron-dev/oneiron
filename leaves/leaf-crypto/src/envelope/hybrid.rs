// PORTED FROM crates/oneiron-crypto/src/envelope/hybrid.rs @ fc850abbb26
//! The `kem-x25519-mlkem1024-v1` capsule: ML-KEM-1024 (FIPS 203) and X25519
//! (RFC 7748) combined with the UniversalCombiner of draft-irtf-cfrg-hybrid-kems-12
//! (section 5.1.3), instantiated with SHA3-256 over the nominal-group framework:
//!
//! `W = SHA3-256(ss_M || ss_X || ct_M || ct_X || ek_M || pk_X || LABEL)`
//!
//! Every input has a fixed length. `W` is then the wrap secret of the envelope key
//! schedule, whose HKDF info carries the full header (recipient, vault id, purpose,
//! both suites, epoch, both encapsulations). The sender is anonymous (as in HPKE base
//! mode); origin authentication comes only from a signature record.

use rand_core::TryCryptoRng;
use sha3::{Digest, Sha3_256};
use zeroize::Zeroizing;

use crate::catalogue::{
    ML_KEM_1024_WIPE, ml_kem_decapsulate, ml_kem_encapsulate, x25519_exchange,
};
use crate::error::{Error, Result};
use crate::keys::{
    HybridPublicKey, HybridSecretKey, MLKEM1024_CIPHERTEXT_LEN, X25519_ENCAPSULATION_LEN, fill,
};
use crate::stack_wipe::WipeBelowOnDrop;

const LABEL: &[u8] = b"oneiron-crypto/kem-x25519-mlkem1024-v1";

pub(super) struct Encapsulation {
    pub(super) x25519_ephemeral: [u8; X25519_ENCAPSULATION_LEN],
    pub(super) mlkem_ciphertext: Box<[u8; MLKEM1024_CIPHERTEXT_LEN]>,
}

/// Stack bytes wiped after the pair's two steps and its combine, on every path: the
/// wipe of the deeper step's row, ML-KEM-1024's. Measured by stack painting
/// (`hybrid::tests`, x86_64 Linux, rustc 1.96, 2026-12-02): the seal and the open
/// reached 143,256 bytes below their caller with this crate at `opt-level` 0 and
/// 42,768 at 1, inside the row's 256 KB of a dev build.
const PAIR_STACK_WIPE: usize = ML_KEM_1024_WIPE;

/// Sender side. Refuses a recipient X25519 key that yields a non-contributory result.
/// The wrap secret is written into `wrap_secret`, storage the caller holds on the
/// heap and wipes when it is dropped; on a refusal nothing is written there. On
/// every path the stack the two steps and the combine ran on is then wiped here, to
/// [`PAIR_STACK_WIPE`] bytes: the draws, both parts' secrets and what the providers
/// left of them. A refused seal returns before the key schedule and its wipe, so
/// the pair does not lean on it. The wipe is on a guard, so a draw that unwinds does
/// not skip it. Best effort, as every stack wipe: register copies and spills in
/// this frame are not reached.
pub(super) fn encapsulate<R: TryCryptoRng + ?Sized>(
    recipient: &HybridPublicKey,
    rng: &mut R,
    wrap_secret: &mut [u8; 32],
) -> Result<Encapsulation> {
    let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<PAIR_STACK_WIPE>);
    encapsulate_inner(recipient, rng, wrap_secret)
}

/// Out of line, so its frames sit below [`encapsulate`]'s and the wipe after it covers them.
#[inline(never)]
fn encapsulate_inner<R: TryCryptoRng + ?Sized>(
    recipient: &HybridPublicKey,
    rng: &mut R,
    wrap_secret: &mut [u8; 32],
) -> Result<Encapsulation> {
    let mut m = Zeroizing::new([0u8; 32]);
    let mut ephemeral = Zeroizing::new([0u8; 32]);
    fill(rng, &mut *m)?;
    fill(rng, &mut *ephemeral)?;

    // FIPS 203 ML-KEM.Encaps: `m` drawn above from the caller's CSPRNG, exactly as the
    // crate's own `encapsulate_with_rng` does, so an RNG failure stays an error.
    let (ct_m, ss_m) = ml_kem_encapsulate(recipient.mlkem(), &m);
    let ephemeral = x25519_dalek::StaticSecret::from(*ephemeral);
    let ct_x = x25519_dalek::PublicKey::from(&ephemeral).to_bytes();
    let ss_x = x25519_exchange(&ephemeral, recipient.x25519()).ok_or(Error::KemKeyRejected)?;
    let mut mlkem_ciphertext = Box::new([0u8; MLKEM1024_CIPHERTEXT_LEN]);
    mlkem_ciphertext.copy_from_slice(ct_m.as_slice());
    combine(
        &ss_m[..],
        ss_x.as_bytes(),
        &mlkem_ciphertext,
        &ct_x,
        recipient,
        wrap_secret,
    );
    Ok(Encapsulation {
        x25519_ephemeral: ct_x,
        mlkem_ciphertext,
    })
}

/// Recipient side. The public keys bound into the combiner come from the recipient's
/// own key, never from the wire. ML-KEM decapsulation rejects implicitly, so a
/// tampered ciphertext only shows up as a failed AEAD open. The wrap secret is
/// written into `wrap_secret` and the stack is wiped on every path, as in
/// [`encapsulate`].
pub(super) fn decapsulate(
    key: &HybridSecretKey,
    x25519_ephemeral: &[u8; X25519_ENCAPSULATION_LEN],
    mlkem_ciphertext: &[u8; MLKEM1024_CIPHERTEXT_LEN],
    wrap_secret: &mut [u8; 32],
) -> Result<()> {
    let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<PAIR_STACK_WIPE>);
    decapsulate_inner(key, x25519_ephemeral, mlkem_ciphertext, wrap_secret)
}

/// Out of line, so its frames sit below [`decapsulate`]'s and the wipe after it covers them.
#[inline(never)]
fn decapsulate_inner(
    key: &HybridSecretKey,
    x25519_ephemeral: &[u8; X25519_ENCAPSULATION_LEN],
    mlkem_ciphertext: &[u8; MLKEM1024_CIPHERTEXT_LEN],
    wrap_secret: &mut [u8; 32],
) -> Result<()> {
    let ss_m = ml_kem_decapsulate(key.mlkem(), mlkem_ciphertext)?;
    let ephemeral = x25519_dalek::PublicKey::from(*x25519_ephemeral);
    let ss_x = x25519_exchange(key.x25519(), &ephemeral).ok_or(Error::OpenFailed)?;
    combine(
        &ss_m[..],
        ss_x.as_bytes(),
        mlkem_ciphertext,
        x25519_ephemeral,
        key.public_key(),
        wrap_secret,
    );
    Ok(())
}

/// Writes `W` into `wrap_secret`, the caller's wiped storage. The hash state, which
/// takes both parts' secrets, is held on the heap from before the first enters it;
/// it is finished in place and writes its digest there itself: no digest and no
/// secret array is returned by value, so there is no temporary to leave behind.
fn combine(
    ss_m: &[u8],
    ss_x: &[u8; 32],
    ct_m: &[u8; MLKEM1024_CIPHERTEXT_LEN],
    ct_x: &[u8; X25519_ENCAPSULATION_LEN],
    recipient: &HybridPublicKey,
    wrap_secret: &mut [u8; 32],
) {
    let mut hash = Box::new(Sha3_256::new());
    hash.update(ss_m);
    hash.update(ss_x);
    hash.update(ct_m);
    hash.update(ct_x);
    hash.update(recipient.mlkem_bytes());
    hash.update(recipient.x25519().as_bytes());
    hash.update(LABEL);
    hash.finalize_into_reset(wrap_secret.into());
}

#[cfg(test)]
mod tests;
