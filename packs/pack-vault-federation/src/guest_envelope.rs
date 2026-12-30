// PORTED FROM crates/oneiron/src/federation/guest.rs @ fc850abbb26
//! The wrapper that crosses to the other vault: the envelope's body and its signed form. What the
//! body cannot hold it cannot leak (FED-I5): no member list, roster, Grant, log, topology, count or
//! shape of the sending vault is representable in it; the caller puts only rows already narrowed to
//! the guest and stripped of this vault's shape in `update`. The signature is made by Secret's use
//! `sign` over [`signing_bytes`]; the envelope names the parts of its signature (each part's
//! algorithm and bytes), so a later signature rule signs new envelopes and leaves old ones as they
//! are.

use core_pack_api::base::fingerprint::FileHasher;
use serde::{Deserialize, Serialize};

/// The one version of the body this build reads.
pub const BODY_VERSION: u8 = 1;
/// The purpose an envelope's body is signed for.
pub const SIGNING_DOMAIN: &[u8] = b"oneiron/federation/guest-envelope/v1";
/// A ceiling in code on one envelope read whole (it keeps the process alive; it is no policy).
pub const ENVELOPE_MAX_BYTES: usize = 64 << 20;
/// A ceiling in code on the parts of one signature.
pub const SIGNATURE_PARTS_MAX: usize = 8;
/// A ceiling in code on one signature part's algorithm identifier (in bytes).
pub const SIGNATURE_ALGORITHM_MAX_BYTES: usize = 32;
/// A ceiling in code on one signature part's raw bytes.
pub const SIGNATURE_BYTES_MAX: usize = 4_096;

/// The body of an envelope, signed as it is encoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvelopeBody {
    pub version: u8,
    /// The pact the delivery goes under.
    pub pact: [u8; 32],
    /// The guest it is for.
    pub recipient: String,
    /// The canonical bytes of the selection the rows were narrowed by.
    pub selector: Vec<u8>,
    /// The sender's place the update is of.
    pub place: String,
    /// The narrowed, stripped rows.
    pub update: Vec<u8>,
}

/// One part of a signature: the algorithm's id and its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignaturePart {
    pub algorithm: String,
    pub bytes: Vec<u8>,
}

/// An envelope as it crosses: the body's bytes as signed, and the signature's parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedEnvelope {
    pub body: Vec<u8>,
    pub signature: Vec<SignaturePart>,
}

/// The canonical bytes of a body.
///
/// # Errors
/// A body over the ceiling, or one that does not encode.
pub fn encode_body(body: &EnvelopeBody) -> Result<Vec<u8>, &'static str> {
    let bytes = postcard::to_allocvec(body).map_err(|_| "an envelope's body does not encode")?;
    if bytes.len() > ENVELOPE_MAX_BYTES {
        return Err("an envelope is over its ceiling");
    }
    Ok(bytes)
}

/// The bytes a signature of `body` covers: the purpose's domain, then the body's canonical bytes.
#[must_use]
pub fn signing_bytes(body: &[u8]) -> Vec<u8> {
    [SIGNING_DOMAIN, body].concat()
}

fn check_signature_parts(parts: &[SignaturePart]) -> Result<(), &'static str> {
    if parts.is_empty() || parts.len() > SIGNATURE_PARTS_MAX {
        return Err("an envelope is signed in 1 to 8 parts");
    }
    for (idx, part) in parts.iter().enumerate() {
        if part.algorithm.is_empty() || part.algorithm.len() > SIGNATURE_ALGORITHM_MAX_BYTES {
            return Err("a signature part algorithm is 1 to 32 bytes");
        }
        if part.bytes.is_empty() || part.bytes.len() > SIGNATURE_BYTES_MAX {
            return Err("a signature part carries 1 to 4,096 bytes");
        }
        if parts[..idx].iter().any(|prev| prev.algorithm == part.algorithm) {
            return Err("an envelope carries each signature algorithm at most once");
        }
    }
    Ok(())
}

struct MatchSlice<'a> {
    expected: &'a [u8],
    pos: usize,
}

