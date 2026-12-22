// COPIED FROM crates/oneiron-crypto/tests/envelope.rs @ fc850abbb26
//! Envelope contract: round trips for every wrap type, fail-closed parsing, reader
//! policy, AAD binding of every header field, ciphertext swaps, nonces, hybrid capsule.

use std::convert::Infallible;

use leaf_crypto::{
    Argon2Cost, Envelope, Error, HybridSecretKey, Kek, OpenKey, OpenPolicy, Passphrase, Purpose,
    RecoverySecret, SealKey, SealParams, SuiteId, WrapType, seal,
};
use rand_core::{TryCryptoRng, TryRng};

const KEY_ID: &[u8] = b"kek-1";
const RECIPIENT: &[u8] = b"device-a";
const VAULT: &[u8] = b"vault-1";
const ALL_WRAPS: &[WrapType] = &[
    WrapType::SymmetricKek,
    WrapType::Passphrase,
    WrapType::DeviceKeystore,
    WrapType::Passkey,
    WrapType::ShamirRecovery,
    WrapType::HybridCapsule,
];
const AEADS: &[SuiteId] = &[SuiteId::XCHACHA20POLY1305_V1, SuiteId::AES256GCM_V1];
const KEMS: &[SuiteId] = &[SuiteId::KEM_X25519_MLKEM1024_V1];
const FAST_ARGON: Argon2Cost = Argon2Cost {
    m_kib: Argon2Cost::MIN_M_KIB,
    t: 1,
    p: 1,
};
const SHARE_SET: [u8; 16] = [7; 16];
const PLAINTEXT: &[u8] = b"a 256-bit vault DEK would go here";

fn rng() -> getrandom::SysRng {
    getrandom::SysRng
}

/// Always yields the same byte: two seals draw the same salt and nonce.
struct FixedRng;
impl TryRng for FixedRng {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(0x4242_4242)
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        Ok(0x4242_4242_4242_4242)
    }
    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Infallible> {
        dst.fill(0x42);
        Ok(())
    }
}
impl TryCryptoRng for FixedRng {}

fn params(suite: SuiteId) -> SealParams<'static> {
    SealParams {
        suite,
        purpose: Purpose::VaultDek,
        epoch: 3,
        key_id: KEY_ID,
        recipient: RECIPIENT,
        vault_id: VAULT,
    }
}

fn policy() -> OpenPolicy<'static> {
    OpenPolicy {
        purpose: Purpose::VaultDek,
        vault_id: VAULT,
        recipient: RECIPIENT,
        key_id: KEY_ID,
        wraps: ALL_WRAPS,
        aead_suites: AEADS,
        kem_suites: KEMS,
        min_epoch: 1,
        argon2_max: Argon2Cost::RFC9106_SECOND,
    }
}

struct Keys {
    kek: Kek,
    other_kek: Kek,
    passphrase: Passphrase,
    recovery: RecoverySecret,
    hybrid: HybridSecretKey,
}

fn keys() -> Keys {
    Keys {
        kek: Kek::from_bytes_ref(&[1; 32]),
        other_kek: Kek::from_bytes_ref(&[2; 32]),
        passphrase: Passphrase::new(b"correct horse battery staple").expect("passphrase"),
        recovery: RecoverySecret::from_bytes([3; 32]),
        hybrid: HybridSecretKey::from_seeds(&[4; 64], &[5; 32]),
    }
}

fn seal_key(keys: &Keys, wrap: WrapType) -> SealKey<'_> {
    match wrap {
        WrapType::SymmetricKek => SealKey::SymmetricKek(&keys.kek),
        WrapType::Passphrase => SealKey::Passphrase {
            passphrase: &keys.passphrase,
            cost: FAST_ARGON,
        },
        WrapType::DeviceKeystore => SealKey::DeviceKeystore(&keys.kek),
        WrapType::Passkey => SealKey::Passkey(&keys.kek),
        WrapType::ShamirRecovery => SealKey::ShamirRecovery {
            secret: &keys.recovery,
            threshold: 2,
            shares: 3,
            share_set_id: SHARE_SET,
        },
        WrapType::HybridCapsule => SealKey::Hybrid {
            recipient: keys.hybrid.public_key(),
            kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
        },
    }
}

fn open_key(keys: &Keys, wrap: WrapType) -> OpenKey<'_> {
    match wrap {
        WrapType::SymmetricKek => OpenKey::SymmetricKek(&keys.kek),
        WrapType::Passphrase => OpenKey::Passphrase(&keys.passphrase),
        WrapType::DeviceKeystore => OpenKey::DeviceKeystore(&keys.kek),
        WrapType::Passkey => OpenKey::Passkey(&keys.kek),
        WrapType::ShamirRecovery => OpenKey::ShamirRecovery(&keys.recovery),
        WrapType::HybridCapsule => OpenKey::Hybrid(&keys.hybrid),
    }
}

