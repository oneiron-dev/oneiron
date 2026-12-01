//! The two key-free readers a caller above the leaf asks before it derives a key:
//! the borrowed reader of one header ([`HeaderRef::parse_prefix`]) and the check of
//! a header against a reader's policy ([`OpenPolicy::check_header`]).

use leaf_crypto::HeaderRef;

use super::*;

/// A header of another wrap as the design's table writes it, by this test and not by
/// the leaf's encoder: `kdf` and `wrap_fields` are the bytes of those two fields.
fn header_bytes(wrap: WrapType, kdf: &[u8], wrap_fields: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"ONEV");
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&SuiteId::XCHACHA20POLY1305_V1.0.to_be_bytes());
    b.push(wrap as u8);
    b.extend_from_slice(&(Purpose::EscrowRecipient as u16).to_be_bytes());
    b.extend_from_slice(&2u64.to_be_bytes());
    for id in [KEY_ID, RECIPIENT, VAULT] {
        b.push(id.len() as u8);
        b.extend_from_slice(id);
    }
    b.extend_from_slice(kdf);
    b.extend_from_slice(wrap_fields);
    b.extend_from_slice(&[0x11; 24]);
    b.extend_from_slice(&48u32.to_be_bytes());
    b
}

/// A whole envelope of each kind of header: the pair form `0x0101` sealed by the
/// leaf, the list form `0x0110` in two classes, and the three shapes of the other
/// wraps (no wrap fields, a share set, a passphrase's cost).
fn good_envelopes() -> Vec<Vec<u8>> {
    let key = hybrid();
    let pair = SealKey::Hybrid {
        recipient: key.public_key(),
        kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
    };
    let pair = seal(&seal_params(), pair, b"payload", &mut rng()).expect("seal");
    let hkdf = [&[1u8][..], &[0xa5; 32]].concat();
    let cost = Argon2Cost::RFC9106_SECOND;
    let argon2 = [
        &[2u8][..],
        &cost.m_kib.to_be_bytes(),
        &cost.t.to_be_bytes(),
        &[cost.p],
        &[0xa5; 32],
    ]
    .concat();
    let shamir = [&[2u8, 3][..], &[0x5a; 16]].concat();
    let mut all = vec![
        pair.to_bytes(),
        list_bytes(CapsuleClass::KeptForYears, &real_parts(&[X, M])),
        list_bytes(CapsuleClass::ToSomeoneElse, &real_parts(&[X])),
        header_bytes(WrapType::SymmetricKek, &hkdf, &[]),
        header_bytes(WrapType::ShamirRecovery, &hkdf, &shamir),
        header_bytes(WrapType::Passphrase, &argon2, &[]),
    ];
    for bytes in &mut all[3..] {
        bytes.extend_from_slice(&[0x77; 48]);
    }
    all
}

/// Both readers over one input. They give the same refusal, or the same header:
/// every field the borrowed reader shows is the owning reader's. Says whether the
/// input was accepted.
fn both_readers_agree(bytes: &[u8]) -> bool {
    match (Header::parse_prefix(bytes), HeaderRef::parse_prefix(bytes)) {
        (Ok((header, len)), Ok(seen)) => {
            let params = &header.wrap_params;
            assert_eq!(seen.header_len, len);
            assert_eq!(
                (seen.suite, seen.wrap, seen.purpose, seen.epoch),
                (header.suite, header.wrap, header.purpose, header.epoch)
            );
            assert_eq!(
                [seen.key_id, seen.recipient, seen.vault_id],
                [&header.key_id[..], &header.recipient, &header.vault_id]
            );
            assert_eq!(seen.exchange, params.exchange());
            assert_eq!(seen.ciphertext_len, header.ciphertext_len);
            assert_eq!(seen.envelope_len(), len + header.ciphertext_len as usize);
            let ids: Vec<AlgorithmId> = params.encapsulations().iter().map(|p| p.0).collect();
            assert_eq!(seen.algorithms().collect::<Vec<_>>(), ids);
            let class = match params {
                WrapParams::Parts(list) => Some(list.class),
                _ => None,
            };
            assert_eq!(seen.class(), class);
            true
        }
        (Err(owning), Err(borrowed)) => {
            assert_eq!(owning, borrowed);
            false
        }
        (owning, borrowed) => panic!("the readers differ: {owning:?} and {borrowed:?}"),
    }
}

