use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "../tests/shared/parser.rs"]
mod parser;

use crate::replay::{TestRng, replay};
use leaf_crypto::{
    Algorithm, AlgorithmFacts, AlgorithmId, Argon2Cost, CapsuleClass, CapsuleList, CapsulePart,
    CombinerKey, Draw, Envelope, Error, Family, HybridSecretKey, OpenKey, OpenPolicy,
    PartEncapsulation, PartKeyPair, PartKind, PartProvider, PartSecret, PartSizes, Purpose,
    SealKey, SealParams, SuiteId, TAG_LEN, WrapParams, WrapType, algorithm, catalogue, facts_of,
    seal,
};
use proptest::prelude::*;
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Digest, Sha3_256, Shake256};
use zeroize::Zeroizing;

// Fixed streams make shrunk parser failures reproducible.
fn fixed(label: &[u8]) -> impl FnMut(&mut [u8]) -> leaf_crypto::Result<()> + use<> {
    let mut xof = Shake256::default();
    xof.update(b"leaf-crypto/tests/capsule_parts/fixed-draw");
    xof.update(label);
    let mut reader = xof.finalize_xof();
    move |dst| {
        reader.read(dst);
        Ok(())
    }
}

fn draw() -> impl FnMut(&mut [u8]) -> leaf_crypto::Result<()> {
    thread_local!(static DRAWN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
    fixed(&DRAWN.with(|n| n.replace(n.get() + 1)).to_be_bytes())
}

fn rng() -> impl rand_core::TryCryptoRng {
    TestRng(draw())
}

mod header_ref;
#[path = "capsule_parts_tests/sealing.rs"]
mod sealing;

const STANDARD: PartSizes = PartSizes {
    public_key: 32,
    secret_key: 32,
    encapsulation: 32,
    shared_secret: 32,
};

// Match the 1.36 MB public key of Classic McEliece 8192128.
const LARGE: AlgorithmFacts = AlgorithmFacts {
    id: AlgorithmId(0x03f0),
    name: "test-megabyte-key",
    kind: PartKind::PostQuantum,
    family: Family::GoppaCode,
    sizes: PartSizes {
        public_key: 1_357_824,
        encapsulation: 208,
        ..STANDARD
    },
    combiner_key: CombinerKey::Digest,
};

const SHARED: AlgorithmFacts = AlgorithmFacts {
    id: AlgorithmId(0x03f1),
    name: "test-shared-secret",
    kind: PartKind::SharedSecret,
    family: Family::SharedSecret,
    sizes: PartSizes {
        public_key: 0,
        ..STANDARD
    },
    combiner_key: CombinerKey::Digest,
};

fn counted(id: u16) -> AlgorithmFacts {
    AlgorithmFacts {
        id: AlgorithmId(id),
        name: "test-stepping",
        sizes: STANDARD,
        combiner_key: CombinerKey::Whole,
        ..SHARED
    }
}

enum Fixture<'a> {
    Large,
    Shared,
    Counted { calls: &'a AtomicUsize, fails: bool },
}

const PAIRED: [u8; 32] = [0x5a; 32];

impl Fixture<'_> {
    fn step(&self, refusal: Error) -> leaf_crypto::Result<()> {
        if let Self::Counted { calls, fails } = self {
            calls.fetch_add(1, Ordering::SeqCst);
            if *fails {
                return Err(refusal);
            }
        }
        Ok(())
    }

    fn public_key(&self, seed: &[u8]) -> Vec<u8> {
        match self {
            Self::Large => {
                let mut key = vec![0; LARGE.sizes.public_key];
                let mut xof = Shake256::default();
                xof.update(seed);
                xof.finalize_xof().read(&mut key);
                key
            }
            Self::Shared => Vec::new(),
            Self::Counted { .. } => Sha3_256::digest(seed).to_vec(),
        }
    }

    fn secret(&self, key: &[u8], encapsulation: &[u8]) -> PartSecret {
        let mut hash = Sha3_256::new();
        match self {
            Self::Large => Digest::update(&mut hash, Sha3_256::digest(key)),
            _ => Digest::update(&mut hash, key),
        }
        Digest::update(&mut hash, encapsulation);
        PartSecret::from_slice(&hash.finalize())
    }
}

