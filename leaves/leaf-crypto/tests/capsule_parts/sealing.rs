//! Sealing to a list of parts and opening it (the adaptive switch, version 2, part
//! 4): one loop over the list and one combine. The combine's own inputs are proven
//! beside it (`src/envelope/parts/tests.rs`); here the two doors run whole.

use std::time::Instant;

use leaf_crypto::{PartKey, PartRecipient};

use super::*;

mod doors;

const PAYLOAD: &[u8] = b"a 256-bit data key would go here";

/// A recipient's key pairs for the parts of one list, made from one fixed draw.
struct Keys<'a>(Vec<(&'a Algorithm<'a>, PartKeyPair)>);

fn keys_of<'a>(parts: &[&'a Algorithm<'a>], label: &[u8]) -> Keys<'a> {
    let mut rng = fixed(label);
    let pair = |part: &&'a Algorithm<'a>| {
        let keys = part.generate_key(&mut draw_from(&mut rng)).expect("key");
        (*part, keys)
    };
    Keys(parts.iter().map(pair).collect())
}

/// The first 16 bytes of a digest of the key: a stand-in for the reference of a
/// signed key record, which is built above the leaf.
fn reference(public_key: &[u8]) -> [u8; 16] {
    Sha3_256::digest(public_key)[..16].try_into().expect("16")
}

impl Keys<'_> {
    fn sealing(&self) -> Vec<PartRecipient<'_>> {
        let mut to = Vec::new();
        for (part, keys) in &self.0 {
            to.push(PartRecipient {
                part,
                public_key: &keys.public_key,
                key_record: reference(&keys.public_key),
            });
        }
        to
    }

    fn opening(&self) -> Vec<PartKey<'_>> {
        let mut with = Vec::new();
        for (part, keys) in &self.0 {
            with.push(PartKey {
                part,
                secret_key: &keys.secret_key,
                public_key: &keys.public_key,
            });
        }
        with
    }
}

fn parts(ids: &[AlgorithmId]) -> Vec<&'static Algorithm<'static>> {
    let all = every_part();
    let part = |id: &AlgorithmId| *all.iter().find(|part| part.facts.id == *id).expect("part");
    ids.iter().map(part).collect()
}

/// The lists the drill uses in the list form: the pair, with FrodoKEM-1344 (F), with
/// HQC-5 (H), with both (FH), with the megabyte part (L), with the shared-secret
/// part (P).
fn drill_lists() -> Vec<(&'static str, Vec<AlgorithmId>, CapsuleClass)> {
    use CapsuleClass::{BetweenYourMachines, KeptForYears, ToSomeoneElse};
    vec![
        ("the pair as a list", vec![X, M], ToSomeoneElse),
        ("F", vec![X, M, F], KeptForYears),
        ("H", vec![X, M, H], BetweenYourMachines),
        ("FH", vec![X, M, F, H], KeptForYears),
        ("L", vec![X, M, MegabytePart::FACTS.id], KeptForYears),
        (
            "P",
            vec![X, M, SharedSecretPart::FACTS.id],
            BetweenYourMachines,
        ),
    ]
}

fn list_policy() -> OpenPolicy<'static> {
    OpenPolicy {
        purpose: Purpose::EscrowRecipient,
        vault_id: VAULT,
        recipient: RECIPIENT,
        key_id: KEY_ID,
        wraps: &[WrapType::HybridCapsule],
        aead_suites: &[SuiteId::XCHACHA20POLY1305_V1, SuiteId::AES256GCM_V1],
        kem_suites: &[SuiteId::KEM_PART_LIST_V1],
        min_epoch: 1,
        argon2_max: Argon2Cost::RFC9106_SECOND,
    }
}

