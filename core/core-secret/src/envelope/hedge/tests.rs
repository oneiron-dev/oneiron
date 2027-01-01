use super::*;
use crate::envelope::{
    DrawRng, ENVELOPE_FORMAT, Envelope, FOR_A_MACHINE, SEAL_ID_LEN, Sealing, associated_data,
    header,
    list_form_tests::{BETWEEN, EVERY_ROW, Machine, machine, revision_2, settled},
    seal_for, seal_for_from, seal_parts_with_secret, seal_with_from, stream,
};
use crate::inventory::{CapsuleContext, Protects};
use crate::keystore::PURPOSE_FILE_PIECE;
use crate::policy::{self, CapsuleClass, PolicyRead};
use core_base::fingerprint::{Id, Purpose};
use leaf_crypto::{self as leaf, SealKey, SealParams, SuiteId};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TEST_PURPOSE_A: Purpose = Purpose::new("test.hedge.purpose_a");
const TEST_PURPOSE_B: Purpose = Purpose::new("test.hedge.purpose_b");
const REPLAY_PURPOSE: Purpose = Purpose::new("test.hedge.replayed");

const PAIR: SuiteId = SuiteId::KEM_X25519_MLKEM1024_V1;
const A: [u8; 32] = *b"the first data key, 32 bytes lng";
const B: [u8; 32] = *b"another data key, also 32 bytes!";

// A reset returns the same sequence of draws, as after restoring a snapshot.
fn replayed_draw(mut start: u64) -> impl FnMut(&mut [u8]) -> Result<(), leaf::Error> {
    move |out| {
        for chunk in out.chunks_mut(32) {
            start += 1;
            let digest = Id::of(REPLAY_PURPOSE, &[&start.to_be_bytes()]);
            chunk.copy_from_slice(&digest.as_bytes()[..chunk.len()]);
        }
        Ok(())
    }
}

fn pair_key(recipient: &leaf::HybridPublicKey) -> SealKey<'_> {
    SealKey::Hybrid {
        recipient,
        kem_suite: PAIR,
    }
}

struct Form<'a> {
    policy: PolicyRead,
    context: CapsuleContext<'a>,
    class: Option<CapsuleClass>,
}

fn forms(m: &Machine) -> [Form<'_>; 2] {
    [
        Form {
            policy: PolicyRead::never_changed(),
            context: CapsuleContext::between_machines(Protects::Payload),
            class: None,
        },
        Form {
            policy: settled(&revision_2(&EVERY_ROW)),
            context: m.sealing(),
            class: Some(BETWEEN),
        },
    ]
}

impl Form<'_> {
    fn replay(&self, m: &Machine, binding: &[u8], payload: &[u8]) -> Envelope {
        seal_for_from(
            &self.policy,
            &self.context,
            &m.receiving,
            TEST_PURPOSE_A,
            binding,
            payload,
            &mut replayed_draw(0),
        )
        .and_then(Sealing::sealed)
        .unwrap()
        .into_parts()
        .0
    }

    fn open(&self, m: &Machine, binding: &[u8], capsule: &Envelope) -> Vec<u8> {
        match self.class {
            None => m.keystore.open_sealed_for_this_machine(
                &self.policy,
                TEST_PURPOSE_A,
                binding,
                capsule,
            ),
            Some(_) => m.keystore.open_sealed_to_key_records(
                &self.policy,
                &m.opening(),
                TEST_PURPOSE_A,
                binding,
                capsule,
            ),
        }
        .unwrap()
    }
}

fn stream_seal(key: &[u8; 32], piece: u64, payload: &[u8]) -> Envelope {
    let mut out = Vec::new();
    stream::seal(
        key,
        piece,
        payload.len(),
        &mut out,
        |w| w.write_all(payload),
        &mut DrawRng(&mut replayed_draw(0)),
    )
    .unwrap();
    Envelope::from_bytes(out).unwrap()
}

fn xor(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).map(|(x, y)| x ^ y).collect()
}