impl PartProvider for Fixture<'_> {
    fn sizes(&self) -> PartSizes {
        match self {
            Self::Large => LARGE.sizes,
            Self::Shared => SHARED.sizes,
            Self::Counted { .. } => STANDARD,
        }
    }

    fn generate_key(&self, draw: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        let seed = if matches!(self, Self::Shared) {
            PAIRED
        } else {
            let mut bytes = [0; 32];
            draw(&mut bytes)?;
            bytes
        };
        Ok(PartKeyPair {
            public_key: self.public_key(&seed),
            secret_key: PartSecret::from_slice(&seed),
        })
    }

    fn encapsulate(
        &self,
        public_key: &[u8],
        draw: &mut Draw<'_>,
    ) -> leaf_crypto::Result<PartEncapsulation> {
        self.step(Error::KemKeyRejected)?;
        let mut encapsulation = vec![0; self.sizes().encapsulation];
        draw(&mut encapsulation)?;
        let key = if matches!(self, Self::Shared) {
            &PAIRED
        } else {
            public_key
        };
        let shared_secret = self.secret(key, &encapsulation);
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
        let secret = match self {
            Self::Shared => self.secret(secret_key, encapsulation),
            _ => self.secret(&self.public_key(secret_key), encapsulation),
        };
        Ok(secret)
    }

    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

static TEST_PARTS: [Algorithm<'static>; 2] = [
    Algorithm::stand_in(LARGE, &Fixture::Large),
    Algorithm::stand_in(SHARED, &Fixture::Shared),
];

fn every_part() -> impl Iterator<Item = &'static Algorithm<'static>> {
    catalogue().iter().chain(&TEST_PARTS)
}

#[test]
fn every_provider_round_trips_and_meets_its_known_answers() {
    for row in catalogue() {
        assert_eq!(row.self_test(), Ok(()), "{}: known answers", row.facts.name);
    }
    for part in every_part() {
        let name = part.facts.name;
        let sizes = part.facts.sizes;

        let keys = part.generate_key(&mut draw()).expect(name);
        let sealed = part.encapsulate(&keys.public_key, &mut draw()).expect(name);
        let (private, secret) = (keys.secret_key.expose(), sealed.shared_secret.expose());
        let actual = PartSizes {
            public_key: keys.public_key.len(),
            secret_key: private.len(),
            encapsulation: sealed.encapsulation.len(),
            shared_secret: secret.len(),
        };
        assert_eq!(actual, sizes, "{name}");
        let opened = part
            .decapsulate(private, &sealed.encapsulation)
            .expect(name);
        assert!(opened.expose() == secret, "{name}: round trip");

        let other = part.generate_key(&mut draw()).expect(name);
        let mut other = Zeroizing::new(other.secret_key.expose().to_vec());
        if other[..] == *private {
            other[1] ^= 0x10; // the fixed secret of the shared-secret fixture
        }
        if let Ok(wrong) = part.decapsulate(&other, &sealed.encapsulation) {
            assert!(wrong.expose() != secret, "{name}: wrong private key");
        }
        let mut tampered = sealed.encapsulation.clone();
        tampered[sizes.encapsulation / 2] ^= 0x04;
        if let Ok(wrong) = part.decapsulate(private, &tampered) {
            assert!(wrong.expose() != secret, "{name}: tampered encapsulation");
        }
        let again = part.encapsulate(&keys.public_key, &mut draw()).expect(name);
        assert_ne!(
            again.encapsulation, sealed.encapsulation,
            "{name}: fresh draw"
        );
        assert!(again.shared_secret.expose() != secret, "{name}: fresh draw");
    }
}

