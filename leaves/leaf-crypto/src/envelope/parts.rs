//! Sealing to a list of parts and opening it: one loop over the list and one combine
//! (the adaptive switch, version 2, part 4, "The combiner for any number of parts").
//!
//! ```text
//! W = SHA3-256( F(LABEL) || F(count)
//!      || for every part, in the list's order:
//!           F(algorithm id) || F(the part's secret) || F(the part's encapsulation)
//!           || F(the recipient's key for the part)
//!      || F(class) || F(purpose) || F(vault id) || F(recipient id) || F(object epoch) )
//! ```
//!
//! where `F(x)` is the length of `x` in bytes as a big-endian `u64`, then `x`. The
//! count and the class are one byte; an algorithm id and the purpose are two bytes,
//! big-endian; the object epoch is eight. The recipient's key for a part is the
//! public key's bytes, or their SHA3-256 digest where the part's facts say so
//! ([`CombinerKey::Digest`]). `W` is then the wrap secret of the envelope's key
//! schedule, which is unchanged and whose HKDF info carries the whole canonical
//! header, every key record reference included.
//!
//! Every listed part is required: no list with fewer parts gives the same `W`. Every
//! part's step runs even when one fails, and the caller learns one word and never
//! which part. Exchange `0x0101` does not come here: it keeps its own combiner
//! (`hybrid`) and every byte it writes.
//!
//! NOT YET REVIEWED. The design asks for one outside review of this construction
//! (the order of the fields, an attacker who hands in capsules of his own making,
//! one key per algorithm in every list, how a shared-secret part is bound) before
//! any list but `0x0101` is written for real. Nothing calls this by default: a
//! capsule is written here only by a caller that itself hands `SealKey::Parts` to
//! `seal`, `seal_with_aad` or `seal_with_aad_into`.

use sha3::{Digest, Sha3_256};

use super::list::{check_count, check_order};
use super::{CapsuleClass, CapsuleList, CapsulePart, KEY_RECORD_REFERENCE_LEN, Purpose, WrapType};
use crate::catalogue::{Algorithm, AlgorithmFacts, CombinerKey, Draw};
use crate::error::{Error, Result};
use crate::keys::PartSecret;
use crate::stack_wipe::WipeBelowOnDrop;

/// The label and version of this construction: the first field of every transcript.
const LABEL: &[u8] = b"oneiron-crypto/kem-part-list-v1";
/// The label a part's rejection value is made under ([`rejection_value`]).
const REJECTION_LABEL: &[u8] = b"oneiron-crypto/kem-part-list-v1/rejection";

/// A part's rejection value (F4 of the combiner's review): `into.len()` bytes, the part's shared-secret size,
/// pseudorandom to anyone without the part's private key, made from it and the encapsulation by SHA3-256 in counter
/// mode. An open makes it at EVERY step, failing or not, and absorbs it in place of the part's secret when the step
/// failed explicitly: the transcript, the key schedule and the payload cipher then run as for any open.
pub(super) fn rejection_value(secret_key: &[u8], encapsulation: &[u8], into: &mut [u8]) {
    for (block, chunk) in into.chunks_mut(32).enumerate() {
        let mut hash = Sha3_256::new();
        for field in [REJECTION_LABEL, &[block as u8][..], secret_key, encapsulation] {
            hash.update((field.len() as u64).to_be_bytes());
            hash.update(field);
        }
        chunk.copy_from_slice(&hash.finalize()[..chunk.len()]);
    }
}

/// One part of a capsule as its sender has it. It can reach nothing but the part's
/// own step.
#[derive(Clone, Copy)]
pub struct PartRecipient<'a> {
    pub part: &'a Algorithm<'a>,
    /// The recipient's public key for the part, from its signed key record.
    pub public_key: &'a [u8],
    /// The first 16 bytes of the digest of that key record.
    pub key_record: [u8; KEY_RECORD_REFERENCE_LEN],
}

/// One part of a capsule as its recipient has it. It can reach nothing but the
/// part's own step.
#[derive(Clone, Copy)]
pub struct PartKey<'a> {
    pub part: &'a Algorithm<'a>,
    /// The recipient's private key for the part.
    pub secret_key: &'a PartSecret,
    /// The recipient's own public key for the part. The combiner binds it from
    /// here, never from the wire.
    pub public_key: &'a [u8],
}

/// What a capsule's secret is bound to beside its parts: the fields of the header
/// that say what the capsule is and whose it is.
pub(super) struct Bound<'a> {
    pub(super) class: CapsuleClass,
    pub(super) purpose: Purpose,
    pub(super) vault_id: &'a [u8],
    pub(super) recipient: &'a [u8],
    pub(super) epoch: u64,
}

/// The transcript of one combine. Every field goes in with its length before it, so
/// no two different sequences of fields give the same bytes. The hash state, which
/// takes every part's secret, is held on the heap from before the first secret
/// enters it, and is wiped there when the transcript is dropped: no frame of the
/// loop holds it, so no move of the transcript copies it.
struct Transcript(Box<Sha3_256>);

