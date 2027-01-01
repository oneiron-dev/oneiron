use super::{Bound, COMBINE_STACK_WIPE, Transcript, open, rejection_value, run_inner};
use crate::{
    Algorithm, AlgorithmFacts, AlgorithmId, Argon2Cost, CapsuleClass, CapsuleList, CombinerKey,
    Draw, Envelope, Error, Family, OpenKey, OpenPolicy, PartEncapsulation, PartKey, PartKeyPair,
    PartKind, PartProvider, PartRecipient, PartSecret, PartSizes, Purpose, Result, SealKey,
    SealParams, SuiteId, WrapParams, WrapType, facts_of, seal,
};
use zeroize::Zeroizing;

#[derive(Clone)]
struct Part {
    facts: AlgorithmFacts,
    secret: Vec<u8>,
    encapsulation: Vec<u8>,
    key: Vec<u8>,
}

fn part(id: AlgorithmId, salt: usize) -> Part {
    let facts = *facts_of(id).expect("row");
    let bytes = |len: usize, salt: usize| (0..len).map(|i| (i * 7 + salt) as u8).collect();
    Part {
        facts,
        secret: bytes(facts.sizes.shared_secret, salt),
        encapsulation: bytes(facts.sizes.encapsulation, salt + 1),
        key: bytes(facts.sizes.public_key, salt + 2),
    }
}

#[derive(Clone)]
struct Inputs {
    parts: Vec<Part>,
    class: CapsuleClass,
    purpose: Purpose,
    vault_id: Vec<u8>,
    recipient: Vec<u8>,
    epoch: u64,
}

fn inputs(ids: &[AlgorithmId], salt: impl Fn(usize) -> usize) -> Inputs {
    Inputs {
        parts: ids
            .iter()
            .enumerate()
            .map(|(i, &id)| part(id, salt(i)))
            .collect(),
        class: CapsuleClass::KeptForYears,
        purpose: Purpose::EscrowRecipient,
        vault_id: b"vault-1".to_vec(),
        recipient: b"escrow-e".to_vec(),
        epoch: 5,
    }
}

fn combine(inputs: &Inputs) -> [u8; 32] {
    let mut transcript = Transcript::start(inputs.parts.len());
    for part in &inputs.parts {
        transcript.part(&part.facts, &part.secret, &part.encapsulation, &part.key);
    }
    let mut wrap_secret = [0u8; 32];
    transcript.finish(&bound_of(inputs), &mut wrap_secret);
    wrap_secret
}

fn bound_of(inputs: &Inputs) -> Bound<'_> {
    Bound {
        class: inputs.class,
        purpose: inputs.purpose,
        vault_id: &inputs.vault_id,
        recipient: &inputs.recipient,
        epoch: inputs.epoch,
    }
}

// Probe the bare loop before the outer stack wipe can hide any copies.
#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn the_loop_and_the_combine_copy_no_parts_secret_to_the_stack() {
    use crate::stack_probe;
    let ids = [
        AlgorithmId::X25519,
        AlgorithmId::ML_KEM_1024,
        AlgorithmId::HQC_5,
    ];
    let inputs = inputs(&ids, |i| 40 * i + 3);
    let (bound, wrap_secret) = (bound_of(&inputs), combine(&inputs));
    let mut step = |i: usize, transcript: &mut Transcript| {
        let part = &inputs.parts[i];
        transcript.part(&part.facts, &part.secret, &part.encapsulation, &part.key);
        Ok(())
    };
    let mut written = Box::new(Zeroizing::new([0u8; 32]));
    let after = stack_probe::run(64 * 1024, &mut || {
        run_inner(3, &bound, Error::OpenFailed, &mut step, &mut written, false).expect("combine");
    });
    assert_eq!(**written, wrap_secret);
    assert!(after.depth() < COMBINE_STACK_WIPE);
    for (i, part) in inputs.parts.iter().enumerate() {
        assert_eq!(after.depth_of(&part.secret), None, "part {i}");
    }
    assert_eq!(after.depth_of(&wrap_secret), None, "wrap secret");
}