fn check_draws<T>(step: impl Fn(&mut Draw<'_>) -> leaf_crypto::Result<T>) {
    let run = |fail_at| {
        let mut draws = 0usize;
        let result = step(&mut |dst| {
            if Some(draws) == fail_at {
                return Err(Error::Rng);
            }
            draws += 1;
            dst.fill(0x42);
            Ok(())
        });
        (result.err(), draws)
    };
    let (error, draws) = run(None);
    assert_eq!(error, None);
    assert!(draws > 0);
    for fail_at in 0..draws {
        assert_eq!(run(Some(fail_at)).0, Some(Error::Rng), "draw {fail_at}");
    }
}

#[test]
fn a_failed_draw_is_an_error_and_never_a_weaker_key() {
    for part in catalogue() {
        let keys = part.generate_key(&mut draw()).expect(part.facts.name);
        check_draws(|draw| part.generate_key(draw));
        check_draws(|draw| part.encapsulate(&keys.public_key, draw));
    }
}

// X25519 non-contributory inputs and the FIPS 203 public-key check.
#[test]
fn a_provider_refuses_the_inputs_its_algorithm_refuses() {
    let x25519 = algorithm(AlgorithmId::X25519).expect("row");
    let keys = x25519.generate_key(&mut draw()).expect("key");
    let sealed = x25519.encapsulate(&[0u8; 32], &mut draw());
    assert_eq!(sealed.err(), Some(Error::KemKeyRejected));
    let opened = x25519.decapsulate(keys.secret_key.expose(), &[0u8; 32]);
    assert_eq!(opened.err(), Some(Error::OpenFailed));

    let ml_kem = algorithm(AlgorithmId::ML_KEM_1024).expect("row");
    let not_reduced = vec![0xffu8; ml_kem.facts.sizes.public_key];
    let sealed = ml_kem.encapsulate(&not_reduced, &mut draw());
    assert_eq!(sealed.err(), Some(Error::KemKeyRejected));
}

#[test]
fn the_debug_text_of_every_secret_a_provider_gives_holds_none_of_its_bytes() {
    for part in every_part() {
        let name = part.facts.name;
        let keys = part.generate_key(&mut draw()).expect(name);
        let sealed = part.encapsulate(&keys.public_key, &mut draw()).expect(name);
        let opened = part
            .decapsulate(keys.secret_key.expose(), &sealed.encapsulation)
            .expect(name);
        for secret in [&keys.secret_key, &sealed.shared_secret, &opened] {
            assert!(!secret.expose().is_empty(), "{name}");
            // Avoid an equality assertion that prints a secret on failure.
            for text in [format!("{secret:?}"), format!("{secret:#?}")] {
                assert!(
                    text == "PartSecret(redacted)",
                    "{name}: Debug is not redacted"
                );
            }
        }
    }
}

/// Count dispatches and return a short value from each operation. Invalid
/// inputs must never reach the provider, invalid outputs must never escape it.
struct Short {
    sizes: PartSizes,
    calls: AtomicUsize,
}

impl Short {
    fn new(sizes: PartSizes) -> Self {
        Self {
            sizes,
            calls: AtomicUsize::new(0),
        }
    }
}

impl PartProvider for Short {
    fn sizes(&self) -> PartSizes {
        self.sizes
    }

    fn generate_key(&self, _: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(PartKeyPair {
            public_key: vec![0; self.sizes.public_key],
            secret_key: PartSecret::from_slice(&vec![0; self.sizes.secret_key - 1]),
        })
    }

    fn encapsulate(&self, _: &[u8], _: &mut Draw<'_>) -> leaf_crypto::Result<PartEncapsulation> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(PartEncapsulation {
            encapsulation: vec![0; self.sizes.encapsulation - 1],
            shared_secret: PartSecret::from_slice(&vec![0; self.sizes.shared_secret]),
        })
    }

    fn decapsulate(&self, _: &[u8], _: &[u8]) -> leaf_crypto::Result<PartSecret> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let len = self.sizes.shared_secret - 1;
        Ok(PartSecret::from_slice(&vec![0; len]))
    }

    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

fn wrong_lengths(field: &'static str, exact: usize, check: impl Fn(&[u8]) -> Option<Error>) {
    let bytes = vec![0; exact + 1];
    // A shared-secret part can have a zero-length public key.
    for len in [exact.checked_sub(1), Some(exact + 1)]
        .into_iter()
        .flatten()
    {
        let expected = Error::FieldLength {
            field,
            len,
            min: exact,
            max: exact,
        };
        assert_eq!(check(&bytes[..len]), Some(expected));
    }
}