impl Transcript {
    fn start(count: usize) -> Self {
        let mut transcript = Self(Box::new(Sha3_256::new()));
        transcript.field(LABEL);
        transcript.field(&[u8::try_from(count).unwrap_or(u8::MAX)]);
        transcript
    }

    fn field(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_be_bytes());
        self.0.update(bytes);
    }

    /// One part, in the list's order.
    fn part(&mut self, facts: &AlgorithmFacts, secret: &[u8], encapsulation: &[u8], key: &[u8]) {
        self.field(&facts.id.0.to_be_bytes());
        self.field(secret);
        self.field(encapsulation);
        match facts.combiner_key {
            CombinerKey::Whole => self.field(key),
            CombinerKey::Digest => self.field(&Sha3_256::digest(key)),
        }
    }

    /// Writes the wrap secret into `wrap_secret`, the caller's wiped storage. The
    /// state is finished in place and writes its digest there itself: no digest and
    /// no secret array is returned by value, so there is no temporary to leave
    /// behind. The hash state is wiped when the transcript is dropped.
    fn finish(&mut self, bound: &Bound<'_>, wrap_secret: &mut [u8; 32]) {
        self.field(&[bound.class as u8]);
        self.field(&(bound.purpose as u16).to_be_bytes());
        self.field(bound.vault_id);
        self.field(bound.recipient);
        self.field(&bound.epoch.to_be_bytes());
        self.0.finalize_into_reset(wrap_secret.into());
    }
}

/// Stack bytes wiped after the loop and the combine, on every path. Measured by
/// stack painting (`parts::tests`, x86_64 Linux, rustc 1.96, 2026-12-02): the loop
/// and the combine reached 2,784 bytes below their caller with this crate at
/// `opt-level` 0, 1,775 at 1, 1,647 at 2 and 1,679 at 3, so 5 to 9 times that.
const COMBINE_STACK_WIPE: usize = 16 * 1024;

/// The one loop and the one combine, for the seal and for the open: `step` runs
/// part `i` and writes it into the transcript. Every step runs even when one
/// fails; there is no early exit. A failure is one word at the end, `refusal`
/// (or [`Error::Rng`] when a draw failed, which no part caused). The wrap secret
/// is written into `wrap_secret`, storage the caller holds on the heap and wipes
/// when it is dropped; on a failure nothing is written there, except where
/// `finish_on_refusal` (the open, F4): the transcript is finished all the same and
/// the answer is `Ok(true)`, the reject flag, for the caller to run the key schedule
/// and the cipher and then refuse. `Ok(false)`: every step held. On every path
/// the transcript, with every secret in it, is dropped and wiped, and then the
/// stack the loop, the combine and the steps ran on is wiped here, to
/// [`COMBINE_STACK_WIPE`] bytes: a refusal returns before the key schedule and
/// its wipe, so the combine does not lean on it. The wipe is on a guard, so a
/// step that unwinds does not skip it. A row's step wipes its own, deeper reach
/// itself. Best effort, as every stack wipe: register copies and spills in this
/// frame are not reached.
fn run(
    count: usize,
    bound: &Bound<'_>,
    refusal: Error,
    step: &mut dyn FnMut(usize, &mut Transcript) -> Result<()>,
    wrap_secret: &mut [u8; 32],
    finish_on_refusal: bool,
) -> Result<bool> {
    let _wipe = WipeBelowOnDrop(zeroize::zeroize_stack::<COMBINE_STACK_WIPE>);
    run_inner(count, bound, refusal, step, wrap_secret, finish_on_refusal)
}

/// Out of line, so its frames sit below [`run`]'s and the wipe after it covers them.
#[inline(never)]
fn run_inner(
    count: usize,
    bound: &Bound<'_>,
    refusal: Error,
    step: &mut dyn FnMut(usize, &mut Transcript) -> Result<()>,
    wrap_secret: &mut [u8; 32],
    finish_on_refusal: bool,
) -> Result<bool> {
    let mut transcript = Transcript::start(count);
    let (mut failed, mut draw_failed) = (false, false);
    for i in 0..count {
        if let Err(error) = step(i, &mut transcript) {
            failed = true;
            draw_failed |= error == Error::Rng;
        }
    }
    match (failed, draw_failed) {
        (true, true) => Err(Error::Rng),
        (true, false) if !finish_on_refusal => Err(refusal),
        (rejected, _) => {
            transcript.finish(bound, wrap_secret);
            Ok(rejected)
        }
    }
}

