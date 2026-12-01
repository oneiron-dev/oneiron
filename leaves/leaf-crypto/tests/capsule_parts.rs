//! The catalogue and the capsule as a list of parts (the adaptive switch, version 2,
//! parts 3 and 7): every provider through the one interface, the sizes as doors, the
//! closed table, and the parser of the list form with each of its refusals.

use std::sync::atomic::{AtomicUsize, Ordering};

use leaf_crypto::{
    Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, Error, Family, Group,
    PartEncapsulation, PartKeyPair, PartKind, PartProvider, PartSizes, SuiteId, algorithm,
    catalogue, draw_from, facts_of, parts_of,
};
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Digest, Sha3_256, Shake256};
use zeroize::Zeroizing;

fn rng() -> getrandom::SysRng {
    getrandom::SysRng
}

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

    fn secret(key_digest: &[u8], encapsulation: &[u8]) -> Zeroizing<Vec<u8>> {
        let mut hash = Sha3_256::new();
        Digest::update(&mut hash, key_digest);
        Digest::update(&mut hash, encapsulation);
        Zeroizing::new(hash.finalize().to_vec())
    }
}

impl PartProvider for MegabytePart {
    fn sizes(&self) -> PartSizes {
        MEGABYTE_SIZES
    }
    fn generate_key(&self, draw: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        let mut seed = Zeroizing::new(vec![0u8; 32]);
        draw(&mut seed)?;
        Ok(PartKeyPair {
            public_key: Self::public_key(&seed),
            secret_key: seed,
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
    ) -> leaf_crypto::Result<Zeroizing<Vec<u8>>> {
        let key = Self::public_key(secret_key);
        Ok(Self::secret(&Sha3_256::digest(&key), encapsulation))
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

/// A part of the kind shared-secret with a fixed secret: both ends hold the 32 bytes,
/// there is no public key. A fixture for the pairing secret, which is not built.
struct SharedSecretPart;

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
            secret_key: Zeroizing::new(Self::FIXED.to_vec()),
        })
    }
    fn encapsulate(&self, _: &[u8], draw: &mut Draw<'_>) -> leaf_crypto::Result<PartEncapsulation> {
        let mut encapsulation = vec![0u8; 32];
        draw(&mut encapsulation)?;
        let shared_secret = MegabytePart::secret(&Self::FIXED, &encapsulation);
        Ok(PartEncapsulation {
            encapsulation,
            shared_secret,
        })
    }
    fn decapsulate(
        &self,
        secret_key: &[u8],
        encapsulation: &[u8],
    ) -> leaf_crypto::Result<Zeroizing<Vec<u8>>> {
        Ok(MegabytePart::secret(secret_key, encapsulation))
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

fn megabyte_part() -> Algorithm<'static> {
    Algorithm {
        facts: MegabytePart::FACTS,
        provider: &MegabytePart,
    }
}

fn shared_secret_part() -> Algorithm<'static> {
    Algorithm {
        facts: SharedSecretPart::FACTS,
        provider: &SharedSecretPart,
    }
}

/// Every row of the catalogue, then the two test-only parts.
fn every_part() -> Vec<Algorithm<'static>> {
    let mut parts = catalogue().to_vec();
    parts.extend([megabyte_part(), shared_secret_part()]);
    parts
}

// ---- piece 1: the catalogue ----

/// The promise: every provider, through the one interface, meets its known answers,
/// makes exactly the sizes of its row, and opens what it sealed and nothing else.
#[test]
fn every_provider_round_trips_and_meets_its_known_answers() {
    for part in every_part() {
        let name = part.facts.name;
        let sizes = part.facts.sizes;
        assert_eq!(part.self_test(), Ok(()), "{name}: known answers");
        assert_eq!(part.provider.sizes(), sizes, "{name}: sizes");

        let keys = part.generate_key(&mut draw_from(&mut rng())).expect(name);
        assert_eq!(
            keys.public_key.len(),
            sizes.public_key,
            "{name}: public key"
        );
        assert_eq!(
            keys.secret_key.len(),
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
            sealed.shared_secret.len(),
            sizes.shared_secret,
            "{name}: secret"
        );
        let opened = part
            .decapsulate(&keys.secret_key, &sealed.encapsulation)
            .expect(name);
        assert_eq!(opened, sealed.shared_secret, "{name}: round trip");

        // Another private key never gives the secret: an error or a different secret.
        let mut other = part
            .generate_key(&mut draw_from(&mut rng()))
            .expect(name)
            .secret_key;
        if other == keys.secret_key {
            other[1] ^= 0x10; // the fixed secret of the shared-secret fixture
        }
        if let Ok(secret) = part.decapsulate(&other, &sealed.encapsulation) {
            assert_ne!(secret, sealed.shared_secret, "{name}: wrong private key");
        }
        // A fresh draw gives a fresh encapsulation and secret.
        let again = part
            .encapsulate(&keys.public_key, &mut draw_from(&mut rng()))
            .expect(name);
        assert_ne!(
            again.encapsulation, sealed.encapsulation,
            "{name}: fresh draw"
        );
        assert_ne!(
            again.shared_secret, sealed.shared_secret,
            "{name}: fresh draw"
        );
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
    assert_eq!(sealed.shared_secret[..], kat("mlkem1024_encap", "k")[..]);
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
    fn decapsulate(&self, _: &[u8], _: &[u8]) -> leaf_crypto::Result<Zeroizing<Vec<u8>>> {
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
        let door = Algorithm {
            facts: part.facts,
            provider: &counting,
        };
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
            assert_eq!(door.check_encapsulation(len).err(), refusal);
        }
        assert_eq!(counting.0.load(Ordering::SeqCst), 0, "{}", part.facts.name);
        // The exact sizes do reach the provider.
        let _ = door.decapsulate(&secret[..sizes.secret_key], &capsule[..sizes.encapsulation]);
        assert_eq!(counting.0.load(Ordering::SeqCst), 1);
    }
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
    for part in [megabyte_part(), shared_secret_part()] {
        assert_eq!(
            facts_of(part.facts.id).err(),
            Some(Error::UnknownAlgorithm(part.facts.id.0))
        );
        assert!(algorithm(part.facts.id).is_err());
    }
    // A value that claims a row's id is still not the row.
    let claimed = Algorithm {
        facts: AlgorithmFacts {
            id: AlgorithmId::X25519,
            ..MegabytePart::FACTS
        },
        provider: &MegabytePart,
    };
    assert_eq!(facts_of(claimed.facts.id).expect("row").name, "x25519");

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
        Ok(&[AlgorithmId::X25519, AlgorithmId::ML_KEM_1024][..])
    );
    assert_eq!(
        parts_of(SuiteId::KEM_PART_LIST_V1).err(),
        Some(Error::UnknownSuite(0x0110))
    );
}
