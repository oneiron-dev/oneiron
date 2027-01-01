use leaf_crypto::{PartKey, PartRecipient};

use super::*;

mod doors;

const PAYLOAD: &[u8] = b"a 256-bit data key would go here";

struct Keys<'a>(Vec<(&'a Algorithm<'a>, PartKeyPair)>);

fn keys_of<'a>(parts: impl IntoIterator<Item = &'a Algorithm<'a>>, label: &[u8]) -> Keys<'a> {
    let mut draw = fixed(label);
    let pairs = parts.into_iter().map(|part| {
        let keys = part.generate_key(&mut draw).expect("key");
        (part, keys)
    });
    Keys(pairs.collect())
}

impl Keys<'_> {
    fn endpoints(&self) -> (Vec<PartRecipient<'_>>, Vec<PartKey<'_>>) {
        self.0
            .iter()
            .map(|(part, keys)| {
                let public_key = keys.public_key.as_slice();
                let key_record = reference(public_key);
                let to = PartRecipient {
                    part,
                    public_key,
                    key_record,
                };
                let with = PartKey {
                    part,
                    public_key,
                    secret_key: &keys.secret_key,
                };
                (to, with)
            })
            .unzip()
    }
}

const POLICY: OpenPolicy<'static> = OpenPolicy {
    purpose: Purpose::EscrowRecipient,
    vault_id: VAULT,
    recipient: RECIPIENT,
    key_id: KEY_ID,
    wraps: &[WrapType::HybridCapsule],
    aead_suites: &[SuiteId::XCHACHA20POLY1305_V1, SuiteId::AES256GCM_V1],
    kem_suites: &[SuiteId::KEM_PART_LIST_V1],
    min_epoch: 1,
    argon2_max: Argon2Cost::RFC9106_SECOND,
};