fn seal_list(
    to: &[PartRecipient<'_>],
    class: CapsuleClass,
    rng: &mut impl rand_core::TryCryptoRng,
) -> leaf_crypto::Result<Envelope> {
    let key = SealKey::Parts {
        class,
        recipients: to,
    };
    seal(&seal_params(), key, PAYLOAD, rng)
}

fn open_list(
    envelope: &Envelope,
    keys: &[PartKey<'_>],
    class: CapsuleClass,
) -> leaf_crypto::Result<Vec<u8>> {
    let key = OpenKey::Parts { class, keys };
    Ok(envelope.open(key, &list_policy())?.to_vec())
}

/// The promise: every list the drill uses seals and opens. The header states the
/// class and names the parts in the order given, each with its record's reference;
/// what was written parses to the same envelope for a reader of its class; and a
/// second seal draws afresh.
#[test]
fn a_list_seals_and_opens_under_every_list_of_the_drill() {
    for (name, ids, class) in drill_lists() {
        let keys = keys_of(&parts(&ids), name.as_bytes());
        let envelope = seal_list(&keys.sealing(), class, &mut rng()).expect(name);
        let WrapParams::Parts(list) = &envelope.header().wrap_params else {
            panic!("{name}: a list");
        };
        assert_eq!(list.class, class, "{name}");
        let named: Vec<_> = list
            .parts
            .iter()
            .map(|p| (p.algorithm, p.key_record))
            .collect();
        let given: Vec<_> = keys
            .sealing()
            .iter()
            .map(|to| (to.part.facts.id, to.key_record))
            .collect();
        assert_eq!(named, given, "{name}");

        let bytes = envelope.to_bytes();
        let read = Envelope::parse_as_class(&bytes, class, &TEST_PARTS).expect(name);
        assert_eq!(read, envelope, "{name}");
        assert_eq!(
            open_list(&read, &keys.opening(), class).expect(name),
            PAYLOAD
        );

        let again = seal_list(&keys.sealing(), class, &mut rng()).expect(name);
        assert_ne!(again.to_bytes(), bytes, "{name}: a fresh draw");
        assert_eq!(
            open_list(&again, &keys.opening(), class).expect(name),
            PAYLOAD
        );
    }
}

/// The promise: every listed part is required. Per list, with every other key
/// right: another private key for any one part, the recipient's public key of
/// another pair bound for any one part, and a private key one byte short each fail,
/// and each with the one word a failed open has.
#[test]
fn a_wrong_private_key_for_any_one_part_fails() {
    let failed = Some(Error::OpenFailed);
    for (name, ids, class) in drill_lists() {
        let keys = keys_of(&parts(&ids), name.as_bytes());
        let other = keys_of(&parts(&ids), b"another recipient");
        let envelope = seal_list(&keys.sealing(), class, &mut rng()).expect(name);
        for i in 0..ids.len() {
            let (own, others) = (&keys.0[i].1, &other.0[i].1);
            // The shared-secret fixture has one fixed secret: its wrong key is made.
            let mut wrong = Zeroizing::new(others.secret_key.expose().to_vec());
            if wrong[..] == *own.secret_key.expose() {
                wrong[9] ^= 0x20;
            }
            let wrong = PartSecret::from_slice(&wrong);
            let mut opening = keys.opening();
            opening[i].secret_key = &wrong;
            let opened = open_list(&envelope, &opening, class);
            assert_eq!(opened.err(), failed, "{name}: private key of part {i}");

            let short = PartSecret::from_slice(&own.secret_key.expose()[1..]);
            let mut opening = keys.opening();
            opening[i].secret_key = &short;
            let opened = open_list(&envelope, &opening, class);
            assert_eq!(opened.err(), failed, "{name}: short key of part {i}");

            if others.public_key != own.public_key {
                let mut opening = keys.opening();
                opening[i].public_key = &others.public_key;
                let opened = open_list(&envelope, &opening, class);
                assert_eq!(opened.err(), failed, "{name}: public key of part {i}");
            }
        }
        // Every key right: it opens. The failures above were the keys'.
        assert_eq!(
            open_list(&envelope, &keys.opening(), class).expect(name),
            PAYLOAD
        );
    }
}

/// A part that counts the steps it runs and fails them when told to. A fixture: it
/// locks nothing.
struct Stepping {
    steps: AtomicUsize,
    fails: bool,
}

const STEPPING_SIZES: PartSizes = PartSizes {
    public_key: 32,
    secret_key: 32,
    encapsulation: 32,
    shared_secret: 32,
};

impl Stepping {
    const fn new(fails: bool) -> Self {
        Self {
            steps: AtomicUsize::new(0),
            fails,
        }
    }

    fn facts(id: u16) -> AlgorithmFacts {
        AlgorithmFacts {
            id: AlgorithmId(id),
            name: "test-stepping",
            kind: PartKind::SharedSecret,
            family: Family::SharedSecret,
            sizes: STEPPING_SIZES,
            combiner_key: CombinerKey::Whole,
        }
    }

    fn step(&self, refusal: Error) -> leaf_crypto::Result<()> {
        self.steps.fetch_add(1, Ordering::SeqCst);
        if self.fails { Err(refusal) } else { Ok(()) }
    }

    fn steps(&self) -> usize {
        self.steps.swap(0, Ordering::SeqCst)
    }
}

impl PartProvider for Stepping {
    fn sizes(&self) -> PartSizes {
        STEPPING_SIZES
    }
    fn generate_key(&self, draw: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        let mut seed = [0u8; 32];
        draw(&mut seed)?;
        Ok(PartKeyPair {
            public_key: Sha3_256::digest(seed).to_vec(),
            secret_key: PartSecret::from_slice(&seed),
        })
    }
    fn encapsulate(
        &self,
        public_key: &[u8],
        draw: &mut Draw<'_>,
    ) -> leaf_crypto::Result<PartEncapsulation> {
        self.step(Error::KemKeyRejected)?;
        let mut encapsulation = vec![0u8; 32];
        draw(&mut encapsulation)?;
        let shared_secret = MegabytePart::secret(public_key, &encapsulation);
        Ok(PartEncapsulation {
            encapsulation,
            shared_secret,
        })
    }
    fn decapsulate(
        &self,
        secret_key: &[u8],
        encapsulation: &[u8],
    ) -> leaf_crypto::Result<PartSecret> {
        self.step(Error::OpenFailed)?;
        Ok(MegabytePart::secret(
            &Sha3_256::digest(secret_key),
            encapsulation,
        ))
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

/// The promise: every part's step runs even when one fails, at the seal and at the
/// open, wherever in the list the failing part stands; the caller learns one word
/// at the end and not which part. A failed draw is the generator's word, and the
/// later parts' steps still ran.
#[test]
fn every_parts_step_runs_even_when_one_fails() {
    let good = [const { Stepping::new(false) }; 3];
    let bad = [const { Stepping::new(true) }; 3];
    let ids = [0x7f01u16, 0x7f02, 0x7f03];
    let part =
        |from: &'static [Stepping; 3], i: usize| Algorithm::new(Stepping::facts(ids[i]), &from[i]);
    let good: &'static [Stepping; 3] = Box::leak(Box::new(good));
    let bad: &'static [Stepping; 3] = Box::leak(Box::new(bad));
    let honest = [0, 1, 2].map(|i| part(good, i));
    let class = CapsuleClass::BetweenYourMachines;
    let steps = || [0, 1, 2].map(|i| good[i].steps() + bad[i].steps());

    let all: Vec<&Algorithm<'_>> = honest.iter().collect();
    let keys = keys_of(&all, b"stepping");
    let envelope = seal_list(&keys.sealing(), class, &mut rng()).expect("seal");
    assert_eq!(steps(), [1, 1, 1]);
    assert_eq!(
        open_list(&envelope, &keys.opening(), class).expect("open"),
        PAYLOAD
    );
    assert_eq!(steps(), [1, 1, 1]);

    for failing in 0..3 {
        let broken = part(bad, failing);
        let mut to = keys.sealing();
        to[failing].part = &broken;
        let sealed = seal_list(&to, class, &mut rng());
        assert_eq!(
            sealed.err(),
            Some(Error::KemKeyRejected),
            "seal, part {failing}"
        );
        assert_eq!(steps(), [1, 1, 1], "seal, part {failing}");

        let mut with = keys.opening();
        with[failing].part = &broken;
        let opened = open_list(&envelope, &with, class);
        assert_eq!(
            opened.err(),
            Some(Error::OpenFailed),
            "open, part {failing}"
        );
        assert_eq!(steps(), [1, 1, 1], "open, part {failing}");
    }
    // The generator fails inside the first part's step (after the salt and the
    // nonce, 32 and 24 bytes): the two later parts' steps still run.
    let sealed = seal_list(
        &keys.sealing(),
        class,
        &mut Failing(fixed(b"short"), 32 + 24 + 16),
    );
    assert_eq!(sealed.err(), Some(Error::Rng));
    assert_eq!(steps(), [1, 1, 1]);
}

/// A generator that fails once it has given `.1` bytes.
struct Failing(Fixed, usize);

impl rand_core::TryRng for Failing {
    type Error = Error;

    fn try_next_u32(&mut self) -> Result<u32, Error> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Error> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Error> {
        self.1 = self.1.checked_sub(dst.len()).ok_or(Error::Rng)?;
        self.0.0.read(dst);
        Ok(())
    }
}

impl rand_core::TryCryptoRng for Failing {}

/// The doors that are judged on what the header says in the clear, before any key
/// is used and before any part's step runs: at the open, a class that is not the
/// reader's and keys that are not the list's parts in the list's order; at the
/// seal, no part, more parts than a list may have, a part twice and parts out of
/// order, which are refused and never sorted.
#[test]
fn a_list_is_refused_before_any_step_runs() {
    let counted: &'static [Stepping; 9] = Box::leak(Box::new([const { Stepping::new(false) }; 9]));
    let made: Vec<Algorithm<'_>> = (0..9)
        .map(|i| Algorithm::new(Stepping::facts(0x7f01 + i as u16), &counted[i]))
        .collect();
    let all: Vec<&Algorithm<'_>> = made.iter().collect();
    let ran = || counted.iter().map(Stepping::steps).sum::<usize>();
    let class = CapsuleClass::KeptForYears;
    let keys = keys_of(&all, b"nine");
    let (to, with) = (keys.sealing(), keys.opening());

    let envelope = seal_list(&to[..3], class, &mut rng()).expect("seal");
    assert_eq!(ran(), 3);
    // The open: the class first, then the keys against the list.
    for other in [
        CapsuleClass::BetweenYourMachines,
        CapsuleClass::ToSomeoneElse,
    ] {
        let mismatch = Error::ClassMismatch {
            expected: other,
            found: class,
        };
        assert_eq!(
            open_list(&envelope, &with[..3], other).err(),
            Some(mismatch.clone())
        );
        // The class is judged before the keys are even compared with the list.
        assert_eq!(
            open_list(&envelope, &with[..2], other).err(),
            Some(mismatch)
        );
    }
    let not_the_lists = Some(Error::WrongKeyForWrap {
        wrap: WrapType::HybridCapsule,
    });
    let swapped = [with[1], with[0], with[2]];
    let another = [with[0], with[1], with[3]];
    for keys in [&with[..2], &with[..4], &swapped[..], &another[..], &[][..]] {
        assert_eq!(open_list(&envelope, keys, class).err(), not_the_lists);
    }
    assert_eq!(ran(), 0, "no step ran for a refused open");
    assert_eq!(
        open_list(&envelope, &with[..3], class).expect("open"),
        PAYLOAD
    );
    assert_eq!(ran(), 3);

    // The seal.
    let count = |count| {
        Some(Error::PartCount {
            count,
            max: MAX_PARTS,
        })
    };
    assert_eq!(seal_list(&[], class, &mut rng()).err(), count(0));
    assert_eq!(seal_list(&to, class, &mut rng()).err(), count(9));
    assert!(seal_list(&to[..8], class, &mut rng()).is_ok());
    assert_eq!(ran(), 8);
    let out_of_order = [to[1], to[0], to[2]];
    let sealed = seal_list(&out_of_order, class, &mut rng());
    assert_eq!(sealed.err(), Some(Error::PartsOutOfOrder));
    let twice = [to[0], to[1], to[1]];
    let sealed = seal_list(&twice, class, &mut rng());
    assert_eq!(sealed.err(), Some(Error::PartRepeated(0x7f02)));
    assert_eq!(ran(), 0, "no step ran for a refused seal");
}

/// A shared-secret part whose secret the test chooses: both ends hold the 32 bytes.
/// A fixture for the pairing secret, which is not built.
struct Paired([u8; 32]);

impl PartProvider for Paired {
    fn sizes(&self) -> PartSizes {
        SHARED_SECRET_SIZES
    }
    fn generate_key(&self, _: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        Ok(PartKeyPair {
            public_key: Vec::new(),
            secret_key: PartSecret::from_slice(&self.0),
        })
    }
    fn encapsulate(&self, _: &[u8], draw: &mut Draw<'_>) -> leaf_crypto::Result<PartEncapsulation> {
        let mut encapsulation = vec![0u8; 32];
        draw(&mut encapsulation)?;
        let shared_secret = MegabytePart::secret(&self.0, &encapsulation);
        Ok(PartEncapsulation {
            encapsulation,
            shared_secret,
        })
    }
    fn decapsulate(
        &self,
        secret_key: &[u8],
        encapsulation: &[u8],
    ) -> leaf_crypto::Result<PartSecret> {
        Ok(MegabytePart::secret(secret_key, encapsulation))
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

/// The promise: a shared-secret part, handed in by the test as a value, changes the
/// capsule's key when its secret changes and nothing else does. Two capsules sealed
/// from the same draws to the same public keys, whose shared secrets differ in one
/// bit, have the same header (the same salt, parts and nonce) and another
/// ciphertext; and each opens with its own shared secret alone.
#[test]
fn a_shared_secret_part_changes_the_capsules_key_when_its_secret_changes() {
    let class = CapsuleClass::BetweenYourMachines;
    let mut other_secret = [0x33u8; 32];
    other_secret[31] ^= 0x01;
    let (one, other) = (Paired([0x33; 32]), Paired(other_secret));
    let (one, other) = (
        Algorithm::new(SharedSecretPart::FACTS, &one),
        Algorithm::new(SharedSecretPart::FACTS, &other),
    );
    let rows = parts(&[X, M]);
    let keys_one = keys_of(&[rows[0], rows[1], &one], b"paired");
    let keys_other = keys_of(&[rows[0], rows[1], &other], b"paired");
    assert_eq!(keys_one.0[0].1.public_key, keys_other.0[0].1.public_key);
    assert_eq!(keys_one.0[1].1.public_key, keys_other.0[1].1.public_key);

    let sealed_one = seal_list(&keys_one.sealing(), class, &mut fixed(b"one seal")).expect("seal");
    let sealed_other =
        seal_list(&keys_other.sealing(), class, &mut fixed(b"one seal")).expect("seal");
    let (bytes_one, bytes_other) = (sealed_one.to_bytes(), sealed_other.to_bytes());
    let header = bytes_one.len() - (PAYLOAD.len() + 16);
    assert_eq!(sealed_one.header(), sealed_other.header());
    assert_eq!(bytes_one[..header], bytes_other[..header]);
    assert_ne!(
        bytes_one[header..],
        bytes_other[header..],
        "the key changed"
    );

    assert_eq!(
        open_list(&sealed_one, &keys_one.opening(), class).expect("open"),
        PAYLOAD
    );
    assert_eq!(
        open_list(&sealed_other, &keys_other.opening(), class).expect("open"),
        PAYLOAD
    );
    let crossed = open_list(&sealed_one, &keys_other.opening(), class);
    assert_eq!(crossed.err(), Some(Error::OpenFailed));
    let crossed = open_list(&sealed_other, &keys_one.opening(), class);
    assert_eq!(crossed.err(), Some(Error::OpenFailed));
}

/// The doors between the pair and a list: the pair's key does not seal under the
/// list's id, neither kind of key opens the other's capsule, and a reader whose
/// policy takes the pair alone refuses a list by its name. `0x0101` stays the pair.
#[test]
fn the_pairs_key_and_a_lists_keys_do_not_stand_in_for_each_other() {
    let wrong_key = Some(Error::WrongKeyForWrap {
        wrap: WrapType::HybridCapsule,
    });
    let pair_key = hybrid();
    let as_list = SealKey::Hybrid {
        recipient: pair_key.public_key(),
        kem_suite: SuiteId::KEM_PART_LIST_V1,
    };
    assert_eq!(
        seal(&seal_params(), as_list, PAYLOAD, &mut rng()).err(),
        wrong_key
    );

    let class = CapsuleClass::KeptForYears;
    let keys = keys_of(&parts(&[X, M]), b"pair as a list");
    let list = seal_list(&keys.sealing(), class, &mut rng()).expect("seal");
    let both = [SuiteId::KEM_X25519_MLKEM1024_V1, SuiteId::KEM_PART_LIST_V1];
    let mut policy = list_policy();
    policy.kem_suites = &both;
    assert_eq!(
        list.open(OpenKey::Hybrid(&pair_key), &policy).err(),
        wrong_key
    );

    let pair = SealKey::Hybrid {
        recipient: pair_key.public_key(),
        kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
    };
    let pair = seal(&seal_params(), pair, PAYLOAD, &mut rng()).expect("seal");
    let with = keys.opening();
    let as_parts = OpenKey::Parts { class, keys: &with };
    assert_eq!(pair.open(as_parts, &policy).err(), wrong_key);
    assert_eq!(
        pair.open(OpenKey::Hybrid(&pair_key), &policy)
            .expect("open")[..],
        *PAYLOAD
    );

    // A reader whose policy takes the pair alone refuses the list by its name.
    policy.kem_suites = &both[..1];
    let as_parts = OpenKey::Parts { class, keys: &with };
    assert_eq!(
        list.open(as_parts, &policy).err(),
        Some(Error::SuiteNotAccepted("kem-part-list-v1"))
    );
}

/// The cost of one seal and one open under each list of the drill, for the report: a
/// plain loop, printed. Not a test of anything.
#[test]
#[ignore = "a measurement, run by hand: cargo test -p leaf-crypto --release --test capsule_parts -- --ignored --nocapture the_cost"]
fn the_cost_of_one_seal_and_one_open_per_list() {
    const RUNS: u32 = 50;
    let class = CapsuleClass::KeptForYears;
    let pair_key = hybrid();
    let mut policy = list_policy();
    let both = [SuiteId::KEM_X25519_MLKEM1024_V1, SuiteId::KEM_PART_LIST_V1];
    policy.kem_suites = &both;
    let pair = || SealKey::Hybrid {
        recipient: pair_key.public_key(),
        kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
    };
    let mut rng = fixed(b"cost");
    let timed =
        |name: &str, seal_one: &mut dyn FnMut() -> Envelope, open_one: &dyn Fn(&Envelope)| {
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
                "{name:>22}: seal {:.6} s, open {:.6} s, envelope {} bytes",
                sealing.as_secs_f64(),
                opening.as_secs_f64(),
                envelope.len()
            );
        };
    timed(
        "A (0x0101)",
        &mut || seal(&seal_params(), pair(), PAYLOAD, &mut rng).expect("seal"),
        &|envelope| {
            drop(
                envelope
                    .open(OpenKey::Hybrid(&pair_key), &policy)
                    .expect("open"),
            )
        },
    );
    let mut rng = fixed(b"cost of lists");
    for (name, ids) in [
        ("A as a list", vec![X, M]),
        ("F", vec![X, M, F]),
        ("H", vec![X, M, H]),
        ("FH", vec![X, M, F, H]),
    ] {
        let keys = keys_of(&parts(&ids), name.as_bytes());
        let (to, with) = (keys.sealing(), keys.opening());
        timed(
            name,
            &mut || seal_list(&to, class, &mut rng).expect("seal"),
            &|envelope| drop(open_list(envelope, &with, class).expect("open")),
        );
    }
}

// ---- the fixed-randomness vectors ----
//
// One vector per list the drill uses: A written as `0x0101`, F (A with FrodoKEM-1344),
// H (A with HQC-5), FH (A with both). `tests/vectors/part_list_vectors.py` makes them
// with code that shares none with this crate; that file says what it works out itself
// and what it is handed.

/// The first `len` bytes of the fixed stream of `label`: the vectors' randomness.
fn vector_draw(label: &str, len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    fixed(label.as_bytes()).0.read(&mut bytes);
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

/// The vectors' recipient: each row's key pair from the fixed draw of its name.
fn vector_keys() -> Keys<'static> {
    let pair = |part: &'static Algorithm<'static>| {
        let draw = vector_draw(&format!("vector key {}", part.facts.name), 112);
        (part, part.generate_key(&mut replay(draw)).expect("key"))
    };
    Keys(catalogue().iter().map(pair).collect())
}

/// A generator that replays `.0` and fails when it runs out.
struct Replayed(Vec<u8>, usize);

impl rand_core::TryRng for Replayed {
    type Error = Error;

    fn try_next_u32(&mut self) -> Result<u32, Error> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Error> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Error> {
        let end = self.1 + dst.len();
        dst.copy_from_slice(self.0.get(self.1..end).ok_or(Error::Rng)?);
        self.1 = end;
        Ok(())
    }
}

impl rand_core::TryCryptoRng for Replayed {}

/// Prints what the vectors' script is handed and does not make itself, under the
/// vectors' fixed draws: the ML-KEM-1024 encapsulation, and HQC-5's public key,
/// encapsulation and secret. (FrodoKEM's the script works out itself.)
#[test]
#[ignore = "prints the inputs of tests/vectors/part_list_vectors.py, run by hand: see that file"]
fn print_the_inputs_of_the_part_list_vectors() {
    let keys = vector_keys();
    let mut inputs = serde_json::Map::new();
    for (part, pair) in [&keys.0[1], &keys.0[3]] {
        let sealed = part
            .encapsulate(&pair.public_key, &mut replay(encapsulation_draw(part)))
            .expect("encapsulate");
        let mut row = serde_json::Map::new();
        row.insert(
            "encapsulation".into(),
            hex::encode(&sealed.encapsulation).into(),
        );
        if part.facts.id != M {
            row.insert("public_key".into(), hex::encode(&pair.public_key).into());
            let secret = hex::encode(sealed.shared_secret.expose());
            row.insert("shared_secret".into(), secret.into());
        }
        inputs.insert(part.facts.name.into(), row.into());
    }
    println!("{}", serde_json::Value::from(inputs));
}

/// The promise: with the vectors' fixed randomness the leaf writes, byte for byte,
/// the envelope that the independent script wrote for each of the four lists, draws
/// exactly the bytes the script expects in its order, and opens it. `0x0101` is
/// written by its own combiner, the three lists by the combine of the list form.
#[test]
fn the_fixed_randomness_vectors_of_the_four_lists_hold() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../vectors/part_list_vectors.json")).expect("json");
    let text = |vector: &serde_json::Value, field: &str| {
        vector[field]
            .as_str()
            .unwrap_or_else(|| panic!("{field}"))
            .to_string()
    };
    let keys = vector_keys();
    let class = CapsuleClass::KeptForYears;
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
            purpose: Purpose::EscrowRecipient,
            epoch: 5,
            key_id: KEY_ID,
            recipient: RECIPIENT,
            vault_id: VAULT,
        };
        let nonce = if suite == SuiteId::XCHACHA20POLY1305_V1 {
            24
        } else {
            12
        };
        let mut stream = vector_draw(&format!("vector salt {name}"), 32);
        stream.extend(vector_draw(&format!("vector nonce {name}"), nonce));
        let mut policy = list_policy();
        let both = [SuiteId::KEM_X25519_MLKEM1024_V1, SuiteId::KEM_PART_LIST_V1];
        policy.kem_suites = &both;

        let (envelope, opened) = if name == "A" {
            // The pair draws ML-KEM's `m` first, then the X25519 scalar.
            stream.extend(encapsulation_draw(keys.0[1].0));
            stream.extend(encapsulation_draw(keys.0[0].0));
            let seeds = (
                keys.0[1].1.secret_key.expose(),
                keys.0[0].1.secret_key.expose(),
            );
            let pair = HybridSecretKey::from_seeds(
                seeds.0.try_into().expect("64"),
                seeds.1.try_into().expect("32"),
            );
            let key = SealKey::Hybrid {
                recipient: pair.public_key(),
                kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
            };
            let mut rng = Replayed(stream, 0);
            let envelope = seal(&params, key, PAYLOAD, &mut rng).expect(name);
            assert_eq!(rng.1, rng.0.len(), "{name}: every fixed byte was drawn");
            let opened = envelope.open(OpenKey::Hybrid(&pair), &policy).expect(name);
            (envelope, opened.to_vec())
        } else {
            let listed = Keys(
                rows.iter()
                    .map(|row| {
                        let (part, pair) = &keys.0[*row];
                        let copy = PartKeyPair {
                            public_key: pair.public_key.clone(),
                            secret_key: PartSecret::from_slice(pair.secret_key.expose()),
                        };
                        (*part, copy)
                    })
                    .collect(),
            );
            for (part, _) in &listed.0 {
                stream.extend(encapsulation_draw(part));
            }
            let to = listed.sealing();
            let key = SealKey::Parts {
                class,
                recipients: &to,
            };
            let mut rng = Replayed(stream, 0);
            let envelope = seal(&params, key, PAYLOAD, &mut rng).expect(name);
            assert_eq!(rng.1, rng.0.len(), "{name}: every fixed byte was drawn");
            let with = listed.opening();
            let key = OpenKey::Parts { class, keys: &with };
            let opened = envelope.open(key, &policy).expect(name);
            (envelope, opened.to_vec())
        };
        assert_eq!(opened, PAYLOAD, "{name}");
        let bytes = envelope.to_bytes();
        let header = bytes.len() - (PAYLOAD.len() + 16);
        assert_eq!(
            bytes.len() as u64,
            vector["envelope_len"].as_u64().expect("len"),
            "{name}"
        );
        assert_eq!(
            hex::encode(&bytes[header..]),
            text(vector, "ciphertext"),
            "{name}"
        );
        assert_eq!(
            hex::encode(Sha3_256::digest(&bytes[..header])),
            text(vector, "header_sha3_256"),
            "{name}"
        );
        assert_eq!(
            hex::encode(Sha3_256::digest(&bytes)),
            text(vector, "envelope_sha3_256"),
            "{name}"
        );
    }
    // What the script worked out of the recipient's keys by itself is the leaf's.
    let made = &vectors["recipient"];
    assert_eq!(
        hex::encode(&keys.0[0].1.public_key),
        text(made, "x25519_public_key")
    );
    for (row, field) in [
        (1, "ml_kem_1024_public_key_sha3_256"),
        (2, "frodokem_1344_aes_public_key_sha3_256"),
    ] {
        let digest = hex::encode(Sha3_256::digest(&keys.0[row].1.public_key));
        assert_eq!(digest, text(made, field));
    }
}
