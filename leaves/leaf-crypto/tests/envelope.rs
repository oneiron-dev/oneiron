use std::sync::LazyLock;

use getrandom::SysRng;
use leaf_crypto::WrapType::*;
use leaf_crypto::{
    Argon2Cost, Envelope, Error, HybridSecretKey, Kek, OpenKey, OpenPolicy, Purpose,
    RecoverySecret, SealKey, SealParams, SuiteId, TAG_LEN, WrapType, seal,
};
use proptest::prelude::*;

#[path = "shared/parser.rs"]
mod parser;
#[path = "shared/replay.rs"]
mod replay;

const XCHACHA: SuiteId = SuiteId::XCHACHA20POLY1305_V1;
const AES: SuiteId = SuiteId::AES256GCM_V1;
const KEM: SuiteId = SuiteId::KEM_X25519_MLKEM1024_V1;
const FAST_ARGON: Argon2Cost = Argon2Cost {
    m_kib: Argon2Cost::MIN_M_KIB,
    t: 1,
    p: 1,
};
const PLAINTEXT: &[u8] = b"a 256-bit vault DEK would go here";
const PARAMS: SealParams<'static> = SealParams {
    suite: XCHACHA,
    purpose: Purpose::VaultDek,
    epoch: 3,
    key_id: b"kek-1",
    recipient: b"device-a",
    vault_id: b"vault-1",
};
const POLICY: OpenPolicy<'static> = OpenPolicy {
    purpose: PARAMS.purpose,
    vault_id: PARAMS.vault_id,
    recipient: PARAMS.recipient,
    key_id: PARAMS.key_id,
    wraps: &[
        SymmetricKek,
        Passphrase,
        DeviceKeystore,
        Passkey,
        ShamirRecovery,
        HybridCapsule,
    ],
    aead_suites: &[XCHACHA, AES],
    kem_suites: &[KEM],
    min_epoch: 1,
    argon2_max: Argon2Cost::RFC9106_SECOND,
};

struct Keys {
    kek: Kek,
    passphrase: leaf_crypto::Passphrase,
    recovery: RecoverySecret,
    hybrid: HybridSecretKey,
}

fn keys() -> Keys {
    Keys {
        kek: Kek::from_bytes_ref(&[1; 32]),
        passphrase: leaf_crypto::Passphrase::new(b"correct horse battery staple")
            .expect("passphrase"),
        recovery: RecoverySecret::from_bytes([3; 32]),
        hybrid: HybridSecretKey::from_seeds(&[4; 64], &[5; 32]),
    }
}

impl Keys {
    fn pair(&self, wrap: WrapType) -> (SealKey<'_>, OpenKey<'_>) {
        match wrap {
            SymmetricKek => (
                SealKey::SymmetricKek(&self.kek),
                OpenKey::SymmetricKek(&self.kek),
            ),
            DeviceKeystore => (
                SealKey::DeviceKeystore(&self.kek),
                OpenKey::DeviceKeystore(&self.kek),
            ),
            Passkey => (SealKey::Passkey(&self.kek), OpenKey::Passkey(&self.kek)),
            Passphrase => (
                SealKey::Passphrase {
                    passphrase: &self.passphrase,
                    cost: FAST_ARGON,
                },
                OpenKey::Passphrase(&self.passphrase),
            ),
            ShamirRecovery => (
                SealKey::ShamirRecovery {
                    secret: &self.recovery,
                    threshold: 2,
                    shares: 3,
                    share_set_id: [7; 16],
                },
                OpenKey::ShamirRecovery(&self.recovery),
            ),
            HybridCapsule => (
                SealKey::Hybrid {
                    recipient: self.hybrid.public_key(),
                    kem_suite: KEM,
                },
                OpenKey::Hybrid(&self.hybrid),
            ),
        }
    }

    fn sealed(&self, suite: SuiteId, wrap: WrapType) -> Vec<u8> {
        let params = SealParams { suite, ..PARAMS };
        seal(&params, self.pair(wrap).0, PLAINTEXT, &mut SysRng)
            .expect("seal")
            .to_bytes()
    }
}

// ONEV v1 offsets for PARAMS. HKDF has a one-byte tag and a 32-byte salt.
const KEY: usize = 20;
const RECIPIENT: usize = KEY + PARAMS.key_id.len() + 1;
const VAULT: usize = RECIPIENT + PARAMS.recipient.len() + 1;
const KDF: usize = VAULT + PARAMS.vault_id.len();
const AFTER_HKDF: usize = KDF + 1 + 32;

