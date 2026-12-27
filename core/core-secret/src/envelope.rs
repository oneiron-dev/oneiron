//! The one versioned format for sealed envelopes (step 2, seam 3 and choice 18).
//!
//! The format is the leaf's (`leaf-crypto`, the sealed envelope with its authenticated header, its
//! suite table and its strict parser); this module is the only place of the crate that calls the
//! leaf's seal and open. As stored: `format (1 byte) | seal id (16 bytes) | parts`, each part
//! `length (4 bytes, little endian) | one envelope of the leaf`. One part holds at most
//! [`leaf_crypto::MAX_PLAINTEXT_LEN`] bytes; a longer plain text is cut into parts here, so no
//! caller splits by hand. The leaf seals one part as one object and offers no seal of many parts,
//! so this is the one place of the workspace that cuts a plain text into parts.
//!
//! What binds an envelope to its use is the extra associated data: the stored id of `(format, seal
//! id, purpose, binding, part, parts)` under [`PURPOSE_ENVELOPE_FRAME`]. So an envelope opens only
//! for the purpose and the thing it was sealed for (a kept value's version, a piece of a Store
//! file, the keystore file), and a part cannot be moved, dropped or repeated. The seal id is drawn
//! once per seal, so a part of another seal made for the same purpose and thing does not open in
//! this one. Neither the purpose nor the binding is stored; the opener names both, and a wrong one
//! fails the tag.
//!
//! The sealing key never leaves this crate: [`seal_with`] and [`open_with`] are crate-private, so
//! only custody (the keystore, the file key) can seal or open. [`seal_for_machine`] seals for
//! another machine's receiving key (card T26); only that machine's keystore opens it.
//!
//! What a seal to a PUBLIC key is written under is the vault's crypto policy, read at every such
//! seal ([`seal_for`], the one place that seals to a public key): the list of its class, the
//! payload cipher, and the policy's revision as the object epoch. This module holds no cipher, no
//! exchange and no epoch of its own. A seal under a key of this machine uses no public key and is
//! written as revision 1 writes. An open of a capsule is handed the policy too: every part's point
//! (its list of parts, its object epoch) must stand under the policy's "read" or "leaving" for the
//! capsule's class ([`PolicyRead::reads`]), and is checked before any private key is derived.
//!
//! Two forms of capsule (the switch's design, part 3): today's pair `0x0101` (X25519, ML-KEM-1024,
//! no class byte), which revision 1 writes; and the list form, written where the policy writes any
//! other list of the catalogue's rows, through the leaf's one combiner, with the class byte and the
//! reference to the recipient's signed key record of each part. The policy names a list by its ids
//! alone, so the pair is ONE list, `0x0101`: this module never writes the pair in the list form and
//! its reader refuses a capsule that carries it so ([`is_opened_here`]). A capsule of one form never
//! opens as the other: each open admits the exchange of its own form alone.

use crate::inventory::{self, CapsuleContext, NamedRecord, OpenContext, Protects, Registered};
use rand_core::TryCryptoRng;
use crate::policy::{self, CapsuleClass, PolicyRead, SealUnder, WaitsFor};
use crate::{AlgorithmId, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use std::fmt;

pub(crate) mod hedge;
pub(crate) mod stream;

/// The version byte of the envelope format. Format 2 is the leaf's envelope in parts under one seal
/// id (format 1 was the trial's bare nonce and ciphertext, which no vault ever stored).
pub const ENVELOPE_FORMAT: u8 = 2;

/// The length of the id drawn once per seal and authenticated in each of its parts.
const SEAL_ID_LEN: usize = 16;

/// The purpose under which an envelope's associated data is framed.
pub const PURPOSE_ENVELOPE_FRAME: Purpose = Purpose::new("secret.envelope_frame");

// CHOICE[leaf-header]: the leaf's header names a purpose of the old engine's closed list, a key id, a recipient and a vault. This crate binds by its own purpose and binding in the extra associated data, so every header carries the same three names and one purpose per way of wrapping.
const HEADER_NAME: &[u8] = b"core-secret";
const UNDER_A_KEY: leaf_crypto::Purpose = leaf_crypto::Purpose::CustodyCompartment;
const FOR_A_MACHINE: leaf_crypto::Purpose = leaf_crypto::Purpose::HomeHandoff;

/// A sealed envelope. It holds only ciphertext, so it may be stored in a row, shown by length, and
/// sent; nothing outside this crate can open it. In a binary form it writes itself as one binary.
#[derive(Clone, PartialEq, Eq)]
pub struct Envelope {
    bytes: Vec<u8>,
}

crate::codec::one_binary!(Envelope, "a sealed envelope", Envelope::as_bytes, Envelope::from_borrowed, judged_so_far);

impl Envelope {
    /// Reads an envelope from stored bytes. `None` when the bytes are of an unknown format, do not
    /// read as whole parts, each one envelope of the leaf, or hold a capsule this build does not
    /// open ([`is_opened_here`]). This is the one reader of the format (a stored form reads through
    /// it too), and a keystore opens only an `Envelope`: so what is refused here reaches no key.
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Envelope> {
        whole_parts(&bytes).map(|_| Envelope { bytes })
    }
    /// [`Envelope::from_bytes`] for bytes the caller only borrows (a stored form, a row's field): they are judged
    /// where they lie, and copied once, only after the reader took them. What is refused is never copied.
    pub fn from_borrowed(bytes: &[u8]) -> Option<Envelope> {
        whole_parts(bytes).map(|_| Envelope { bytes: bytes.to_vec() })
    }
    pub fn format(&self) -> u8 {
        self.bytes.first().copied().unwrap_or(0)
    }
    /// Asks `holds` of the point of every part (its list of parts, its object epoch) with the cipher of its
    /// payload: what the policy is asked before any key. The frames are walked on the borrowed bytes and each
    /// header is judged where it lies ([`leaf_crypto::HeaderRef`]): no ciphertext and no name is copied, and no list of
    /// frames or of points is made. The walk ends at the first point that does not hold. `None` when a part is
    /// no capsule (it was sealed under a key of a machine's own, and no private key opens it). It needs no key
    /// and opens nothing.
    pub(crate) fn every_capsule_point(&self, holds: &dyn Fn(&CapsulePoint) -> bool) -> Option<bool> {
        let mut any = false;
        for frame in frames(&self.bytes)?.1 {
            let seen = leaf_crypto::HeaderRef::parse_prefix(frame?).ok()?;
            seen.exchange?;
            if !holds(&CapsulePoint { list: seen.algorithms().collect(), epoch: seen.epoch, cipher: seen.suite }) {
                return Some(false);
            }
            any = true;
        }
        any.then_some(true)
    }
    /// The list of every part that is a capsule in the list form, in the order of the parts, each as the leaf's
    /// parser read its header (no ciphertext is copied). `None` where a part is not a capsule in the list form.
    pub(crate) fn capsule_lists(&self) -> Option<Vec<leaf_crypto::CapsuleList>> {
        frames(&self.bytes)?.1.map(|frame| match leaf_crypto::Header::parse_prefix(frame?).ok()?.0.wrap_params {
            leaf_crypto::WrapParams::Parts(list) => Some(list),
            _ => None,
        }).collect()
    }
    /// The class the capsule carries: `Some(None)` for a capsule of `0x0101` (it carries none), `Some(Some(class))`
    /// for one in the list form whose every part is stamped with that class; `None` where the parts disagree or a
    /// part is no capsule. It needs no key and opens nothing.
    pub(crate) fn stamped_class(&self) -> Option<Option<CapsuleClass>> {
        let mut stamped = None;
        for frame in frames(&self.bytes)?.1 {
            let seen = leaf_crypto::HeaderRef::parse_prefix(frame?).ok()?;
            seen.exchange?;
            if stamped.replace(seen.class()).is_some_and(|before| before != seen.class()) {
                return None;
            }
        }
        stamped
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Where a capsule stands for the policy: its list of parts, its object epoch, the cipher of its payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CapsulePoint {
    pub(crate) list: Vec<AlgorithmId>,
    pub(crate) epoch: u64,
    pub(crate) cipher: leaf_crypto::SuiteId,
}

impl fmt::Debug for Envelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Envelope(format {}, {} bytes)", self.format(), self.bytes.len())
    }
}

/// True when a part is one this build opens: no capsule at all (it was sealed under a key of this
/// machine), a capsule of the pair `0x0101`, or a capsule in the list form whose list the leaf's
/// parser admitted (every id a row of the catalogue, rising, none twice, 1 to 8 parts, each of its
/// row's length, a known class) and which is NOT the pair: the pair is written as `0x0101` alone, so
/// the same two parts in the list form are refused, never read as either. A capsule in any other
/// exchange is refused at the reader, before a keystore is asked for anything. The list here is the
/// first half of a capsule's point (list, object epoch): the reader takes every list this build
/// opens at every epoch, and the open of a capsule then asks the policy for the exact point
/// ([`PolicyRead::reads`]).
fn is_opened_here(seen: &leaf_crypto::HeaderRef<'_>) -> bool {
    let pair = || seen.algorithms().eq(leaf_crypto::KEM_X25519_MLKEM1024_V1_PARTS.iter().copied());
    seen.exchange.is_none_or(|exchange| match exchange {
        leaf_crypto::CapsuleList::EXCHANGE => !pair(),
        _ => leaf_crypto::parts_of(exchange).is_ok_and(|parts| policy::exchange_of(parts) == Some(exchange)) && pair(),
    })
}

/// The frames of a stored envelope after its format byte and its seal id, walked on the borrowed bytes: the ONE
/// reader of the framing (`length (4 bytes, little endian) | part`). Each whole frame is `Some(part)`; a frame
/// that is empty or cut short is one `None`, and ends the walk. Nothing is copied or collected.
#[derive(Clone)]
struct Frames<'a>(&'a [u8]);

