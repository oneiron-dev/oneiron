//! The catalogue and the capsule as a list of parts (the adaptive switch, version 2,
//! parts 3 and 7): every provider through the one interface, the sizes as doors, the
//! closed table, and the parser of the list form with each of its refusals.

use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "../tests/shared/replay.rs"]
mod shared;
use shared::replay;

use leaf_crypto::{
    Algorithm, AlgorithmFacts, AlgorithmId, Argon2Cost, CapsuleClass, CapsuleList, CapsulePart,
    CombinerKey, Draw, Envelope, Error, Family, Header, HybridSecretKey, ONEV_HEADER_PREFIX_MAX,
    OpenKey, OpenPolicy, PartEncapsulation, PartKeyPair, PartKind, PartProvider, PartSecret,
    PartSizes, Purpose, SealKey, SealParams, SuiteId, WrapParams, WrapType, algorithm, catalogue,
    draw_from, facts_of, seal,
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
        serde_json::from_str(include_str!("../tests/vectors/kat.json")).expect("kat.json");
    hex::decode(vectors[name][field].as_str().expect("field")).expect("hex")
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

#[path = "capsule_parts_tests/sealing.rs"]
mod sealing;

// ---- the two key-free readers a caller above the leaf asks before a key ----

#[path = "capsule_parts_tests/header_ref.rs"]
mod header_ref;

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
    Algorithm::stand_in(MegabytePart::FACTS, &MegabytePart),
    Algorithm::stand_in(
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
        let door = Algorithm::stand_in(part.facts, &counting);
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
    let door = Algorithm::stand_in(MegabytePart::FACTS, &short);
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

fn refusal(class: u8, count: u8, parts: &[RawPart]) -> Option<Error> {
    let bytes = list_envelope([KEY_ID, RECIPIENT, VAULT], class, count, parts, 32);
    parse(&bytes).err()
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
            max: usize::from(u8::MAX),
        })
    };
    let extent = Some(Error::PartListExtent);
    assert_eq!(refusal(1, 0, &[]), count(0));
    assert_eq!(refusal(1, 0, &parts), count(0));
    // Counts above the parts present do not allocate by count and are refused on extent mismatch.
    assert_eq!(refusal(1, 9, &parts), extent);
    assert_eq!(refusal(1, 255, &parts), extent);
    assert_eq!(refusal(1, 3, &parts), None);

    // A count over or under the parts present, each with the extent of the parts
    // present: four over three, two over three, one over three, one over two.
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
            prop_assert!(header.wrap_params.encapsulations().len() <= usize::from(u8::MAX));
        }
    }
}

/// Without an artificial MAX_PARTS=8 cap, a capsule list with more than 8 parts parses and
/// re-encodes canonically when all part algorithms are known.
#[test]
fn a_list_with_nine_parts_parses_and_stays_canonical() {
    struct NineProvider;
    impl PartProvider for NineProvider {
        fn sizes(&self) -> PartSizes {
            PartSizes {
                public_key: 32,
                secret_key: 32,
                encapsulation: 32,
                shared_secret: 32,
            }
        }
        fn generate_key(&self, _: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
            Ok(PartKeyPair {
                public_key: vec![0; 32],
                secret_key: PartSecret::from_slice(&[0; 32]),
            })
        }
        fn encapsulate(
            &self,
            _: &[u8],
            _: &mut Draw<'_>,
        ) -> leaf_crypto::Result<PartEncapsulation> {
            Ok(PartEncapsulation {
                encapsulation: vec![0; 32],
                shared_secret: PartSecret::from_slice(&[0; 32]),
            })
        }
        fn decapsulate(&self, _: &[u8], _: &[u8]) -> leaf_crypto::Result<PartSecret> {
            Ok(PartSecret::from_slice(&[0; 32]))
        }
        fn self_test(&self) -> leaf_crypto::Result<()> {
            Ok(())
        }
    }
    let provider = NineProvider;
    let extra: Vec<Algorithm<'_>> = (0..9u16)
        .map(|i| {
            Algorithm::stand_in(
                AlgorithmFacts {
                    id: AlgorithmId(0x9000 + i),
                    name: "stand-in-nine",
                    kind: PartKind::PostQuantum,
                    family: Family::ModuleLattice,
                    sizes: provider.sizes(),
                    combiner_key: CombinerKey::Whole,
                },
                &provider,
            )
        })
        .collect();
    let raw: Vec<RawPart> = (0..9u16)
        .map(|i| RawPart {
            id: 0x9000 + i,
            key_record: [i as u8; 16],
            length: 32,
            encapsulation: vec![i as u8; 32],
        })
        .collect();
    let bytes = list_envelope([KEY_ID, RECIPIENT, VAULT], 1, 9, &raw, 32);
    let parsed = Envelope::parse_for_inspection(&bytes, &extra).expect("9-part list parses");
    assert_eq!(parsed.to_bytes(), bytes);
    assert_eq!(parsed.header().wrap_params.encapsulations().len(), 9);
}