fn sealed(keys: &Keys, suite: SuiteId, wrap: WrapType) -> Vec<u8> {
    seal(&params(suite), seal_key(keys, wrap), PLAINTEXT, &mut rng())
        .expect("seal")
        .to_bytes()
}

fn open_bytes(bytes: &[u8], key: OpenKey<'_>, policy: &OpenPolicy<'_>) -> Result<Vec<u8>, Error> {
    Envelope::parse(bytes)?
        .open(key, policy)
        .map(|pt| pt.to_vec())
}

/// Byte offsets of the header fields of an envelope sealed with `params()`.
struct Layout {
    key_id: usize,
    recipient: usize,
    vault: usize,
    kdf: usize,
    after_kdf: usize,
}

fn layout(bytes: &[u8]) -> Layout {
    let key_id = 20;
    let recipient = key_id + usize::from(bytes[19]) + 1;
    let vault = recipient + usize::from(bytes[recipient - 1]) + 1;
    let kdf = vault + usize::from(bytes[vault - 1]);
    let after_kdf = kdf + 1 + if bytes[kdf] == 2 { 4 + 4 + 1 + 32 } else { 32 };
    Layout {
        key_id,
        recipient,
        vault,
        kdf,
        after_kdf,
    }
}

/// Flips one metadata field and opens with a policy that accepts the flipped value,
/// so only the cryptographic binding can refuse it.
fn assert_bound(
    bytes: &[u8],
    mutate: impl Fn(&mut Vec<u8>),
    key: OpenKey<'_>,
    policy: &OpenPolicy<'_>,
    field: &str,
) {
    let mut b = bytes.to_vec();
    mutate(&mut b);
    assert_ne!(b, bytes, "{field}: the mutation changed nothing");
    match Envelope::parse(&b) {
        Ok(env) => assert_eq!(
            env.open(key, policy).map(|p| p.to_vec()),
            Err(Error::OpenFailed),
            "{field}"
        ),
        Err(err) => {
            panic!("{field}: expected the parse to pass and the AEAD to refuse, got {err:?}")
        }
    }
}

#[test]
fn every_header_field_is_bound_into_the_aead() {
    let keys = keys();
    let bytes = sealed(&keys, SuiteId::XCHACHA20POLY1305_V1, WrapType::SymmetricKek);
    let l = layout(&bytes);
    let kek = || OpenKey::SymmetricKek(&keys.kek);
    let nonce_at = l.after_kdf;

    assert_bound(
        &bytes,
        |b| b[8] = WrapType::DeviceKeystore as u8,
        OpenKey::DeviceKeystore(&keys.kek),
        &policy(),
        "wrap",
    );
    let p = OpenPolicy {
        purpose: Purpose::RecoveryKek,
        ..policy()
    };
    assert_bound(
        &bytes,
        |b| b[9..11].copy_from_slice(&2u16.to_be_bytes()),
        kek(),
        &p,
        "purpose",
    );
    assert_bound(&bytes, |b| b[18] ^= 1, kek(), &policy(), "epoch");
    let p = OpenPolicy {
        key_id: b"kek-0",
        ..policy()
    };
    assert_bound(&bytes, |b| b[l.key_id + 4] = b'0', kek(), &p, "key_id");
    let p = OpenPolicy {
        recipient: b"device-b",
        ..policy()
    };
    assert_bound(
        &bytes,
        |b| b[l.recipient + 7] = b'b',
        kek(),
        &p,
        "recipient",
    );
    let p = OpenPolicy {
        vault_id: b"vault-2",
        ..policy()
    };
    assert_bound(&bytes, |b| b[l.vault + 6] = b'2', kek(), &p, "vault_id");
    assert_bound(&bytes, |b| b[l.kdf + 1] ^= 1, kek(), &policy(), "kdf salt");
    assert_bound(&bytes, |b| b[nonce_at] ^= 1, kek(), &policy(), "nonce");
    let last = bytes.len() - 1;
    assert_bound(&bytes, |b| b[last] ^= 1, kek(), &policy(), "ciphertext");

    let pass = sealed(&keys, SuiteId::XCHACHA20POLY1305_V1, WrapType::Passphrase);
    let pl = layout(&pass);
    let key = || OpenKey::Passphrase(&keys.passphrase);
    assert_bound(
        &pass,
        |b| b[pl.kdf + 4] ^= 1,
        key(),
        &policy(),
        "argon2id m_kib",
    );
    assert_bound(&pass, |b| b[pl.kdf + 8] = 2, key(), &policy(), "argon2id t");
    assert_bound(&pass, |b| b[pl.kdf + 9] = 2, key(), &policy(), "argon2id p");

    let shamir = sealed(
        &keys,
        SuiteId::XCHACHA20POLY1305_V1,
        WrapType::ShamirRecovery,
    );
    let at = layout(&shamir).after_kdf;
    let key = || OpenKey::ShamirRecovery(&keys.recovery);
    assert_bound(&shamir, |b| b[at] = 3, key(), &policy(), "shamir threshold");
    assert_bound(
        &shamir,
        |b| b[at + 1] = 4,
        key(),
        &policy(),
        "shamir shares",
    );
    assert_bound(
        &shamir,
        |b| b[at + 2] ^= 1,
        key(),
        &policy(),
        "shamir share set",
    );

    // The two AEAD suites have different nonce lengths, so relabelling between them
    // cannot even parse; the version byte is refused as unsupported.
    let mut b = bytes;
    b[6..8].copy_from_slice(&SuiteId::AES256GCM_V1.0.to_be_bytes());
    assert!(Envelope::parse(&b).is_err(), "suite relabel");
}

