use super::*;
use crate::envelope::{
    ENVELOPE_FORMAT, Envelope, FOR_A_MACHINE, ReceivingKey, SEAL_ID_LEN, Sealing, associated_data,
    header, seal_for, seal_for_from, seal_parts_with_secret, seal_with_from, stream,
};
use crate::inventory::{
    ActiveKeyRecords, CapsuleContext, HandedKeyRecord, KeyRecordsToOpen, NamedRecord, OpenContext,
    Protects, key_record_reference,
};
use crate::keystore::PURPOSE_FILE_PIECE;
use crate::policy::{self, CapsuleClass, Policy, PolicyRead, PolicyStanding, Span};
use crate::{AlgorithmId, Keystore};
use core_base::fingerprint::{Id, Purpose};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TEST_PURPOSE_A: Purpose = Purpose::new("test.hedge.purpose_a");
const TEST_PURPOSE_B: Purpose = Purpose::new("test.hedge.purpose_b");
const REPLAY_PURPOSE: Purpose = Purpose::new("test.hedge.replayed");
const RECEIVES: &str = "test.hedge.receives";
const BETWEEN: CapsuleClass = CapsuleClass::BetweenYourMachines;
const PAIR_LIST: [AlgorithmId; 2] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024];
const EVERY_ROW: [AlgorithmId; 4] = [
    AlgorithmId::X25519,
    AlgorithmId::ML_KEM_1024,
    AlgorithmId::FRODO_KEM_1344_AES,
    AlgorithmId::HQC_5,
];

/// Deterministic generator that replays the exact same byte stream when reset to `Replayed(0)`,
/// modeling a machine or VM restored twice from one snapshot.
#[derive(Clone)]
struct Replayed(u64);

impl rand_core::TryRng for Replayed {
    type Error = leaf_crypto::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut b = [0u8; 4];
        self.try_fill_bytes(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut b = [0u8; 8];
        self.try_fill_bytes(&mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), Self::Error> {
        for chunk in out.chunks_mut(32) {
            self.0 += 1;
            let digest = Id::of(REPLAY_PURPOSE, &[&self.0.to_be_bytes()]);
            chunk.copy_from_slice(&digest.as_bytes()[..chunk.len()]);
        }
        Ok(())
    }
}

impl TryCryptoRng for Replayed {}

fn replayed_draw(start: u64) -> impl FnMut(&mut [u8]) -> Result<(), leaf_crypto::Error> {
    let mut rng = Replayed(start);
    move |bytes| rand_core::TryRng::try_fill_bytes(&mut rng, bytes)
}

struct FailingRng;

impl rand_core::TryRng for FailingRng {
    type Error = leaf_crypto::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Err(leaf_crypto::Error::Rng)
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Err(leaf_crypto::Error::Rng)
    }

    fn try_fill_bytes(&mut self, _out: &mut [u8]) -> Result<(), Self::Error> {
        Err(leaf_crypto::Error::Rng)
    }
}

impl TryCryptoRng for FailingRng {}

#[derive(Clone)]
struct TestRecord {
    id: Id,
    recipient: Id,
    purpose: &'static str,
    algorithm: AlgorithmId,
    public: Vec<u8>,
}

struct TestRecords(Vec<TestRecord>);

impl ActiveKeyRecords for TestRecords {
    fn active_set(&self, recipient: Id, purpose: &str) -> Vec<HandedKeyRecord<'_>> {
        self.0
            .iter()
            .filter(|r| r.recipient == recipient && r.purpose == purpose)
            .map(|r| HandedKeyRecord {
                id: r.id,
                recipient: r.recipient,
                purpose: r.purpose,
                algorithm: r.algorithm,
                public: &r.public,
            })
            .collect()
    }
}

impl KeyRecordsToOpen for TestRecords {
    fn record_named(&self, recipient: Id, reference: [u8; 16]) -> NamedRecord<'_> {
        match self
            .0
            .iter()
            .find(|r| r.recipient == recipient && key_record_reference(&r.id) == reference)
        {
            Some(r) => NamedRecord::Opens(HandedKeyRecord {
                id: r.id,
                recipient: r.recipient,
                purpose: r.purpose,
                algorithm: r.algorithm,
                public: &r.public,
            }),
            None => NamedRecord::NotTheRecipients,
        }
    }
}

struct TestMachine {
    keystore: Keystore,
    receiving: ReceivingKey,
    id: Id,
    records: TestRecords,
}

fn make_machine(name: &str, list: &[AlgorithmId]) -> TestMachine {
    let mut keystore = Keystore::in_memory();
    let receiving = keystore.receiving_key().unwrap();
    let id = Id::of(TEST_PURPOSE_A, &[name.as_bytes()]);
    let mut os = |bytes: &mut [u8]| {
        bytes.copy_from_slice(&Keystore::random(bytes.len()));
        Ok(())
    };
    let records = list
        .iter()
        .map(|algorithm| {
            let public = match receiving
                .parts()
                .into_iter()
                .find(|(of, _)| of == algorithm)
            {
                Some((_, public)) => public,
                None => keystore.make_part_key(*algorithm, &mut os).unwrap().1,
            };
            let record_id = Id::of(
                TEST_PURPOSE_A,
                &[name.as_bytes(), &algorithm.0.to_be_bytes(), &public],
            );
            TestRecord {
                id: record_id,
                recipient: id,
                purpose: RECEIVES,
                algorithm: *algorithm,
                public,
            }
        })
        .collect();
    TestMachine {
        keystore,
        receiving,
        id,
        records: TestRecords(records),
    }
}

fn revision_2_policy(written: &[AlgorithmId]) -> PolicyRead {
    let mut pol = Policy::default_of_the_build().next_revision();
    for class in &mut pol.classes {
        class.written = written.to_vec();
        class.read = vec![
            Span {
                list: PAIR_LIST.to_vec(),
                from: 1,
                to: 1,
            },
            Span {
                list: written.to_vec(),
                from: 2,
                to: 2,
            },
        ];
    }
    PolicyRead {
        value: pol.to_value(),
        standing: PolicyStanding::Settled,
        restored_copy: false,
        heads: Vec::new(),
    }
}

fn xor(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).map(|(x, y)| x ^ y).collect()
}

fn ciphertext_body(leaf_bytes: &[u8], payload_len: usize) -> Vec<u8> {
    let tag_len = leaf_crypto::TAG_LEN;
    leaf_bytes[leaf_bytes.len() - payload_len - tag_len..leaf_bytes.len() - tag_len].to_vec()
}