impl<'a> Iterator for Frames<'a> {
    type Item = Option<&'a [u8]>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let whole = self.0.split_first_chunk::<4>().and_then(|(len, tail)| tail.split_at_checked(u32::from_le_bytes(*len) as usize)).filter(|(part, _)| !part.is_empty());
        self.0 = whole.map_or(&[], |(_, rest)| rest);
        Some(whole.map(|(part, _)| part))
    }
}

/// The seal id and the frames of a stored envelope, after its format byte is checked.
fn frames(sealed: &[u8]) -> Option<(&[u8; SEAL_ID_LEN], Frames<'_>)> {
    let (format, rest) = sealed.split_first()?;
    let (seal_id, rest) = (*format == ENVELOPE_FORMAT).then(|| rest.split_first_chunk::<SEAL_ID_LEN>())??;
    Some((seal_id, Frames(rest)))
}

/// The borrowed preflight of a stored envelope, run before any part is copied, collected or opened: every frame
/// is whole and is EXACTLY one envelope of the leaf (its header as the leaf judges a header on borrowed bytes,
/// [`leaf_crypto::HeaderRef`], and then its ciphertext to the frame's last byte) that this build opens
/// ([`is_opened_here`]). Gives the count of the parts, at least one. The verdict is the one the leaf's whole parse
/// of each part gives; nothing is allocated for it: no name, no header and no ciphertext is copied.
fn whole_parts(sealed: &[u8]) -> Option<usize> {
    let mut count = 0;
    for frame in frames(sealed)?.1 {
        let frame = frame?;
        let seen = leaf_crypto::HeaderRef::parse_prefix(frame).ok()?;
        if seen.envelope_len() != frame.len() || !is_opened_here(&seen) {
            return None;
        }
        count += 1;
    }
    (count > 0).then_some(count)
}

/// [`whole_parts`] for a stored envelope that arrives in pieces (its text form, a list of numbers): handed the
/// bytes read so far, of which the first `judged` were judged before (whole frames, or nothing), it judges the
/// next frame once that is whole. Gives the bytes now judged and the length the read may go on to before it asks
/// again (the end of the next frame's length, then of its header, then of the frame); `None` when the format byte or a whole frame
/// is refused, so nothing after a bad frame is read. A frame's header is judged when its bytes are read and again with the whole frame, as [`whole_parts`] judges it.
fn judged_so_far(sealed: &[u8], judged: usize) -> Option<(usize, usize)> {
    let at = judged.max(1 + SEAL_ID_LEN);
    if sealed.first().is_some_and(|format| *format != ENVELOPE_FORMAT) {
        return None;
    }
    let Some((len, frame)) = sealed.get(at..).and_then(|rest| rest.split_first_chunk::<4>()) else { return Some((judged, at + 4)) };
    // A frame that says a length no part can have is refused before a byte of it is read: a part is at most the
    // leaf's longest header, a ciphertext of its largest plaintext, and a tag.
    let len = u32::from_le_bytes(*len) as usize;
    let end = (at + 4).checked_add(len).filter(|_| len > 0 && len <= leaf_crypto::ONEV_HEADER_PREFIX_MAX + leaf_crypto::MAX_PLAINTEXT_LEN + leaf_crypto::TAG_LEN)?;
    // The header is judged once the bytes that always hold one are read, BEFORE the body past them is asked for:
    // a frame whose header the leaf refuses, that this build does not open, or that is not as long as it says,
    // ends the read there.
    let head = end.min(at + 4 + leaf_crypto::ONEV_HEADER_PREFIX_MAX);
    if sealed.len() < head {
        return Some((judged, head));
    }
    let seen = leaf_crypto::HeaderRef::parse_prefix(&frame[..sealed.len().min(end) - at - 4]).ok()?;
    if seen.envelope_len() != len || !is_opened_here(&seen) {
        return None;
    }
    Some(if sealed.len() < end { (judged, end) } else { (end, end + 4) })
}

fn associated_data(seal_id: &[u8; SEAL_ID_LEN], purpose: Purpose, binding: &[u8], part: usize, of: usize) -> [u8; 33] {
    let (part, of) = ((part as u64).to_le_bytes(), (of as u64).to_le_bytes());
    Id::of(PURPOSE_ENVELOPE_FRAME, &[&[ENVELOPE_FORMAT], seal_id, purpose.as_str().as_bytes(), binding, &part, &of]).to_stored()
}

/// The leaf's header of a part: the payload cipher and the object epoch are the caller's.
fn header(leaf_purpose: leaf_crypto::Purpose, cipher: leaf_crypto::SuiteId, epoch: u64) -> leaf_crypto::SealParams<'static> {
    leaf_crypto::SealParams { suite: cipher, purpose: leaf_purpose, epoch, key_id: HEADER_NAME, recipient: HEADER_NAME, vault_id: HEADER_NAME }
}

/// What is sealed under a key of this machine: no public key, so no policy; written as revision 1 writes.
fn under_a_key() -> leaf_crypto::SealParams<'static> {
    header(UNDER_A_KEY, policy::REVISION_1_PAYLOAD_CIPHER, policy::REVISION_1)
}

/// A draw handed in, as the generator the leaf's seal takes: every byte it gives comes from the draw.
pub(crate) struct DrawRng<'a, 'd>(pub(crate) &'a mut leaf_crypto::Draw<'d>);

impl rand_core::TryRng for DrawRng<'_, '_> {
    type Error = leaf_crypto::Error;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes).map(|()| u32::from_le_bytes(bytes))
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes).map(|()| u64::from_le_bytes(bytes))
    }
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), Self::Error> {
        (self.0)(bytes)
    }
}

impl TryCryptoRng for DrawRng<'_, '_> {}