fn ciphertext_body(leaf_bytes: &[u8], payload_len: usize) -> Vec<u8> {
    let tag_len = leaf::TAG_LEN;
    leaf_bytes[leaf_bytes.len() - payload_len - tag_len..leaf_bytes.len() - tag_len].to_vec()
}

fn kdf_salt(env: &leaf::Envelope) -> [u8; 32] {
    match env.header().kdf {
        leaf::Kdf::HkdfSha256 { salt } | leaf::Kdf::Argon2idHkdfSha256 { salt, .. } => salt,
    }
}

/// Unpacks a single-part `core-secret` envelope into `(seal_id, inner leaf bytes, parsed leaf)`.
fn unpack_single_part(
    env: &Envelope,
    list_class: Option<CapsuleClass>,
) -> ([u8; SEAL_ID_LEN], Vec<u8>, leaf::Envelope) {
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
        Some(class) => leaf::Envelope::parse_as_class(&leaf_bytes, class, &[]).unwrap(),
        None => leaf::Envelope::parse(&leaf_bytes).unwrap(),
    };
    (seal_id, leaf_bytes, parsed)
}

fn assert_distinct_leaf_parts(
    label: &str,
    a: &Envelope,
    b: &Envelope,
    list_class: Option<CapsuleClass>,
    payload_len: usize,
) -> (Vec<u8>, Vec<u8>) {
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
    if list_class.is_some() {
        assert_eq!((enc_a.len(), enc_b.len()), (4, 4));
    }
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
    (raw_a, raw_b)
}