#[test]
fn the_aead_binds_every_header_field_and_its_ciphertext() {
    let keys = keys();
    let mut bytes = keys.sealed(XCHACHA, SymmetricKek);
    let pass = keys.sealed(XCHACHA, Passphrase);
    let shares = keys.sealed(XCHACHA, ShamirRecovery);

    // The policy accepts the edited value. Only the AEAD can refuse it.
    let check = |source: &[u8], wrap, policy: OpenPolicy<'_>, field: &str, at: usize, value| {
        let mut edited = source.to_vec();
        assert_ne!(edited[at], value, "{field}");
        edited[at] = value;
        let env = Envelope::parse(&edited).expect(field);
        policy.check_header(env.header()).expect(field);
        assert_eq!(
            env.open(keys.pair(wrap).1, &policy).err(),
            Some(Error::OpenFailed),
            "{field}"
        );
    };
    check(
        &bytes,
        DeviceKeystore,
        POLICY,
        "wrap",
        8,
        DeviceKeystore as u8,
    );
    let purpose = OpenPolicy {
        purpose: Purpose::RecoveryKek,
        ..POLICY
    };
    let key = OpenPolicy {
        key_id: b"kek-0",
        ..POLICY
    };
    let recipient = OpenPolicy {
        recipient: b"device-b",
        ..POLICY
    };
    let vault = OpenPolicy {
        vault_id: b"vault-2",
        ..POLICY
    };
    let last = bytes.len() - 1;
    for (field, at, value, policy) in [
        ("purpose", 10, 2, purpose),
        ("epoch", 18, bytes[18] ^ 1, POLICY),
        ("key_id", KEY + 4, b'0', key),
        ("recipient", RECIPIENT + 7, b'b', recipient),
        ("vault_id", VAULT + 6, b'2', vault),
        ("kdf salt", KDF + 1, bytes[KDF + 1] ^ 1, POLICY),
        ("nonce", AFTER_HKDF, bytes[AFTER_HKDF] ^ 1, POLICY),
        ("ciphertext", last, bytes[last] ^ 1, POLICY),
    ] {
        check(&bytes, SymmetricKek, policy, field, at, value);
    }
    for (field, at, value) in [
        ("argon2id m_kib", KDF + 4, pass[KDF + 4] ^ 1),
        ("argon2id t", KDF + 8, 2),
        ("argon2id p", KDF + 9, 2),
    ] {
        check(&pass, Passphrase, POLICY, field, at, value);
    }
    for (field, at, value) in [
        ("threshold", AFTER_HKDF, 3),
        ("shares", AFTER_HKDF + 1, 4),
        ("share set", AFTER_HKDF + 2, shares[AFTER_HKDF + 2] ^ 1),
    ] {
        check(&shares, ShamirRecovery, POLICY, field, at, value);
    }

    let mut other = keys.sealed(XCHACHA, SymmetricKek);
    let header = bytes.len() - (PLAINTEXT.len() + TAG_LEN);
    other[..header].copy_from_slice(&bytes[..header]);
    let swapped = Envelope::parse(&other).expect("swapped ciphertext");
    let opened = swapped.open(OpenKey::SymmetricKek(&keys.kek), &POLICY);
    assert_eq!(opened.err(), Some(Error::OpenFailed));

    // AES and XChaCha have different nonce lengths.
    bytes[6..8].copy_from_slice(&AES.0.to_be_bytes());
    assert!(Envelope::parse(&bytes).is_err(), "suite relabel");
}

#[test]
fn sealed_bytes_match_an_independent_implementation_of_the_spec() {
    // tests/vectors/golden_envelopes.py uses OpenSSL, libsodium and reference Argon2.
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("vectors/golden_envelopes.json")).expect("golden json");
    let keys = keys();
    for (name, suite, wrap) in [
        ("aes256gcm_symmetric_kek", AES, SymmetricKek),
        ("xchacha20poly1305_symmetric_kek", XCHACHA, SymmetricKek),
        ("xchacha20poly1305_shamir_2_of_3", XCHACHA, ShamirRecovery),
        ("aes256gcm_passphrase_argon2id", AES, Passphrase),
    ] {
        let expected = hex::decode(golden[name].as_str().expect("hex")).expect("hex");
        let (to, with) = keys.pair(wrap);
        let params = SealParams { suite, ..PARAMS };
        let sealed = seal(&params, to, PLAINTEXT, &mut replay::slice_rng(&[0x42; 56])).expect(name);
        assert_eq!(sealed.to_bytes(), expected, "{name}");
        let opened = Envelope::parse(&expected)
            .expect(name)
            .open(with, &POLICY)
            .expect(name);
        assert_eq!(opened.as_slice(), PLAINTEXT, "{name}");
    }
}