/// Seals `plain` in parts of at most `part_len` bytes, each under the key `key_of` gives.
/// Every part hedges a fresh 32-byte draw from `rng` with the machine's kept secret, the seal's
/// bound fields, and the part's plaintext through [`hedge::HedgedRng`].
fn seal_parts<'k>(
    params: &leaf_crypto::SealParams<'_>,
    key_of: &dyn Fn() -> leaf_crypto::SealKey<'k>,
    purpose: Purpose,
    binding: &[u8],
    plain: &[u8],
    part_len: usize,
    rng: &mut (impl TryCryptoRng + ?Sized),
) -> Result<Envelope, leaf_crypto::Error> {
    seal_parts_with_secret(
        params,
        key_of,
        purpose,
        binding,
        plain,
        part_len,
        hedge::machine_secret()?,
        rng,
    )
}

/// [`seal_parts`] with an explicit kept machine secret (for deterministic replay proofs).
fn seal_parts_with_secret<'k>(
    params: &leaf_crypto::SealParams<'_>,
    key_of: &dyn Fn() -> leaf_crypto::SealKey<'k>,
    purpose: Purpose,
    binding: &[u8],
    plain: &[u8],
    part_len: usize,
    machine_secret: &[u8; 32],
    source: &mut (impl TryCryptoRng + ?Sized),
) -> Result<Envelope, leaf_crypto::Error> {
    let key_ctx = hedge::KeyContext::of(&key_of());
    seal_parts_with_context(
        params,
        &key_ctx,
        key_of,
        purpose,
        binding,
        plain,
        part_len,
        machine_secret,
        source,
    )
}

/// Inner implementation of [`seal_parts`] taking an already-computed [`hedge::KeyContext`].
#[allow(clippy::too_many_arguments)]
fn seal_parts_with_context<'k>(
    params: &leaf_crypto::SealParams<'_>,
    key_ctx: &hedge::KeyContext,
    key_of: &dyn Fn() -> leaf_crypto::SealKey<'k>,
    purpose: Purpose,
    binding: &[u8],
    plain: &[u8],
    part_len: usize,
    machine_secret: &[u8; 32],
    source: &mut (impl TryCryptoRng + ?Sized),
) -> Result<Envelope, leaf_crypto::Error> {
    let chunks: Vec<&[u8]> = if plain.is_empty() {
        vec![plain]
    } else {
        plain.chunks(part_len).collect()
    };
    let mut seal_id = [0u8; SEAL_ID_LEN];
    let mut bytes = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        let ctx = hedge::PartContext {
            params,
            key: key_ctx,
            purpose,
            binding,
            plain_len: plain.len(),
            part_index: i,
            part_count: chunks.len(),
            seal_id: if i == 0 { &[] } else { &seal_id[..] },
            chunk,
        };
        let mut rng = hedge::HedgedRng::for_part_with_secret(source, machine_secret, &ctx)?;
        if i == 0 {
            rand_core::TryRng::try_fill_bytes(&mut rng, &mut seal_id)?;
            bytes.push(ENVELOPE_FORMAT);
            bytes.extend_from_slice(&seal_id);
        }
        let aad = associated_data(&seal_id, purpose, binding, i, chunks.len());
        let part = hedge::seal_part(params, key_of(), chunk, &aad, &mut rng)?.to_bytes();
        let part_len = u32::try_from(part.len()).expect("a part is shorter than 4 GiB");
        bytes.extend_from_slice(&part_len.to_le_bytes());
        bytes.extend_from_slice(&part);
    }
    Ok(Envelope { bytes })
}

/// How the leaf's open of one part is asked: the part as the leaf parsed it, what the open holds it to, and the
/// extra associated data of its place in the seal. `None` opens nothing.
type OpenOne<'o> = &'o dyn Fn(&leaf_crypto::Envelope, &leaf_crypto::OpenPolicy<'_>, &[u8]) -> Option<zeroize::Zeroizing<Vec<u8>>>;

/// [`OpenOne`] with ONE key for every part: the key `key_of` gives, asked for each part.
fn with_key<'k>(key_of: &'k dyn Fn() -> Option<leaf_crypto::OpenKey<'k>>) -> impl Fn(&leaf_crypto::Envelope, &leaf_crypto::OpenPolicy<'_>, &[u8]) -> Option<zeroize::Zeroizing<Vec<u8>>> + 'k {
    move |part, policy, aad| key_of().and_then(|key| part.open_with_aad(key, policy, aad).ok())
}

/// Opens every part with `open`. The plain bytes stay in wiped storage on the way. `exchange` is the one exchange
/// of capsule this open admits, and `class` the class a part in the list form must carry (the leaf parses such a
/// part for an open only with its class; with `None`, a part in the list form is read for inspection and opens
/// nothing). BEFORE `open` is asked at all, the header of every part is held to what the open holds it to, by the
/// leaf's own key-free check ([`leaf_crypto::OpenPolicy::check_header`], the one its open runs first): a sealed
/// thing that the open would refuse for a header costs no key, so a supplier that derives its key derives none.
fn open_parts(leaf_purpose: leaf_crypto::Purpose, wrap: leaf_crypto::WrapType, exchange: leaf_crypto::SuiteId, class: Option<CapsuleClass>, open: OpenOne<'_>, purpose: Purpose, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let (of, (seal_id, parts)) = (whole_parts(sealed)?, frames(sealed)?);
    with_open_policy(leaf_purpose, wrap, exchange, |policy| {
        let stands = |part: &[u8]| leaf_crypto::Header::parse_prefix(part).is_ok_and(|(header, _)| policy.check_header(&header).is_ok());
        if !parts.clone().flatten().all(stands) {
            return None;
        }
        let parse = |part: &[u8]| class.map_or_else(|| leaf_crypto::Envelope::parse(part), |class| leaf_crypto::Envelope::parse_as_class(part, class, &[])).ok();
        // Sized once, so it never grows: a grown buffer leaves an unwiped copy behind.
        let mut plain = Vec::with_capacity(sealed.len());
        for (i, part) in parts.flatten().enumerate() {
            let aad = associated_data(seal_id, purpose, binding, i, of);
            let opened = parse(part).and_then(|e| open(&e, policy, &aad));
            match opened {
                Some(bytes) => plain.extend_from_slice(&bytes),
                None => {
                    wipe_vec(&mut plain);
                    return None;
                }
            }
        }
        Some(plain)
    })?
}