#[test]
fn hedged_repeated_draw_protects_pair_and_list_and_bound_fields() {
    let (a, b) = (A, B);
    let m = machine("receiver", &EVERY_ROW);
    let hybrid_pk = leaf::HybridPublicKey::from_bytes(m.receiving.as_bytes()).unwrap();
    let pair_leaf_params = header(
        FOR_A_MACHINE,
        policy::REVISION_1_PAYLOAD_CIPHER,
        policy::REVISION_1,
    );
    let hybrid = || pair_key(&hybrid_pk);
    // The existing bare-seal controls exercise both wire formats.
    let bare_a = leaf_crypto::seal(
        &pair_leaf_params,
        hybrid(),
        &a,
        &mut DrawRng(&mut replayed_draw(0)),
    )
    .unwrap();
    let bare_b = leaf_crypto::seal(
        &pair_leaf_params,
        hybrid(),
        &b,
        &mut DrawRng(&mut replayed_draw(0)),
    )
    .unwrap();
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

    let part_recipients = m.recipients();
    let list_leaf_params = header(FOR_A_MACHINE, policy::REVISION_1_PAYLOAD_CIPHER, 2);
    let list_key = || leaf_crypto::SealKey::Parts {
        class: BETWEEN,
        recipients: &part_recipients,
    };

    let bare_la = leaf_crypto::seal(
        &list_leaf_params,
        list_key(),
        &a,
        &mut DrawRng(&mut replayed_draw(0)),
    )
    .unwrap();
    let bare_lb = leaf_crypto::seal(
        &list_leaf_params,
        list_key(),
        &b,
        &mut DrawRng(&mut replayed_draw(0)),
    )
    .unwrap();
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

    for form in forms(&m) {
        let binding = b"bind-1";
        let first = form.replay(&m, binding, &a);
        let second = form.replay(&m, binding, &b);
        let (raw_a, raw_b) =
            assert_distinct_leaf_parts("distinct payloads", &first, &second, form.class, a.len());
        assert_ne!(
            xor(
                &ciphertext_body(&raw_a, a.len()),
                &ciphertext_body(&raw_b, b.len())
            ),
            xor(&a, &b),
        );
        assert_eq!(form.open(&m, binding, &first), a);
        assert_eq!(form.open(&m, binding, &second), b);
    }

    let secret = [9; 32];
    let params = SealParams {
        suite: SuiteId::XCHACHA20POLY1305_V1,
        purpose: FOR_A_MACHINE,
        epoch: 2,
        key_id: b"key-1",
        recipient: b"rcpt-1",
        vault_id: b"vault-1",
    };
    let seal = |params: &SealParams<'_>,
                pk: &leaf::HybridPublicKey,
                purpose,
                binding: &[u8],
                secret: &[u8; 32]| {
        seal_parts_with_secret(
            params,
            &|| pair_key(pk),
            purpose,
            binding,
            &a,
            leaf::MAX_PLAINTEXT_LEN,
            secret,
            &mut DrawRng(&mut replayed_draw(0)),
        )
        .unwrap()
    };
    let default_header =
        |header: &SealParams<'_>| seal(header, &hybrid_pk, TEST_PURPOSE_A, b"bind-1", &secret);
    let base = default_header(&params);
    for (name, variant) in [
        (
            "suite",
            SealParams {
                suite: SuiteId::AES256GCM_V1,
                ..params
            },
        ),
        (
            "leaf purpose",
            SealParams {
                purpose: leaf::Purpose::EscrowRecipient,
                ..params
            },
        ),
        ("epoch", SealParams { epoch: 3, ..params }),
        (
            "key id",
            SealParams {
                key_id: b"key-2",
                ..params
            },
        ),
        (
            "recipient",
            SealParams {
                recipient: b"rcpt-2",
                ..params
            },
        ),
        (
            "vault",
            SealParams {
                vault_id: b"vault-2",
                ..params
            },
        ),
    ] {
        assert_distinct_leaf_parts(name, &base, &default_header(&variant), None, a.len());
    }
    let other = machine("other-receiver", &EVERY_ROW);
    let alternate = leaf::HybridPublicKey::from_bytes(other.receiving.as_bytes()).unwrap();
    for (name, recipient, purpose, binding, kept) in [
        (
            "machine secret",
            &hybrid_pk,
            TEST_PURPOSE_A,
            b"bind-1",
            &[10; 32],
        ),
        ("purpose", &hybrid_pk, TEST_PURPOSE_B, b"bind-1", &secret),
        ("binding", &hybrid_pk, TEST_PURPOSE_A, b"bind-2", &secret),
        (
            "receiving key",
            &alternate,
            TEST_PURPOSE_A,
            b"bind-1",
            &secret,
        ),
    ] {
        let variant = seal(&params, recipient, purpose, binding, kept);
        assert_distinct_leaf_parts(name, &base, &variant, None, a.len());
    }

    let list = |class, recipients: &[leaf::PartRecipient<'_>]| {
        seal_parts_with_secret(
            &list_leaf_params,
            &|| SealKey::Parts { class, recipients },
            TEST_PURPOSE_A,
            b"bind-1",
            &a,
            leaf::MAX_PLAINTEXT_LEN,
            &secret,
            &mut DrawRng(&mut replayed_draw(0)),
        )
        .unwrap()
    };
    let base_list = list(BETWEEN, &part_recipients);
    let other_class_list = list(CapsuleClass::KeptForYears, &part_recipients);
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

    let other_key_rec_list = list(BETWEEN, &alt_recipients);
    assert_distinct_leaf_parts(
        "record",
        &base_list,
        &other_key_rec_list,
        Some(BETWEEN),
        a.len(),
    );
}

#[test]
fn symmetric_and_streaming_seals_bind_keys_pieces_and_payloads() {
    let (k1, k2) = ([1u8; 32], [2u8; 32]);
    let (a, b) = (A, B);
    let sym = |k| {
        seal_with_from(
            k,
            PURPOSE_FILE_PIECE,
            &1u64.to_le_bytes(),
            &a,
            &mut DrawRng(&mut replayed_draw(0)),
        )
        .unwrap()
    };
    assert_distinct_leaf_parts("symmetric KEK", &sym(&k1), &sym(&k2), None, a.len());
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

    let multi = |payload: &[u8]| {
        crate::envelope::seal_parts_with_context(
            &mp_params,
            &mp_key_ctx,
            &|| SealKey::SymmetricKek(&mp_kek),
            PURPOSE_FILE_PIECE,
            &7u64.to_le_bytes(),
            payload,
            16,
            &[9; 32],
            &mut DrawRng(&mut replayed_draw(0)),
        )
        .unwrap()
    };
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
    let (p1_raw_a, p1_env_a) = split_two(&multi(&mp_a));
    let (p1_raw_b, p1_env_b) = split_two(&multi(&mp_b));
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
}

