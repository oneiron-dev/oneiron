//! The catalogue and the capsule as a list of parts (the adaptive switch, version 2,
//! parts 3 and 7): every provider through the one interface, the sizes as doors, the
//! closed table, and the parser of the list form with each of its refusals.

use std::sync::atomic::{AtomicUsize, Ordering};

use leaf_crypto::{
    Algorithm, AlgorithmFacts, AlgorithmId, Argon2Cost, CapsuleClass, CapsuleList, CapsulePart,
    CombinerKey, Draw, Envelope, Error, Family, Group, Header, HybridSecretKey,
    KEM_X25519_MLKEM1024_V1_PARTS, MAX_PARTS, ONEV_HEADER_PREFIX_MAX, OpenKey, OpenPolicy,
    PartEncapsulation, PartKeyPair, PartKind, PartProvider, PartSecret, PartSizes, Purpose,
    SealKey, SealParams, SuiteId, WrapParams, WrapType, algorithm, catalogue, draw_from, facts_of,
    parts_of, seal,
};
use proptest::prelude::*;
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Digest, Sha3_256, Shake256};
use zeroize::Zeroizing;

/// The tests' randomness: a fixed stream, SHAKE256 over a label, so every run draws
/// the same bytes and a saved case of a property test fixes the bytes it mutates.
struct Fixed(<Shake256 as ExtendableOutput>::Reader);

fn fixed(label: &[u8]) -> Fixed {
    let mut xof = Shake256::default();
    xof.update(b"leaf-crypto/tests/capsule_parts/fixed-draw");
    xof.update(label);
    Fixed(xof.finalize_xof())
}

/// The next fixed stream of the running test. A test runs on a thread of its own, so
/// the streams it draws are the same in every run, and no two of them are equal.
fn rng() -> Fixed {
    thread_local!(static DRAWN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
    fixed(&DRAWN.with(|n| n.replace(n.get() + 1)).to_be_bytes())
}

impl rand_core::TryRng for Fixed {
    type Error = core::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = [0u8; 4];
        self.0.read(&mut bytes);
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = [0u8; 8];
        self.0.read(&mut bytes);
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        self.0.read(dst);
        Ok(())
    }
}

impl rand_core::TryCryptoRng for Fixed {}

fn kat(name: &str, field: &str) -> Vec<u8> {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("vectors/kat.json")).expect("kat.json");
    hex::decode(vectors[name][field].as_str().expect("field")).expect("hex")
}

/// A draw that hands out `bytes` in order.
fn replay(bytes: Vec<u8>) -> impl FnMut(&mut [u8]) -> leaf_crypto::Result<()> {
    let mut at = 0;
    move |buf| {
        let end = at + buf.len();
        buf.copy_from_slice(bytes.get(at..end).ok_or(Error::Rng)?);
        at = end;
        Ok(())
    }
}

fn field_length(field: &'static str, len: usize, exact: usize) -> Error {
    Error::FieldLength {
        field,
        len,
        min: exact,
        max: exact,
    }
}

// ---- piece 3: sealing to a list of parts and opening it ----

#[path = "capsule_parts/sealing.rs"]
mod sealing;

// ---- test-only parts: values a test hands in, never rows ----

/// A part whose public key is 1.36 MB of test data, the size of a Classic McEliece
/// 8192128 key. A fixture: it locks nothing.
struct MegabytePart;

const MEGABYTE_SIZES: PartSizes = PartSizes {
    public_key: 1_357_824,
    secret_key: 32,
    encapsulation: 208,
    shared_secret: 32,
};

impl MegabytePart {
    const FACTS: AlgorithmFacts = AlgorithmFacts {
        id: AlgorithmId(0x03f0),
        name: "test-megabyte-key",
        kind: PartKind::PostQuantum,
        family: Family::GoppaCode,
        sizes: MEGABYTE_SIZES,
        combiner_key: CombinerKey::Digest,
    };

    fn public_key(seed: &[u8]) -> Vec<u8> {
        let mut key = vec![0u8; MEGABYTE_SIZES.public_key];
        let mut xof = Shake256::default();
        xof.update(seed);
        xof.finalize_xof().read(&mut key);
        key
    }

    fn secret(key_digest: &[u8], encapsulation: &[u8]) -> PartSecret {
        let mut hash = Sha3_256::new();
        Digest::update(&mut hash, key_digest);
        Digest::update(&mut hash, encapsulation);
        PartSecret::from_slice(&hash.finalize())
    }
}