/// What the leaf's open of a part is held to, as ONE value: the check of every header before a key and the open
/// itself (both in [`open_parts`]) are handed the value made here. `exchange` is the ONE exchange it admits.
fn with_open_policy<R>(leaf_purpose: leaf_crypto::Purpose, wrap: leaf_crypto::WrapType, exchange: leaf_crypto::SuiteId, then: impl FnOnce(&leaf_crypto::OpenPolicy<'_>) -> R) -> Option<R> {
    Some(then(&leaf_crypto::OpenPolicy {
        purpose: leaf_purpose,
        vault_id: HEADER_NAME,
        recipient: HEADER_NAME,
        key_id: HEADER_NAME,
        wraps: &[wrap],
        aead_suites: &[policy::REVISION_1_PAYLOAD_CIPHER],
        kem_suites: &[exchange],
        min_epoch: policy::REVISION_1,
        argon2_max: leaf_crypto::Argon2Cost::RFC9106_SECOND,
    }))
}

/// Seals `plain` under `key` for `purpose` and `binding`.
pub(crate) fn seal_with(key: &[u8; 32], purpose: Purpose, binding: &[u8], plain: &[u8]) -> Envelope {
    seal_with_from(key, purpose, binding, plain, &mut hedge::os_source())
        .expect("sealing in memory under a whole key does not fail")
}

/// [`seal_with`] with every random byte from `rng`. It fails only when `rng` gives no bytes.
pub(crate) fn seal_with_from(key: &[u8; 32], purpose: Purpose, binding: &[u8], plain: &[u8], rng: &mut (impl TryCryptoRng + ?Sized)) -> Result<Envelope, leaf_crypto::Error> {
    let kek = leaf_crypto::Kek::from_bytes_ref(key);
    let key_ctx = hedge::KeyContext::symmetric(key);
    seal_parts_with_context(
        &under_a_key(),
        &key_ctx,
        &|| leaf_crypto::SealKey::SymmetricKek(&kek),
        purpose,
        binding,
        plain,
        leaf_crypto::MAX_PLAINTEXT_LEN,
        hedge::machine_secret()?,
        rng,
    )
}

/// Opens envelope bytes sealed under `key` for `purpose` and `binding`. `None` when the bytes were
/// changed, were sealed for another purpose, thing or key, or are of an unknown format.
pub(crate) fn open_with(key: &[u8; 32], purpose: Purpose, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let kek = leaf_crypto::Kek::from_bytes_ref(key);
    let key_of = || Some(leaf_crypto::OpenKey::SymmetricKek(&kek));
    open_parts(UNDER_A_KEY, leaf_crypto::WrapType::SymmetricKek, PAIR, None, &with_key(&key_of), purpose, binding, sealed)
}

/// Opens one part of an envelope sealed under `key`, held to what [`open_with`] holds each part to. `aad` is the
/// associated data of its place in the seal.
fn open_part(key: &leaf_crypto::Kek, part: &[u8], aad: &[u8]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let seen = leaf_crypto::HeaderRef::parse_prefix(part).ok()?;
    if seen.envelope_len() != part.len() || !is_opened_here(&seen) {
        return None;
    }
    let part = leaf_crypto::Envelope::parse(part).ok()?;
    with_open_policy(UNDER_A_KEY, leaf_crypto::WrapType::SymmetricKek, PAIR, |policy| {
        part.open_with_aad(leaf_crypto::OpenKey::SymmetricKek(key), policy, aad).ok()
    })?
}

/// A machine's public key to receive what is sealed for it (card T26; format 1: the docs' hybrid
/// key agreement, X25519 with ML-KEM-1024). Safe to store, show and send: it stands in the
/// machine's signed profile. In a binary form it writes itself as one binary.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReceivingKey {
    bytes: Vec<u8>,
}

// Read in pieces no further than the length the leaf gives the key.
crate::codec::one_binary!(ReceivingKey, "a machine's receiving key", ReceivingKey::as_bytes, ReceivingKey::from_bytes, |_: &[u8], _: usize| Some((0, leaf_crypto::HYBRID_PUBLIC_KEY_LEN)));

/// The purpose under which a receiving key's id is made.
pub const PURPOSE_RECEIVING_KEY: Purpose = Purpose::new("secret.receiving_key");

impl ReceivingKey {
    /// Reads a receiving key. `None` when the bytes are not a whole key of the suite.
    pub fn from_bytes(bytes: &[u8]) -> Option<ReceivingKey> {
        leaf_crypto::HybridPublicKey::from_bytes(bytes).ok().map(|_| ReceivingKey { bytes: bytes.to_vec() })
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    /// The id of this key, the same on every machine.
    pub fn id(&self) -> Id {
        Id::of(PURPOSE_RECEIVING_KEY, &[&self.bytes])
    }
    /// The public bytes of this key's two parts, each under its id of the catalogue, in the order a
    /// capsule of today's exchange carries its parts: X25519, then ML-KEM-1024. As stored, the key is
    /// the ML-KEM-1024 part and then the 32 bytes of the X25519 part (the leaf's hybrid public key).
    /// A key record of generation 1 states one of these parts (encryption switch version 2, piece 6).
    pub fn parts(&self) -> [(AlgorithmId, Vec<u8>); 2] {
        let ml_kem_len = leaf_crypto::facts_of(AlgorithmId::ML_KEM_1024).expect("ML-KEM-1024 is a row of the catalogue").sizes.public_key;
        let (ml_kem, x25519) = self.bytes.split_at(ml_kem_len);
        [(AlgorithmId::X25519, x25519.to_vec()), (AlgorithmId::ML_KEM_1024, ml_kem.to_vec())]
    }
    pub(crate) fn of(key: &leaf_crypto::HybridSecretKey) -> ReceivingKey {
        ReceivingKey { bytes: key.public_key().to_bytes() }
    }
}

impl fmt::Debug for ReceivingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ReceivingKey({})", self.id().short())
    }
}

/// What a seal to a public key answers: the capsule with its registration in the inventory, or why the seal
/// waits for the policy. There is no answer that holds a capsule and no registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sealing {
    Sealed(Registered),
    /// Nothing was sealed and nothing was kept. The work that asked stays owed as a wait of the
    /// kind [`policy::WAIT_SEAL_FOR_POLICY`] on the policy's key, and asks again.
    Waits(WaitsFor),
}

impl Sealing {
    /// The capsule with its registration; or, for a caller that cannot wait, the refusal that names the wait and the key.
    pub fn sealed(self) -> Result<Registered, Refusal> {
        match self {
            Sealing::Sealed(registered) => Ok(registered),
            Sealing::Waits(why) => {
                Err(Refusal::new(words::SEAL_WAITS_FOR_POLICY, format!("nothing was sealed to a public key: by the Setting {} the seal waits until {}", policy::KEY_CRYPTO_POLICY, why.until())))
            }
        }
    }
}

/// Seals the payload `plain` for the machine that holds `to`'s private half, for `purpose` and
/// `binding` (card T26, SE-10: what leaves a machine is sealed under a fresh key of its own, wrapped
/// for its reader; a file key never travels). The recipient is a machine of the same Owner, so the
/// capsule is of the class "between your machines", and it is registered as a payload sealed
/// directly to its recipient. No key of this machine is used: only
/// `Keystore::open_sealed_for_this_machine` on the receiving machine opens it.
pub fn seal_for_machine(policy: &PolicyRead, to: &ReceivingKey, purpose: Purpose, binding: &[u8], plain: &[u8]) -> Result<Sealing, Refusal> {
    seal_for(policy, &CapsuleContext::between_machines(Protects::Payload), to, purpose, binding, plain)
}

/// [`seal_for_machine`] with every random byte of the seal from the draw handed in (the host's), as [`seal_for_from`].
pub fn seal_for_machine_from(policy: &PolicyRead, to: &ReceivingKey, purpose: Purpose, binding: &[u8], plain: &[u8], draw: &mut leaf_crypto::Draw<'_>) -> Result<Sealing, Refusal> {
    seal_for_from(policy, &CapsuleContext::between_machines(Protects::Payload), to, purpose, binding, plain, draw)
}

/// The ONE place that seals to a public key. `policy` is the read of the vault's crypto policy
/// made for this seal. The capsule's class is worked out here and never handed in whole:
/// `context.by_role` is the class the recipient's role in its signed key record gives, and
/// `context.declared` what the purpose or a pack's declaration of the sealed format states
/// ([`policy::class_for_seal`]: a declaration that conflicts with the role refuses the seal). The capsule is written to the list the policy writes for the class, with
/// its payload cipher, at the policy's revision as the object epoch. Where the read is not settled
/// (or empty with the declared default), in a restored copy, or where this build cannot seal the
/// list, NOTHING is sealed and the answer is [`Sealing::Waits`]: never a capsule under another list.
///
/// Today's capsule carries no class, and every open takes the class from the one fixed mapping of
/// the capsule's purpose ([`policy::unstamped_class`]). A capsule whose class is not that one (a
/// recipient that is no machine of the Owner's, or a purpose that declares "kept for years") is
/// therefore not written in this form: the seal waits for the list form (`WaitsFor::NotBuilt`).
///
/// Every capsule made here is registered in the inventory as it is made: the answer holds the
/// capsule WITH its registration ([`Registered`]), which says what `context.protects` states and
/// what the seal itself knows. The caller stores both in one commit.
pub fn seal_for(policy: &PolicyRead, context: &CapsuleContext, to: &ReceivingKey, purpose: Purpose, binding: &[u8], plain: &[u8]) -> Result<Sealing, Refusal> {
    seal_registered_from(
        policy,
        context,
        to,
        purpose,
        binding,
        plain,
        true,
        &mut hedge::os_source(),
    )
}