#[test]
fn every_input_of_the_combine_changes_the_wrap_secret() {
    use AlgorithmId as Id;
    use std::collections::HashSet;

    let [x, m, f, h] = [
        Id::X25519,
        Id::ML_KEM_1024,
        Id::FRODO_KEM_1344_AES,
        Id::HQC_5,
    ];
    for ids in [&[x, m][..], &[x, m, f], &[x, m, h], &[x, m, f, h]] {
        let base = inputs(ids, |i| 16 * i);
        let original = combine(&base);
        assert_eq!(combine(&base.clone()), original, "repeatable");
        let mut seen = HashSet::from([original]);
        let mut change = |what: &str, edit: &dyn Fn(&mut Inputs)| {
            let mut inputs = base.clone();
            edit(&mut inputs);
            assert!(seen.insert(combine(&inputs)), "{ids:?} {what}");
        };

        for i in 0..ids.len() {
            change("part id", &|x| x.parts[i].facts.id.0 ^= 0x0400);
            change("key encoding", &|x| {
                x.parts[i].facts.combiner_key = CombinerKey::Digest
            });
            for last in [false, true] {
                let flip = |bytes: &mut [u8], bit: u8| {
                    let at = if last { bytes.len() - 1 } else { 0 };
                    bytes[at] ^= bit;
                };
                change("secret", &|x| flip(&mut x.parts[i].secret, 1));
                change("encapsulation", &|x| {
                    flip(&mut x.parts[i].encapsulation, 0x80)
                });
                change("key", &|x| flip(&mut x.parts[i].key, 1));
            }
            // Moving a boundary preserves the concatenated bytes.
            change("secret length", &|x| {
                let part = &mut x.parts[i];
                part.encapsulation
                    .insert(0, part.secret.pop().expect("byte"));
            });
            change("encapsulation length", &|x| {
                let part = &mut x.parts[i];
                part.key.insert(0, part.encapsulation.pop().expect("byte"));
            });
            change("missing part", &|x| drop(x.parts.remove(i)));
        }
        change("order", &|x| x.parts.swap(0, 1));
        change("duplicate", &|x| {
            x.parts.push(x.parts.last().expect("part").clone())
        });
        for class in [
            CapsuleClass::BetweenYourMachines,
            CapsuleClass::ToSomeoneElse,
        ] {
            change("class", &|x| x.class = class);
        }
        change("purpose", &|x| x.purpose = Purpose::WorldDek);
        change("vault", &|x| x.vault_id[0] ^= 1);
        change("recipient", &|x| x.recipient[7] ^= 1);
        change("vault length", &|x| {
            x.recipient.insert(0, x.vault_id.pop().expect("byte"))
        });
        change("epoch low byte", &|x| x.epoch ^= 1);
        change("epoch high byte", &|x| x.epoch ^= 1 << 56);
        assert_eq!(seen.len(), 1 + 11 * ids.len() + 10);
    }
}

const CLASS: CapsuleClass = CapsuleClass::BetweenYourMachines;
const PARAMS: SealParams<'static> = SealParams {
    suite: SuiteId::XCHACHA20POLY1305_V1,
    purpose: Purpose::EscrowRecipient,
    epoch: 2,
    key_id: b"key-1",
    recipient: b"escrow-e",
    vault_id: b"vault-1",
};
const POLICY: OpenPolicy<'static> = OpenPolicy {
    purpose: PARAMS.purpose,
    vault_id: PARAMS.vault_id,
    recipient: PARAMS.recipient,
    key_id: PARAMS.key_id,
    wraps: &[WrapType::HybridCapsule],
    aead_suites: &[PARAMS.suite],
    kem_suites: &[CapsuleList::EXCHANGE],
    min_epoch: 1,
    argon2_max: Argon2Cost::RFC9106_SECOND,
};
pub(super) const BOUND: Bound<'static> = Bound {
    class: CLASS,
    purpose: PARAMS.purpose,
    vault_id: PARAMS.vault_id,
    recipient: PARAMS.recipient,
    epoch: PARAMS.epoch,
};