/// The promise: the borrowed reader answers what the owning reader answers, accept
/// or the same refusal, for a good header of each form, for the header cut at every
/// length, lengthened, and with every byte altered five ways (whole, and cut one
/// byte short, so a bad field and a short header meet in one input).
#[test]
fn the_borrowed_reader_answers_as_the_owning_reader() {
    for good in good_envelopes() {
        assert!(both_readers_agree(&good), "a good envelope is accepted");
        let (_, header_len) = Header::parse_prefix(&good).expect("good");
        assert_eq!(
            HeaderRef::parse_prefix(&good).expect("good").envelope_len(),
            good.len(),
            "the exact extent of a whole envelope"
        );
        let header = &good[..header_len];
        assert!(both_readers_agree(header), "the header alone is accepted");
        for cut in 0..header_len {
            assert!(!both_readers_agree(&header[..cut]), "cut at {cut}");
        }
        let lengthened = [&good[..], &[0x77]].concat();
        assert!(both_readers_agree(&lengthened), "what follows is not read");

        let (mut accepted, mut refused) = (0, 0);
        let mut altered = header.to_vec();
        for at in 0..header_len {
            let byte = header[at];
            for other in [byte ^ 1, byte ^ 0x80, 0, 0xff, byte.wrapping_add(1)] {
                altered[at] = other;
                match both_readers_agree(&altered) {
                    true => accepted += 1,
                    false => refused += 1,
                }
                both_readers_agree(&altered[..header_len - 1]);
            }
            altered[at] = byte;
        }
        // Both sides are met: a changed salt or nonce still reads, a changed magic never.
        assert!(accepted > 0 && refused > 0, "{accepted} and {refused}");
    }
}

/// The door: the key-free check of a policy refuses exactly what an open refuses,
/// with the same words, for each of its eight conditions; what it passes, the open
/// opens.
#[test]
fn the_key_free_policy_check_refuses_what_an_open_refuses() {
    let key = hybrid();
    let pair = SealKey::Hybrid {
        recipient: key.public_key(),
        kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
    };
    let envelope = seal(&seal_params(), pair, b"payload", &mut rng()).expect("seal");
    let good = OpenPolicy {
        purpose: Purpose::EscrowRecipient,
        vault_id: VAULT,
        recipient: RECIPIENT,
        key_id: KEY_ID,
        wraps: &[WrapType::HybridCapsule],
        aead_suites: &[SuiteId::XCHACHA20POLY1305_V1],
        kem_suites: &[SuiteId::KEM_X25519_MLKEM1024_V1],
        min_epoch: 2,
        argon2_max: Argon2Cost::RFC9106_SECOND,
    };
    assert_eq!(good.check_header(envelope.header()), Ok(()));
    assert!(envelope.open(OpenKey::Hybrid(&key), &good).is_ok());
    let refused = [
        OpenPolicy {
            aead_suites: &[SuiteId::AES256GCM_V1],
            ..good
        },
        OpenPolicy {
            wraps: &[WrapType::SymmetricKek],
            ..good
        },
        OpenPolicy {
            kem_suites: &[SuiteId::KEM_PART_LIST_V1],
            ..good
        },
        OpenPolicy {
            min_epoch: 3,
            ..good
        },
        OpenPolicy {
            purpose: Purpose::VaultDek,
            ..good
        },
        OpenPolicy {
            vault_id: b"vault-2",
            ..good
        },
        OpenPolicy {
            recipient: b"escrow-f",
            ..good
        },
        OpenPolicy {
            key_id: b"recipient-key-2",
            ..good
        },
    ];
    let mut refusals = Vec::new();
    for policy in &refused {
        let refusal = policy
            .check_header(envelope.header())
            .expect_err("the policy refuses");
        let opened = envelope.open(OpenKey::Hybrid(&key), policy).map(|_| ());
        assert_eq!(opened, Err(refusal.clone()));
        refusals.push(refusal);
    }
    refusals.dedup();
    assert_eq!(refusals.len(), refused.len(), "one refusal per condition");
}