#[test]
fn part_sizes_are_checked_before_and_after_provider_dispatch() {
    for part in every_part() {
        let sizes = part.facts.sizes;
        let short = Short::new(sizes);
        let door = Algorithm::new(part.facts, &short);
        let secret = vec![0; sizes.secret_key];
        let capsule = vec![0; sizes.encapsulation];
        wrong_lengths("part public key", sizes.public_key, |key| {
            door.encapsulate(key, &mut draw()).err()
        });
        wrong_lengths("part secret key", sizes.secret_key, |key| {
            door.decapsulate(key, &capsule).err()
        });
        wrong_lengths("part encapsulation", sizes.encapsulation, |bytes| {
            let refusal = door.decapsulate(&secret, bytes).err();
            assert_eq!(door.facts.check_encapsulation(bytes.len()).err(), refusal);
            refusal
        });
        assert_eq!(short.calls.load(Ordering::SeqCst), 0, "{}", part.facts.name);
        // Valid inputs reach the provider. Its deliberately short outputs are
        // refused independently for generation, encapsulation and opening.
        let refusal = Some(Error::Primitive("a part's provider made a wrong size"));
        let public = vec![0; sizes.public_key];
        assert_eq!(door.generate_key(&mut draw()).err(), refusal);
        assert_eq!(short.calls.load(Ordering::SeqCst), 1, "{}", part.facts.name);
        assert_eq!(door.encapsulate(&public, &mut draw()).err(), refusal);
        assert_eq!(short.calls.load(Ordering::SeqCst), 2, "{}", part.facts.name);
        assert_eq!(door.decapsulate(&secret, &capsule).err(), refusal);
        assert_eq!(short.calls.load(Ordering::SeqCst), 3, "{}", part.facts.name);
    }
}

const X: AlgorithmId = AlgorithmId::X25519;
const M: AlgorithmId = AlgorithmId::ML_KEM_1024;
const F: AlgorithmId = AlgorithmId::FRODO_KEM_1344_AES;
const H: AlgorithmId = AlgorithmId::HQC_5;
const KEY_ID: &[u8] = b"recipient-key-1";
const RECIPIENT: &[u8] = b"escrow-e";
const VAULT: &[u8] = b"vault-1";

fn parts(ids: &[AlgorithmId]) -> impl Iterator<Item = &'static Algorithm<'static>> + '_ {
    ids.iter().map(|id| {
        every_part()
            .find(|part| part.facts.id == *id)
            .expect("part")
    })
}

fn reference(public_key: &[u8]) -> [u8; 16] {
    Sha3_256::digest(public_key)[..16].try_into().expect("16")
}

fn real_part(part: &Algorithm<'_>) -> CapsulePart {
    let mut draw = fixed(&part.facts.id.0.to_be_bytes());
    let keys = part.generate_key(&mut draw).expect("key");
    let sealed = part
        .encapsulate(&keys.public_key, &mut draw)
        .expect("encapsulate");
    CapsulePart {
        algorithm: part.facts.id,
        key_record: reference(&keys.public_key),
        encapsulation: sealed.encapsulation,
    }
}

fn real_parts(ids: &[AlgorithmId]) -> Vec<CapsulePart> {
    parts(ids).map(real_part).collect()
}

fn extent_of(parts: &[CapsulePart]) -> u32 {
    let part = |part: &CapsulePart| 2 + 16 + 4 + part.encapsulation.len();
    parts.iter().map(part).sum::<usize>() as u32
}

// Independent ONEV v1 encoding. Refusal cases can set a count and extent
// inconsistent with the actual part bytes.
fn wire(wrap: WrapType, kdf: &[u8], fields: &[u8], payload: usize) -> Vec<u8> {
    let mut b = b"ONEV".to_vec();
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&SuiteId::XCHACHA20POLY1305_V1.0.to_be_bytes());
    b.push(wrap as u8);
    b.extend_from_slice(&(Purpose::EscrowRecipient as u16).to_be_bytes());
    b.extend_from_slice(&2u64.to_be_bytes());
    for id in [KEY_ID, RECIPIENT, VAULT] {
        b.push(id.len() as u8);
        b.extend_from_slice(id);
    }
    b.extend_from_slice(kdf);
    b.extend_from_slice(&[0xa5; 32]);
    b.extend_from_slice(fields);
    b.extend_from_slice(&[0x11; 24]);
    b.extend_from_slice(&((payload + 16) as u32).to_be_bytes());
    b.extend(std::iter::repeat_n(0x77, payload + 16));
    b
}

fn list_envelope(
    class: u8,
    count: u8,
    extent: u32,
    parts: &[CapsulePart],
    payload: usize,
) -> Vec<u8> {
    let mut fields = vec![0x01, 0x10, class, count];
    fields.extend_from_slice(&extent.to_be_bytes());
    for part in parts {
        fields.extend_from_slice(&part.algorithm.0.to_be_bytes());
        fields.extend_from_slice(&part.key_record);
        fields.extend_from_slice(&(part.encapsulation.len() as u32).to_be_bytes());
        fields.extend_from_slice(&part.encapsulation);
    }
    wire(WrapType::HybridCapsule, &[1], &fields, payload)
}

