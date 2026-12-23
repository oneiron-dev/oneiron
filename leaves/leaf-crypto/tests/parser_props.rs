// COPIED FROM crates/oneiron-crypto/tests/parser_props.rs @ fc850abbb26
//! Bounded property fuzzing of the envelope parser, and a signature record cut or changed
//! at every byte (runs in the normal test gate): mutations of valid encodings never panic, and anything that parses
//! re-encodes to exactly its input (one canonical encoding). The coverage-guided
//! cargo-fuzz targets for the same parsers live in `fuzz/`.

use leaf_crypto::{
    Argon2Cost, Envelope, HybridSecretKey, Kek, Passphrase, Purpose, RecoverySecret, SealKey,
    SealParams, SigPurpose, SignatureRecord, SigningKey, SuiteId, seal, sign,
};
use proptest::prelude::*;

fn envelope_corpus() -> Vec<Vec<u8>> {
    let kek = Kek::from_bytes_ref(&[1; 32]);
    let pass = Passphrase::new(b"pass phrase").expect("passphrase");
    let rec = RecoverySecret::from_bytes([2; 32]);
    let hybrid = HybridSecretKey::from_seeds(&[3; 64], &[4; 32]);
    let keys = [
        SealKey::SymmetricKek(&kek),
        SealKey::Passphrase {
            passphrase: &pass,
            cost: Argon2Cost {
                m_kib: Argon2Cost::MIN_M_KIB,
                t: 1,
                p: 1,
            },
        },
        SealKey::DeviceKeystore(&kek),
        SealKey::Passkey(&kek),
        SealKey::ShamirRecovery {
            secret: &rec,
            threshold: 2,
            shares: 3,
            share_set_id: [5; 16],
        },
        SealKey::Hybrid {
            recipient: hybrid.public_key(),
            kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
        },
    ];
    keys.into_iter()
        .enumerate()
        .map(|(i, key)| {
            let suite = if i % 2 == 0 {
                SuiteId::XCHACHA20POLY1305_V1
            } else {
                SuiteId::AES256GCM_V1
            };
            let params = SealParams {
                suite,
                purpose: Purpose::VaultDek,
                epoch: 1,
                key_id: b"k",
                recipient: b"r",
                vault_id: b"v",
            };
            seal(&params, key, b"payload", &mut getrandom::SysRng)
                .expect("seal")
                .to_bytes()
        })
        .collect()
}

#[derive(Debug, Clone)]
enum Mutation {
    Flip { at: usize, bit: u8 },
    Set { at: usize, value: u8 },
    Truncate { at: usize },
    Insert { at: usize, value: u8 },
    Remove { at: usize },
}

fn mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        (any::<usize>(), 0u8..8).prop_map(|(at, bit)| Mutation::Flip { at, bit }),
        (any::<usize>(), any::<u8>()).prop_map(|(at, value)| Mutation::Set { at, value }),
        any::<usize>().prop_map(|at| Mutation::Truncate { at }),
        (any::<usize>(), any::<u8>()).prop_map(|(at, value)| Mutation::Insert { at, value }),
        any::<usize>().prop_map(|at| Mutation::Remove { at }),
    ]
}

fn apply(bytes: &[u8], mutations: &[Mutation]) -> Vec<u8> {
    let mut b = bytes.to_vec();
    for m in mutations {
        if b.is_empty() {
            break;
        }
        let n = b.len();
        match *m {
            Mutation::Flip { at, bit } => b[at % n] ^= 1 << bit,
            Mutation::Set { at, value } => b[at % n] = value,
            Mutation::Truncate { at } => b.truncate(at % n),
            Mutation::Insert { at, value } => b.insert(at % (n + 1), value),
            Mutation::Remove { at } => {
                b.remove(at % n);
            }
        }
    }
    b
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

    #[test]
    fn mutated_envelopes_never_panic_and_stay_canonical(
        which in 0usize..6,
        mutations in proptest::collection::vec(mutation(), 1..4),
    ) {
        let corpus = envelope_corpus_cached();
        let bytes = apply(&corpus[which], &mutations);
        if let Ok(env) = Envelope::parse(&bytes) {
            prop_assert_eq!(env.to_bytes(), bytes);
        }
    }
}

fn envelope_corpus_cached() -> &'static [Vec<u8>] {
    static CORPUS: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    CORPUS.get_or_init(envelope_corpus)
}

/// A signature record cut at any length is refused, and one changed at any byte never panics and stays canonical.
#[test]
fn a_cut_or_changed_signature_record_never_panics_and_stays_canonical() {
    let key = SigningKey::generate_ed25519(&mut getrandom::SysRng).unwrap();
    let keys: [(&[u8], &SigningKey); 1] = [(b"e", &key)];
    let record = sign(SuiteId::SIG_ED25519_V1, SigPurpose::BatchCheckpoint, 1, b"signer", b"subject", &keys, &mut getrandom::SysRng).unwrap().to_bytes();
    assert!(SignatureRecord::parse(&record).is_ok());
    for at in 0..record.len() {
        assert!(SignatureRecord::parse(&record[..at]).is_err(), "cut at {at}");
        for bit in 0..8 {
            let mut changed = record.clone();
            changed[at] ^= 1 << bit;
            if let Ok(read) = SignatureRecord::parse(&changed) {
                assert_eq!(read.to_bytes(), changed);
            }
        }
    }
}