impl PartProvider for MegabytePart {
    fn sizes(&self) -> PartSizes {
        MEGABYTE_SIZES
    }
    fn generate_key(&self, draw: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        let mut seed = [0u8; 32];
        draw(&mut seed)?;
        Ok(PartKeyPair {
            public_key: Self::public_key(&seed),
            secret_key: PartSecret::from_slice(&seed),
        })
    }
    fn encapsulate(
        &self,
        public_key: &[u8],
        draw: &mut Draw<'_>,
    ) -> leaf_crypto::Result<PartEncapsulation> {
        let mut encapsulation = vec![0u8; MEGABYTE_SIZES.encapsulation];
        draw(&mut encapsulation)?;
        let shared_secret = Self::secret(&Sha3_256::digest(public_key), &encapsulation);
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
        let key = Self::public_key(secret_key);
        Ok(Self::secret(&Sha3_256::digest(&key), encapsulation))
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

/// A part of the kind shared-secret with the secret its maker chooses: both ends hold
/// the 32 bytes, there is no public key. A fixture for the pairing secret, which is
/// not built.
struct SharedSecretPart([u8; 32]);

const SHARED_SECRET_SIZES: PartSizes = PartSizes {
    public_key: 0,
    secret_key: 32,
    encapsulation: 32,
    shared_secret: 32,
};

impl SharedSecretPart {
    const FACTS: AlgorithmFacts = AlgorithmFacts {
        id: AlgorithmId(0x03f1),
        name: "test-shared-secret",
        kind: PartKind::SharedSecret,
        family: Family::SharedSecret,
        sizes: SHARED_SECRET_SIZES,
        combiner_key: CombinerKey::Digest,
    };
    const FIXED: [u8; 32] = [0x5a; 32];
}

impl PartProvider for SharedSecretPart {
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

/// The two test-only parts: values this test made, handed in where a function takes
/// parts.
static TEST_PARTS: [Algorithm<'static>; 2] = [
    Algorithm::new(MegabytePart::FACTS, &MegabytePart),
    Algorithm::new(
        SharedSecretPart::FACTS,
        &SharedSecretPart(SharedSecretPart::FIXED),
    ),
];

/// Every row of the catalogue, then the two test-only parts.
fn every_part() -> Vec<&'static Algorithm<'static>> {
    catalogue().iter().chain(&TEST_PARTS).collect()
}

// ---- piece 1: the catalogue ----

/// The promise: every row of the catalogue, through the one interface, meets its
/// known answers; and every part, the two fixtures included (they hold no known
/// answer and none is claimed for them), makes exactly the sizes of its facts and
/// opens what it sealed and nothing else.
#[test]
fn every_provider_round_trips_and_meets_its_known_answers() {
    for row in catalogue() {
        assert_eq!(row.self_test(), Ok(()), "{}: known answers", row.facts.name);
    }
    for part in every_part() {
        let name = part.facts.name;
        let sizes = part.facts.sizes;

        let keys = part.generate_key(&mut draw_from(&mut rng())).expect(name);
        assert_eq!(
            keys.public_key.len(),
            sizes.public_key,
            "{name}: public key"
        );
        assert_eq!(
            keys.secret_key.expose().len(),
            sizes.secret_key,
            "{name}: secret key"
        );
        let sealed = part
            .encapsulate(&keys.public_key, &mut draw_from(&mut rng()))
            .expect(name);
        assert_eq!(
            sealed.encapsulation.len(),
            sizes.encapsulation,
            "{name}: encapsulation"
        );
        assert_eq!(
            sealed.shared_secret.expose().len(),
            sizes.shared_secret,
            "{name}: secret"
        );
        let (private, secret) = (keys.secret_key.expose(), sealed.shared_secret.expose());
        let opened = part
            .decapsulate(private, &sealed.encapsulation)
            .expect(name);
        assert!(opened.expose() == secret, "{name}: round trip");

        // Another private key never gives the secret: an error or a different secret.
        let other = part.generate_key(&mut draw_from(&mut rng())).expect(name);
        let mut other = Zeroizing::new(other.secret_key.expose().to_vec());
        if other[..] == *private {
            other[1] ^= 0x10; // the fixed secret of the shared-secret fixture
        }
        if let Ok(wrong) = part.decapsulate(&other, &sealed.encapsulation) {
            assert!(wrong.expose() != secret, "{name}: wrong private key");
        }
        // A changed encapsulation never gives the secret: an error or another secret.
        let mut tampered = sealed.encapsulation.clone();
        tampered[sizes.encapsulation / 2] ^= 0x04;
        if let Ok(wrong) = part.decapsulate(private, &tampered) {
            assert!(wrong.expose() != secret, "{name}: tampered encapsulation");
        }
        // A fresh draw gives a fresh encapsulation and secret.
        let again = part
            .encapsulate(&keys.public_key, &mut draw_from(&mut rng()))
            .expect(name);
        assert_ne!(
            again.encapsulation, sealed.encapsulation,
            "{name}: fresh draw"
        );
        assert!(again.shared_secret.expose() != secret, "{name}: fresh draw");
    }
}

/// The promise: the ML-KEM-1024 provider is FIPS 203's: the ACVP key-generation and
/// encapsulation vectors hold through the one interface, byte for byte.
#[test]
fn ml_kem_1024_meets_the_acvp_vectors_through_the_interface() {
    let part = algorithm(AlgorithmId::ML_KEM_1024).expect("row");
    let mut seed = kat("mlkem1024_keygen", "d");
    seed.extend(kat("mlkem1024_keygen", "z"));
    let keys = part.generate_key(&mut replay(seed)).expect("key");
    assert_eq!(keys.public_key, kat("mlkem1024_keygen", "ek"));

    let sealed = part
        .encapsulate(
            &kat("mlkem1024_encap", "ek"),
            &mut replay(kat("mlkem1024_encap", "m")),
        )
        .expect("encapsulate");
    assert_eq!(sealed.encapsulation, kat("mlkem1024_encap", "c"));
    assert_eq!(sealed.shared_secret.expose(), kat("mlkem1024_encap", "k"));
}

/// A draw that fills `good` buffers and then fails.
fn failing_after(good: usize) -> impl FnMut(&mut [u8]) -> leaf_crypto::Result<()> {
    let mut left = good;
    move |buf| {
        if left == 0 {
            return Err(Error::Rng);
        }
        left -= 1;
        buf.fill(0x42);
        Ok(())
    }
}

/// The door: a draw that fails is an error at every step of every row, whichever of
/// the step's draws it is. No step answers with a key or a secret made from the
/// bytes a failed draw left behind.
#[test]
fn a_failed_draw_is_an_error_and_never_a_weaker_key() {
    for part in catalogue() {
        let name = part.facts.name;
        let keys = part.generate_key(&mut draw_from(&mut rng())).expect(name);
        let steps: [&dyn Fn(&mut Draw<'_>) -> Option<Error>; 2] =
            [&|draw| part.generate_key(draw).err(), &|draw| {
                part.encapsulate(&keys.public_key, draw).err()
            }];
        for step in steps {
            let mut draws = 0;
            let mut counting = |buf: &mut [u8]| {
                draws += 1;
                buf.fill(0x42);
                Ok(())
            };
            assert_eq!(step(&mut counting), None, "{name}");
            assert!(draws >= 1, "{name}: every step draws");
            for good in 0..draws {
                assert_eq!(step(&mut failing_after(good)), Some(Error::Rng), "{name}");
            }
        }
    }
}

/// The door: each provider keeps the checks of its own inputs. X25519 refuses a point
/// that gives a non-contributory result, as a recipient's key and as an encapsulation;
/// ML-KEM-1024 refuses an encapsulation key that fails the FIPS 203 check.
#[test]
fn a_provider_refuses_the_inputs_its_algorithm_refuses() {
    let x25519 = algorithm(AlgorithmId::X25519).expect("row");
    let keys = x25519
        .generate_key(&mut draw_from(&mut rng()))
        .expect("key");
    let sealed = x25519.encapsulate(&[0u8; 32], &mut draw_from(&mut rng()));
    assert_eq!(sealed.err(), Some(Error::KemKeyRejected));
    let opened = x25519.decapsulate(keys.secret_key.expose(), &[0u8; 32]);
    assert_eq!(opened.err(), Some(Error::OpenFailed));

    let ml_kem = algorithm(AlgorithmId::ML_KEM_1024).expect("row");
    let not_reduced = vec![0xffu8; ml_kem.facts.sizes.public_key];
    let sealed = ml_kem.encapsulate(&not_reduced, &mut draw_from(&mut rng()));
    assert_eq!(sealed.err(), Some(Error::KemKeyRejected));
}

/// The promise: the FrodoKEM row is the standard kind and not the ephemeral one: its
/// encapsulation ends with the 64-byte salt the provider drew after the message, which
/// the ephemeral kind does not carry (its capsule is 21,632 bytes, not 21,696).
#[test]
fn the_frodokem_row_is_the_standard_kind_and_carries_its_salt() {
    let part = algorithm(F).expect("row");
    let keys = part.generate_key(&mut draw_from(&mut rng())).expect("key");
    let drawn: Vec<u8> = (0..96u8)
        .map(|i| i.wrapping_mul(5).wrapping_add(1))
        .collect();
    let sealed = part
        .encapsulate(&keys.public_key, &mut replay(drawn.clone()))
        .expect("encapsulate");
    assert_eq!(sealed.encapsulation.len(), 21_632 + 64);
    assert_eq!(sealed.encapsulation[21_632..], drawn[32..]);
    // Another salt for the same message gives another secret: the salt is bound.
    let mut other = drawn.clone();
    other[95] ^= 1;
    let resealed = part
        .encapsulate(&keys.public_key, &mut replay(other))
        .expect("encapsulate");
    assert!(resealed.shared_secret.expose() != sealed.shared_secret.expose());
}

/// The promise: the `Debug` text of every secret a provider gives holds none of its
/// bytes: the private key, the secret of an encapsulation, the secret of a
/// decapsulation, for every row and for a part that was handed in.
#[test]
fn the_debug_text_of_every_secret_a_provider_gives_holds_none_of_its_bytes() {
    for part in every_part() {
        let name = part.facts.name;
        let keys = part.generate_key(&mut draw_from(&mut rng())).expect(name);
        let sealed = part
            .encapsulate(&keys.public_key, &mut draw_from(&mut rng()))
            .expect(name);
        let opened = part
            .decapsulate(keys.secret_key.expose(), &sealed.encapsulation)
            .expect(name);
        for secret in [&keys.secret_key, &sealed.shared_secret, &opened] {
            assert!(!secret.expose().is_empty(), "{name}");
            // The text is one fixed word. It is compared and never printed, and no
            // byte of the secret is formatted here, so a failure shows no secret.
            for text in [format!("{secret:?}"), format!("{secret:#?}")] {
                assert!(
                    text == "PartSecret(redacted)",
                    "{name}: Debug is not redacted"
                );
            }
        }
    }
}

/// The door: a row's provider is reached only through the row's checked calls. The
/// catalogue hands a row out by shared reference and a row is neither `Clone` nor
/// `Copy`, so no caller holds a row with other facts and the row's provider; the
/// field that holds the provider is private (the compiler refuses to name it).
#[test]
fn a_rows_provider_is_reached_only_through_its_checked_calls() {
    // Compiles only while `Algorithm` is not `Clone` (and so not `Copy`): with it, the
    // two impls would both apply and `some_item` could not be named.
    trait AmbiguousIfClone<Marker> {
        fn some_item() {}
    }
    impl<T: ?Sized> AmbiguousIfClone<()> for T {}
    impl<T: ?Sized + Clone> AmbiguousIfClone<u8> for T {}
    let _ = <Algorithm<'static> as AmbiguousIfClone<_>>::some_item;

    for row in catalogue() {
        let sizes = row.facts.sizes;
        assert_eq!(
            row.decapsulate(&[], &[]).err(),
            Some(field_length("part secret key", 0, sizes.secret_key))
        );
        assert_eq!(
            row.encapsulate(&[], &mut draw_from(&mut rng())).err(),
            Some(field_length("part public key", 0, sizes.public_key))
        );
    }
    // A part whose facts differ from the sizes its own provider states fails its
    // self-test: a handed-in part cannot claim other sizes than its code has.
    let claimed = Algorithm::new(
        AlgorithmFacts {
            sizes: SHARED_SECRET_SIZES,
            ..MegabytePart::FACTS
        },
        &MegabytePart,
    );
    assert_eq!(
        claimed.self_test().err(),
        Some(Error::Primitive(
            "a part's sizes differ from its provider's"
        ))
    );
}

/// A provider that counts every call: the door must refuse before it is reached.
struct Counting(AtomicUsize, PartSizes);

impl PartProvider for Counting {
    fn sizes(&self) -> PartSizes {
        self.1
    }
    fn generate_key(&self, _: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(Error::Rng)
    }
    fn encapsulate(&self, _: &[u8], _: &mut Draw<'_>) -> leaf_crypto::Result<PartEncapsulation> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(Error::Rng)
    }
    fn decapsulate(&self, _: &[u8], _: &[u8]) -> leaf_crypto::Result<PartSecret> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(Error::Rng)
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

/// The door: one byte over and one byte under each size of every part is refused by
/// the row's own check, before the provider is called and so before it allocates.
#[test]
fn one_byte_over_or_under_each_size_is_refused_before_the_provider_runs() {
    for part in every_part() {
        let sizes = part.facts.sizes;
        let counting = Counting(AtomicUsize::new(0), sizes);
        let door = Algorithm::new(part.facts, &counting);
        let key = vec![0u8; sizes.public_key + 1];
        let secret = vec![0u8; sizes.secret_key + 1];
        let capsule = vec![0u8; sizes.encapsulation + 1];
        for len in [sizes.public_key + 1, sizes.public_key.wrapping_sub(1)] {
            if len > key.len() {
                continue; // a part with no public key has nothing "one byte under"
            }
            assert_eq!(
                door.encapsulate(&key[..len], &mut draw_from(&mut rng()))
                    .err(),
                Some(field_length("part public key", len, sizes.public_key)),
            );
        }
        for len in [sizes.secret_key + 1, sizes.secret_key - 1] {
            assert_eq!(
                door.decapsulate(&secret[..len], &capsule[..sizes.encapsulation])
                    .err(),
                Some(field_length("part secret key", len, sizes.secret_key)),
            );
        }
        for len in [sizes.encapsulation + 1, sizes.encapsulation - 1] {
            let refusal = Some(field_length("part encapsulation", len, sizes.encapsulation));
            assert_eq!(
                door.decapsulate(&secret[..sizes.secret_key], &capsule[..len])
                    .err(),
                refusal
            );
            assert_eq!(door.facts.check_encapsulation(len).err(), refusal);
        }
        assert_eq!(counting.0.load(Ordering::SeqCst), 0, "{}", part.facts.name);
        // The exact sizes do reach the provider.
        let _ = door.decapsulate(&secret[..sizes.secret_key], &capsule[..sizes.encapsulation]);
        assert_eq!(counting.0.load(Ordering::SeqCst), 1);
    }
}

/// A provider whose every output is one byte short of the sizes it states.
struct Short(PartSizes);

impl PartProvider for Short {
    fn sizes(&self) -> PartSizes {
        self.0
    }
    fn generate_key(&self, _: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        Ok(PartKeyPair {
            public_key: vec![0; self.0.public_key],
            secret_key: PartSecret::from_slice(&vec![0; self.0.secret_key - 1]),
        })
    }
    fn encapsulate(&self, _: &[u8], _: &mut Draw<'_>) -> leaf_crypto::Result<PartEncapsulation> {
        Ok(PartEncapsulation {
            encapsulation: vec![0; self.0.encapsulation - 1],
            shared_secret: PartSecret::from_slice(&vec![0; self.0.shared_secret]),
        })
    }
    fn decapsulate(&self, _: &[u8], _: &[u8]) -> leaf_crypto::Result<PartSecret> {
        Ok(PartSecret::from_slice(&vec![0; self.0.shared_secret - 1]))
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

/// The door: what a handed-in part's provider makes at another size than its row
/// states never leaves the row's door, so no capsule and no combiner input carries it.
#[test]
fn a_provider_that_makes_a_wrong_size_is_refused_at_the_door() {
    let sizes = MEGABYTE_SIZES;
    let short = Short(sizes);
    let door = Algorithm::new(MegabytePart::FACTS, &short);
    let refusal = Some(Error::Primitive("a part's provider made a wrong size"));
    assert_eq!(door.generate_key(&mut draw_from(&mut rng())).err(), refusal);
    let key = vec![0u8; sizes.public_key];
    assert_eq!(
        door.encapsulate(&key, &mut draw_from(&mut rng())).err(),
        refusal
    );
    let opened = door.decapsulate(&[0; 32], &[0; 208]);
    assert_eq!(opened.err(), refusal);
}

/// The door: the engine's catalogue is the closed table. Its rows are these four and
/// no read of it finds a part that a test made, whatever id that part claims.
#[test]
fn the_catalogue_is_closed_and_a_test_part_is_never_a_row() {
    let ids: Vec<u16> = catalogue().iter().map(|row| row.facts.id.0).collect();
    assert_eq!(ids, [0x0301, 0x0302, 0x0303, 0x0304]);
    let names: Vec<&str> = catalogue().iter().map(|row| row.facts.name).collect();
    assert_eq!(
        names,
        ["x25519", "ml-kem-1024", "frodokem-1344-aes", "hqc-5"]
    );
    for row in catalogue() {
        assert_eq!(facts_of(row.facts.id), Ok(&row.facts));
        assert_eq!(row.facts.combiner_key, CombinerKey::Whole);
    }
    for part in &TEST_PARTS {
        assert_eq!(
            facts_of(part.facts.id).err(),
            Some(Error::UnknownAlgorithm(part.facts.id.0))
        );
        assert!(algorithm(part.facts.id).is_err());
    }
    // A value that claims a row's id is still not the row.
    let claimed = Algorithm::new(
        AlgorithmFacts {
            id: AlgorithmId::X25519,
            ..MegabytePart::FACTS
        },
        &MegabytePart,
    );
    assert_eq!(facts_of(claimed.facts.id).expect("row").name, "x25519");

    // The sizes are the design's table (part 7), in bytes: the recipient's key, what
    // goes into each capsule, the secret. They never change for an id.
    let sizes = catalogue().iter().map(|row| {
        let sizes = row.facts.sizes;
        (sizes.public_key, sizes.encapsulation, sizes.shared_secret)
    });
    assert_eq!(
        sizes.collect::<Vec<_>>(),
        [
            (32, 32, 32),
            (1_568, 1_568, 32),
            (21_520, 21_696, 32),
            (7_237, 14_421, 32)
        ]
    );

    // The stored names never move.
    let kinds = [
        PartKind::Classical,
        PartKind::PostQuantum,
        PartKind::SharedSecret,
    ];
    assert_eq!(
        kinds.map(PartKind::name),
        ["classical", "post-quantum", "shared-secret"]
    );
    let groups = [
        Group::Curves,
        Group::Lattices,
        Group::Codes,
        Group::SharedSecrets,
    ];
    assert_eq!(
        groups.map(Group::name),
        ["curves", "lattices", "codes", "shared-secrets"]
    );
    let families = catalogue().iter().map(|row| row.facts.family.name());
    assert_eq!(
        families.collect::<Vec<_>>(),
        [
            "elliptic-curve",
            "module-lattice",
            "plain-lattice",
            "quasi-cyclic-code"
        ]
    );
    assert_eq!(
        CapsuleClass::ALL.map(CapsuleClass::name),
        ["kept-for-years", "between-your-machines", "to-someone-else"]
    );

    // Two lattice families are one group; the default list is today's two parts.
    let group = |id| facts_of(id).expect("row").group();
    assert_eq!(group(AlgorithmId::ML_KEM_1024), Group::Lattices);
    assert_eq!(group(AlgorithmId::FRODO_KEM_1344_AES), Group::Lattices);
    assert_ne!(
        facts_of(AlgorithmId::ML_KEM_1024).expect("row").family,
        facts_of(AlgorithmId::FRODO_KEM_1344_AES)
            .expect("row")
            .family
    );
    assert_eq!(group(AlgorithmId::HQC_5), Group::Codes);
    assert_eq!(group(AlgorithmId::X25519), Group::Curves);
    assert_eq!(
        parts_of(SuiteId::KEM_X25519_MLKEM1024_V1),
        Ok(&KEM_X25519_MLKEM1024_V1_PARTS[..])
    );
    assert_eq!(KEM_X25519_MLKEM1024_V1_PARTS, [X, M]);
    assert_eq!(
        parts_of(SuiteId::KEM_PART_LIST_V1).err(),
        Some(Error::UnknownSuite(0x0110))
    );
}

// ---- piece 2: the capsule as a list of parts ----

const X: AlgorithmId = AlgorithmId::X25519;
const M: AlgorithmId = AlgorithmId::ML_KEM_1024;
const F: AlgorithmId = AlgorithmId::FRODO_KEM_1344_AES;
const H: AlgorithmId = AlgorithmId::HQC_5;
const KEY_ID: &[u8] = b"recipient-key-1";
const RECIPIENT: &[u8] = b"escrow-e";
const VAULT: &[u8] = b"vault-1";

/// One part as the test writes it: the length field is its own, so a test can lie.
#[derive(Clone)]
struct RawPart {
    id: u16,
    key_record: [u8; 16],
    length: u32,
    encapsulation: Vec<u8>,
}

/// A part with a real encapsulation made by its provider.
fn real_part(part: &Algorithm<'_>) -> RawPart {
    let mut rng = fixed(&part.facts.id.0.to_be_bytes());
    let keys = part.generate_key(&mut draw_from(&mut rng)).expect("key");
    let sealed = part
        .encapsulate(&keys.public_key, &mut draw_from(&mut rng))
        .expect("encapsulate");
    RawPart {
        id: part.facts.id.0,
        key_record: Sha3_256::digest(&keys.public_key)[..16]
            .try_into()
            .expect("16"),
        length: sealed.encapsulation.len() as u32,
        encapsulation: sealed.encapsulation,
    }
}

fn real_parts(ids: &[AlgorithmId]) -> Vec<RawPart> {
    let all = every_part();
    ids.iter()
        .map(|id| real_part(all.iter().find(|part| part.facts.id == *id).expect("part")))
        .collect()
}

/// The bytes all these parts take as they are written: the list's extent.
fn extent_of(parts: &[RawPart]) -> u32 {
    let part = |part: &RawPart| 2 + 16 + 4 + part.encapsulation.len();
    parts.iter().map(part).sum::<usize>() as u32
}

/// [`list_envelope_with_extent`] with the extent the parts really take.
fn list_envelope(
    ids: [&[u8]; 3],
    class: u8,
    count: u8,
    parts: &[RawPart],
    payload: usize,
) -> Vec<u8> {
    list_envelope_with_extent(ids, class, count, extent_of(parts), parts, payload)
}

/// The canonical bytes of an envelope whose capsule is in the list form, written by
/// this test from the design's table and not by the leaf's encoder: `ids` are the
/// three one-byte-length ids, `count` is the count byte and `extent` the extent as
/// written.
fn list_envelope_with_extent(
    ids: [&[u8]; 3],
    class: u8,
    count: u8,
    extent: u32,
    parts: &[RawPart],
    payload: usize,
) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"ONEV");
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&SuiteId::XCHACHA20POLY1305_V1.0.to_be_bytes());
    b.push(WrapType::HybridCapsule as u8);
    b.extend_from_slice(&(Purpose::EscrowRecipient as u16).to_be_bytes());
    b.extend_from_slice(&2u64.to_be_bytes()); // the object epoch
    for id in ids {
        b.push(id.len() as u8);
        b.extend_from_slice(id);
    }
    b.push(1); // hkdf-sha256-v1
    b.extend_from_slice(&[0xa5; 32]);
    b.extend_from_slice(&0x0110u16.to_be_bytes());
    b.push(class);
    b.push(count);
    b.extend_from_slice(&extent.to_be_bytes());
    for part in parts {
        b.extend_from_slice(&part.id.to_be_bytes());
        b.extend_from_slice(&part.key_record);
        b.extend_from_slice(&part.length.to_be_bytes());
        b.extend_from_slice(&part.encapsulation);
    }
    b.extend_from_slice(&[0x11; 24]);
    b.extend_from_slice(&((payload + 16) as u32).to_be_bytes());
    b.extend(std::iter::repeat_n(0x77, payload + 16));
    b
}

fn list_bytes(class: CapsuleClass, parts: &[RawPart]) -> Vec<u8> {
    list_envelope(
        [KEY_ID, RECIPIENT, VAULT],
        class as u8,
        parts.len() as u8,
        parts,
        32,
    )
}

fn parse(bytes: &[u8]) -> leaf_crypto::Result<Envelope> {
    Envelope::parse_for_inspection(bytes, &TEST_PARTS)
}

fn expected_list(class: CapsuleClass, parts: &[RawPart]) -> WrapParams {
    WrapParams::Parts(CapsuleList {
        class,
        parts: parts
            .iter()
            .map(|part| CapsulePart {
                algorithm: AlgorithmId(part.id),
                key_record: part.key_record,
                encapsulation: part.encapsulation.clone(),
            })
            .collect(),
    })
}

/// The promise: a list of one to four rows, of every class, parses to exactly what
/// was written and has one encoding; the header alone parses to the same record.
#[test]
fn a_list_of_parts_parses_to_what_was_written_and_has_one_encoding() {
    let lists: [&[AlgorithmId]; 6] = [&[X], &[X, M], &[X, M, F], &[X, M, H], &[X, M, F, H], &[F]];
    for (ids, class) in lists.into_iter().zip(CapsuleClass::ALL.into_iter().cycle()) {
        let parts = real_parts(ids);
        let bytes = list_bytes(class, &parts);
        let envelope = Envelope::parse(&bytes).expect("parse");
        assert_eq!(envelope.to_bytes(), bytes);
        let header = envelope.header();
        assert_eq!(header.wrap_params, expected_list(class, &parts));
        assert_eq!(
            header.wrap_params.exchange(),
            Some(SuiteId::KEM_PART_LIST_V1)
        );
        assert_eq!(header.epoch, 2);
        let read: Vec<AlgorithmId> = header
            .wrap_params
            .encapsulations()
            .iter()
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(read, ids);
        let WrapParams::Parts(list) = &header.wrap_params else {
            panic!("a list");
        };
        assert_eq!(list.check(&[]), Ok(()));
        assert_eq!(list.require_class(class), Ok(()));

        let (prefix, taken) = Header::parse_prefix(&bytes).expect("prefix");
        assert_eq!(&prefix, header);
        assert_eq!(taken, bytes.len() - 48);
    }
}

/// The door: a part that is no row parses only for the reader that hands it in; the
/// engine's two parsers refuse its id as unknown.
#[test]
fn a_test_part_parses_only_when_it_is_handed_in() {
    for ids in [
        [X, M, MegabytePart::FACTS.id],
        [X, M, SharedSecretPart::FACTS.id],
    ] {
        let parts = real_parts(&ids);
        let bytes = list_bytes(CapsuleClass::BetweenYourMachines, &parts);
        let envelope = parse(&bytes).expect("handed in");
        assert_eq!(envelope.to_bytes(), bytes);
        assert_eq!(
            envelope.header().wrap_params,
            expected_list(CapsuleClass::BetweenYourMachines, &parts)
        );
        let unknown = Error::UnknownAlgorithm(ids[2].0);
        assert_eq!(Envelope::parse(&bytes).err(), Some(unknown.clone()));
        assert_eq!(Header::parse_prefix(&bytes).err(), Some(unknown.clone()));
        let WrapParams::Parts(list) = &envelope.header().wrap_params else {
            panic!("a list");
        };
        assert_eq!(list.check(&[]).err(), Some(unknown));
        assert_eq!(list.check(&TEST_PARTS), Ok(()));
    }
    // A handed-in part that claims a row's id does not replace the row's length.
    let claimed = Algorithm::new(
        AlgorithmFacts {
            id: X,
            ..MegabytePart::FACTS
        },
        &MegabytePart,
    );
    let bytes = list_bytes(CapsuleClass::KeptForYears, &real_parts(&[X]));
    assert!(Envelope::parse_for_inspection(&bytes, &[claimed]).is_ok());
}

fn refusal(class: u8, count: u8, parts: &[RawPart]) -> Option<Error> {
    let bytes = list_envelope([KEY_ID, RECIPIENT, VAULT], class, count, parts, 32);
    parse(&bytes).err()
}

/// The door: an algorithm id that is no row and was not handed in is refused.
#[test]
fn a_list_with_an_unknown_algorithm_is_refused() {
    let mut parts = real_parts(&[X, M]);
    parts[1].id = 0x03ee;
    assert_eq!(refusal(1, 2, &parts), Some(Error::UnknownAlgorithm(0x03ee)));
    // An exchange id is not an algorithm id.
    parts[1].id = 0x0101;
    assert_eq!(refusal(1, 2, &parts), Some(Error::UnknownAlgorithm(0x0101)));
}

/// The door: an algorithm named twice is refused.
#[test]
fn a_list_with_a_repeated_algorithm_is_refused() {
    let one = real_parts(&[X, M]);
    let parts = [one[0].clone(), one[1].clone(), one[1].clone()];
    assert_eq!(refusal(1, 3, &parts), Some(Error::PartRepeated(M.0)));
    let parts = [one[0].clone(), one[0].clone()];
    assert_eq!(refusal(1, 2, &parts), Some(Error::PartRepeated(X.0)));
}

/// The door: parts out of the rising order of id are refused, never sorted.
#[test]
fn a_list_out_of_order_is_refused() {
    let mut parts = real_parts(&[X, M, H]);
    parts.swap(0, 1);
    assert_eq!(refusal(1, 3, &parts), Some(Error::PartsOutOfOrder));
    parts.swap(0, 1);
    parts.swap(1, 2);
    assert_eq!(refusal(1, 3, &parts), Some(Error::PartsOutOfOrder));
}

/// A part of the row's length whose every byte is `byte`: the parser reads lengths,
/// never an encapsulation's content, so a test can know every byte it wrote.
fn filled_part(id: AlgorithmId, byte: u8) -> RawPart {
    let len = facts_of(id).expect("row").sizes.encapsulation;
    RawPart {
        id: id.0,
        key_record: [byte; 16],
        length: len as u32,
        encapsulation: vec![byte; len],
    }
}

/// The door: a count of nothing and a count over the most a list may have are refused
/// by name, and so is a count that differs from the parts present: the list states
/// its own extent (the bytes all its parts take) and the counted parts must use it
/// up exactly. The count therefore never says where the list ends: a part left over
/// is never read as the nonce and the ciphertext, and the nonce is never read as a
/// part.
#[test]
fn a_list_with_a_wrong_count_is_refused() {
    let parts = [X, M, F].map(|id| filled_part(id, 0xee));
    let count = |count| {
        Some(Error::PartCount {
            count,
            max: MAX_PARTS,
        })
    };
    assert_eq!(MAX_PARTS, 8);
    assert_eq!(refusal(1, 0, &[]), count(0));
    assert_eq!(refusal(1, 0, &parts), count(0));
    assert_eq!(refusal(1, 9, &parts), count(9));
    assert_eq!(refusal(1, 255, &parts), count(255));
    assert_eq!(refusal(1, 3, &parts), None);

    // A count over or under the parts present, each with the extent of the parts
    // present: four over three, two over three, one over three, one over two.
    let extent = Some(Error::PartListExtent);
    assert_eq!(refusal(1, 4, &parts), extent);
    assert_eq!(refusal(1, 2, &parts), extent);
    assert_eq!(refusal(1, 1, &parts), extent);
    assert_eq!(refusal(1, 1, &parts[..2]), extent);
    // The capsule the count alone could not refuse: two parts, of which the second
    // is shaped as a nonce, the length of a ciphertext and that ciphertext, so that
    // under a count of one everything after the first part reads as a well-formed
    // end of an envelope. The extent says two parts, and the list is refused.
    let mut shaped = parts[..2].to_vec();
    let tail = shaped[1].encapsulation.len() - 24 - 4 + 24 + 4 + 32 + 16; // what follows the nonce and the length
    shaped[1].encapsulation[..24].fill(0x11);
    shaped[1].encapsulation[24..28].copy_from_slice(&(tail as u32).to_be_bytes());
    assert_eq!(refusal(1, 2, &shaped), None);
    assert_eq!(refusal(1, 1, &shaped), extent);

    // An extent that is not the bytes of the counted parts, with the right count.
    let ids = [KEY_ID, RECIPIENT, VAULT];
    let honest = extent_of(&parts);
    for wrong in [honest + 1, honest - 1, honest - 22, 21, 0, u32::MAX] {
        let bytes = list_envelope_with_extent(ids, 1, 3, wrong, &parts, 32);
        assert_eq!(parse(&bytes).err(), extent, "extent {wrong}");
    }
}

/// The door: a length that is not the catalogue's for the part's id is refused, one
/// byte over, one byte under and at the largest value the field holds, before a byte
/// of the encapsulation is read: the refusal is the length's, not "truncated".
#[test]
fn a_list_with_a_wrong_length_is_refused_before_anything_is_read() {
    for part in every_part() {
        let exact = part.facts.sizes.encapsulation;
        for wrong in [exact + 1, exact - 1, 0, u32::MAX as usize] {
            let raw = RawPart {
                id: part.facts.id.0,
                key_record: [9; 16],
                length: wrong as u32,
                encapsulation: Vec::new(), // nothing follows the length
            };
            assert_eq!(
                refusal(2, 1, &[raw]),
                Some(field_length("part encapsulation", wrong, exact)),
                "{}",
                part.facts.name
            );
        }
    }
    // A length that is the row's over a body one byte short ends inside the field.
    let mut parts = real_parts(&[X]);
    parts[0].encapsulation.pop();
    let bytes = list_envelope([KEY_ID, RECIPIENT, VAULT], 1, 1, &parts, 0);
    assert!(parse(&bytes[..bytes.len() - 44]).is_err());
}

/// The door: a class byte that is no class is refused at parsing, and a class that is
/// not the one the caller worked out is refused by the check the reader runs before
/// any key is touched.
#[test]
fn a_class_that_is_unknown_or_not_the_callers_is_refused() {
    let parts = real_parts(&[X, M]);
    for byte in [0u8, 4, 0xff] {
        assert_eq!(refusal(byte, 2, &parts), Some(Error::UnknownClass(byte)));
        assert_eq!(
            CapsuleClass::from_wire(byte).err(),
            Some(Error::UnknownClass(byte))
        );
    }
    for stamped in CapsuleClass::ALL {
        assert_eq!(CapsuleClass::from_wire(stamped as u8), Ok(stamped));
        let envelope = parse(&list_bytes(stamped, &parts)).expect("parse");
        let WrapParams::Parts(list) = &envelope.header().wrap_params else {
            panic!("a list");
        };
        for expected in CapsuleClass::ALL {
            let bytes = list_bytes(stamped, &parts);
            let verdict = list.require_class(expected);
            let parsed = Envelope::parse_as_class(&bytes, expected, &TEST_PARTS);
            if expected == stamped {
                assert_eq!(verdict, Ok(()));
                // The same bytes and header; only the one read with its class opens.
                let parsed = parsed.expect("parse");
                assert_eq!(parsed.header(), envelope.header());
                assert_eq!(parsed.to_bytes(), envelope.to_bytes());
                continue;
            }
            // For example a capsule to an escrow stamped "between your machines".
            let mismatch = Error::ClassMismatch {
                expected,
                found: stamped,
            };
            assert_eq!(verdict, Err(mismatch.clone()));
            assert_eq!(parsed.err(), Some(mismatch.clone()));
            // The reader that hands its class in is refused at the class byte, before
            // anything after it is read: the answer is the class's even when the
            // bytes end right after that byte, or the first part is no algorithm.
            let class_at = bytes.len() - (2 + 4 + extent_of(&parts) as usize + 24 + 4 + 48);
            assert_eq!(bytes[class_at], stamped as u8);
            let cut = Envelope::parse_as_class(&bytes[..=class_at], expected, &[]);
            assert_eq!(cut.err(), Some(mismatch.clone()));
            let mut unknown = bytes.clone();
            unknown[class_at + 6..class_at + 8].copy_from_slice(&[0x7f, 0x7f]);
            let refused = Envelope::parse_as_class(&unknown, expected, &[]);
            assert_eq!(refused.err(), Some(mismatch));
            assert_eq!(parse(&unknown).err(), Some(Error::UnknownAlgorithm(0x7f7f)));
        }
    }
    // A capsule of `0x0101` carries no class: it parses for a reader of any class.
    let key = hybrid();
    let pair = SealKey::Hybrid {
        recipient: key.public_key(),
        kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
    };
    let pair = seal(&seal_params(), pair, b"payload", &mut rng()).expect("seal");
    for class in CapsuleClass::ALL {
        let parsed = Envelope::parse_as_class(&pair.to_bytes(), class, &[]);
        assert_eq!(parsed.as_ref(), Ok(&pair));
    }
}

fn hybrid() -> HybridSecretKey {
    HybridSecretKey::from_seeds(&[3; 64], &[4; 32])
}

fn seal_params() -> SealParams<'static> {
    SealParams {
        suite: SuiteId::XCHACHA20POLY1305_V1,
        purpose: Purpose::EscrowRecipient,
        epoch: 2,
        key_id: KEY_ID,
        recipient: RECIPIENT,
        vault_id: VAULT,
    }
}

/// The promise: a capsule of `0x0101` is read as its two parts, X25519 then
/// ML-KEM-1024, each of its row's length, and stays the pair it was: it has no class
/// and its bytes under the list's id are refused.
#[test]
fn a_capsule_of_0x0101_reads_as_its_two_parts() {
    let key = hybrid();
    let pair = SealKey::Hybrid {
        recipient: key.public_key(),
        kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
    };
    let envelope = seal(&seal_params(), pair, b"payload", &mut rng()).expect("seal");
    let params = &envelope.header().wrap_params;
    assert_eq!(params.exchange(), Some(SuiteId::KEM_X25519_MLKEM1024_V1));
    assert!(matches!(params, WrapParams::Hybrid { .. }));
    let read = params.encapsulations();
    let ids: Vec<AlgorithmId> = read.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        parts_of(SuiteId::KEM_X25519_MLKEM1024_V1).expect("0x0101")
    );
    for (id, encapsulation) in read {
        assert_eq!(
            facts_of(id)
                .expect("row")
                .check_encapsulation(encapsulation.len()),
            Ok(())
        );
    }
    // The same bytes relabelled as a list are not a list.
    let mut bytes = envelope.to_bytes();
    // The exchange field stands after the fixed fields (19 bytes), the three ids
    // with their length bytes, the KDF byte and its 32-byte salt.
    let header = envelope.header();
    let ids = header.key_id.len() + header.recipient.len() + header.vault_id.len();
    let at = 19 + 3 + ids + 1 + 32;
    assert_eq!(bytes[at..at + 2], [0x01, 0x01]);
    assert_eq!(
        Header::parse_prefix(&bytes).expect("pair").0.wrap_params,
        *params
    );
    bytes[at + 1] = 0x10;
    assert!(Envelope::parse(&bytes).is_err());
}

/// The promise: a recipient's key of today is already a key of each of its two
/// parts. The bundle of `0x0101` is the ML-KEM-1024 public key followed by the
/// X25519 one, each as its provider makes it from the same private half, and each
/// private half opens what its provider sealed to that public half.
#[test]
fn todays_recipient_key_splits_into_the_keys_of_its_two_parts() {
    let (mlkem_seed, x25519_secret) = ([3u8; 64], [4u8; 32]);
    let bundle = HybridSecretKey::from_seeds(&mlkem_seed, &x25519_secret)
        .public_key()
        .to_bytes();
    let halves = [(M, &mlkem_seed[..]), (X, &x25519_secret[..])];
    let mut rest = &bundle[..];
    for (id, private) in halves {
        let part = algorithm(id).expect("row");
        let keys = part
            .generate_key(&mut replay(private.to_vec()))
            .expect("key");
        let (public, tail) = rest.split_at(part.facts.sizes.public_key);
        rest = tail;
        assert_eq!(keys.public_key, public, "{}", part.facts.name);
        assert_eq!(keys.secret_key.expose(), private);
        let sealed = part
            .encapsulate(public, &mut draw_from(&mut rng()))
            .expect("seal");
        let opened = part
            .decapsulate(private, &sealed.encapsulation)
            .expect("open");
        assert!(opened.expose() == sealed.shared_secret.expose());
    }
    assert!(rest.is_empty());
}

/// The promise: the header's upper bound is the catalogue's: a header with the
/// longest ids and every row once takes exactly that many bytes, and parses.
#[test]
fn the_headers_upper_bound_is_worked_out_from_the_catalogue() {
    let parts = real_parts(&[X, M, F, H]);
    assert_eq!(parts.len(), catalogue().len());
    let id = [0x61u8; 64];
    let bytes = list_envelope([&id, &id, &id], 1, 4, &parts, 0);
    let (header, taken) = Header::parse_prefix(&bytes).expect("the longest header");
    assert_eq!(taken, ONEV_HEADER_PREFIX_MAX);
    assert_eq!(taken, bytes.len() - 16);
    assert_eq!(
        header.wrap_params,
        expected_list(CapsuleClass::KeptForYears, &parts)
    );
    let capsules: usize = catalogue()
        .iter()
        .map(|row| 22 + row.facts.sizes.encapsulation)
        .sum();
    assert_eq!(
        ONEV_HEADER_PREFIX_MAX,
        19 + 3 * 65 + 33 + (2 + 1 + 1 + 4) + capsules + 24 + 4
    );
    // One byte short of a header is "read more", never a panic or a guess.
    assert!(matches!(
        Header::parse_prefix(&bytes[..ONEV_HEADER_PREFIX_MAX - 1]),
        Err(Error::Truncated { .. })
    ));
}

// ---- the parser under mutation, with seeds of 24 KB and more ----

/// The seeds: lists with FrodoKEM (23.5 KB of capsule), with FrodoKEM and HQC-5
/// (37.8 KB), with HQC-5, and with each test-only part; a list shorter than 24 KB
/// carries a payload that brings its envelope over it.
fn list_corpus() -> &'static [Vec<u8>] {
    static CORPUS: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    CORPUS.get_or_init(|| {
        let ids = [KEY_ID, RECIPIENT, VAULT];
        let seed = |list: &[AlgorithmId], payload| {
            let parts = real_parts(list);
            list_envelope(ids, 1, parts.len() as u8, &parts, payload)
        };
        vec![
            seed(&[X, M, F], 2048),
            seed(&[X, M, F, H], 32),
            seed(&[F, H], 32),
            seed(&[X, M, H], 9 * 1024),
            seed(&[X, M, MegabytePart::FACTS.id], 24 * 1024),
            seed(&[X, SharedSecretPart::FACTS.id], 24 * 1024),
        ]
    })
}

/// Where the length field of each part stands in a seed, with the length its row
/// states: the row is looked up by this test (the catalogue, then the test's own
/// parts), so the pair is independent of what the parser accepts.
fn length_fields(seed: &[u8]) -> Vec<(usize, usize)> {
    // The fixed fields, the three ids behind their length bytes, the KDF byte and
    // its salt; then the exchange id, the class, the count and the extent.
    let mut at = 19;
    for _ in 0..3 {
        at += 1 + usize::from(seed[at]);
    }
    at += 1 + 32;
    assert_eq!(seed[at..at + 2], [0x01, 0x10]);
    let count = usize::from(seed[at + 3]);
    at += 8;
    let mut fields = Vec::new();
    for _ in 0..count {
        let id = AlgorithmId(u16::from_be_bytes([seed[at], seed[at + 1]]));
        let own = || TEST_PARTS.iter().find(|part| part.facts.id == id);
        let facts = facts_of(id).map_or_else(|_| own().expect("a part").facts, |facts| *facts);
        fields.push((at + 18, facts.sizes.encapsulation));
        at += 22 + facts.sizes.encapsulation;
    }
    fields
}

/// The promise the seeds keep: the property tests below run over inputs of 24 KB and
/// more, and every seed is a valid envelope before it is mutated.
#[test]
fn the_seeds_of_the_parser_properties_are_24_kb_and_more() {
    let corpus = list_corpus();
    assert_eq!(corpus.len(), 6, "the properties draw from six seeds");
    for seed in corpus {
        assert!(seed.len() >= 24 * 1024, "{}", seed.len());
        assert_eq!(parse(seed).expect("seed").to_bytes(), *seed);
    }
}

#[derive(Clone, Debug)]
enum Mutation {
    Flip { at: usize, bit: u8 },
    Set { at: usize, value: u8 },
    Truncate { at: usize },
    Insert { at: usize, value: u8 },
    Remove { at: usize },
}

/// Half of the mutations land in the first 512 bytes, where the framing is.
fn position() -> impl Strategy<Value = usize> {
    prop_oneof![0usize..512, any::<usize>()]
}

fn mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        (position(), 0u8..8).prop_map(|(at, bit)| Mutation::Flip { at, bit }),
        (position(), any::<u8>()).prop_map(|(at, value)| Mutation::Set { at, value }),
        position().prop_map(|at| Mutation::Truncate { at }),
        (position(), any::<u8>()).prop_map(|(at, value)| Mutation::Insert { at, value }),
        position().prop_map(|at| Mutation::Remove { at }),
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

    /// The promise: no mutation of a list makes the parser panic, and whatever still
    /// parses re-encodes to exactly its input, for the engine's parser and for the
    /// one that is handed the test-only parts.
    #[test]
    fn mutated_lists_never_panic_and_stay_canonical(
        which in 0usize..6,
        mutations in proptest::collection::vec(mutation(), 1..4),
    ) {
        let bytes = apply(&list_corpus()[which], &mutations);
        if let Ok(envelope) = parse(&bytes) {
            prop_assert_eq!(envelope.to_bytes(), bytes.clone());
        }
        if let Ok(envelope) = Envelope::parse(&bytes) {
            prop_assert_eq!(envelope.to_bytes(), bytes.clone());
        }
        if let Ok((header, taken)) = Header::parse_prefix(&bytes) {
            prop_assert!(taken <= ONEV_HEADER_PREFIX_MAX);
            prop_assert!(header.wrap_params.encapsulations().len() <= MAX_PARTS);
        }
    }

    /// The promise: random bytes after the start of a real list, 24 KB and more of
    /// them, never make the parser panic, and what it accepts re-encodes to its
    /// input. The bound of a part's row has its own property, below.
    #[test]
    fn random_bytes_after_a_lists_start_never_panic(
        which in 0usize..6,
        keep in 0usize..256,
        tail in proptest::collection::vec(any::<u8>(), 24 * 1024..40 * 1024),
    ) {
        let seed = &list_corpus()[which];
        let mut bytes = seed[..keep.min(seed.len())].to_vec();
        bytes.extend_from_slice(&tail);
        if let Ok(envelope) = parse(&bytes) {
            prop_assert_eq!(envelope.to_bytes(), bytes);
        }
    }

    /// The promise: a part's length that is not its row's is refused by name,
    /// wherever the part stands in its list and whatever bytes follow it. The row's
    /// length is read from the catalogue by this test, not taken from the parser.
    #[test]
    fn a_parts_length_that_is_not_its_rows_is_refused_whatever_follows(
        which in 0usize..6,
        part in any::<proptest::sample::Index>(),
        len in prop_oneof![any::<u32>(), 0u32..40_000],
        tail in proptest::collection::vec(any::<u8>(), 0..4096),
    ) {
        let seed = &list_corpus()[which];
        let fields = length_fields(seed);
        let (at, row) = fields[part.index(fields.len())];
        prop_assume!(len as usize != row);
        let mut bytes = seed[..at].to_vec();
        bytes.extend_from_slice(&len.to_be_bytes());
        bytes.extend_from_slice(&tail);
        let refusal = field_length("part encapsulation", len as usize, row);
        prop_assert_eq!(parse(&bytes).err(), Some(refusal));
    }
}