#[test]
fn all_seals_refuse_a_failed_draw() {
    let m = machine("failure", &EVERY_ROW);
    let mut fail = |_: &mut [u8]| Err(leaf::Error::Rng);
    assert!(matches!(
        draw_raw(&mut DrawRng(&mut fail)),
        Err(leaf::Error::Rng)
    ));
    let key = [1; 32];
    assert!(matches!(
        seal_with_from(&key, TEST_PURPOSE_A, b"bind", &A, &mut DrawRng(&mut fail)),
        Err(leaf::Error::Rng)
    ));
    for form in forms(&m) {
        assert!(
            seal_for_from(
                &form.policy,
                &form.context,
                &m.receiving,
                TEST_PURPOSE_A,
                b"bind",
                &A,
                &mut fail
            )
            .is_err()
        );
    }
    assert!(
        stream::seal(
            &key,
            1,
            A.len(),
            &mut Vec::new(),
            |w| w.write_all(&A),
            &mut DrawRng(&mut fail),
        )
        .is_err()
    );
}

#[test]
fn hedged_equal_inputs_repeat_produces_identical_capsule() {
    let same = |seal: &dyn Fn() -> Envelope| assert_eq!(seal().as_bytes(), seal().as_bytes());
    let m = machine("equal-inputs", &EVERY_ROW);
    for form in forms(&m) {
        same(&|| form.replay(&m, b"same-bind", &A));
    }
    let public = leaf::HybridPublicKey::from_bytes(m.receiving.as_bytes()).unwrap();
    let params = header(
        FOR_A_MACHINE,
        policy::REVISION_1_PAYLOAD_CIPHER,
        policy::REVISION_1,
    );
    same(&|| {
        seal_parts_with_secret(
            &params,
            &|| pair_key(&public),
            TEST_PURPOSE_A,
            b"same-bind",
            &A,
            leaf::MAX_PLAINTEXT_LEN,
            &[42; 32],
            &mut DrawRng(&mut replayed_draw(0)),
        )
        .unwrap()
    });
    same(&|| stream_seal(&[7; 32], 5, &A));
}