fn list_bytes(class: CapsuleClass, parts: &[CapsulePart]) -> Vec<u8> {
    list_envelope(class as u8, parts.len() as u8, extent_of(parts), parts, 32)
}

fn parse(bytes: &[u8]) -> leaf_crypto::Result<Envelope> {
    Envelope::parse_for_inspection(bytes, &TEST_PARTS)
}

#[test]
fn a_list_of_parts_parses_to_what_was_written_and_has_one_encoding() {
    let lists: [&[AlgorithmId]; 6] = [&[X], &[X, M], &[X, M, F], &[X, M, H], &[X, M, F, H], &[F]];
    for (ids, class) in lists.into_iter().zip(CapsuleClass::ALL.into_iter().cycle()) {
        let parts = real_parts(ids);
        let bytes = list_bytes(class, &parts);
        let envelope = Envelope::parse(&bytes).expect("parse");
        assert_eq!(envelope.to_bytes(), bytes);
        let header = envelope.header();
        assert_eq!(
            header.wrap_params,
            WrapParams::Parts(CapsuleList { class, parts })
        );
        assert_eq!(
            header.wrap_params.exchange(),
            Some(SuiteId::KEM_PART_LIST_V1)
        );
        assert_eq!(header.epoch, 2);
        let encapsulations = header.wrap_params.encapsulations();
        assert!(encapsulations.iter().map(|(id, _)| id).eq(ids));
        let WrapParams::Parts(list) = &header.wrap_params else {
            panic!("a list");
        };
        assert_eq!(list.check(&[]), Ok(()));
        assert_eq!(list.require_class(class), Ok(()));

        let (prefix, taken) = parser::prefix(&bytes).expect("prefix");
        assert_eq!(&prefix, header);
        assert_eq!(taken, bytes.len() - 48);
    }
}

fn refusal(class: u8, count: u8, parts: &[CapsulePart]) -> Option<Error> {
    let bytes = list_envelope(class, count, extent_of(parts), parts, 32);
    parse(&bytes).err()
}

#[test]
fn a_list_with_a_repeated_algorithm_is_refused() {
    let one = real_parts(&[X, M]);
    let parts = [one[0].clone(), one[1].clone(), one[1].clone()];
    assert_eq!(refusal(1, 3, &parts), Some(Error::PartRepeated(M.0)));
    let parts = [one[0].clone(), one[0].clone()];
    assert_eq!(refusal(1, 2, &parts), Some(Error::PartRepeated(X.0)));
}

fn filled_part(id: AlgorithmId, byte: u8) -> CapsulePart {
    let len = facts_of(id).expect("row").sizes.encapsulation;
    CapsulePart {
        algorithm: id,
        key_record: [byte; 16],
        encapsulation: vec![byte; len],
    }
}

// The extent, not the count, fixes the boundary between list and nonce.
#[test]
fn a_list_with_a_wrong_count_is_refused() {
    let parts = [X, M, F].map(|id| filled_part(id, 0xee));
    let empty = Some(Error::PartCount {
        count: 0,
        max: usize::from(u8::MAX),
    });
    let extent = Some(Error::PartListExtent);
    assert_eq!(refusal(1, 0, &[]), empty);
    assert_eq!(refusal(1, 0, &parts), empty);
    assert_eq!(refusal(1, 3, &parts), None);
    for count in [1, 2, 4, 9, u8::MAX] {
        assert_eq!(refusal(1, count, &parts), extent);
    }
    assert_eq!(refusal(1, 1, &parts[..2]), extent);

    // A second encapsulation shaped like a nonce and ciphertext.
    let mut shaped = parts[..2].to_vec();
    let tail = shaped[1].encapsulation.len() + 32 + TAG_LEN;
    shaped[1].encapsulation[..24].fill(0x11);
    shaped[1].encapsulation[24..28].copy_from_slice(&(tail as u32).to_be_bytes());
    assert_eq!(refusal(1, 2, &shaped), None);
    assert_eq!(refusal(1, 1, &shaped), extent);

    // An extent that is not the bytes of the counted parts, with the right count.
    let honest = extent_of(&parts);
    for wrong in [honest + 1, honest - 1, honest - 22, 21, 0, u32::MAX] {
        let bytes = list_envelope(1, 3, wrong, &parts, 32);
        assert_eq!(parse(&bytes).err(), extent, "extent {wrong}");
    }
}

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
        let bytes = list_bytes(stamped, &parts);
        let envelope = parse(&bytes).expect("parse");
        let WrapParams::Parts(list) = &envelope.header().wrap_params else {
            panic!("a list");
        };
        for expected in CapsuleClass::ALL {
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
            let mismatch = Error::ClassMismatch {
                expected,
                found: stamped,
            };
            assert_eq!(verdict, Err(mismatch.clone()));
            assert_eq!(parsed.err(), Some(mismatch.clone()));
            // A class mismatch takes precedence over a truncated or unknown part.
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
    let pair = sealed_pair();
    for class in CapsuleClass::ALL {
        let parsed = Envelope::parse_as_class(&pair.to_bytes(), class, &[]);
        assert_eq!(parsed.as_ref(), Ok(&pair));
    }
}