impl postcard::ser_flavors::Flavor for MatchSlice<'_> {
    type Output = bool;

    #[inline]
    fn try_extend(&mut self, data: &[u8]) -> postcard::Result<()> {
        let Some(rest) = self.expected.get(self.pos..) else {
            return Err(postcard::Error::SerializeBufferFull);
        };
        if !rest.starts_with(data) {
            return Err(postcard::Error::SerializeBufferFull);
        }
        self.pos += data.len();
        Ok(())
    }

    #[inline]
    fn try_push(&mut self, data: u8) -> postcard::Result<()> {
        if self.expected.get(self.pos) == Some(&data) {
            self.pos += 1;
            Ok(())
        } else {
            Err(postcard::Error::SerializeBufferFull)
        }
    }

    #[inline]
    fn finalize(self) -> postcard::Result<Self::Output> {
        Ok(self.pos == self.expected.len())
    }
}

fn is_canonical_postcard<T: Serialize>(value: &T, expected: &[u8]) -> bool {
    matches!(
        postcard::serialize_with_flavor(value, MatchSlice { expected, pos: 0 }),
        Ok(true)
    )
}

/// The envelope's bytes as they cross.
///
/// # Errors
/// Invalid signature parts or an envelope over the ceiling.
pub fn encode_envelope(envelope: &SignedEnvelope) -> Result<Vec<u8>, &'static str> {
    check_signature_parts(&envelope.signature)?;
    let bytes = postcard::to_allocvec(envelope).map_err(|_| "an envelope does not encode")?;
    if bytes.len() > ENVELOPE_MAX_BYTES {
        return Err("an envelope is over its ceiling");
    }
    Ok(bytes)
}

/// An arriving envelope read back: within the ceiling, nothing after it, 1 to 8 bounded signature
/// parts with distinct algorithms, and a body of version 1 in its canonical form (checked without
/// re-allocating the body). The signature is checked against the key the pact pins by the core,
/// over [`signing_bytes`] of `body`, before the body is trusted.
///
/// # Errors
/// The rule the bytes break.
pub fn decode_envelope(bytes: &[u8]) -> Result<(SignedEnvelope, EnvelopeBody), &'static str> {
    if bytes.len() > ENVELOPE_MAX_BYTES {
        return Err("an envelope is over its ceiling");
    }
    let envelope: SignedEnvelope = match postcard::take_from_bytes(bytes) {
        Ok((envelope, [])) => envelope,
        Ok(_) => return Err("an envelope has bytes after its end"),
        Err(_) => return Err("an envelope does not decode"),
    };
    check_signature_parts(&envelope.signature)?;
    if !is_canonical_postcard(&envelope, bytes) {
        return Err("an envelope is not in its canonical form");
    }
    let body: EnvelopeBody = match postcard::take_from_bytes(&envelope.body) {
        Ok((body, [])) => body,
        _ => return Err("an envelope's body does not decode"),
    };
    if body.version != BODY_VERSION || !is_canonical_postcard(&body, &envelope.body) {
        return Err("an envelope's body is not in its canonical form");
    }
    Ok((envelope, body))
}

/// The wire version of a framed v2 envelope header.
pub const ENVELOPE_V2_VERSION: u8 = 2;
/// The purpose a v2 envelope header is signed for.
pub const SIGNING_DOMAIN_V2: &[u8] = b"oneiron/federation/guest-envelope/v2";
/// Ceiling on one signed v2 header frame, enforced before deserializing.
pub const HEADER_MAX_BYTES: usize = 8_192;
/// Ceiling on one streamed v2 payload chunk (256 KiB).
pub const CHUNK_MAX_BYTES: usize = 256 * 1024;

const MERKLE_EMPTY_DOMAIN: &[u8] = b"oneiron/federation/envelope-v2/merkle/empty";
const MERKLE_LEAF_DOMAIN: &[u8] = b"oneiron/federation/envelope-v2/merkle/leaf";
const MERKLE_NODE_DOMAIN: &[u8] = b"oneiron/federation/envelope-v2/merkle/node";

/// Authenticated fixed-bound header of a framed v2 guest envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvelopeHeaderV2 {
    pub version: u8,
    pub pact: [u8; 32],
    pub pact_epoch: u64,
    pub sender_vault: [u8; 32],
    pub sender_key_epoch: u64,
    pub sender_seq: u64,
    pub recipient_id: [u8; 32],
    pub selector_digest: [u8; 32],
    pub place_id: [u8; 32],
    pub payload_len: u64,
    pub chunk_count: u32,
    pub payload_merkle_root: [u8; 32],
}

