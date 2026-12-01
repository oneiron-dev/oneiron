//! One catalogue, as a caller above the leaf meets it: the seal and the open of a
//! list take rows of the catalogue and no part a caller made (the second outside
//! reading of the part list).

use std::sync::atomic::{AtomicUsize, Ordering};

use leaf_crypto::{
    Algorithm, AlgorithmFacts, AlgorithmId, CapsuleClass, CombinerKey, Draw, Envelope, Error,
    Family, PartEncapsulation, PartKeyPair, PartKind, PartProvider, PartRecipient, PartSecret,
    PartSizes, Purpose, SealKey, SealParams, SuiteId, algorithm, draw_from, seal,
};

/// A caller's own part that works and counts the steps it ran.
struct Own(AtomicUsize);

const SIZES: PartSizes = PartSizes {
    public_key: 32,
    secret_key: 32,
    encapsulation: 32,
    shared_secret: 32,
};

impl PartProvider for Own {
    fn sizes(&self) -> PartSizes {
        SIZES
    }
    fn generate_key(&self, _: &mut Draw<'_>) -> leaf_crypto::Result<PartKeyPair> {
        Err(Error::Rng)
    }
    fn encapsulate(&self, _: &[u8], _: &mut Draw<'_>) -> leaf_crypto::Result<PartEncapsulation> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(PartEncapsulation {
            encapsulation: vec![0x45; 32],
            shared_secret: PartSecret::from_slice(&[7; 32]),
        })
    }
    fn decapsulate(&self, _: &[u8], _: &[u8]) -> leaf_crypto::Result<PartSecret> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(PartSecret::from_slice(&[7; 32]))
    }
    fn self_test(&self) -> leaf_crypto::Result<()> {
        Ok(())
    }
}

struct Zeros;

impl rand_core::TryRng for Zeros {
    type Error = core::convert::Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(0)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(0)
    }
    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        dst.fill(0);
        Ok(())
    }
}

impl rand_core::TryCryptoRng for Zeros {}

/// The door: a part a caller made under an id of no row is an unknown algorithm to
/// the seal, before its step runs, and to the reader that checks the class, though
/// the caller hands the same part in beside the catalogue.
#[test]
fn a_part_outside_the_catalogue_neither_seals_nor_is_read_for_an_open() {
    const OWN: u16 = 0x7f01;
    let provider = Own(AtomicUsize::new(0));
    let facts = AlgorithmFacts {
        id: AlgorithmId(OWN),
        name: "test-a-callers-own-part",
        kind: PartKind::SharedSecret,
        family: Family::SharedSecret,
        sizes: SIZES,
        combiner_key: CombinerKey::Whole,
    };
    let own = [Algorithm::new(facts, &provider)];
    let class = CapsuleClass::BetweenYourMachines;
    let params = SealParams {
        suite: SuiteId::XCHACHA20POLY1305_V1,
        purpose: Purpose::EscrowRecipient,
        epoch: 2,
        key_id: b"key-1",
        recipient: b"escrow-e",
        vault_id: b"vault-1",
    };
    let seal_to = |part, public_key| {
        let to = [PartRecipient {
            part,
            public_key,
            key_record: [9; 16],
        }];
        let recipients = &to[..];
        seal(&params, SealKey::Parts { class, recipients }, b"payload", &mut Zeros)
    };
    let sealed = seal_to(&own[0], &[5; 32]);

    // A list that names the caller's id: a real list of one X25519 part (whose
    // encapsulation is as long as the caller's part's) with the id rewritten.
    let row = algorithm(AlgorithmId::X25519).expect("row");
    let pair = row.generate_key(&mut draw_from(&mut Zeros)).expect("key");
    let mut bytes = seal_to(row, &pair.public_key).expect("seal").to_bytes();
    let field = [class as u8, 1, 0, 0, 0, 22 + 32, 0x03, 0x01];
    let at = bytes.windows(8).position(|w| w == field).expect("the list");
    bytes[at + 6..at + 8].copy_from_slice(&OWN.to_be_bytes());
    let read = Envelope::parse_as_class(&bytes, class, &own);

    let unknown = Some(Error::UnknownAlgorithm(OWN));
    let steps = provider.0.load(Ordering::Relaxed);
    assert_eq!((sealed.err(), read.err(), steps), (unknown.clone(), unknown, 0));
}