/// A capsule registered as a wrap of a key holds that key: the commitment handed in is the one of the bytes
/// sealed. So no other plain is registered as a way to a key, and no key under another key's commitment.
fn must_wrap_its_key(context: &CapsuleContext, plain: &[u8]) -> Result<(), Refusal> {
    match context.protects {
        Protects::Key(key) | Protects::KeyInContainer(key) if <&[u8; 32]>::try_from(plain).ok().map(inventory::KeyCommitment::of) != Some(key) => {
            Err(Refusal::new(words::WRAP_NOT_OF_ITS_KEY, "the seal was told that it wraps a key, and the bytes it was handed are not that key of 32 bytes; nothing was sealed. A payload is sealed as a payload"))
        }
        _ => Ok(()),
    }
}

/// [`seal_for`] with every random byte of the seal from the draw handed in (the host's): the seal id and what
/// the leaf's seal draws. The same draw gives the same capsule. It reaches nothing that [`seal_for`] does not.
pub fn seal_for_from(policy: &PolicyRead, context: &CapsuleContext, to: &ReceivingKey, purpose: Purpose, binding: &[u8], plain: &[u8], draw: &mut leaf_crypto::Draw<'_>) -> Result<Sealing, Refusal> {
    seal_registered_from(policy, context, to, purpose, binding, plain, true, &mut DrawRng(draw))
}

/// The one body of every seal to a public key. The order is the promise: the class and the policy are resolved
/// FIRST ([`resolved`]), so a seal that waits has hashed no claimed key and parsed no recipient's key; then
/// [`seal_resolved`].
fn seal_registered_from(policy: &PolicyRead, context: &CapsuleContext, to: &ReceivingKey, purpose: Purpose, binding: &[u8], plain: &[u8], plain_is_the_key: bool, rng: &mut (impl TryCryptoRng + ?Sized)) -> Result<Sealing, Refusal> {
    match resolved(policy, context.by_role, context.declared, purpose)? {
        Ok(under) => seal_resolved(under, context, to, purpose, binding, plain, plain_is_the_key, rng),
        Err(why) => Ok(Sealing::Waits(why)),
    }
}

/// What a seal to a public key is written under: the policy's payload cipher and revision, the form of capsule
/// (`under.exchange`: the pair `0x0101`, or the list form) and the list of parts the policy writes for the class.
pub(crate) struct WrittenUnder {
    under: SealUnder,
    list: Vec<crate::AlgorithmId>,
}

/// What a capsule of `class` is written under. Where the policy writes the pair, its own answer
/// ([`PolicyRead::seal_under`]). That read answers `NotBuilt` for every other list, and only AFTER it found the read
/// settled and the policy standing by itself (each written list meets its class's rule, names no withdrawn
/// algorithm, and is read at the revision's own epoch); so on that answer alone the value is read again here, and
/// the list the class writes is sealed in the list form where the leaf can seal it: today's payload cipher, 1 to
/// 1 to 255 rows of the catalogue in rising order of id (one wire count byte). Anything else still waits (`NotBuilt`).
fn written_under(policy: &PolicyRead, class: CapsuleClass) -> Result<WrittenUnder, WaitsFor> {
    match policy.seal_under(class) {
        Ok(under) => return Ok(WrittenUnder { under, list: leaf_crypto::parts_of(under.exchange).map_err(|_| WaitsFor::NotBuilt)?.to_vec() }),
        Err(WaitsFor::NotBuilt) => {}
        Err(why) => return Err(why),
    }
    let read = policy::Policy::read(&policy.value, &crate::rule::catalogue_facts()).map_err(|_| WaitsFor::Unreadable)?;
    let list = read.class(class).written.clone();
    let rising = list.windows(2).all(|pair| pair[0] < pair[1]);
    let sealable = read.payload_cipher.written == policy::REVISION_1_PAYLOAD_CIPHER
        && (1..=usize::from(u8::MAX)).contains(&list.len())
        && rising
        && policy::exchange_of(&list).is_none()
        && list.iter().all(|id| leaf_crypto::algorithm(*id).is_ok());
    let under = SealUnder { cipher: read.payload_cipher.written, exchange: leaf_crypto::CapsuleList::EXCHANGE, epoch: read.revision };
    sealable.then_some(WrittenUnder { under, list }).ok_or(WaitsFor::NotBuilt)
}

/// The first step of every seal to a public key, asked ONCE per seal: the capsule's class and what the policy
/// writes for it. `Ok(Err(why))` where the seal waits; nothing was hashed, parsed or sealed for this answer. A
/// capsule of the pair carries no class, so the pair is written only for the class of its purpose
/// ([`policy::unstamped_class`]); for any other class the seal waits (`NotBuilt`) until the policy writes a list
/// in the list form, which carries its class.
pub(crate) fn resolved(policy: &PolicyRead, by_role: CapsuleClass, declared: Option<CapsuleClass>, purpose: Purpose) -> Result<Result<(CapsuleClass, WrittenUnder), WaitsFor>, Refusal> {
    let class = policy::class_for_seal(by_role, declared).ok_or_else(|| {
        Refusal::new(words::DECLARED_CLASS_CONFLICTS, "the class declared for this sealed format is neither the class the recipient's role gives nor the raise to \"kept for years\"; nothing was sealed. Declare the role's class, \"kept for years\", or none")
    })?;
    Ok(written_under(policy, class).and_then(|written| match written.under.exchange {
        leaf_crypto::CapsuleList::EXCHANGE => Ok((class, written)),
        _ if class != policy::unstamped_class(purpose) => Err(WaitsFor::NotBuilt),
        _ => Ok((class, written)),
    }))
}

/// The rest of every seal to a public key, after [`resolved`] answered what it is written under: the commitment
/// is checked against the bytes (`plain_is_the_key`: the plain is the key itself that `context.protects` commits
/// to), the recipient's key is read and the key records are judged; the seal is the last step. Without
/// `plain_is_the_key` it is for a typed entry of this crate that made the commitment itself from the key it
/// wraps, where the bytes sealed are a form of that key and not the key (a world key split by its pad): no caller
/// outside the crate reaches that.
///
/// In the list form every part is sealed to the recipient's ACTIVE key record of its algorithm, and the capsule
/// carries each record's reference ([`list_form_waits`]): where no state of records is handed, or the slot holds no
/// active record of an algorithm of the list, the seal WAITS as for a list this build cannot seal (`NotBuilt`):
/// nothing is sealed, nothing is hashed, and the work stays owed. A state that answers records that contradict the
/// list or the key is refused with `secret.key_records_not_one_active_set`, as for the pair.
pub(crate) fn seal_resolved((class, written): (CapsuleClass, WrittenUnder), context: &CapsuleContext, to: &ReceivingKey, purpose: Purpose, binding: &[u8], plain: &[u8], plain_is_the_key: bool, rng: &mut (impl TryCryptoRng + ?Sized)) -> Result<Sealing, Refusal> {
    if list_form_waits(&written, context) {
        return Ok(Sealing::Waits(WaitsFor::NotBuilt));
    }
    if plain_is_the_key {
        must_wrap_its_key(context, plain)?;
    }
    let unreadable = |_| Refusal::new(words::RECEIVING_KEY_UNREADABLE, "the receiving key, or the public key a key record states for a part, is not a whole key of its algorithm; nothing was sealed");
    let recipient = leaf_crypto::HybridPublicKey::from_bytes(&to.bytes).map_err(unreadable)?;
    let WrittenUnder { under, list } = written;
    let key_records = inventory::key_records_of(context, &list, to)?;
    let header = header(FOR_A_MACHINE, under.cipher, under.epoch);
    let capsule = if under.exchange == leaf_crypto::CapsuleList::EXCHANGE {
        let rows = list.iter().map(|id| leaf_crypto::algorithm(*id)).collect::<Result<Vec<_>, _>>().map_err(unreadable)?;
        let recipients: Vec<leaf_crypto::PartRecipient<'_>> = rows.iter().zip(&key_records).map(|(part, record)| leaf_crypto::PartRecipient { part, public_key: &record.public, key_record: inventory::key_record_reference(&record.id) }).collect();
        seal_parts(&header, &|| leaf_crypto::SealKey::Parts { class, recipients: &recipients }, purpose, binding, plain, leaf_crypto::MAX_PLAINTEXT_LEN, rng)
    } else {
        seal_parts(&header, &|| leaf_crypto::SealKey::Hybrid { recipient: &recipient, kem_suite: under.exchange }, purpose, binding, plain, leaf_crypto::MAX_PLAINTEXT_LEN, rng)
    }
    .map_err(unreadable)?;
    let ids = key_records.into_iter().map(|record| record.id).collect();
    Ok(Sealing::Sealed(inventory::register(capsule, context, class, &under, &list, ids, to, purpose, binding)))
}

