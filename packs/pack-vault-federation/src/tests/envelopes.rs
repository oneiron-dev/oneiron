use crate::guest_envelope::{
    CHUNK_MAX_BYTES, ChunkStreamVerifier, ENVELOPE_MAX_BYTES, ENVELOPE_V2_VERSION, EnvelopeBody,
    EnvelopeHeaderV2, HEADER_MAX_BYTES, SIGNATURE_ALGORITHM_MAX_BYTES, SIGNATURE_BYTES_MAX,
    SIGNATURE_PARTS_MAX, SIGNING_DOMAIN_V2, SignaturePart, SignedEnvelope, SignedHeaderV2,
    compute_chunks_merkle_root, decode_and_check_header_v2, decode_envelope, encode_body,
    encode_envelope, encode_header_v2, encode_signed_header_v2, signing_bytes_v2,
};
use proptest::prelude::*;

fn header(chunks: &[&[u8]]) -> EnvelopeHeaderV2 {
    EnvelopeHeaderV2 {
        version: ENVELOPE_V2_VERSION,
        pact: [0x10; 32],
        pact_epoch: 7,
        sender_vault: [0x20; 32],
        sender_key_epoch: 3,
        sender_seq: 42,
        recipient_id: [0x30; 32],
        selector_digest: [0x40; 32],
        place_id: [0x50; 32],
        payload_len: chunks.iter().map(|s| s.len() as u64).sum(),
        chunk_count: chunks.len() as u32,
        payload_merkle_root: compute_chunks_merkle_root(chunks),
    }
}

fn part(algorithm: &str, len: usize) -> SignaturePart {
    SignaturePart {
        algorithm: algorithm.into(),
        bytes: vec![0x7a; len],
    }
}

fn stream(h: &EnvelopeHeaderV2, chunks: &[&[u8]]) -> ChunkStreamVerifier {
    let mut v = ChunkStreamVerifier::new(h).unwrap();
    for chunk in chunks {
        v.push_chunk(chunk).unwrap();
        assert!(v.merkle_stack_depth() <= 33);
    }
    v
}

proptest! {
    #[test]
    fn envelope_v2_merkle_root_detects_single_bit_mutation(
        mut chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..64), 1..8),
        target_chunk in any::<prop::sample::Index>(),
        target_byte in any::<prop::sample::Index>(),
        bit in 0u8..8,
    ) {
        let root = |parts: &[Vec<u8>]| {
            let slices: Vec<_> = parts.iter().map(Vec::as_slice).collect();
            compute_chunks_merkle_root(&slices)
        };
        let original = root(&chunks);
        let ci = target_chunk.index(chunks.len());
        let bi = target_byte.index(chunks[ci].len());
        let h = header(&[&chunks[ci]]);
        prop_assert_eq!(stream(&h, &[&chunks[ci]]).finish(), Ok(()));
        chunks[ci][bi] ^= 1u8 << bit;
        prop_assert_ne!(root(&chunks), original);
        prop_assert!(stream(&h, &[&chunks[ci]]).finish().is_err());
    }
}

// Postcard accepts a redundant terminal group. Both frame versions require
// canonical bytes at the outer length and again inside the signed body.
fn overlong(bytes: &[u8], at: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let end = (at..out.len()).find(|&i| out[i] & 0x80 == 0).unwrap();
    out[end] |= 0x80;
    out.insert(end + 1, 0);
    out
}