const ENCAPSULATION: [u8; 32] = [0x45; 32];

/// A fixed-size provider with a test-specific seal and open step.
pub(super) struct Step<F>(pub(super) F);

impl<F: Fn(&[u8], Error) -> Result<PartSecret> + Sync> PartProvider for Step<F> {
    fn sizes(&self) -> PartSizes {
        PartSizes {
            public_key: 32,
            secret_key: 32,
            encapsulation: 32,
            shared_secret: 32,
        }
    }

    fn generate_key(&self, _: &mut Draw<'_>) -> Result<PartKeyPair> {
        Err(Error::Rng)
    }

    fn encapsulate(&self, key: &[u8], _: &mut Draw<'_>) -> Result<PartEncapsulation> {
        Ok(PartEncapsulation {
            encapsulation: ENCAPSULATION.to_vec(),
            shared_secret: (self.0)(key, Error::KemKeyRejected)?,
        })
    }

    fn decapsulate(&self, key: &[u8], _: &[u8]) -> Result<PartSecret> {
        (self.0)(key, Error::OpenFailed)
    }

    fn self_test(&self) -> Result<()> {
        Ok(())
    }
}

pub(super) fn fixture(id: u16, provider: &dyn PartProvider) -> Algorithm<'_> {
    let facts = AlgorithmFacts {
        id: AlgorithmId(id),
        name: "test-part",
        kind: PartKind::SharedSecret,
        family: Family::SharedSecret,
        sizes: provider.sizes(),
        combiner_key: CombinerKey::Whole,
    };
    Algorithm::stand_in(facts, provider)
}

pub(super) fn endpoints<'a, const N: usize>(
    parts: [&'a Algorithm<'a>; N],
    public_key: &'a [u8],
    secret_key: &'a PartSecret,
) -> ([PartRecipient<'a>; N], [PartKey<'a>; N]) {
    let to = parts.map(|part| PartRecipient {
        part,
        public_key,
        key_record: [9; 16],
    });
    let with = parts.map(|part| PartKey {
        part,
        secret_key,
        public_key,
    });
    (to, with)
}