fn seal_list(
    to: &[PartRecipient<'_>],
    class: CapsuleClass,
    rng: &mut impl rand_core::TryCryptoRng,
) -> leaf_crypto::Result<Envelope> {
    let key = SealKey::Parts {
        class,
        recipients: to,
    };
    seal(&PARAMS, key, PAYLOAD, rng)
}

fn open_list(
    envelope: &Envelope,
    keys: &[PartKey<'_>],
    class: CapsuleClass,
) -> leaf_crypto::Result<Zeroizing<Vec<u8>>> {
    envelope.open(OpenKey::Parts { class, keys }, &POLICY)
}

#[test]
fn every_parts_step_runs_even_when_one_fails() {
    let calls = [const { AtomicUsize::new(0) }; 3];
    let good = calls.each_ref().map(|calls| Fixture::Counted {
        calls,
        fails: false,
    });
    let ids = [0x7f01u16, 0x7f02, 0x7f03];
    let honest = [0, 1, 2].map(|i| Algorithm::stand_in(counted(ids[i]), &good[i]));
    let class = CapsuleClass::BetweenYourMachines;
    let steps = || {
        calls
            .each_ref()
            .map(|count| count.swap(0, Ordering::SeqCst))
    };

    let keys = keys_of(&honest, b"stepping");
    let (to, with) = keys.endpoints();
    let envelope = seal_list(&to, class, &mut rng()).expect("seal");
    assert_eq!(steps(), [1, 1, 1]);
    assert_eq!(
        open_list(&envelope, &with, class).expect("open").as_slice(),
        PAYLOAD
    );
    assert_eq!(steps(), [1, 1, 1]);

    for failing in 0..3 {
        let bad = Fixture::Counted {
            calls: &calls[failing],
            fails: true,
        };
        let broken = Algorithm::stand_in(counted(ids[failing]), &bad);
        let (mut to, mut with) = keys.endpoints();
        to[failing].part = &broken;
        with[failing].part = &broken;
        let sealed = seal_list(&to, class, &mut rng());
        assert_eq!(
            sealed.err(),
            Some(Error::KemKeyRejected),
            "seal, part {failing}"
        );
        assert_eq!(steps(), [1, 1, 1], "seal, part {failing}");
        let opened = open_list(&envelope, &with, class);
        assert_eq!(
            opened.err(),
            Some(Error::OpenFailed),
            "open, part {failing}"
        );
        assert_eq!(steps(), [1, 1, 1], "open, part {failing}");
    }
    // Exhaust the stream after the salt and nonce, inside the first part.
    let short = vector_draw("short", 32 + 24 + 16);
    let sealed = seal_list(&to, class, &mut TestRng(replay(&short)));
    assert_eq!(sealed.err(), Some(Error::Rng));
    assert_eq!(steps(), [1, 1, 1]);
}

fn vector_draw(label: &str, len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    fixed(label.as_bytes())(&mut bytes).expect("draw");
    bytes
}

/// How many bytes each row draws for an encapsulation: X25519's scalar, ML-KEM's
/// `m`, FrodoKEM's message and salt, HQC's message and salt.
fn encapsulation_draw(part: &Algorithm<'_>) -> Vec<u8> {
    let len = [(X, 32), (M, 32), (F, 96), (H, 48)]
        .into_iter()
        .find(|(id, _)| *id == part.facts.id)
        .expect("a row")
        .1;
    vector_draw(&format!("vector encapsulation {}", part.facts.name), len)
}

fn vector_keys(ids: &[AlgorithmId]) -> Keys<'static> {
    let pair = |part: &'static Algorithm<'static>| {
        let draw = vector_draw(&format!("vector key {}", part.facts.name), 112);
        (part, part.generate_key(&mut replay(&draw)).expect("key"))
    };
    Keys(parts(ids).map(pair).collect())
}

/// The independent script needs the ML-KEM encapsulation and the HQC inputs.
#[test]
#[ignore = "prints the inputs of tests/vectors/part_list_vectors.py, run by hand: see that file"]
fn print_the_inputs_of_the_part_list_vectors() {
    let mut inputs = serde_json::Map::new();
    for (part, pair) in vector_keys(&[M, H]).0 {
        let sealed = part
            .encapsulate(&pair.public_key, &mut replay(&encapsulation_draw(part)))
            .expect("encapsulate");
        let mut row = serde_json::Map::new();
        row.insert(
            "encapsulation".into(),
            hex::encode(&sealed.encapsulation).into(),
        );
        if part.facts.id == H {
            row.insert("public_key".into(), hex::encode(&pair.public_key).into());
            let secret = hex::encode(sealed.shared_secret.expose());
            row.insert("shared_secret".into(), secret.into());
        }
        inputs.insert(part.facts.name.into(), row.into());
    }
    println!("{}", serde_json::Value::from(inputs));
}

// tests/vectors/part_list_vectors.py supplies an independent wire encoding.
#[test]
fn the_fixed_randomness_vectors_of_the_four_lists_hold() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/vectors/part_list_vectors.json"))
            .expect("json");
    let keys = vector_keys(&[X, M, F, H]);
    let (recipients, opening) = keys.endpoints();
    let class = CapsuleClass::KeptForYears;
    let policy = OpenPolicy {
        kem_suites: &[SuiteId::KEM_X25519_MLKEM1024_V1, SuiteId::KEM_PART_LIST_V1],
        ..POLICY
    };
    for (name, rows) in [
        ("A", &[0, 1][..]),
        ("F", &[0, 1, 2]),
        ("H", &[0, 1, 3]),
        ("FH", &[0, 1, 2, 3]),
    ] {
        let vector = &vectors["vectors"][name];
        let suite = SuiteId(vector["suite"].as_u64().expect("suite") as u16);
        let params = SealParams {
            suite,
            epoch: 5,
            ..PARAMS
        };
        let nonce = if suite == SuiteId::XCHACHA20POLY1305_V1 {
            24
        } else {
            12
        };
        let mut stream = vector_draw(&format!("vector salt {name}"), 32);
        stream.extend(vector_draw(&format!("vector nonce {name}"), nonce));
        let (pair, to, with);
        let (seal_key, open_key) = if name == "A" {
            // The pair draws ML-KEM's `m` first, then the X25519 scalar.
            for i in [1, 0] {
                stream.extend(encapsulation_draw(recipients[i].part));
            }
            pair = HybridSecretKey::from_seeds(
                opening[1].secret_key.expose().try_into().expect("64"),
                opening[0].secret_key.expose().try_into().expect("32"),
            );
            let key = SealKey::Hybrid {
                recipient: pair.public_key(),
                kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
            };
            (key, OpenKey::Hybrid(&pair))
        } else {
            to = rows.iter().map(|&i| recipients[i]).collect::<Vec<_>>();
            with = rows.iter().map(|&i| opening[i]).collect::<Vec<_>>();
            for recipient in &to {
                stream.extend(encapsulation_draw(recipient.part));
            }
            let key = SealKey::Parts {
                class,
                recipients: &to,
            };
            (key, OpenKey::Parts { class, keys: &with })
        };
        let mut draw = replay(&stream);
        let envelope = seal(&params, seal_key, PAYLOAD, &mut TestRng(&mut draw)).expect(name);
        assert_eq!(
            draw(&mut [0]),
            Err(Error::Rng),
            "{name}: unused fixed bytes"
        );
        assert_eq!(
            envelope.open(open_key, &policy).expect(name).as_slice(),
            PAYLOAD,
            "{name}"
        );

        let bytes = envelope.to_bytes();
        let header = &bytes[..bytes.len() - (PAYLOAD.len() + 16)];
        let digest = |input: &[u8]| hex::encode(Sha3_256::digest(input));
        assert_eq!(vector["envelope_len"], bytes.len(), "{name}");
        assert_eq!(
            vector["ciphertext"],
            hex::encode(&bytes[header.len()..]),
            "{name}"
        );
        assert_eq!(vector["header_sha3_256"], digest(header), "{name}");
        assert_eq!(vector["envelope_sha3_256"], digest(&bytes), "{name}");
    }
    let made = &vectors["recipient"];
    assert_eq!(
        made["x25519_public_key"],
        hex::encode(recipients[0].public_key)
    );
    for (row, field) in [
        (1, "ml_kem_1024_public_key_sha3_256"),
        (2, "frodokem_1344_aes_public_key_sha3_256"),
    ] {
        let digest = hex::encode(Sha3_256::digest(recipients[row].public_key));
        assert_eq!(made[field], digest);
    }
}