#[test]
fn both_frames_bound_signature_parts_and_require_canonical_inner_and_outer_bytes() {
    let empty = EnvelopeBody {
        version: 1,
        pact: [1; 32],
        recipient: "g".into(),
        selector: vec![],
        place: "p".into(),
        update: vec![],
    };
    let full = EnvelopeBody {
        recipient: "guest-1".into(),
        selector: vec![1, 2],
        place: "shared/trip".into(),
        update: vec![9; 16],
        ..empty.clone()
    };
    let one = vec![part("ed25519", 64)];
    let max = vec![
        part(
            &"a".repeat(SIGNATURE_ALGORITHM_MAX_BYTES),
            SIGNATURE_BYTES_MAX,
        ),
        part("b", 1),
    ];
    let h = header(&[]);
    let body = encode_body(&empty).unwrap();
    let hb = encode_header_v2(&h).unwrap();
    let v1 = |signature| SignedEnvelope {
        body: body.clone(),
        signature,
    };
    let v2 = |signature| SignedHeaderV2 {
        header_bytes: hb.clone(),
        signature,
    };
    for signature in [one.clone(), max] {
        let a = v1(signature.clone());
        let b = v2(signature);
        let bytes = encode_envelope(&a).unwrap();
        let frame = encode_signed_header_v2(&b).unwrap();
        assert_eq!(decode_envelope(&bytes), Ok((a.clone(), empty.clone())));
        assert_eq!(
            decode_and_check_header_v2(&frame),
            Ok((b.clone(), h.clone()))
        );
        let outer = overlong(&bytes, 0);
        assert_eq!(postcard::from_bytes::<SignedEnvelope>(&outer), Ok(a));
        assert!(decode_envelope(&outer).is_err());
        let outer = overlong(&frame, 0);
        assert_eq!(postcard::from_bytes::<SignedHeaderV2>(&outer), Ok(b));
        assert!(decode_and_check_header_v2(&outer).is_err());
    }
    let full_frame = SignedEnvelope {
        body: encode_body(&full).unwrap(),
        signature: one.clone(),
    };
    assert_eq!(
        decode_envelope(&encode_envelope(&full_frame).unwrap()),
        Ok((full_frame, full))
    );

    let mut duplicate = part("ed25519", 64);
    duplicate.bytes.fill(2);
    for signature in [
        vec![],
        vec![part("", 1)],
        vec![part(&"a".repeat(SIGNATURE_ALGORITHM_MAX_BYTES + 1), 1)],
        vec![part("ed25519", 0)],
        vec![part("ed25519", SIGNATURE_BYTES_MAX + 1)],
        vec![one[0].clone(), duplicate],
        (0..=SIGNATURE_PARTS_MAX)
            .map(|n| part(&format!("alg-{n}"), 1))
            .collect(),
    ] {
        let a = v1(signature.clone());
        let b = v2(signature);
        assert!(encode_envelope(&a).is_err());
        assert!(encode_signed_header_v2(&b).is_err());
        assert!(decode_envelope(&postcard::to_allocvec(&a).unwrap()).is_err());
        assert!(decode_and_check_header_v2(&postcard::to_allocvec(&b).unwrap()).is_err());
    }
    let mut a = v1(one.clone());
    let mut b = v2(one);
    a.body = overlong(&body, 35); // selector length after the one-byte recipient
    b.header_bytes = overlong(&hb, 33); // epoch after the pact id
    assert_eq!(postcard::from_bytes::<EnvelopeBody>(&a.body), Ok(empty));
    assert_eq!(
        postcard::from_bytes::<EnvelopeHeaderV2>(&b.header_bytes),
        Ok(h)
    );
    assert!(decode_envelope(&postcard::to_allocvec(&a).unwrap()).is_err());
    assert!(decode_and_check_header_v2(&postcard::to_allocvec(&b).unwrap()).is_err());
}

#[test]
fn envelope_v2_rejects_oversize_header_and_verifies_chunked_merkle_stream() {
    assert_eq!(ENVELOPE_V2_VERSION, 2);
    assert_eq!(SIGNING_DOMAIN_V2, b"oneiron/federation/guest-envelope/v2");
    assert_eq!(HEADER_MAX_BYTES, 8192);
    assert_eq!(CHUNK_MAX_BYTES, 256 * 1024);
    assert!(decode_and_check_header_v2(&vec![0xab; HEADER_MAX_BYTES + 1]).is_err());
    let a = vec![0x11; CHUNK_MAX_BYTES];
    let b = vec![0x22; CHUNK_MAX_BYTES];
    let c = [0x33; 137];
    let chunks: [&[u8]; 3] = [&a, &b, &c];
    let h = header(&chunks);
    let limit = ENVELOPE_MAX_BYTES as u64;
    let frame = |h: &EnvelopeHeaderV2| SignedHeaderV2 {
        header_bytes: postcard::to_allocvec(h).unwrap(),
        signature: vec![part("ed25519", 64)],
    };
    let sizes = |payload_len, chunk_count| EnvelopeHeaderV2 {
        payload_len,
        chunk_count,
        ..h.clone()
    };
    let empty = header(&[]);
    for valid in [&h, &empty, &sizes(limit, 256)] {
        let signed = frame(valid);
        assert_eq!(encode_header_v2(valid).unwrap(), signed.header_bytes);
        assert!(signing_bytes_v2(&signed.header_bytes).starts_with(SIGNING_DOMAIN_V2));
        let mut raw = encode_signed_header_v2(&signed).unwrap();
        assert!(raw.len() <= HEADER_MAX_BYTES);
        assert_eq!(
            decode_and_check_header_v2(&raw),
            Ok((signed, valid.clone()))
        );
        raw.push(0);
        assert!(decode_and_check_header_v2(&raw).is_err());
    }
    for bad in [
        EnvelopeHeaderV2 {
            version: 1,
            ..h.clone()
        },
        sizes(limit + 1, 257),
        sizes(0, 1),
        sizes(100, 0),
        sizes(100, 2),
        sizes(CHUNK_MAX_BYTES as u64 + 1, 1),
        sizes(limit, 255),
    ] {
        let raw = postcard::to_allocvec(&frame(&bad)).unwrap();
        assert!(decode_and_check_header_v2(&raw).is_err());
    }
    assert_eq!(stream(&empty, &[]).finish(), Ok(()));
    let complete = stream(&h, &chunks);
    assert_eq!(complete.bytes_seen(), h.payload_len);
    assert_eq!(complete.chunks_seen(), 3);
    assert_eq!(complete.finish(), Ok(()));
    let mut bad = b.clone();
    bad[100] ^= 1;
    assert!(stream(&h, &[&a, &bad, &c]).finish().is_err());
    assert!(stream(&h, &chunks[..2]).finish().is_err());
    assert!(stream(&h, &chunks).push_chunk(&[0x44]).is_err());
    let mut rejected = stream(&h, &[]);
    assert!(rejected.push_chunk(&vec![0; CHUNK_MAX_BYTES + 1]).is_err());
    assert!(rejected.push_chunk(&[]).is_err());
}