#[test]
fn an_argon2_cost_over_the_reader_budget_is_refused_before_argon2_runs() {
    let keys = keys();
    let mut bytes = keys.sealed(AES, Passphrase);
    let tight = OpenPolicy {
        argon2_max: FAST_ARGON,
        ..POLICY
    };
    let open = |bytes: &[u8], policy| {
        Envelope::parse(bytes)
            .expect("parse")
            .open(OpenKey::Passphrase(&keys.passphrase), policy)
    };
    assert_eq!(
        open(&bytes, &tight).expect("within budget").as_slice(),
        PLAINTEXT
    );

    let requested = Argon2Cost {
        m_kib: Argon2Cost::MAX_M_KIB,
        t: Argon2Cost::MAX_T,
        p: 1,
    };
    bytes[KDF + 1..KDF + 5].copy_from_slice(&requested.m_kib.to_be_bytes());
    bytes[KDF + 5..KDF + 9].copy_from_slice(&requested.t.to_be_bytes());
    let refusal = Error::Argon2OverBudget {
        requested,
        budget: Argon2Cost::RFC9106_SECOND,
    };
    assert_eq!(open(&bytes, &POLICY).err(), Some(refusal));
}

const PAYLOAD: &[u8] = b"payload";
static CORPUS: LazyLock<Vec<Vec<u8>>> = LazyLock::new(|| {
    let keys = keys();
    let policy = OpenPolicy {
        key_id: b"k",
        recipient: b"r",
        vault_id: b"v",
        ..POLICY
    };
    policy
        .wraps
        .iter()
        .enumerate()
        .map(|(i, &wrap)| {
            let params = SealParams {
                suite: [XCHACHA, AES][i % 2],
                purpose: policy.purpose,
                epoch: 1,
                key_id: policy.key_id,
                recipient: policy.recipient,
                vault_id: policy.vault_id,
            };
            let (to, with) = keys.pair(wrap);
            // Keep a shrunk edit sequence reproducible across processes.
            let draw = [0x40 + i as u8; 32 + 24 + 64];
            let bytes = seal(&params, to, PAYLOAD, &mut replay::slice_rng(&draw))
                .expect("seal")
                .to_bytes();
            let env = Envelope::parse(&bytes).expect("parse");
            assert_eq!(env.open(with, &policy).expect("open").as_slice(), PAYLOAD);
            bytes
        })
        .collect()
});

#[test]
fn a_prefix_ends_before_the_exact_ciphertext_extent() {
    for bytes in CORPUS.iter() {
        let (header, len) = parser::prefix(bytes).expect("complete envelope");
        let body_len = PAYLOAD.len() + TAG_LEN;
        assert_eq!(header.ciphertext_len as usize, body_len);
        assert_eq!(bytes.len(), len + body_len);
        assert!(parser::prefix(&bytes[..len - 1]).is_err());
        let extended = [bytes.as_slice(), &[0]].concat();
        let short = &bytes[..bytes.len() - 1];
        for input in [&bytes[..len], short, &extended[..]] {
            let (seen, taken) = parser::prefix(input).expect("complete header");
            assert_eq!((&seen, taken), (&header, len));
        }
        assert_eq!(Envelope::parse(bytes).expect("parse").to_bytes(), *bytes);
        assert_eq!(
            Envelope::parse(short),
            Err(Error::Truncated {
                field: "ciphertext"
            })
        );
        assert_eq!(
            Envelope::parse(&extended),
            Err(Error::TrailingBytes { extra: 1 })
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn mutated_envelopes_never_panic_and_stay_canonical(
        which in 0usize..CORPUS.len(),
        edits in parser::edits(any::<usize>()),
    ) {
        let bytes = parser::mutated(&CORPUS[which], &edits);
        parser::check_canonical(&bytes);
    }
}