/// Signed v2 envelope header frame: canonical [`EnvelopeHeaderV2`] bytes plus bounded unique
/// signature parts. Verified in Stage 1 before buffering any payload bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedHeaderV2 {
    pub header_bytes: Vec<u8>,
    pub signature: Vec<SignaturePart>,
}

/// Canonical chunk count for `payload_len` under [`CHUNK_MAX_BYTES`] within [`ENVELOPE_MAX_BYTES`].
#[must_use]
pub const fn expected_chunk_count_v2(payload_len: u64) -> Option<u32> {
    if payload_len > ENVELOPE_MAX_BYTES as u64 {
        return None;
    }
    if payload_len == 0 {
        return Some(0);
    }
    Some(payload_len.div_ceil(CHUNK_MAX_BYTES as u64) as u32)
}

fn validate_header_v2(header: &EnvelopeHeaderV2) -> Result<(), &'static str> {
    if header.version != ENVELOPE_V2_VERSION {
        return Err("a v2 envelope header carries an unsupported version");
    }
    let Some(expected_chunks) = expected_chunk_count_v2(header.payload_len) else {
        return Err("a v2 envelope payload is over its ceiling");
    };
    if header.chunk_count != expected_chunks {
        return Err("a v2 envelope header chunk_count is inconsistent with payload_len");
    }
    Ok(())
}

/// Canonical bytes of an [`EnvelopeHeaderV2`].
///
/// # Errors
/// Invalid header fields, encoding failure, or exceeding [`HEADER_MAX_BYTES`].
pub fn encode_header_v2(header: &EnvelopeHeaderV2) -> Result<Vec<u8>, &'static str> {
    validate_header_v2(header)?;
    let bytes =
        postcard::to_allocvec(header).map_err(|_| "a v2 envelope header does not encode")?;
    if bytes.len() > HEADER_MAX_BYTES {
        return Err("a v2 header frame is over its ceiling");
    }
    Ok(bytes)
}

/// The bytes a signature of a v2 header covers: [`SIGNING_DOMAIN_V2`] followed by canonical header
/// bytes.
#[must_use]
pub fn signing_bytes_v2(header_bytes: &[u8]) -> Vec<u8> {
    [SIGNING_DOMAIN_V2, header_bytes].concat()
}

/// Canonical bytes of a [`SignedHeaderV2`] frame as it crosses Stage 1 admission.
///
/// # Errors
/// Invalid signature parts, encoding failure, or exceeding [`HEADER_MAX_BYTES`].
pub fn encode_signed_header_v2(signed: &SignedHeaderV2) -> Result<Vec<u8>, &'static str> {
    check_signature_parts(&signed.signature)?;
    let bytes =
        postcard::to_allocvec(signed).map_err(|_| "a v2 signed header does not encode")?;
    if bytes.len() > HEADER_MAX_BYTES {
        return Err("a v2 header frame is over its ceiling");
    }
    Ok(bytes)
}

/// Stage 1 zero-OOM header admission for framed v2 envelopes: rejects frames over
/// [`HEADER_MAX_BYTES`] before deserializing, verifies canonical postcard encoding for both the
/// signed frame and header payload, enforces bounded unique signature parts
/// (`1..=SIGNATURE_PARTS_MAX`), checks `version == ENVELOPE_V2_VERSION`, `payload_len <=
/// ENVELOPE_MAX_BYTES`, and consistent `chunk_count` for [`CHUNK_MAX_BYTES`].
///
/// # Errors
/// The rule `raw_header_frame` breaks.
pub fn decode_and_check_header_v2(
    raw_header_frame: &[u8],
) -> Result<(SignedHeaderV2, EnvelopeHeaderV2), &'static str> {
    if raw_header_frame.len() > HEADER_MAX_BYTES {
        return Err("a v2 header frame is over its ceiling");
    }
    let signed: SignedHeaderV2 = match postcard::take_from_bytes(raw_header_frame) {
        Ok((signed, [])) => signed,
        Ok(_) => return Err("a v2 header frame has bytes after its end"),
        Err(_) => return Err("a v2 header frame does not decode"),
    };
    check_signature_parts(&signed.signature)?;
    if !is_canonical_postcard(&signed, raw_header_frame) {
        return Err("a v2 header frame is not in its canonical form");
    }
    let header: EnvelopeHeaderV2 = match postcard::take_from_bytes(&signed.header_bytes) {
        Ok((header, [])) => header,
        Ok(_) => return Err("a v2 envelope header has bytes after its end"),
        Err(_) => return Err("a v2 envelope header does not decode"),
    };
    validate_header_v2(&header)?;
    if !is_canonical_postcard(&header, &signed.header_bytes) {
        return Err("a v2 envelope header is not in its canonical form");
    }
    Ok((signed, header))
}