fn kdf_salt(env: &leaf_crypto::Envelope) -> [u8; 32] {
    match env.header().kdf {
        leaf_crypto::Kdf::HkdfSha256 { salt }
        | leaf_crypto::Kdf::Argon2idHkdfSha256 { salt, .. } => salt,
    }
}

/// Unpacks a single-part `core-secret` envelope into `(seal_id, inner leaf bytes, parsed leaf)`.
fn unpack_single_part(
    env: &Envelope,
    list_class: Option<CapsuleClass>,
) -> ([u8; SEAL_ID_LEN], Vec<u8>, leaf_crypto::Envelope) {
    let raw = env.as_bytes();
    assert_eq!(raw[0], ENVELOPE_FORMAT);
    let seal_id: [u8; SEAL_ID_LEN] = raw[1..1 + SEAL_ID_LEN].try_into().unwrap();
    let len = u32::from_le_bytes(
        raw[1 + SEAL_ID_LEN..1 + SEAL_ID_LEN + 4]
            .try_into()
            .unwrap(),
    ) as usize;
    let leaf_bytes = raw[1 + SEAL_ID_LEN + 4..].to_vec();
    assert_eq!(leaf_bytes.len(), len);
    let parsed = match list_class {
        Some(class) => leaf_crypto::Envelope::parse_as_class(&leaf_bytes, class, &[]).unwrap(),
        None => leaf_crypto::Envelope::parse(&leaf_bytes).unwrap(),
    };
    (seal_id, leaf_bytes, parsed)
}

fn assert_distinct_leaf_parts(
    label: &str,
    a: &Envelope,
    b: &Envelope,
    list_class: Option<CapsuleClass>,
    payload_len: usize,
) {
    let (id_a, raw_a, env_a) = unpack_single_part(a, list_class);
    let (id_b, raw_b, env_b) = unpack_single_part(b, list_class);
    assert_ne!(id_a, id_b, "{label}: seal_id must differ");
    assert_ne!(
        kdf_salt(&env_a),
        kdf_salt(&env_b),
        "{label}: salt must differ"
    );
    assert_ne!(
        env_a.header().nonce,
        env_b.header().nonce,
        "{label}: nonce must differ"
    );
    assert_ne!(
        ciphertext_body(&raw_a, payload_len),
        ciphertext_body(&raw_b, payload_len),
        "{label}: ciphertext must differ"
    );
    let enc_a = env_a.header().wrap_params.encapsulations();
    let enc_b = env_b.header().wrap_params.encapsulations();
    if enc_a.len() == enc_b.len() {
        for ((alg_a, bytes_a), (alg_b, bytes_b)) in enc_a.iter().zip(&enc_b) {
            if alg_a == alg_b {
                assert_ne!(
                    bytes_a, bytes_b,
                    "{label}: encapsulation for {alg_a:?} must differ"
                );
            }
        }
    }
}