/// Seals to every part of `recipients`, in the order given: the capsule's list, and
/// the wrap secret written into `wrap_secret`. The list's law is checked before any step runs: 1 to 8 parts,
/// in rising order of algorithm id, none twice, and every part a row of the
/// catalogue ([`Error::UnknownAlgorithm`]; under the id of a row the row itself,
/// [`Error::PartNotTheRow`]). Parts given out of order are
/// refused, never sorted. Then every public key's length is judged against its
/// part's facts, still before any step: one of another length is
/// [`Error::KemKeyRejected`] and no part has used its key. A part's step that fails
/// (a public key its algorithm refuses) is the same word at the end.
pub(super) fn seal(
    recipients: &[PartRecipient<'_>],
    bound: &Bound<'_>,
    draw: &mut Draw<'_>,
    wrap_secret: &mut [u8; 32],
) -> Result<CapsuleList> {
    check_count(recipients.len())?;
    let mut before = None;
    for to in recipients {
        check_order(before.replace(to.part.facts.id), to.part.facts.id)?;
        to.part.require_the_row()?;
    }
    for to in recipients {
        let judged = to.part.facts.check_public_key(to.public_key.len());
        judged.map_err(|_| Error::KemKeyRejected)?;
    }
    let mut parts = Vec::with_capacity(recipients.len());
    run(
        recipients.len(),
        bound,
        Error::KemKeyRejected,
        &mut |i, transcript| {
            let to = &recipients[i];
            let sealed = to.part.encapsulate(to.public_key, draw)?;
            let secret = sealed.shared_secret.expose();
            transcript.part(&to.part.facts, secret, &sealed.encapsulation, to.public_key);
            parts.push(CapsulePart {
                algorithm: to.part.facts.id,
                key_record: to.key_record,
                encapsulation: sealed.encapsulation,
            });
            Ok(())
        },
        wrap_secret,
        false,
    )?;
    let class = bound.class;
    Ok(CapsuleList { class, parts })
}

/// Opens a capsule's list with the recipient's keys: the wrap secret, written into
/// `wrap_secret`. Before any key
/// is used, the capsule's stamped class must be the reader's (`bound.class`,
/// [`Error::ClassMismatch`]) and `keys` must be the list's parts, each once and in
/// the list's order ([`Error::WrongKeyForWrap`]): both are judged on what the header
/// says in the clear. A key's part must be a row of the catalogue
/// ([`Error::UnknownAlgorithm`]), and under the id of a row the row itself
/// ([`Error::PartNotTheRow`]): the code a wire id names is never replaced by a
/// caller's. A private key or a public key whose length is not its
/// part's is [`Error::OpenFailed`], still before any step, so no public key of
/// another size is hashed. Then every part's step runs. A step that fails explicitly
/// absorbs its part's [`rejection_value`] in place of its secret, chosen by a mask,
/// not a branch, and the open answers `Ok(true)`, the reject flag, with a wrap
/// secret written (F4): its caller runs the key schedule and the payload cipher as
/// for any open, then refuses with [`Error::OpenFailed`] and wipes any plaintext, the
/// same word a wrong key gives at the payload cipher. `Ok(false)`: every step held.
pub(super) fn open(
    list: &CapsuleList,
    keys: &[PartKey<'_>],
    bound: &Bound<'_>,
    wrap_secret: &mut [u8; 32],
) -> Result<bool> {
    list.require_class(bound.class)?;
    let ids = |keys: &[PartKey<'_>]| {
        let listed = list.parts.iter().map(|part| part.algorithm);
        listed.eq(keys.iter().map(|key| key.part.facts.id))
    };
    if !ids(keys) {
        return Err(Error::WrongKeyForWrap {
            wrap: WrapType::HybridCapsule,
        });
    }
    for key in keys {
        key.part.require_the_row()?;
    }
    for key in keys {
        let facts = &key.part.facts;
        let judged = facts.check_secret_key(key.secret_key.expose().len());
        let judged = judged.and(facts.check_public_key(key.public_key.len()));
        judged.map_err(|_| Error::OpenFailed)?;
    }
    run(
        keys.len(),
        bound,
        Error::OpenFailed,
        &mut |i, transcript| {
            let (key, part) = (&keys[i], &list.parts[i]);
            let facts = &key.part.facts;
            let opened = key.part.decapsulate(key.secret_key.expose(), &part.encapsulation);
            // Held on the heap and wiped there, as every part's secret is.
            let mut chosen = zeroize::Zeroizing::new(vec![0u8; facts.sizes.shared_secret]);
            rejection_value(key.secret_key.expose(), &part.encapsulation, &mut chosen);
            // The part's secret, or as many zero bytes where it failed: the mask below loads the same bytes of an
            // equally long buffer on both paths, and its flag is arithmetic, not a branch. The provider's own paths
            // (and the drop of its secret on success alone) are not judged equal here.
            let none = zeroize::Zeroizing::new(vec![0u8; chosen.len()]);
            let secret = opened.as_ref().ok().map(|secret| secret.expose()).filter(|secret| secret.len() == chosen.len()).unwrap_or(&none);
            let kept = core::hint::black_box(u8::from(opened.is_ok()).wrapping_neg());
            for (byte, from_the_part) in chosen.iter_mut().zip(secret.iter()) {
                *byte ^= kept & (*byte ^ from_the_part);
            }
            transcript.part(facts, &chosen, &part.encapsulation, key.public_key);
            opened.map(drop)
        },
        wrap_secret,
        true,
    )
}

#[cfg(test)]
mod key_lengths;
#[cfg(test)]
mod tests;