fn merkle_empty_root() -> [u8; 32] {
    let mut h = FileHasher::new();
    h.update(MERKLE_EMPTY_DOMAIN);
    h.finish()
}

fn merkle_leaf_hash(index: u32, chunk: &[u8]) -> [u8; 32] {
    let mut h = FileHasher::new();
    h.update(&[0x00]);
    h.update(MERKLE_LEAF_DOMAIN);
    h.update(&index.to_le_bytes());
    h.update(&(chunk.len() as u64).to_le_bytes());
    h.update(chunk);
    h.finish()
}

fn merkle_node_hash(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut h = FileHasher::new();
    h.update(&[0x01]);
    h.update(MERKLE_NODE_DOMAIN);
    h.update(left);
    h.update(right);
    h.finish()
}

fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// Fixed-memory (`O(log N)`, at most 33 hashes) streaming left-balanced BLAKE3 Merkle accumulator.
#[derive(Debug, Clone)]
struct StreamingMerkle {
    stack: [(u8, [u8; 32]); 33],
    len: usize,
}

impl StreamingMerkle {
    const fn new() -> Self {
        Self {
            stack: [(0, [0; 32]); 33],
            len: 0,
        }
    }

    fn push_leaf(&mut self, index: u32, chunk: &[u8]) {
        let mut node = merkle_leaf_hash(index, chunk);
        let mut height: u8 = 0;
        while self.len > 0 && self.stack[self.len - 1].0 == height {
            self.len -= 1;
            let left = self.stack[self.len].1;
            node = merkle_node_hash(&left, &node);
            height = height.saturating_add(1);
        }
        debug_assert!(self.len < self.stack.len());
        self.stack[self.len] = (height, node);
        self.len += 1;
    }

    fn finish(mut self) -> [u8; 32] {
        if self.len == 0 {
            return merkle_empty_root();
        }
        while self.len > 1 {
            self.len -= 1;
            let right = self.stack[self.len].1;
            self.len -= 1;
            let left = self.stack[self.len].1;
            let height = self.stack[self.len].0.saturating_add(1);
            self.stack[self.len] = (height, merkle_node_hash(&left, &right));
            self.len += 1;
        }
        self.stack[0].1
    }
}

/// Computes the domain-separated BLAKE3 Merkle root over `chunks`, matching
/// [`ChunkStreamVerifier`] bit-for-bit.
#[must_use]
pub fn compute_chunks_merkle_root(chunks: &[&[u8]]) -> [u8; 32] {
    let mut merkle = StreamingMerkle::new();
    for (idx, chunk) in chunks.iter().enumerate() {
        let idx_u32 = u32::try_from(idx).expect("chunk count fits in u32");
        merkle.push_leaf(idx_u32, chunk);
    }
    merkle.finish()
}

/// Stage 2 streaming BLAKE3 Merkle verifier for framed v2 payload chunks.
///
/// Verifies each chunk is at most [`CHUNK_MAX_BYTES`], total streamed length matches
/// `payload_len`, chunk count matches `chunk_count`, and the resulting BLAKE3 Merkle root matches
/// `payload_merkle_root` in fixed `O(log N)` memory without buffering the payload.
#[derive(Debug, Clone)]
pub struct ChunkStreamVerifier {
    expected_payload_len: u64,
    expected_chunk_count: u32,
    expected_merkle_root: [u8; 32],
    bytes_seen: u64,
    chunks_seen: u32,
    merkle: StreamingMerkle,
}

