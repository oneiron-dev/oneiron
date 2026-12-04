//! Every supplied key's length is judged before any part's step runs (the second
//! outside reading of the part list, on `parts::seal` and `parts::open`).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Bound, PartKey, PartRecipient, open, seal};
use crate::catalogue::{
    Algorithm, AlgorithmFacts, AlgorithmId, CombinerKey, Draw, Family, PartEncapsulation,
    PartKeyPair, PartKind, PartProvider, PartSizes,
};
use crate::envelope::{CapsuleClass, CapsuleList, CapsulePart, Purpose};
use crate::error::{Error, Result};
use crate::keys::PartSecret;

const SIZES: PartSizes = PartSizes {
    public_key: 32,
    secret_key: 32,
    encapsulation: 32,
    shared_secret: 32,
};

/// A stand-in part that counts the steps it ran.
struct Counting(AtomicUsize);

impl Counting {
    fn step(&self) -> PartSecret {
        self.0.fetch_add(1, Ordering::Relaxed);
        PartSecret::from_slice(&[7; 32])
    }
}

impl PartProvider for Counting {
    fn sizes(&self) -> PartSizes {
        SIZES
    }
    fn generate_key(&self, _: &mut Draw<'_>) -> Result<PartKeyPair> {
        Err(Error::Rng)
    }
    fn encapsulate(&self, _: &[u8], _: &mut Draw<'_>) -> Result<PartEncapsulation> {
        Ok(PartEncapsulation {
            encapsulation: vec![0x45; 32],
            shared_secret: self.step(),
        })
    }
    fn decapsulate(&self, _: &[u8], _: &[u8]) -> Result<PartSecret> {
        Ok(self.step())
    }
    fn self_test(&self) -> Result<()> {
        Ok(())
    }
}

fn part(id: u16, provider: &Counting) -> Algorithm<'_> {
    let facts = AlgorithmFacts {
        id: AlgorithmId(id),
        name: "test-counts-its-steps",
        kind: PartKind::SharedSecret,
        family: Family::SharedSecret,
        sizes: SIZES,
        combiner_key: CombinerKey::Whole,
    };
    Algorithm::stand_in(facts, provider)
}

/// The door: a supplied key whose length is not its row's, for the first part or a
/// later one, is refused before any part's step runs and with the word a failed
/// step gives: a public key at the seal, a private key and the reader's own public
/// key (empty, one byte under, one byte over) at the open. With every length right
/// each part's step runs once, which shows that the count sees a step.
#[test]
fn a_key_of_a_wrong_length_is_refused_before_any_step_runs() {
    let counted = [Counting(AtomicUsize::new(0)), Counting(AtomicUsize::new(0))];
    let parts = [part(0x7f01, &counted[0]), part(0x7f02, &counted[1])];
    let steps = || -> usize { counted.iter().map(|c| c.0.load(Ordering::Relaxed)).sum() };
    let (good, over, private) = ([5u8; 32], [5u8; 33], PartSecret::from_slice(&[6; 32]));
    let short = PartSecret::from_slice(&[6; 31]);
    let class = CapsuleClass::BetweenYourMachines;
    let bound = Bound {
        class,
        purpose: Purpose::EscrowRecipient,
        vault_id: b"vault-1",
        recipient: b"escrow-e",
        epoch: 2,
    };
    let mut draw = |_: &mut [u8]| Ok(());
    let mut wrap_secret = [0u8; 32];
    let to = |i: usize, public_key| PartRecipient {
        part: &parts[i],
        public_key,
        key_record: [9; 16],
    };
    let with = |i: usize, secret_key, public_key| PartKey {
        part: &parts[i],
        secret_key,
        public_key,
    };
    let list = CapsuleList {
        class,
        parts: (0..2)
            .map(|i| CapsulePart {
                algorithm: parts[i].facts.id,
                key_record: [9; 16],
                encapsulation: vec![0x45; 32],
            })
            .collect(),
    };
    for at in 0..2 {
        for wrong in [&good[..0], &good[..31], &over[..]] {
            let key = |i: usize| if i == at { wrong } else { &good[..] };
            let sealed = seal(&[to(0, key(0)), to(1, key(1))], &bound, &mut draw, &mut wrap_secret);
            assert_eq!(sealed.err(), Some(Error::KemKeyRejected), "seal, part {at}");
            let keys = [with(0, &private, key(0)), with(1, &private, key(1))];
            let opened = open(&list, &keys, &bound, &mut wrap_secret);
            assert_eq!(opened, Err(Error::OpenFailed), "open, public key of part {at}");
        }
        let key = |i: usize| if i == at { &short } else { &private };
        let keys = [with(0, key(0), &good), with(1, key(1), &good)];
        let opened = open(&list, &keys, &bound, &mut wrap_secret);
        assert_eq!(opened, Err(Error::OpenFailed), "open, private key of part {at}");
    }
    assert_eq!(steps(), 0, "a step ran before every key's length was judged");
    assert_eq!(wrap_secret, [0u8; 32], "a refusal wrote a wrap secret");

    let sealed = seal(&[to(0, &good), to(1, &good)], &bound, &mut draw, &mut wrap_secret);
    assert!(sealed.is_ok());
    let keys = [with(0, &private, &good), with(1, &private, &good)];
    assert_eq!(open(&list, &keys, &bound, &mut wrap_secret), Ok(false));
    assert_eq!(steps(), 4);
}