/// Proof (a): repeated deterministic RNG source with the SAME kept machine secret.
///
/// Covers BOTH default pair (`0x0101`) AND 4-part list (`SealKey::Parts`), includes the negative
/// control proving unhedged `leaf_crypto::seal` breaks with `xor(ct_a, ct_b) == xor(a, b)`,
/// verifies every bound field and kept machine secret independently perturbs key/nonce/capsule,
/// covers streaming seals, and proves fail-closed behavior on RNG error.
#[test]
fn hedged_repeated_draw_protects_pair_and_list_and_bound_fields() {
    let (a, b) = (
        *b"the first data key, 32 bytes lng",
        *b"another data key, also 32 bytes!",
    );
    assert_eq!(a.len(), b.len());

    let m = make_machine("receiver", &EVERY_ROW);
    let m_other = make_machine("other-receiver", &EVERY_ROW);
    let pair_policy = PolicyRead::never_changed();
    let list_policy = revision_2_policy(&EVERY_ROW);

    // ---- 1. Default pair (0x0101): negative control + hedged proof ----
    let hybrid_pk = leaf_crypto::HybridPublicKey::from_bytes(m.receiving.as_bytes()).unwrap();
    let pair_leaf_params = header(
        FOR_A_MACHINE,
        policy::REVISION_1_PAYLOAD_CIPHER,
        policy::REVISION_1,
    );
    let pair_key = || leaf_crypto::SealKey::Hybrid {
        recipient: &hybrid_pk,
        kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1,
    };

    // Negative control: bare unhedged `leaf_crypto::seal` with Replayed(0) leaks a XOR b!
    let bare_a = leaf_crypto::seal(&pair_leaf_params, pair_key(), &a, &mut Replayed(0)).unwrap();
    let bare_b = leaf_crypto::seal(&pair_leaf_params, pair_key(), &b, &mut Replayed(0)).unwrap();
    assert_eq!(
        bare_a.header().nonce,
        bare_b.header().nonce,
        "negative control (pair): unhedged replayed draw repeats nonce"
    );
    assert_eq!(
        kdf_salt(&bare_a),
        kdf_salt(&bare_b),
        "negative control (pair): unhedged replayed draw repeats salt"
    );
    assert_eq!(
        xor(
            &ciphertext_body(&bare_a.to_bytes(), a.len()),
            &ciphertext_body(&bare_b.to_bytes(), b.len()),
        ),
        xor(&a, &b),
        "negative control (pair): unhedged replayed draw leaks payload XOR"
    );

    // Positive hedged proof through `core-secret`'s public `seal_for_from` (same kept secret).
    let pair_ctx = CapsuleContext::between_machines(Protects::Payload);
    let (hedged_pair_a, _) = seal_for_from(
        &pair_policy,
        &pair_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"bind-1",
        &a,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts();
    let (hedged_pair_b, _) = seal_for_from(
        &pair_policy,
        &pair_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"bind-1",
        &b,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts();
    assert_distinct_leaf_parts(
        "pair distinct payloads",
        &hedged_pair_a,
        &hedged_pair_b,
        None,
        a.len(),
    );
    let (_, raw_pa, _) = unpack_single_part(&hedged_pair_a, None);
    let (_, raw_pb, _) = unpack_single_part(&hedged_pair_b, None);
    assert_ne!(
        xor(
            &ciphertext_body(&raw_pa, a.len()),
            &ciphertext_body(&raw_pb, b.len())
        ),
        xor(&a, &b),
        "hedged pair must not share keystream under replayed draw"
    );
    assert_eq!(
        m.keystore
            .open_sealed_for_this_machine(&pair_policy, TEST_PURPOSE_A, b"bind-1", &hedged_pair_a)
            .unwrap(),
        a
    );
    assert_eq!(
        m.keystore
            .open_sealed_for_this_machine(&pair_policy, TEST_PURPOSE_A, b"bind-1", &hedged_pair_b)
            .unwrap(),
        b
    );

    // ---- 2. Four-part list (SealKey::Parts): negative control + hedged proof ----
    let rows: Vec<_> = EVERY_ROW
        .iter()
        .map(|id| leaf_crypto::algorithm(*id).unwrap())
        .collect();
    let part_recipients: Vec<leaf_crypto::PartRecipient<'_>> = rows
        .iter()
        .zip(&m.records.0)
        .map(|(part, rec)| leaf_crypto::PartRecipient {
            part,
            public_key: &rec.public,
            key_record: key_record_reference(&rec.id),
        })
        .collect();
    let list_leaf_params = header(FOR_A_MACHINE, policy::REVISION_1_PAYLOAD_CIPHER, 2);
    let list_key = || leaf_crypto::SealKey::Parts {
        class: BETWEEN,
        recipients: &part_recipients,
    };

    // Negative control: bare unhedged `leaf_crypto::seal` on 4-part list leaks a XOR b!
    let bare_la = leaf_crypto::seal(&list_leaf_params, list_key(), &a, &mut Replayed(0)).unwrap();
    let bare_lb = leaf_crypto::seal(&list_leaf_params, list_key(), &b, &mut Replayed(0)).unwrap();
    assert_eq!(
        bare_la.header().nonce,
        bare_lb.header().nonce,
        "negative control (4-part list): unhedged replayed draw repeats nonce"
    );
    assert_eq!(
        xor(
            &ciphertext_body(&bare_la.to_bytes(), a.len()),
            &ciphertext_body(&bare_lb.to_bytes(), b.len()),
        ),
        xor(&a, &b),
        "negative control (4-part list): unhedged replayed draw leaks payload XOR"
    );

    // Positive hedged proof through `core-secret`'s public `seal_for_from` for 4-part list.
    let list_ctx = CapsuleContext {
        key_records: Some(&m.records),
        expected_slot: Some((m.id, RECEIVES)),
        ..CapsuleContext::between_machines(Protects::Payload)
    };
    let (hedged_list_a, _) = seal_for_from(
        &list_policy,
        &list_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"bind-1",
        &a,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts();
    let (hedged_list_b, _) = seal_for_from(
        &list_policy,
        &list_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"bind-1",
        &b,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts();
    assert_distinct_leaf_parts(
        "4-part list distinct payloads",
        &hedged_list_a,
        &hedged_list_b,
        Some(BETWEEN),
        a.len(),
    );
    let (_, raw_la, env_la) = unpack_single_part(&hedged_list_a, Some(BETWEEN));
    let (_, raw_lb, env_lb) = unpack_single_part(&hedged_list_b, Some(BETWEEN));
    assert_eq!(env_la.header().wrap_params.encapsulations().len(), 4);
    assert_eq!(env_lb.header().wrap_params.encapsulations().len(), 4);
    assert_ne!(
        xor(
            &ciphertext_body(&raw_la, a.len()),
            &ciphertext_body(&raw_lb, b.len())
        ),
        xor(&a, &b),
        "hedged 4-part list must not share keystream under replayed draw"
    );
    let open_ctx = OpenContext {
        by_role: BETWEEN,
        declared: None,
        key_records: &m.records,
        slot: (m.id, RECEIVES),
    };
    assert_eq!(
        m.keystore
            .open_sealed_to_key_records(
                &list_policy,
                &open_ctx,
                TEST_PURPOSE_A,
                b"bind-1",
                &hedged_list_a
            )
            .unwrap(),
        a
    );
    assert_eq!(
        m.keystore
            .open_sealed_to_key_records(
                &list_policy,
                &open_ctx,
                TEST_PURPOSE_A,
                b"bind-1",
                &hedged_list_b
            )
            .unwrap(),
        b
    );

    // ---- 3. Changing ANY bound field or the kept machine secret perturbs key/nonce/capsule ----
    let secret_1 = [9u8; 32];
    let secret_2 = [10u8; 32];
    let base_params = leaf_crypto::SealParams {
        suite: leaf_crypto::SuiteId::XCHACHA20POLY1305_V1,
        purpose: FOR_A_MACHINE,
        epoch: 2,
        key_id: b"key-1",
        recipient: b"rcpt-1",
        vault_id: b"vault-1",
    };
    let seal_pair = |params: &leaf_crypto::SealParams<'_>,
                     pk: &leaf_crypto::HybridPublicKey,
                     purpose: Purpose,
                     binding: &[u8],
                     secret: &[u8; 32]| {
        seal_parts_with_secret(
            params,
            &|| leaf_crypto::SealKey::Hybrid {
                recipient: pk,
                kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1,
            },
            purpose,
            binding,
            &a,
            leaf_crypto::MAX_PLAINTEXT_LEN,
            secret,
            &mut Replayed(0),
        )
        .unwrap()
    };
    let base = seal_pair(
        &base_params,
        &hybrid_pk,
        TEST_PURPOSE_A,
        b"bind-1",
        &secret_1,
    );
    let other_hybrid_pk =
        leaf_crypto::HybridPublicKey::from_bytes(m_other.receiving.as_bytes()).unwrap();

    let pair_variants: [(&str, Envelope); 9] = [
        (
            "machine_secret",
            seal_pair(
                &base_params,
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-1",
                &secret_2,
            ),
        ),
        (
            "suite (cipher)",
            seal_pair(
                &leaf_crypto::SealParams {
                    suite: leaf_crypto::SuiteId::AES256GCM_V1,
                    ..base_params
                },
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-1",
                &secret_1,
            ),
        ),
        (
            "leaf purpose",
            seal_pair(
                &leaf_crypto::SealParams {
                    purpose: leaf_crypto::Purpose::EscrowRecipient,
                    ..base_params
                },
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-1",
                &secret_1,
            ),
        ),
        (
            "epoch (policy revision)",
            seal_pair(
                &leaf_crypto::SealParams {
                    epoch: 3,
                    ..base_params
                },
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-1",
                &secret_1,
            ),
        ),
        (
            "header key_id",
            seal_pair(
                &leaf_crypto::SealParams {
                    key_id: b"key-2",
                    ..base_params
                },
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-1",
                &secret_1,
            ),
        ),
        (
            "header recipient",
            seal_pair(
                &leaf_crypto::SealParams {
                    recipient: b"rcpt-2",
                    ..base_params
                },
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-1",
                &secret_1,
            ),
        ),
        (
            "header vault_id",
            seal_pair(
                &leaf_crypto::SealParams {
                    vault_id: b"vault-2",
                    ..base_params
                },
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-1",
                &secret_1,
            ),
        ),
        (
            "Secret purpose",
            seal_pair(
                &base_params,
                &hybrid_pk,
                TEST_PURPOSE_B,
                b"bind-1",
                &secret_1,
            ),
        ),
        (
            "binding",
            seal_pair(
                &base_params,
                &hybrid_pk,
                TEST_PURPOSE_A,
                b"bind-2",
                &secret_1,
            ),
        ),
    ];
    for (label, variant) in &pair_variants {
        assert_distinct_leaf_parts(label, &base, variant, None, a.len());
    }
    let other_rcpt = seal_pair(
        &base_params,
        &other_hybrid_pk,
        TEST_PURPOSE_A,
        b"bind-1",
        &secret_1,
    );
    assert_distinct_leaf_parts("receiving public key", &base, &other_rcpt, None, a.len());

    // List-specific bound fields: CapsuleClass and key_record reference.
    let base_list = seal_parts_with_secret(
        &list_leaf_params,
        &list_key,
        TEST_PURPOSE_A,
        b"bind-1",
        &a,
        leaf_crypto::MAX_PLAINTEXT_LEN,
        &secret_1,
        &mut Replayed(0),
    )
    .unwrap();
    let other_class_list = seal_parts_with_secret(
        &list_leaf_params,
        &|| leaf_crypto::SealKey::Parts {
            class: CapsuleClass::KeptForYears,
            recipients: &part_recipients,
        },
        TEST_PURPOSE_A,
        b"bind-1",
        &a,
        leaf_crypto::MAX_PLAINTEXT_LEN,
        &secret_1,
        &mut Replayed(0),
    )
    .unwrap();
    let (id_bl, raw_bl, env_bl) = unpack_single_part(&base_list, Some(BETWEEN));
    let (id_oc, raw_oc, env_oc) =
        unpack_single_part(&other_class_list, Some(CapsuleClass::KeptForYears));
    assert_ne!(id_bl, id_oc);
    assert_ne!(kdf_salt(&env_bl), kdf_salt(&env_oc));
    assert_ne!(env_bl.header().nonce, env_oc.header().nonce);
    assert_ne!(
        ciphertext_body(&raw_bl, a.len()),
        ciphertext_body(&raw_oc, a.len())
    );

    let mut alt_recipients = part_recipients.clone();
    alt_recipients[0].key_record[0] ^= 0xff;
    let other_key_rec_list = seal_parts_with_secret(
        &list_leaf_params,
        &|| leaf_crypto::SealKey::Parts {
            class: BETWEEN,
            recipients: &alt_recipients,
        },
        TEST_PURPOSE_A,
        b"bind-1",
        &a,
        leaf_crypto::MAX_PLAINTEXT_LEN,
        &secret_1,
        &mut Replayed(0),
    )
    .unwrap();
    assert_distinct_leaf_parts(
        "list key_record reference",
        &base_list,
        &other_key_rec_list,
        Some(BETWEEN),
        a.len(),
    );

    // Symmetric KEK bound field + streaming seal with Replayed(0).
    let (k1, k2) = ([1u8; 32], [2u8; 32]);
    let sym_1 = seal_with_from(
        &k1,
        PURPOSE_FILE_PIECE,
        &1u64.to_le_bytes(),
        &a,
        &mut Replayed(0),
    )
    .unwrap();
    let sym_2 = seal_with_from(
        &k2,
        PURPOSE_FILE_PIECE,
        &1u64.to_le_bytes(),
        &a,
        &mut Replayed(0),
    )
    .unwrap();
    assert_distinct_leaf_parts("symmetric KEK", &sym_1, &sym_2, None, a.len());

    let stream_seal = |key: &[u8; 32], piece: u64, payload: &[u8]| {
        let mut out = Vec::new();
        stream::seal(
            key,
            piece,
            payload.len(),
            &mut out,
            |w| w.write_all(payload),
            &mut Replayed(0),
        )
        .unwrap();
        Envelope::from_bytes(out).unwrap()
    };
    let st_a = stream_seal(&k1, 7, &a);
    let st_b = stream_seal(&k1, 7, &b);
    let st_piece = stream_seal(&k1, 8, &a);
    let st_key = stream_seal(&k2, 7, &a);
    assert_distinct_leaf_parts("stream distinct payloads", &st_a, &st_b, None, a.len());
    assert_distinct_leaf_parts("stream distinct piece", &st_a, &st_piece, None, a.len());
    assert_distinct_leaf_parts("stream distinct key", &st_a, &st_key, None, a.len());
    let (_, raw_sa, _) = unpack_single_part(&st_a, None);
    let (_, raw_sb, _) = unpack_single_part(&st_b, None);
    assert_ne!(
        xor(
            &ciphertext_body(&raw_sa, a.len()),
            &ciphertext_body(&raw_sb, b.len())
        ),
        xor(&a, &b),
        "streamed seal must not share keystream under replayed draw"
    );

    // Multi-part boundary under a replayed draw: identical chunk 0 + distinct chunk 1 still
    // produces distinct part-1 nonces, salts, and keystreams (no XOR leak on later parts).
    let mp_a = *b"same-first-part!second-part-aaaa";
    let mp_b = *b"same-first-part!second-part-bbbb";
    let mp_params = crate::envelope::under_a_key();
    let mp_kek = leaf_crypto::Kek::from_bytes_ref(&k1);
    let mp_key_ctx = KeyContext::symmetric(&k1);
    let mp_env_a = crate::envelope::seal_parts_with_context(
        &mp_params,
        &mp_key_ctx,
        &|| leaf_crypto::SealKey::SymmetricKek(&mp_kek),
        PURPOSE_FILE_PIECE,
        &7u64.to_le_bytes(),
        &mp_a,
        16,
        &secret_1,
        &mut Replayed(0),
    )
    .unwrap();
    let mp_env_b = crate::envelope::seal_parts_with_context(
        &mp_params,
        &mp_key_ctx,
        &|| leaf_crypto::SealKey::SymmetricKek(&mp_kek),
        PURPOSE_FILE_PIECE,
        &7u64.to_le_bytes(),
        &mp_b,
        16,
        &secret_1,
        &mut Replayed(0),
    )
    .unwrap();
    let split_two = |env: &Envelope| {
        let raw = env.as_bytes();
        let len0 = u32::from_le_bytes(
            raw[1 + SEAL_ID_LEN..1 + SEAL_ID_LEN + 4]
                .try_into()
                .unwrap(),
        ) as usize;
        let off1 = 1 + SEAL_ID_LEN + 4 + len0;
        let len1 = u32::from_le_bytes(raw[off1..off1 + 4].try_into().unwrap()) as usize;
        let part1 = raw[off1 + 4..off1 + 4 + len1].to_vec();
        let parsed1 = leaf_crypto::Envelope::parse(&part1).unwrap();
        (part1, parsed1)
    };
    let (p1_raw_a, p1_env_a) = split_two(&mp_env_a);
    let (p1_raw_b, p1_env_b) = split_two(&mp_env_b);
    assert_ne!(kdf_salt(&p1_env_a), kdf_salt(&p1_env_b));
    assert_ne!(p1_env_a.header().nonce, p1_env_b.header().nonce);
    assert_ne!(
        xor(
            &ciphertext_body(&p1_raw_a, 16),
            &ciphertext_body(&p1_raw_b, 16),
        ),
        xor(&mp_a[16..], &mp_b[16..]),
        "multi-part part 1 must not share keystream under replayed draw"
    );

    // ---- 4. Fail-closed on RNG error ----
    assert!(matches!(
        draw_raw(&mut FailingRng),
        Err(leaf_crypto::Error::Rng)
    ));
    assert!(matches!(
        seal_with_from(&k1, TEST_PURPOSE_A, b"bind", &a, &mut FailingRng),
        Err(leaf_crypto::Error::Rng)
    ));
    let mut failing_draw = |_: &mut [u8]| Err(leaf_crypto::Error::Rng);
    assert!(
        seal_for_from(
            &pair_policy,
            &pair_ctx,
            &m.receiving,
            TEST_PURPOSE_A,
            b"bind",
            &a,
            &mut failing_draw,
        )
        .is_err()
    );
    assert!(
        stream::seal(
            &k1,
            1,
            a.len(),
            &mut Vec::new(),
            |w| w.write_all(&a),
            &mut FailingRng
        )
        .is_err()
    );
}

/// Proof (b): identical `(replayed_draw, machine_secret, bound_fields, payload)` yields identical
/// capsule bytes — the one thing a repeated draw still discloses (documented in `NOTES.md`).
#[test]
fn hedged_equal_inputs_repeat_produces_identical_capsule() {
    let payload = *b"the first data key, 32 bytes lng";
    let secret = [42u8; 32];
    let m = make_machine("equal-inputs", &EVERY_ROW);
    let pair_policy = PolicyRead::never_changed();
    let list_policy = revision_2_policy(&EVERY_ROW);

    // Default pair (0x0101): through public `seal_for_from` and with explicit machine secret.
    let pair_ctx = CapsuleContext::between_machines(Protects::Payload);
    let p1 = seal_for_from(
        &pair_policy,
        &pair_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"same-bind",
        &payload,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts()
    .0;
    let p2 = seal_for_from(
        &pair_policy,
        &pair_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"same-bind",
        &payload,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts()
    .0;
    assert_eq!(p1.as_bytes(), p2.as_bytes());

    let hybrid_pk = leaf_crypto::HybridPublicKey::from_bytes(m.receiving.as_bytes()).unwrap();
    let params = header(
        FOR_A_MACHINE,
        policy::REVISION_1_PAYLOAD_CIPHER,
        policy::REVISION_1,
    );
    let e1 = seal_parts_with_secret(
        &params,
        &|| leaf_crypto::SealKey::Hybrid {
            recipient: &hybrid_pk,
            kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1,
        },
        TEST_PURPOSE_A,
        b"same-bind",
        &payload,
        leaf_crypto::MAX_PLAINTEXT_LEN,
        &secret,
        &mut Replayed(0),
    )
    .unwrap();
    let e2 = seal_parts_with_secret(
        &params,
        &|| leaf_crypto::SealKey::Hybrid {
            recipient: &hybrid_pk,
            kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1,
        },
        TEST_PURPOSE_A,
        b"same-bind",
        &payload,
        leaf_crypto::MAX_PLAINTEXT_LEN,
        &secret,
        &mut Replayed(0),
    )
    .unwrap();
    assert_eq!(e1.as_bytes(), e2.as_bytes());

    // Four-part list (`SealKey::Parts`).
    let list_ctx = CapsuleContext {
        key_records: Some(&m.records),
        expected_slot: Some((m.id, RECEIVES)),
        ..CapsuleContext::between_machines(Protects::Payload)
    };
    let l1 = seal_for_from(
        &list_policy,
        &list_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"same-bind",
        &payload,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts()
    .0;
    let l2 = seal_for_from(
        &list_policy,
        &list_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"same-bind",
        &payload,
        &mut replayed_draw(0),
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts()
    .0;
    assert_eq!(l1.as_bytes(), l2.as_bytes());

    // Symmetric KEK & stream.
    let key = [7u8; 32];
    let mut s1 = Vec::new();
    let mut s2 = Vec::new();
    stream::seal(
        &key,
        5,
        payload.len(),
        &mut s1,
        |w| w.write_all(&payload),
        &mut Replayed(0),
    )
    .unwrap();
    stream::seal(
        &key,
        5,
        payload.len(),
        &mut s2,
        |w| w.write_all(&payload),
        &mut Replayed(0),
    )
    .unwrap();
    assert_eq!(s1, s2);
}

/// Proof (c): bidirectional wire compatibility between bare `leaf-crypto` and hedged `core-secret`
/// for BOTH default pair (`0x0101`) AND 4-part list (`SealKey::Parts`).
#[test]
fn hedged_capsules_are_bidirectionally_compatible_with_bare_leaf_crypto() {
    let payload = b"bidirectional compatibility payload";
    let m = make_machine("compat", &EVERY_ROW);
    let pair_policy = PolicyRead::never_changed();
    let list_policy = revision_2_policy(&EVERY_ROW);

    let frame_one = |seal_id: &[u8; SEAL_ID_LEN], leaf_bytes: &[u8]| {
        let mut out = Vec::with_capacity(1 + SEAL_ID_LEN + 4 + leaf_bytes.len());
        out.push(ENVELOPE_FORMAT);
        out.extend_from_slice(seal_id);
        out.extend_from_slice(&(leaf_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(leaf_bytes);
        Envelope::from_bytes(out).unwrap()
    };

    // ---- 1. Default pair (0x0101) ----
    let hybrid_pk = leaf_crypto::HybridPublicKey::from_bytes(m.receiving.as_bytes()).unwrap();
    let hybrid_sk = m.keystore.receiving_secret().unwrap();
    let pair_params = header(
        FOR_A_MACHINE,
        policy::REVISION_1_PAYLOAD_CIPHER,
        policy::REVISION_1,
    );
    let leaf_pair_open_policy = leaf_crypto::OpenPolicy {
        purpose: FOR_A_MACHINE,
        vault_id: pair_params.vault_id,
        recipient: pair_params.recipient,
        key_id: pair_params.key_id,
        wraps: &[leaf_crypto::WrapType::HybridCapsule],
        aead_suites: &[policy::REVISION_1_PAYLOAD_CIPHER],
        kem_suites: &[leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1],
        min_epoch: policy::REVISION_1,
        argon2_max: leaf_crypto::Argon2Cost::RFC9106_SECOND,
    };

    // Before -> After: bare unhedged `leaf_crypto::seal_with_aad` opens cleanly in `core-secret`.
    let seal_id_before = [0x33u8; SEAL_ID_LEN];
    let aad_before = associated_data(&seal_id_before, TEST_PURPOSE_A, b"compat-pair", 0, 1);
    let bare_pair = leaf_crypto::seal_with_aad(
        &pair_params,
        leaf_crypto::SealKey::Hybrid {
            recipient: &hybrid_pk,
            kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1,
        },
        payload,
        &aad_before,
        &mut Replayed(11),
    )
    .unwrap();
    let wrapped_before = frame_one(&seal_id_before, &bare_pair.to_bytes());
    assert_eq!(
        m.keystore
            .open_sealed_for_this_machine(
                &pair_policy,
                TEST_PURPOSE_A,
                b"compat-pair",
                &wrapped_before
            )
            .unwrap(),
        payload
    );

    // After -> Bare leaf: `core-secret`'s hedged capsule opens cleanly with bare `leaf_crypto`.
    let (hedged_pair, _) = seal_for(
        &pair_policy,
        &CapsuleContext::between_machines(Protects::Payload),
        &m.receiving,
        TEST_PURPOSE_A,
        b"compat-pair",
        payload,
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts();
    let (hedged_pair_id, _, parsed_pair) = unpack_single_part(&hedged_pair, None);
    let hedged_pair_aad = associated_data(&hedged_pair_id, TEST_PURPOSE_A, b"compat-pair", 0, 1);
    let opened_pair = parsed_pair
        .open_with_aad(
            leaf_crypto::OpenKey::Hybrid(&hybrid_sk),
            &leaf_pair_open_policy,
            &hedged_pair_aad,
        )
        .unwrap();
    assert_eq!(&*opened_pair, payload);

    // Direct `leaf_crypto::seal` + `HedgedRng` opens with bare `leaf_crypto::Envelope::open`.
    let mut direct_pair_rng = HedgedRng::from_draw([5u8; 32], &[6u8; 32], &[payload]);
    let direct_pair = leaf_crypto::seal(
        &pair_params,
        leaf_crypto::SealKey::Hybrid {
            recipient: &hybrid_pk,
            kem_suite: leaf_crypto::SuiteId::KEM_X25519_MLKEM1024_V1,
        },
        payload,
        &mut direct_pair_rng,
    )
    .unwrap();
    assert_eq!(
        &*leaf_crypto::Envelope::parse(&direct_pair.to_bytes())
            .unwrap()
            .open(
                leaf_crypto::OpenKey::Hybrid(&hybrid_sk),
                &leaf_pair_open_policy
            )
            .unwrap(),
        payload
    );

    // ---- 2. Four-part list (`SealKey::Parts`) ----
    let rows: Vec<_> = EVERY_ROW
        .iter()
        .map(|id| leaf_crypto::algorithm(*id).unwrap())
        .collect();
    let recipients: Vec<leaf_crypto::PartRecipient<'_>> = rows
        .iter()
        .zip(&m.records.0)
        .map(|(part, rec)| leaf_crypto::PartRecipient {
            part,
            public_key: &rec.public,
            key_record: key_record_reference(&rec.id),
        })
        .collect();
    let part_secrets: Vec<leaf_crypto::PartSecret> = m
        .records
        .0
        .iter()
        .map(|rec| m.keystore.part_secret(rec.algorithm, &rec.public).unwrap())
        .collect();
    let part_keys: Vec<leaf_crypto::PartKey<'_>> = rows
        .iter()
        .zip(&m.records.0)
        .zip(&part_secrets)
        .map(|((part, rec), secret)| leaf_crypto::PartKey {
            part,
            secret_key: secret,
            public_key: &rec.public,
        })
        .collect();
    let list_params = header(FOR_A_MACHINE, policy::REVISION_1_PAYLOAD_CIPHER, 2);
    let leaf_list_open_policy = leaf_crypto::OpenPolicy {
        kem_suites: &[leaf_crypto::CapsuleList::EXCHANGE],
        ..leaf_pair_open_policy
    };

    // Before -> After: bare unhedged `leaf_crypto::seal_with_aad` (list) opens in `core-secret`.
    let seal_id_list = [0x44u8; SEAL_ID_LEN];
    let aad_list = associated_data(&seal_id_list, TEST_PURPOSE_A, b"compat-list", 0, 1);
    let bare_list = leaf_crypto::seal_with_aad(
        &list_params,
        leaf_crypto::SealKey::Parts {
            class: BETWEEN,
            recipients: &recipients,
        },
        payload,
        &aad_list,
        &mut Replayed(22),
    )
    .unwrap();
    let wrapped_list_before = frame_one(&seal_id_list, &bare_list.to_bytes());
    let open_ctx = OpenContext {
        by_role: BETWEEN,
        declared: None,
        key_records: &m.records,
        slot: (m.id, RECEIVES),
    };
    assert_eq!(
        m.keystore
            .open_sealed_to_key_records(
                &list_policy,
                &open_ctx,
                TEST_PURPOSE_A,
                b"compat-list",
                &wrapped_list_before,
            )
            .unwrap(),
        payload
    );

    // After -> Bare leaf: hedged list capsule from `core-secret` opens with bare `leaf_crypto`.
    let list_ctx = CapsuleContext {
        key_records: Some(&m.records),
        expected_slot: Some((m.id, RECEIVES)),
        ..CapsuleContext::between_machines(Protects::Payload)
    };
    let (hedged_list, _) = seal_for(
        &list_policy,
        &list_ctx,
        &m.receiving,
        TEST_PURPOSE_A,
        b"compat-list",
        payload,
    )
    .and_then(Sealing::sealed)
    .unwrap()
    .into_parts();
    let (hedged_list_id, _, parsed_list) = unpack_single_part(&hedged_list, Some(BETWEEN));
    let hedged_list_aad = associated_data(&hedged_list_id, TEST_PURPOSE_A, b"compat-list", 0, 1);
    let opened_list = parsed_list
        .open_with_aad(
            leaf_crypto::OpenKey::Parts {
                class: BETWEEN,
                keys: &part_keys,
            },
            &leaf_list_open_policy,
            &hedged_list_aad,
        )
        .unwrap();
    assert_eq!(&*opened_list, payload);

    // Direct `leaf_crypto::seal` (list) + `HedgedRng` opens with bare `leaf_crypto::Envelope::open`.
    let mut direct_list_rng = HedgedRng::from_draw([7u8; 32], &[8u8; 32], &[payload]);
    let direct_list = leaf_crypto::seal(
        &list_params,
        leaf_crypto::SealKey::Parts {
            class: BETWEEN,
            recipients: &recipients,
        },
        payload,
        &mut direct_list_rng,
    )
    .unwrap();
    assert_eq!(
        &*leaf_crypto::Envelope::parse_as_class(&direct_list.to_bytes(), BETWEEN, &[])
            .unwrap()
            .open(
                leaf_crypto::OpenKey::Parts {
                    class: BETWEEN,
                    keys: &part_keys,
                },
                &leaf_list_open_policy,
            )
            .unwrap(),
        payload
    );
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn is_test_only_file(rel: &str) -> bool {
    rel == "tests.rs"
        || rel.ends_with("/tests.rs")
        || rel.ends_with("_tests.rs")
        || rel.starts_with("tests/")
        || rel.contains("/tests/")
        || rel == "scan/phrase_layouts.rs"
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Replaces Rust comments and string/char literal bodies with spaces while preserving newlines.
fn mask_comments_and_literals(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // Line comment.
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        // Block comment (possibly nested).
        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            let mut depth = 1usize;
            out.extend_from_slice(b"  ");
            i += 2;
            while i < b.len() && depth > 0 {
                if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else {
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
            continue;
        }
        // Raw string literal: `r#*"..."#*` or `br#*"..."#*` (not preceded by ident char).
        let prev_ident = i > 0 && is_ident_byte(b[i - 1]);
        if !prev_ident && (b[i] == b'r' || (b[i] == b'b' && b.get(i + 1) == Some(&b'r'))) {
            let r_at = if b[i] == b'b' { i + 1 } else { i };
            let mut j = r_at + 1;
            while j < b.len() && b[j] == b'#' {
                j += 1;
            }
            if b.get(j) == Some(&b'"') {
                let hashes = j - (r_at + 1);
                while i <= j {
                    out.push(b' ');
                    i += 1;
                }
                while i < b.len() {
                    if b[i] == b'"'
                        && b[i + 1..].iter().take(hashes).all(|&c| c == b'#')
                        && b.len() - (i + 1) >= hashes
                    {
                        for _ in 0..=hashes {
                            out.push(b' ');
                            i += 1;
                        }
                        break;
                    }
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
                continue;
            }
        }
        // Normal or byte string literal.
        if b[i] == b'"' || (!prev_ident && b[i] == b'b' && b.get(i + 1) == Some(&b'"')) {
            if b[i] == b'b' {
                out.push(b' ');
                i += 1;
            }
            out.push(b' ');
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' && i + 1 < b.len() {
                    out.push(b' ');
                    out.push(if b[i + 1] == b'\n' { b'\n' } else { b' ' });
                    i += 2;
                } else if b[i] == b'"' {
                    out.push(b' ');
                    i += 1;
                    break;
                } else {
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
            continue;
        }
        // Character/byte literal (distinguished from lifetime `'a`).
        if b[i] == b'\'' {
            let is_char = match (b.get(i + 1), b.get(i + 2)) {
                (Some(b'\\'), _) => true,
                (Some(_), Some(b'\'')) => true,
                _ => false,
            };
            if is_char {
                out.push(b' ');
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' && i + 1 < b.len() {
                        out.extend_from_slice(b"  ");
                        i += 2;
                    } else if b[i] == b'\'' {
                        out.push(b' ');
                        i += 1;
                        break;
                    } else {
                        out.push(b' ');
                        i += 1;
                    }
                }
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap()
}

/// Removes every `#[cfg(test)]`-gated item from already-masked Rust code, preserving line numbers.
fn strip_cfg_test_items(masked: &str) -> String {
    let mut out = masked.as_bytes().to_vec();
    let marker = b"#[cfg(test)]";
    let mut i = 0;
    while i + marker.len() <= out.len() {
        if &out[i..i + marker.len()] != marker {
            i += 1;
            continue;
        }
        let start = i;
        i += marker.len();
        // Advance through following attributes and header until top-level `;` or `{ ... }`.
        let mut paren = 0usize;
        let mut bracket = 0usize;
        while i < out.len() {
            match out[i] {
                b'(' => paren += 1,
                b')' => paren = paren.saturating_sub(1),
                b'[' => bracket += 1,
                b']' => bracket = bracket.saturating_sub(1),
                b';' if paren == 0 && bracket == 0 => {
                    i += 1;
                    break;
                }
                b'{' if paren == 0 && bracket == 0 => {
                    let mut brace = 1usize;
                    i += 1;
                    while i < out.len() && brace > 0 {
                        match out[i] {
                            b'{' => brace += 1,
                            b'}' => brace -= 1,
                            _ => {}
                        }
                        i += 1;
                    }
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        for byte in &mut out[start..i] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(out).unwrap()
}

/// Returns the name of the enclosing `fn <name>` at `target_line` (1-indexed), if any.
fn enclosing_fn_name(prod: &str, target_line: usize) -> Option<String> {
    let mut best = None;
    for (idx, line) in prod.lines().enumerate() {
        let lineno = idx + 1;
        if lineno > target_line {
            break;
        }
        if let Some(pos) = line.find("fn ")
            && (pos == 0 || !is_ident_byte(line.as_bytes()[pos - 1]))
        {
            let after = &line[pos + 3..];
            let name: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                best = Some(name);
            }
        }
    }
    best
}

/// Proof (d): single-choke-point structural enforcement and zeroization verification.
///
/// Scans every production Rust file in `core/core-secret/src/` to assert:
/// 1. Only `envelope/hedge.rs` calls `leaf_crypto::seal*` / `seal_with_aad*`, and every wrapper
///    there accepts ONLY `&mut HedgedRng`.
/// 2. Zero seal/save/deposit paths outside `envelope/hedge.rs` reference `getrandom::SysRng` or
///    `getrandom::fill`.
/// 3. Both `envelope.rs` and `envelope/stream.rs` route sealing through `hedge::HedgedRng`.
/// 4. `HedgedRng` implements `ZeroizeOnDrop` and wipes `seed` & `counter` cleanly.
#[test]
fn hedged_single_choke_point_blocks_bare_rng_in_all_seal_paths() {
    let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_root, &mut files);
    files.sort();
    assert!(!files.is_empty());

    let mut saw_hedge = false;
    let mut saw_envelope = false;
    let mut saw_stream = false;

    for path in files {
        let rel = path
            .strip_prefix(&src_root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_only_file(&rel) {
            continue;
        }
        let raw = std::fs::read_to_string(&path).unwrap();
        let prod = strip_cfg_test_items(&mask_comments_and_literals(&raw));

        // 1. Leaf sealing calls must exist ONLY in `envelope/hedge.rs`.
        for needle in [
            "leaf_crypto::seal",
            "seal_with_aad",
            "seal_with_aad_into",
            "seal_with_aad_in_place",
        ] {
            if rel != "envelope/hedge.rs" {
                assert!(
                    !prod.contains(needle),
                    "{rel}: production code must not call `{needle}` outside envelope/hedge.rs"
                );
            }
        }

        // 2. No bare `getrandom` or `SysRng` in any seal/save/deposit path outside `envelope/hedge.rs`.
        for (idx, line) in prod.lines().enumerate() {
            let lineno = idx + 1;
            if line.contains("getrandom") || line.contains("SysRng") {
                let func = enclosing_fn_name(&prod, lineno).unwrap_or_default();
                let allowed_non_seal = match rel.as_str() {
                    "envelope/hedge.rs" => true,
                    "envelope.rs" => func == "fill_random",
                    "lib.rs" => func == "sign_with",
                    "keystore.rs" => func == "sign_for_use",
                    _ => false,
                };
                assert!(
                    allowed_non_seal,
                    "{rel}:{lineno} (fn {func}): bare `getrandom` is forbidden in seal paths"
                );
            }
        }

        if rel == "envelope/hedge.rs" {
            saw_hedge = true;
            assert!(prod.contains("fn seal_part(") && prod.contains("rng: &mut HedgedRng"));
            assert!(prod.contains("fn seal_part_in_place("));
            // Verify every `seal_with_aad` call inside `hedge.rs` lives in `seal_part*`.
            for (idx, line) in prod.lines().enumerate() {
                if line.contains("seal_with_aad") {
                    let func = enclosing_fn_name(&prod, idx + 1).unwrap_or_default();
                    assert!(
                        func == "seal_part" || func == "seal_part_in_place",
                        "envelope/hedge.rs:{}: unexpected leaf seal in fn {func}",
                        idx + 1
                    );
                }
            }
        } else if rel == "envelope.rs" {
            saw_envelope = true;
            assert!(prod.contains("hedge::HedgedRng::for_part_with_secret"));
            assert!(prod.contains("hedge::seal_part("));
        } else if rel == "envelope/stream.rs" {
            saw_stream = true;
            assert!(prod.contains("hedge::HedgedRng::for_part_from_draw"));
            assert!(prod.contains("hedge::seal_part_in_place("));
        }
    }
    assert!(saw_hedge && saw_envelope && saw_stream);

    // 4. Compile-time `ZeroizeOnDrop` bound + runtime zeroization check + non-leaking Debug.
    fn assert_zeroize_on_drop<T: ZeroizeOnDrop>() {}
    assert_zeroize_on_drop::<HedgedRng>();
    assert_zeroize_on_drop::<KeyContext>();

    let mut rng = HedgedRng::from_draw([0xAB; 32], &[0xCD; 32], &[b"payload"]);
    let mut out = [0u8; 32];
    rand_core::TryRng::try_fill_bytes(&mut rng, &mut out).unwrap();
    assert_ne!(rng.seed, [0u8; 32]);
    assert_eq!(rng.counter, 1);
    assert_eq!(format!("{rng:?}"), "HedgedRng(..)");
    rng.zeroize();
    assert_eq!(rng.seed, [0u8; 32]);
    assert_eq!(rng.counter, 0);
}

/// Proof (e): hedged generator's own cost for 256 bytes of draws is under 10 microseconds
/// (median of 2,001 iterations, enforced under release builds).
#[test]
fn hedged_generator_under_ten_microseconds_per_seal() {
    let draw = *Id::of(TEST_PURPOSE_A, &[b"bench-draw"]).as_bytes();
    let secret = [9u8; 32];
    let payload = *b"the first data key, 32 bytes lng";
    let what: [&[u8]; 6] = [
        b"suite",
        b"purpose",
        b"epoch",
        b"vault",
        b"recipient",
        &payload,
    ];

    let mut times = Vec::with_capacity(2001);
    for _ in 0..2001 {
        let start = Instant::now();
        let mut g = HedgedRng::from_draw(black_box(draw), black_box(&secret), black_box(&what));
        let mut out = [0u8; 256];
        rand_core::TryRng::try_fill_bytes(&mut g, &mut out).unwrap();
        black_box(out);
        drop(g);
        times.push(start.elapsed());
    }
    times.sort_unstable();
    let median = times[1000];
    #[cfg(not(debug_assertions))]
    assert!(
        median < Duration::from_micros(10),
        "hedged generator median for 256 bytes was {:.2} us (limit 10 us)",
        median.as_secs_f64() * 1e6
    );
    let _ = (median, Duration::from_micros(10));
}