fn sealed_pair() -> Envelope {
    let key = HybridSecretKey::from_seeds(&[3; 64], &[4; 32]);
    let pair = SealKey::Hybrid {
        recipient: key.public_key(),
        kem_suite: SuiteId::KEM_X25519_MLKEM1024_V1,
    };
    seal(&PARAMS, pair, b"payload", &mut rng()).expect("seal")
}

const PARAMS: SealParams<'static> = SealParams {
    suite: SuiteId::XCHACHA20POLY1305_V1,
    purpose: Purpose::EscrowRecipient,
    epoch: 2,
    key_id: KEY_ID,
    recipient: RECIPIENT,
    vault_id: VAULT,
};

// Include both real and stand-in parts. Pad smaller lists past 24 KiB.
static LISTS: std::sync::LazyLock<[Vec<u8>; 6]> = std::sync::LazyLock::new(|| {
    let seed = |ids: &[AlgorithmId], payload| {
        let parts = real_parts(ids);
        let bytes = list_envelope(1, parts.len() as u8, extent_of(&parts), &parts, payload);
        assert_eq!(parse(&bytes).expect("unmodified list").to_bytes(), bytes);
        bytes
    };
    [
        seed(&[X, M, F], 2048),
        seed(&[X, M, F, H], 32),
        seed(&[F, H], 32),
        seed(&[X, M, H], 9 * 1024),
        seed(&[X, M, LARGE.id], 24 * 1024),
        seed(&[X, SHARED.id], 24 * 1024),
    ]
});

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn mutated_lists_never_panic_and_stay_canonical(
        which in 0usize..LISTS.len(),
        // Half of the edits target the first 512 bytes, where the framing is.
        edits in parser::edits(prop_oneof![0usize..512, any::<usize>()]),
    ) {
        let bytes = parser::mutated(&LISTS[which], &edits);
        parser::check_canonical(&bytes);
        if let Ok(envelope) = parse(&bytes) {
            prop_assert_eq!(envelope.to_bytes(), bytes);
        }
    }
}

#[test]
fn a_list_with_nine_parts_parses_and_stays_canonical() {
    let provider = Short::new(STANDARD);
    let extra: Vec<_> = (0..9)
        .map(|i| {
            let facts = AlgorithmFacts {
                id: AlgorithmId(0x9000 + i),
                name: "stand-in-nine",
                kind: PartKind::PostQuantum,
                family: Family::ModuleLattice,
                sizes: provider.sizes(),
                combiner_key: CombinerKey::Whole,
            };
            Algorithm::stand_in(facts, &provider)
        })
        .collect();
    let parts: Vec<_> = extra
        .iter()
        .enumerate()
        .map(|(i, row)| CapsulePart {
            algorithm: row.facts.id,
            key_record: [i as u8; 16],
            encapsulation: vec![i as u8; 32],
        })
        .collect();
    let bytes = list_envelope(1, 9, extent_of(&parts), &parts, 32);
    let parsed = Envelope::parse_for_inspection(&bytes, &extra).expect("9-part list parses");
    assert_eq!(parsed.to_bytes(), bytes);
    assert_eq!(parsed.header().wrap_params.encapsulations().len(), 9);
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
}