/// True when a seal in the list form cannot name a record for every part yet: no state of key records is handed (a
/// door that hands none, such as [`seal_for_machine`]), or the slot the caller names holds no ACTIVE record of an
/// algorithm of the list (a key of that algorithm is staged, or not made). It reads ids and algorithms alone. A
/// state handed with no slot named does not wait: [`inventory::key_records_of`] refuses it.
fn list_form_waits(written: &WrittenUnder, context: &CapsuleContext) -> bool {
    if written.under.exchange != leaf_crypto::CapsuleList::EXCHANGE {
        return false;
    }
    let Some(holder) = context.key_records else { return true };
    let Some((recipient, purpose)) = context.expected_slot else { return false };
    let active = holder.active_set(recipient, purpose);
    written.list.iter().any(|algorithm| !active.iter().any(|record| record.algorithm == *algorithm))
}

/// Opens what [`seal_for_machine`] sealed for the machine whose receiving key `key_of` gives. `key_of` is asked
/// only after every header passed ([`open_parts`]), so a caller that derives the key there derives none for a
/// capsule refused for its header; `None` from it opens nothing.
pub(crate) fn open_for_machine<'k>(key_of: &dyn Fn() -> Option<&'k leaf_crypto::HybridSecretKey>, purpose: Purpose, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let key_of = || key_of().map(leaf_crypto::OpenKey::Hybrid);
    open_parts(FOR_A_MACHINE, leaf_crypto::WrapType::HybridCapsule, PAIR, None, &with_key(&key_of), purpose, binding, sealed)
}

/// The exchange of today's pair: what every open but the list form's admits.
const PAIR: leaf_crypto::SuiteId = leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1;

/// The private half of one part as an open of the list form takes it: the part's row, the key record's public bytes.
pub(crate) struct PartToOpen {
    pub(crate) part: &'static leaf_crypto::Algorithm<'static>,
    pub(crate) public: Vec<u8>,
    pub(crate) secret: leaf_crypto::PartSecret,
}

/// Judges every part of the capsule in the list form `list` with NO key: its reference names ONE record of the slot
/// `context` expects ([`KeyRecordsToOpen`](crate::KeyRecordsToOpen)), of that part's algorithm, that opens now.
/// Gives each part's row and the record's public bytes, in the list's order. Each refusal names its cause; none
/// depends on a secret, and no private half is asked here.
pub(crate) fn records_to_open(list: &leaf_crypto::CapsuleList, context: &OpenContext<'_>) -> Result<Vec<(&'static leaf_crypto::Algorithm<'static>, Vec<u8>)>, Refusal> {
    let (recipient, purpose) = context.slot;
    let not_the_recipients = || Refusal::new(words::KEY_RECORD_NOT_THE_RECIPIENTS, format!("a part of the capsule names a key record that is not one record of this recipient for the key purpose {purpose} and the part's algorithm; nothing was opened"));
    list.parts.iter().map(|part| {
        let record = match context.key_records.record_named(recipient, part.key_record) {
            NamedRecord::Opens(record) => record,
            NamedRecord::NotTheRecipients => return Err(not_the_recipients()),
            NamedRecord::OpensNothing => return Err(Refusal::new(words::KEY_RECORD_OPENS_NOTHING, "a part of the capsule names a key record of this recipient that opens nothing now: it is staged, or retired and no live capsule names it; nothing was opened")),
        };
        if (record.recipient, record.purpose, record.algorithm) != (recipient, purpose, part.algorithm) || inventory::key_record_reference(&record.id) != part.key_record {
            return Err(not_the_recipients());
        }
        Ok((leaf_crypto::algorithm(part.algorithm).map_err(|_| not_the_recipients())?, record.public.to_vec()))
    }).collect()
}

/// Opens what [`seal_for`] sealed in the list form for the recipient whose parts `parts_of` resolves (its records
/// judged by [`records_to_open`], then the private half of each), stamped with `class`. Every part of the envelope is one capsule in the list form of that
/// class, held to the one exchange of the list form; the leaf's open runs every part's step and the combine for
/// each, failing or not (its uniform failure work, F4 of the combiner's review): the caller learns only that it
/// did not open. `parts_of`, which asks for the private halves, is asked only after every header passed.
pub(crate) fn open_list_form(class: CapsuleClass, parts_of: &dyn Fn(&leaf_crypto::CapsuleList) -> Option<Vec<PartToOpen>>, purpose: Purpose, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let open = |part: &leaf_crypto::Envelope, policy: &leaf_crypto::OpenPolicy<'_>, aad: &[u8]| {
        let leaf_crypto::WrapParams::Parts(list) = &part.header().wrap_params else { return None };
        let held = parts_of(list)?;
        let keys: Vec<leaf_crypto::PartKey<'_>> = held.iter().map(|held| leaf_crypto::PartKey { part: held.part, secret_key: &held.secret, public_key: &held.public }).collect();
        part.open_with_aad(leaf_crypto::OpenKey::Parts { class, keys: &keys }, policy, aad).ok()
    };
    open_parts(FOR_A_MACHINE, leaf_crypto::WrapType::HybridCapsule, leaf_crypto::CapsuleList::EXCHANGE, Some(class), &open, purpose, binding, sealed)
}

/// 32 fresh random bytes: a new key, or the seed of a new id. Secret is the one notion that draws
/// randomness (ARCHITECTURE, rule 3: "only Secret makes keys"); the public draw is `Keystore::random`.
pub(crate) fn fresh_bytes32() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    fill_random(&mut bytes);
    bytes
}

/// Fills `bytes` from the operating system's source of randomness, in place.
pub(crate) fn fill_random(bytes: &mut [u8]) {
    getrandom::fill(bytes).expect("the operating system gives random bytes");
}

/// Overwrites bytes that held a secret, with writes the compiler may not drop (`zeroize`).
/// TRIAL[secret-2]: the wipe reaches every buffer this crate names; copies the compiler, the allocator and the operating system make stay a best effort (NOTES.md, second pass).
pub(crate) fn wipe(bytes: &mut [u8]) {
    zeroize::Zeroize::zeroize(bytes);
}

/// Wipes a buffer that held a secret, its spare capacity too, and leaves it empty.
pub(crate) fn wipe_vec(bytes: &mut Vec<u8>) {
    zeroize::Zeroize::zeroize(bytes);
}

/// Makes room for `more` bytes in a buffer that holds a secret: where it must grow, its bytes go to a new buffer
/// and the old one is wiped before it is freed (a `Vec` that grows by itself frees its old bytes as they are).
pub(crate) fn reserve_wiping(bytes: &mut Vec<u8>, more: usize) {
    if bytes.capacity() - bytes.len() < more {
        let mut grown = Vec::with_capacity((bytes.len() + more).max(2 * bytes.capacity()));
        grown.extend_from_slice(bytes);
        wipe_vec(bytes);
        *bytes = grown;
    }
}