#[test]
fn a_ciphertext_moved_under_another_header_does_not_open() {
    let keys = keys();
    let a = sealed(&keys, SuiteId::XCHACHA20POLY1305_V1, WrapType::SymmetricKek);
    let b = sealed(&keys, SuiteId::XCHACHA20POLY1305_V1, WrapType::SymmetricKek);
    let body = PLAINTEXT.len() + 16;
    let mut swapped = a[..a.len() - body].to_vec();
    swapped.extend_from_slice(&b[b.len() - body..]);
    assert_eq!(
        open_bytes(&swapped, OpenKey::SymmetricKek(&keys.kek), &policy()),
        Err(Error::OpenFailed)
    );
}

#[test]
fn sealed_bytes_match_an_independent_implementation_of_the_spec() {
    // tests/vectors/golden_envelopes.py builds these from README.md with OpenSSL,
    // libsodium and the reference Argon2, every random byte 0x42 as FixedRng gives.
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("vectors/golden_envelopes.json")).expect("golden json");
    let keys = keys();
    let cases = [
        (
            "aes256gcm_symmetric_kek",
            SuiteId::AES256GCM_V1,
            WrapType::SymmetricKek,
        ),
        (
            "xchacha20poly1305_symmetric_kek",
            SuiteId::XCHACHA20POLY1305_V1,
            WrapType::SymmetricKek,
        ),
        (
            "xchacha20poly1305_shamir_2_of_3",
            SuiteId::XCHACHA20POLY1305_V1,
            WrapType::ShamirRecovery,
        ),
        (
            "aes256gcm_passphrase_argon2id",
            SuiteId::AES256GCM_V1,
            WrapType::Passphrase,
        ),
    ];
    for (name, suite, wrap) in cases {
        let expected = hex::decode(golden[name].as_str().expect("hex")).expect("hex");
        let sealed = seal(
            &params(suite),
            seal_key(&keys, wrap),
            PLAINTEXT,
            &mut FixedRng,
        )
        .expect("seal");
        assert_eq!(sealed.to_bytes(), expected, "{name}");
        assert_eq!(
            open_bytes(&expected, open_key(&keys, wrap), &policy()).expect("opens"),
            PLAINTEXT,
            "{name}"
        );
    }
}

#[test]
fn an_argon2_cost_over_the_reader_budget_is_refused_before_argon2_runs() {
    let keys = keys();
    let pass = sealed(&keys, SuiteId::AES256GCM_V1, WrapType::Passphrase);
    let at = layout(&pass).kdf;
    let mut b = pass.clone();
    b[at + 1..at + 5].copy_from_slice(&Argon2Cost::MAX_M_KIB.to_be_bytes());
    b[at + 5..at + 9].copy_from_slice(&Argon2Cost::MAX_T.to_be_bytes());
    let requested = Argon2Cost {
        m_kib: Argon2Cost::MAX_M_KIB,
        t: Argon2Cost::MAX_T,
        p: 1,
    };
    assert_eq!(
        open_bytes(&b, OpenKey::Passphrase(&keys.passphrase), &policy()),
        Err(Error::Argon2OverBudget {
            requested,
            budget: Argon2Cost::RFC9106_SECOND
        })
    );
    let tight = OpenPolicy {
        argon2_max: Argon2Cost {
            m_kib: Argon2Cost::MIN_M_KIB,
            t: 1,
            p: 1,
        },
        ..policy()
    };
    assert_eq!(
        open_bytes(&pass, OpenKey::Passphrase(&keys.passphrase), &tight).expect("within budget"),
        PLAINTEXT
    );
}
