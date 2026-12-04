//! What each part of the switch costs on this machine (the owner's question before he decides on FrodoKEM: "what
//! each extra part costs (latency per capsule, bytes)"). A plain loop, printed: the median of 50 runs of each step.
//! It is a measurement and no test: it proves nothing and nothing counts it.
//!
//! `cargo run -p leaf-crypto --release --example switch_costs`
//!
//! 1. Per capsule list (`0x0101` = X25519 + ML-KEM-1024; the pair as a list; + FrodoKEM-1344; + HQC-5; + both): one
//!    seal and one open of a 32-byte payload (a data key), the envelope's bytes, the recipient's public-key bytes.
//! 2. Per signature of a receipt (Ed25519; Ed25519 + ML-DSA-87; Ed25519 + SLH-DSA-SHA2-256s): one sign, one verify
//!    as the core verifies (the pinned keys read, the record parsed, every part checked), the bytes a receipt stores
//!    (the core's format byte and the record, signer and key ids of 33 bytes as the core writes them), the bytes of
//!    the signer's pinned public keys.
//! 3. The step the core adds to each format-2 signature: the post-quantum key made from the kept seed.
//! 4. A normal day of a vault, under the model printed with it: the counts times the medians (a receipt's cost in the
//!    day is the key made from its seed, the sign and one verify).

use std::time::{Duration, Instant};

use getrandom::SysRng;
use leaf_crypto::{
    AlgorithmId, Argon2Cost, CapsuleClass, Envelope, HybridSecretKey, OpenKey, OpenPolicy, PartKey,
    PartRecipient, Purpose, SealKey, SealParams, SigPurpose, SignatureRecord, SigningKey, SuiteId,
    VerifyPolicy, VerifyingKey, WrapType, algorithm, draw_from, seal, sign,
};

const RUNS: usize = 50;
const PAYLOAD: &[u8] = b"a 256-bit data key would go here";
/// The core's signer id and key ids: one stored id of 33 bytes.
const ID: [u8; 33] = [7; 33];
/// What the core signs: a 32-byte digest of the framed message.
const SUBJECT: [u8; 32] = [9; 32];

/// The model of a normal day of one vault, stated rather than counted (counting would need a meter in the core).
/// Every act the Gate commits leaves one receipt: a person's notes, mail fetched and filed, settings, pack jobs,
/// about one a minute over 16 waking hours. A capsule to a public key is sealed when a machine joins or is sent a
/// world key, a bundle between machines, an escrow or backup wrap; and opened when a machine starts or receives.
/// Roots, acts on the policy, releases and checkpoints sign with SLH-DSA; one checkpoint a day.
const DAY_RECEIPTS: u32 = 1_000;
const DAY_SEALS: u32 = 20;
const DAY_OPENS: u32 = 20;
const DAY_CHECKPOINTS: u32 = 1;

fn median(mut step: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            step();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[RUNS / 2]
}