fn seal_to(recipients: &[PartRecipient<'_>]) -> Result<Envelope> {
    let key = SealKey::Parts {
        class: CLASS,
        recipients,
    };
    seal(
        &PARAMS,
        key,
        b"payload",
        &mut crate::replay::slice_rng(&[0; 56]),
    )
}

fn open_with<'a>(keys: &'a [PartKey<'a>]) -> OpenKey<'a> {
    OpenKey::Parts { class: CLASS, keys }
}

fn list(envelope: &Envelope) -> &CapsuleList {
    let WrapParams::Parts(list) = &envelope.header().wrap_params else {
        panic!("expected a list");
    };
    list
}

mod rejection {
    use super::*;

    #[test]
    fn a_failing_and_a_passing_open_take_the_same_steps() {
        // Return the rejection value on success too. Both paths derive the
        // correct payload key, so only the failure flag can prevent disclosure.
        let good = Step(|key: &[u8], _| {
            let mut value = [0; 32];
            rejection_value(key, &ENCAPSULATION, &mut value);
            Ok(PartSecret::from_slice(&value))
        });
        let bad = Step(|_: &[u8], refusal| Err(refusal));
        let holding = fixture(0x7f01, &good);
        let failing = fixture(0x7f01, &bad);
        let key: [u8; 32] = core::array::from_fn(|i| (i * 29 + 3) as u8);
        let private = PartSecret::from_slice(&key);
        let (to, with) = endpoints([&holding], &key, &private);
        let (_, rejected) = endpoints([&failing], &key, &private);
        let sealed = seal_to(&to).expect("seal");

        let list = list(&sealed);
        let (mut passed, mut failed) = ([0; 32], [0; 32]);
        assert_eq!(open(list, &with, &BOUND, &mut passed), Ok(false));
        assert_eq!(open(list, &rejected, &BOUND, &mut failed), Ok(true));
        assert!(
            failed == passed && failed != [0; 32],
            "same nonzero transcript"
        );

        let opened = sealed.open(open_with(&with), &POLICY).expect("open");
        assert_eq!(opened.as_slice(), b"payload");
        assert_eq!(
            sealed.open(open_with(&rejected), &POLICY).err(),
            Some(Error::OpenFailed)
        );
        let mut buffer = [0xaa; 7];
        let into = sealed.open_with_aad_into(open_with(&rejected), &POLICY, &[], &mut buffer);
        assert_eq!((into, buffer), (Err(Error::OpenFailed), [0; 7]));
    }
}

#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
mod refusal {
    use super::*;
    use crate::stack_probe;

    fn secret_of(key: &[u8]) -> [u8; 32] {
        core::array::from_fn(|i| key[i] ^ (i as u8).wrapping_mul(11).wrapping_add(0x5a))
    }

    // Leave a secret in a real 4 KiB stack frame below the combine.
    #[inline(never)]
    fn leave_secret(key: &[u8], _: Error) -> Result<PartSecret> {
        let mut work = [0u8; 4096];
        for chunk in work.chunks_exact_mut(32) {
            chunk.copy_from_slice(&secret_of(key));
        }
        Ok(PartSecret::from_slice(&std::hint::black_box(&work)[..32]))
    }

    #[test]
    fn a_refused_seal_and_a_refused_open_leave_no_parts_secret_on_the_stack() {
        let good = Step(leave_secret);
        let bad = Step(|_: &[u8], refusal| Err(refusal));
        let first = fixture(0x7f01, &good);
        let second = fixture(0x7f02, &good);
        let failing = fixture(0x7f02, &bad);
        let key: [u8; 32] = core::array::from_fn(|i| (i * 37 + 5) as u8);
        let (secret, private) = (secret_of(&key), PartSecret::from_slice(&key));
        let (to, with) = endpoints([&first, &second], &key, &private);
        let (to_bad, with_bad) = endpoints([&first, &failing], &key, &private);
        let sealed = seal_to(&to).expect("seal");
        let decrypt = |keys| sealed.open(open_with(keys), &POLICY);
        assert_eq!(decrypt(&with).expect("open").as_slice(), b"payload");

        let mut wrap_secret = [0; 32];
        assert_eq!(
            open(list(&sealed), &with, &BOUND, &mut wrap_secret),
            Ok(false)
        );
        assert_ne!(wrap_secret, [0; 32]);
        let check = |what, path: &mut dyn FnMut()| {
            let below = stack_probe::run(64 * 1024, path);
            assert_eq!(below.depth_of(&secret), None, "{what} left a part's secret");
            assert_eq!(
                below.depth_of(&wrap_secret),
                None,
                "{what} left the wrap secret"
            );
        };
        check("seal", &mut || drop(seal_to(&to).expect("seal")));
        check("open", &mut || drop(decrypt(&with).expect("open")));
        check("refused seal", &mut || {
            assert_eq!(seal_to(&to_bad).err(), Some(Error::KemKeyRejected));
        });
        check("refused open", &mut || {
            assert_eq!(decrypt(&with_bad).err(), Some(Error::OpenFailed));
        });
    }
}

#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn a_step_that_unwinds_leaves_no_parts_secret_on_the_stack() {
    use super::run;
    use crate::stack_probe;
    use crate::stack_wipe::fixture::leave_a_copy_deep;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let inputs = inputs(&[AlgorithmId::X25519], |_| 3);
    let (bound, secret) = (bound_of(&inputs), &inputs.parts[0].secret);
    let mut step = |_: usize, _: &mut Transcript| -> crate::error::Result<()> {
        leave_a_copy_deep(secret);
        panic!("a provider unwinds");
    };
    let mut written = Box::new(Zeroizing::new([0u8; 32]));
    let after = stack_probe::run(COMBINE_STACK_WIPE + 64 * 1024, &mut || {
        let combined =
            AssertUnwindSafe(|| run(1, &bound, Error::OpenFailed, &mut step, &mut written, false));
        assert!(catch_unwind(combined).is_err(), "the step unwinds");
    });
    assert_eq!(after.depth_of(secret), None, "the part's secret");
}