impl ChunkStreamVerifier {
    /// Starts streaming verification for an admitted [`EnvelopeHeaderV2`].
    ///
    /// # Errors
    /// Invalid header version, payload ceiling, or chunk count consistency.
    pub fn new(header: &EnvelopeHeaderV2) -> Result<Self, &'static str> {
        validate_header_v2(header)?;
        Ok(Self {
            expected_payload_len: header.payload_len,
            expected_chunk_count: header.chunk_count,
            expected_merkle_root: header.payload_merkle_root,
            bytes_seen: 0,
            chunks_seen: 0,
            merkle: StreamingMerkle::new(),
        })
    }

    /// Feeds the next payload chunk into the streaming BLAKE3 Merkle verifier without buffering
    /// its bytes.
    ///
    /// # Errors
    /// Extra chunk, empty chunk, oversize chunk (`> CHUNK_MAX_BYTES`), or byte length mismatch
    /// against the header's `payload_len`.
    pub fn push_chunk(&mut self, chunk: &[u8]) -> Result<(), &'static str> {
        if self.chunks_seen >= self.expected_chunk_count {
            return Err("more chunks arrived than the v2 header declared");
        }
        if chunk.len() > CHUNK_MAX_BYTES {
            return Err("a v2 payload chunk is over its ceiling");
        }
        if chunk.is_empty() {
            return Err("a v2 payload chunk cannot be empty");
        }
        let new_bytes = self
            .bytes_seen
            .checked_add(chunk.len() as u64)
            .ok_or("a v2 payload length overflowed")?;
        if new_bytes > self.expected_payload_len {
            return Err("streamed payload exceeded the v2 header payload_len");
        }
        let remaining_chunks = u64::from(self.expected_chunk_count - self.chunks_seen - 1);
        let max_remaining_bytes = remaining_chunks.saturating_mul(CHUNK_MAX_BYTES as u64);
        if self.expected_payload_len - new_bytes > max_remaining_bytes {
            return Err("remaining chunks cannot reach the v2 header payload_len");
        }
        self.merkle.push_leaf(self.chunks_seen, chunk);
        self.chunks_seen += 1;
        self.bytes_seen = new_bytes;
        Ok(())
    }

    /// Number of payload bytes verified so far.
    #[must_use]
    pub const fn bytes_seen(&self) -> u64 {
        self.bytes_seen
    }

    /// Number of payload chunks verified so far.
    #[must_use]
    pub const fn chunks_seen(&self) -> u32 {
        self.chunks_seen
    }

    /// Current depth of the fixed-size streaming Merkle stack (always `<= 33`).
    #[must_use]
    pub const fn merkle_stack_depth(&self) -> usize {
        self.merkle.len
    }

    /// Completes verification, checking exact chunk count, total byte length, and BLAKE3 Merkle
    /// root equality against the authenticated header.
    ///
    /// # Errors
    /// Truncated stream, byte length mismatch, or Merkle root mismatch.
    pub fn finish(self) -> Result<(), &'static str> {
        if self.chunks_seen != self.expected_chunk_count {
            return Err("stream ended before all declared v2 chunks arrived");
        }
        if self.bytes_seen != self.expected_payload_len {
            return Err("streamed payload length does not match the v2 header");
        }
        let root = self.merkle.finish();
        if !ct_eq_32(&root, &self.expected_merkle_root) {
            return Err("streamed payload merkle root does not match the v2 header");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body() -> EnvelopeBody {
        EnvelopeBody { version: 1, pact: [1; 32], recipient: "guest-0001".into(), selector: vec![1, 2], place: "shared/trip".into(), update: vec![9; 40] }
    }

    #[test]
    fn an_envelope_reads_back_only_whole_signed_and_canonical() {
        let signed = SignedEnvelope { body: encode_body(&body()).unwrap(), signature: vec![SignaturePart { algorithm: "ed25519".into(), bytes: vec![7; 64] }] };
        let bytes = encode_envelope(&signed).unwrap();
        assert_eq!(decode_envelope(&bytes), Ok((signed.clone(), body())));
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_envelope(&trailing).is_err());
        assert!(encode_envelope(&SignedEnvelope { signature: vec![], ..signed.clone() }).is_err());
        let unsigned = postcard::to_allocvec(&SignedEnvelope { signature: vec![], ..signed.clone() }).unwrap();
        assert!(decode_envelope(&unsigned).is_err());
        let later = postcard::to_allocvec(&SignedEnvelope { body: postcard::to_allocvec(&EnvelopeBody { version: 2, ..body() }).unwrap(), ..signed }).unwrap();
        assert!(decode_envelope(&later).is_err());
        assert!(signing_bytes(b"x").starts_with(SIGNING_DOMAIN));
    }
}
