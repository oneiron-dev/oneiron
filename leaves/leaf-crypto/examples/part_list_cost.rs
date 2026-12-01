//! The cost of one seal and one open of a 32-byte payload under each list the drill
//! uses: the pair as `0x0101`, the pair as a list, with FrodoKEM-1344 (F), with
//! HQC-5 (H), with both (FH). A plain loop, printed. It is a measurement and no
//! test: it proves nothing and nothing counts it.
//!
//! `cargo run -p leaf-crypto --release --example part_list_cost`

use std::time::Instant;

use getrandom::SysRng;
use leaf_crypto::{
    AlgorithmId, Argon2Cost, CapsuleClass, Envelope, HybridSecretKey, OpenKey, OpenPolicy, PartKey,
    PartRecipient, Purpose, SealKey, SealParams, SuiteId, WrapType, algorithm, draw_from, seal,
};

const RUNS: u32 = 50;
const PAYLOAD: &[u8] = b"a 256-bit data key would go here";

fn timed(name: &str, seal_one: &mut dyn FnMut() -> Envelope, open_one: &dyn Fn(&Envelope)) {
    let envelope = seal_one();
    let start = Instant::now();
    for _ in 0..RUNS {
        std::hint::black_box(seal_one());
    }
    let sealing = start.elapsed() / RUNS;
    let start = Instant::now();
    for _ in 0..RUNS {
        open_one(&envelope);
    }
    let opening = start.elapsed() / RUNS;
    println!(
        "{name:>12}: seal {:.6} s, open {:.6} s, envelope {} bytes",
        sealing.as_secs_f64(),
        opening.as_secs_f64(),
        envelope.len()
    );
}

fn main() {
    use AlgorithmId as Id;
    let params = SealParams {
        suite: SuiteId::XCHACHA20POLY1305_V1,
        purpose: Purpose::EscrowRecipient,
        epoch: 2,
        key_id: b"recipient-key-1",
        recipient: b"escrow-e",
        vault_id: b"vault-1",
    };
    let exchanges = [SuiteId::KEM_X25519_MLKEM1024_V1, SuiteId::KEM_PART_LIST_V1];
    let policy = OpenPolicy {
        purpose: params.purpose,
        vault_id: params.vault_id,
        recipient: params.recipient,
        key_id: params.key_id,
        wraps: &[WrapType::HybridCapsule],
        aead_suites: &[params.suite],
        kem_suites: &exchanges,
        min_epoch: 1,
        argon2_max: Argon2Cost::RFC9106_SECOND,
    };
    let class = CapsuleClass::KeptForYears;

    let pair = HybridSecretKey::from_seeds(&[3; 64], &[4; 32]);
    timed(
        "A (0x0101)",
        &mut || {
            let key = SealKey::Hybrid {
                recipient: pair.public_key(),
                kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
            };
            seal(&params, key, PAYLOAD, &mut SysRng).expect("seal")
        },
        &|envelope| {
            drop(
                envelope
                    .open(OpenKey::Hybrid(&pair), &policy)
                    .expect("open"),
            )
        },
    );

    let lists: [(&str, &[Id]); 4] = [
        ("A as a list", &[Id::X25519, Id::ML_KEM_1024]),
        ("F", &[Id::X25519, Id::ML_KEM_1024, Id::FRODO_KEM_1344_AES]),
        ("H", &[Id::X25519, Id::ML_KEM_1024, Id::HQC_5]),
        (
            "FH",
            &[
                Id::X25519,
                Id::ML_KEM_1024,
                Id::FRODO_KEM_1344_AES,
                Id::HQC_5,
            ],
        ),
    ];
    for (name, ids) in lists {
        let rows: Vec<_> = ids.iter().map(|id| algorithm(*id).expect("row")).collect();
        let key = |row: &&leaf_crypto::Algorithm<'_>| {
            row.generate_key(&mut draw_from(&mut SysRng)).expect("key")
        };
        let keys: Vec<_> = rows.iter().map(key).collect();
        let to: Vec<PartRecipient<'_>> = rows
            .iter()
            .zip(&keys)
            .map(|(part, keys)| PartRecipient {
                part: *part,
                public_key: &keys.public_key,
                key_record: [7; 16],
            })
            .collect();
        let with: Vec<PartKey<'_>> = rows
            .iter()
            .zip(&keys)
            .map(|(part, keys)| PartKey {
                part: *part,
                secret_key: &keys.secret_key,
                public_key: &keys.public_key,
            })
            .collect();
        timed(
            name,
            &mut || {
                let key = SealKey::Parts {
                    class,
                    recipients: &to,
                };
                seal(&params, key, PAYLOAD, &mut SysRng).expect("seal")
            },
            &|envelope| {
                let key = OpenKey::Parts { class, keys: &with };
                drop(envelope.open(key, &policy).expect("open"));
            },
        );
    }
}