#[test]
fn hedged_capsules_are_bidirectionally_compatible_with_bare_leaf_crypto() {
    let payload = b"bidirectional compatibility payload";
    let m = machine("compat", &EVERY_ROW);
    let frame_one = |seal_id: &[u8; SEAL_ID_LEN], leaf_bytes: &[u8]| {
        let mut out = Vec::with_capacity(1 + SEAL_ID_LEN + 4 + leaf_bytes.len());
        out.push(ENVELOPE_FORMAT);
        out.extend_from_slice(seal_id);
        out.extend_from_slice(&(leaf_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(leaf_bytes);
        Envelope::from_bytes(out).unwrap()
    };

    let public = leaf::HybridPublicKey::from_bytes(m.receiving.as_bytes()).unwrap();
    let private = m.keystore.receiving_secret().unwrap();
    let recipients = m.recipients();
    let secrets: Vec<_> = recipients
        .iter()
        .map(|r| {
            m.keystore
                .part_secret(r.part.facts.id, r.public_key)
                .unwrap()
        })
        .collect();
    let keys: Vec<_> = recipients
        .iter()
        .zip(&secrets)
        .map(|(r, secret)| leaf::PartKey {
            part: r.part,
            secret_key: secret,
            public_key: r.public_key,
        })
        .collect();

    for form in forms(&m) {
        let (binding, epoch, exchange, seal_id, seed, draw) = match form.class {
            None => (b"compat-pair", policy::REVISION_1, PAIR, 0x33, 11, 5),
            Some(_) => (b"compat-list", 2, leaf::CapsuleList::EXCHANGE, 0x44, 22, 7),
        };
        let seal_key = || match form.class {
            None => pair_key(&public),
            Some(class) => SealKey::Parts {
                class,
                recipients: &recipients,
            },
        };
        let open_key = || match form.class {
            None => leaf::OpenKey::Hybrid(&private),
            Some(class) => leaf::OpenKey::Parts { class, keys: &keys },
        };
        let params = header(FOR_A_MACHINE, policy::REVISION_1_PAYLOAD_CIPHER, epoch);
        let allowed = leaf::OpenPolicy {
            purpose: FOR_A_MACHINE,
            vault_id: params.vault_id,
            recipient: params.recipient,
            key_id: params.key_id,
            wraps: &[leaf::WrapType::HybridCapsule],
            aead_suites: &[policy::REVISION_1_PAYLOAD_CIPHER],
            kem_suites: &[exchange],
            min_epoch: policy::REVISION_1,
            argon2_max: leaf::Argon2Cost::RFC9106_SECOND,
        };

        let aad = |id: &[u8; SEAL_ID_LEN]| associated_data(id, TEST_PURPOSE_A, binding, 0, 1);
        let id = [seal_id; SEAL_ID_LEN];
        let bare = leaf::seal_with_aad(
            &params,
            seal_key(),
            payload,
            &aad(&id),
            &mut DrawRng(&mut replayed_draw(seed)),
        )
        .unwrap();
        assert_eq!(
            form.open(&m, binding, &frame_one(&id, &bare.to_bytes())),
            payload
        );

        let hedged = seal_for(
            &form.policy,
            &form.context,
            &m.receiving,
            TEST_PURPOSE_A,
            binding,
            payload,
        )
        .and_then(Sealing::sealed)
        .unwrap()
        .into_parts()
        .0;
        let (id, _, parsed) = unpack_single_part(&hedged, form.class);
        let opened = parsed
            .open_with_aad(open_key(), &allowed, &aad(&id))
            .unwrap();
        assert_eq!(&*opened, payload);

        let mut rng = HedgedRng::from_draw([draw; 32], &[draw + 1; 32], &[payload]);
        let direct = leaf::seal(&params, seal_key(), payload, &mut rng)
            .unwrap()
            .to_bytes();
        let parsed = match form.class {
            Some(class) => leaf::Envelope::parse_as_class(&direct, class, &[]),
            None => leaf::Envelope::parse(&direct),
        }
        .unwrap();
        assert_eq!(&*parsed.open(open_key(), &allowed).unwrap(), payload);
    }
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

// Use Rust tokens so whitespace, doc comments and literal contents cannot
// disguise a call. Keep the lexical owner even inside a nested block.
fn production_scopes(source: &str) -> Vec<(String, String)> {
    use proc_macro2::{Delimiter, TokenStream, TokenTree::*};

    fn visit(stream: TokenStream, parent: usize, scopes: &mut Vec<(String, String)>) {
        let mut input = stream.into_iter().peekable();
        let mut owner = parent;
        while let Some(token) = input.next() {
            match token {
                Punct(hash)
                    if hash.as_char() == '#'
                        && matches!(input.peek(),
                    Some(Group(attr)) if attr.delimiter() == Delimiter::Bracket
                        && attr.stream().to_string().replace(' ', "") == "cfg(test)") =>
                {
                    // The next item ends at its body, a semicolon, or a field comma.
                    input.next();
                    for t in input.by_ref() {
                        match t {
                            Group(g) if g.delimiter() == Delimiter::Brace => break,
                            Punct(p) if matches!(p.as_char(), ';' | ',') => break,
                            _ => {}
                        }
                    }
                }
                Ident(keyword) if keyword == "fn" && matches!(input.peek(), Some(Ident(_))) => {
                    owner = scopes.len();
                    scopes.push((input.peek().unwrap().to_string(), "fn ".into()));
                }
                Ident(id) => scopes[owner]
                    .1
                    .push_str(id.to_string().trim_start_matches("r#")),
                Punct(p) => {
                    scopes[owner].1.push(p.as_char());
                    if p.as_char() == ';' {
                        owner = parent;
                    }
                }
                Group(group) => {
                    let (start, end) = match group.delimiter() {
                        Delimiter::Parenthesis => ('(', ')'),
                        Delimiter::Bracket => ('[', ']'),
                        Delimiter::Brace => ('{', '}'),
                        Delimiter::None => (' ', ' '),
                    };
                    scopes[owner].1.push(start);
                    visit(group.stream(), owner, scopes);
                    scopes[owner].1.push(end);
                    if start == '{' {
                        owner = parent;
                    }
                }
                Literal(_) => scopes[owner].1.push(' '),
            }
        }
    }

    let mut scopes = vec![(String::new(), String::new())];
    visit(source.parse().unwrap(), 0, &mut scopes);
    scopes
}

fn seal_violation(location: (&str, &str), code: &str) -> Option<&'static str> {
    if (code.contains("getrandom") || code.contains("SysRng"))
        && !matches!(
            location,
            ("envelope/hedge.rs", _)
                | ("envelope.rs", "fill_random")
                | ("lib.rs", "sign_with")
                | ("keystore.rs", "sign_for_use")
        )
    {
        return Some("bare RNG");
    }
    if code.contains("leaf_crypto::seal") || code.contains("seal_with_aad") {
        if !matches!(
            location,
            ("envelope/hedge.rs", "seal_part" | "seal_part_in_place")
        ) {
            return Some("leaf seal outside the wrapper");
        }
        if !code.contains("rng:&mutHedgedRng") {
            return Some("unhedged RNG");
        }
    }
    None
}

#[test]
fn the_guard_distinguishes_literals_and_test_items_from_calls_in_nested_functions() {
    let scopes = production_scopes(
        r##"
        /// getrandom::fill
        fn fill_random() {
            /* outer /* SysRng */ leaf_crypto::seal */
            let _ = r#"seal_with_aad"#;
            fn inner() {
                relay!(r#leaf_crypto /* here */ ::
                    seal_with_aad(getrandom :: SysRng));
            }
        }
        #[cfg(test)] #[allow(dead_code)] fn fake() { getrandom::fill(); }
        fn after() { getrandom::fill(); }
        fn seal_part(rng: &mut OtherRng) { leaf_crypto::seal_with_aad(rng); }
    "##,
    );
    let violations = |file| {
        scopes
            .iter()
            .map(|(owner, code)| seal_violation((file, owner), code))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        violations("envelope.rs"),
        [
            None,
            None,
            Some("bare RNG"),
            Some("bare RNG"),
            Some("leaf seal outside the wrapper")
        ]
    );
    assert_eq!(
        violations("envelope/hedge.rs"),
        [
            None,
            None,
            Some("leaf seal outside the wrapper"),
            None,
            Some("unhedged RNG")
        ]
    );
}

#[test]
fn hedged_single_choke_point_blocks_bare_rng_in_all_seal_paths() {
    let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_root, &mut files);
    files.sort();
    let mut required = vec![
        (
            "envelope/hedge.rs",
            "seal_part",
            "leaf_crypto::seal_with_aad(",
        ),
        (
            "envelope/hedge.rs",
            "seal_part_in_place",
            "leaf_crypto::Envelope::seal_with_aad_in_place(",
        ),
        ("envelope.rs", "", "hedge::HedgedRng::for_part_with_secret("),
        ("envelope.rs", "", "hedge::seal_part("),
        (
            "envelope/stream.rs",
            "",
            "hedge::HedgedRng::for_part_from_draw(",
        ),
        ("envelope/stream.rs", "", "hedge::seal_part_in_place("),
    ];
    for path in files {
        let rel = path
            .strip_prefix(&src_root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        if is_test_only_file(&rel) {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        for (owner, code) in production_scopes(&source) {
            let location = (rel.as_str(), owner.as_str());
            assert_eq!(seal_violation(location, &code), None, "{location:?}");
            required.retain(|&(file, function, call)| {
                file != rel || (!function.is_empty() && function != owner) || !code.contains(call)
            });
        }
    }
    assert!(required.is_empty(), "missing seal paths: {required:?}");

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

/// The release-build budget covers 256 bytes of draws, measured at the median.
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
