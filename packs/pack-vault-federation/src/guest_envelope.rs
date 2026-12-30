// PORTED FROM crates/oneiron/src/federation/guest.rs @ fc850abbb26
//! The wrapper that crosses to the other vault: the envelope's body and its signed form. What the
//! body cannot hold it cannot leak (FED-I5): no member list, roster, Grant, log, topology, count or
//! shape of the sending vault is representable in it; the caller puts only rows already narrowed to
//! the guest and stripped of this vault's shape in `update`. The signature is made by Secret's use
//! `sign` over [`signing_bytes`]; the envelope names the parts of its signature (each part's
//! algorithm and bytes), so a later signature rule signs new envelopes and leaves old ones as they
//! are.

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