fn micros(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

struct Capsule {
    name: &'static str,
    seal: Duration,
    open: Duration,
    envelope: usize,
    key: usize,
}

struct Signed {
    name: &'static str,
    sign: Duration,
    verify: Duration,
    stored: usize,
    pinned: usize,
}

fn capsule(
    name: &'static str,
    key_bytes: usize,
    seal_one: &mut dyn FnMut() -> Envelope,
    open_one: &dyn Fn(&Envelope),
) -> Capsule {
    let envelope = seal_one();
    let seal = median(|| drop(std::hint::black_box(seal_one())));
    let open = median(|| open_one(&envelope));
    Capsule { name, seal, open, envelope: envelope.len(), key: key_bytes }
}

fn capsules() -> Vec<Capsule> {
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
    let mut out = vec![capsule(
        "0x0101 X25519+ML-KEM-1024",
        leaf_crypto::HYBRID_PUBLIC_KEY_LEN,
        &mut || {
            let key = SealKey::Hybrid { recipient: pair.public_key(), kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1 };
            seal(&params, key, PAYLOAD, &mut SysRng).expect("seal")
        },
        &|envelope| drop(envelope.open(OpenKey::Hybrid(&pair), &policy).expect("open")),
    )];

    let lists: [(&str, &[Id]); 4] = [
        ("the pair as a list", &[Id::X25519, Id::ML_KEM_1024]),
        ("+ FrodoKEM-1344", &[Id::X25519, Id::ML_KEM_1024, Id::FRODO_KEM_1344_AES]),
        ("+ HQC-5", &[Id::X25519, Id::ML_KEM_1024, Id::HQC_5]),
        ("+ FrodoKEM-1344 + HQC-5", &[Id::X25519, Id::ML_KEM_1024, Id::FRODO_KEM_1344_AES, Id::HQC_5]),
    ];
    for (name, ids) in lists {
        let rows: Vec<_> = ids.iter().map(|id| algorithm(*id).expect("row")).collect();
        let keys: Vec<_> = rows
            .iter()
            .map(|row| row.generate_key(&mut draw_from(&mut SysRng)).expect("key"))
            .collect();
        let to: Vec<PartRecipient<'_>> = rows
            .iter()
            .zip(&keys)
            .map(|(part, keys)| PartRecipient { part: *part, public_key: &keys.public_key, key_record: [7; 16] })
            .collect();
        let with: Vec<PartKey<'_>> = rows
            .iter()
            .zip(&keys)
            .map(|(part, keys)| PartKey { part: *part, secret_key: &keys.secret_key, public_key: &keys.public_key })
            .collect();
        let key_bytes = keys.iter().map(|k| k.public_key.len()).sum();
        out.push(capsule(
            name,
            key_bytes,
            &mut || seal(&params, SealKey::Parts { class, recipients: &to }, PAYLOAD, &mut SysRng).expect("seal"),
            &|envelope| drop(envelope.open(OpenKey::Parts { class, keys: &with }, &policy).expect("open")),
        ));
    }
    out
}

fn signature(name: &'static str, suite: SuiteId, keys: &[SigningKey]) -> Signed {
    let ids: Vec<(&[u8], &SigningKey)> = keys.iter().map(|key| (&ID[..], key)).collect();
    let pins: Vec<(SuiteId, Vec<u8>)> = keys.iter().map(|key| (key.suite(), key.verifying_key().to_bytes())).collect();
    let signed = || sign(suite, SigPurpose::Receipt, 1, &ID, &SUBJECT, &ids, &mut SysRng).expect("sign");
    let stored = signed().to_bytes();
    let policy = VerifyPolicy { suite, purpose: SigPurpose::Receipt, signer: &ID, min_epoch: 1 };
    let verify = || {
        let read: Vec<VerifyingKey> = pins.iter().map(|(suite, bytes)| VerifyingKey::from_bytes(*suite, bytes).expect("pin")).collect();
        let with: Vec<(&[u8], &VerifyingKey)> = read.iter().map(|key| (&ID[..], key)).collect();
        SignatureRecord::parse(&stored).expect("parse").verify(&SUBJECT, &policy, &with).expect("verify");
    };
    Signed {
        name,
        sign: median(|| drop(std::hint::black_box(signed()))),
        verify: median(verify),
        stored: 1 + stored.len(),
        pinned: pins.iter().map(|(_, bytes)| bytes.len()).sum(),
    }
}

fn main() {
    println!("Median of {RUNS} runs each, release build, one thread.\n");
    println!("Capsules (one seal and one open of a 32-byte payload):");
    println!("{:<28} {:>10} {:>10} {:>14} {:>16}", "list", "seal us", "open us", "envelope B", "recipient key B");
    let capsules = capsules();
    for c in &capsules {
        println!("{:<28} {:>10.0} {:>10.0} {:>14} {:>16}", c.name, micros(c.seal), micros(c.open), c.envelope, c.key);
    }

    let ed = || SigningKey::generate_ed25519(&mut SysRng).expect("ed25519");
    let signatures = [
        signature("Ed25519 (format 1)", SuiteId::SIG_ED25519_V1, &[ed()]),
        signature("Ed25519 + ML-DSA-87", SuiteId::SIG_DUAL_ED25519_MLDSA87_V1, &[ed(), SigningKey::generate_mldsa87(&mut SysRng).expect("ml-dsa-87")]),
        signature("Ed25519 + SLH-DSA-256s", SuiteId::SIG_DUAL_ED25519_SLHDSA_SHA2_256S_V1, &[ed(), SigningKey::generate_slhdsa_sha2_256s(&mut SysRng).expect("slh-dsa")]),
    ];
    println!("\nSignatures of a receipt (sign; verify with the pins read and the record parsed):");
    println!("{:<28} {:>10} {:>10} {:>14} {:>16}", "record", "sign us", "verify us", "per receipt B", "pinned keys B");
    for s in &signatures {
        println!("{:<28} {:>10.0} {:>10.0} {:>14} {:>16}", s.name, micros(s.sign), micros(s.verify), s.stored, s.pinned);
    }

    // The core keeps one 32-byte seed per signing key and makes the post-quantum key from it at each format-2
    // signature (core-secret's `signing`): that step is part of the core's cost per receipt.
    let made_mldsa = median(|| drop(std::hint::black_box(SigningKey::mldsa87_from_seed(&[5; 32]))));
    let made_slhdsa = median(|| drop(std::hint::black_box(SigningKey::slhdsa_sha2_256s_from_seeds(&[5; 32], &[6; 32], &[7; 32]))));
    println!("{:<28} {:>10.0}", "ML-DSA-87 key from its seed", micros(made_mldsa));
    println!("{:<28} {:>10.0}", "SLH-DSA-256s key from seeds", micros(made_slhdsa));

    println!(
        "\nA normal day of one vault (model: {DAY_RECEIPTS} receipts signed and verified once each, {DAY_SEALS} capsule seals, {DAY_OPENS} capsule opens, {DAY_CHECKPOINTS} checkpoint signed Ed25519 + SLH-DSA-256s):"
    );
    let checkpoint = &signatures[2];
    let rare_ms = f64::from(DAY_CHECKPOINTS) * micros(made_slhdsa + checkpoint.sign + checkpoint.verify) / 1e3;
    println!("{:<28} {:>14} {:>14}", "receipts signed as", "ms per day", "KB per day");
    for (s, made) in signatures[..2].iter().zip([Duration::ZERO, made_mldsa]) {
        let ms = f64::from(DAY_RECEIPTS) * micros(made + s.sign + s.verify) / 1e3;
        let kb = f64::from(DAY_RECEIPTS) * s.stored as f64 / 1e3;
        println!("{:<28} {:>14.1} {:>14.1}", s.name, ms, kb);
    }
    println!("{:<28} {:>14} {:>14}", "capsules sealed to", "ms per day", "KB per day");
    for c in &capsules {
        let ms = (f64::from(DAY_SEALS) * micros(c.seal) + f64::from(DAY_OPENS) * micros(c.open)) / 1e3;
        let kb = f64::from(DAY_SEALS) * c.envelope as f64 / 1e3;
        println!("{:<28} {:>14.1} {:>14.1}", c.name, ms, kb);
    }
    println!("{:<28} {:>14.1} {:>14.1}", "the day's checkpoint", rare_ms, f64::from(DAY_CHECKPOINTS) * checkpoint.stored as f64 / 1e3);
}