/// 32 secret bytes, wiped when dropped. Never printed, never serialized.
pub(crate) struct Secret32(pub(crate) [u8; 32]);

impl Secret32 {
    /// Drawn in place, so no copy of the bytes is left on the way.
    pub(crate) fn fresh() -> Secret32 {
        let mut s = Secret32([0u8; 32]);
        fill_random(&mut s.0);
        s
    }
    /// [`Secret32::fresh`] from a draw handed in; `None`, with nothing left behind, when it gives no bytes.
    pub(crate) fn fresh_from(rng: &mut (impl TryCryptoRng + ?Sized)) -> Option<Secret32> {
        let mut s = Secret32([0u8; 32]);
        rng.try_fill_bytes(&mut s.0).ok().map(|()| s)
    }
    /// A second holder of the same 32 bytes (each wipes its own on drop).
    pub(crate) fn copy(&self) -> Secret32 {
        Secret32(self.0)
    }
}

impl Drop for Secret32 {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// The list form between two machines: the seal that reads the list, the open by key records, the downgrades.
#[cfg(test)]
mod list_form_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const A: Purpose = Purpose::new("test.envelope.a");
    const B: Purpose = Purpose::new("test.envelope.b");

    /// The seal id and the parts of a stored envelope, collected for a test that frames them again.
    fn split(sealed: &[u8]) -> Option<(&[u8; SEAL_ID_LEN], Vec<&[u8]>)> {
        let (seal_id, frames) = frames(sealed)?;
        Some((seal_id, frames.collect::<Option<Vec<&[u8]>>>()?))
    }

    /// The reading of the renewal piece, MED on this file: the reader's verdict on stored bytes comes from ONE
    /// borrowed walk over every frame and its exact extent as an envelope of the leaf, before anything is copied
    /// or collected. It is the verdict the leaf's whole parse of each part gives: a bad last frame, a byte after
    /// a part's ciphertext, a cut frame, an empty frame and no frame at all are refused, each as before.
    #[test]
    fn the_borrowed_preflight_gives_the_verdict_of_the_leafs_whole_parse_on_every_frame() {
        let kek_bytes = fresh_bytes32();
        let kek = leaf_crypto::Kek::from_bytes_ref(&kek_bytes);
        let env = seal_parts(&under_a_key(), &|| leaf_crypto::SealKey::SymmetricKek(&kek), A, b"thing", b"three parts", 4, &mut getrandom::SysRng).unwrap();
        let (seal_id, whole) = split(env.as_bytes()).unwrap();
        let framed = |parts: &[&[u8]]| {
            let mut bytes = vec![ENVELOPE_FORMAT];
            bytes.extend_from_slice(seal_id);
            for part in parts {
                bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
                bytes.extend_from_slice(part);
            }
            bytes
        };
        let one_more_byte = [whole[2], &[0u8][..]].concat();
        let cut_inside = &whole[2][..whole[2].len() - 1];
        let cases: [&[&[u8]]; 6] = [&whole, &whole[..2], &[whole[0], whole[1], &one_more_byte], &[whole[0], whole[1], cut_inside], &[whole[0], whole[1], b"no envelope of the leaf"], &[]];
        for parts in cases {
            let bytes = framed(parts);
            let by_the_leaf = !parts.is_empty() && parts.iter().all(|part| leaf_crypto::Envelope::parse(part).is_ok());
            assert_eq!((whole_parts(&bytes), Envelope::from_bytes(bytes.clone()).is_some()), (by_the_leaf.then_some(parts.len()), by_the_leaf), "{} parts", parts.len());
            // The reader of borrowed bytes gives the same verdict and the same envelope, and so does a stored form.
            assert_eq!(Envelope::from_borrowed(&bytes), Envelope::from_bytes(bytes.clone()));
            let stored = postcard::to_allocvec(&bytes).unwrap();
            assert_eq!(postcard::from_bytes::<Envelope>(&stored).ok(), Envelope::from_bytes(bytes.clone()));
        }
        // A frame whose length runs past the bytes, and an empty frame, end the walk as one refusal.
        let mut cut_frame = framed(&whole);
        cut_frame.pop();
        let empty_frame = [framed(&whole[..1]), 0u32.to_le_bytes().to_vec()].concat();
        for bytes in [cut_frame, empty_frame] {
            assert_eq!((whole_parts(&bytes), open_with(&kek_bytes, A, b"thing", &bytes)), (None, None));
        }
    }

    /// The reading of the inventory's hand-in, MED: the point of every part is asked from the borrowed frames and
    /// their headers, part by part. No list of frames or of points is made and no ciphertext is copied; the walk
    /// ends at the first point that does not hold, so nothing of a later part is read.
    #[test]
    fn a_capsules_points_are_asked_part_by_part_on_its_borrowed_frames_and_the_walk_ends_at_the_first_refusal() {
        let to = crate::Keystore::in_memory().receiving_key().unwrap();
        let recipient = leaf_crypto::HybridPublicKey::from_bytes(to.as_bytes()).unwrap();
        let key = || leaf_crypto::SealKey::Hybrid { recipient: &recipient, kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1 };
        let capsule = seal_parts(&header(FOR_A_MACHINE, policy::REVISION_1_PAYLOAD_CIPHER, policy::REVISION_1), &key, A, b"thing", b"three parts", 4, &mut getrandom::SysRng).unwrap();
        let asked = std::cell::Cell::new(0);
        let walk = |holds: bool| {
            asked.set(0);
            let every = capsule.every_capsule_point(&|point| {
                asked.set(asked.get() + 1);
                assert_eq!((point.epoch, point.cipher, point.list.len()), (policy::REVISION_1, policy::REVISION_1_PAYLOAD_CIPHER, 2));
                holds
            });
            (every, asked.get())
        };
        assert_eq!(walk(true), (Some(true), 3));
        assert_eq!(walk(false), (Some(false), 1), "the walk ends at the first point that does not hold");
        // What is sealed under a key of this machine is no capsule and has no point.
        assert_eq!(seal_with(&fresh_bytes32(), A, b"thing", b"value").every_capsule_point(&|_| true), None);
    }

    /// The second reading of the mend, MED (`envelope.rs:232`): what the leaf's open holds a header to is asked on
    /// the borrowed headers BEFORE the receiving key is derived, against the ONE policy value the open then
    /// uses. A capsule in today's exchange whose payload cipher this build does not open, under a policy that
    /// reads that cipher, passes the policy's read and is refused at that check; a part that is no capsule too.
    #[test]
    fn a_capsule_whose_header_the_leafs_open_refuses_is_refused_before_a_key_is_derived() {
        let mut ks = crate::Keystore::in_memory();
        let to = ks.receiving_key().unwrap();
        let recipient = leaf_crypto::HybridPublicKey::from_bytes(to.as_bytes()).unwrap();
        let key = || leaf_crypto::SealKey::Hybrid { recipient: &recipient, kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1 };
        let other_cipher = leaf_crypto::SuiteId::AES256GCM_V1;
        // Every random byte of the two capsules comes from a fixed draw: the same capsules in every run.
        let mut fixed = |bytes: &mut [u8]| Ok(bytes.fill(7));
        let mut sealed_in = |cipher| seal_parts(&header(FOR_A_MACHINE, cipher, policy::REVISION_1), &key, A, b"thing", b"plain", 4, &mut DrawRng(&mut fixed)).unwrap();
        let (ours, other) = (sealed_in(policy::REVISION_1_PAYLOAD_CIPHER), sealed_in(other_cipher));
        // The supplier of the receiving key is watched: it is asked for a capsule whose headers pass, and NEVER
        // for one refused for a header: the other cipher, a part that is no capsule, a bad header in a LATER part.
        let (secret, asked) = (ks.receiving_secret().unwrap(), std::cell::Cell::new(0));
        let open = |sealed: &[u8]| open_for_machine(&|| Some(&secret).inspect(|_| asked.set(asked.get() + 1)), A, b"thing", sealed);
        assert_eq!((open(ours.as_bytes()).as_deref(), asked.replace(0)), (Some(&b"plain"[..]), 2), "one ask for each of the two parts");
        let (first, second) = (split(ours.as_bytes()).unwrap(), split(other.as_bytes()).unwrap());
        let mut later_part = ours.as_bytes()[..1 + SEAL_ID_LEN].to_vec();
        for part in [first.1[0], second.1[1]] {
            later_part.extend_from_slice(&(part.len() as u32).to_le_bytes());
            later_part.extend_from_slice(part);
        }
        for refused in [other.as_bytes(), seal_with(&fresh_bytes32(), A, b"thing", b"value").as_bytes(), &later_part[..]] {
            assert_eq!((open(refused), asked.get()), (None, 0), "no key was asked for");
        }
        let mut reads_both = policy::Policy::default_of_the_build();
        reads_both.payload_cipher.read.push(other_cipher);
        let read = PolicyRead { value: reads_both.to_value(), standing: policy::PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
        assert_eq!(other.every_capsule_point(&|point| read.reads(policy::CapsuleClass::BetweenYourMachines, point)), Some(true), "the policy reads its point and its cipher");
        assert_eq!(ks.open_sealed_for_this_machine(&read, A, b"thing", &ours).unwrap(), b"plain");
        assert_eq!(ks.open_sealed_for_this_machine(&read, A, b"thing", &other).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    }

    #[test]
    fn a_public_receiving_key_has_the_same_id_in_both_binary_forms() {
        use core_rows::form;

        let key = crate::Keystore::in_memory().receiving_key().unwrap();
        let stored = form::encode(&key).unwrap();
        let wire = postcard::to_allocvec(&key).unwrap();
        for read in [
            ReceivingKey::from_bytes(key.as_bytes()).unwrap(),
            form::decode::<ReceivingKey>(&stored).unwrap(),
            postcard::from_bytes::<ReceivingKey>(&wire).unwrap(),
        ] {
            assert_eq!(read.id(), key.id());
            assert!(read == key);
        }
    }

    #[test]
    fn envelope_readers_agree_at_binary_length_boundaries() {
        use core_rows::form;

        let key = fresh_bytes32();
        for len in [1, 31, 32, 33, 127, 128, 255, 256, 257, 16_383, 16_384] {
            let envelope = seal_with(&key, A, b"test", &vec![42; len]);
            let bytes = envelope.as_bytes();
            assert_eq!(Envelope::from_borrowed(bytes).unwrap(), envelope);
            assert_eq!(Envelope::from_bytes(bytes.to_vec()).unwrap(), envelope);

            let stored = form::encode(&envelope).unwrap();
            let read = form::decode::<Envelope>(&stored).unwrap();
            assert_eq!(read.as_bytes(), bytes);
            assert_eq!(form::encode(&read).unwrap(), stored);

            let wire = postcard::to_allocvec(&envelope).unwrap();
            let (read, rest) = postcard::take_from_bytes::<Envelope>(&wire).unwrap();
            assert!(rest.is_empty());
            assert_eq!(read.into_bytes(), bytes);
        }
    }

    #[test]
    fn an_envelope_opens_only_with_its_key_purpose_and_binding() {
        let key = fresh_bytes32();
        let env = seal_with(&key, A, b"thing-1", b"value");
        assert_eq!(env.format(), ENVELOPE_FORMAT);
        assert_eq!(open_with(&key, A, b"thing-1", env.as_bytes()).as_deref(), Some(&b"value"[..]));
        assert!(open_with(&key, B, b"thing-1", env.as_bytes()).is_none(), "another purpose");
        assert!(open_with(&key, A, b"thing-2", env.as_bytes()).is_none(), "another thing");
        assert!(open_with(&fresh_bytes32(), A, b"thing-1", env.as_bytes()).is_none(), "another key");
        let mut other_format = env.as_bytes().to_vec();
        other_format[0] = 1;
        assert!(open_with(&key, A, b"thing-1", &other_format).is_none(), "an unknown format");
        assert!(Envelope::from_bytes(other_format).is_none());
        assert!(Envelope::from_bytes(vec![2; 10]).is_none(), "not whole parts");
        let mut short_part = env.as_bytes()[..1 + SEAL_ID_LEN].to_vec();
        short_part.extend_from_slice(&3u32.to_le_bytes());
        short_part.extend_from_slice(&[1, 2, 3]);
        assert!(Envelope::from_bytes(short_part.clone()).is_none(), "a whole part too short to be an envelope of the leaf");
        assert!(open_with(&key, A, b"thing-1", &short_part).is_none());
        assert!(Envelope::from_bytes(env.as_bytes().to_vec()).is_some());
        assert!(!format!("{env:?}").contains("value"));
    }

    #[test]
    fn a_long_plain_text_is_sealed_in_parts_that_cannot_be_moved_dropped_or_repeated() {
        let key = fresh_bytes32();
        let kek = leaf_crypto::Kek::from_bytes_ref(&key);
        let env = seal_parts(&under_a_key(), &|| leaf_crypto::SealKey::SymmetricKek(&kek), A, b"thing", b"ten bytes!", 4, &mut getrandom::SysRng).unwrap();
        assert_eq!(open_with(&key, A, b"thing", env.as_bytes()).as_deref(), Some(&b"ten bytes!"[..]));
        let (seal_id, whole) = split(env.as_bytes()).unwrap();
        assert_eq!(whole.len(), 3);
        let framed = |order: &[usize]| {
            let mut bytes = vec![ENVELOPE_FORMAT];
            bytes.extend_from_slice(seal_id);
            for &i in order {
                bytes.extend_from_slice(&(whole[i].len() as u32).to_le_bytes());
                bytes.extend_from_slice(whole[i]);
            }
            bytes
        };
        assert_eq!(framed(&[0, 1, 2]), env.as_bytes());
        for changed in [&[1, 0, 2][..], &[0, 1], &[0, 1, 2, 2], &[0, 0, 2]] {
            assert!(open_with(&key, A, b"thing", &framed(changed)).is_none(), "{changed:?}");
        }
        let empty = seal_with(&key, A, b"thing", b"");
        assert_eq!(open_with(&key, A, b"thing", empty.as_bytes()).as_deref(), Some(&b""[..]));
    }

    /// The second reader's HIGH on this file: every part authenticates the seal it belongs to.
    #[test]
    fn any_mix_of_the_parts_of_two_seals_of_one_binding_does_not_open() {
        let key = fresh_bytes32();
        let kek = leaf_crypto::Kek::from_bytes_ref(&key);
        let seal = || seal_parts(&under_a_key(), &|| leaf_crypto::SealKey::SymmetricKek(&kek), A, b"thing", b"twelve bytes", 4, &mut getrandom::SysRng).unwrap();
        let (one, two) = (seal(), seal());
        let (one, two) = (split(one.as_bytes()).unwrap(), split(two.as_bytes()).unwrap());
        assert_eq!((one.1.len(), two.1.len()), (3, 3));
        // Every choice of the seal id and of each part's seal; only the two whole seals open.
        for choice in 0u8..16 {
            let pick = |bit: u8| if choice >> bit & 1 == 0 { &one } else { &two };
            let mut bytes = vec![ENVELOPE_FORMAT];
            bytes.extend_from_slice(pick(3).0);
            for i in 0..3u8 {
                let part = pick(i).1[i as usize];
                bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
                bytes.extend_from_slice(part);
            }
            let opened = open_with(&key, A, b"thing", &bytes);
            if choice == 0 || choice == 15 {
                assert_eq!(opened.as_deref(), Some(&b"twelve bytes"[..]), "{choice:04b}");
            } else {
                assert!(opened.is_none(), "a mix of two seals opened: {choice:04b}");
            }
        }
    }
}
